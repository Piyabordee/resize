# Uninstalls per-user copies of BornCompress (1.4.1 and older).
# MajorUpgrade skips products in the other install context, so the per-machine MSI
# starts this as the user, without waiting, once its own files are committed.
$ErrorActionPreference = 'Stop'

$upgradeCode = '{0A8CCC13-4B00-46ED-8608-622CBF4BA0E1}'
$perUser = '0'
$installerBusy = 1618

$installer = New-Object -ComObject WindowsInstaller.Installer
$products = @($installer.RelatedProducts($upgradeCode)) | Where-Object {
    $installer.ProductInfo($_, 'AssignmentType') -eq $perUser
}

foreach ($product in $products) {
    # The per-machine install still holds the installer lock for a moment.
    for ($attempt = 0; $attempt -lt 60; $attempt++) {
        $process = Start-Process msiexec.exe -ArgumentList "/x $product /qn /norestart" -PassThru -Wait
        if ($process.ExitCode -ne $installerBusy) { break }
        Start-Sleep -Seconds 2
    }
}

# Both installs share the shortcut components, so Windows Installer leaves the old
# shortcuts behind. Delete them only when they point at the removed per-user copy.
$oldExe = Join-Path $env:LOCALAPPDATA 'BornCompress\BornCompress.exe'
if (-not (Test-Path -LiteralPath $oldExe)) {
    $shell = New-Object -ComObject WScript.Shell
    $menuDir = Join-Path ([Environment]::GetFolderPath('Programs')) 'BornCompress'
    $links = @(
        (Join-Path ([Environment]::GetFolderPath('Desktop')) 'BornCompress.lnk'),
        (Join-Path $menuDir 'BornCompress.lnk')
    )
    foreach ($link in $links) {
        if ((Test-Path -LiteralPath $link) -and $shell.CreateShortcut($link).TargetPath -eq $oldExe) {
            Remove-Item -LiteralPath $link -Force
        }
    }
    if ((Test-Path -LiteralPath $menuDir) -and -not (Get-ChildItem -LiteralPath $menuDir -Force)) {
        Remove-Item -LiteralPath $menuDir -Force
    }
}
