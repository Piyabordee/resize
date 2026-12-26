# Builds the Rust binaries and stages a lean runnable app folder in ..\dist
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$nativeDir = $PSScriptRoot
$repoRoot = Split-Path $nativeDir -Parent

if (-not $SkipBuild) {
    Push-Location $nativeDir
    try {
        cargo build --release --workspace
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    } finally {
        Pop-Location
    }
}

$releaseDir = Join-Path $nativeDir "target\release"
$distDir = Join-Path $repoRoot "dist"

$required = @("BornCompress.exe", "BornCompress-cli.exe")
foreach ($name in $required) {
    if (-not (Test-Path (Join-Path $releaseDir $name))) { throw "$name not found in $releaseDir" }
}

if (Test-Path $distDir) { Remove-Item $distDir -Recurse -Force }
New-Item -ItemType Directory -Path $distDir | Out-Null

# Runtime files staged by windows-reactor-setup plus the two executables.
# Only English runtime resources are kept: the app UI is English-only and the
# other 85 locale folders only add install clutter.
$skipTopLevel = @(
    "build", "examples", "incremental", "deps", ".fingerprint",
    "BornCompress.exe", "BornCompress-cli.exe", "fake-ffmpeg.exe", "encode-bench.exe",
    "Microsoft.Web.WebView2.Core.dll",
    ".cargo-artifact-lock", ".cargo-build-lock", ".cargo-lock", ".windows-reactor-setup.lock"
)
$keepDirs = @("en-us", "Microsoft.UI.Xaml")
Get-ChildItem $releaseDir -Force | ForEach-Object {
    if ($_.Name -in $skipTopLevel) { return }
    if ($_.Name -like "fake-ffmpeg*" -or $_.Name -like "encode-bench*") { return }
    if ($_.PSIsContainer) {
        if ($_.Name -notin $keepDirs) { return }
    } elseif ($_.Extension -in @(".exe", ".pdb", ".d", ".rlib", ".rmeta", ".lib", ".exp")) {
        return
    }
    Copy-Item $_.FullName -Destination (Join-Path $distDir $_.Name) -Recurse -Force
}
Copy-Item (Join-Path $releaseDir "BornCompress.exe") (Join-Path $distDir "BornCompress.exe") -Force
Copy-Item (Join-Path $releaseDir "BornCompress-cli.exe") (Join-Path $distDir "BornCompress-cli.exe") -Force

# Window icon asset (loaded at runtime by windows-reactor).
$assetsDir = Join-Path $distDir "assets\brand"
New-Item -ItemType Directory -Path $assetsDir -Force | Out-Null
Copy-Item (Join-Path $repoRoot "assets\brand\borncompress.ico") (Join-Path $assetsDir "borncompress.ico") -Force

# FFmpeg only: ffprobe is no longer used (duration is read from ffmpeg's metadata output).
$ffmpeg = Join-Path $repoRoot "ffmpeg.exe"
if (Test-Path $ffmpeg) {
    Copy-Item $ffmpeg (Join-Path $distDir "ffmpeg.exe") -Force
} else {
    Write-Warning "ffmpeg.exe not found in the repository root; the installer needs it"
}

$total = (Get-ChildItem $distDir -Recurse -File | Measure-Object Length -Sum).Sum
$files = (Get-ChildItem $distDir -Recurse -File | Measure-Object).Count
Write-Host ("Staged {0} files, {1:N1} MB -> {2}" -f $files, ($total / 1MB), $distDir) -ForegroundColor Green
