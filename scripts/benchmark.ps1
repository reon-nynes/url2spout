param([int]$Seconds=60,[string]$Report=(Join-Path (Split-Path $PSScriptRoot) 'target/benchmark.csv'),[string]$AppDir=(Join-Path (Split-Path $PSScriptRoot) 'dist-webview2'))
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
Add-Type -Path "$root/tests/support/AppWindow.cs"
$probe=Join-Path $root 'target/native/Release/receiver.exe'
$app=Join-Path $AppDir 'url2spout.exe'
$fixture=(Resolve-Path "$root/tests/fixtures/overlay.html").Path
$results=@()
foreach ($path in 'GpuOverlay','PixelOverlay') {
 foreach ($count in 1,2) {
  foreach ($preview in $true,$false) {
    $testRoot=if($env:URL2SPOUT_TEST_ROOT){$env:URL2SPOUT_TEST_ROOT}else{Join-Path $root 'target/bench'}
    $testProfile=Join-Path $testRoot ([guid]::NewGuid().ToString('N'))
    New-Item -Type Directory -Force $testProfile | Out-Null
    $sources=@(foreach ($id in 1..$count) { @{
        id=$id;address=$fixture;label="Benchmark $id";name="Bench-$PID-$id";css='';
        canvas=@{width=1920;height=1080;fps=30;scale=1.0}
    } })
    @{version=1;sources=$sources;autostart=$true;energy_saving=!$preview;last_running=@(1..$count)} |
        ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM "$testProfile/sources.json"
    $env:URL2SPOUT_PROFILE=$testProfile
    $env:URL2SPOUT_FRAME_MODE=$path
    $env:URL2SPOUT_BENCHMARK='1'
    $p=Start-Process -FilePath $app -PassThru -WindowStyle Hidden
    try {
        $warm=[Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 250
            $samples=if(Test-Path "$testProfile/metrics.tsv"){Get-Content "$testProfile/metrics.tsv" -Tail $count}
        } while ((!$samples -or [long](@($samples)[-1].Split([char]9)[2]) -lt 25) -and !$p.HasExited -and $warm.Elapsed.TotalSeconds -lt 30)
        if (!$samples){throw 'No application samples during warm-up'}
        Start-Sleep -Seconds 2
        if ($p.HasExited) {throw "App exited $($p.ExitCode)"}
        $known=@($p.Id); $tree=Get-CimInstance Win32_Process -Filter "Name='url2spout.exe' OR Name='msedgewebview2.exe'"
        for($i=0;$i -lt 4;$i++){ $known=@($known + @($tree | Where-Object {$_.ParentProcessId -in $known} | ForEach-Object ProcessId) | Select-Object -Unique) }
        $before=@(Get-Process -Id $known -ErrorAction SilentlyContinue)
        $cpu0=($before | Measure-Object CPU -Sum).Sum
        $first=@{}
        foreach ($row in Get-Content "$testProfile/metrics.tsv"){ $v=$row.Split([char]9); $first[$v[1]]=$v }
        $sw=[Diagnostics.Stopwatch]::StartNew()
        $probes=@(foreach($id in 1..$count) {
            Start-Process $probe -ArgumentList "Bench-$PID-$id",$Seconds -WindowStyle Hidden -PassThru -RedirectStandardOutput "$testProfile/probe-$id.json"
        })
        foreach($probeProcess in $probes){$probeProcess.WaitForExit();if($probeProcess.ExitCode){throw "Receiver exited $($probeProcess.ExitCode)"}}
        $after=@(Get-Process -Id $known -ErrorAction SilentlyContinue)
        $cpu1=($after | Measure-Object CPU -Sum).Sum
        $cores=($cpu1-$cpu0)/$sw.Elapsed.TotalSeconds
        foreach($id in 1..$count){
            $obs=Get-Content -Raw "$testProfile/probe-$id.json" | ConvertFrom-Json
            $f=$first["$id"]
            $rows=@(Get-Content "$testProfile/metrics.tsv" | Where-Object {
                $v=$_.Split([char]9); $v[1] -eq "$id" -and [long]$v[0] -ge [long]$f[0]
            })
            $z=$rows[-1].Split([char]9)
            $actual=if($z[3] -eq '1'){'GpuOverlay'}else{'PixelOverlay'}
            if ($path -ne $actual){throw "Unexpected renderer path: $actual"}
            $reads=[long]$z[4]-[long]$f[4]
            if ($reads -ne 0){throw "Unexpected preview copy count: $reads"}
            $attached=[int]($preview -and $id -eq 1)
            foreach($row in $rows){
                $v=$row.Split([char]9)
                if ($v.Count -lt 6 -or [int]$v[5] -ne $attached){throw "Unexpected native attachment for source $id"}
            }
            if($obs.width -ne 1920 -or $obs.height -ne 1080 -or $obs.received -le 0){throw "Receiver missed expected output"}
            $fps=1000.0*([long]$z[2]-[long]$f[2])/([long]$z[0]-[long]$f[0])
            $results += [pscustomobject]@{mode=$path;sources=$count;preview=$preview;source=$id;width=$obs.width;height=$obs.height;
                target_fps=30;sender_fps=[math]::Round($fps,2);received=$obs.received;preview_copies=$reads;native_attached=$attached;seconds=$Seconds;
                cpu_core_equivalents=[math]::Round($cores,3);working_set_mib=[math]::Round(($after|Measure-Object WorkingSet64 -Sum).Sum/1MB,1)}
        }
        $results | Export-Csv $report -NoTypeInformation
    } finally {
        if (!$p.HasExited){
            try { [AppWindow]::Quit($p.Id); if(!$p.WaitForExit(15000)){throw 'Benchmark app did not quit'} }
            finally { if(!$p.HasExited){$p.Kill()} }
        }
        Remove-Item Env:URL2SPOUT_PROFILE,Env:URL2SPOUT_FRAME_MODE,Env:URL2SPOUT_BENCHMARK -ErrorAction SilentlyContinue
    }
  }
 }
}
$results | Format-Table
