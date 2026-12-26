# Project Overview

> BornCompress - a native Windows tool that trims and compresses videos to ~19MB for Discord Free Tier.

---

## Purpose

Trim a clip to the part worth sharing, then compress it to ~19 MB (18.2 MB target) so it can be
uploaded to Discord. Discord's free tier limits uploads to 20 MB (10 MB before August 2026). The
app does trim + compress in one FFmpeg pass, supports right-click from Explorer, and checks GitHub
Releases for updates on launch.

## Target Users

- Discord Free Tier users sharing game clips, memes, or screen recordings
- Anyone needing quick trimming and size-targeted compression on Windows

## Tech Stack

| Component | Technology | Why |
|-----------|------------|-----|
| Language | Rust 1.95+ (edition 2024) | One language for core, GUI, CLI, bench |
| GUI | `windows-reactor` 0.101.0 (WinUI 3 / Windows App SDK 2.6.4) | Native Windows 11 controls, Mica, light/dark theme |
| File pickers | `windows-pickers` 0.101.0 | Native Windows open/save dialogs |
| Windows interop | `windows-sys` 0.101.0 (Shell, WinHTTP) | `ShellExecuteW`; GitHub release check/download |
| Update hashing | `sha2` 0.10 | SHA-256 check of downloaded MSI against `latest.json` |
| Compression core | `borncompress-core` crate | Bitrate, trim, command builder, runner, duration/progress parser, update helpers |
| Video processing | FFmpeg (single external `ffmpeg.exe`) | Probe duration, render trim frames, H.264/AAC encode |
| Packaging | Cargo + `native/package.ps1` | Stages lean self-contained `dist\` (no ffprobe, no unused WebView2) |
| Installer | WiX 3.11 MSI (`installer/`) | Per-machine (UAC), `C:\Program Files\BornCompress`, Start Menu + Desktop shortcuts, registers sparse context-menu MSIX |
| Auto-update | GitHub Releases + `latest.json` | Launch check, SHA-256 verified MSI, `msiexec /passive` |
| Shell extension | C++ COM DLL + sparse MSIX | Native Windows 11 modern context menu, installed by the MSI |
| License | MIT | Open, permissive |

## Entry Points

1. **WinUI 3 window** — drop/choose a video, optionally Trim, then Compress
2. **Right-click Context Menu** — "Compress to ~19MB" launches `BornCompress.exe <path>` on the Trim screen
3. **CLI** — `BornCompress-cli.exe <video> [--fast] [--yes]`
4. **Auto-update** — once on launch, compares the app version with the latest GitHub Release

## Context Snapshot

- Rust workspace in `native/`: `core` (library), `gui` (`BornCompress.exe`), `cli` (`BornCompress-cli.exe`), `bench` (`encode-bench.exe`)
- English-only UI; copy is trimmed to avoid botsplaining (see [[DESIGN]])
- Windows target (WinUI 3 + self-contained Windows App Runtime beside the exe)
- Fix version `1.5.3` in `native/Cargo.toml`; tag `v1.5.3` triggers `.github/workflows/release.yml`
- FFmpeg is the only bundled media binary; `ffprobe` was removed
- Output is H.264 video + AAC audio in MP4

## When to Read This

- Starting work on this project for the first time
- Need to understand what this project is and who it's for
- Onboarding as a new contributor or AI agent

Read with:

- `docs/architecture/structure.md` [[docs/architecture/structure]]
- `docs/reference/ui-strings.md` [[docs/reference/ui-strings]]

## Getting Help

| Source | Link |
|--------|------|
| GitHub Issues | https://github.com/borncode-app/discord-video-compressor/issues |
| FFmpeg Docs | https://ffmpeg.org/documentation.html |
| windows-reactor Docs | https://docs.rs/windows-reactor |
| WiX Toolset Docs | https://wixtoolset.org/docs/ |

## Resources

- `README.md` [[README]] — end-user installation and usage guide
- `LICENSE` — MIT License
- `native/Cargo.toml` — workspace version and pinned dependency versions
- `assets/brand/` — BornCompress logo, icon, banner (from the brand kit)

## Development Notes

- Author: Piyabordee
- AI-Assisted Development: 100% developed with AI assistance (Author designed logic, AI implemented code)
- First Release: v1.0.0 (current: v1.5.3, 19MB-only target, remembered Save-to folder, unpackaged context-menu launches, Explorer selection with spaced paths)

---

Related: [[docs/architecture/structure]] | [[docs/features/entry-modes]] | [[docs/reference/ui-strings]] | [[README]]
