# Build and Release

> Build the Rust app, stage a lean `dist\`, build the per-machine MSI with its context menu package, and publish a release.

---

## Prerequisites

| Tool | Purpose |
| --- | --- |
| Rust 1.95+ (`x86_64-pc-windows-msvc`) | Builds `BornCompress.exe`, `BornCompress-cli.exe`, tests, bench |
| Visual Studio Build Tools (MSVC cl.exe + linker, located via `vswhere`) | Link Rust binaries and compile `CompressVideoExtension.dll` |
| Windows SDK (`rc.exe`, `MakeAppx.exe`, `SignTool.exe`) | Embed the app icon/version; pack and sign the sparse context-menu package |
| `ffmpeg.exe` in repo root | Copied to `dist\` and bundled in the MSI (no ffprobe) |
| PowerShell 5.1+ | `native\package.ps1`, `installer\build-msi.ps1`, `shell_extension\build_msix.ps1` |
| Inno Setup | **No longer used** (replaced by MSI) |

Pinned preview crates: `windows-reactor`, `windows-pickers`, `windows-sys` all `=0.101.0`. Upgrade
deliberately and rerun the UI checklist.

## 1. Tests

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
```

37 tests: 21 core unit (bitrate, target/output name, settings, trim command, duration parsing, 43 recorded
`parse_ffmpeg_time` cases, copy/cleanup, update manifest/version + local WinHTTP check/download), 8 core
integration tests with `fake-ffmpeg`, 5 GUI unit tests, 3 CLI argument tests.

## 2. Stage the app (`native\package.ps1`)

```powershell
.\native\package.ps1
```

- Runs `cargo build --release --workspace` unless `-SkipBuild`.
- Recreates `dist\` with 39 files:
  - `BornCompress.exe`, `BornCompress-cli.exe`
  - self-contained Windows App Runtime files staged by `windows-reactor-setup`, pruned to keep only
    `en-us` locale files and `Microsoft.UI.Xaml` assets; `Microsoft.Web.WebView2.Core.dll` dropped
  - `assets\brand\borncompress.ico`
  - `ffmpeg.exe` only (no `ffprobe.exe`)
- Excludes `*.pdb`, `*.d`, `*.rlib`, `fake-ffmpeg.exe`, `encode-bench.exe` and other `.exe` files.
- Current output: **39 files, ~163.6 MB** (FFmpeg 9.1 is ~105.5 MiB; runtime + apps ~58 MB).
- `native\crates\gui\build.rs` embeds the BornCompress icon and version (`1.5.3.0`, read from
  `CARGO_PKG_VERSION`) via `rc.exe`; warns and skips if `rc.exe` is absent.

## 3. Build the MSI (`installer\build-msi.ps1`)

```powershell
.\installer\build-msi.ps1
```

- Reads the version from `native\Cargo.toml` (`1.5.3`) or takes `-Version`.
- Calls `native\package.ps1` if `dist\BornCompress.exe` is missing (`-SkipPackage` to forbid).
- Downloads WiX Toolset 3.11 binaries to `installer\.tools\wix311` on first use (pinned SHA-256
  `2C1888D5D1DBA377FC7FA14444CF556963747FF9A0A289A3599CF09DA03B9E2E`).
- Calls `shell_extension\build_msix.ps1 -Version`:
  - compiles `CompressVideoExtension.dll` (`build_cpp.bat` locates MSVC via `vswhere`, static `/MT`)
  - creates/reuses a self-signed `CN=DiscordVideoCompressor` certificate (`.pfx`/`.cer` are gitignored)
  - stages only `AppxManifest.xml` + logos and packs a ~19 KB sparse package (`MakeAppx /nv`)
  - signs it with `SignTool` (`/fd SHA256`)
- Stages `installer\out\shell`: `CompressVideoExtension.dll` (goes to the app root),
  `BornCompressShell.msix`, `BornCompressShell.cer`, `register-shell.ps1`,
  `unregister-shell.ps1`, `trust-shell.ps1`, `untrust-shell.ps1`, `remove-per-user.ps1`.
- Generates `installer\out\Files.wxs` (deterministic IDs, one component per file plus the root
  shell DLL and the `shell\` folder) and compiles `installer\BornCompress.wxs` + `Ui.wxs`.
- Output: `installer\out\BornCompress-Setup.msi` (**~49.1 MB**, embedded CAB, mszip; **47 files**
  installed).
- Per-machine MSI (`InstallScope=perMachine`, `Platform=x64`; Windows shows UAC):
  - installs to `C:\Program Files\BornCompress`
  - All Users Start Menu shortcut and Public Desktop shortcut `BornCompress`
  - standard uninstall entry in *Settings > Apps > Installed apps* (also `Repair` / `Uninstall` in
    the installer maintenance page)
  - `HKLM\Software\BornCompress\InstallDir`; `FindAppExe()` checks it before HKCU and falls back to
    `%LOCALAPPDATA%\BornCompress\BornCompress.exe`, then `C:\Program Files\BornCompress\BornCompress.exe`
  - custom actions after files/registry are in place:
    - `TrustShell` (deferred, no impersonation/SYSTEM): `certutil -f -addstore TrustedPeople` for
      `BornCompressShell.cer` in the machine TrustedPeople store
    - `RegisterShell` (deferred, impersonated user): removes an old package, runs
      `Add-AppxPackage -Path <msix> -ExternalLocation "C:\Program Files\BornCompress"`, and removes
      the old HKCU menu-key fallback
    - `RemovePerUser` (immediate, user, not waited on, after `InstallFinalize`): uninstalls per-user
      1.4.1 and older, which `MajorUpgrade` skips, then deletes shortcuts that pointed at that copy
    - uninstall runs `UnregisterShell` (`Remove-AppxPackage`) then `UntrustShell`
      (`certutil -delstore TrustedPeople <thumbprint>`)
  - `RemoveFolder` entries for the install dir and every subfolder so uninstall leaves nothing
  - removes old HKCU `*` menu keys on install
  - installer UI: own dialogs in `installer\Ui.wxs` over `installer\assets\hero.bmp`; rerun
    `installer\make-art.ps1` if the logo changes
  - `AllowSameVersionUpgrades`: a rebuilt MSI with the same version replaces the installed copy
  - `MSIFASTINSTALL=3`: no restore point, so a fresh install takes about 2 s instead of 10 s
- Light suppresses `ICE38`, `ICE91`, `ICE61`; `ICE64` is NOT suppressed - directories are listed in
  `RemoveFolder`.
- Verified (elevated `msiexec /i ... /passive`, UAC accepted):
  - installs 47 files to `C:\Program Files\BornCompress`, creates Public Desktop + All Users Start
    Menu shortcuts, trusts the package cert in `LocalMachine\TrustedPeople`, registers sparse
    package `1.5.3.0`, and the Windows 11 right-click menu shows **Compress to ~19MB**
  - upgrading over a per-user 1.4.1 install leaves one copy, one set of shortcuts and one uninstall entry
  - uninstall removes app folder, shortcuts, package, certificate and registry keys
  - `msiexec /a` extracts the staged file list (no ffprobe, no extra executables, only `en-us` locale)
- MSI size is dominated by `ffmpeg.exe`; `ffprobe.exe` (another ~98 MB) and 85 unused locale folders
  were removed from the payload.

## 4. Releasing (auto-update hook)

`.github/workflows/release.yml` runs on tags `v*`:

1. Verify the tag `vX.Y.Z` matches `[workspace.package].version` in `native/Cargo.toml`.
2. Download pinned FFmpeg 9.1 essentials (`ffmpeg-9.1-essentials_build.zip`, SHA-256
   `B9BBBB3ACECE000CBEEC994F856649354E52C773807841E78908374B24D658FD`) and copy `ffmpeg.exe` to
   the repo root.
3. `cargo test --workspace` -> `native\package.ps1` -> `installer\build-msi.ps1 -SkipPackage`.
   The workflow runner has MSVC and the Windows SDK, so the C++ shell DLL and sparse package are
   built/signed with a fresh self-signed cert each run.
4. Generate `installer\out\latest.json`:
   ```json
   {"version":"1.5.3","tag":"v1.5.3","msi_url":"https://github.com/borncode-app/discord-video-compressor/releases/download/v1.5.3/BornCompress-Setup.msi","sha256":"…","size":47800000}
   ```
5. Create the GitHub Release if missing (`gh release create`, generated notes) and upload
   `BornCompress-Setup.msi` + `latest.json` (`gh release upload --clobber`).

The app checks `https://api.github.com/repos/borncode-app/discord-video-compressor/releases/latest`
on launch, reads the `latest.json` asset (falls back to tag + any `.msi` asset), compares versions,
downloads and SHA-256-verifies the MSI, runs `msiexec /i <msi> /passive /norestart`, and closes. Because
the MSI is per-machine, Windows shows the administrator permission prompt for the update.

Release steps for maintainers:

```powershell
# 1. bump version in native/Cargo.toml and shell_extension/AppxManifest.xml
git commit -am "chore: release v1.5.3"
git tag v1.5.3
git push origin main --tags
```

## 5. Windows 11 modern context menu (MSIX)

```powershell
# elevated PowerShell: trusts the cert in LocalMachine\TrustedPeople for manual testing
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install -RestartExplorer
```

- `shell_extension\AppxManifest.xml` is a **sparse package** manifest:
  `uap10:AllowExternalContent=true`, `uap10:RuntimeBehavior=win32App`,
  `uap10:TrustLevel=mediumIL`, capabilities `runFullTrust` + `unvirtualizedResources`.
  It lists only video extensions (no `*`); `GetState()` hides the command unless every selected
  item is a video.
- `MakeAppx /nv` packs only `AppxManifest.xml` + `Assets\Square150x150Logo.png` +
  `Assets\Square44x44Logo.png` (~19 KB); `BornCompress.exe` and `CompressVideoExtension.dll` come
  from the external install folder (`C:\Program Files\BornCompress`).
- `FindAppExe()` reads `InstallDir` from `HKLM` then `HKCU\Software\BornCompress`, then falls back to
  `%LOCALAPPDATA%\BornCompress\BornCompress.exe` and `C:\Program Files\BornCompress\BornCompress.exe`.
  On click it runs `BornCompress.exe "<file>"`, which opens the Trim screen for that clip.
- The package's `<Application Executable>` is `BornCompress-cli.exe` (with `AppListEntry="none"`), not
  `BornCompress.exe`: when `ShellExecuteW` launches an exe that is not the package's declared
  application executable, it runs unpackaged, so the window icon supplies the taskbar icon. Pointing
  the Application entry back at `BornCompress.exe` assigns package identity and the taskbar shows a
  gray placeholder instead.
- `AppxManifest.xml` version is `1.5.3.0`; bump it with each release. Built artifacts
  (`staging/`, `.msix`, `mapping.txt`, certs) are gitignored.
- The installed helpers under `shell\` are `register-shell.ps1`, `unregister-shell.ps1`,
  `trust-shell.ps1`, `untrust-shell.ps1` (deferred custom actions) and `remove-per-user.ps1`.
  `register.reg`/`unregister.reg` no longer exist.

## Release Checklist

- [ ] `cargo test --workspace --manifest-path native\Cargo.toml` passes
- [ ] `cargo clippy --workspace --all-targets --manifest-path native\Cargo.toml` is clean
- [ ] `.\native\package.ps1` succeeds (expect 39 files, ~163.6 MB)
- [ ] `.\installer\build-msi.ps1` succeeds (~49.1 MB, 47 files installed); elevated install/uninstall is clean; click through install, maintenance and uninstall
- [ ] Smoke test `dist\BornCompress.exe` (empty, pick/drop, trim + apply + compress to ~19MB, Save to remembered across restart, copy path, Done `Show in folder` selects the output in its real folder even when the path has spaces, cancel, close mid-encode, long warning, error details, light/dark, update banner with local feed)
- [ ] Smoke test `dist\BornCompress-cli.exe` (copy path, encode, `--fast`, `--yes`, `--version`, error codes)
- [ ] `cargo run --release --manifest-path native\Cargo.toml -p borncompress-bench --bin encode-bench` if encoding changed
- [ ] MSIX version bumped with the app; elevated install trusts the cert, registers the sparse package, the Windows 11 right-click menu shows **Compress to ~19MB**, and clicking it opens Trim with the BornCompress icon in the taskbar (no gray placeholder)
- [ ] README/DESIGN screenshots refreshed if the UI changed
- [ ] Tag `vX.Y.Z` equal to `Cargo.toml` version; release workflow publishes MSI + latest.json

## Versioning

`1.5.3` - Fix Done → `Show in folder`: Explorer receives `/select,"<output path>"` as a raw
argument, so paths with spaces open the output folder with the file selected instead of Documents.
`1.5.2` - Context-menu launches run unpackaged (sparse package Application Executable is
`BornCompress-cli.exe`) so the taskbar shows the BornCompress icon; the GUI remembers the last
Save-to folder in `%APPDATA%\BornCompress\settings.json`.
`1.5.1` - Remove the ~9MB preset and `Output size` selector: 19MB-only target (18.2 MB, 19.5 MiB copy
limit, `_compressed_19mb.mp4`), context menu and installer copy read ~19MB.
`1.5.0` - Optional ~19MB output size (`Output size` radio group, CLI `--19mb`) for Discord's 20 MB free
limit; ~9MB remains the default.
`1.4.4` - Pin bundled FFmpeg to 9.1 and replace removed `-vsync 0` with `-fps_mode passthrough`;
force 8-bit `-pix_fmt yuv420p` so 10-bit/HDR inputs encode.
`1.4.3` - MSI removes the per-user 1.4.1 (or older) copy and its shortcuts; the context menu prefers the
per-machine install.
`1.4.2` - Per-machine MSI builds and registers the sparse shell package, so Windows 11's main context
menu works after install; Desktop shortcut retained.
`1.4.1` - MSI adds a Desktop shortcut and keeps the per-user uninstall entry.
`1.4.0` - BornCompress rebrand, native trim screen, launch-only auto-update, per-user MSI, single
FFmpeg binary. Keep the workspace version in `native/Cargo.toml` as the single source of truth;
MSI `ProductVersion` and the app's update comparison read it from there.
