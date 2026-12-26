# FFmpeg Integration

> How BornCompress discovers, uses, and troubleshoots the single `ffmpeg.exe` binary.

---

## Overview

FFmpeg is the video engine. **Only `ffmpeg.exe` is required** — `ffprobe` was removed in 1.4.0:
duration comes from `ffmpeg -hide_banner -i <input>` metadata output, and the same binary renders
trim still frames (`-frames:v 1`), probes NVENC, remuxes small files, and encodes.

## Context Snapshot

- Required binary: one `ffmpeg.exe` (~100 MB; essentials or full build)
- Not committed; `native/package.ps1` copies repo-root `ffmpeg.exe` into `dist\`; MSI bundles it
- Discovery: `borncompress_core::find_ffmpeg` in `native/crates/core/src/lib.rs`
- Commands: `build_ffmpeg_command`, `copy_or_remux`, `run_ffmpeg`, `extract_frame`

## When to Read This

- Changing FFmpeg command construction, trim, frame extraction, or discovery
- Debugging FFmpeg errors or installer size

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/reference/constants.md` [[docs/reference/constants]]

## Setup

- Download FFmpeg 5.x+ for Windows (an essentials build is enough)
- Put `ffmpeg.exe` in the repo root for local builds (`native\package.ps1` copies it to `dist\`), or
  beside `BornCompress.exe`, or make it available on `PATH`

## Path Discovery

`find_ffmpeg() -> Option<PathBuf>`:

| Priority | Location | Check |
|----------|----------|-------|
| 1 | Directory of the running executable (`current_exe().parent()`) | `ffmpeg.exe` exists (`find_ffmpeg_beside`) |
| 2 | System PATH | `ffmpeg -version` succeeds; returns bare `ffmpeg` |

`None` shows `FFmpeg is missing` in the GUI (or `FFmpeg not found`, exit 1, in the CLI).

## Usage

### Duration (`get_video_duration`)

```text
ffmpeg -hide_banner -i <input>
```

FFmpeg exits 1 (no output given) and prints stream metadata to stderr. `parse_duration_line()` reads
the first `Duration: HH:MM:SS.ss` (returns `None` for `N/A`); the tail of stderr is used as the error
detail if no duration is found.

### Encoding (x264 fallback)

```text
ffmpeg -y [-ss START] -i <input> [-t DURATION]
  -c:v libx264 -preset faster -b:v <video_kbps>k
  -fps_mode passthrough -pix_fmt yuv420p
  -c:a aac -b:a 128k
  <output>
```

### Encoding (NVENC)

```text
ffmpeg -y [-ss START] -i <input> [-t DURATION]
  -c:v h264_nvenc -preset p1 -rc vbr -tune hq -b:v <video_kbps>k
  -fps_mode passthrough -pix_fmt yuv420p
  -c:a aac -b:a 128k
  <output>
```

- Trim: `-ss <start>` before `-i`, `-t <clip_duration>` after `-i`; bitrate and the >5-minute check
  use `clip_duration`.
- Fast mode (`--fast` / checkbox): replaces `-fps_mode passthrough` with
  `-vf "scale=w='min(1280,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease" -r 30`.
- `-pix_fmt yuv420p`: 8-bit H.264 output; converts 10-bit/HDR sources so NVENC and Discord-compatible
  playback work. `-vsync` was removed in FFmpeg 9.1; `-fps_mode` is the supported equivalent.

### Copy / remux (untrimmed inputs within the target's copy limit: ≤ 9.5 MiB for ~9MB, ≤ 19.5 MiB for ~19MB)

- `.mp4` → `std::fs::copy`
- Other containers → `ffmpeg -y -hide_banner -loglevel error -i <input> -c copy -movflags +faststart <output>`
- On failure the partial output is removed and normal encoding runs.

### Trim frame extraction (`extract_frame`)

```text
ffmpeg -y -hide_banner -loglevel error -ss <time> -i <input>
  -frames:v 1 -vf <filter> -q:v 4 <frame.jpg>
```

- Used only when Windows can't play the source; otherwise the Trim screen plays the file itself.
- Filter: `scale=960:540:force_original_aspect_ratio=decrease`
- Extracted into `%TEMP%\borncompress-trim-<pid>-<session>\`; cleaned on leave/Drop.

### Progress parsing

- Child processes use `CREATE_NO_WINDOW`; stdin null, stderr piped.
- FFmpeg separates progress updates with `\r` and log lines with `\n`; `run_ffmpeg` reads with
  `read_until(b'\r')` and splits each chunk on `\n`.
- `parse_ffmpeg_time` converts `time=HH:MM:SS.ms` to seconds; the 43 recorded cases are in
  `native/crates/core/tests/cases.jsonl`.
- Last 8 KiB of stderr is kept as `details` (GUI `Details` / CLI `ERR:`).
- A watcher thread kills the child when `CancelFlag` is set; partial output is removed.

### NVENC probe

One 256×144 frame through `h264_nvenc` with a 15-second timeout; success selects NVENC, any failure
or timeout falls back to x264. Cached per FFmpeg path. Override: `BORNCOMPRESS_ENCODER=nvenc|x264`
(legacy `BORNCODE_ENCODER` accepted).

## Configuration

| Parameter | Default | Purpose |
|-----------|---------|---------|
| `-c:v` fallback | `libx264 -preset faster` | CPU H.264 |
| `-c:v` GPU | `h264_nvenc -preset p1 -rc vbr -tune hq` | GPU H.264 |
| `-b:v` | `video_kbps` (truncated) | Target bitrate for selected clip |
| `-fps_mode` | `passthrough` | Passthrough timing (removed in Fast mode) |
| `-pix_fmt` | `yuv420p` | 8-bit H.264 output (10-bit/HDR converted) |
| `-c:a` / `-b:a` | `aac` / `128k` | Audio |
| `-y` | flag | Overwrite silently |
| `-ss` / `-t` | trim range | Only when a trim is applied |

## Gotchas

- **FFmpeg writes progress to stderr with `\r`** — not stdout/newlines.
- **`-y` overwrites silently**; output overwrite is intentional.
- **VBR overshoots**: targets 8.2 MB (~9MB mode) or 18.2 MB (~19MB mode); NVENC on long
  low-bitrate clips can exceed 10 MB / 20 MB (`BORNCOMPRESS_ENCODER=x264` workaround).
- **No ffprobe**: don't reintroduce `ffprobe.exe` in packaging/scripts.
- **Unicode paths** are passed as `OsString` args, never lossy strings.
- **Reactor setup** stages unused WebView2 DLLs; `native\package.ps1` drops
  `Microsoft.Web.WebView2.Core.dll` and non-English locales.

## Troubleshooting

### "FFmpeg is missing" / "FFmpeg not found"

| Cause | Solution |
|-------|----------|
| `ffmpeg.exe` absent beside `BornCompress.exe` | Put it in the app folder or run `native\package.ps1` |
| Not on PATH | Add the FFmpeg folder to PATH and restart the app |
| Installer incomplete | Reinstall `BornCompress-Setup.msi` |

### Staging/installer

- `native\package.ps1` warns if `ffmpeg.exe` is missing from the repo root.
- `installer\build-msi.ps1` needs `dist\` (calls `package.ps1` if missing) and downloads WiX 3.11 on
  demand into `installer\.tools\`.

---

Related: [[docs/features/compression-workflow]] | [[docs/reference/constants]] | [[docs/build/build-and-release]] | [[docs/architecture/structure]]
