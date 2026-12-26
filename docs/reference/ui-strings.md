# UI Strings

> English UI text used by the app, the CLI, and the Windows context menu.
> Sources of truth: `native/crates/gui/src/main.rs`, `native/crates/cli/src/main.rs`.

---

## Context Snapshot

- All user-facing strings are English (see `.claude/rules/ui-language.md`)
- Brand name: **BornCompress**; window title: **BornCompress**; version 1.5.0
- Output files use `{name}_compressed_9mb.mp4` (default) or `{name}_compressed_19mb.mp4` (`~19MB` / `--19mb`)
- Copy is deliberately minimal: no helper paragraphs, no status prefixes, no success dialogs,
  no explanation of internal copy/remux behavior

## Main Window (`native/crates/gui/src/main.rs`)

| String | Where | Context |
| --- | --- | --- |
| `BornCompress` | `window_frame` | Window title |
| `Drop a video here` | Empty state | Drop affordance (drop works anywhere in the window) |
| `Choose video` | Empty state button | Opens the video picker |
| `Video` | Selected state label | Source row |
| `Output size` | Selected state label | Header/automation name of the `~9MB` / `~19MB` radio group |
| `~9MB` / `~19MB` | Radio buttons | Output target; `~9MB` is the default |
| `Save to` | Selected state label | Output row (`{name}_compressed_9mb.mp4` or `_19mb.mp4` by output size) |
| `Trim` | Selected state label + button | Trim row; button opens the trim screen |
| `Full video` | Trim row title | No trim applied |
| `{start} to {end}` | Trim row title | e.g. `0:02.0 to 0:06.0` |
| `{seconds:.1} s` | Trim row subtitle | e.g. `4.0 s` |
| `Change` | Row buttons | Automation names `Change video`, `Change save location`; trim button is `Trim video` |
| `Unknown size` | Source subtitle | Metadata missing |
| `Fast mode (720p, 30 fps)` | Checkbox | Caps resolution and fps |
| `Compress to ~9MB` / `Compress to ~19MB` | Primary button | Starts compression for the selected output size |
| `Compressing` | Working heading | |
| `{percent}%` | Working state | Hidden until first FFmpeg timestamp |
| `Cancel` / `Cancelling…` | Working button | Cancels FFmpeg; disabled while cancelling |
| `{size:.2} MB` | Done state | Result size |
| `Open video` | Done button | Shell-open output |
| `Show in folder` | Done button | Explorer `/select` on output |
| `Compress another` | Done button | Clears selection and returns to empty state |

## Trim Screen

| String | Context |
| --- | --- |
| `Trim` | Screen heading |
| `{m:ss.t}` | Start time (left) and end time (right), e.g. `0:39.5` |
| `{seconds:.1} s` | Selected duration, e.g. `10.0 s` |
| `Apply` | Accent button; stores the range (the whole video clears it) |
| `Cancel` | Leaves Trim without changing the selection |
| `Reset` | Subtle button; selects the whole video again |
| `Play` / `Pause`, `Mute` / `Unmute` | Automation names of the icon buttons |
| `Trim start, {m:ss.t}` / `Trim end, {m:ss.t}` | Automation names of the handles |

## Confirmation Dialog

| String | Context |
| --- | --- |
| `Compress a {duration} video?` | `ContentDialog` title, e.g. `Compress a 5 min 10 sec video?` (uses selected clip duration) |
| `Output may look softer.` | Dialog body |
| `Compress` | Primary button |
| `Cancel` | Close button (default) |

## Update Banner (launch check)

| String | Context |
| --- | --- |
| `Version {version} is available` | Newer GitHub Release found |
| `Install update` | Button; downloads MSI, verifies SHA-256, runs msiexec and closes |
| `Later` | Subtle button; dismisses until next launch |
| `Downloading update… {percent}%` | Download progress |
| `Couldn't install the update` | Error InfoBar title |
| `Check your connection, or download the installer from GitHub.` | Error InfoBar message |
| `Details` | Expander header for the raw error |

## Errors (`InfoBar` title / message; raw details under `Details`)

| Title | Message |
| --- | --- |
| `FFmpeg is missing` | `Reinstall BornCompress to restore it.` |
| `Couldn't open the file picker` | `Try again.` |
| `Couldn't read this video` | `Choose a different file.` |
| `Video is too long for 9 MB` / `Video is too long for 19 MB` | `Compress a shorter clip.` (uses the selected output size) |
| `Couldn't save the output` | `Choose another save location.` |
| `Compression failed` | `Try another video, or check Details.` |
| `Couldn't start compression` | `Reinstall BornCompress if this keeps happening.` |
| `Couldn't open the video` | `Use Show in folder instead.` |
| `Couldn't open the folder` | `Open Explorer and find the file there.` |

Other UI text: `Details` (Expander header), `Close` (InfoBar close).

## File Dialogs (`windows-pickers`)

| String | Context |
| --- | --- |
| `Choose video` | Open dialog title; filter `Video (*.mp4;*.mkv;*.avi;*.mov;*.webm;*.m4v;*.wmv;*.flv;*.ts;*.mts;*.m2ts;*.mpg;*.mpeg;*.3gp;*.ogv)` plus All files |
| `Save output` | Save dialog title; filter `MP4 video (*.mp4)` plus All files; default extension `mp4`; suggested name follows the selected output size |

## Drop Target

| String | Context |
| --- | --- |
| `Compress video` | Caption shown while dragging a file over the window |

## CLI (`native/crates/cli/src/main.rs`)

| String | Context |
| --- | --- |
| `BornCompress CLI` / `Usage: BornCompress-cli <video> [--fast] [--yes] [--19mb]` | `--help` and missing argument |
| `--fast` / `--yes` / `--19mb` / `--version` | Usage help lines (`--19mb` = compress to ~19 MB instead of ~9 MB) |
| `BornCompress {version}` | `--version` |
| `FFmpeg not found` | Missing dependency, exit 1 |
| `[Warning] Very low video bitrate: {kbps:.2} kbps` | Below 64 kbps |
| `Video is {duration} long; pass --yes to compress it without prompting.` | Over 5 minutes, non-interactive |
| `Video is {duration} long (over 5 min). Compress anyway? [y/N]` | Terminal prompt |
| `Cancelled: user declined a video over 5 minutes` | Declined / non-interactive, exit 1 |
| `Encoder: NVENC` / `Encoder: NVENC (fast 720p/30)` / `Encoder: x264` | Before encoding |
| `OK: {path} ({mb:.2} MB)` | Success, exit 0 |
| `OK (copied, no re-encode): {path} ({mb:.2} MB)` | Untrimmed input within the target copy limit (≤ 9.5 MiB, or ≤ 19.5 MiB with `--19mb`), exit 0 |
| `Compression cancelled` | Cancelled run, exit 1 |
| `ERR: {error}` | Failure, exit 2 |

## Windows Context Menu / Installer

| String | Source | Context |
| --- | --- | --- |
| `Compress to ~9MB` | `shell_extension/CompressVideoExtension.cpp`, `installer/BornCompress.wxs` | Menu item |
| `BornCompress: compress a video to ~9MB for Discord` | `shell_extension/CompressVideoExtension.cpp` | Tooltip |
| `BornCompress` | `installer/BornCompress.wxs`, `AppxManifest.xml` | Product / app display name |
| `BornCompress — compress videos to ~9MB for Discord` | `installer/BornCompress.wxs` | MSI summary description (metadata, not in-app copy) |
| `Compress videos to ~9MB` | `installer/BornCompress.wxs` | Start Menu shortcut description |

### Installer pages (`installer/Ui.wxs`)

| String | Context |
| --- | --- |
| `Install BornCompress` / `Version {version}` / `Install` / `Cancel` | First page |
| `Installing BornCompress` / `Uninstalling BornCompress` | Progress |
| `BornCompress is ready` / `Open BornCompress` / `Close` | Installed |
| `BornCompress is installed` / `Repair` / `Uninstall` | Maintenance |
| `BornCompress was uninstalled` | Uninstalled |
| `Close BornCompress to continue` / `Close and continue` / `Try again` / `Ignore` | App still running |
| `Cancel setup?` / `Cancel setup` / `Continue` | Cancel confirmation |
| `Setup was cancelled` / `Nothing was changed.` | Cancelled |
| `Setup didn't finish` / `Nothing was changed. Run setup again.` | Failed |

## Removed Strings (do not reintroduce)

- `Compress videos for Discord • Right-click on Windows 11` (header tagline)
- `Status: Ready`, `Status: …` prefixes, `Status: Already under 10 MB — copying…`
- `BornCode • …` / `BornCode Compress` branding, success message boxes, `Copied without re-encoding.`
- `Please choose both a source and an output file.`
- Separate Tk progress window strings
- `BornCode Video Compressor (~9MB)` / `BornCode Video Compressor`
- `FFmpeg/ffprobe not found` (no ffprobe anymore)
- `Fast mode (720p · 30 fps)` (middle-dot punctuation)

---

Related: [[CLAUDE]] | [[docs/features/entry-modes]] | [[docs/reference/constants]] | [[README]] | [[DESIGN]]
