use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use borncompress_core::{
    CancelFlag, EncodeOptions, MAX_WARN_DURATION_SECONDS, MIN_VIDEO_BITRATE_KBPS, RunOutcome,
    TargetSize, build_ffmpeg_command, copy_or_remux, default_output_path, detect_h264_encoder,
    env_flag, find_ffmpeg, format_duration, get_video_duration, remove_partial_output, run_ffmpeg,
    same_file_path, should_copy_source,
};

struct Args {
    input: Option<PathBuf>,
    fast: bool,
    yes: bool,
    target: TargetSize,
    help: bool,
    version: bool,
}

fn parse_args<I>(args: I) -> Args
where
    I: IntoIterator,
    I::Item: Into<std::ffi::OsString>,
{
    let mut parsed = Args {
        input: None,
        fast: env_flag("BORNCOMPRESS_FAST", "BORNCODE_FAST").is_some_and(|value| value == "1"),
        yes: false,
        target: TargetSize::Mb9,
        help: false,
        version: false,
    };
    for arg in args {
        let arg = arg.into();
        let text = arg.to_string_lossy();
        match text.as_ref() {
            "--fast" => parsed.fast = true,
            "--yes" | "-y" => parsed.yes = true,
            "--19mb" => parsed.target = TargetSize::Mb19,
            "--help" | "-h" => parsed.help = true,
            "--version" | "-V" => parsed.version = true,
            _ if text.starts_with("--") => {}
            _ if parsed.input.is_none() => parsed.input = Some(PathBuf::from(arg)),
            _ => {}
        }
    }
    parsed
}

fn usage() {
    println!("BornCompress CLI");
    println!("Usage: BornCompress-cli <video> [--fast] [--yes] [--19mb]");
    println!("  --fast     cap output at 720p / 30 fps");
    println!("  --yes      skip the over-5-minute confirmation");
    println!("  --19mb     compress to ~19 MB instead of ~9 MB");
    println!("  --version  print the version");
}

fn confirm_long_video(duration: f64, yes: bool) -> bool {
    if duration <= MAX_WARN_DURATION_SECONDS || yes {
        return true;
    }
    if !std::io::stdin().is_terminal() {
        println!(
            "Video is {} long; pass --yes to compress it without prompting.",
            format_duration(duration)
        );
        return false;
    }
    print!(
        "Video is {} long (over 5 min). Compress anyway? [y/N] ",
        format_duration(duration)
    );
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn main() {
    let args = parse_args(std::env::args_os().skip(1));
    if args.version {
        println!("BornCompress {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.help {
        usage();
        return;
    }
    let Some(input) = args.input else {
        usage();
        std::process::exit(1);
    };
    std::process::exit(run(&input, args.fast, args.yes, args.target));
}

fn run(input: &Path, fast: bool, yes: bool, target: TargetSize) -> i32 {
    let Some(ffmpeg) = find_ffmpeg() else {
        println!("FFmpeg not found");
        return 1;
    };
    let output = default_output_path(input, target);
    if !input.is_file() {
        println!("ERR: Input file not found: {}", input.display());
        return 2;
    }
    if same_file_path(input, &output) {
        println!("ERR: Output must be a different file from the source.");
        return 2;
    }

    if should_copy_source(input, target)
        && get_video_duration(&ffmpeg, input).is_ok()
        && copy_or_remux(&ffmpeg, input, &output)
    {
        match std::fs::metadata(&output) {
            Ok(meta) => {
                let mb = meta.len() as f64 / (1024.0 * 1024.0);
                println!(
                    "OK (copied, no re-encode): {} ({:.2} MB)",
                    output.display(),
                    mb
                );
                return 0;
            }
            Err(error) => {
                println!("ERR: {error}");
                return 2;
            }
        }
    }

    let duration = match get_video_duration(&ffmpeg, input) {
        Ok(duration) if duration > 0.0 && duration.is_finite() => duration,
        Ok(_) => {
            println!("ERR: Reported duration is zero.");
            return 2;
        }
        Err(error) => {
            println!("ERR: {error}");
            return 2;
        }
    };
    let encoder = detect_h264_encoder(&ffmpeg);
    let options = EncodeOptions {
        target_mb: target.target_mb(),
        encoder,
        fast_mode: fast,
        ..EncodeOptions::default()
    };
    let plan = match build_ffmpeg_command(&ffmpeg, input, &output, duration, &options, None) {
        Ok(plan) => plan,
        Err(error) => {
            println!("ERR: {error}");
            return 2;
        }
    };
    if plan.video_kbps < MIN_VIDEO_BITRATE_KBPS {
        println!(
            "[Warning] Very low video bitrate: {:.2} kbps",
            plan.video_kbps
        );
    }
    if !confirm_long_video(duration, yes) {
        println!("Cancelled: user declined a video over 5 minutes");
        return 1;
    }
    println!(
        "Encoder: {}{}",
        encoder.label(),
        if fast { " (fast 720p/30)" } else { "" }
    );

    let cancel = CancelFlag::new();
    match run_ffmpeg(&plan.command, &output, duration, &cancel, |_| {}) {
        RunOutcome::Done { size_mb } => {
            println!("OK: {} ({:.2} MB)", output.display(), size_mb);
            0
        }
        RunOutcome::Cancelled => {
            remove_partial_output(&output);
            println!("Compression cancelled");
            1
        }
        RunOutcome::Failed { code, details } => {
            remove_partial_output(&output);
            let message = if details.trim().is_empty() {
                match code {
                    Some(code) => format!("FFmpeg exited with code {code}"),
                    None => "FFmpeg failed".to_string(),
                }
            } else {
                details
            };
            println!("ERR: {message}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_positional_and_flags() {
        let parsed = parse_args(["clip.mp4", "--fast", "--yes", "--19mb"]);
        assert_eq!(parsed.input.as_deref(), Some(Path::new("clip.mp4")));
        assert!(parsed.fast);
        assert!(parsed.yes);
        assert_eq!(parsed.target, TargetSize::Mb19);
        assert!(!parsed.help);
        assert!(!parsed.version);
        assert_eq!(parse_args(["clip.mp4"]).target, TargetSize::Mb9);
    }

    #[test]
    fn help_and_version_flags() {
        let help = parse_args(["--help"]);
        assert!(help.help);
        assert!(help.input.is_none());
        let version = parse_args(["--version"]);
        assert!(version.version);
    }

    #[test]
    fn default_output_names() {
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), TargetSize::Mb9),
            PathBuf::from(r"C:\videos\clip_compressed_9mb.mp4")
        );
        assert_eq!(
            default_output_path(Path::new("clip.mov"), TargetSize::Mb9),
            PathBuf::from("clip_compressed_9mb.mp4")
        );
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), TargetSize::Mb19),
            PathBuf::from(r"C:\videos\clip_compressed_19mb.mp4")
        );
    }
}
