# Entry Modes

> How users invoke the app: the WinUI 3 window (with trim), the console CLI, the right-click context menu, and the launch-only update check.

---

## Overview

GUI and CLI both use `borncompress-core`. The GUI is a single window whose content changes with
state (Idle / Trim / Working / Done). The right-click menu launches `BornCompress.exe <path>`,
which prefills the file and opens the Trim screen. Auto-update runs once when the GUI opens.

## Context Snapshot

- `BornCompress.exe` (window subsystem) is the GUI; `BornCompress-cli.exe` (console subsystem) is the CLI
- `BornCompress.exe <path> [--fast] [--19mb]` - GUI pre-filled on the Trim screen (Explorer passes the path only)
- `BornCompress-cli.exe <path> [--fast] [--yes] [--19mb] [--help] [--version]`
- Env: `BORNCOMPRESS_ENCODER=nvenc|x264`, `BORNCOMPRESS_FAST=1` (legacy `BORNCODE_*` still accepted)
- Closing the window or pressing `Cancel` stops FFmpeg and deletes the partial output

## When to Read This

- Adding a new entry mode or changing arguments
- Working on context menu, drag-drop, trim or update behaviour

### Read With

- `docs/architecture/structure.md` [[docs/architecture/structure]]
- `docs/integrations/shell-extension.md` [[docs/integrations/shell-extension]]
- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]

## Mode 1: GUI Application

**Triggered by:** running `BornCompress.exe` with no arguments, Start Menu shortcut, or dropping a file onto the exe.

**Flow:**
1. `CompressApp::create` finds `ffmpeg.exe` (`find_ffmpeg`); if absent, shows `FFmpeg is missing`.
2. A background thread checks GitHub Releases once (see Auto-update).
3. If a path argument was passed: prefill input, default output, fast mode from `--fast`/env, target from `--19mb` (default `~9MB`), and open the Trim screen.
4. Empty state: `Choose video` (native Open dialog with the video filter) or drop a file anywhere in the window.
5. Selecting a file fills `Video`, `Output size` (`~9MB` default / `~19MB` radio buttons), `Save to` (`{stem}_compressed_9mb.mp4` or `{stem}_compressed_19mb.mp4` next to source), `Trim` (`Full video` by default), `Fast mode`, and `Compress to ~9MB` / `Compress to ~19MB`. Switching `Output size` renames an untouched default output and updates the button; a custom save path is kept. Picking another file clears the trim and keeps the chosen output size.
6. **Trim** opens the Trim screen: video playback, a track with start/end handles (0.1 s steps) and playhead, `Apply` / `Cancel` / `Reset`. Apply stores the range and returns to the selected state; the row shows e.g. `0:02.0 to 0:06.0` / `4.0 s`.
7. The primary button probes, builds the plan for the selected target (with `-ss`/`-t` when trimmed), copies/remuxes untrimmed files within the copy limit, or starts FFmpeg.
8. Over 5 minutes of the **selected clip**: `ContentDialog` asks first; `Cancel` returns to the form.
9. Working: indeterminate → percentage + bar, `Cancel` / `Cancelling…`.
10. Done: filename, size, `Open video` (ShellExecuteW), `Show in folder`, `Compress another`.
11. Errors show an `InfoBar` + collapsed `Details`.

**Key files:** `native/crates/gui/src/main.rs`, `native/crates/core/src/lib.rs`

## Mode 2: CLI

**Triggered by:** `BornCompress-cli.exe <path> [--fast] [--yes] [--19mb]`.

1. `--help` prints usage (exit 1 without a path); `--version` prints `BornCompress 1.5.0`.
2. Find FFmpeg; missing → `FFmpeg not found`, exit 1.
3. Default output `{stem}_compressed_9mb.mp4` next to the input; `--19mb` selects `TargetSize::Mb19` and writes `{stem}_compressed_19mb.mp4`.
4. Full-length file within the target copy limit (≤ 9.5 MiB, or ≤ 19.5 MiB with `--19mb`) and copy/remux succeeds → `OK (copied, no re-encode): …`, exit 0.
5. Probe duration, detect encoder, build command for the selected target (`trim = None`); too long/invalid → `ERR: …`, exit 2.
6. Low bitrate (< 64 kbps) → `[Warning] Very low video bitrate: … kbps`.
7. Over 5 minutes: `--yes` skips; terminal prompts `[y/N]`; non-interactive without `--yes` prints
   `Video is … long; pass --yes to compress it without prompting.` and exits 1.
8. Print `Encoder: NVENC` / `Encoder: x264` (+ ` (fast 720p/30)`).
9. Success `OK: {path} ({size_mb:.2} MB)` exit 0; failure `ERR: …` exit 2.

Trimming is **GUI-only** for now (no CLI trim flags). The CLI shows no dialogs or message boxes.

**Key files:** `native/crates/cli/src/main.rs`

## Mode 3: Right-Click Context Menu

**Modern Windows 11 menu (sparse MSIX package, installed by the MSI):**
1. `shell_extension/build_msix.ps1` compiles the C++ `IExplorerCommand` DLL and packs/signs a sparse MSIX (manifest + logos only, ~19 KB).
2. `AppxManifest.xml` lists only video extensions (no `*`); `GetState()` hides the command unless every selected item is a video.
3. On click, `FindAppExe()` reads `InstallDir` from `HKLM` then `HKCU\Software\BornCompress`, falls back to `%LOCALAPPDATA%\BornCompress\BornCompress.exe`, then `C:\Program Files\BornCompress\BornCompress.exe`; it calls `ShellExecuteW` with `BornCompress.exe "<file>"`, which opens the Trim screen for that clip. The verb opens the default `~9MB` mode; after `Apply` or `Cancel` on Trim, choose `Output size → ~19MB` on the main screen.

**Installer registration:**
- The MSI (per-machine, UAC) installs app + `CompressVideoExtension.dll` + `shell\` to `C:\Program Files\BornCompress`.
- `TrustShell` trusts `BornCompressShell.cer` in `LocalMachine\TrustedPeople`; `RegisterShell` registers the sparse package for the user with `Add-AppxPackage -ExternalLocation` and removes the old HKCU registry menu fallback.
- Uninstall runs `UnregisterShell` (`Remove-AppxPackage`) and `UntrustShell` (`certutil -delstore`). No registry-only HKCU verb is written anymore.

**Key files:** `shell_extension/CompressVideoExtension.cpp`, `shell_extension/AppxManifest.xml`, `installer/BornCompress.wxs`, `installer/shell/*.ps1`

## Auto-update (launch only)

- Triggered once in `CompressApp::create`; never polled periodically and not run by the CLI.
- Request: `GET https://api.github.com/repos/borncode-app/discord-video-compressor/releases/latest`
  with `User-Agent: BornCompress/1.5.0`, then the release asset `latest.json`.
- If the manifest `version` is newer than `CARGO_PKG_VERSION`: banner `Version X.Y.Z is available`
  with `Install update` and `Later`.
- `Install update` downloads `msi_url` via WinHTTP to `%TEMP%\BornCompressUpdate\BornCompress-Setup.msi`,
  verifies size + SHA-256 against `latest.json`, then runs `msiexec /i <msi> /passive /norestart`
  and closes the window.
- Offline, rate-limited, draft/prerelease, or no manifest: silently ignored.
- `BORNCOMPRESS_UPDATE_FEED` overrides the release API URL for QA/testing.

## File Selection

### GUI
- Input filter: `*.mp4;*.mkv;*.avi;*.mov;*.webm;*.m4v;*.wmv;*.flv;*.ts;*.mts;*.m2ts;*.mpg;*.mpeg;*.3gp;*.ogv` plus All files.
- Output naming: `{stem}_compressed_9mb.mp4` or `{stem}_compressed_19mb.mp4` in the input folder (per `Output size`); Save dialog normalizes the extension to `.mp4`.
- Drag-drop accepts the first dropped file; ignored while not Idle.

### CLI / context menu
- Any path FFmpeg can read; output is `{stem}_compressed_9mb.mp4` next to the input, or `{stem}_compressed_19mb.mp4` with `--19mb`.

## Supported Video Formats

| Format | Extension |
|--------|-----------|
| MPEG-4 | `.mp4` `.m4v` |
| Matroska | `.mkv` |
| AVI | `.avi` |
| QuickTime | `.mov` |
| WebM | `.webm` |
| Others | `.wmv` `.flv` `.ts` `.mts` `.m2ts` `.mpg` `.mpeg` `.3gp` `.ogv` |

Output is always `.mp4`.

## Troubleshooting

### "FFmpeg is missing"

Place `ffmpeg.exe` beside `BornCompress.exe` (the MSI installs it) or make it available on `PATH`.
See [[docs/integrations/ffmpeg]].

### Update banner never appears

Check the repo has a non-draft, non-prerelease GitHub Release newer than the app version with a
`latest.json` asset (or an `.msi` asset as fallback). The release workflow creates both.

### Context menu not appearing

See [[docs/integrations/shell-extension]]. Common causes: the package or certificate is missing
(reinstall the MSI), an old legacy `HKLM` key from the Inno Setup build is still present, or
Explorer needs a restart after a manual registration.

---

Related: [[docs/architecture/structure]] | [[docs/features/compression-workflow]] | [[docs/integrations/shell-extension]]
