# Fresh install, same-version reinstall and dual-edition tests. No user preferences.
param([string]$Compiler)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot)
$reg='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\JLink.Client_is1'
$runKey='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Test-JLinkStartup { return (Test-Path $runKey) -and ((Get-Item $runKey).Property -contains 'JLink.Client') }
$mutex=$null
if([Threading.Mutex]::TryOpenExisting('Local\JLink.Client.v1',[ref]$mutex)){
    $mutex.Dispose()
    throw 'Exit running JLink before this test.'
}
if((Test-Path $reg) -or (Test-JLinkStartup) -or (Test-Path "$env:LOCALAPPDATA\Programs\JLink") -or (Get-Process -Name jlink -ErrorAction SilentlyContinue)){
    throw 'An existing installation, startup entry or process is present. Skipping test.'
}
$built=& "$PSScriptRoot\build.ps1" -Compiler $Compiler
if($LASTEXITCODE){throw 'Build failed'}
$base=Join-Path (Get-Location) ('.agent-work/tmp/client/install-'+[guid]::NewGuid().ToString('N'))
$dir=Join-Path $base 'Programs\JLink'
$profilePath=Join-Path $base 'JLink\settings.json'
$singleDir=Join-Path $base '单文件 JLink'
$single=Join-Path $singleDir 'JLink.exe'
New-Item -ItemType Directory -Path (Split-Path $profilePath),$singleDir | Out-Null
Set-Content -LiteralPath $profilePath -Value '{"test":"preserve"}'
$hash=(Get-FileHash $profilePath).Hash
$expected=(Get-FileHash 'target/release/jlink.exe').Hash
Copy-Item -LiteralPath $built.Standalone -Destination $single
function Invoke-InstallStep($File,$Step,$Options){
    $log=Join-Path $base "$Step.log"
    $argsList=@('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',('/LOG="'+$log+'"'))+$Options
    $p=Start-Process -FilePath $File -ArgumentList $argsList -WindowStyle Hidden -Environment @{TEMP=$base;TMP=$base;LOCALAPPDATA=$base} -PassThru -Wait
    "$Step exit=$($p.ExitCode)"
    if($Step -eq 'protect'){
        if(!$p.ExitCode -or (Test-Path $reg)){throw 'Installer accepted a standalone directory'}
    }elseif($p.ExitCode){throw "Exit $($p.ExitCode) see $log"}
    if((Get-FileHash $profilePath).Hash -ne $hash -or (Test-JLinkStartup)){throw 'Profile or startup changed'}
    if(@(Get-ChildItem -LiteralPath $singleDir -Force).Count -ne 1 -or (Get-FileHash $single).Hash -ne $expected){
        throw 'Standalone file changed'
    }
}
"test=$base"
# Redirect stdout explicitly for a Windows GUI executable.
$info=[Diagnostics.ProcessStartInfo]::new($single,'--notices')
$info.UseShellExecute=$false
$info.WindowStyle='Hidden'
$info.RedirectStandardOutput=$true
$info.StandardOutputEncoding=[Text.Encoding]::UTF8
$info.Environment['LOCALAPPDATA']=$base
$p=[Diagnostics.Process]::Start($info)
$read=$p.StandardOutput.ReadToEndAsync()
$expectedNotices = (Get-Content -LiteralPath LICENSE -Raw -Encoding utf8) +
    "`nThird-party notices`n`n" + (Get-Content -LiteralPath 'assets/third-party.txt' -Raw -Encoding utf8)
if(!$p.WaitForExit(5000) -or $p.ExitCode -or $read.Result -cne $expectedNotices){
    throw 'Standalone notices mismatch'
}
'Embedded notices PASS'
Invoke-InstallStep $built.Setup 'protect' @(('/DIR="'+$singleDir+'"'),'/TASKS=""','/NOICONS')
try{
    foreach($step in 'fresh','reinstall'){
        Invoke-InstallStep $built.Setup $step @(('/DIR="'+$dir+'"'),'/TASKS=""','/NOICONS')
        $registered=Test-Path $reg
        $fallback=Select-String -LiteralPath (Join-Path $base "$step.log") -SimpleMatch 'Windows uninstall registration unavailable' -Quiet
        "registered=$registered fallback=$fallback"
        if(($registered -eq $fallback) -or (Get-FileHash (Join-Path $dir 'jlink.exe')).Hash -ne $expected){throw 'Registration or hash mismatch'}
        if((Get-FileHash (Join-Path $dir 'JLink-LICENSE.txt')).Hash -ne (Get-FileHash 'LICENSE').Hash){throw 'License mismatch'}
        if((Get-FileHash (Join-Path $dir 'JLink-Notices.txt')).Hash -ne (Get-FileHash 'assets/third-party.txt').Hash){throw 'Notice mismatch'}
    }
    $previous=$env:JLINK_SMOKE_ROOT
    try{
        $env:JLINK_SMOKE_ROOT=$base
        cargo test --offline --locked --test editions shared_windows_profile -- --ignored --exact --nocapture
        if($LASTEXITCODE){throw 'Cross-edition test failed'}
    }finally{ $env:JLINK_SMOKE_ROOT=$previous }
}finally{
    $candidate=Join-Path $dir 'unins000.exe'
    if(Test-Path -LiteralPath $candidate){
        $uninstaller=(Resolve-Path -LiteralPath $candidate).Path
        if(!$uninstaller.StartsWith("$base\",[StringComparison]::OrdinalIgnoreCase)){throw 'Unexpected uninstaller path'}
        Invoke-InstallStep $uninstaller 'uninstall' @()
    }
}
if((Test-Path $reg) -or (Test-Path (Join-Path $dir 'jlink.exe'))){throw 'Uninstall incomplete'}
Get-Item -LiteralPath $built.Setup,$built.Standalone | ForEach-Object { "$($_.Name) $($_.Length) $((Get-FileHash -LiteralPath $_.FullName).Hash)" }
'PASS'
