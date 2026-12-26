# BornCompress - Project Hub

> Central operational hub for AI agents working on this codebase.
> Full documentation: [[docs/_index]].
> Stable rules: `./.claude/rules/`.

---

## Identity

| Field | Value |
|-------|-------|
| Name | BornCompress |
| Type | Desktop utility (Windows 10/11, WinUI 3) |
| Stack | Rust 1.95+, windows-reactor 0.101 (WinUI 3), windows-pickers, windows-sys (Shell + WinHTTP), FFmpeg, WiX 3.11 MSI, C++ shell extension |
| Version | 1.5.4 |
| License | MIT |

---

## Read First

- `./.claude/rules/*` - stable rules (always apply)
- `docs/_index.md` [[docs/_index]] - full documentation map
- `docs/project/overview.md` [[docs/project/overview]] - project identity and context
- `README.md` [[README]] - user-facing introduction

---

## Task Routing

| Task | Read First |
|------|------------|
| Modifying compression / bitrate logic | `docs/features/compression-workflow.md` |
| Trim UI or FFmpeg trim args | `docs/features/compression-workflow.md`, `docs/features/entry-modes.md` |
| Adding or modifying UI strings (English) | `docs/reference/ui-strings.md`, `DESIGN.md` |
| Changing FFmpeg commands or path discovery | `docs/integrations/ffmpeg.md` |
| Auto-update / GitHub release workflow | `docs/build/build-and-release.md`, `docs/architecture/structure.md` |
| Installer (MSI) or MSIX shell extension | `docs/build/build-and-release.md`, `docs/integrations/shell-extension.md` |
| Writing tests | `docs/testing/testing-strategy.md` |
| Tuning constants or Discord limits | `docs/reference/constants.md` |
| Adding new entry mode or CLI behavior | `docs/features/entry-modes.md` |

---

## Directory Tree (Authoritative)

```text
discord-video-compressor/
├── .claude/rules/               # Stable rules (coding style, English UI, no botsplaining)
├── .github/workflows/release.yml # Tag v* -> tests, package, MSI, latest.json, GitHub Release
├── docs/
│   ├── _index.md                # Documentation navigation hub
│   ├── project/overview.md      # Project identity and context
│   ├── architecture/structure.md # Crates, state machine, threading, update
│   ├── features/
│   │   ├── compression-workflow.md  # Core compression + trim workflow
│   │   └── entry-modes.md       # GUI, CLI, context menu modes
│   ├── integrations/
│   │   ├── ffmpeg.md            # FFmpeg usage, trim, frame extraction, parameters
│   │   └── shell-extension.md   # Windows COM shell extension
│   ├── build/build-and-release.md # Cargo, package, MSI (WiX), release workflow, MSIX
│   ├── testing/testing-strategy.md # Rust tests + manual checklist
│   ├── reference/
│   │   ├── constants.md         # Tunable constants and Discord limits
│   │   └── ui-strings.md        # English UI string reference
│   └── demo/                    # README screenshots
├── native/
│   ├── Cargo.toml               # Workspace (version 1.5.4): core, gui, cli, bench
│   ├── package.ps1              # cargo build + stage lean dist/
│   └── crates/
│       ├── core/                # Compression logic, FFmpeg runner, trim, update, WinHTTP
│       ├── gui/                 # windows-reactor app -> BornCompress.exe
│       ├── cli/                 # Console CLI -> BornCompress-cli.exe
│       └── bench/               # encode-bench developer tool
├── installer/
│   ├── BornCompress.wxs         # Per-machine WiX MSI source
│   ├── build-msi.ps1            # Downloads WiX 3.11, generates file fragment, builds MSI
│   ├── Ui.wxs                   # Installer pages
│   ├── make-art.ps1             # Renders assets/hero.bmp from the logo
│   ├── shell/                   # MSI helper scripts: trust cert + register sparse MSIX
│   └── assets/                  # hero.bmp
├── shell_extension/             # Windows COM shell extension (C++) + MSIX script
├── assets/brand/                # borncompress logo, icon, banner (replaces old brand)
├── dist/                        # Staged runnable app (gitignored)
├── DESIGN.md                    # BornCompress design system
├── CLAUDE.md / AGENTS.md        # This hub
├── decisions.md                 # Design decisions log
├── README.md                    # User-facing documentation
└── LICENSE                      # MIT License
```

---

## Quick Commands

```powershell
.\native\package.ps1                                  # build workspace + stage dist/
.\installer\build-msi.ps1                             # -> installer\out\BornCompress-Setup.msi
native\target\release\BornCompress.exe                # run GUI (or dist\BornCompress.exe)
native\target\release\BornCompress-cli.exe "video.mp4" # CLI (--fast / --yes / --version)
cargo test --workspace --manifest-path native\Cargo.toml
cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench
```

---

## Working Rules

1. **English-only UI, no botsplaining** - all user-facing strings are English; no filler captions, no narration of controls, no disclaimers. Check [[docs/reference/ui-strings]] and `DESIGN.md`.
2. **FFmpeg only** - no ffprobe. Use `borncompress_core::find_ffmpeg` and handle the missing case (GUI InfoBar, CLI message + exit 1).
3. **Core owns the rules** - bitrate, trim args, command building, copy threshold, long-video threshold, progress/duration parsing, frame extraction, update logic and cleanup live in `crates/core`; GUI and CLI call them.
4. **Target output ~19 MB** - 18.2 MB target for Discord's 20 MB free limit (raised from 10 MB in August 2026), with a 19.5 MiB copy/remux limit for untrimmed inputs; keep the constants in `crates/core`, see [[docs/reference/constants]].
5. **windows-reactor is pinned** - `=0.101.0` is a preview API with no MediaPlayerElement; trim plays video through `MediaPlayer` frame-server mode into a `SwapChainPanel` (`gui/src/player.rs`), with FFmpeg stills as fallback. Keep UI code thin; blocking work stays on worker threads and returns through `ComponentCompletion`; UI updates only on the UI thread.
6. **Version + release stay in sync** - `native/Cargo.toml` is the single version source (`1.5.4`); tags are `vX.Y.Z` and must match it; the release workflow uploads `BornCompress-Setup.msi` + `latest.json` for the in-app updater.

---

## Doc Workflow

When creating or significantly modifying a feature:

1. Create or update the feature doc in `docs/features/` (or appropriate category)
2. Add wiki links in the doc's Related section
3. Add entry to the Documentation Map below
4. Update `docs/_index.md` if a new doc was created
5. Update `decisions.md` if a design choice was made

### Where to put docs

| Category | Path | When |
|----------|------|------|
| Feature workflow | `docs/features/` | New user-facing behavior |
| Architecture | `docs/architecture/` | Structural changes |
| Reference | `docs/reference/` | New constants, config options |
| Build/release | `docs/build/` | Build process changes |
| Integration | `docs/integrations/` | External tool changes |

---

## Documentation Map

### Project
- [[docs/project/overview]] - purpose, users, tech stack, resources
- [[DESIGN]] - BornCompress design system applied to this app

### Architecture
- [[docs/architecture/structure]] - crates, UI state machine, trim workers, update flow, threading

### Features
- [[docs/features/compression-workflow]] - bitrate calculation, trim, FFmpeg execution, progress tracking, troubleshooting
- [[docs/features/entry-modes]] - GUI, CLI, auto-update, and right-click context menu modes

### Integrations
- [[docs/integrations/ffmpeg]] - FFmpeg path discovery, duration probe, trim/frame extraction, parameters
- [[docs/integrations/shell-extension]] - Windows COM shell extension, build, install, registry

### Build
- [[docs/build/build-and-release]] - Cargo, `native/package.ps1`, WiX MSI, release workflow, MSIX, checklist

### Testing
- [[docs/testing/testing-strategy]] - cargo tests, fake FFmpeg, update/trim tests, manual checklist

### Reference
- [[docs/reference/constants]] - tunable constants, impact analysis, Discord limits
- [[docs/reference/ui-strings]] - English UI string reference table

---

## Key Warnings

- **English-only UI, no botsplaining** - see [[docs/reference/ui-strings]] and `DESIGN.md`
- **FFmpeg required but not in repo** - single `ffmpeg.exe`; see [[docs/integrations/ffmpeg]]
- **Bitrate formula is approximate** - output may vary; see [[docs/reference/constants]]
- **NVENC can overshoot on long low-bitrate inputs** - use `BORNCOMPRESS_ENCODER=x264`; see [[docs/reference/constants]]
- **Context menu is video-only** - never register under `*`; see [[docs/integrations/shell-extension]]
- **Videos over 5 minutes ask first** - based on the selected trim duration; GUI `ContentDialog`, CLI console prompt / `--yes`
- **Trim is GUI-only** - CLI has no trim flags yet; trim adds `-ss`/`-t` to the same FFmpeg encode
- **Closing the window or cancelling must stop FFmpeg and delete the partial output** - verified via worker join on drop and cleanup tests
- **Auto-update runs on launch only** - GitHub `releases/latest` → `latest.json` → `BornCompress-Setup.msi` (SHA-256 verified, per-machine `msiexec /passive`; Windows shows UAC)
- **Context-menu launch must stay unpackaged** - the extension runs in a packaged `dllhost` surrogate and its child processes inherit that package identity, which gives a gray placeholder taskbar icon. `LaunchFromExplorer` starts the app through the desktop Explorer instead; `ShellExecuteW` is only the fallback. The manifest's `Executable` does not affect this. Verify by invoking the registered command, not by launching the exe
- **GUI settings** - `%APPDATA%\BornCompress\settings.json` remembers the last Save-to folder and the Trim volume; write through `update_settings` so one setting never erases another. The CLI ignores it

---

## Definition of Done

- [ ] Change implemented with minimal scope
- [ ] Related docs updated when behavior changed
- [ ] Commit is scoped to one issue/change set
- [ ] `decisions.md` updated for lasting design choices
- [ ] `CLAUDE.md` updated to match current project state

---

## Session Closeout

At the end of each work session:

1. Update `CLAUDE.md` to match current project state
2. Update `decisions.md` with new stable decisions
3. Re-check Documentation Map and links

---

## Related

- [[docs/_index]] - documentation navigation
- [[README]] - user-facing intro
- `./.claude/rules/` - stable rules
- [[decisions]] - design decisions log
