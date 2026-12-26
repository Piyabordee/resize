<div align="center">

<img src="assets/brand/borncompress-banner.svg" width="420" alt="BornCompress">

# BornCompress

**Trim a video, compress it to ~9MB or ~19MB, share it on Discord.**

A native Windows app built with Rust and WinUI 3.

[Download](https://github.com/borncode-app/discord-video-compressor/releases/latest/download/BornCompress-Setup.msi) · [Install](#install) · [Use](#use) · [Command line](#command-line) · [Build](#build)

<img src="docs/demo/app-trim.png" width="760" alt="Trimming a two-minute video down to ten seconds">

</div>

## Install

Download [`BornCompress-Setup.msi`](https://github.com/borncode-app/discord-video-compressor/releases/latest/download/BornCompress-Setup.msi)
and open it. It installs to `C:\Program Files\BornCompress` (Windows asks for administrator permission
once), includes FFmpeg, and adds the right-click command.

| 1. Install | 2. Wait a moment | 3. Open |
| :---: | :---: | :---: |
| ![Install page](docs/demo/installer-welcome.png) | ![Installing](docs/demo/installer-progress.png) | ![Ready](docs/demo/installer-done.png) |

You get a Start menu shortcut, a desktop shortcut, the app, and **Compress to ~9MB** in the
Windows 11 right-click menu for video files.

### Repair or uninstall

Open the same installer again, or uninstall from *Settings > Apps > Installed apps*. Uninstalling
removes the app, the Start menu and desktop shortcuts, the right-click command, and its signing
certificate.

| Repair or uninstall | App still open | Uninstalled |
| :---: | :---: | :---: |
| ![Repair or uninstall](docs/demo/installer-maintenance.png) | ![Close the app to continue](docs/demo/installer-in-use.png) | ![Uninstalled](docs/demo/installer-removed.png) |

<details>
<summary>Cancelled and failed setup</summary>

| Confirm cancel | Cancelled | Failed |
| :---: | :---: | :---: |
| ![Confirm cancel](docs/demo/installer-cancel-confirm.png) | ![Cancelled](docs/demo/installer-cancelled.png) | ![Failed](docs/demo/installer-failed.png) |

Both undo everything setup had copied.

</details>

> If you have the older **BornCode Compress**, uninstall it first. The new installer can't remove it.

## Use

### 1. Choose a video

Drop a file on the window or click **Choose video**. Pick **Output size** (`~9MB` or `~19MB`; see [Output size](#output-size)) and the result is saved next to the original as
`{name}_compressed_9mb.mp4` or `{name}_compressed_19mb.mp4` unless you change it.

| Start | Video chosen |
| :---: | :---: |
| ![Empty window](docs/demo/app-empty.png) | ![Video chosen](docs/demo/app-selected.png) |

### 2. Trim it (optional)

Click **Trim**, drag the two handles around the part you want, and press play to check it with sound.
**Apply** keeps the selection. The original file is never changed.

| Trim | Selection applied |
| :---: | :---: |
| ![Trim screen](docs/demo/app-trim.png) | ![Trimmed selection](docs/demo/app-trimmed.png) |

| Key | On a trim handle |
| --- | --- |
| `Left` / `Right` | Move 0.1 s |
| `Shift` + `Left` / `Right` | Move 1 s |
| `Home` / `End` | Jump to the limit |
| `Space` | Play or pause |

### 3. Compress

Click **Compress to ~9MB** or **Compress to ~19MB**. Cancelling or closing the window stops the work and deletes the
unfinished file.

| Compressing | Done |
| :---: | :---: |
| ![Compressing](docs/demo/app-progress.png) | ![Done](docs/demo/app-done.png) |

**Fast mode** outputs 720p at 30 fps. An untrimmed video that already fits the chosen size (≤ 9.5 MiB
for ~9MB, ≤ 19.5 MiB for ~19MB) is copied without re-encoding.

### Output size

Discord's free upload limit is 20 MB (raised from 10 MB in August 2026). **~19MB** targets 18.2 MB
and keeps more quality; **~9MB** stays the default for tighter limits and keeps the original
`_compressed_9mb.mp4` name. Switching **Output size** renames the default output and the primary
button; a save name you picked yourself is kept.

### From the right-click menu

**Compress to ~9MB** opens the clip on the Trim screen in ~9MB mode. It only appears on video files.
For ~19MB from Explorer, leave Trim with **Apply** or **Cancel** and pick **Output size → ~19MB** on the
main screen.

<img src="docs/demo/context-menu-video.png" width="300" alt="Compress to ~9MB in the Windows 11 right-click menu">

### Messages you may see

| Longer than 5 minutes | Too long to fit | Unreadable file |
| :---: | :---: | :---: |
| ![Long video question](docs/demo/app-long.png) | ![Video too long](docs/demo/app-too-long.png) | ![Unreadable video](docs/demo/app-error.png) |

Trimming solves the first two.

### Updates

The app checks GitHub for a new version when it opens, and only then.

| Update available | Downloading |
| :---: | :---: |
| ![Update available](docs/demo/app-update.png) | ![Downloading an update](docs/demo/app-update-download.png) |

The download is checked against its published SHA-256 before it runs. Installing an update asks for
administrator permission once.

### Light theme

The app follows the Windows theme.

| Trim | Main window |
| :---: | :---: |
| ![Trim in light theme](docs/demo/app-trim-light.png) | ![Main window in light theme](docs/demo/app-trimmed-light.png) |

## Command line

`BornCompress-cli.exe` is installed in `C:\Program Files\BornCompress`. It has no trim option.

```powershell
$cli = "C:\Program Files\BornCompress\BornCompress-cli.exe"
& $cli "C:\Videos\clip.mkv"
& $cli --fast "C:\Videos\clip.mkv"   # 720p, 30 fps
& $cli --19mb "C:\Videos\clip.mkv"   # ~19 MB instead of ~9 MB
& $cli --yes "C:\Videos\long.mp4"    # don't ask about videos over 5 minutes
```

The CLI writes `{name}_compressed_9mb.mp4`, or `{name}_compressed_19mb.mp4` with `--19mb`, next to the
source. Exit codes: `0` success, `1` cancelled or FFmpeg missing, `2` failed.

## Good to know

- **Formats:** `.mp4` `.m4v` `.mkv` `.avi` `.mov` `.webm` `.wmv` `.flv` `.ts` `.mts` `.m2ts` `.mpg` `.mpeg` `.3gp` `.ogv`.
  Formats Windows can't play, such as FLV, show still frames in Trim instead of playback.
- **Encoder:** NVENC when the graphics card supports it, otherwise x264.
- **Result over the limit:** NVENC can overshoot on long videos, past 10 MB in ~9MB mode or past
  20 MB in ~19MB mode. Set the environment variable `BORNCOMPRESS_ENCODER=x264` and compress again.

Encoding a 20-second 1080p clip on a Ryzen 5 5600 with a GTX 1650:

| Encoder | Time | VMAF | Size |
| --- | ---: | ---: | ---: |
| NVENC (default) | 2.9 s | 94.0 | 8.48 MB |
| NVENC, Fast mode | 2.9 s | 89.1 | 8.71 MB |
| x264 (no NVENC) | 6.0 s | 92.8 | 8.10 MB |

## Build

You need Rust 1.95+, MSVC Build Tools, the Windows SDK, and `ffmpeg.exe` in the repo root.

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
.\native\package.ps1         # app in dist\
.\installer\build-msi.ps1    # installer\out\BornCompress-Setup.msi
```

The installer script downloads WiX Toolset 3.11 the first time it runs, and builds the C++ context
menu extension plus its small signed MSIX package. To rebuild and register the context menu
manually against an installed copy, run from an elevated PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install
```

### Release

1. Set the version in `native/Cargo.toml`.
2. Push a matching tag, such as `v1.5.0`.

The [release workflow](.github/workflows/release.yml) tests, builds and publishes the installer with
the `latest.json` file that the app's update check reads.

More detail is in the [documentation](docs/_index.md) and the [design guide](DESIGN.md).

## License

[MIT](LICENSE)
