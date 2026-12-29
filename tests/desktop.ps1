# Interactive Windows 11 session. Only interact with the child process.
param([int]$Cycles=10,[int]$IdleSeconds=3,[switch]$Pictures,[switch]$Counters,[switch]$CheckPhysical)
$ErrorActionPreference='Stop'
Set-Location (Split-Path $PSScriptRoot)
$mutex=$null
if([Threading.Mutex]::TryOpenExisting('Local\JLink.Client.v1',[ref]$mutex)){
    $mutex.Dispose()
    throw 'Exit running JLink before this test.'
}
if(Get-Process -Name jlink -ErrorAction SilentlyContinue){throw 'Exit running JLink before this test.'}
cargo build --offline --locked --release
if($LASTEXITCODE){throw 'Release build failed'}
$bin=(Resolve-Path target/release/jlink.exe).Path
$root=Join-Path (Get-Location) ('.agent-work/tmp/client/ui-'+[guid]::NewGuid().ToString('N'))
$folder=Join-Path $root 'JLink'
New-Item -ItemType Directory $folder | Out-Null
$fake=@{id=[guid]::NewGuid().ToString('N');username='JNU-2026';key=[guid]::NewGuid().ToString('N')}
@{version=1;accounts=@($fake);selected=$fake.id;network=@{adapter='offline-fixture'};auto_connect=$false} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $folder 'settings.json') -Encoding utf8NoBOM
Add-Type -AssemblyName System.Drawing
Add-Type -Path (Join-Path $PSScriptRoot 'desktop.cs')
# Optional read-only comparison for a host with IPv4 bound to its physical LAN adapters.
if($CheckPhysical){
    [NativeTest]::PhysicalNames=[string[]]@(Get-NetAdapter -Physical | Where-Object InterfaceType -In 6,71 | ForEach-Object Name)
}
$snapshot=[Action[IntPtr,string]]{
    param($Window,$Name)
    if(!$Pictures){return}
    Start-Sleep -Milliseconds 160
    $r=[NativeTest]::Box($Window)
    $bmp=[Drawing.Bitmap]::new($r[2],$r[3])
    $g=[Drawing.Graphics]::FromImage($bmp)
    $dc=$g.GetHdc()
    try{if(![NativeTest]::PrintWindow($Window,$dc,2)){throw 'PrintWindow'}}finally{$g.ReleaseHdc($dc);$g.Dispose()}
    $bmp.Save((Join-Path $root "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    # Inspect only the feedback strip of the synthetic network form.
    # Relative channel dominance tolerates font smoothing at different DPIs.
    if ($Name -in 'invalid','manual','saved'){
        $d=[NativeTest]::GetDpiForWindow($Window)/96
        $red=0; $green=0
        for($y=$bmp.Height-[int](105*$d);$y -lt $bmp.Height-[int](72*$d);$y++){
            for($x=[int](145*$d);$x -lt $bmp.Width-[int](22*$d);$x+=2){
                $c=$bmp.GetPixel($x,$y)
                if($c.R -gt ($c.G+65) -and $c.R -gt ($c.B+40)){$red++}
                if($c.G -gt ($c.R+50) -and $c.G -gt ($c.B+10)){$green++}
            }
        }
        $bmp.Dispose()
        if(($Name -eq 'invalid' -and $red -lt 3) -or
           ($Name -eq 'manual' -and ($red -gt 0 -or $green -gt 0)) -or
           ($Name -eq 'saved' -and $green -lt 3)){
            throw "Unexpected network feedback $Name red=$red green=$green"
        }
    } else { $bmp.Dispose() }
}
"run=$root"
$oldDpi=[NativeTest]::SetThreadDpiAwarenessContext(-4)
[NativeTest]::Clock.Start()
$process=Start-Process -FilePath $bin -ArgumentList '--tray' -WindowStyle Hidden -Environment @{LOCALAPPDATA=$root} -PassThru
[NativeTest]::Client=$process
[NativeTest]::Profile=Join-Path $folder "settings.json"
$panel=0
try{
    [NativeTest]::Wait([Func[bool]]{[NativeTest]::Find('Panel') -ne 0},'panel')
    $panel=[NativeTest]::Find('Panel')
    $second=Start-Process -FilePath $bin -ArgumentList '--tray' -WindowStyle Hidden -Environment @{LOCALAPPDATA=$root} -PassThru
    if(!$second.WaitForExit(5000) -or $second.ExitCode -ne 0 -or $panel -ne [NativeTest]::Find('Panel')){throw 'Second instance check failed'}
    [NativeTest]::Check($panel,$Cycles,$IdleSeconds,$snapshot)
    if($Counters -and !$process.HasExited) {
        # Only collect this instance, after the UI has returned to tray.
        [NativeTest]::Measure('counter-start')
        foreach($query in @('\Thread(jlink/*)\Context Switches/sec',("\GPU Engine(pid_"+$process.Id+"_*)\Utilization Percentage"))){
            try {
                $readings=Get-Counter -Counter $query -MaxSamples 3 -SampleInterval 1 -ErrorAction Stop
                foreach($reading in $readings) {
                    $samples=$reading.CounterSamples
                    "$query count=$($samples.Count) sum=$(($samples | Measure-Object CookedValue -Sum).Sum) max=$(($samples | Measure-Object CookedValue -Maximum).Maximum)"
                }
            } catch { "$query unavailable $($_.FullyQualifiedErrorId)" }
        }
        [NativeTest]::Measure('counter-end')
    }
    $result=Get-Content -LiteralPath ([NativeTest]::Profile) -Raw | ConvertFrom-Json
    if($result.network.adapter -ne 'offline-fixture' -or $result.network.manual_ip -or $result.auto_connect){throw 'Offline selection or preferences changed'}
    if($result.accounts[0].key -ne $fake.key -or $result.selected -ne $fake.id){throw 'Credential reference changed'}
}finally{
    if($panel -and !$process.HasExited){[void][NativeTest]::PostMessageW($panel,0x16,1,0)}
    [void][NativeTest]::SetThreadDpiAwarenessContext($oldDpi)
    if(!$process.WaitForExit(6000)){throw 'shutdown timeout'}
    if($process.ExitCode -ne 0){throw "exit $($process.ExitCode)"}
}
'PASS'
