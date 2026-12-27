# Builds, signs and publishes a Ferrite update. Raise the version in Cargo.toml first.
# The signing key stays in %USERPROFILE%\.ferrite and must never be added to this repository.
param(
    [Parameter(Mandatory)][ValidateSet('Performance', 'Quality', 'Functionality', 'Security', 'Stability', 'Personalization')][string]$Lineup,
    [string]$Notes = 'Ferrite update'
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$repo = 'Partvision/Ferrite'
$key = Join-Path $env:USERPROFILE '.ferrite\update-signing-key.pem'
$openssl = Join-Path $env:ProgramFiles 'Git\usr\bin\openssl.exe'
$gh = if (Get-Command gh -ErrorAction SilentlyContinue) { 'gh' } else { Join-Path $env:LOCALAPPDATA 'Temp\ferrite_gh\gh\bin\gh.exe' }
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

# Keeps this PC's folder names out of the public program. Encoded because the path has spaces.
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$PSScriptRoot=ferrite") -join [char]0x1f
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot 'target\publish'
cargo build --release
if ($LASTEXITCODE) { throw 'the build failed' }
$env:CARGO_ENCODED_RUSTFLAGS = $null
$env:CARGO_TARGET_DIR = $null
foreach ($private in $env:USERPROFILE, ($env:USERPROFILE -replace '\\', '/'), (Split-Path $PSScriptRoot -Parent)) {
    if (Select-String -Path target\publish\release\ferrite.exe -Pattern $private -SimpleMatch -Quiet) { throw "the program still contains $private" }
}
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\publish\release\ferrite.exe dist\Ferrite-Setup.exe -Force

$hash = (Get-FileHash dist\Ferrite-Setup.exe -Algorithm SHA256).Hash.ToLower()
$size = (Get-Item dist\Ferrite-Setup.exe).Length
$manifest = Join-Path (Resolve-Path dist) 'latest.txt'
[IO.File]::WriteAllText($manifest, "ferrite-update-1`nversion=$version`nsize=$size`nsha256=$hash`n")
& $openssl dgst -sha256 -sign $key -out "$manifest.sig" $manifest
if ($LASTEXITCODE) { throw 'signing failed' }
# Refuse to publish anything the app's pinned key would reject.
& $openssl dgst -sha256 -keyform DER -verify src\update_key.der -signature "$manifest.sig" $manifest
if ($LASTEXITCODE) { throw 'the signature does not match the key in the app' }

$packages = cargo tree --locked -e normal --prefix none --format '{p}  |  {l}  |  {r}' | ForEach-Object { $_ -replace ' \(\*\)$', '' } | Where-Object { $_ -and $_ -notmatch '^ferrite ' } | Sort-Object -Unique
if ($LASTEXITCODE -or -not $packages) { throw 'could not list the open source packages' }
$notices = @('Ferrite includes these open source packages:', '') + $packages
[IO.File]::WriteAllLines((Join-Path (Resolve-Path dist) 'THIRD-PARTY-NOTICES.txt'), $notices)

& $gh release create "v$version" dist\Ferrite-Setup.exe dist\latest.txt dist\latest.txt.sig dist\THIRD-PARTY-NOTICES.txt --repo $repo --title "Ferrite $version ($Lineup Lineup)" --notes $Notes --latest
if ($LASTEXITCODE) { throw 'publishing failed' }
