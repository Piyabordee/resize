# App Architecture

> Rust workspace: a shared core library, a WinUI 3 GUI (`windows-reactor`), a console CLI, and a benchmark tool.

---

## Overview

All compression rules live in `crates/core`. The GUI (`crates/gui`, binary `BornCompress.exe`) is a
thin windows-reactor component with a single-window state machine plus a Trim screen; the CLI
(`crates/cli`, binary `BornCompress-cli.exe`) prints to the console. The WinUI 3 runtime is staged
self-contained beside the executables by `windows-reactor-setup` and copied into `dist\` by
`native/package.ps1`.

## Context Snapshot

- Workspace members: `borncompress-core`, `borncompress-gui`, `borncompress-cli`, `borncompress-bench`
- Pinned crates: `windows-reactor = "=0.101.0"`, `windows-pickers = "=0.101.0"`, `windows-sys = "=0.101.0"`
- GUI screens: `Idle` → `Trim` (optional) → `Working` → `Done`; `ContentDialog` for over-5-minute
  confirmation; `InfoBar` for errors; launch-only update banner
- Worker threads stream events through `ComponentCompletion<Message>`; UI only updates on the UI thread
- `Drop for CompressApp` cancels the worker, joins it and removes trim temp files before the process exits

## When to Read This

- Changing the app structure, threading, trim, update or entry modes
- Locating a function before editing it

Read with:

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/features/entry-modes.md` [[docs/features/entry-modes]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]
- `DESIGN.md` [[DESIGN]]

## Code Structure

```text
native/
├── Cargo.toml                       # workspace version 1.5.4, release profile (thin LTO, strip)
├── package.ps1                      # cargo build --release + lean dist\
└── crates/
    ├── core/                        # borncompress-core (library)
    │   ├── src/lib.rs
    │   │   ├── constants / Encoder / TrimRange / CoreError
    │   │   ├── calculate_video_bitrate, format_duration
    │   │   ├── parse_ffmpeg_time, parse_duration_line
    │   │   ├── find_ffmpeg / find_ffmpeg_beside / probe_binary
    │   │   ├── get_video_duration (ffmpeg -i metadata, no ffprobe)
    │   │   ├── detect_h264_encoder(_with) + cache + NVENC probe
    │   │   ├── build_ffmpeg_command(..., trim) -> CommandPlan
    │   │   ├── should_copy_source, default_output_path, load_default_output_dir / remember_output_dir, TrimVolume, load_trim_volume / remember_trim_volume, copy_or_remux, remove_partial_output
    │   │   ├── CancelFlag, run_ffmpeg, extract_frame
    │   │   └── env_flag (BORNCOMPRESS_* with legacy BORNCODE_* fallback)
    │   ├── src/update.rs            # GitHub latest-release check, latest.json, WinHTTP download, SHA-256, msiexec
    │   └── tests/                   # cases.jsonl (43 parser cases), runner.rs, bin/fake_ffmpeg.rs
    ├── gui/                         # borncompress-gui -> BornCompress.exe
    │   ├── build.rs                 # self-contained runtime + rc.exe icon/version from CARGO_PKG_VERSION
    │   └── src/main.rs              # CompressApp, update states, workers, pickers, dialogs
    │   ├── src/trim.rs              # TrimState, timeline geometry, Trim view
    │   └── src/player.rs            # MediaPlayer frame server -> D3D11 swap chain
    ├── cli/                         # borncompress-cli -> BornCompress-cli.exe
    │   └── src/main.rs              # args (--fast/--yes/--help/--version), console prompt, exit codes
    └── bench/                       # borncompress-bench -> encode-bench.exe
        └── src/main.rs              # x264/NVENC/copy benchmark -> bench/RESULTS.md
```

## GUI State Machine

```text
   Empty ──choose/drop──► Idle (source + optional Trim range)
                            │  Trim                    │ Compress
                            ▼                          ▼
                         Trim screen ──Apply──► Idle  Working (indeterminate → percent)
                            │ Cancel                  │ NeedsConfirm (>5 min selected clip)
                            └──────────► Idle         ▼
                                                ContentDialog ──Primary──► Working
   Done ──Compress another──► Empty                   └ Cancel ──► Idle
```

- **Worker events**: `Progress(u32)`, `Done { output, size_mb }`, `NeedsConfirm { duration, command, output }`,
  `Cancelled`, `Failed { kind, details }`.
- **Trim**: `OpenTrim` spawns `trim_prepare_worker` (probe, then `Player::open`). `Player` runs
  `Windows.Media.Playback.MediaPlayer` in frame-server mode; its events arrive on worker threads and
  copy each frame into a swap chain (behind a mutex) shown by a `SwapChainPanel`. A 33 ms `TrimTick`
  timer runs only while playing. Seeks are coalesced: only the latest request waits. When the player
  can't open the file, `refresh_frame` debounces 160 ms and extracts a still with FFmpeg
  (`TrimPreviewReady`, guarded by session + generation). Apply stores `TrimRange` on the app; the
  FFmpeg command gets `-ss`/`-t` and the bitrate/warning use the selected duration.
- **Update**: on `create`, a background thread calls `check_for_update(APP_VERSION)`. A newer
  release shows `UpdateState::Available`; `InstallUpdate` downloads via WinHTTP to
  `%TEMP%\BornCompressUpdate\BornCompress-Setup.msi`, verifies SHA-256, then `install_update` spawns
  `msiexec /i … /passive /norestart` and the window closes.
- **Cancellation**: `CancelFlag` is an `Arc<AtomicBool>` watched by a helper thread in `run_ffmpeg`;
  it kills the child and the worker removes the partial output before emitting `Cancelled`.
- **Window close**: `CompressApp::drop` marks the flag and joins the compression worker (which
  cleans up) before the process exits.

## Threading Rules

- `update` and `view` run on the UI thread; keep them quick.
- Picker requests go through `windows_pickers::…::request(context, …)`, not modal calls inline.
- Background work uses `std::thread` with `context.completion()`. Progress callbacks clone the
  `ComponentCompletion`; no UI object is touched off-thread.
- FFmpeg stderr is read with `read_until(b'\r')` and split on both `\r` and `\n`.

## Key Files

| File | Role |
| --- | --- |
| `native/crates/core/src/lib.rs` | Compression rules, trim args, FFmpeg runner, duration/progress parser, frame extraction |
| `native/crates/core/src/update.rs` | Release check, manifest parsing, WinHTTP download, SHA-256, install |
| `native/crates/gui/src/main.rs` | WinUI 3 window, states, trim UI, update banner, pickers, drag-drop |
| `native/crates/gui/build.rs` | Stages runtime, embeds BornCompress icon/version resource |
| `native/crates/cli/src/main.rs` | `BornCompress-cli.exe` |
| `native/package.ps1` | Build and stage lean `dist\` (39 files, ~163.6 MB) |
| `installer/BornCompress.wxs`, `installer/build-msi.ps1`, `installer/shell/` | Per-machine MSI (WiX 3.11); builds + registers the sparse MSIX context menu package |
| `.github/workflows/release.yml` | Tag `v*` → tests, dist, MSI, `latest.json`, GitHub Release |
| `shell_extension/` | C++ `IExplorerCommand` DLL + sparse MSIX packaging |

---

Related: [[docs/features/compression-workflow]] | [[docs/features/entry-modes]] | [[docs/integrations/ffmpeg]] | [[docs/integrations/shell-extension]] | [[DESIGN]]
