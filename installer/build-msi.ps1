# Builds a per-machine MSI installer from ..\dist (plus the sparse context menu package) using WiX Toolset 3.11.
param(
    [string]$Version = "",
    [string]$DistDir = "",
    [switch]$SkipPackage
)

$ErrorActionPreference = "Stop"
$installerDir = $PSScriptRoot
$repoRoot = Split-Path $installerDir -Parent

if (-not $Version) {
    $cargo = Get-Content (Join-Path $repoRoot "native\Cargo.toml") -Raw
    if ($cargo -match '(?ms)\[workspace\.package\].*?version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"') {
        $Version = $Matches[1]
    } else {
        throw "Could not read the workspace version from native\Cargo.toml; pass -Version"
    }
}
if (-not $DistDir) { $DistDir = Join-Path $repoRoot "dist" }
$DistDir = (Resolve-Path $DistDir).Path
if (-not (Test-Path (Join-Path $DistDir "BornCompress.exe"))) {
    if ($SkipPackage) { throw "dist\BornCompress.exe not found; run native\package.ps1 first" }
    & (Join-Path $repoRoot "native\package.ps1")
    if ($LASTEXITCODE -ne 0) { throw "native\package.ps1 failed" }
}

# WiX Toolset 3.11 binaries are downloaded on demand (pinned SHA-256).
$toolsDir = Join-Path $installerDir ".tools\wix311"
$wixZip = Join-Path $installerDir ".tools\wix311-binaries.zip"
$wixSha = "2C1888D5D1DBA377FC7FA14444CF556963747FF9A0A289A3599CF09DA03B9E2E"
if (-not (Test-Path (Join-Path $toolsDir "candle.exe"))) {
    New-Item -ItemType Directory -Path (Split-Path $wixZip -Parent) -Force | Out-Null
    if (-not (Test-Path $wixZip)) {
        Write-Host "Downloading WiX Toolset 3.11..."
        Invoke-WebRequest -Uri "https://github.com/wixtoolset/wix3/releases/download/wix3112rtm/wix311-binaries.zip" -OutFile $wixZip
    }
    $hash = (Get-FileHash $wixZip -Algorithm SHA256).Hash
    if ($hash -ne $wixSha) { throw "WiX archive checksum mismatch: $hash" }
    Expand-Archive -Path $wixZip -DestinationPath $toolsDir -Force
}

$outDir = Join-Path $installerDir "out"
if (Test-Path $outDir) { Remove-Item $outDir -Recurse -Force }
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

# Build the signed sparse shell package and stage it with its per-user registration helper.
Write-Host "Building context menu package ..."
& (Join-Path $repoRoot "shell_extension\build_msix.ps1") -Version $Version
$shellStage = Join-Path $outDir "shell"
New-Item -ItemType Directory -Path $shellStage -Force | Out-Null
Copy-Item (Join-Path $repoRoot "shell_extension\CompressVideoExtension.dll") (Join-Path $shellStage "CompressVideoExtension.dll") -Force
Copy-Item (Join-Path $repoRoot "shell_extension\CompressVideoExtension.msix") (Join-Path $shellStage "BornCompressShell.msix") -Force
Copy-Item (Join-Path $repoRoot "shell_extension\DiscordVideoCompressor.cer") (Join-Path $shellStage "BornCompressShell.cer") -Force
Copy-Item (Join-Path $installerDir "shell\register-shell.ps1") $shellStage -Force
Copy-Item (Join-Path $installerDir "shell\unregister-shell.ps1") $shellStage -Force
Copy-Item (Join-Path $installerDir "shell\trust-shell.ps1") $shellStage -Force
Copy-Item (Join-Path $installerDir "shell\untrust-shell.ps1") $shellStage -Force
Copy-Item (Join-Path $installerDir "shell\remove-per-user.ps1") $shellStage -Force

$candle = Join-Path $toolsDir "candle.exe"
$light = Join-Path $toolsDir "light.exe"
$wixUi = Join-Path $toolsDir "WixUIExtension.dll"
$filesWxs = Join-Path $outDir "Files.wxs"

# Generate a deterministic file fragment (directory IDs are stable so the
# Product.wxs RemoveFolder entries can reference them).
Write-Host "Indexing $DistDir ..."
$lines = [System.Collections.Generic.List[string]]::new()
$lines.Add('<?xml version="1.0" encoding="utf-8"?>')
$lines.Add('<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">')
$lines.Add('  <Fragment>')
$lines.Add('    <DirectoryRef Id="INSTALLDIR">')

function Add-DirectoryContents {
    param([string]$Directory, [string]$Indent, [int]$RootLength)
    $files = Get-ChildItem -LiteralPath $Directory -File | Sort-Object Name
    foreach ($file in $files) {
        $rel = $file.FullName.Substring($RootLength)
        $safe = $rel -replace '[^A-Za-z0-9]', '_'
        $lines.Add("$Indent<Component Id=`"cmp_$safe`" Guid=`"*`">")
        $lines.Add("$Indent  <File Id=`"fil_$safe`" Source=`"`$(var.DistDir)\$rel`" KeyPath=`"yes`" />")
        $lines.Add("$Indent</Component>")
    }
    $dirs = Get-ChildItem -LiteralPath $Directory -Directory | Sort-Object Name
    foreach ($dir in $dirs) {
        $relDir = $dir.FullName.Substring($RootLength)
        $id = 'dir_' + ($relDir -replace '[^A-Za-z0-9]', '_')
        $lines.Add("$Indent<Directory Id=`"$id`" Name=`"$($dir.Name)`">")
        Add-DirectoryContents -Directory $dir.FullName -Indent ($Indent + '  ') -RootLength $RootLength
        $lines.Add("$Indent</Directory>")
    }
}

$rootLength = $DistDir.TrimEnd('\').Length + 1
Add-DirectoryContents -Directory $DistDir -Indent '      ' -RootLength $rootLength
$lines.Add('      <Component Id="cmp_shell_dll" Guid="*">')
$lines.Add('        <File Id="fil_shell_dll" Source="$(var.ShellDir)\CompressVideoExtension.dll" KeyPath="yes" />')
$lines.Add('      </Component>')
$lines.Add('      <Directory Id="dir_shell" Name="shell">')
foreach ($name in @("BornCompressShell.msix", "BornCompressShell.cer", "register-shell.ps1", "unregister-shell.ps1", "trust-shell.ps1", "untrust-shell.ps1", "remove-per-user.ps1")) {
    $safe = $name -replace '[^A-Za-z0-9]', '_'
    $lines.Add("        <Component Id=`"cmp_shell_$safe`" Guid=`"*`">")
    $lines.Add("          <File Id=`"fil_shell_$safe`" Source=`"`$(var.ShellDir)\$name`" KeyPath=`"yes`" />")
    $lines.Add("        </Component>")
}
$lines.Add('      </Directory>')
$lines.Add('    </DirectoryRef>')
$lines.Add('  </Fragment>')
$lines.Add('  <Fragment>')
$lines.Add('    <ComponentGroup Id="AppFiles">')
$componentGroupLines = [System.Collections.Generic.List[string]]::new()
foreach ($line in $lines) {
    if ($line -match '^\s*<Component Id="([^"]+)"') {
        $componentGroupLines.Add("      <ComponentRef Id=`"$($Matches[1])`" />")
    }
}
$lines.AddRange($componentGroupLines)
$lines.Add('    </ComponentGroup>')
$lines.Add('  </Fragment>')
$lines.Add('</Wix>')
$lines | Set-Content -Path $filesWxs -Encoding UTF8

$productWixobj = Join-Path $outDir "BornCompress.wixobj"
$filesWixobj = Join-Path $outDir "Files.wixobj"
$uiWixobj = Join-Path $outDir "Ui.wixobj"

Write-Host "Compiling WiX sources (version $Version) ..."
$iconFile = Join-Path $repoRoot "assets\brand\borncompress.ico"
$assetsDir = Join-Path $installerDir "assets"
& $candle -nologo -arch x64 -pedantic -ext $wixUi `
    "-dVersion=$Version" "-dIconFile=$iconFile" "-dAssetsDir=$assetsDir" "-dDistDir=$DistDir" `
    -out $productWixobj (Join-Path $installerDir "BornCompress.wxs")
if ($LASTEXITCODE -ne 0) { throw "candle failed for BornCompress.wxs" }
& $candle -nologo -arch x64 -ext $wixUi "-dDistDir=$DistDir" "-dShellDir=$shellStage" -out $filesWixobj $filesWxs
if ($LASTEXITCODE -ne 0) { throw "candle failed for Files.wxs" }
& $candle -nologo -arch x64 -ext $wixUi "-dAssetsDir=$assetsDir" -out $uiWixobj (Join-Path $installerDir "Ui.wxs")
if ($LASTEXITCODE -ne 0) { throw "candle failed for Ui.wxs" }

$msiPath = Join-Path $outDir "BornCompress-Setup.msi"
Write-Host "Linking $msiPath ..."
& $light -nologo -ext $wixUi -cultures:en-us -sice:ICE38 -sice:ICE91 -sice:ICE61 -out $msiPath $productWixobj $filesWixobj $uiWixobj
if ($LASTEXITCODE -ne 0) { throw "light failed" }

$size = (Get-Item $msiPath).Length
Write-Host ("Built {0} ({1:N1} MB)" -f $msiPath, ($size / 1MB)) -ForegroundColor Green
