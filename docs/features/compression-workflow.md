# Compression Workflow

> How the app trims, calculates bitrate, runs FFmpeg, and tracks progress.

---

## Overview

`borncompress-core` takes an input video (optionally a selected trim range), calculates the video
bitrate for the **selected clip length** to hit the chosen target — ~9 MB (8.2 MB target, default)
or ~19 MB (18.2 MB target) — runs one FFmpeg pass with `-ss`/`-t` when trimmed, and reports
progress with a cancel button. Full-length files within the chosen target's copy limit (9.5 MiB or
19.5 MiB) are copied or remuxed instead of encoded. The encoder is NVENC when available, otherwise
x264 `faster`; Fast mode adds 720p/30. Cancelling or closing the window stops FFmpeg and removes
the unfinished output.

## Context Snapshot

- Target output: `TargetSize::Mb9` (default) 8.2 MB target (~9MB mode) or `TargetSize::Mb19` 18.2 MB target (~19MB mode); outputs named `{stem}_compressed_9mb.mp4` / `{stem}_compressed_19mb.mp4`
- Single-pass encode; trimming happens in the same pass (`-ss` before `-i`, `-t` after `-i`)
- Encoder: NVENC p1 when available, x264 `faster` fallback
- Inputs within the target's copy limit (≤ 9.5 MiB in ~9MB, ≤ 19.5 MiB in ~19MB: `COPY_MAX_BYTES = 9_961_472`, `COPY_MAX_BYTES_19 = 20_447_232`) and **no trim**: copy/remux once FFmpeg can read the duration (corrupt files report an error); a trimmed clip is always encoded
- H.264 video + AAC audio in MP4
- Bitrate calculation is approximate — output may vary 5–15%
- On very long, low-bitrate inputs NVENC may overshoot past 10 MB (~9MB mode) or 20 MB (~19MB mode); `BORNCOMPRESS_ENCODER=x264` avoids it

## When to Read This

### Trigger

- Modifying the bitrate calculation, trim handling, or FFmpeg command
- Debugging compression errors or quality issues
- Adding new compression modes or parameters

### Read With

- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]] — FFmpeg discovery, duration probe, trim/frame extraction
- `docs/reference/constants.md` [[docs/reference/constants]] — tunable constants and their impact
- `docs/architecture/structure.md` [[docs/architecture/structure]] — state machine and threading

## Flow

### Step 0: Target Size and Trim (GUI, optional)

The main screen has an `Output size` radio group: `~9MB` (default) or `~19MB`. Switching it
changes an untouched default output name and the primary button (`Compress to ~9MB` /
`Compress to ~19MB`); an output path picked through `Save to` is left alone. Both GUI and CLI feed
the chosen `TargetSize` into the copy check and `EncodeOptions.target_mb`.

The Trim screen probes the source duration (`ffmpeg -hide_banner -i` → `Duration: HH:MM:SS.ss`),
opens the file in the Windows media player and lets the user pick `start`/`end` by dragging handles
(0.1 s steps). Playback covers only the selection. Files Windows can't play fall back to FFmpeg still
frames. Applying a non-full range stores `TrimRange { start, end }` on the input; selecting another
input or applying the full range clears it.

### Step 1: Input Checks and Copy Fast Path

- `same_file_path(input, output)` rejects saving over the source.
- If **no trim** and `should_copy_source(input, target)`: `copy_or_remux` copies MP4 unchanged or
  remuxes other containers (`-c copy -movflags +faststart`). The limit is 9.5 MiB in ~9MB mode and
  19.5 MiB in ~19MB mode. If it fails, the flow falls through to encoding.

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
target_total_kbps = (target.target_mb() × 8 × 1024) ÷ clip_duration_seconds
video_kbps         = target_total_kbps - AUDIO_BITRATE_KBPS
```

**Examples: 60-second clip**
```text
~9MB (8.2 MB):   target_total = (8.2 × 8 × 1024) ÷ 60 = 1119.57 → 991.57 kbps video (command uses 991k)
~19MB (18.2 MB): target_total = (18.2 × 8 × 1024) ÷ 60 = 2484.91 → 2356.91 kbps video (command uses 2356k)
```

### Step 4: Validate

| Condition | Result |
|-----------|--------|
| `video_kbps <= 0` | `CoreError::TooLong` — GUI InfoBar `Video is too long for 9 MB` / `19 MB` (selected target); CLI `ERR:` exit 2 |
| `video_kbps < 64` | CLI prints `[Warning] Very low video bitrate: … kbps` |
| `video_kbps >= 64` | Proceed |

| Duration | ~9MB video bitrate | ~19MB video bitrate |
|----------|--------------------|---------------------|
| 30 sec | ~2,116 kbps (Very High) | ~4,842 kbps (Very High) |
| 1 min | ~992 kbps (High) | ~2,357 kbps (Very High) |
| 2 min | ~432 kbps (Medium) | ~1,114 kbps (High) |
| 5 min | ~96 kbps (Low, above minimum) | ~369 kbps (Medium) |
| 10 min | negative → error (too long) | negative → error (too long) |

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

- GUI: Done state shows filename, size (e.g. `4.82 MB`), `Open video`, `Show in folder`,
  `Compress another`.
- CLI: `OK: {path} ({size_mb:.2} MB)` or `OK (copied, no re-encode): …`.

## Key Files

| File | Role |
|------|------|
| `native/crates/core/src/lib.rs` | `TargetSize`, `TrimRange`, bitrate, command builder, `default_output_path`, `should_copy_source`, runner, parser, `extract_frame`, cleanup |
| `native/crates/gui/src/main.rs` | Output size selector, workers, compression states, dialogs |
| `native/crates/gui/src/trim.rs` | Trim state, timeline and view |
| `native/crates/gui/src/player.rs` | Trim video playback |
| `native/crates/cli/src/main.rs` | Console flow (`--19mb`, no trim flags) |
| `native/crates/core/tests/runner.rs` | Fake-FFmpeg integration tests |

## Configuration

See [[docs/reference/constants]].

| Constant | Default | Affects |
|----------|---------|---------|
| `TARGET_FILESIZE_MB` | 8.2 | ~9MB output target (default) |
| `TARGET_FILESIZE_MB_19` | 18.2 | ~19MB output target |
| `AUDIO_BITRATE_KBPS` | 128 | Audio quality vs. video budget |
| `MIN_VIDEO_BITRATE_KBPS` | 64 | CLI warning threshold |
| `MAX_WARN_DURATION_SECONDS` | 300 | Confirm before encoding long clips |
| `COPY_MAX_BYTES` | 9,961,472 | ~9MB copy/remux threshold (9.5 MiB) |
| `COPY_MAX_BYTES_19` | 20,447,232 | ~19MB copy/remux threshold (19.5 MiB) |

## Troubleshooting

### "Video is too long for 9 MB" / "19 MB"

The calculated video bitrate is ≤ 0 for the selected clip and target. Trim to a shorter range,
switch Output size to ~19MB (or pass `--19mb`), or lower the audio bitrate.

### Output exceeds 10 MB or 20 MB

FFmpeg VBR and NVENC can overshoot. Lower `TARGET_FILESIZE_MB` (or `TARGET_FILESIZE_MB_19`) in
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
