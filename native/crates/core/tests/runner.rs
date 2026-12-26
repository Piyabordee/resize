use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use borncompress_core::{
    CancelFlag, EncodeOptions, Encoder, RunOutcome, build_ffmpeg_command, copy_or_remux,
    detect_h264_encoder, extract_frame, get_video_duration, run_ffmpeg,
};

fn fake_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fake-ffmpeg"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "borncompress-it-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_input(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn video_duration_reads_ffmpeg_output() {
    let dir = temp_dir("duration");
    let input = write_input(&dir, "clip.mp4", "DURATION=65.04\n");
    let duration = get_video_duration(&fake_bin(), &input).unwrap();
    assert!((duration - 65.04).abs() < 1e-9);
    let bad = write_input(&dir, "bad.mp4", "not a video");
    assert!(get_video_duration(&fake_bin(), &bad).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nvenc_probe_success_selects_nvenc() {
    let dir = temp_dir("probe");
    let fake = dir.join("ffmpeg-probe.exe");
    // Copy the fake beside the test so cache keys stay unique per temp path.
    fs::copy(fake_bin(), &fake).unwrap();
    assert_eq!(detect_h264_encoder(&fake), Encoder::Nvenc);
    assert_eq!(
        detect_h264_encoder(&fake),
        Encoder::Nvenc,
        "second call uses the cache"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_ffmpeg_reports_progress_and_output_size() {
    let dir = temp_dir("progress");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\n");
    let output = dir.join("out.mp4");
    let plan = build_ffmpeg_command(
        &fake_bin(),
        &input,
        &output,
        10.0,
        &EncodeOptions::default(),
        None,
    )
    .unwrap();
    let percents = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&percents);
    let cancel = CancelFlag::new();
    let outcome = run_ffmpeg(&plan.command, &output, 10.0, &cancel, move |percent| {
        seen.lock().unwrap().push(percent);
    });
    match outcome {
        RunOutcome::Done { size_mb } => {
            let expected = fs::metadata(&output).unwrap().len() as f64 / (1024.0 * 1024.0);
            assert!((size_mb - expected).abs() < 1e-9);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    let percents = percents.lock().unwrap().clone();
    assert_eq!(percents, vec![0, 25, 50, 75, 100]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_ffmpeg_cancel_kills_child_and_removes_partial() {
    let dir = temp_dir("cancel");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\nSLEEP\n");
    let output = dir.join("out.mp4");
    let plan = build_ffmpeg_command(
        &fake_bin(),
        &input,
        &output,
        10.0,
        &EncodeOptions::default(),
        None,
    )
    .unwrap();
    let cancel = CancelFlag::new();
    let cancel_worker = cancel.clone();
    let output_worker = output.clone();
    let handle = thread::spawn(move || {
        run_ffmpeg(&plan.command, &output_worker, 10.0, &cancel_worker, |_| {})
    });
    // Wait until the fake has created the partial output.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !output.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(output.exists(), "fake should have started writing");
    // Give the stderr reader a moment to receive progress lines.
    thread::sleep(Duration::from_millis(120));
    cancel.cancel();
    let outcome = handle.join().unwrap();
    assert!(matches!(outcome, RunOutcome::Cancelled), "{outcome:?}");
    assert!(!output.exists(), "partial output must be removed");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_ffmpeg_failure_removes_partial_and_keeps_details() {
    let dir = temp_dir("failure");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\nFAIL\n");
    let output = dir.join("out.mp4");
    fs::write(&output, b"partial").unwrap();
    let plan = build_ffmpeg_command(
        &fake_bin(),
        &input,
        &output,
        10.0,
        &EncodeOptions::default(),
        None,
    )
    .unwrap();
    let cancel = CancelFlag::new();
    let outcome = run_ffmpeg(&plan.command, &output, 10.0, &cancel, |_| {});
    match outcome {
        RunOutcome::Failed { code, details } => {
            assert_eq!(code, Some(1));
            assert!(
                details.to_ascii_lowercase().contains("permission denied"),
                "details: {details}"
            );
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(!output.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remux_uses_fake_ffmpeg_and_cleans_up_on_failure() {
    let dir = temp_dir("remux");
    let input = write_input(&dir, "clip.mkv", "data");
    let output = dir.join("out.mp4");
    assert!(copy_or_remux(&fake_bin(), &input, &output));
    assert_eq!(fs::read(&output).unwrap(), b"remuxed");

    let failing = write_input(&dir, "fail.mkv", "FAIL");
    let failing_output = dir.join("fail.mp4");
    assert!(!copy_or_remux(&fake_bin(), &failing, &failing_output));
    assert!(!failing_output.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn extract_frame_writes_preview_and_reports_failures() {
    let dir = temp_dir("frame");
    let input = write_input(&dir, "clip.mp4", "DURATION=10\n");
    let output = dir.join("frame.jpg");
    assert!(extract_frame(&fake_bin(), &input, 2.5, &output, "scale=960:540").is_ok());
    assert_eq!(fs::read(&output).unwrap(), b"fake-jpeg");
    let bad = write_input(&dir, "bad.mp4", "FAIL\n");
    assert!(
        extract_frame(
            &fake_bin(),
            &bad,
            1.0,
            &dir.join("bad.jpg"),
            "scale=960:540"
        )
        .is_err()
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn encode_plan_uses_x264_command_with_fake_binaries() {
    let dir = temp_dir("plan");
    let input = write_input(&dir, "clip.mp4", "DURATION=60\n");
    let output = dir.join("out.mp4");
    let options = EncodeOptions {
        encoder: Encoder::X264,
        fast_mode: true,
        ..EncodeOptions::default()
    };
    let plan = build_ffmpeg_command(&fake_bin(), &input, &output, 60.0, &options, None).unwrap();
    let args: Vec<String> = plan
        .command
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert!(args.contains(&"-vf".to_string()));
    assert!(args.iter().any(|arg| arg.contains("min(1280,iw)")));
    assert_eq!(args.last().unwrap(), &output.to_string_lossy().into_owned());
    let _ = fs::remove_dir_all(&dir);
}
