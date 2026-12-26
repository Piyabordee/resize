# Windows Shell Extension

> Native C++ COM DLL and sparse MSIX package that adds **Compress to ~19MB** to the Windows 11
> right-click menu, installed by the MSI.

---

## Overview

The extension implements `IExplorerCommand` (`CompressVideoExtension.cpp`) and is registered through
a **sparse MSIX package with external location** (`uap10:AllowExternalContent`). The MSI installs
the DLL and package into `C:\Program Files\BornCompress`, trusts the package's signing certificate
in the machine `TrustedPeople` store, and registers the package for the current user with
`Add-AppxPackage -ExternalLocation`. No registry-only menu fallback is written anymore.

## Context Snapshot

- Built for the Windows 11 modern menu; **video files only** (manifest lists video extensions; DLL
  rechecks). Windows also shows packaged commands under *Show more options*.
- Built with the Visual Studio C++ toolchain; `build_cpp.bat` locates MSVC via `vswhere` and links
  the static CRT (`/MT`). Installed DLL is at the app root:
  `C:\Program Files\BornCompress\CompressVideoExtension.dll`.
- Sparse package (`AppxManifest.xml`, `Assets\Square*.png`, ~19 KB) is signed with a self-signed
  `CN=DiscordVideoCompressor` certificate generated at build time. The MSI trusts it in
  `LocalMachine\TrustedPeople` while installed and removes it on uninstall.
- App lookup: `FindAppExe()` reads `HKLM\Software\BornCompress` then `HKCU\Software\BornCompress`
  (`InstallDir`), then falls back to `%LOCALAPPDATA%\BornCompress\BornCompress.exe` and
  `C:\Program Files\BornCompress\BornCompress.exe`.
- Runs `BornCompress.exe "<file>"`; the GUI opens on the Trim screen for that clip.

## When to Read This

- Modifying the context menu text, icon or behavior
- Debugging menu registration
- Building or packaging the shell extension

Read with:

- `docs/build/build-and-release.md` [[docs/build/build-and-release]]
- `docs/features/entry-modes.md` [[docs/features/entry-modes]]

## Build

```powershell
# The MSI build compiles the DLL, packs/signs the sparse package and includes it:
.\installer\build-msi.ps1

# Manual registration against an installed copy (run from an elevated PowerShell):
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install
```

`build_msix.ps1` steps:

1. `build_cpp.bat` compiles `CompressVideoExtension.dll` (`/LD /MT /O2`).
2. Creates `DiscordVideoCompressor.pfx` / `.cer` if absent (`New-SelfSignedCertificate`, gitignored).
3. Sets `Identity/@Version` (e.g. `1.5.3.0`) and `Identity/@Publisher` from the cert subject, stages
   only `AppxManifest.xml` + `Assets\Square150x150Logo.png` + `Assets\Square44x44Logo.png`, packs
   with `MakeAppx pack /o /nv`, signs with `SignTool sign /fd SHA256`.
4. With `-Install`: copies the DLL to `C:\Program Files\BornCompress`, adds the `.cer` to
   `LocalMachine\TrustedPeople` (admin required), removes an existing package, registers with
   `Add-AppxPackage -ExternalLocation`.

## Architecture

### COM Server (`CompressVideoExtension.cpp`)

- Implements `IExplorerCommand`; CLSID `{D4A8C520-E1C2-4F3E-9B7A-4A8D6C3E5F21}`
- Menu text: `Compress to ~19MB`
- `<Application Executable>` is the placeholder `BornCompress-cli.exe` (`AppListEntry="none"`), not `BornCompress.exe`: the latter makes `ShellExecuteW` run BornCompress with package identity, where the taskbar ignores the window icon and shows a gray placeholder. Leaving BornCompress.exe outside the package’s application list keeps it unpackaged so its window icon is the taskbar icon.
- `GetState()` returns `ECS_HIDDEN` unless **every** selected item has a supported video extension
- `GetIcon()` returns the installed `BornCompress.exe` path (embedded BornCompress icon)
- Tooltip: `BornCompress: compress a video to ~19MB for Discord`
- On click: `ShellExecuteW("open", exe, "\"<file>\"", ...)`

### App Discovery (`FindAppExe`)

1. `HKLM\SOFTWARE\BornCompress` → `InstallDir` (current MSI)
2. `HKCU\SOFTWARE\BornCompress` → `InstallDir` (older builds)
3. `%LOCALAPPDATA%\BornCompress\BornCompress.exe`
4. `C:\Program Files\BornCompress\BornCompress.exe`

### Packaging and Installation (MSIX sparse package)

- `AppxManifest.xml` (video extensions, logos, display name, version `1.5.3.0`)
- `uap10:AllowExternalContent=true`, `Application Executable="BornCompress-cli.exe"` (placeholder,
  `AppListEntry="none"`) with `uap10:RuntimeBehavior="win32App"` and `uap10:TrustLevel="mediumIL"`;
  no `EntryPoint`
- Capabilities: `runFullTrust`, `unvirtualizedResources`
- `installer\shell\` (installed into `C:\Program Files\BornCompress\shell\`):
  - `BornCompressShell.msix`, `BornCompressShell.cer`
  - `trust-shell.ps1` (SYSTEM): `certutil -f -addstore TrustedPeople`
  - `register-shell.ps1` (user): removes old package, `Add-AppxPackage -ExternalLocation <install dir>`,
    removes old HKCU menu key
  - `unregister-shell.ps1` (user): removes the package
  - `untrust-shell.ps1` (SYSTEM): `certutil -delstore TrustedPeople <thumbprint>`
  - `remove-per-user.ps1` (user): uninstalls per-user 1.4.1 and older plus their leftover shortcuts
- MSI sequence: `TrustShell` after `InstallFiles`; `RegisterShell` after `WriteRegistryValues`;
  uninstall: `UnregisterShell` then `UntrustShell` before `RemoveFiles`.
- `staging/`, `.dll`, `.msix`, `mapping.txt`, `.pfx/.cer` are gitignored.

## Key Files

| File | Purpose |
|------|---------|
| `CompressVideoExtension.cpp` | COM server implementation |
| `exports.def` | DLL exports |
| `AppxManifest.xml` | Sparse MSIX manifest (video extensions, logos, display name) |
| `build_cpp.bat` | Compile DLL with MSVC |
| `build_msix.ps1` | Build DLL, pack/sign sparse MSIX, optional elevated registration |
| `installer/shell/*.ps1` | Per-user package registration + machine cert trust helpers used by the MSI |
| `install_msix.ps1` / `uninstall_msix.ps1` | Developer shortcuts |

## Gotchas

- **Must be elevated for registration/cert**: `Add-AppxPackage` will not trust a self-signed cert
  from `CurrentUser\Root` or `CurrentUser\TrustedPeople`; the cert must be in
  `LocalMachine\TrustedPeople` (or a publicly trusted code-signing cert used for signing).
- **Signer cert**: package `Publisher` must equal the certificate subject (`CN=DiscordVideoCompressor`).
- **Version bump for updates**: `appx` rejects re-registering the same version while installed, and
  the identity package version should match the app; bump it each release. Registration removes
  the old package first anyway.
- **Never register under `*`** - video extensions only.
- **Old Inno / legacy keys**: the MSI removes old HKCU `*` menu keys; if an old Inno Setup install
  left `HKLM\Software\Classes\SystemFileAssociations\video\shell\CompressTo9MB`, uninstall the old
  app from *Installed apps* first.
- **Explorer refresh**: package registration normally appears immediately; restart Explorer if a
  stale menu persists.

## Troubleshooting

### Context menu not appearing

1. `Get-AppxPackage DiscordVideoCompressor.ShellExtension` - is the package registered (`1.5.3.0`)?
2. `Get-ChildItem Cert:\LocalMachine\TrustedPeople | ? Subject -eq 'CN=DiscordVideoCompressor'` - is
   the signer trusted?
3. Is `C:\Program Files\BornCompress\BornCompress.exe` present? `FindAppExe()` must resolve.
4. Reinstall from an elevated shell: `msiexec /i installer\out\BornCompress-Setup.msi /passive`.

### Menu appears on non-video files

Remove any legacy `HKEY_CLASSES_ROOT\*\shell\CompressVideo` / `CompressTo9MB` key as administrator
and reinstall the current MSI.

### Uninstall

*Settings > Apps > Installed apps > BornCompress > Uninstall* (UAC prompt). This runs
`UnregisterShell` + `UntrustShell`, then removes files, shortcuts and registry keys.

---

Related: [[docs/features/entry-modes]] | [[docs/build/build-and-release]] | [[docs/integrations/ffmpeg]]
