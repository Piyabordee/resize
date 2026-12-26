# Constants and Configuration

> Tunable constants, FFmpeg parameters, Discord limits, and their impact.

---

## Overview

Tunable values live at the top of `native/crates/core/src/lib.rs`. Changing one affects output
size, quality, or prompts for both the GUI and the CLI.

## Context Snapshot

- Rust constants in `native/crates/core/src/lib.rs`
- GUI/CLI share everything through `borncompress-core`
- Single output target: ~19MB (18.2 MB target for Discord's 20 MB free upload limit)
- Env vars: `BORNCOMPRESS_ENCODER=nvenc|x264`, `BORNCOMPRESS_FAST=1`, `BORNCOMPRESS_THEME=light|dark`,
  `BORNCOMPRESS_UPDATE_FEED=<release api url>` (QA override), legacy `BORNCODE_ENCODER` and
  `BORNCODE_FAST` still accepted
- CLI flags: `--fast`, `--yes`, `--help`, `--version`
- GUI settings: `%APPDATA%\BornCompress\settings.json` remembers the last Save-to folder (`default_output_dir`) and the Trim preview volume (`trim_volume` 0-100, default 100; `trim_muted`)

## When to Read This

- Changing target size, audio bitrate, quality thresholds or prompt duration
- Debugging bitrate/overshoot issues

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]

## Core Constants

| Constant | Default | Purpose |
|----------|---------|---------|
| `TARGET_FILESIZE_MB` | 18.2 | Target output file size (~19MB) |
| `AUDIO_BITRATE_KBPS` | 128 | Constant audio bitrate |
| `MIN_VIDEO_BITRATE_KBPS` | 64 | CLI warning threshold |
| `MAX_WARN_DURATION_SECONDS` | 300 | Ask before encoding clips over 5 minutes |
| `COPY_MAX_BYTES` | 20,447,232 (19.5 MiB) | Untrimmed inputs at/below this are copied/remuxed |

`default_output_path(input)` names the default output `{stem}_compressed_19mb.mp4` next to the input.

### Speed selection

`detect_h264_encoder()` runs one 256×144 frame through `h264_nvenc` (15 s timeout); success selects
NVENC (`-preset p1 -rc vbr -tune hq`), failure/timeout falls back to `libx264 -preset faster`.
`BORNCOMPRESS_ENCODER=nvenc|x264` forces detection off. Fast mode adds
`scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease` and `-r 30` (drops
`-fps_mode passthrough`). `-pix_fmt yuv420p` forces 8-bit H.264 output (10-bit/HDR inputs encode for
NVENC and Discord playback). `should_copy_source(input)` skips encoding only when there is no trim
range and the file is at or below `COPY_MAX_BYTES`.

### Warning threshold

`MAX_WARN_DURATION_SECONDS = 300` (5 minutes). Order: copy check (untrimmed) → probe duration →
detect encoder → build/validate command → ask, using the **selected clip duration**. The GUI shows a
`ContentDialog` (`Compress a {duration} video?` / `Output may look softer.` / `Compress` + `Cancel`);
the CLI prompts `[y/N]` unless `--yes` and declines when non-interactive. The untrimmed copy/remux
fast path returns before asking.

### Why 18.2 MB?

Discord's free upload limit is 20 MB (raised from 10 MB in August 2026; Discord Help Center, File
Attachments FAQ). The target is 18.2 MB, keeping a 1.8 MB margin under 20 MB so VBR and container
overhead do not push the file over the cap. An untrimmed input at or below 19.5 MiB already fits
under 20 MB and is copied or remuxed without re-encoding. Earlier releases targeted 8.2 MB under the
old 10 MB limit; 1.5.1 makes ~19MB the single target.

### Tuning Guide

| Change | Effect | Risk |
|--------|--------|------|
| `TARGET_FILESIZE_MB` → 19.0 | ~4% higher video bitrate → slightly better quality | Output may exceed 20 MB |
| `TARGET_FILESIZE_MB` → 17.0 | Safer margin under 20 MB | Softer long clips |
| `AUDIO_BITRATE_KBPS` → 64 | More video budget | Poor audio |
| `AUDIO_BITRATE_KBPS` → 256 | Better audio | Less video budget |

### Impact Analysis by Duration

```text
30 s:   (18.2 × 8 × 1024) ÷ 30   ≈ 4970 kbps total → 4842 kbps video → Very High
60 s:   (18.2 × 8 × 1024) ÷ 60   ≈ 2485 kbps total → 2357 kbps video → Very High
120 s:  (18.2 × 8 × 1024) ÷ 120  ≈ 1242 kbps total → 1114 kbps video → High
300 s:  (18.2 × 8 × 1024) ÷ 300  ≈  497 kbps total →  369 kbps video → Medium
600 s:  (18.2 × 8 × 1024) ÷ 600  ≈  248 kbps total →  120 kbps video → Low (above minimum)
1200 s: (18.2 × 8 × 1024) ÷ 1200 ≈  124 kbps total →   -4 kbps video → ERROR (too long)
```

With Trim, duration is the selected clip length, not the source length: a 10-minute source trimmed
to 10 s uses the 10 s row (~12,000+ kbps video).

## FFmpeg Parameters

| Parameter | Value | Purpose | Alternatives |
|-----------|-------|---------|--------------|
| `-c:v` (fallback) | `libx264` | H.264 codec | `libx265` (smaller, less compatible) |
| `-preset` (fallback) | `faster` | Speed/quality balance | `ultrafast`, `veryfast`, `medium` |
| `-c:v` (GPU) | `h264_nvenc` | GPU encode when probe succeeds | force x264 with env override |
| `-preset` (GPU) | `p1` | Fastest NVENC preset | `p5`, `p7` slower/better quality |
| `-ss` / `-t` | trim range | Single-pass trim (`-ss` before `-i`, `-t` after) | — |
| `-fps_mode` | `passthrough` | Passthrough frame timing (removed in Fast mode) | — |
| `-pix_fmt` | `yuv420p` | Force 8-bit H.264 output (10-bit/HDR-safe) | — |
| `-vf` (Fast mode) | `scale=…min(1280,iw)…min(720,ih)…` | Cap at 720p | — |
| `-r` (Fast mode) | `30` | Cap frame rate | — |
| `-c:a` | `aac` | AAC audio (MP4 standard) | `libmp3lame` |
| `-b:a` | `128k` | Audio bitrate | `64k`, `256k` |
| `-y` | flag | Overwrite output silently | — |

### Known limitation: NVENC overshoot on long low-bitrate clips

NVENC does not honour very low `-b:v` targets well. Long low-bitrate clips can overshoot the
18.2 MB target past Discord's 20 MB limit. Use `BORNCOMPRESS_ENCODER=x264` for such clips (or trim
them shorter, which raises the video target). Measured in the earlier ~9MB mode: a 5 min 10 s
640×360 input targeting ~88 kbps video produced ~211 kbps (11.82 MB total), past its 10 MB cap.

## Discord Limits

| Tier | Upload Limit | Video Recommendation |
|------|-------------|---------------------|
| Free | 20 MB (10 MB before August 2026) | H.264, AAC, MP4 (~19MB target) |
| Nitro Basic | 50 MB | More headroom for quality |
| Nitro | up to 1 GB | No meaningful compression needed |

This tool targets the Free Tier at ~19MB.

## Common Mistakes

- **Setting `TARGET_FILESIZE_MB` to 20.0** — output will almost certainly exceed 20 MB
- **Lowering `AUDIO_BITRATE_KBPS` below 64** — audio becomes hard to understand
- **Removing the `MIN_VIDEO_BITRATE_KBPS` check** — long clips get near-zero quality silently
- **Using NVENC for very long low-bitrate clips** — see overshoot note

---

Related: [[docs/features/compression-workflow]] | [[docs/integrations/ffmpeg]] | [[docs/architecture/structure]]
