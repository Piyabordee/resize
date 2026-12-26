# Design Decisions

> Records notable design choices and their rationale.
> Add new entries at the top.

---

## 2026-12-27: Launch through Explorer, title bar icon and remembered Trim volume (1.5.4)

- **Decision**: The context menu extension asks the desktop's Explorer process to start `BornCompress.exe` (`IShellWindows` -> `IShellDispatch2::ShellExecute`), with `ShellExecuteW` as fallback. The title bar shows the BornCompress icon. The Trim bar has a volume slider next to Mute, and level and mute are saved in `settings.json`.
- **Why**: 1.5.2 did not fix the gray taskbar icon. The installed 1.5.3 process still had package identity, because children of the packaged COM surrogate (`dllhost`) inherit it whatever the manifest's `Executable` says. The 1.5.2 check used a stand-in launcher instead of the registered command and missed this. Explorer has no package identity, so neither does the app it starts. `window_frame` draws a title bar without an icon, so the app now builds its own `TitleBar`. An inline slider was chosen over a flyout, which closed at times during testing and hid the control.
- **Impact**: Settings writes now merge into the existing file. Volume only affects the preview, never the compressed file. Version 1.5.4.

## 2026-12-27: Show in folder passes a raw Explorer argument (1.5.3)

- **Decision**: Build `/select,"<output path>"` and pass it through `std::os::windows::process::CommandExt::raw_arg` to `explorer.exe`.
- **Why**: Passing `/select,<path>` as a normal Rust `Command` argument makes the standard quoting wrap the whole token as `"/select,<path>"` when the path contains spaces; Explorer then ignores the selection and opens Documents. Quoting only the path matches what Explorer expects and selects the output in its real folder.
- **Impact**: `explorer_select_arg` is unit-tested with spaced and Thai paths; CLI and compression logic unchanged. Version 1.5.3.

## 2026-12-27: Unpackaged context-menu launch and remembered Save-to folder (1.5.2)

> The launch part did not work and is superseded by 1.5.4.

- **Decision**: Point the sparse MSIX `<Application Executable>` at `BornCompress-cli.exe` (with `AppListEntry="none"`) instead of `BornCompress.exe`, so the context menu's `ShellExecuteW` on `BornCompress.exe` starts it unpackaged. Persist the folder of any output path chosen in the GUI's Save dialog to `%APPDATA%\BornCompress\settings.json` and use it for new inputs and later runs when the folder still exists.
- **Why**: Launching `BornCompress.exe` through the sparse package gives it package identity, so Windows ignores the window icon (`AppWindow.SetIcon`) and draws the gray placeholder taskbar icon because the package has no app list entry/logo resolution. Unpackaged launch uses the embedded window icon (blue pyramid). Users who pick a Save-to folder expect subsequent outputs (and the Save dialog) to default there instead of next to every source file.
- **Impact**: `default_output_path(input, output_dir)` takes an optional remembered folder; `load_default_output_dir()` / `remember_output_dir()` live in core; CLI passes `None` (still writes next to the input). Changing the package's Application Executable does not affect COM server registration; the context menu still opens the app on Trim. Version 1.5.2.

## 2026-12-27: 19MB-only target, 9MB preset removed (1.5.1)

- **Decision**: Make ~19MB the only output size. `TARGET_FILESIZE_MB` is 18.2 MB, `COPY_MAX_BYTES` is 20,447,232 (19.5 MiB), outputs are `{stem}_compressed_19mb.mp4`, and the primary button, window error and context menu read ~19MB / 19 MB. Remove `TargetSize`, the GUI `Output size` radio group and the CLI `--19mb` flag; the GUI window returns to 460 × 384.
- **Why**: Owner direction while 1.5.0 (dual ~9MB / ~19MB) was rolling out: keep only the ~19MB target for Discord's 20 MB free upload limit and remove the old 9MB option that leaves half the allowance unused.
- **Impact**: Supersedes the 1.5.0 optional ~19MB entry. GUI/CLI always target 18.2 MB and copy/remux untrimmed inputs up to 19.5 MiB. `shell_extension/CompressVideoExtension.cpp`, `installer/BornCompress.wxs` and `AppxManifest.xml` descriptions switch to ~19MB; the legacy `CompressTo9MB` registry cleanup keys stay. Version 1.5.1.

## 2026-12-27: Optional ~19MB output size for Discord's 20 MB free limit

- **Decision**: Add `TargetSize { Mb9 (default), Mb19 }` to `borncompress-core`. `Mb19` targets 18.2 MB and copies/remuxes untrimmed inputs up to 19.5 MiB; its output is `{stem}_compressed_19mb.mp4`. The GUI adds an `Output size` radio group (~9MB / ~19MB) whose selection updates an untouched default output name and the primary button label; the CLI adds `--19mb`; `BornCompress.exe` accepts `--19mb` too. Both modes keep Fast mode, the 5-minute warning and 128 kbps AAC.
- **Why**: Discord raised its free upload limit from 10 MB to 20 MB in August 2026 (Discord Help Center), so the original ~9MB target leaves half the allowance unused. An 18.2 MB target keeps a 1.8 MB margin under 20 MB, mirroring the 8.2 MB target under 10 MB. Keeping ~9MB as the default avoids changing existing output names and still serves tighter caps.
- **Impact**: `EncodeOptions.target_mb` receives `TargetSize::target_mb()`; `should_copy_source()` takes a `TargetSize`; `default_output_path(input, target)` moves to core for both GUI and CLI. The MSIX context menu still registers one verb (`Compress to ~9MB`) that opens ~9MB mode; switch Output size on the main screen for ~19MB. Version 1.5.0.

## 2026-12-27: Desktop shortcut restored for MSI installs

- **Decision**: The per-user MSI creates a `BornCompress` shortcut on the Desktop alongside the Start Menu shortcut, and keeps the standard uninstall entry in Settings > Apps plus the installer maintenance page.
- **Why**: The old Inno Setup installer created a Desktop icon and an uninstall entry; the MSI rewrite only created the Start Menu shortcut, so upgrades had no icon on the Desktop.
- **Impact**: `installer/BornCompress.wxs` gains a `DesktopShortcut` component; uninstall removes both shortcuts. Version bumped to 1.4.1 for the release/auto-update path.

## 2026-12-27: FFmpeg 9.1 compatibility and 8-bit output (1.4.4)

- **Decision**: Pin the release workflow's FFmpeg to 9.1 essentials (SHA-256 checked), replace `-vsync 0` with `-fps_mode passthrough`, and always pass `-pix_fmt yuv420p`.
- **Why**: Release 1.4.3 bundled the then-latest FFmpeg 9.1, which removed `-vsync`; every non-Fast encode failed with `Unrecognized option 'vsync'`. Separately, 10-bit/HDR inputs fail `h264_nvenc` on the probe-passing GTX 1650 because NVENC H.264 takes only 8-bit here; forcing `yuv420p` fixes it.
- **Impact**: 1.4.4 works with both the older local 2025-08 FFmpeg and 9.1, including 10-bit 1080p and 4K60 8-bit inputs. Dist grows to ~163.6 MB and the MSI to ~49.1 MB because FFmpeg 9.1 is larger. Release builds no longer track unpinned FFmpeg releases.

## 2026-12-27: The per-machine MSI removes per-user copies itself

- **Decision**: After `InstallFinalize`, the MSI starts `remove-per-user.ps1` as the user without waiting. It uninstalls per-user products with our UpgradeCode, then deletes shortcuts that pointed at the removed copy. The context menu reads `HKLM` before `HKCU`.
- **Why**: Windows Installer's `FindRelatedProducts` skips products in the other install context, so 1.4.1 to 1.4.2 left two copies and duplicate shortcuts. A nested uninstall cannot run inside the MSI transaction, and the shared shortcut components keep the old `.lnk` files alive.
- **Impact**: Fixed in 1.4.3, including machines that already have both copies.

## 2026-12-27: Per-machine MSI with bundled sparse shell package

- **Decision**: The MSI is per-machine (`Program Files\BornCompress`, Public Desktop, All Users Start Menu, UAC) and builds/signs/registers the sparse MSIX context-menu package itself. The signer certificate is trusted in `LocalMachine\TrustedPeople` by an elevated MSI action and removed on uninstall.
- **Why**: Windows 11's main right-click menu only shows packaged `IExplorerCommand` entries, and the AppX deployment service will not trust a self-signed certificate placed only in `CurrentUser\Root` or `TrustedPeople`. A per-user MSI therefore showed no menu at all on a clean install, while a real trusted code-signing certificate is not available yet. This matches the old Inno Setup behaviour (admin install + desktop icon + uninstall entry).
- **Impact**: UAC prompt on install, uninstall and auto-update (`msiexec /passive`); install path and CLI examples move to `C:\Program Files\BornCompress`; 46 installed files (39 dist + `CompressVideoExtension.dll` + `shell\` helpers/package); the sparse package is ~19 KB instead of a 23 MB full MSIX. Uninstall removes package, cert, app, both shortcuts and registry keys. Version 1.4.2.

## 2026-12-27: Right-click opens the Trim screen

- **Decision**: `BornCompress.exe <path>` now selects the file and opens Trim instead of starting compression. The context menu calls the same command.
- **Why**: A right-click on a clip usually means choosing the part to keep. Trim already offers Play, Reset, Apply and Cancel; Cancel leaves the clip selected for a direct compress.

## 2026-12-27: Own installer screens instead of WixUI

- **Decision**: Replace `WixUI_InstallDir` with dialogs in `installer/Ui.wxs`. Installing is one click; there are no license or folder pages. Allow same-version upgrades and set `MSIFASTINSTALL=3`.
- **Why**: The stock pages showed placeholder license text and black titles over dark artwork. MIT needs no acceptance, and the per-user folder is fixed.
- **Impact**: `hero.bmp` replaces `banner.bmp` and `dialog.bmp`. No restore point is made during install. Files that FFmpeg cannot read are no longer copied as a finished result, even when they are small enough to skip encoding.

## 2026-12-27: Real video playback and Photos-style Trim screen

- **Decision**: Replace the preview frame, 9-frame filmstrip and Start/End sliders with a Trim screen modelled on the layout of Windows Photos: video, one bar with play, track with two handles and playhead, and mute. Play the source with `Windows.Media.Playback.MediaPlayer` in frame-server mode, copied into a D3D11 composition swap chain on `SwapChainPanel`.
- **Why**: Choosing a cut needs motion and sound, not stills. `windows-reactor` has no `MediaPlayerElement`, but the system player needs no bundled runtime. Only the layout idea comes from Photos; no Microsoft code or assets are used.
- **Impact**: New `gui/src/trim.rs` and `gui/src/player.rs`; new pinned `windows` =0.101.0 dependency. Formats without a Windows decoder (FLV, for example) fall back to FFmpeg stills with Play disabled. This replaces the filmstrip and slider parts of the 2026-12-26 entry.

## 2026-12-26: BornCompress rebrand, native trim, auto-update, per-user MSI

- **Decision**: Rebrand to **BornCompress** using the `assets/brand/borncompress-*` art (icon embedded in `BornCompress.exe`; MSI/MSIX logos and installer BMPs updated). Add a native WinUI 3 Trim screen (frame preview + 9-frame filmstrip + native Start/End sliders) that applies `-ss`/`-t` inside the same FFmpeg compression pass instead of making an intermediate clip. Drop FFmpeg/FFprobe dependency to a single `ffmpeg.exe` (duration is parsed from `ffmpeg -i` metadata). Add a launch-only GitHub Releases update check via WinHTTP: compare the app version with `latest` release, show an inline banner, download `BornCompress-Setup.msi`, verify SHA-256 from `latest.json`, start `msiexec /passive` and exit. Replace Inno Setup with a WiX 3.11 per-user MSI (`installer/BornCompress.wxs`) installing to `%LOCALAPPDATA%\BornCompress` with HKCU video-only menu keys, Start Menu shortcut, `RemoveFolder` cleanup, and no elevation prompt. Add `.github/workflows/release.yml` on `v*` tags that tests, stages, builds the MSI, writes `latest.json` and publishes the GitHub Release. Prune runtime locales to `en-us` and drop the unused WebView2 core DLL; stage 39 files / 152 MB, MSI 45.6 MB.
- **Why**: The Photos-style scrubbing timeline needs a media player control that windows-reactor 0.101 does not expose; the filmstrip + preview frame + sliders give precise native trimming with the same single-pass encode as before. Trimming a 2-minute clip to 10 seconds then compresses only the 10-second clip (no 5-minute warning for short selections). Per-user MSI removes UAC friction and installs/updates cleanly without admin; keeping FFmpeg as the only bundled binary cuts ~98 MB from the package; removing ffprobe also simplifies discovery/error copy (`FFmpeg is missing`). The release workflow keeps the app and the GitHub release/update manifest in lockstep.
- **Impact**: `TrimRange` was added to `borncompress-core` and threaded through `build_ffmpeg_command`, GUI trim state/workers, and trim tests; CLI remains untrimmed. `ffprobe.exe` is no longer copied or bundled; `get_video_duration` parses `Duration:` from ffmpeg stderr. Env vars are now `BORNCOMPRESS_ENCODER`, `BORNCOMPRESS_FAST`, `BORNCOMPRESS_THEME`, `BORNCOMPRESS_UPDATE_FEED` (legacy `BORNCODE_*` still accepted). Crate/package names and binaries renamed to `borncompress-*` / `BornCompress.exe` / `BornCompress-cli.exe`. Shell extension resolves the installed exe from `HKCU\Software\BornCompress\InstallDir` with a `%LOCALAPPDATA%\BornCompress` fallback; `register.reg`/`unregister.reg` removed. Version bumped to 1.4.0; MSIX manifest 1.4.0.0. Known limitation unchanged: NVENC can overshoot 10 MB on long low-bitrate inputs.

---

## 2026-12-26: Rust + WinUI 3 (windows-reactor) rewrite

- **Decision**: Replace Python/Tkinter/PyInstaller with a Rust workspace: `crates/core` (logic + FFmpeg runner), `crates/gui` (`windows-reactor = 0.101.0`, WinUI 3, self-contained runtime, binary name `app.exe`), `crates/cli` (`app-cli.exe`), and `crates/bench`. The GUI is one window with an Idle → Working → Done state machine, in-place progress, inline InfoBar errors, and a ContentDialog for the over-5-minute warning. Right-click launches `app.exe <path>`, which pre-fills the file and auto-starts. App copy was cut back to remove botsplaining (tagline, status prefix, success dialogs, copy/remux explanations). The progress parser port and its 43 recorded cases moved into core tests.
- **Why**: The Tk app could not feel native on Windows 11 and needed a Python + PyInstaller bundle; a prototype of the Rust WinUI 3 build opened its window in ~90–120 ms (first launch ~425 ms; staged `dist\app.exe` ~300–340 ms) versus Tk ~390 ms and the PyInstaller exe ~1.4 s. Keeping one language removes the PyO3 bridge and the Python test/runtime stack.
- **Impact**: `app.py`, pytest tests, `VideoCompressor9MB.spec`, `requirements*.txt`, `pytest.ini`, the PyO3 parser crate and Python bench script were removed (bench ported to Rust). `native\package.ps1` stages `dist\` with runtime DLLs, `app.exe`, `app-cli.exe`, assets and FFmpeg; Inno Setup sources `dist\*`. MSIX manifest bumped to `1.3.0.0`. `windows-reactor` is pinned because it is a preview API. CLI over-5-minute prompt is now a console `[y/N]` prompt with `--yes` for scripts. `BORNCODE_THEME` is a hidden QA knob for light/dark screenshots. Known limitation carried over: NVENC can overshoot 10 MB on long low-bitrate inputs; `BORNCODE_ENCODER=x264` avoids it.

---

## 2026-12-07: Auto NVENC, Fast mode, and copy the already-small

- **Decision**: Select `h264_nvenc` when a one-frame test encode succeeds, otherwise `libx264 -preset faster`. Add an opt-in Fast mode (720p / 30 fps) in the GUI and `--fast` in the CLI. Inputs at or below 9.5 MiB are copied (MP4) or remuxed (`-c copy`) without re-encoding. Use the final BornCode logo with the play mark.
- **Why**: The encoder is the real speed lever; measured 3.03x for NVENC p1 and 3.1x with Fast mode versus the old medium preset. A file already under the Discord limit does not need a lossy pass at all. The Rust parser only removes progress-loop overhead.
- **Impact**: NVENC output can slightly overshoot 8.2 MB (benchmark 8.48 MB) but stays under 10 MB. `BORNCODE_ENCODER=nvenc|x264` overrides detection; `BORNCODE_FAST=1` enables Fast mode for right-click runs. Copy path bypasses the 5-minute warning because there is no encode.

---

## 2026-12-06: BornCode rebrand, English UI, and `faster` preset

- **Decision**: Rebrand the app as **BornCode Compress** (logo, icon, colours, installer, MSIX assets), switch all UI/CLI strings to English, and change the x264 preset from `medium` to `faster`. The Explorer item stays the short, functional `Compress to ~9MB` so the menu stays compact.
- **Why**: The brand kit is the product identity; the UI is now English-only for a wider audience. The encode benchmark (20 s 1080p, 8.2 MB target) measured `faster` at 1.46x the speed of `medium` with the same VMAF (92.8 vs 92.9), so it is a free win. NVENC is ~3x faster but needs a supported GPU and overshoots the 8.2 MB target.
- **Impact**: `format_duration()` replaces the Thai formatter; tests and docs use English strings. `dist/app.exe` embeds the logo assets. The MSIX package version is `1.0.4.0`. `bench/encode_bench.py` records the preset/NVENC comparison.

---

## 2026-12-06: Video-only context menu and 5-minute warning

- **Decision**: The Explorer command is registered only for video extensions (MSIX `ItemType` per extension, Inno Setup `SystemFileAssociations\video`, manual `register.reg` per extension), never under `*`. The C++ `GetState()` returns `ECS_HIDDEN` unless every selected item is a video. Videos longer than 5 minutes (`MAX_WARN_DURATION_SECONDS = 300`) ask Yes/No before compression in GUI, CLI, and right-click modes.
- **Why**: A `*` registration made "Compress to ~9MB" appear on documents, folders, and programs. Long videos cannot reach ~8.2 MB without a large quality drop and take much longer to encode, so the user should decide before the process starts.
- **Impact**: Old `*` registry keys must be removed on upgrade. The bitrate validation still runs before the warning, so an impossible video still fails fast with the existing Thai error instead of asking.

## 2026-12-06: Rust port of parse_ffmpeg_time

- **Decision**: Move the per-line FFmpeg progress parser to Rust (`rust/parse-ffmpeg-time-rs`, PyO3) with rust-anything. `app.py` loads it from the generated enable block (moved above `if __name__ == "__main__"` so the running app uses it too) and falls back to Python when the module is absent.
- **Why**: It is the only CPU work the app does while FFmpeg runs. rust-anything recorded 43 cases, `gate` passes, and the report measures 2.6x (1.3 µs → 502 ns per call, bridge included). Overall compression time stays FFmpeg-bound.
- **Impact**: PyInstaller now bundles `_native.pyd`; rebuild with `rust-anything build` after changing `port.rs`. The `.pyd` is git-ignored, so a fresh clone falls back to Python until built.

---

## 2026-07-11: Shared progress popup with thread-safe UI updates

- **Decision**: Extract `build_ffmpeg_command()` (validate + build FFmpeg args) and `show_compress_progress()` (progress window) as shared functions for GUI and CLI modes, still inside app.py. The FFmpeg-reading thread only writes to shared state; widgets update from the main thread via `after()` polling.
- **Why**: The duplicated popup caused a real bug — CLI/right-click mode skipped the too-long-video check and launched FFmpeg with a negative bitrate. The old code also updated Tkinter widgets from a background thread, violating the project's own thread-safety rule.
- **Impact**: CLI/right-click errors now show a dialog (users without a console see failures). Any popup change now happens in one place. app.py stays a single-file monolith.

## 2026-05-16: Obsidian-compatible documentation system

- **Decision**: Install a modular documentation system with hub-and-spoke architecture, migrating content from the monolithic AGENTS.md into focused docs.
- **Why**: AGENTS.md was 47KB — too large for a single AI context window. Modular docs let agents load only what they need. Wiki links enable Obsidian graph navigation.
- **Impact**: All AGENTS.md content is preserved across 10 focused docs. AGENTS.md removed after verification (Phase 4).

## 2026-03-15: 8.2 MB target size (not 10 MB)

- **Decision**: Target output is 8.2 MB, not the full 10 MB Discord Free Tier limit.
- **Why**: Bitrate calculations are approximate because FFmpeg uses variable bitrate encoding. A safety margin prevents output from exceeding the 10 MB hard limit. 8.2 MB was chosen as a practical balance between quality and reliability.
- **Impact**: Anyone tuning `TARGET_FILESIZE_MB` should not exceed ~9.0 MB without accepting risk of Discord rejection.

## 2026-03-15: Single-file architecture (app.py)

- **Decision**: All GUI, CLI, and compression logic lives in a single 282-line Python file.
- **Why**: The application is small enough that a single file is simpler than a package structure. Reduces packaging complexity for PyInstaller. No module imports to manage.
- **Impact**: The file has some code duplication (CLI mode duplicates the progress popup). This is an accepted tradeoff for simplicity.

## 2026-03-15: Tkinter over Qt or web frameworks

- **Decision**: Use Tkinter (Python built-in) for the GUI.
- **Why**: Tkinter requires no external dependencies. The GUI is simple (file pickers, buttons, progress bar). No need for the complexity of Qt or a web stack.
- **Impact**: UI styling is limited to Tkinter's capabilities. Cross-platform look-and-feel varies.

---

Related: [[CLAUDE]] | [[docs/_index]]
