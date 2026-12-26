# Constants and Configuration

> Tunable constants, FFmpeg parameters, Discord limits, and their impact.

---

## Overview

Tunable values live at the top of `native/crates/core/src/lib.rs`. Changing one affects output
size, quality, or prompts for both the GUI and the CLI.

## Context Snapshot

- Rust constants in `native/crates/core/src/lib.rs`
- GUI/CLI share everything through `borncompress-core`
- Target sizes: `TargetSize::Mb9` (default, ~9MB mode) and `TargetSize::Mb19` (~19MB mode)
- Env vars: `BORNCOMPRESS_ENCODER=nvenc|x264`, `BORNCOMPRESS_FAST=1`, `BORNCOMPRESS_THEME=light|dark`,
  `BORNCOMPRESS_UPDATE_FEED=<release api url>` (QA override), legacy `BORNCODE_ENCODER` and
  `BORNCODE_FAST` still accepted
- CLI flags: `--fast`, `--yes`, `--19mb`, `--help`, `--version`

## When to Read This

- Changing target size, audio bitrate, quality thresholds or prompt duration
- Debugging bitrate/overshoot issues

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]

## Core Constants

| Constant | Default | Purpose |
|----------|---------|---------|
| `TARGET_FILESIZE_MB` | 8.2 | `TargetSize::Mb9` target (default, ~9MB mode) |
| `TARGET_FILESIZE_MB_19` | 18.2 | `TargetSize::Mb19` target (~19MB mode) |
| `AUDIO_BITRATE_KBPS` | 128 | Constant audio bitrate |
| `MIN_VIDEO_BITRATE_KBPS` | 64 | CLI warning threshold |
| `MAX_WARN_DURATION_SECONDS` | 300 | Ask before encoding clips over 5 minutes |
| `COPY_MAX_BYTES` | 9,961,472 (9.5 MiB) | ~9MB mode: untrimmed inputs at/below this are copied/remuxed |
| `COPY_MAX_BYTES_19` | 20,447,232 (19.5 MiB) | ~19MB mode: untrimmed inputs at/below this are copied/remuxed |

`TargetSize` (`Mb9` default, `Mb19`) bundles the target MB, copy limit, `size_mb()`,
`label()` (`~9MB` / `~19MB`) and `suffix()` (`9mb` / `19mb`) used by the GUI `Output size` radio
group, the CLI `--19mb` flag and `default_output_path()`. Changing the target changes the video
bitrate, the copy threshold and the default output name together.

### Speed selection

`detect_h264_encoder()` runs one 256×144 frame through `h264_nvenc` (15 s timeout); success selects
NVENC (`-preset p1 -rc vbr -tune hq`), failure/timeout falls back to `libx264 -preset faster`.
`BORNCOMPRESS_ENCODER=nvenc|x264` forces detection off. Fast mode adds
`scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease` and `-r 30` (drops
`-fps_mode passthrough`). `-pix_fmt yuv420p` forces 8-bit H.264 (10-bit/HDR inputs encode for NVENC
and Discord playback). `should_copy_source(input, target)` skips encoding only when there is no trim
range and the file is within the selected target's copy limit.

### Warning threshold

`MAX_WARN_DURATION_SECONDS = 300` (5 minutes). Order: copy check (untrimmed, for the selected
target) → probe duration → detect encoder → build/validate command → ask, using the **selected clip
duration**. The GUI shows a `ContentDialog` (`Compress a {duration} video?` / `Output may look
softer.` / `Compress` + `Cancel`); the CLI prompts `[y/N]` unless `--yes` and declines when
non-interactive. The untrimmed copy/remux fast path returns before asking.

### Why 8.2 MB and 18.2 MB?

Discord's free upload limit is 20 MB (raised from 10 MB in August 2026; Discord Help Center, File
Attachments FAQ). The original ~9MB mode stays the default: it targets 8.2 MB, keeping a 1.8 MB
margin under the older 10 MB cap. The ~19MB mode targets 18.2 MB, keeping the same 1.8 MB margin
under 20 MB so VBR and container overhead do not push the file over the limit. Both modes use
128 kbps AAC and the same x264/NVENC presets; the larger target only raises the video bitrate for a
given duration. A 19.5 MiB untrimmed input already fits under 20 MB and is copied without
re-encoding in ~19MB mode.

### Tuning Guide

| Change | Effect | Risk |
|--------|--------|------|
| `TARGET_FILESIZE_MB` → 9.0 | ~12% higher video bitrate → better quality in ~9MB mode | Output may exceed 10 MB |
| `TARGET_FILESIZE_MB` → 7.5 | Lower quality, safer margin | Noticeable softness on longer clips |
| `TARGET_FILESIZE_MB_19` → 19.0 | Higher video bitrate in ~19MB mode | Output may exceed 20 MB |
| `TARGET_FILESIZE_MB_19` → 17.0 | Safer margin under 20 MB | Softer long clips |
| `AUDIO_BITRATE_KBPS` → 64 | More video budget | Poor audio |
| `AUDIO_BITRATE_KBPS` → 256 | Better audio | Less video budget |

### Impact Analysis by Duration

```text
~9MB mode (8.2 MB target)
30 s:  (8.2 × 8 × 1024) ÷ 30  = 2244 kbps total → 2116 kbps video → Very High
60 s:  (8.2 × 8 × 1024) ÷ 60  = 1120 kbps total →  992 kbps video → High
120 s: (8.2 × 8 × 1024) ÷ 120 =  560 kbps total →  432 kbps video → Medium
300 s: (8.2 × 8 × 1024) ÷ 300 =  224 kbps total →   96 kbps video → Low (above minimum)
600 s: (8.2 × 8 × 1024) ÷ 600 =  112 kbps total →  -16 kbps video → ERROR (too long)

~19MB mode (18.2 MB target)
30 s:  (18.2 × 8 × 1024) ÷ 30  = 4970 kbps total → 4842 kbps video → Very High
60 s:  (18.2 × 8 × 1024) ÷ 60  = 2485 kbps total → 2357 kbps video → Very High
120 s: (18.2 × 8 × 1024) ÷ 120 = 1242 kbps total → 1114 kbps video → High
300 s: (18.2 × 8 × 1024) ÷ 300 =  497 kbps total →  369 kbps video → Medium
600 s: (18.2 × 8 × 1024) ÷ 600 =  248 kbps total →  120 kbps video → Low (above minimum)
1200 s:(18.2 × 8 × 1024) ÷ 1200=  124 kbps total →   -4 kbps video → ERROR (too long)
```

With Trim, duration is the selected clip length, not the source length: a 2-minute source trimmed
to 10 s uses the 10 s row (~7,000+ kbps video in ~9MB mode; ~14,000+ kbps in ~19MB mode).

## FFmpeg Parameters

| Parameter | Value | Purpose | Alternatives |
|-----------|-------|---------|--------------|
| `-c:v` (fallback) | `libx264` | H.264 codec | `libx265` (smaller, less compatible) |
| `-preset` (fallback) | `faster` | Speed/quality balance | `ultrafast`, `veryfast`, `medium` |
| `-c:v` (GPU) | `h264_nvenc` | GPU encode when probe succeeds | force x264 with env override |
| `-preset` (GPU) | `p1` | Fastest NVENC preset | `p5`, `p7` slower/better quality |
| `-ss` / `-t` | trim range | Single-pass trim (`-ss` before `-i`, `-t` after) | — |
| `-fps_mode` | `passthrough` | Passthrough frame timing (removed in Fast mode) |
| `-pix_fmt` | `yuv420p` | Force 8-bit H.264 output (10-bit/HDR-safe) |
| `-vf` (Fast mode) | `scale=…min(1280,iw)…min(720,ih)…` | Cap at 720p | — |
| `-r` (Fast mode) | `30` | Cap frame rate | — |
| `-c:a` | `aac` | AAC audio (MP4 standard) | `libmp3lame` |
| `-b:a` | `128k` | Audio bitrate | `64k`, `256k` |
| `-y` | flag | Overwrite output silently | — |

### Known limitation: NVENC overshoot on long low-bitrate clips

NVENC does not honour very low `-b:v` targets well. A 5 min 10 s 640×360 input targeting ~88 kbps
video (~9MB mode) produced ~211 kbps video (11.82 MB total), over the 10 MB cap. The same overshoot
can push a ~19MB encode past 20 MB on long clips. Use `BORNCOMPRESS_ENCODER=x264` for such clips (or
trim them shorter, which raises the video target).

## Discord Limits

| Tier | Upload Limit | Video Recommendation |
|------|-------------|---------------------|
| Free | 20 MB (10 MB before August 2026) | H.264, AAC, MP4 (~19MB mode; ~9MB for tighter caps) |
| Nitro Basic | 50 MB | More headroom for quality |
| Nitro | up to 1 GB | No meaningful compression needed |

This tool targets the Free Tier. The default remains ~9MB mode; switch Output size to ~19MB or pass
`--19mb` to use the 20 MB allowance.

## Common Mistakes

- **Setting `TARGET_FILESIZE_MB` to 10.0** — output will almost certainly exceed 10 MB
- **Setting `TARGET_FILESIZE_MB_19` to 20.0** — output will almost certainly exceed 20 MB
- **Lowering `AUDIO_BITRATE_KBPS` below 64** — audio becomes hard to understand
- **Removing the `MIN_VIDEO_BITRATE_KBPS` check** — long clips get near-zero quality silently
- **Using NVENC for very long low-bitrate clips** — see overshoot note

---

Related: [[docs/features/compression-workflow]] | [[docs/integrations/ffmpeg]] | [[docs/architecture/structure]]
