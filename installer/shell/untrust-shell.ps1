# Removes the shell package signing certificate from the machine Trusted People store.
# Runs elevated from the MSI after unregister-shell.ps1.
$ErrorActionPreference = 'Stop'

$cerPath = Join-Path $PSScriptRoot 'BornCompressShell.cer'
$certutil = Join-Path $env:SystemRoot 'System32\certutil.exe'
if (-not (Test-Path -LiteralPath $cerPath)) { return }

$thumb = (New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($cerPath)).Thumbprint
& $certutil -delstore TrustedPeople $thumb | Out-Null
