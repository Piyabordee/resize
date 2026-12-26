# Build and register the MSIX sparse package for the Windows 11 modern context menu.
# Run as Administrator when -Install is used (certificate import writes to LocalMachine).

param(
    [switch]$Install = $false,
    [switch]$RestartExplorer = $false
)

$ErrorActionPreference = "Stop"
$scriptDir = $PSScriptRoot

# --- Configuration ---
$packageName = "CompressVideoExtension"
$msixFile = Join-Path $scriptDir "$packageName.msix"
$certName = "DiscordVideoCompressor"
$pfxFile = Join-Path $scriptDir "$certName.pfx"
$cerFile = Join-Path $scriptDir "$certName.cer"
$stagingDir = Join-Path $scriptDir "staging"

function Find-SdkTool([string]$Name) {
    $roots = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending
    foreach ($root in $roots) {
        $candidate = Join-Path $root.FullName "x64\$Name"
        if (Test-Path $candidate) { return $candidate }
    }
    throw "$Name not found in the Windows SDK"
}

Write-Host "=== CompressVideo MSIX Sparse Package Builder ===" -ForegroundColor Cyan

# Step 1: Build DLL
Write-Host "[1/5] Building DLL..." -ForegroundColor Yellow
Push-Location $scriptDir
try {
    cmd /c ".\build_cpp.bat"
    if ($LASTEXITCODE -ne 0) { throw "DLL build failed" }
} finally {
    Pop-Location
}

# Step 2: Stage the package (manifest, DLL, stub executable, assets)
Write-Host "[2/5] Staging package..." -ForegroundColor Yellow
if (Test-Path $stagingDir) { Remove-Item $stagingDir -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $stagingDir "Assets") -Force | Out-Null

Copy-Item (Join-Path $scriptDir "AppxManifest.xml") (Join-Path $stagingDir "AppxManifest.xml") -Force
Copy-Item (Join-Path $scriptDir "CompressVideoExtension.dll") (Join-Path $stagingDir "CompressVideoExtension.dll") -Force
$appExe = Join-Path (Split-Path $scriptDir -Parent) "dist\BornCompress.exe"
if (-not (Test-Path $appExe)) {
    throw "dist\BornCompress.exe not found. Build the app first: .\native\package.ps1"
}
# The executable is self-contained, so its runtime DLLs, PRI files, locales and
# assets must ship beside it inside the package.
$distDir = Split-Path $appExe -Parent
Get-ChildItem $distDir -Force | ForEach-Object {
    if ($_.Name -in @("ffmpeg.exe", "ffprobe.exe", "BornCompress-cli.exe")) { return }
    Copy-Item $_.FullName -Destination (Join-Path $stagingDir $_.Name) -Recurse -Force
}
Copy-Item (Join-Path $scriptDir "Assets\Square44x44Logo.png") (Join-Path $stagingDir "Assets\Square44x44Logo.png") -Force
Copy-Item (Join-Path $scriptDir "Assets\Square150x150Logo.png") (Join-Path $stagingDir "Assets\Square150x150Logo.png") -Force

$mappingPath = Join-Path $scriptDir "mapping.txt"
$mapping = @("[Files]")
Get-ChildItem $stagingDir -Recurse -File | ForEach-Object {
    if ($_.Name -eq "AppxManifest.xml") { return }
    $relative = $_.FullName.Substring($stagingDir.Length + 1)
    $mapping += "`"$($_.FullName)`" `"$relative`""
}
$mapping += "`"$(Join-Path $stagingDir 'AppxManifest.xml')`" `"AppxManifest.xml`""
$mapping | Set-Content -Path $mappingPath -Encoding UTF8

$makeAppx = Find-SdkTool "MakeAppx.exe"
if (Test-Path $msixFile) { Remove-Item $msixFile -Force }
& $makeAppx pack /o /h SHA256 /f $mappingPath /p $msixFile
if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed" }
Write-Host "  Package: $msixFile ($((Get-Item $msixFile).Length) bytes)" -ForegroundColor Green

# Step 3: Create the self-signed certificate when it is missing
Write-Host "[3/5] Checking signing certificate..." -ForegroundColor Yellow
if (-not (Test-Path $pfxFile)) {
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject "CN=$certName" `
        -KeyUsage DigitalSignature `
        -FriendlyName "$certName MSIX Signing" `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
    $pwd = ConvertTo-SecureString -String "temp" -Force -AsPlainText
    Export-PfxCertificate -Cert $cert -FilePath $pfxFile -Password $pwd | Out-Null
    Export-Certificate -Cert $cert -FilePath $cerFile | Out-Null
    Write-Host "  Certificate created: $($cert.Thumbprint)" -ForegroundColor Green
} else {
    Write-Host "  Using existing certificate" -ForegroundColor Green
}

# Step 4: Sign
Write-Host "[4/5] Signing package..." -ForegroundColor Yellow
$signTool = Find-SdkTool "SignTool.exe"
& $signTool sign /fd SHA256 /a /f $pfxFile /p temp $msixFile
if ($LASTEXITCODE -ne 0) { throw "Signing failed" }
Write-Host "  Signed" -ForegroundColor Green

# Step 5: Install for the current user
if ($Install) {
    Write-Host "[5/5] Installing MSIX package..." -ForegroundColor Yellow

    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($pfxFile, "temp")
    $certThumb = $cert.Thumbprint
    if (-not (Test-Path "Cert:\LocalMachine\Root\$certThumb")) {
        Import-Certificate -FilePath $cerFile -CertStoreLocation "Cert:\LocalMachine\Root" | Out-Null
        Write-Host "  Certificate trusted" -ForegroundColor Green
    }

    $pkg = Get-AppxPackage -Name "DiscordVideoCompressor.ShellExtension" -ErrorAction SilentlyContinue
    if ($pkg) {
        Remove-AppxPackage -Package $pkg.PackageFullName
    }
    Add-AppxPackage -Path $msixFile
    Write-Host "  Installed" -ForegroundColor Green

    if ($RestartExplorer) {
        Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue
        Start-Process explorer
    }
} else {
    Write-Host "[5/5] Package ready: $msixFile" -ForegroundColor Green
    Write-Host "  Install: powershell -ExecutionPolicy Bypass -File build_msix.ps1 -Install" -ForegroundColor Yellow
}
