# Reject embedded local build paths. Keep matches out of logs.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
$bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Path))
$pattern = '(?i)(?:[a-z]:[\\/]+(?:users|documents and settings|actions-runner|a[\\/]+[^\\/]+[\\/]+)|[\\/]+\.cargo[\\/]+registry[\\/]+src[\\/]+|/home/[^/]+/|github_pat_[a-z0-9_]{20}|gh[pousr]_[a-z0-9]{20})'
$prefixes = @($HOME, $env:USERPROFILE, $env:CARGO_HOME, $env:RUSTUP_HOME, (Split-Path $PSScriptRoot)) |
    Where-Object { $_ -and $_.Length -gt 3 } | Select-Object -Unique
foreach ($text in @([Text.Encoding]::UTF8.GetString($bytes),
                    [Text.Encoding]::Unicode.GetString($bytes),
                    [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length-1))) {
    if ($text -match $pattern) { throw 'Possible local path or credential in artifact' }
    foreach ($prefix in $prefixes) {
        if ($text.Contains($prefix, [StringComparison]::OrdinalIgnoreCase) -or
            $text.Contains($prefix.Replace('\','/'), [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Local build path found in artifact'
        }
    }
}
