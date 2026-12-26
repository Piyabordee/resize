# Windows Shell Extension

> Native C++ COM DLL for Windows 11 modern context menu integration.

---

## Overview

The extension adds `Compress to ~9MB` to the Windows 11 modern Explorer context menu via
`IExplorerCommand`, packaged as an MSIX sparse package. The per-user MSI separately writes a
legacy HKCU video-only menu key, so both menu generations are covered.

## Context Snapshot

- Only for Windows 11 modern menu; **video files only** (manifest lists video extensions; DLL rechecks)
- Built with Visual Studio 2019 Build Tools
- MSIX package signed with a local self-signed certificate
- App lookup: `HKCU\Software\BornCompress\InstallDir` (written by the MSI), fallback
  `%LOCALAPPDATA%\BornCompress\BornCompress.exe`, then `C:\Program Files\BornCompress\BornCompress.exe`
- Runs `BornCompress.exe "<file>"`; the GUI opens the Trim screen on that path
- Legacy menu: `HKCU\Software\Classes\SystemFileAssociations\video\shell\CompressTo9MB` from the MSI

## When to Read This

- Modifying the context menu text, icon or behavior
- Debugging menu registration
- Building or packaging the shell extension

Read with:

- `docs/build/build-and-release.md` [[docs/build/build-and-release]]
- `docs/features/entry-modes.md` [[docs/features/entry-modes]]

## Build

```powershell
# 1. Stage the app first (dist\ must exist)
.\native\package.ps1

# 2. Build and package the MSIX (optionally install for current user)
powershell -ExecutionPolicy Bypass -File shell_extension\build_msix.ps1 -Install -RestartExplorer
```

`build_cpp.bat` compiles `CompressVideoExtension.dll`; the script stages `AppxManifest.xml`, the DLL,
package logos, and every `dist\` file except `ffmpeg.exe`, `ffprobe.exe`, `BornCompress-cli.exe`;
generates `mapping.txt`, packs and signs the MSIX.

## Architecture

### COM Server (`CompressVideoExtension.cpp`)

- Implements `IExplorerCommand`; CLSID `{D4A8C520-E1C2-4F3E-9B7A-4A8D6C3E5F21}`
- Menu text: `Compress to ~9MB`
- `GetState()` returns `ECS_HIDDEN` unless **every** selected item has a supported video extension
- `GetIcon()` returns the installed `BornCompress.exe` path (embedded BornCompress icon)
- Tooltip: `BornCompress: compress a video to ~9MB for Discord`
- On click: `ShellExecuteW("open", exe, "\"<file>\"", ...)`

### App Discovery (`FindAppExe`)

1. `HKCU\SOFTWARE\BornCompress` → `InstallDir` (value written by the MSI, e.g.
   `C:\Users\<user>\AppData\Local\BornCompress\`) + `BornCompress.exe`
2. `%LOCALAPPDATA%\BornCompress\BornCompress.exe`
3. `C:\Program Files\BornCompress\BornCompress.exe`

### Packaging (MSIX)

- `AppxManifest.xml` version `1.4.0.0`, DisplayName `BornCompress`, no `*` item type
- Package identity/cert subject remain `DiscordVideoCompressor*` for compatibility; bump the
  manifest `Version` for every install
- `staging/`, `.dll`, `.msix`, `mapping.txt`, certificates are gitignored
- `register.reg`/`unregister.reg` were removed; MSI (legacy key) + MSIX (modern menu) are the
  supported paths

## Key Files

| File | Purpose |
|------|---------|
| `CompressVideoExtension.cpp` | COM server implementation |
| `exports.def` | DLL exports |
| `AppxManifest.xml` | MSIX manifest (video extensions, logo, display name) |
| `build_cpp.bat` | Compile DLL with MSVC |
| `build_msix.ps1` | Build, stage, sign, optionally install MSIX |
| `install_msix.ps1` / `uninstall_msix.ps1` | Shortcuts |

## Gotchas

- **MSIX requires a trusted self-signed certificate** — `build_msix.ps1` creates/imports one (admin needed for LocalMachine Root)
- **Restart Explorer** after installing (`-RestartExplorer` or `taskkill /f /im explorer.exe && start explorer.exe`)
- **Never register under `*`** — video extensions only
- **Version bump for updates** — `Add-AppxPackage` rejects the same version; current `1.4.0.0`
- **MSI + MSIX coexist** — MSI writes the legacy HKCU video key; MSIX adds the modern menu entry

## Troubleshooting

### Context menu not appearing

1. `Get-AppxPackage *DiscordVideoCompressor*` — is the package installed?
2. Certificate in Trusted Root (`certmgr.msc`)
3. Restart Explorer
4. Ensure `BornCompress.exe` is installed (MSI) so `FindAppExe` resolves

### Menu appears on non-video files

Delete legacy `HKEY_CLASSES_ROOT\*\shell\CompressVideo` / `CompressTo9MB` as administrator and
reinstall the current MSI/MSIX.

### Old BornCode menu entry

The old Inno Setup install's HKLM key can remain. The new MSI writes the HKCU key with the same
`SystemFileAssociations\video\shell\CompressTo9MB` path, which takes precedence; uninstall the old
BornCode Compress entry from *Installed apps* to remove it completely.

---

Related: [[docs/features/entry-modes]] | [[docs/build/build-and-release]] | [[docs/integrations/ffmpeg]]
