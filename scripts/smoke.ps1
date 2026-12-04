param([ValidateSet('GpuOverlay','PixelOverlay','Fallback','DeviceRecovery','Lifecycle','Profile','LiveResize','ResizeWatchdog','AdjacentSnapshot','DualOutput','FrozenRecoveryUnavailable')][string]$Case='GpuOverlay',[switch]$FenceDeviceLoss,[ValidateSet('GpuOverlay','PixelOverlay')][Alias('LiveFrameMode')][string]$FrameMode='GpuOverlay',[string]$AppDir=(Join-Path (Split-Path $PSScriptRoot) 'target/webview2-verification'))
$ErrorActionPreference='Stop'
if ($Case -eq 'DualOutput' -and !$PSBoundParameters.ContainsKey('FrameMode')) {
    & (Join-Path $AppDir 'graphics_check.exe')
    if ($LASTEXITCODE) { throw 'Unexpected hidden publication GPU work' }
    foreach ($delivery in 'GpuOverlay','PixelOverlay') {
        & $PSCommandPath -Case DualOutput -FrameMode $delivery -AppDir $AppDir
    }
    return
}
$root=Split-Path $PSScriptRoot
$app=Join-Path $AppDir 'url2spout.exe'
$probe=if($env:URL2SPOUT_TEST_RECEIVER){$env:URL2SPOUT_TEST_RECEIVER}else{Join-Path $root 'target/native/Release/receiver.exe'}
if (!(Test-Path $app)) { throw 'Build the verification client with ./scripts/stage.ps1 -Release -Verification' }
$testRoot=if($env:URL2SPOUT_TEST_ROOT){$env:URL2SPOUT_TEST_ROOT}else{Join-Path $root 'target/smoke'}
$testProfile=Join-Path $testRoot ([Guid]::NewGuid().ToString('N'))
New-Item -Type Directory -Force $testProfile | Out-Null
$name='Url2spoutTest-'+[Guid]::NewGuid().ToString('N').Substring(0,8)
$env:URL2SPOUT_PROFILE=$testProfile
$env:URL2SPOUT_TEST_FILE=(Resolve-Path (Join-Path $root 'tests/fixtures/overlay.html')).Path
$env:URL2SPOUT_TEST_NAME=$name
$env:URL2SPOUT_FRAME_MODE=if($Case -in 'LiveResize','Lifecycle','DualOutput'){$FrameMode}else{$Case}
$isCef=Test-Path (Join-Path $AppDir 'libcef.dll')
# CEF flushes its profile after releasing the last sender.
$shutdownMs=if($isCef){60000}else{15000}
if($isCef -and $Case -in 'DeviceRecovery','FrozenRecoveryUnavailable'){throw 'DeviceRecovery exercises the WebView2 device-removal handler.'}
if($Case -eq 'DualOutput' -and !$isCef){$env:URL2SPOUT_TEST_DUAL_RECOVERY='1'}
if($Case -eq 'DualOutput'){$env:URL2SPOUT_TEST_FILE=(Resolve-Path (Join-Path $root 'tests/fixtures/dual-static.html')).Path}
if($Case -eq 'LiveResize'){$env:URL2SPOUT_TEST_FILE=(Resolve-Path (Join-Path $root 'tests/fixtures/responsive.html')).Path}
if($Case -eq 'AdjacentSnapshot'){
    if($isCef){throw 'AdjacentSnapshot verifies WebView2 CapturePreview paint settlement.'}
    $env:URL2SPOUT_FRAME_MODE='PixelOverlay'
    $env:URL2SPOUT_TEST_FENCE_DELAY='1'
    if($FenceDeviceLoss){$env:URL2SPOUT_TEST_FENCE_DEVICE_LOSS='1'}
    $env:URL2SPOUT_TEST_FILE=(Resolve-Path (Join-Path $root 'tests/fixtures/adjacent-static.html')).Path
}
$server=$null
function Run-Checks([string]$mode) {
    $env:URL2SPOUT_CASE=$mode
    $opts=@{FilePath=$app;WindowStyle='Hidden';PassThru=$true}
    if($mode -eq 'LiveResize' -and !$isCef -and $FrameMode -eq 'PixelOverlay'){$env:URL2SPOUT_TEST_STALE_PNG=1}
    if($mode -eq 'ResizeWatchdog'){if(!$isCef){throw 'ResizeWatchdog requires CEF'};$env:URL2SPOUT_TEST_NO_CEF_PAINT=1}
    if($mode -eq 'Fallback'){
        if($isCef){$opts.ArgumentList='--disable-gpu'}else{$env:URL2SPOUT_TEST_CAPTURE_UNAVAILABLE=1}
    }
    if($mode -eq 'DeviceRecovery'){$env:URL2SPOUT_TEST_DEVICE_LOSS=1}
    $p=Start-Process @opts
    try {
        $watch=[Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path "$testProfile/ready") -and !$p.HasExited -and $watch.Elapsed.TotalSeconds -lt 120){
            foreach($phase in 'square','static','frozen','resumed','gesture','frozen-recovery'){
                if((Test-Path "$testProfile/dual-$phase") -and !(Test-Path "$testProfile/dual-$phase-ok")){
                    & $probe $name "dual-$phase"
                    if($LASTEXITCODE){throw "DualOutput receiver failed in $phase ($LASTEXITCODE), profile $testProfile"}
                    [IO.File]::WriteAllText("$testProfile/dual-$phase-ok","")
                }
            }
            if((Test-Path "$testProfile/watch-live") -and !(Test-Path "$testProfile/live-complete")){
                & $probe $name 'live'
                if($LASTEXITCODE){throw "Live receiver assertion $LASTEXITCODE, profile at $testProfile"}
            }
            if((Test-Path "$testProfile/watch-navigation") -and !(Test-Path "$testProfile/nav-resumed")){
                $suffix=[IO.File]::ReadAllText("$testProfile/watch-navigation")
                & $probe $suffix 'navigation'
                if($LASTEXITCODE){throw "Fixed receiver lost navigation on $suffix"}
            }
            if((Test-Path "$testProfile/check-green") -and !(Test-Path "$testProfile/green-ok")){
                & $probe $name 'green'
                if($LASTEXITCODE){throw 'Receiver missed the resumed green frame'}
                [IO.File]::WriteAllText("$testProfile/green-ok","")
            }
            if((Test-Path "$testProfile/check-size") -and !(Test-Path "$testProfile/size-ok")){
                & $probe $name 'resized'
                if($LASTEXITCODE){throw 'Receiver missed 721 x 1279 blue output'}
                [IO.File]::WriteAllText("$testProfile/size-ok","")
            }
            Start-Sleep -Milliseconds 75
        }
        if (Test-Path "$testProfile/failure") {throw (Get-Content "$testProfile/failure" -Raw)}
        if (!(Test-Path "$testProfile/ready")){throw "Sender did not become ready (exit $($p.ExitCode))"}
        if($mode -eq 'LiveResize'){
            if($env:URL2SPOUT_TEST_STALE_PNG -and !(Test-Path "$testProfile/discarded-wide-png")){throw 'Fallback did not reject the injected stale PNG'}
            if(!(Test-Path "$testProfile/live-complete")){throw 'Missing provisional resize verification'}
        }elseif($mode -notin 'AdjacentSnapshot','DualOutput'){ & $probe $name }
        if ($LASTEXITCODE) {throw "Receiver check failed, profile at $testProfile"}
        $statusFile=Join-Path $testProfile 'sender-status.txt'
        $deadline=(Get-Date).AddSeconds(5)
        do {
            $status=if(Test-Path $statusFile){Get-Content -Raw -LiteralPath $statusFile}
            if($status){break}
            Start-Sleep -Milliseconds 50
        } while((Get-Date) -lt $deadline -and !$p.HasExited)
        if(!$status){throw "$mode returned no sender status"}
        $expected=if($mode -in 'PixelOverlay','Fallback','ResizeWatchdog','AdjacentSnapshot' -or ($mode -in 'LiveResize','Lifecycle','DualOutput' -and $FrameMode -eq 'PixelOverlay')){2}else{1}
        if($status -notlike "path=$expected *"){throw "Unexpected delivery: $status"}
        Write-Output "$mode | $status"
    } finally {
        [IO.File]::WriteAllText("$testProfile/quit","")
        if (!$p.WaitForExit($shutdownMs)) { $p.Kill();Write-Warning 'Stopped test host after shutdown timeout' }
    }
    if ($p.ExitCode -ne 0){throw "App exited $($p.ExitCode)"}
}
try {
    if($Case -in 'Lifecycle','Profile','LiveResize'){
        $server=Start-Process python -ArgumentList ('"'+(Join-Path $root 'tests/support/server.py')+'"'),('"'+$testProfile+'"') -WindowStyle Hidden -PassThru
        $watch=[Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path "$testProfile/origin") -and !$server.HasExited -and $watch.Elapsed.TotalSeconds -lt 10){Start-Sleep -Milliseconds 100}
        $env:URL2SPOUT_ORIGIN=(Get-Content "$testProfile/origin" -Raw).Trim()
    }
    Run-Checks $Case
    if($Case -eq 'Profile'){
        Remove-Item -LiteralPath "$testProfile/ready","$testProfile/quit"
        Run-Checks 'PersistedProfile'
    }
} finally {
    if ($server -and !$server.HasExited) {$server.Kill()}
    foreach ($key in 'URL2SPOUT_PROFILE','URL2SPOUT_TEST_FILE','URL2SPOUT_TEST_NAME','URL2SPOUT_FRAME_MODE','URL2SPOUT_CASE','URL2SPOUT_ORIGIN','URL2SPOUT_TEST_CAPTURE_UNAVAILABLE','URL2SPOUT_TEST_DEVICE_LOSS','URL2SPOUT_TEST_NO_CEF_PAINT','URL2SPOUT_TEST_STALE_PNG','URL2SPOUT_TEST_FENCE_DELAY','URL2SPOUT_TEST_FENCE_DEVICE_LOSS','URL2SPOUT_TEST_DUAL_RECOVERY') {
        Remove-Item "Env:$key" -ErrorAction SilentlyContinue
    }
}
