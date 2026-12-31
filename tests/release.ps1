# Offline verification only. Never installs JLink, opens the user profile or publishes.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path $PSScriptRoot)
$meta = cargo metadata --no-deps --format-version 1 --locked --offline | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cannot read project metadata' }
$version = ($meta.packages | Where-Object name -eq 'jlink').version
$setup = "JLink-$version-x64-Setup.exe"
$files = @('JLink.exe', $setup, 'RELEASE-NOTES.md')
$expected = $files + 'SHA256SUMS.txt'
$items = @(Get-ChildItem -LiteralPath dist -Force)
if ((Compare-Object -ReferenceObject $expected -DifferenceObject @($items.Name) -CaseSensitive) -or
    ($items | Where-Object { $_.PSIsContainer -or $_.LinkType -or !$_.Length })) {
    throw 'Unexpected release files'
}
$sums = foreach ($file in $files) {
    $path = Join-Path 'dist' $file
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $file"
    & ./installer/audit-binary.ps1 -Path $path
}
$manifest = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath dist/SHA256SUMS.txt))
if ([Text.Encoding]::UTF8.GetString($manifest) -cne (($sums -join "`n") + "`n")) {
    throw 'Release checksum mismatch'
}
$source = (Get-FileHash -LiteralPath target/release/jlink.exe).Hash
if ($source -ne (Get-FileHash -LiteralPath dist/JLink.exe).Hash) { throw 'Unexpected standalone' }
foreach ($file in @('JLink.exe', $setup)) {
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo((Resolve-Path -LiteralPath "dist/$file"))
    if ($info.ProductVersion.Trim() -cne $version) { throw 'Product version mismatch' }
    if ($file -eq $setup -and $info.FileDescription.Trim() -cne "JLink $version 预览版") {
        throw 'Installer preview label mismatch'
    }
}
$template = Get-Content -LiteralPath installer/notes.md -Raw
$notes = Get-Content -LiteralPath dist/RELEASE-NOTES.md -Raw
if ($notes -cne $template.Replace('{{VERSION}}', $version) -or
    !$notes.Contains("JLink v$version 公开预览版") -or !$notes.Contains($setup)) {
    throw 'Release notes differ from the reviewed template'
}
# The verified single-file binary handles --notices before GUI and profile initialization.
$license = Get-Content -LiteralPath LICENSE -Raw -Encoding utf8
$thirdParty = Get-Content -LiteralPath assets/third-party.txt -Raw -Encoding utf8
$expectedNotices = $license + "`nThird-party notices`n`n" + $thirdParty
$embedded = & ./dist/JLink.exe --notices | Out-String
if ($LASTEXITCODE -or $license -cnotmatch '^MIT License\r?\n\r?\nCopyright \(c\) \d{4} \S' -or
    $embedded.Trim().Replace("`r`n","`n") -cne $expectedNotices.Trim().Replace("`r`n","`n")) {
    throw 'Embedded license mismatch'
}
try {
    & ./installer/check.ps1 -Tag "v$version-invalid" -BuildOnly
    throw 'A non-matching tag was accepted'
} catch {
    if ($_.Exception.Message -notlike 'Tag must exactly match*') { throw }
}
# Both encodings and both UTF-16 byte alignments must be detected.
$fixture = Join-Path (Get-Location) ('.agent-work/tmp/release-test/' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $fixture
$sample = 'C:', 'Users', 'example', 'fixture.rs' -join '\'
$bytes = [Text.Encoding]::Unicode.GetBytes($sample)
$path = Join-Path $fixture 'sample.bin'
foreach ($payload in @([Text.Encoding]::UTF8.GetBytes($sample), $bytes, ([byte[]]@(1) + $bytes))) {
    [IO.File]::WriteAllBytes($path, $payload)
    try {
        & ./installer/audit-binary.ps1 -Path $path
        throw 'Missed an embedded test path'
    } catch {
        if ($_.Exception.Message -notlike '*path*artifact') { throw }
    }
}
'PASS: four files, hashes, versions, notices, tag mismatch and path detection.'
