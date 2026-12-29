# Makes the key that signs the releases: the private half goes to a file outside the repository, the
# public half to crates/rt-sys/update-keys.txt, which the tools carry inside. Nothing is sent anywhere:
# at the end it says how to give the private half to GitHub, where release.yml signs with it.
#
# Usage: ./new-update-key.ps1 -KeyFile D:\Keys\rust-tools-update.pem
#
# From the first release built with a public key on, that tool refuses updates that are not signed: keep
# a copy of the private file somewhere safe. Without it, the users would have to download by hand.
param([Parameter(Mandatory)][string]$KeyFile)
$ErrorActionPreference = 'Stop'

function Fail([string]$why) { Write-Host "new-update-key.ps1: $why" -ForegroundColor Red; exit 1 }

$KeyFile = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($KeyFile)
if ($KeyFile.StartsWith("$PSScriptRoot\", [StringComparison]::OrdinalIgnoreCase)) { Fail 'the private key must not be in the repository' }
if (Test-Path -LiteralPath $KeyFile) { Fail "$KeyFile already exists" }
if (-not (Test-Path -LiteralPath (Split-Path $KeyFile))) { Fail "the folder $(Split-Path $KeyFile) does not exist" }
$openssl = (Get-Command openssl -ErrorAction SilentlyContinue).Source
if (-not $openssl) {
    $git = (Get-Command git -ErrorAction SilentlyContinue).Source
    $openssl = @("$env:USERPROFILE\scoop\apps\git\current\usr\bin\openssl.exe", "$env:ProgramFiles\Git\usr\bin\openssl.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $openssl) { Fail "openssl was not found (Git for Windows brings one; git is $git)" }
}

& $openssl genpkey -algorithm ed25519 -out $KeyFile
if ($LASTEXITCODE) { Fail 'openssl could not make the key' }
# The public key is the last 32 bytes of its DER form (44 bytes: a fixed header, then the key).
$der = New-TemporaryFile
try {
    & $openssl pkey -in $KeyFile -pubout -outform DER -out $der.FullName
    if ($LASTEXITCODE) { Fail 'openssl could not read the key back' }
    $bytes = [IO.File]::ReadAllBytes($der.FullName)
} finally { Remove-Item -LiteralPath $der.FullName }
if ($bytes.Length -ne 44) { Fail "unexpected public key ($($bytes.Length) bytes)" }
$public = -join ($bytes[12..43] | ForEach-Object { $_.ToString('x2') })
[IO.File]::AppendAllText("$PSScriptRoot\crates\rt-sys\update-keys.txt", "$public`n")

Write-Host "Private key: $KeyFile (keep a copy, never commit it)"
Write-Host "Public key:  $public (added to crates/rt-sys/update-keys.txt: commit it)"
Write-Host 'Before the next release, give the private key to GitHub:'
Write-Host "  Get-Content -Raw '$KeyFile' | gh secret set UPDATE_SIGNING_KEY"
