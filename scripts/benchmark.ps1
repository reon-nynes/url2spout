param([int]$Seconds=60,[string]$AppDir=(Join-Path (Split-Path $PSScriptRoot) 'dist'))
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$report=Join-Path $root 'target/benchmark.csv'
$probe=Join-Path $root 'target/native/Release/receiver.exe'
$app=Join-Path $AppDir 'url2spout.exe'
$fixture=(Resolve-Path "$root/tests/fixtures/overlay.html").Path
$results=@()
foreach ($path in 'GpuOverlay','PixelOverlay') {
 foreach ($count in 1,2) {
  foreach ($preview in $true,$false) {
    $profile=Join-Path $root ('target/bench/'+[guid]::NewGuid().ToString('N'))
    New-Item -Type Directory -Force $profile | Out-Null
    $sources=@(foreach ($id in 1..$count) { @{
        id=$id;address=$fixture;label="Benchmark $id";name="Bench-$PID-$id";css='';
        canvas=@{width=1920;height=1080;fps=30;scale=1.0}
    } })
    @{version=1;sources=$sources;autostart=$true;energy_saving=!$preview;last_running=@(1..$count)} |
        ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM "$profile/sources.json"
    $env:URL2SPOUT_PROFILE=$profile
    $env:URL2SPOUT_FRAME_MODE=$path
    $p=Start-Process -FilePath $app -PassThru -WindowStyle Hidden
    try {
        Start-Sleep -Seconds 4
        if ($p.HasExited) {throw "App exited $($p.ExitCode)"}
        $known=@($p.Id); $tree=Get-CimInstance Win32_Process -Filter "Name='url2spout.exe'"
        for($i=0;$i -lt 4;$i++){ $known=@($known + @($tree | Where-Object {$_.ParentProcessId -in $known} | ForEach-Object ProcessId) | Select-Object -Unique) }
        $before=@(Get-Process -Id $known -ErrorAction SilentlyContinue)
        $cpu0=($before | Measure-Object CPU -Sum).Sum
        $sw=[Diagnostics.Stopwatch]::StartNew()
        $probes=@(foreach($id in 1..$count) {
            Start-Process $probe -ArgumentList "Bench-$PID-$id",$Seconds -WindowStyle Hidden -PassThru -RedirectStandardOutput "$profile/probe-$id.json"
        })
        foreach($probeProcess in $probes){$probeProcess.WaitForExit();if($probeProcess.ExitCode){throw "Receiver exited $($probeProcess.ExitCode)"}}
        $after=@(Get-Process -Id $known -ErrorAction SilentlyContinue)
        $cpu1=($after | Measure-Object CPU -Sum).Sum
        $cores=($cpu1-$cpu0)/$sw.Elapsed.TotalSeconds
        foreach($id in 1..$count){
            $obs=Get-Content -Raw "$profile/probe-$id.json" | ConvertFrom-Json
            $results += [pscustomobject]@{mode=$path;sources=$count;preview=$preview;source=$id;width=$obs.width;height=$obs.height;
                target_fps=30;sender_fps=[math]::Round($obs.sent/$Seconds,2);received=$obs.received;seconds=$Seconds;
                cpu_core_equivalents=[math]::Round($cores,3);working_set_mib=[math]::Round(($after|Measure-Object WorkingSet64 -Sum).Sum/1MB,1)}
        }
        $results | Export-Csv $report -NoTypeInformation
    } finally {
        if (!$p.HasExited){$null=$p.CloseMainWindow();if(!$p.WaitForExit(6000)){$p.Kill()}}
        Remove-Item Env:URL2SPOUT_PROFILE,Env:URL2SPOUT_FRAME_MODE -ErrorAction SilentlyContinue
    }
  }
 }
}
$results | Format-Table
