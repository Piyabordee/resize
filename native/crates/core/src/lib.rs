//! BornCompress — shared compression logic (no UI dependencies).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub mod update;

pub use update::{UpdateInfo, check_for_update, download_update, install_update};

pub const TARGET_FILESIZE_MB: f64 = 18.2;
pub const AUDIO_BITRATE_KBPS: u32 = 128;
pub const MIN_VIDEO_BITRATE_KBPS: f64 = 64.0;
pub const MAX_WARN_DURATION_SECONDS: f64 = 300.0;
/// Inputs at or below 19.5 MiB are copied/remuxed instead of re-encoded.
pub const COPY_MAX_BYTES: u64 = 20_447_232; // int(19.5 * 1024 * 1024)

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_DETAILS_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    Nvenc,
    X264,
}

impl Encoder {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nvenc => "NVENC",
            Self::X264 => "x264",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CoreError {
    TooLong,
    InputMissing(PathBuf),
    SameFile(PathBuf),
    ProbeFailed(String),
    FfmpegFailed { code: Option<i32>, details: String },
    Io(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => {
                write!(
                    f,
                    "Video is too long for the current file size / audio budget"
                )
            }
            Self::InputMissing(path) => write!(f, "Input file not found: {}", path.display()),
            Self::SameFile(path) => write!(
                f,
                "Output must be a different file from the source: {}",
                path.display()
            ),
            Self::ProbeFailed(details) => write!(f, "Could not read video duration: {details}"),
            Self::FfmpegFailed { code, details } => match code {
                Some(code) => write!(f, "FFmpeg exited with code {code}: {details}"),
                None => write!(f, "FFmpeg failed: {details}"),
            },
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimRange {
    pub start: f64,
    pub end: f64,
}

impl TrimRange {
    pub fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

#[derive(Clone, Debug)]
pub struct EncodeOptions {
    pub target_mb: f64,
    pub audio_kbps: u32,
    pub encoder: Encoder,
    pub fast_mode: bool,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            target_mb: TARGET_FILESIZE_MB,
            audio_kbps: AUDIO_BITRATE_KBPS,
            encoder: Encoder::X264,
            fast_mode: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CommandPlan {
    pub command: Vec<OsString>,
    pub video_kbps: f64,
}

impl CommandPlan {
    pub fn output(&self) -> Option<&OsStr> {
        self.command.last().map(OsString::as_os_str)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
pub enum RunOutcome {
    Done { size_mb: f64 },
    Cancelled,
    Failed { code: Option<i32>, details: String },
}

pub fn calculate_video_bitrate(duration: f64, target_mb: f64, audio_kbps: u32) -> f64 {
    if duration <= 0.0 {
        return 0.0;
    }
    let target_total_kbps = (target_mb * 8.0 * 1024.0) / duration;
    target_total_kbps - audio_kbps as f64
}

pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).trunc() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours} h {minutes} min")
    } else if minutes > 0 {
        format!("{minutes} min {secs} sec")
    } else {
        format!("{secs} sec")
    }
}

/// Turns an FFmpeg progress line (`time=HH:MM:SS.ms`) into seconds.
pub fn parse_ffmpeg_time(line: &str) -> Option<f64> {
    let bytes = line.as_bytes();
    let mut search_from = 0;
    while let Some(relative) = find_subslice(&bytes[search_from..], b"time=") {
        let start = search_from + relative + 5;
        let mut end = start;
        while end < bytes.len() && is_time_char(bytes[end]) {
            end += 1;
        }
        if end > start {
            return match line.get(start..end) {
                Some(captured) => parse_captured_time(captured),
                None => None,
            };
        }
        search_from += relative + 1;
    }
    None
}

fn parse_captured_time(captured: &str) -> Option<f64> {
    let parts: Vec<&str> = captured.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => Some(
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.parse::<f64>().ok()?,
        ),
        [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
        [s] => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn is_time_char(byte: u8) -> bool {
    byte.is_ascii_digit() || byte == b':' || byte == b'.'
}

pub fn should_copy_source(input: &Path) -> bool {
    fs::metadata(input)
        .map(|meta| meta.len() <= COPY_MAX_BYTES)
        .unwrap_or(false)
}

/// Default MP4 output: `{stem}_compressed_19mb.mp4` in `output_dir` when that folder exists,
/// otherwise next to the source. The GUI passes its remembered Save-to folder; the CLI passes `None`.
pub fn default_output_path(input: &Path, output_dir: Option<&Path>) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".to_string());
    let file_name = format!("{stem}_compressed_19mb.mp4");
    if let Some(dir) = output_dir.filter(|dir| dir.is_dir()) {
        return dir.join(file_name);
    }
    match input.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(file_name),
        _ => PathBuf::from(file_name),
    }
}

/// Per-user GUI settings file (`%APPDATA%\BornCompress\settings.json`).
fn settings_file() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    if appdata.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(appdata)
            .join("BornCompress")
            .join("settings.json"),
    )
}

type Settings = serde_json::Map<String, serde_json::Value>;

/// Missing or damaged settings read as empty.
fn read_settings(settings: &Path) -> Settings {
    fs::read_to_string(settings)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Changes some settings and keeps the others.
fn update_settings(settings: &Path, edit: impl FnOnce(&mut Settings)) -> Result<(), CoreError> {
    if let Some(parent) = settings.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut values = read_settings(settings);
    edit(&mut values);
    fs::write(settings, serde_json::Value::Object(values).to_string())?;
    Ok(())
}

fn read_default_output_dir(settings: &Path) -> Option<PathBuf> {
    let values = read_settings(settings);
    let dir = PathBuf::from(values.get("default_output_dir")?.as_str()?);
    dir.is_dir().then_some(dir)
}

fn write_default_output_dir(settings: &Path, dir: &Path) -> Result<(), CoreError> {
    update_settings(settings, |values| {
        values.insert(
            "default_output_dir".to_string(),
            dir.to_string_lossy().into(),
        );
    })
}

/// Playback volume of the Trim preview. It never changes the compressed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimVolume {
    /// 0 to 100.
    pub percent: u8,
    pub muted: bool,
}

impl Default for TrimVolume {
    fn default() -> Self {
        Self {
            percent: 100,
            muted: false,
        }
    }
}

impl TrimVolume {
    pub fn is_silent(self) -> bool {
        self.muted || self.percent == 0
    }

    /// Picking a level also unmutes.
    pub fn with_level(self, percent: f64) -> Self {
        Self {
            percent: percent.round().clamp(0.0, 100.0) as u8,
            muted: false,
        }
    }

    /// Unmuting at level 0 goes to half volume so that sound comes back.
    pub fn toggled(self) -> Self {
        if !self.is_silent() {
            return Self {
                muted: true,
                ..self
            };
        }
        Self {
            percent: if self.percent == 0 { 50 } else { self.percent },
            muted: false,
        }
    }
}

fn read_trim_volume(settings: &Path) -> TrimVolume {
    let values = read_settings(settings);
    let default = TrimVolume::default();
    TrimVolume {
        percent: values
            .get("trim_volume")
            .and_then(serde_json::Value::as_u64)
            .map_or(default.percent, |percent| percent.min(100) as u8),
        muted: values
            .get("trim_muted")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(default.muted),
    }
}

fn write_trim_volume(settings: &Path, volume: TrimVolume) -> Result<(), CoreError> {
    update_settings(settings, |values| {
        values.insert("trim_volume".to_string(), volume.percent.into());
        values.insert("trim_muted".to_string(), volume.muted.into());
    })
}

/// Volume last used in the Trim preview.
pub fn load_trim_volume() -> TrimVolume {
    settings_file().map_or_else(TrimVolume::default, |path| read_trim_volume(&path))
}

/// Remembers the Trim preview volume for later GUI runs (best effort).
pub fn remember_trim_volume(volume: TrimVolume) -> Result<(), CoreError> {
    settings_file().map_or(Ok(()), |path| write_trim_volume(&path, volume))
}

/// Folder last chosen in the GUI Save dialog; ignored when it no longer exists.
pub fn load_default_output_dir() -> Option<PathBuf> {
    settings_file().and_then(|path| read_default_output_dir(&path))
}

/// Remembers the folder of a Save-to path for later GUI runs (best effort).
pub fn remember_output_dir(output: &Path) -> Result<(), CoreError> {
    let Some(dir) = output.parent().filter(|dir| !dir.as_os_str().is_empty()) else {
        return Ok(());
    };
    let Some(settings) = settings_file() else {
        return Ok(());
    };
    write_default_output_dir(&settings, dir)
}

/// Removes an unfinished output; retries briefly because FFmpeg may still hold the handle.
pub fn remove_partial_output(path: &Path) {
    if path.as_os_str().is_empty() {
        return;
    }
    for _ in 0..20 {
        match fs::remove_file(path) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Finds `ffmpeg.exe` beside the executable, else on `PATH`.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if let Some(ffmpeg) = find_ffmpeg_beside(&exe_dir) {
        return Some(ffmpeg);
    }
    probe_binary("ffmpeg")?;
    Some(PathBuf::from("ffmpeg"))
}

/// Checks a specific directory for `ffmpeg.exe`.
pub fn find_ffmpeg_beside(dir: &Path) -> Option<PathBuf> {
    let ffmpeg = dir.join("ffmpeg.exe");
    ffmpeg.is_file().then_some(ffmpeg)
}

fn probe_binary(name: &str) -> Option<()> {
    let mut command = hidden_command(OsStr::new(name));
    command
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .status()
        .ok()
        .filter(ExitStatus::success)
        .map(|_| ())
}

/// Reads the duration from `ffmpeg -i` output (`Duration: HH:MM:SS.cc`).
pub fn get_video_duration(ffmpeg: &Path, input: &Path) -> Result<f64, CoreError> {
    let output = hidden_command(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if let Some(duration) = parse_duration_line(&stderr)
        && duration.is_finite()
        && duration > 0.0
    {
        return Ok(duration);
    }
    let tail: String = stderr
        .trim()
        .chars()
        .rev()
        .take(600)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    Err(CoreError::ProbeFailed(tail))
}

/// Parses the first `Duration: HH:MM:SS.ss` line from FFmpeg metadata output.
pub fn parse_duration_line(text: &str) -> Option<f64> {
    for line in text.lines() {
        let Some(index) = line.find("Duration:") else {
            continue;
        };
        let rest = line[index + "Duration:".len()..].trim_start();
        let token = rest.split(',').next()?.trim();
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() == 3 {
            let hours = parts[0].parse::<f64>().ok()?;
            let minutes = parts[1].parse::<f64>().ok()?;
            let seconds = parts[2].parse::<f64>().ok()?;
            return Some(hours * 3600.0 + minutes * 60.0 + seconds);
        }
    }
    None
}

pub fn detect_h264_encoder(ffmpeg: &Path) -> Encoder {
    let forced =
        env_flag("BORNCOMPRESS_ENCODER", "BORNCODE_ENCODER").unwrap_or_else(|| "auto".to_string());
    detect_h264_encoder_with(ffmpeg, &forced)
}

/// Reads a new env var, falling back to the legacy name.
pub fn env_flag(primary: &str, legacy: &str) -> Option<String> {
    std::env::var(primary)
        .ok()
        .or_else(|| std::env::var(legacy).ok())
}

pub fn detect_h264_encoder_with(ffmpeg: &Path, forced: &str) -> Encoder {
    match forced.to_ascii_lowercase().as_str() {
        "nvenc" | "h264_nvenc" => return Encoder::Nvenc,
        "x264" | "libx264" => return Encoder::X264,
        _ => {}
    }
    if let Some(cached) = encoder_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(ffmpeg)
    {
        return *cached;
    }
    let encoder = if nvenc_probe_succeeds(ffmpeg) {
        Encoder::Nvenc
    } else {
        Encoder::X264
    };
    encoder_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(ffmpeg.to_path_buf(), encoder);
    encoder
}

fn encoder_cache() -> &'static Mutex<HashMap<PathBuf, Encoder>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Encoder>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn nvenc_probe_succeeds(ffmpeg: &Path) -> bool {
    let mut command = hidden_command(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:s=256x144:r=1",
            "-frames:v",
            "1",
            "-c:v",
            "h264_nvenc",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

pub fn build_ffmpeg_command(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    duration: f64,
    options: &EncodeOptions,
    trim: Option<TrimRange>,
) -> Result<CommandPlan, CoreError> {
    let video_kbps = calculate_video_bitrate(duration, options.target_mb, options.audio_kbps);
    if video_kbps <= 0.0 {
        return Err(CoreError::TooLong);
    }
    let bitrate = format!("{}k", video_kbps.trunc() as i64);
    let mut command: Vec<OsString> = Vec::new();
    command.push(ffmpeg.as_os_str().to_owned());
    command.push("-y".into());
    if let Some(trim) = trim {
        let start = format!("{:.3}", trim.start.max(0.0));
        command.push("-ss".into());
        command.push(start.into());
    }
    command.push("-i".into());
    command.push(input.as_os_str().to_owned());
    if let Some(trim) = trim {
        let duration = format!("{:.3}", trim.duration());
        command.push("-t".into());
        command.push(duration.into());
    }
    match options.encoder {
        Encoder::Nvenc => command.extend(
            [
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p1",
                "-rc",
                "vbr",
                "-tune",
                "hq",
                "-b:v",
                bitrate.as_str(),
            ]
            .map(OsString::from),
        ),
        Encoder::X264 => command.extend(
            [
                "-c:v",
                "libx264",
                "-preset",
                "faster",
                "-b:v",
                bitrate.as_str(),
            ]
            .map(OsString::from),
        ),
    }
    if options.fast_mode {
        command.extend(
            [
                "-vf",
                "scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease",
                "-r",
                "30",
            ]
            .map(OsString::from),
        );
    } else {
        command.extend(["-fps_mode", "passthrough"].map(OsString::from));
    }
    command.extend(["-pix_fmt", "yuv420p"].map(OsString::from));
    command.extend(["-c:a", "aac", "-b:a"].map(OsString::from));
    command.push(format!("{}k", options.audio_kbps).into());
    command.push(output.as_os_str().to_owned());
    Ok(CommandPlan {
        command,
        video_kbps,
    })
}

/// Copies an already-small MP4 unchanged, or remuxes other containers into MP4.
pub fn copy_or_remux(ffmpeg: &Path, input: &Path, output: &Path) -> bool {
    let is_mp4 = input
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
    if is_mp4 {
        return fs::copy(input, output).is_ok();
    }
    let result = hidden_command(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(input)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(output)
        .stdin(Stdio::null())
        .output();
    let ok = matches!(result, Ok(output) if output.status.success());
    if !ok {
        remove_partial_output(output);
    }
    ok
}

pub fn same_file_path(input: &Path, output: &Path) -> bool {
    if input == output {
        return true;
    }
    match (fs::canonicalize(input), fs::canonicalize(output)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Extracts one JPEG preview frame at `time_secs` for the trim view.
pub fn extract_frame(
    ffmpeg: &Path,
    input: &Path,
    time_secs: f64,
    output: &Path,
    filter: &str,
) -> Result<(), CoreError> {
    let seek = format!("{:.3}", time_secs.max(0.0));
    let output_result = hidden_command(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-ss"])
        .arg(&seek)
        .arg("-i")
        .arg(input)
        .args(["-frames:v", "1", "-vf", filter, "-q:v", "4"])
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()?;
    if output_result.status.success() && output.is_file() {
        Ok(())
    } else {
        let details = String::from_utf8_lossy(&output_result.stderr)
            .trim()
            .to_string();
        Err(CoreError::FfmpegFailed {
            code: output_result.status.code(),
            details,
        })
    }
}

/// Runs FFmpeg, parses progress from stderr, and cleans up partial output on failure/cancel.
pub fn run_ffmpeg(
    command: &[OsString],
    output: &Path,
    duration: f64,
    cancel: &CancelFlag,
    mut on_progress: impl FnMut(u32),
) -> RunOutcome {
    if cancel.is_cancelled() {
        return RunOutcome::Cancelled;
    }
    let Some((program, args)) = command.split_first() else {
        return RunOutcome::Failed {
            code: None,
            details: "Empty FFmpeg command".to_string(),
        };
    };
    let mut child = match hidden_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return RunOutcome::Failed {
                code: None,
                details: error.to_string(),
            };
        }
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return RunOutcome::Failed {
            code: None,
            details: "FFmpeg stderr pipe unavailable".to_string(),
        };
    };

    let child = Arc::new(Mutex::new(child));
    let finished = Arc::new(AtomicBool::new(false));
    let watcher = {
        let child = Arc::clone(&child);
        let finished = Arc::clone(&finished);
        let cancel = cancel.clone();
        thread::spawn(move || {
            while !finished.load(Ordering::SeqCst) {
                if cancel.is_cancelled() {
                    let mut guard = child.lock().unwrap_or_else(|error| error.into_inner());
                    let _ = guard.kill();
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
        })
    };

    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    let mut tail: Vec<u8> = Vec::new();
    let mut last_percent: Option<u32> = None;
    // FFmpeg separates progress updates with '\r' and log lines with '\n'.
    let mut handle_line = |segment: &[u8]| {
        if segment.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(segment);
        if let Some(seconds) = parse_ffmpeg_time(&text)
            && duration > 0.0
        {
            let percent = ((seconds / duration) * 100.0).clamp(0.0, 100.0) as u32;
            if last_percent != Some(percent) {
                last_percent = Some(percent);
                on_progress(percent);
            }
        }
        tail.extend_from_slice(segment);
        tail.push(b'\n');
        if tail.len() > MAX_DETAILS_BYTES {
            let excess = tail.len() - MAX_DETAILS_BYTES;
            tail.drain(..excess);
        }
    };
    loop {
        line.clear();
        match reader.read_until(b'\r', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                for segment in line.split(|&byte| byte == b'\n') {
                    handle_line(segment);
                }
            }
        }
    }
    // Flush a final chunk that did not end in '\r'.
    for segment in line.split(|&byte| byte == b'\n') {
        handle_line(segment);
    }

    finished.store(true, Ordering::SeqCst);
    let _ = watcher.join();
    let status = {
        let mut guard = child.lock().unwrap_or_else(|error| error.into_inner());
        guard.wait()
    };

    if cancel.is_cancelled() {
        remove_partial_output(output);
        return RunOutcome::Cancelled;
    }

    let details = String::from_utf8_lossy(&tail).trim().to_string();
    match status {
        Ok(status) if status.success() => match fs::metadata(output) {
            Ok(meta) => RunOutcome::Done {
                size_mb: meta.len() as f64 / (1024.0 * 1024.0),
            },
            Err(error) => {
                remove_partial_output(output);
                RunOutcome::Failed {
                    code: status.code(),
                    details: format!("Output file missing after encode: {error}"),
                }
            }
        },
        Ok(status) => {
            remove_partial_output(output);
            RunOutcome::Failed {
                code: status.code(),
                details,
            }
        }
        Err(error) => {
            remove_partial_output(output);
            RunOutcome::Failed {
                code: None,
                details: error.to_string(),
            }
        }
    }
}

fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected} ± {tolerance}, got {actual}"
        );
    }

    #[test]
    fn bitrate_matches_python_examples() {
        approx(
            calculate_video_bitrate(60.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS),
            2356.9067,
            30.0,
        );
        approx(
            calculate_video_bitrate(30.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS),
            4841.8133,
            60.0,
        );
        assert!(calculate_video_bitrate(1200.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS) < 0.0);
        assert!(calculate_video_bitrate(10000.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS) < 0.0);
        approx(
            calculate_video_bitrate(60.0, 25.0, AUDIO_BITRATE_KBPS),
            (25.0 * 8.0 * 1024.0) / 60.0 - 128.0,
            0.001,
        );
        approx(
            calculate_video_bitrate(60.0, TARGET_FILESIZE_MB, 192),
            (TARGET_FILESIZE_MB * 8.0 * 1024.0) / 60.0 - 192.0,
            0.001,
        );
    }

    #[test]
    fn bitrate_ranges_by_duration() {
        for (duration, low, high) in [
            (30.0, 4700.0, 5000.0),
            (60.0, 2250.0, 2450.0),
            (120.0, 1050.0, 1180.0),
            (300.0, 330.0, 410.0),
            (600.0, 95.0, 145.0),
        ] {
            let value = calculate_video_bitrate(duration, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS);
            assert!(value >= low && value <= high, "{duration}s -> {value}");
        }
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(45.0), "45 sec");
        assert_eq!(format_duration(125.0), "2 min 5 sec");
        assert_eq!(format_duration(3723.0), "1 h 2 min");
    }

    #[test]
    fn parses_progress_times() {
        approx(
            parse_ffmpeg_time("frame=  100 fps= 25 time=00:01:05.04 bitrate= 900kbits/s").unwrap(),
            65.04,
            0.001,
        );
        approx(
            parse_ffmpeg_time("time=01:30.5 bitrate= 500kbits/s").unwrap(),
            90.5,
            0.001,
        );
        approx(
            parse_ffmpeg_time("time=45.2 bitrate= 500kbits/s").unwrap(),
            45.2,
            0.001,
        );
        approx(
            parse_ffmpeg_time("time=01:02:03.5 speed=1.2x").unwrap(),
            3723.5,
            0.001,
        );
        assert_eq!(parse_ffmpeg_time("Stream #0:0: Video: h264, yuv420p"), None);
        assert_eq!(parse_ffmpeg_time(""), None);
        assert_eq!(parse_ffmpeg_time("time=abc time=1.5"), Some(1.5));
        assert_eq!(parse_ffmpeg_time("time=.:."), None);
    }

    #[test]
    fn string_cases_match_the_python_recording() {
        let raw = include_str!("../tests/cases.jsonl");
        let mut total = 0;
        let mut string_cases = 0;
        for line in raw.lines().filter(|line| !line.trim().is_empty()) {
            total += 1;
            let case: serde_json::Value = serde_json::from_str(line).unwrap();
            let Some(input) = case["args"][0].as_str() else {
                continue;
            };
            string_cases += 1;
            let expected = if case.get("error").is_some() {
                // The Python version raises on malformed numbers; a real FFmpeg line is ignored.
                None
            } else {
                match case.get("ok") {
                    Some(serde_json::Value::Number(number)) => number.as_f64(),
                    Some(serde_json::Value::Object(map)) => map
                        .get("$float")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|text| text.parse::<f64>().ok()),
                    _ => None,
                }
            };
            let actual = parse_ffmpeg_time(input);
            match (actual, expected) {
                (Some(a), Some(e)) => approx(a, e, 1e-9),
                (None, None) => {}
                other => panic!("case {input:?}: {other:?}"),
            }
        }
        assert_eq!(total, 43);
        assert!(
            string_cases >= 30,
            "expected most recorded cases to be strings"
        );
    }

    #[test]
    fn build_command_x264_structure() {
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            60.0,
            &EncodeOptions::default(),
            None,
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let expected_kbps =
            calculate_video_bitrate(60.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS).trunc() as i64;
        assert_eq!(command[0], "ffmpeg");
        assert!(command.contains(&"in.mp4".to_string()));
        assert_eq!(command.last().unwrap(), "out.mp4");
        assert!(command.contains(&"libx264".to_string()));
        let preset = command.iter().position(|arg| arg == "-preset").unwrap();
        assert_eq!(command[preset + 1], "faster");
        assert!(command.contains(&format!("{expected_kbps}k")));
        let fps_mode = command.iter().position(|arg| arg == "-fps_mode").unwrap();
        assert_eq!(command[fps_mode + 1], "passthrough");
        let pix_fmt = command.iter().position(|arg| arg == "-pix_fmt").unwrap();
        assert_eq!(command[pix_fmt + 1], "yuv420p");
    }

    #[test]
    fn build_command_nvenc_and_fast_mode() {
        let options = EncodeOptions {
            encoder: Encoder::Nvenc,
            fast_mode: true,
            ..EncodeOptions::default()
        };
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            60.0,
            &options,
            None,
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(command.contains(&"h264_nvenc".to_string()));
        let preset = command.iter().position(|arg| arg == "-preset").unwrap();
        assert_eq!(command[preset + 1], "p1");
        assert!(!command.contains(&"libx264".to_string()));
        let vf = command.iter().position(|arg| arg == "-vf").unwrap();
        assert_eq!(
            command[vf + 1],
            "scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease"
        );
        let rate = command.iter().position(|arg| arg == "-r").unwrap();
        assert_eq!(command[rate + 1], "30");
        assert!(!command.contains(&"-fps_mode".to_string()));
        assert!(command.contains(&"yuv420p".to_string()));
    }

    #[test]
    fn build_command_rejects_too_long_video() {
        let error = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            10000.0,
            &EncodeOptions::default(),
            None,
        )
        .unwrap_err();
        assert_eq!(error, CoreError::TooLong);
        assert!(error.to_string().contains("too long"));
    }

    #[test]
    fn build_command_accepts_custom_target_and_audio() {
        let options = EncodeOptions {
            target_mb: 25.0,
            audio_kbps: 192,
            ..EncodeOptions::default()
        };
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            10.0,
            &options,
            Some(TrimRange {
                start: 12.5,
                end: 22.5,
            }),
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let expected = calculate_video_bitrate(10.0, 25.0, 192).trunc() as i64;
        assert!(command.contains(&format!("{expected}k")));
        assert!(command.contains(&"192k".to_string()));
        let ss = command.iter().position(|arg| arg == "-ss").unwrap();
        assert_eq!(command[ss + 1], "12.500");
        let input = command.iter().position(|arg| arg == "-i").unwrap();
        assert!(ss < input);
        let t = command.iter().position(|arg| arg == "-t").unwrap();
        assert_eq!(command[t + 1], "10.000");
        assert!(input < t);
    }

    #[test]
    fn parses_ffmpeg_duration_lines() {
        let text = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':\n  Duration: 00:01:05.04, start: 0.000000, bitrate: 1234 kb/s";
        assert_eq!(parse_duration_line(text), Some(65.04));
        let long = "  Duration: 01:02:03.50, start: 0.0";
        assert_eq!(parse_duration_line(long), Some(3723.5));
        assert_eq!(parse_duration_line("  Duration: N/A, start: 0.0"), None);
        assert_eq!(parse_duration_line("no metadata"), None);
    }

    #[test]
    fn finds_ffmpeg_beside_executable() {
        let dir = temp_dir("discover");
        assert_eq!(find_ffmpeg_beside(&dir), None);
        let ffmpeg = dir.join("ffmpeg.exe");
        fs::write(&ffmpeg, b"fake").unwrap();
        assert_eq!(find_ffmpeg_beside(&dir), Some(ffmpeg));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encoder_override_skips_detection() {
        assert_eq!(
            detect_h264_encoder_with(Path::new("missing-ffmpeg"), "x264"),
            Encoder::X264
        );
        assert_eq!(
            detect_h264_encoder_with(Path::new("missing-ffmpeg"), "nvenc"),
            Encoder::Nvenc
        );
        assert_eq!(
            detect_h264_encoder_with(Path::new("missing-ffmpeg"), "auto"),
            Encoder::X264
        );
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "borncompress-core-{name}-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copy_threshold_and_mp4_copy() {
        let dir = temp_dir("copy");
        let small = dir.join("small.mp4");
        fs::write(&small, b"video-bytes").unwrap();
        assert!(should_copy_source(&small));
        let output = dir.join("out.mp4");
        assert!(copy_or_remux(Path::new("ffmpeg"), &small, &output));
        assert_eq!(fs::read(&output).unwrap(), b"video-bytes");

        let large = dir.join("large.mp4");
        let file = fs::File::create(&large).unwrap();
        file.set_len(COPY_MAX_BYTES + 1).unwrap();
        assert!(!should_copy_source(&large));
        assert!(!copy_or_remux(
            Path::new("missing-ffmpeg"),
            &dir.join("missing.mkv"),
            &dir.join("x.mp4")
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_remux_removes_partial_output() {
        let dir = temp_dir("remux");
        let input = dir.join("small.mkv");
        fs::write(&input, b"data").unwrap();
        let output = dir.join("out.mp4");
        fs::write(&output, b"partial").unwrap();
        assert!(!copy_or_remux(Path::new("missing-ffmpeg"), &input, &output));
        assert!(!output.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_partial_handles_missing_and_existing_files() {
        let dir = temp_dir("cleanup");
        remove_partial_output(&dir.join("missing.mp4"));
        let path = dir.join("partial.mp4");
        fs::write(&path, b"data").unwrap();
        remove_partial_output(&path);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_and_output_name() {
        assert_eq!(TARGET_FILESIZE_MB, 18.2);
        assert_eq!(COPY_MAX_BYTES, 20_447_232);
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), None),
            PathBuf::from(r"C:\videos\clip_compressed_19mb.mp4")
        );
        assert_eq!(
            default_output_path(Path::new("clip.mov"), None),
            PathBuf::from("clip_compressed_19mb.mp4")
        );
    }

    #[test]
    fn settings_remember_output_dir_and_fallback() {
        let dir = temp_dir("settings");
        let settings = dir.join("nested").join("settings.json");
        let chosen = dir.join("exports");
        fs::create_dir_all(&chosen).unwrap();
        assert_eq!(read_default_output_dir(&settings), None);
        write_default_output_dir(&settings, &chosen).unwrap();
        assert_eq!(read_default_output_dir(&settings), Some(chosen.clone()));
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), Some(&chosen)),
            chosen.join("clip_compressed_19mb.mp4")
        );
        fs::remove_dir_all(&chosen).unwrap();
        assert_eq!(read_default_output_dir(&settings), None);
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), Some(&chosen)),
            PathBuf::from(r"C:\videos\clip_compressed_19mb.mp4")
        );
        fs::write(&settings, b"not json").unwrap();
        assert_eq!(read_default_output_dir(&settings), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_keep_volume_and_output_dir_together() {
        let dir = temp_dir("settings-volume");
        let settings = dir.join("settings.json");
        assert_eq!(read_trim_volume(&settings), TrimVolume::default());
        let quiet = TrimVolume {
            percent: 35,
            muted: true,
        };
        write_default_output_dir(&settings, &dir).unwrap();
        write_trim_volume(&settings, quiet).unwrap();
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        write_default_output_dir(&settings, &dir).unwrap();
        assert_eq!(read_trim_volume(&settings), quiet);
        fs::write(&settings, r#"{"trim_volume":900,"trim_muted":"yes"}"#).unwrap();
        assert_eq!(read_trim_volume(&settings), TrimVolume::default());
        fs::write(&settings, b"not json").unwrap();
        write_trim_volume(&settings, quiet).unwrap();
        assert_eq!(read_trim_volume(&settings), quiet);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trim_volume_levels_and_mute() {
        let volume = TrimVolume::default().with_level(40.4);
        assert_eq!((volume.percent, volume.muted), (40, false));
        let muted = volume.toggled();
        assert!(muted.is_silent());
        assert_eq!(muted.toggled(), volume);
        assert_eq!(muted.with_level(60.0).percent, 60);
        assert!(!muted.with_level(60.0).is_silent());
        let zero = volume.with_level(-5.0);
        assert!(zero.is_silent());
        assert_eq!(zero.toggled().percent, 50);
    }
}
