//! Encode benchmark: compare every faster-than-medium FFmpeg path.
//!
//! Reference clip: 20 s, 1920x1080, 30 fps, testsrc2 plus temporal/spatial noise
//! (so the encoder has real detail to spend bits on). The target bitrate is the
//! same formula the app uses for an 18.2 MB output.
//!
//! Run from the repository root:
//!
//!     cargo run --release -p borncode-bench --bin encode-bench
//!
//! Writes bench/results.json and bench/RESULTS.md.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde_json::{Value, json};

const DURATION: f64 = 20.0;
const FPS: u32 = 30;
const TARGET_MB: f64 = 18.2;
const AUDIO_KBPS: u32 = 128;
const VMAF_SECONDS: u32 = 8;

struct Config {
    key: &'static str,
    label: &'static str,
    video_args: &'static [&'static str],
    note: &'static str,
}

const CONFIGS: &[Config] = &[
    Config {
        key: "x264_medium",
        label: "x264 medium (old default)",
        video_args: &["-c:v", "libx264", "-preset", "medium"],
        note: "baseline",
    },
    Config {
        key: "x264_fast",
        label: "x264 fast",
        video_args: &["-c:v", "libx264", "-preset", "fast"],
        note: "",
    },
    Config {
        key: "x264_faster",
        label: "x264 faster (current default)",
        video_args: &["-c:v", "libx264", "-preset", "faster"],
        note: "",
    },
    Config {
        key: "x264_veryfast",
        label: "x264 veryfast",
        video_args: &["-c:v", "libx264", "-preset", "veryfast"],
        note: "",
    },
    Config {
        key: "x264_superfast",
        label: "x264 superfast",
        video_args: &["-c:v", "libx264", "-preset", "superfast"],
        note: "",
    },
    Config {
        key: "x264_ultrafast",
        label: "x264 ultrafast",
        video_args: &["-c:v", "libx264", "-preset", "ultrafast"],
        note: "",
    },
    Config {
        key: "x264_720p",
        label: "x264 medium @ 720p",
        video_args: &[
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-vf",
            "scale=-2:720",
        ],
        note: "lower resolution",
    },
    Config {
        key: "nvenc_p7",
        label: "NVENC p7 (best quality)",
        video_args: &[
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p7",
            "-rc",
            "vbr",
            "-tune",
            "hq",
        ],
        note: "GTX 1650",
    },
    Config {
        key: "nvenc_p5",
        label: "NVENC p5 (balanced)",
        video_args: &[
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p5",
            "-rc",
            "vbr",
            "-tune",
            "hq",
        ],
        note: "GTX 1650",
    },
    Config {
        key: "nvenc_p1",
        label: "NVENC p1 (fastest)",
        video_args: &[
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p1",
            "-rc",
            "vbr",
            "-tune",
            "hq",
        ],
        note: "GTX 1650",
    },
    Config {
        key: "nvenc_720p",
        label: "NVENC p5 @ 720p",
        video_args: &[
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p5",
            "-rc",
            "vbr",
            "-tune",
            "hq",
            "-vf",
            "scale=-2:720",
        ],
        note: "GTX 1650 + lower resolution",
    },
];

struct BenchPaths {
    root: PathBuf,
    bench: PathBuf,
    out: PathBuf,
    reference: PathBuf,
    small: PathBuf,
    ffmpeg: PathBuf,
}

impl BenchPaths {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.."));
        let bench = root.join("bench");
        let out = bench.join("out");
        let reference = bench.join("reference.mp4");
        let small = bench.join("small.mp4");
        let ffmpeg = root.join("ffmpeg.exe");
        Self {
            root,
            bench,
            out,
            reference,
            small,
            ffmpeg,
        }
    }
}

fn run(command: &mut Command, cwd: Option<&Path>) -> std::process::Output {
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command.output().expect("failed to launch process")
}

fn make_reference(paths: &BenchPaths) {
    if paths.reference.exists() {
        return;
    }
    println!("Generating 20 s 1080p reference clip ...");
    let output = run(
        Command::new(&paths.ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("testsrc2=size=1920x1080:rate={FPS}"),
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                &DURATION.to_string(),
                "-vf",
                "noise=alls=10:allf=t+u",
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "16",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
            ])
            .arg(&paths.reference),
        None,
    );
    if !output.status.success() {
        panic!(
            "reference generation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn make_small(paths: &BenchPaths) {
    if paths.small.exists() {
        return;
    }
    println!("Generating a small already-under-20MB clip ...");
    let output = run(
        Command::new(&paths.ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                "5",
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "30",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
            ])
            .arg(&paths.small),
        None,
    );
    if !output.status.success() {
        panic!(
            "small clip generation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn vmaf(paths: &BenchPaths, dist: &Path, reference: &Path, log_name: &str) -> Option<f64> {
    let filter = format!(
        "[0:v]scale=1920:1080:flags=bicubic,format=yuv420p[dist];\
         [1:v]scale=1920:1080:flags=bicubic,format=yuv420p[ref];\
         [dist][ref]libvmaf=log_path={log_name}:log_fmt=json"
    );
    let result = run(
        Command::new(&paths.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(dist)
            .arg("-i")
            .arg(reference)
            .args([
                "-lavfi",
                &filter,
                "-t",
                &VMAF_SECONDS.to_string(),
                "-an",
                "-f",
                "null",
                "NUL",
            ]),
        Some(&paths.out),
    );
    let log_path = paths.out.join(log_name);
    if !result.status.success() || !log_path.exists() {
        return None;
    }
    let data: Value = serde_json::from_str(&fs::read_to_string(log_path).ok()?).ok()?;
    data["pooled_metrics"]["vmaf"]["mean"].as_f64()
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn main() {
    let paths = BenchPaths::new();
    let video_kbps = borncompress_core::calculate_video_bitrate(DURATION, TARGET_MB, AUDIO_KBPS);
    let frames = (DURATION * f64::from(FPS)).round() as u32;

    if !paths.ffmpeg.exists() {
        eprintln!("ffmpeg not found at {}", paths.ffmpeg.display());
        std::process::exit(2);
    }
    fs::create_dir_all(&paths.out).expect("create bench/out");
    make_reference(&paths);
    make_small(&paths);

    let mut results: Vec<Value> = Vec::new();
    for config in CONFIGS {
        let output = paths.out.join(format!("{}.mp4", config.key));
        let _ = fs::remove_file(&output);
        let mut command = Command::new(&paths.ffmpeg);
        command
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&paths.reference)
            .args(config.video_args)
            .args([
                "-b:v",
                &format!("{}k", video_kbps.trunc() as i64),
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "yuv420p",
            ])
            .args(["-c:a", "aac", "-b:a", &format!("{AUDIO_KBPS}k")])
            .arg(&output);
        println!("Encoding {} ...", config.label);
        let started = Instant::now();
        let result = command.output().expect("run ffmpeg");
        let elapsed = started.elapsed().as_secs_f64();
        if !result.status.success() || !output.exists() {
            let stderr = String::from_utf8_lossy(&result.stderr).trim().to_string();
            let tail: String = stderr
                .chars()
                .rev()
                .take(400)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            results.push(json!({
                "key": config.key,
                "label": config.label,
                "note": config.note,
                "error": tail,
            }));
            println!("  FAILED: {:?}", result.status.code());
            continue;
        }
        let size_mb =
            fs::metadata(&output).map(|meta| meta.len()).unwrap_or(0) as f64 / (1024.0 * 1024.0);
        let log_name = format!("{}.vmaf.json", config.key);
        let score = vmaf(&paths, &output, &paths.reference, &log_name);
        let relative_output = output
            .strip_prefix(&paths.root)
            .unwrap_or(&output)
            .display()
            .to_string();
        results.push(json!({
            "key": config.key,
            "label": config.label,
            "note": config.note,
            "seconds": round2(elapsed),
            "fps": round1(f64::from(frames) / elapsed),
            "size_mb": round2(size_mb),
            "vmaf": score.map(round2),
            "output": relative_output,
        }));
        println!(
            "  {:.1}s  {:.2} MB  VMAF={}",
            elapsed,
            size_mb,
            score.map_or_else(|| "None".to_string(), |value| format!("{value:.2}"))
        );
    }

    // Stream copy: only valid when the input already fits; measures the ceiling.
    let copy_output = paths.out.join("copy.mp4");
    let _ = fs::remove_file(&copy_output);
    let started = Instant::now();
    let copy_result = run(
        Command::new(&paths.ffmpeg)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&paths.small)
            .args(["-c", "copy"])
            .arg(&copy_output),
        None,
    );
    let copy_seconds = started.elapsed().as_secs_f64();
    if copy_result.status.success() && copy_output.exists() {
        let size_mb = fs::metadata(&copy_output)
            .map(|meta| meta.len())
            .unwrap_or(0) as f64
            / (1024.0 * 1024.0);
        results.push(json!({
            "key": "copy",
            "label": "stream copy (input already < 20MB)",
            "note": "no quality loss, size unchanged",
            "seconds": round2(copy_seconds),
            "size_mb": round2(size_mb),
            "vmaf": 100.0,
            "output": copy_output.strip_prefix(&paths.root).unwrap_or(&copy_output).display().to_string(),
        }));
    }

    let baseline = results
        .iter()
        .find(|item| item["key"] == "x264_medium")
        .and_then(|item| item["seconds"].as_f64());
    if let Some(baseline) = baseline {
        for item in &mut results {
            if let Some(seconds) = item["seconds"].as_f64() {
                item["speedup"] = json!(round2(baseline / seconds));
            }
        }
    }

    let document = json!({
        "reference": paths.reference.strip_prefix(&paths.root).unwrap_or(&paths.reference).display().to_string(),
        "duration": DURATION,
        "fps": FPS,
        "video_kbps": video_kbps.trunc() as i64,
        "target_mb": TARGET_MB,
        "results": results,
    });
    fs::write(
        paths.bench.join("results.json"),
        serde_json::to_string_pretty(&document).expect("serialize results"),
    )
    .expect("write results.json");

    write_markdown(
        &paths.bench.join("RESULTS.md"),
        &results,
        baseline,
        video_kbps,
    );
    println!("Wrote bench/results.json and bench/RESULTS.md");
}

fn write_markdown(path: &Path, results: &[Value], baseline: Option<f64>, video_kbps: f64) {
    let mut lines = vec![
        "# Encode benchmark".to_string(),
        String::new(),
        format!(
            "Reference: {DURATION:.0} s, 1920x1080, {FPS} fps, testsrc2 + noise. Target: {TARGET_MB} MB -> {} kbps video + {AUDIO_KBPS} kbps audio.",
            video_kbps.trunc() as i64
        ),
        String::new(),
        "| Path | Time | Speed vs medium | fps | Size | VMAF (8 s) | Note |".to_string(),
        "| --- | ---: | ---: | ---: | ---: | ---: | --- |".to_string(),
    ];
    for item in results {
        let label = item["label"].as_str().unwrap_or("");
        let note = item["note"].as_str().unwrap_or("");
        if item.get("error").is_some() {
            lines.push(format!("| {label} | failed | - | - | - | - | {note} |"));
            continue;
        }
        let speed = item["speedup"]
            .as_f64()
            .map_or_else(|| "-".to_string(), |value| format!("{value:.2}x"));
        let vmaf = item["vmaf"]
            .as_f64()
            .map_or_else(|| "-".to_string(), |value| format!("{value:.2}"));
        let fps = item["fps"]
            .as_f64()
            .map_or_else(|| "-".to_string(), |value| format!("{value:.1}"));
        lines.push(format!(
            "| {label} | {:.1} s | {speed} | {fps} | {:.2} MB | {vmaf} | {note} |",
            item["seconds"].as_f64().unwrap_or(0.0),
            item["size_mb"].as_f64().unwrap_or(0.0)
        ));
    }
    let _ = baseline;
    lines.extend([
        String::new(),
        "VMAF is computed on the first 8 seconds against the uncompressed-quality reference."
            .to_string(),
        "Stream copy is only valid when the source already fits under Discord's limit;".to_string(),
        "it does not reduce the file size.".to_string(),
        String::new(),
    ]);
    fs::write(path, lines.join("\n")).expect("write RESULTS.md");
}
