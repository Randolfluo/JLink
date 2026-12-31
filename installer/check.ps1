# PowerShell 7. Run from a Windows x64 MSVC shell with dependencies already fetched.
[CmdletBinding()]
param([string]$Tag, [switch]$BuildOnly)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location -LiteralPath $root
$hostInfo = rustc -vV
if ($LASTEXITCODE -or $hostInfo -notcontains 'host: x86_64-pc-windows-msvc') {
    throw 'Expected x86_64-pc-windows-msvc'
}
$meta = cargo metadata --format-version 1 --locked --offline --no-deps | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Unable to read project version' }
$package = $meta.packages | Where-Object name -eq 'jlink'
if ($package.license -cne 'MIT') { throw 'Expected MIT for JLink' }
$version = $package.version
if ($version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Expected numeric project version' }
if ($PSBoundParameters.ContainsKey('Tag') -and $Tag -cne "v$version") {
    throw 'Tag must exactly match v followed by the Cargo version'
}
if ($meta.target_directory -ne (Join-Path $root 'target')) { throw 'Expected a local target directory' }
if (!$BuildOnly) {
    cargo fmt --all --check
    if ($LASTEXITCODE) { throw 'Format check failed' }
    cargo clippy --all-targets --locked --offline -- -D warnings
    if ($LASTEXITCODE) { throw 'Clippy failed' }
    cargo test --locked --offline
    if ($LASTEXITCODE) { throw 'Offline tests failed' }
}
# Append to the repository's MSVC flags, keeping the static CRT. Cargo passes
# these flags to dependencies too, including source locations in panic strings.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$prefixes = @($HOME, $env:USERPROFILE, $env:RUSTUP_HOME, $cargoHome, $root) |
    Where-Object { $_ } | Select-Object -Unique
$flags = foreach ($prefix in $prefixes) {
    "--remap-path-prefix=$prefix=/src"
}
$toml = 'target.x86_64-pc-windows-msvc.rustflags=' + (ConvertTo-Json -InputObject @($flags) -Compress)
cargo --config $toml build --release --locked --offline
if ($LASTEXITCODE) { throw 'Release build failed' }
$exe = Join-Path $root 'target/release/jlink.exe'
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe)
if ($info.ProductVersion.Trim() -cne $version -or $info.FileVersion.Trim() -cne $version -or
    $info.ProductVersionRaw -ne [version]"$version.0" -or $info.FileVersionRaw -ne [version]"$version.0") {
    throw 'Check assets/windows.rc version'
}
if (!$info.IsPreRelease) { throw 'Expected a preview executable' }
& "$PSScriptRoot/audit-binary.ps1" -Path $exe
