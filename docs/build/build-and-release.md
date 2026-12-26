# Build and Release

> Build the Rust app, stage a lean `dist\`, build the per-user MSI, publish a release, and package the MSIX context menu.

---

## Prerequisites

| Tool | Purpose |
| --- | --- |
| Rust 1.95+ (`x86_64-pc-windows-msvc`) | Builds `BornCompress.exe`, `BornCompress-cli.exe`, tests, bench |
| Visual Studio Build Tools (MSVC linker) | Link Rust binaries |
| Windows SDK (`rc.exe`) | Embeds `borncompress.ico` + version resource into `BornCompress.exe` |
| `ffmpeg.exe` in repo root | Copied to `dist\` and bundled in the MSI (no ffprobe) |
| PowerShell 5.1+ | `native\package.ps1`, `installer\build-msi.ps1` (`Invoke-WebRequest` + `Expand-Archive`) |
| Windows SDK (`MakeAppx.exe`, `SignTool.exe`) + VS C++ tools | Only for the MSIX shell-extension package |
| Inno Setup | **No longer used** (replaced by MSI) |

Pinned preview crates: `windows-reactor`, `windows-pickers`, `windows-sys` all `=0.101.0`. Upgrade
deliberately and rerun the UI checklist.

## 1. Tests

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
```

30 tests: 19 core unit (bitrate, trim command, duration parsing, 43 recorded `parse_ffmpeg_time`
cases, copy/cleanup, update manifest/version + local WinHTTP check/download), 8 core integration
tests with `fake-ffmpeg`, 3 CLI argument tests.

## 2. Stage the app (`native\package.ps1`)

```powershell
.\native\package.ps1
```

- Runs `cargo build --release --workspace` unless `-SkipBuild`.
- Recreates `dist\` with:
  - `BornCompress.exe`, `BornCompress-cli.exe`
  - self-contained Windows App Runtime files staged by `windows-reactor-setup`, pruned to keep only
    `en-us` locale files and `Microsoft.UI.Xaml` assets; `Microsoft.Web.WebView2.Core.dll` dropped
  - `assets\brand\borncompress.ico`
  - `ffmpeg.exe` only (no `ffprobe.exe`)
- Excludes `*.pdb`, `*.d`, `*.rlib`, `fake-ffmpeg.exe`, `encode-bench.exe` and other `.exe` files.
- Current output: **39 files, ~152 MB** (FFmpeg ~94 MiB of it; runtime + apps ~58 MB).
- `native\crates\gui\build.rs` embeds the BornCompress icon and version (`1.4.1.0`, read from
  `CARGO_PKG_VERSION`) via `rc.exe`; warns and skips if `rc.exe` is absent.

## 3. Build the MSI (`installer\build-msi.ps1`)

```powershell
.\installer\build-msi.ps1
```

- Reads the version from `native\Cargo.toml` (`1.4.1`) or takes `-Version`.
- Calls `native\package.ps1` if `dist\BornCompress.exe` is missing (`-SkipPackage` to forbid).
- Downloads WiX Toolset 3.11 binaries to `installer\.tools\wix311` on first use (pinned SHA-256
  `2C1888D5D1DBA377FC7FA14444CF556963747FF9A0A289A3599CF09DA03B9E2E`).
- Generates `installer\out\Files.wxs` (deterministic directory/file IDs, one component per file)
  and compiles `installer\BornCompress.wxs`.
- Output: `installer\out\BornCompress-Setup.msi` (**~45.6 MB**, embedded CAB, mszip).
- Per-user MSI (`InstallScope=perUser`, `Platform=x64`):
  - installs to `%LOCALAPPDATA%\BornCompress` (no admin/UAC prompt)
  - Start Menu shortcut `BornCompress` and Desktop shortcut `BornCompress`
  - standard per-user uninstall entry in *Settings > Apps > Installed apps* (also `Repair` /
    `Uninstall` in the installer maintenance page)
  - `HKCU\Software\BornCompress\InstallDir` (used by the shell extension and uninstall)
  - video-only legacy menu key `HKCU\Software\Classes\SystemFileAssociations\video\shell\CompressTo9MB`
  - `RemoveFolder` entries for the install dir and every subfolder so uninstall leaves nothing
  - remove old `*` menu keys on install
  - installer UI: own dialogs in `installer\Ui.wxs` over `installer\assets\hero.bmp`; rerun
    `installer\make-art.ps1` if the logo changes
  - `AllowSameVersionUpgrades`: a rebuilt MSI with the same version replaces the installed copy
  - `MSIFASTINSTALL=3`: no restore point, so a fresh install takes about 2 s instead of 10 s
- Light suppresses `ICE38`, `ICE91`, `ICE61` (standard for a per-user package installed outside
  `Program Files`). `ICE64` is deliberately NOT suppressed — directories are listed in
  `RemoveFolder`.
- Verified: `msiexec /i … /qn` installs 39 files with no elevation; installed app runs; `msiexec /x … /qn`
  removes the folder, both shortcuts and registry keys. `msiexec /a` extracts exactly the staged file list
  (no ffprobe, no extra executables, only `en-us` locale).
- MSI size is dominated by `ffmpeg.exe`; `ffprobe.exe` (another ~98 MB) and 85 unused locale folders
  were removed from the payload.

## 4. Releasing (auto-update hook)

`.github/workflows/release.yml` runs on tags `v*`:

1. Verify the tag `vX.Y.Z` matches `[workspace.package].version` in `native/Cargo.toml`.
2. Download FFmpeg release-essentials and copy `ffmpeg.exe` to the repo root.
3. `cargo test --workspace` → `native\package.ps1` → `installer\build-msi.ps1 -SkipPackage`.
4. Generate `installer\out\latest.json`:
   ```json
   {"version":"1.4.1","tag":"v1.4.1","msi_url":"https://github.com/borncode-app/discord-video-compressor/releases/download/v1.4.1/BornCompress-Setup.msi","sha256":"…","size":47800000}
   ```
5. Create the GitHub Release if missing (`gh release create`, generated notes) and upload
   `BornCompress-Setup.msi` + `latest.json` (`gh release upload --clobber`).

The app checks `https://api.github.com/repos/borncode-app/discord-video-compressor/releases/latest`
on launch, reads the `latest.json` asset (falls back to tag + any `.msi` asset), compares versions,
downloads and SHA-256-verifies the MSI, runs `msiexec /i … /passive /norestart`, and closes.

Release steps for maintainers:

```powershell
# 1. bump version in native/Cargo.toml (and AppxManifest.xml for MSIX)
git commit -am "chore: release v1.4.1"
git tag v1.4.1
git push origin main --tags
```

## 5. Windows 11 modern context menu (MSIX, optional)

```powershell
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install -RestartExplorer
```

- Compiles `shell_extension\CompressVideoExtension.dll` (FindAppExe reads
  `HKCU\Software\BornCompress\InstallDir` → `BornCompress.exe`, falls back to
  `%LOCALAPPDATA%\BornCompress\BornCompress.exe`, then `C:\Program Files\BornCompress\BornCompress.exe`).
- Stages `AppxManifest.xml`, the DLL, package logos, and every `dist\` file except
  `ffmpeg.exe`/`ffprobe.exe`/`BornCompress-cli.exe`.
- Generates `mapping.txt` for all staged files, packs with MakeAppx, signs with the local
  self-signed certificate, optionally installs for the current user.
- `AppxManifest.xml` version is `1.4.1.0`; bump it for every MSIX install. Built artifacts
  (`staging/`, `.msix`, `mapping.txt`, certs) are gitignored.
- `register.reg`/`unregister.reg` were removed (MSI + MSIX cover both menu paths).

## Release Checklist

- [ ] `cargo test --workspace --manifest-path native\Cargo.toml` passes
- [ ] `cargo clippy --workspace --all-targets --manifest-path native\Cargo.toml` is clean
- [ ] `.\native\package.ps1` succeeds (expect 39 files, ~152 MB)
- [ ] `.\installer\build-msi.ps1` succeeds (~45.6 MB) and silent install/uninstall is clean; click through install, maintenance and uninstall
- [ ] Smoke test `dist\BornCompress.exe` (empty, pick/drop, trim + apply + compress, cancel, close mid-encode, long warning, error details, light/dark, update banner with local feed)
- [ ] Smoke test `dist\BornCompress-cli.exe` (copy path, encode, `--fast`, `--yes`, `--version`, error codes)
- [ ] `cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench` if encoding changed
- [ ] MSIX version bumped, signed, installed on a clean profile (if shipping the modern menu)
- [ ] README/DESIGN screenshots refreshed if the UI changed
- [ ] Tag `vX.Y.Z` equal to `Cargo.toml` version; release workflow publishes MSI + latest.json

## Versioning

`1.4.1` - MSI adds a Desktop shortcut and keeps the per-user uninstall entry.
`1.4.0` - BornCompress rebrand, native trim screen, launch-only auto-update, per-user MSI, single
FFmpeg binary. Keep the workspace version in `native/Cargo.toml` as the single source of truth;
MSI `ProductVersion` and the app's update comparison read it from there.
