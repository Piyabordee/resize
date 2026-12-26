# Builds and signs the sparse MSIX shell extension package for the Windows 11 modern menu.
# The package contains only the manifest and logos; it references BornCompress-cli.exe (placeholder
# executable) and CompressVideoExtension.dll from the external install folder. Context-menu launches
# start BornCompress.exe through Explorer (see LaunchFromExplorer in CompressVideoExtension.cpp).
param(
    [string]$Version = "",
    [switch]$Install = $false,
    [switch]$RestartExplorer = $false,
    [string]$ExternalLocation = ""
)

$ErrorActionPreference = "Stop"
$scriptDir = $PSScriptRoot
$repoRoot = Split-Path $scriptDir -Parent

if (-not $Version) {
    $cargo = Get-Content (Join-Path $repoRoot "native\Cargo.toml") -Raw
    if ($cargo -match '(?ms)\[workspace\.package\].*?version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"') {
        $Version = $Matches[1]
    } else {
        throw "Could not read the workspace version from native\Cargo.toml; pass -Version"
    }
}
$packageVersion = if ($Version -match '^\d+\.\d+\.\d+$') { "$Version.0" } else { $Version }

$dllFile = Join-Path $scriptDir "CompressVideoExtension.dll"
$msixFile = Join-Path $scriptDir "CompressVideoExtension.msix"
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

Write-Host "=== CompressVideo Shell Package Builder ===" -ForegroundColor Cyan

# Step 1: Build the native COM server
Write-Host "[1/4] Building CompressVideoExtension.dll..." -ForegroundColor Yellow
Remove-Item $dllFile -Force -ErrorAction SilentlyContinue
Push-Location $scriptDir
try {
    cmd /c ".\build_cpp.bat"
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $dllFile)) { throw "DLL build failed" }
} finally {
    Pop-Location
}

# Step 2: Create or reuse the self-signed signing certificate
Write-Host "[2/4] Checking signing certificate..." -ForegroundColor Yellow
if (-not (Test-Path $pfxFile)) {
    $cert = New-SelfSignedCertificate `
        -Type Custom `
        -Subject "CN=$certName" `
        -KeyUsage DigitalSignature `
        -FriendlyName "$certName package signing" `
        -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
    $pwd = ConvertTo-SecureString -String "temp" -Force -AsPlainText
    Export-PfxCertificate -Cert $cert -FilePath $pfxFile -Password $pwd | Out-Null
    Write-Host "  Created certificate $($cert.Thumbprint)" -ForegroundColor Green
} else {
    Write-Host "  Using existing certificate" -ForegroundColor Green
}
$signingCert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($pfxFile, "temp")
[IO.File]::WriteAllBytes($cerFile, $signingCert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Cert))

# Step 3: Stage manifest + logos only (files come from the external install folder)
Write-Host "[3/4] Packing sparse package..." -ForegroundColor Yellow
if (Test-Path $stagingDir) { Remove-Item $stagingDir -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $stagingDir "Assets") -Force | Out-Null
Copy-Item (Join-Path $scriptDir "Assets\*.png") (Join-Path $stagingDir "Assets") -Force

[xml]$manifest = Get-Content (Join-Path $scriptDir "AppxManifest.xml") -Raw
$ns = New-Object System.Xml.XmlNamespaceManager($manifest.NameTable)
$ns.AddNamespace("p", "http://schemas.microsoft.com/appx/manifest/foundation/windows10")
$identity = $manifest.SelectSingleNode("/p:Package/p:Identity", $ns)
$identity.SetAttribute("Version", $packageVersion)
$identity.SetAttribute("Publisher", $signingCert.Subject)
$manifest.Save((Join-Path $stagingDir "AppxManifest.xml"))

$makeAppx = Find-SdkTool "MakeAppx.exe"
if (Test-Path $msixFile) { Remove-Item $msixFile -Force }
& $makeAppx pack /o /nv /d $stagingDir /p $msixFile
if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed" }
Write-Host "  Package: $msixFile ($((Get-Item $msixFile).Length) bytes)" -ForegroundColor Green

$signTool = Find-SdkTool "SignTool.exe"
& $signTool sign /fd SHA256 /f $pfxFile /p temp $msixFile
if ($LASTEXITCODE -ne 0) { throw "Signing failed" }
Write-Host "  Signed" -ForegroundColor Green

# Step 4: Optional registration for local testing (needs an elevated PowerShell session;
# the MSI performs this automatically with its installed helper scripts)
if ($Install) {
    Write-Host "[4/4] Registering package for current user..." -ForegroundColor Yellow
    if (-not $ExternalLocation) { $ExternalLocation = Join-Path $env:ProgramFiles "BornCompress" }
    if (-not (Test-Path $ExternalLocation)) { throw "External location not found: $ExternalLocation" }
    $ExternalLocation = (Resolve-Path $ExternalLocation).Path
    if (-not (Test-Path (Join-Path $ExternalLocation "BornCompress.exe"))) {
        throw "BornCompress.exe not found in $ExternalLocation; install the MSI or pass -ExternalLocation"
    }
    Copy-Item $dllFile (Join-Path $ExternalLocation "CompressVideoExtension.dll") -Force

    $certutil = Join-Path $env:SystemRoot "System32\certutil.exe"
    & $certutil -f -addstore TrustedPeople $cerFile | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not trust the package certificate; run from an elevated PowerShell" }
    Get-AppxPackage -Name "DiscordVideoCompressor.ShellExtension" -ErrorAction SilentlyContinue |
        ForEach-Object { Remove-AppxPackage -Package $_.PackageFullName -ErrorAction SilentlyContinue }
    Add-AppxPackage -Path $msixFile -ExternalLocation $ExternalLocation
    Write-Host "  Registered with external location $ExternalLocation" -ForegroundColor Green

    if ($RestartExplorer) {
        Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue
        Start-Process explorer
    }
} else {
    Write-Host "[4/4] Package ready: $msixFile" -ForegroundColor Green
}
