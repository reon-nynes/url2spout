param([ValidateSet('CEF','WebView2')][string]$Engine='WebView2',[ValidateRange(3,600)][int]$Seconds=60,[string]$AppDir,[string]$ReportPath)
$ErrorActionPreference='Stop'
$repo=Split-Path (Split-Path $PSScriptRoot)
if(!$ReportPath){$ReportPath="$repo/target/comparison-$Engine.csv"}
if(!$AppDir){$AppDir=if($Engine -eq 'CEF'){Join-Path $repo 'dist'}else{Join-Path $repo 'dist-webview2'}}
$app=Join-Path $AppDir 'url2spout.exe'
$receiver=Join-Path $repo 'target/webview2-native/Release/receiver.exe'
$fixture=(Resolve-Path "$repo/tests/fixtures/overlay.html").Path
$profile=New-Item -ItemType Directory -Path (Join-Path $env:TEMP ('url2spout-measure-'+[guid]::NewGuid().ToString('N')))
$names=@("Measure-$PID-A","Measure-$PID-B")
$sources=@(foreach($i in 0,1){@{id=$i+1;address=$fixture;label=$names[$i];name=$names[$i];css='';canvas=@{width=1920;height=1080;scale=1;fps=30}}})
@{version=1;autostart=$true;tray=$true;energy_saving=$true;sources=$sources;last_running=@(1,2)}|ConvertTo-Json -Depth 6|Set-Content -Encoding utf8NoBOM "$profile/sources.json"
Add-Type -Path "$repo/tests/support/AppWindow.cs"
function Processes($hostId){
    $tree=@(Get-CimInstance Win32_Process -Filter "Name='url2spout.exe' OR Name='msedgewebview2.exe'")
    $ids=@($hostId)
    do{
        $old=$ids.Count
        $ids=@($ids+@($tree|Where-Object {$_.ParentProcessId -in $ids}|ForEach-Object ProcessId)|Sort-Object -Unique)
    }while($ids.Count -gt $old)
    if($ids.Count -lt 4){throw 'Browser subprocesses missing from resource measurements'}
    @(Get-Process -Id $ids -ErrorAction Stop)
}
$priorProfile=$env:URL2SPOUT_PROFILE
$priorMetrics=$env:URL2SPOUT_BENCHMARK
$env:URL2SPOUT_PROFILE=$profile.FullName
$env:URL2SPOUT_BENCHMARK='1'
Write-Output "$Engine profile $profile"
try{
    $appProcess=Start-Process $app -WorkingDirectory $AppDir -PassThru -WindowStyle Hidden
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        $window=[AppWindow]::Find($appProcess.Id)
        $samples=if(Test-Path "$profile/metrics.tsv"){Get-Content "$profile/metrics.tsv" -Tail 2}
        $ready=$samples -and @($samples).Count -eq 2 -and [long]($samples[0].Split([char]9)[2]) -gt 20 -and [long]($samples[1].Split([char]9)[2]) -gt 20
        if(!$ready){Start-Sleep -Milliseconds 200}
    }while((!$ready -or !$window) -and !$appProcess.HasExited -and $watch.Elapsed.TotalSeconds -lt 45)
    if(!$ready -or !$window){throw "Two senders did not start. See $profile"}
    $tray=[AppWindow]::FindTray($appProcess.Id)
    if(!$tray){throw 'Tray not created'}
    $rows=@()
    foreach($phase in 'visible','tray'){
        if($phase -eq 'visible'){
            $null=[AppWindow]::ShowWindowAsync($window,4)
        }else{
            $null=[AppWindow]::PostMessage($window,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
        }
        Start-Sleep -Seconds 2
        if([AppWindow]::IsWindowVisible($window) -ne ($phase -eq 'visible')){throw "Wrong actual window state for $phase"}
        foreach($name in $names){
            & $receiver $name
            if($LASTEXITCODE){throw "$phase alpha / motion failed on $name"}
        }
        $before=@(Processes $appProcess.Id)
        $cpu0=($before|Measure-Object CPU -Sum).Sum
        $interval=[Diagnostics.Stopwatch]::StartNew()
        $probes=@(foreach($i in 0,1){
            Start-Process $receiver -ArgumentList $names[$i],$Seconds -PassThru -WindowStyle Hidden -RedirectStandardOutput "$profile/$phase-$i.json"
        })
        foreach($probe in $probes){$probe.WaitForExit();if($probe.ExitCode){throw "Receiver failed ($($probe.ExitCode))"}}
        $after=@(Get-Process -Id $before.Id -ErrorAction Stop)
        $elapsed=$interval.Elapsed.TotalSeconds
        $current=@(Processes $appProcess.Id)
        if((Compare-Object $before.Id $current.Id)){throw 'Process tree changed during timed run'}
        $cores=[math]::Round((($after|Measure-Object CPU -Sum).Sum-$cpu0)/$elapsed,3)
        $mem=[math]::Round(($after|Measure-Object WorkingSet64 -Sum).Sum/1MB,1)
        foreach($i in 0,1){
            $o=Get-Content -Raw "$profile/$phase-$i.json"|ConvertFrom-Json
            if($o.width -ne 1920 -or $o.height -ne 1080 -or $o.name -ne $names[$i]){throw 'Unexpected sender identity or dimensions'}
            $rows += [pscustomobject]@{engine=$Engine;window=$phase;source=$i+1;seconds=$Seconds;distinct=$o.received;receiver_fps=[math]::Round($o.received/$Seconds,2);cpu_cores=$cores;working_set_mib=$mem;processes=$after.Count}
        }
        $rows|Export-Csv -NoTypeInformation $ReportPath
        Write-Output ($rows|Where-Object window -eq $phase|Format-Table|Out-String)
    }
    $tray=[AppWindow]::FindTray($appProcess.Id)
    if(![AppWindow]::PostMessage($tray,0x111,[IntPtr]1001,[IntPtr]::Zero)){throw 'Tray restore command was not delivered'}
    $restore=[Diagnostics.Stopwatch]::StartNew()
    while(![AppWindow]::IsWindowVisible($window) -and $restore.Elapsed.TotalSeconds -lt 12){Start-Sleep -Milliseconds 120}
    if(![AppWindow]::IsWindowVisible($window)){throw 'Restore from tray failed'}
    $null=[AppWindow]::PostMessage($tray,0x111,[IntPtr]1002,[IntPtr]::Zero)
    if(!$appProcess.WaitForExit(12000) -or $appProcess.ExitCode){throw 'Normal shutdown failed'}
} finally {
    if($appProcess -and !$appProcess.HasExited){$appProcess.Kill()}
    $env:URL2SPOUT_PROFILE=$priorProfile
    $env:URL2SPOUT_BENCHMARK=$priorMetrics
}
