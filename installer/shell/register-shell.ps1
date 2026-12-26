# Registers the packaged Windows 11 context menu command for the current user.
# Called by the MSI after files are installed; the signer certificate is trusted by trust-shell.ps1.
$ErrorActionPreference = 'Stop'

$shellDir = $PSScriptRoot
$appDir = Split-Path $shellDir -Parent
$msix = Join-Path $shellDir 'BornCompressShell.msix'
$packageName = 'DiscordVideoCompressor.ShellExtension'

if (-not (Test-Path -LiteralPath $msix)) {
    throw "Shell package not found in $shellDir"
}

Get-AppxPackage -Name $packageName -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-AppxPackage -Package $_.PackageFullName -ErrorAction SilentlyContinue
}

Add-AppxPackage -Path $msix -ExternalLocation $appDir

# The packaged command also covers "Show more options"; drop the registry-only fallback.
$legacy = 'HKCU:\Software\Classes\SystemFileAssociations\video\shell\CompressTo9MB'
if (Test-Path -LiteralPath $legacy) {
    Remove-Item -LiteralPath $legacy -Recurse -Force -ErrorAction SilentlyContinue
}
