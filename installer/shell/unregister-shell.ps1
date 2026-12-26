# Removes the packaged Windows 11 context menu command for the current user.
# Called by the MSI before files are removed on uninstall.
$ErrorActionPreference = 'Stop'

$packageName = 'DiscordVideoCompressor.ShellExtension'

Get-AppxPackage -Name $packageName -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-AppxPackage -Package $_.PackageFullName -ErrorAction SilentlyContinue
}
