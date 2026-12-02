param([string]$AppDir=(Join-Path (Split-Path $PSScriptRoot) 'dist-webview2'),[switch]$Tray)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$receiver=if($env:URL2SPOUT_TEST_RECEIVER){$env:URL2SPOUT_TEST_RECEIVER}else{Join-Path $root 'target/native/Release/receiver.exe'}
$app=Join-Path $AppDir 'url2spout.exe'
$testProfile=Join-Path $env:TEMP ('url2spout-background-'+[guid]::NewGuid().ToString('N'))
New-Item -Type Directory $testProfile | Out-Null
$fixture=(Resolve-Path "$root/tests/fixtures/overlay.html").Path
$names=@("Output-$PID-A","Output-$PID-B")
$sources=@(foreach ($i in 1,2) { @{id=$i;label=$names[$i-1];name=$names[$i-1];address=$fixture;css='';canvas=@{width=1920;height=1080;fps=24;scale=1}} })
@{version=1;sources=$sources;autostart=$true;last_running=@(1,2);energy_saving=$false;tray=$Tray.IsPresent} | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM "$testProfile/sources.json"
Add-Type -Path "$root/tests/support/AppWindow.cs"
$env:URL2SPOUT_PROFILE=$testProfile
$p=Start-Process $app -PassThru -WindowStyle Hidden
try{
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{Start-Sleep -Milliseconds 200;$window=[AppWindow]::Find($p.Id)}while($window -eq [IntPtr]::Zero -and !$p.HasExited -and $watch.Elapsed.TotalSeconds -lt 90)
    if($window -eq [IntPtr]::Zero){throw 'Desktop window did not open'}
    & $receiver $names[0]
    if($LASTEXITCODE){throw 'First source unavailable'}
    $null=[AppWindow]::ShowWindowAsync($window,6)
    Start-Sleep -Milliseconds 500
    if(![AppWindow]::IsIconic($window)){throw 'The app did not minimize'}
    & $receiver $names[1]
    if($LASTEXITCODE){throw 'Second source stopped when minimized'}
    $null=[AppWindow]::ShowWindowAsync($window,9)
    & $receiver $names[0]
    if($LASTEXITCODE){throw 'Could not reconnect to restored app'}
    # A second app instance with an independent Chromium profile requests the same names.
    $secondProfile=Join-Path $testProfile 'second-instance'
    New-Item -Type Directory -Force $secondProfile | Out-Null
    Copy-Item "$testProfile/sources.json" "$secondProfile/sources.json"
    $env:URL2SPOUT_PROFILE=$secondProfile
    $other=Start-Process $app -PassThru -WindowStyle Hidden
    $env:URL2SPOUT_PROFILE=$testProfile
    try {
        & $receiver ($names[0]+'_1')
        if($LASTEXITCODE){throw 'External sender name collision was not resolved'}
    } finally {
        $secondWindow=[AppWindow]::Find($other.Id)
        if($Tray){
            $secondTrayWindow=[AppWindow]::FindTray($other.Id)
            $null=[AppWindow]::PostMessage($secondTrayWindow,0x111,[IntPtr]1002,[IntPtr]::Zero)
        }else{$null=[AppWindow]::PostMessage($secondWindow,0x10,[IntPtr]::Zero,[IntPtr]::Zero)}
        if (!$other.WaitForExit(15000)){$other.Kill();throw 'Second app did not exit'}
    }
    $tree=@(Get-CimInstance Win32_Process -Filter "Name='url2spout.exe' OR Name='msedgewebview2.exe'")
    $parents=@($p.Id)+@($tree | Where-Object ParentProcessId -eq $p.Id | ForEach-Object ProcessId)
    $renders=@($tree | Where-Object {$_.ParentProcessId -in $parents -and $_.CommandLine -match '--type=renderer'})
    if(!$renders.Count){throw 'Missing Chromium renderer'}
    foreach($child in $renders){
        $level=[AppWindow]::Integrity($child.ProcessId)
        if($level -gt 4096){throw "Renderer integrity level $level is above Low"}
        Write-Output "Renderer integrity RID $level"
    }
    $null=[AppWindow]::PostMessage($window,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    if($Tray) {
        Start-Sleep -Milliseconds 450
        if($p.HasExited -or [AppWindow]::IsWindowVisible($window)){throw 'Window did not close to tray'}
        & $receiver $names[0]
        if($LASTEXITCODE){throw 'Publishing stopped while in tray'}
        $trayWindow=[AppWindow]::FindTray($p.Id)
        if($trayWindow -eq [IntPtr]::Zero){throw 'Missing Windows tray menu'}
        # IDs of Open and Quit in the pinned Windows muda menu.
        $null=[AppWindow]::PostMessage($trayWindow,0x111,[IntPtr]1001,[IntPtr]::Zero)
        $timer=[Diagnostics.Stopwatch]::StartNew()
        while(![AppWindow]::IsWindowVisible($window) -and $timer.Elapsed.TotalSeconds -lt 8){Start-Sleep -Milliseconds 80}
        if(![AppWindow]::IsWindowVisible($window)){throw 'Tray Open did not restore the app'}
        $null=[AppWindow]::PostMessage($trayWindow,0x111,[IntPtr]1002,[IntPtr]::Zero)
    }
    if(!$p.WaitForExit(15000) -or $p.ExitCode -ne 0){throw 'Normal application quit failed'}
    $saved=Get-Content -Raw "$testProfile/sources.json" | ConvertFrom-Json
    if(@($saved.last_running).Count -ne 2){throw 'Clean exit lost active source IDs'}
    foreach($name in $names){& $receiver $name 'absent'; if($LASTEXITCODE){throw 'Sender remained registered after quit'}}
    $saved.autostart=$false;$saved.tray=$false
    $saved | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM "$testProfile/sources.json"
    $p=Start-Process $app -PassThru -WindowStyle Hidden
    $watch.Restart()
    do{Start-Sleep -Milliseconds 200;$window=[AppWindow]::Find($p.Id)}while($window -eq [IntPtr]::Zero -and !$p.HasExited -and $watch.Elapsed.TotalSeconds -lt 60)
    if($window -eq [IntPtr]::Zero){throw 'Could not check startup preferences'}
    foreach($name in $names){& $receiver $name 'absent'; if($LASTEXITCODE){throw 'Unexpected sender with autostart disabled'}}
    $null=[AppWindow]::PostMessage($window,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    if(!$p.WaitForExit(15000)){throw 'Restarted app did not quit'}
    Write-Output "PASS two sources, external name collision, minimize/restore, reconnect, sandbox, autostart and clean quit (tray=$Tray)"
}finally{
    if(!$p.HasExited){$p.Kill()}
    Remove-Item Env:URL2SPOUT_PROFILE -ErrorAction SilentlyContinue
}
