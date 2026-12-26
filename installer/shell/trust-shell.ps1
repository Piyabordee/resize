# Trusts the shell package signing certificate in the machine Trusted People store.
# Runs elevated from the MSI; per-user package registration follows in register-shell.ps1.
$ErrorActionPreference = 'Stop'

$cerPath = Join-Path $PSScriptRoot 'BornCompressShell.cer'
$certutil = Join-Path $env:SystemRoot 'System32\certutil.exe'
if (-not (Test-Path -LiteralPath $cerPath)) { throw "Missing $cerPath" }

& $certutil -f -addstore TrustedPeople $cerPath | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Could not trust the BornCompress shell package certificate." }
