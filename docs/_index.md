# Documentation Index

> Navigation hub for all project documentation.
> Start here to find what you need.

---

## Quick Links

- [[CLAUDE]] — project hub (AI reads this first)
- [[README]] — user-facing introduction and installation guide
- [[decisions]] — design decisions log
- [[DESIGN]] — design system for the BornCompress WinUI 3 app

---

## Project

| Doc | Description |
|-----|-------------|
| `docs/project/overview.md` [[docs/project/overview]] | Project identity, purpose, tech stack, entry points |
| `DESIGN.md` [[DESIGN]] | WinUI 3 design direction, states incl. Trim/update banner, copy rules, screenshots |

## Architecture

| Doc | Description |
|-----|-------------|
| `docs/architecture/structure.md` [[docs/architecture/structure]] | Rust workspace crates, UI state machine, trim/update workers, threading |

## Features

| Doc | Description |
|-----|-------------|
| `docs/features/compression-workflow.md` [[docs/features/compression-workflow]] | Trim, bitrate formula, FFmpeg command, progress, cleanup, troubleshooting |
| `docs/features/entry-modes.md` [[docs/features/entry-modes]] | GUI + trim, CLI, right-click context menu, launch-only auto-update |

## Integrations

| Doc | Description |
|-----|-------------|
| `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]] | Single `ffmpeg.exe`: discovery, duration probe, trim args, frame extraction, troubleshooting |
| `docs/integrations/shell-extension.md` [[docs/integrations/shell-extension]] | Windows 11 COM shell extension, MSIX packaging, app lookup |

## Build & Testing

| Doc | Description |
|-----|-------------|
| `docs/build/build-and-release.md` [[docs/build/build-and-release]] | Cargo, `native\package.ps1`, WiX MSI, release workflow, MSIX, checklist |
| `docs/testing/testing-strategy.md` [[docs/testing/testing-strategy]] | 30 cargo tests, fake FFmpeg, update tests, manual GUI/MSI checklist |

## Reference

| Doc | Description |
|-----|-------------|
| `docs/reference/constants.md` [[docs/reference/constants]] | Tunable constants, bitrates, FFmpeg parameters, Discord limits |
| `docs/reference/ui-strings.md` [[docs/reference/ui-strings]] | English UI strings for app, Trim, update banner, CLI, menus |

---

## External Resources

- [FFmpeg Documentation](https://ffmpeg.org/documentation.html)
- [windows-reactor](https://docs.rs/windows-reactor) — pinned WinUI 3 Rust crate (`0.101.0`)
- [windows-pickers](https://docs.rs/windows-pickers)
- [WiX Toolset](https://wixtoolset.org/docs/) — MSI authoring
- [Inno Setup Docs](https://jrsoftware.org/ishelp/index.php) — historical (no longer used)
- [Discord Upload Limits](https://support.discord.com)

---

Related: [[CLAUDE]] | [[decisions]] | [[README]]
