param([ValidateSet('GpuOverlay','PixelOverlay','Fallback','Lifecycle','Profile')][string]$Case='GpuOverlay',[string]$AppDir=(Join-Path (Split-Path $PSScriptRoot) 'target/verification-app'))
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$app=Join-Path $AppDir 'url2spout.exe'
$probe=Join-Path $root 'target/native/Release/receiver.exe'
if (!(Test-Path $app)) { throw 'Build the verification client with ./scripts/stage.ps1 -Release -Verification' }
$testRoot=if($env:URL2SPOUT_TEST_ROOT){$env:URL2SPOUT_TEST_ROOT}else{Join-Path $root 'target/smoke'}
$profile=Join-Path $testRoot ([Guid]::NewGuid().ToString('N'))
New-Item -Type Directory -Force $profile | Out-Null
$name='Url2spoutTest-'+[Guid]::NewGuid().ToString('N').Substring(0,8)
$env:URL2SPOUT_PROFILE=$profile
$env:URL2SPOUT_TEST_FILE=(Resolve-Path (Join-Path $root 'tests/fixtures/overlay.html')).Path
$env:URL2SPOUT_TEST_NAME=$name
$env:URL2SPOUT_FRAME_MODE=$Case
$server=$null
function Run-Checks([string]$mode) {
    $env:URL2SPOUT_CASE=$mode
    $opts=@{FilePath=$app;WindowStyle='Hidden';PassThru=$true}
    if($mode -eq 'Fallback'){$opts.ArgumentList='--disable-gpu'}
    $p=Start-Process @opts
    try {
        $watch=[Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path "$profile/ready") -and !$p.HasExited -and $watch.Elapsed.TotalSeconds -lt 120){
            if((Test-Path "$profile/check-green") -and !(Test-Path "$profile/green-ok")){
                & $probe $name 'green'
                if($LASTEXITCODE){throw 'Receiver missed the resumed green frame'}
                [IO.File]::WriteAllText("$profile/green-ok","")
            }
            Start-Sleep -Milliseconds 75
        }
        if (Test-Path "$profile/failure") {throw (Get-Content "$profile/failure" -Raw)}
        if (!(Test-Path "$profile/ready")){throw "Sender did not become ready (exit $($p.ExitCode))"}
        & $probe $name
        if ($LASTEXITCODE) {throw "Receiver check failed, profile at $profile"}
        $status=Get-Content "$profile/sender-status.txt"
        $expected=if($mode -in 'PixelOverlay','Fallback'){2}else{1}
        if($status -notlike "path=$expected *"){throw "Unexpected delivery: $status"}
        Write-Output "$mode | $status"
    } finally {
        [IO.File]::WriteAllText("$profile/quit","")
        if (!$p.WaitForExit(15000)) { $p.Kill();Write-Warning 'Stopped test host after shutdown timeout' }
    }
    if ($p.ExitCode -ne 0){throw "App exited $($p.ExitCode)"}
}
try {
    if($Case -in 'Lifecycle','Profile'){
        $server=Start-Process python -ArgumentList ('"'+(Join-Path $root 'tests/support/server.py')+'"'),('"'+$profile+'"') -WindowStyle Hidden -PassThru
        $watch=[Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path "$profile/origin") -and !$server.HasExited -and $watch.Elapsed.TotalSeconds -lt 10){Start-Sleep -Milliseconds 100}
        $env:URL2SPOUT_ORIGIN=(Get-Content "$profile/origin" -Raw).Trim()
    }
    Run-Checks $Case
    if($Case -eq 'Profile'){
        Remove-Item -LiteralPath "$profile/ready","$profile/quit"
        Run-Checks 'PersistedProfile'
    }
} finally {
    if ($server -and !$server.HasExited) {$server.Kill()}
    foreach ($key in 'URL2SPOUT_PROFILE','URL2SPOUT_TEST_FILE','URL2SPOUT_TEST_NAME','URL2SPOUT_FRAME_MODE','URL2SPOUT_CASE','URL2SPOUT_ORIGIN') {
        Remove-Item "Env:$key" -ErrorAction SilentlyContinue
    }
}
