param([string]$Compiler,[switch]$RefreshNotices,[string]$Tag)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot)
$meta=cargo metadata --offline --locked --format-version 1 | ConvertFrom-Json
if($LASTEXITCODE){throw 'Cargo metadata failed'}
$release=Join-Path $meta.target_directory 'release'
if($release -ne (Join-Path (Get-Location) 'target/release')){throw 'Expected a local target/release build'}
$version=($meta.packages | Where-Object name -eq 'jlink').version
if($version -notmatch '^\d+\.\d+\.\d+$'){throw 'Invalid version'}
$pieces=foreach($dep in ($meta.packages | Sort-Object name,version)){
    if($dep.name -eq 'jlink'){continue}
    if($dep.license -notmatch '\bMIT\b'){throw "Check license of $($dep.name)"}
    "$($dep.name) $($dep.version)"
    $dir=Split-Path $dep.manifest_path
    Get-Content -LiteralPath (Join-Path $dir 'LICENSE-MIT') -Raw -Encoding utf8
    if($dep.license -match 'Unicode-3.0'){Get-Content -LiteralPath (Join-Path $dir 'LICENSE-UNICODE') -Raw -Encoding utf8}
}
$notices=Join-Path (Get-Location) 'assets/third-party.txt'
$text=($pieces -join "`n").Replace("`r`n","`n").TrimEnd()+"`n"
if($RefreshNotices){
    [IO.File]::WriteAllText($notices,$text)
    return
}
if([IO.File]::ReadAllText($notices).Replace("`r`n","`n") -cne $text){
    throw 'Review licenses, run installer/build.ps1 -RefreshNotices, and check the changes.'
}
if(!$Compiler){
    $Compiler=Join-Path (Get-Location) '.agent-work/tooling/inno/client/compiler/ISCC.exe'
    if(!(Test-Path -LiteralPath $Compiler)){ $Compiler=(Get-Command ISCC.exe).Source }
}
$forTag = $PSBoundParameters.ContainsKey('Tag')
if ($forTag) {
    # Only a new, clean dist/ can be used as a release input.
    $dist = Join-Path (Get-Location) 'dist'
    if (Test-Path -LiteralPath $dist) { throw 'dist already exists; use a clean release workspace' }
    & "$PSScriptRoot/check.ps1" -Tag $Tag | Out-Host
} else {
    & "$PSScriptRoot/check.ps1" -BuildOnly | Out-Host
}
$exe = Join-Path $release 'jlink.exe'
$options = @('--quiet', '--no-ide-signtools', "--define=AppVersion=$version")
if ($forTag) {
    $null = New-Item -ItemType Directory -Path $dist
    $stem = "JLink-$version-x64-Setup"
    $setup = Join-Path $dist "$stem.exe"
    $standalone = Join-Path $dist 'JLink.exe'
    $options += @('--define=PublicBuild=1', "--output-dir=$dist", "--output-filename=$stem")
} else {
    $stem = "JLink-$version-dev-x64"
    $setup = Join-Path $PSScriptRoot "Output/$stem-Setup.exe"
    $standalone = Join-Path $PSScriptRoot "Output/$stem/JLink.exe"
}
& $Compiler @options "$PSScriptRoot\JLink.iss" | Out-Host
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $setup)) { throw 'ISCC failed' }
if ([Diagnostics.FileVersionInfo]::GetVersionInfo($setup).ProductVersion.Trim() -cne $version) {
    throw 'Installer version mismatch'
}
& "$PSScriptRoot/audit-binary.ps1" -Path $setup
$null = New-Item -ItemType Directory -Force -Path (Split-Path $standalone)
Copy-Item -LiteralPath $exe -Destination $standalone
if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $standalone).Hash) {
    throw 'Standalone copy mismatch'
}
if ($forTag) {
    $notes = Join-Path $dist 'RELEASE-NOTES.md'
    $template = Get-Content -LiteralPath "$PSScriptRoot/notes.md" -Raw -Encoding utf8
    if (!$template.Contains('{{VERSION}}')) { throw 'Release notes must include version' }
    [IO.File]::WriteAllText($notes, $template.Replace('{{VERSION}}', $version))
    $sums = foreach ($file in $standalone, $setup, $notes) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path -Leaf $file)"
    }
    # Byte-for-byte comparable with sha256sum on the publishing runner.
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), ($sums -join "`n") + "`n")
    if (@(Get-ChildItem -Force -LiteralPath $dist).Count -ne 4) { throw 'Unexpected release content' }
}
[pscustomobject]@{Setup=$setup; Standalone=$standalone}
