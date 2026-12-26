# Compression Workflow

> How the app trims, calculates bitrate, runs FFmpeg, and tracks progress.

---

## Overview

`borncompress-core` takes an input video (optionally a selected trim range), calculates the video
bitrate for the **selected clip length** to hit ~19 MB (18.2 MB target), runs one FFmpeg pass with
`-ss`/`-t` when trimmed, and reports progress with a cancel button. Full-length files up to 19.5 MiB
are copied or remuxed instead of encoded. The encoder is NVENC when available, otherwise x264
`faster`; Fast mode adds 720p/30. Cancelling or closing the window stops FFmpeg and removes the
unfinished output.

## Context Snapshot

- Target output: ~19MB (18.2 MB target, safety margin under Discord's 20 MB free limit); output named `{stem}_compressed_19mb.mp4`
- Single-pass encode; trimming happens in the same pass (`-ss` before `-i`, `-t` after `-i`)
- Encoder: NVENC p1 when available, x264 `faster` fallback; `-pix_fmt yuv420p` converts 10-bit/HDR sources to 8-bit H.264
- Inputs ≤ 19.5 MiB (`COPY_MAX_BYTES = 20_447_232`) and **no trim**: copy/remux once FFmpeg can read the duration (corrupt files report an error); a trimmed clip is always encoded
- H.264 video + AAC audio (128 kbps) in MP4
- `-fps_mode passthrough` for the source frame timing (Fast mode replaces it with `-vf` scale + `-r 30`)
- Bitrate calculation is approximate — output may vary 5–15%
- On very long, low-bitrate inputs NVENC may overshoot past 20 MB; `BORNCOMPRESS_ENCODER=x264` avoids it

## When to Read This

### Trigger

- Modifying the bitrate calculation, trim handling, or FFmpeg command
- Debugging compression errors or quality issues
- Adding new compression parameters

### Read With

- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]] — FFmpeg discovery, duration probe, trim/frame extraction
- `docs/reference/constants.md` [[docs/reference/constants]] — tunable constants and their impact
- `docs/architecture/structure.md` [[docs/architecture/structure]] — state machine and threading

## Flow

### Step 0: Trim (GUI, optional)

The Trim screen probes the source duration (`ffmpeg -hide_banner -i` → `Duration: HH:MM:SS.ss`),
opens the file in the Windows media player and lets the user pick `start`/`end` by dragging handles
(0.1 s steps). Playback covers only the selection. Files Windows can't play fall back to FFmpeg still
frames. Applying a non-full range stores `TrimRange { start, end }` on the input; selecting another
input or applying the full range clears it.

### Step 1: Input Checks and Copy Fast Path

- `same_file_path(input, output)` rejects saving over the source.
- If **no trim** and `should_copy_source(input)`: `copy_or_remux` copies MP4 unchanged or remuxes
  other containers (`-c copy -movflags +faststart`). The limit is 19.5 MiB (`COPY_MAX_BYTES`). If it
  fails, the flow falls through to encoding.

### Step 2: Duration Probe

```rust
let source_duration = get_video_duration(&ffmpeg, input)?;
// Runs: ffmpeg -hide_banner -i <input> (exits 1, metadata on stderr)
// parse_duration_line() reads: Duration: HH:MM:SS.ss
```

A trim range is clamped to the probed duration; `clip_duration = end - start`. The warning and
bitrate use `clip_duration`, so trimming a 10-minute video to 10 seconds skips the long-video
warning and encodes only the 10-second clip.

### Step 3: Bitrate

```text
target_total_kbps = (TARGET_FILESIZE_MB × 8 × 1024) ÷ clip_duration_seconds
video_kbps         = target_total_kbps - AUDIO_BITRATE_KBPS
```

**Example: 60-second clip** with the default 18.2 MB target
```text
target_total = (18.2 × 8 × 1024) ÷ 60 = 2484.91 kbps
video_kbps   = 2484.91 - 128 = 2356.91 kbps   (command uses 2356k)
```

### Step 4: Validate

| Condition | Result |
|-----------|--------|
| `video_kbps <= 0` | `CoreError::TooLong` — GUI InfoBar `Video is too long for 19 MB`; CLI `ERR:` exit 2 |
| `video_kbps < 64` | CLI prints `[Warning] Very low video bitrate: … kbps` |
| `video_kbps >= 64` | Proceed |

| Duration | Video Bitrate | Quality |
|----------|--------------|---------|
| 30 sec | ~4,842 kbps | Very High |
| 1 min | ~2,357 kbps | Very High |
| 2 min | ~1,114 kbps | High |
| 5 min | ~369 kbps | Medium |
| 10 min | ~120 kbps | Low (above minimum) |
| 20 min | negative | Error (too long) |

### Step 5: Long-Video Confirmation

Order: probe duration → detect encoder → build/validate command → only then ask, using the selected
clip duration.

- GUI: `ContentDialog` `Compress a {format_duration(duration)} video?` / `Output may look softer.` /
  `Compress` + `Cancel` (default `Cancel`).
- CLI: over 5 minutes prompts `[y/N]` on a terminal; `--yes` skips; non-interactive without `--yes`
  declines and exits `1`.
- Copy/remux path returns before this check.

### Step 6: Execute and Track Progress

- `run_ffmpeg` spawns FFmpeg hidden (`CREATE_NO_WINDOW`), stdout null, stderr piped.
- Trimmed commands: `-ss <start>` before `-i`, `-t <duration>` right after the input file.
- Progress lines (`time=HH:MM:SS.ms`) are parsed from stderr as they arrive; percent is sent when
  the integer changes. FFmpeg separates progress updates with `\r`, so the reader splits on `\r`
  and `\n`.
- GUI: indeterminate `ProgressBar` until the first timestamp, then determinate bar + percent label.
- Cancel sets `CancelFlag`; a watcher thread kills the child; partial output is removed with up to
  20 retries (100 ms apart).
- Returns `RunOutcome::Done { size_mb }`, `Cancelled`, or `Failed { code, details }`.

### Step 7: Result

- GUI: Done state shows filename, size (e.g. `4.82 MB`), `Open video`, `Show in folder` (Explorer `/select,"<path>"` via raw argument),
  `Compress another`.
- CLI: `OK: {path} ({size_mb:.2} MB)` or `OK (copied, no re-encode): …`.

## Key Files

| File | Role |
|------|------|
| `native/crates/core/src/lib.rs` | `TARGET_FILESIZE_MB`, `TrimRange`, bitrate, command builder, `default_output_path`, `load_default_output_dir` / `remember_output_dir`, `should_copy_source`, runner, parser, `extract_frame`, cleanup |
| `native/crates/gui/src/main.rs` | Workers, compression states, dialogs |
| `native/crates/gui/src/trim.rs` | Trim state, timeline and view |
| `native/crates/gui/src/player.rs` | Trim video playback |
| `native/crates/cli/src/main.rs` | Console flow (no trim flags) |
| `native/crates/core/tests/runner.rs` | Fake-FFmpeg integration tests |

## Configuration

See [[docs/reference/constants]].

| Constant | Default | Affects |
|----------|---------|---------|
| `TARGET_FILESIZE_MB` | 18.2 | Output file size target (~19MB) |
| `AUDIO_BITRATE_KBPS` | 128 | Audio quality vs. video budget |
| `MIN_VIDEO_BITRATE_KBPS` | 64 | CLI warning threshold |
| `MAX_WARN_DURATION_SECONDS` | 300 | Confirm before encoding long clips |
| `COPY_MAX_BYTES` | 20,447,232 | Copy/remux threshold (19.5 MiB) |

## Troubleshooting

### "Video is too long for 19 MB"

The calculated video bitrate is ≤ 0 for the selected clip. Trim to a shorter range or lower the
audio bitrate.

### Output exceeds 20 MB

FFmpeg VBR and NVENC can overshoot. Lower `TARGET_FILESIZE_MB` in
`native/crates/core/src/lib.rs`, or force x264 with `BORNCOMPRESS_ENCODER=x264` (the usual cause on
long low-bitrate clips).

### Progress stays indeterminate

Check `parse_ffmpeg_time` and the `read_until(b'\r')` loop in `run_ffmpeg`, then run
`cargo test --workspace --manifest-path native\Cargo.toml`.

### Trim preview missing or "Couldn't read this video"

With Play disabled, Windows has no decoder for the file and stills come from FFmpeg (`extract_frame`). A failed probe sends `TrimFailed` and
returns to the selected-file state with an InfoBar; check the file is a valid video.

### Partial output left behind

Normal cancel/close paths call `remove_partial_output` (covered by tests). A force-killed process
cannot run cleanup.

---

Related: [[docs/integrations/ffmpeg]] | [[docs/reference/constants]] | [[docs/architecture/structure]] | [[docs/features/entry-modes]]
