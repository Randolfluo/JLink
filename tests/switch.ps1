# Launched only by tests/editions.rs with a fresh synthetic Windows profile.
param([Parameter(Mandatory)][string]$Root)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot)
if(!(Split-Path (Resolve-Path -LiteralPath $Root).Path).Equals((Resolve-Path '.agent-work/tmp/client').Path) -or
    (Split-Path $Root -Leaf) -notmatch '^install-[a-f0-9]{32}$'){throw 'Unexpected test root'}
$local=Join-Path $Root 'test-user'
$profileFile=Join-Path $local 'JLink/settings.json'
$installed=Join-Path $Root 'Programs/JLink/jlink.exe'
$single=Join-Path $Root '单文件 JLink/JLink.exe'
$release=(Get-FileHash -LiteralPath 'target/release/jlink.exe').Hash
foreach($exe in $installed,$single){
    if((Get-FileHash -LiteralPath $exe).Hash -ne $release){throw 'Outdated binary'}
}
Add-Type -Path "$PSScriptRoot/desktop.cs"
[NativeTest]::Profile=$profileFile
function Read-TestProfile {
    $s=Get-Content -LiteralPath $profileFile -Raw | ConvertFrom-Json
    if($s.auto_connect -ne $false -or $s.network.adapter -ne 'offline-fixture' -or
       $s.accounts.Count -ne 1 -or $s.accounts[0].username -notin 'JNU-FIXTURE','JNU-SHARED' -or
       $s.accounts[0].id -ne $s.selected){throw 'Unsafe or unexpected test profile'}
    return $s
}
$seed=Read-TestProfile
function Invoke-Edition([string]$First,[string]$Second,[int]$Step){
    $before=Read-TestProfile
    $environment=@{LOCALAPPDATA=$local;TMP=$Root;TEMP=$Root}
    $p=Start-Process -FilePath $First -ArgumentList '--tray' -Environment $environment -WorkingDirectory (Split-Path $First) -WindowStyle Hidden -PassThru
    [NativeTest]::Client=$p
    $panel=0
    try{
        [NativeTest]::Wait([Func[bool]]{[NativeTest]::Find('Panel') -ne 0},'test panel')
        $panel=[NativeTest]::Find('Panel')
        $other=Start-Process -FilePath $Second -Environment $environment -WorkingDirectory (Split-Path $Second) -WindowStyle Hidden -PassThru
        if(!$other.WaitForExit(5000) -or $other.ExitCode -ne 0 -or $p.HasExited -or
           $panel -ne [NativeTest]::Find('Panel')){throw 'Cross-edition singleton failed'}
        [NativeTest]::Edition($panel,$Step)
    }finally{
        if($panel -and !$p.HasExited){[NativeTest]::Post($panel,0x16,1,0)}
        if(!$p.WaitForExit(6000) -or $p.ExitCode -ne 0){throw 'Edition shutdown failed'}
    }
    $after=Read-TestProfile
    if($after.selected -ne $seed.selected -or $after.accounts[0].key -ne $seed.accounts[0].key){throw 'Account or credential reference changed'}
    if(@(Get-ChildItem -LiteralPath (Split-Path $single) -Force).Count -ne 1){throw 'Extra standalone files'}
    "edition step $Step PASS"
}
Invoke-Edition $single $installed 1
Invoke-Edition $installed $single 2
Invoke-Edition $single $installed 3
