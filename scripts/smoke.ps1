param([ValidateSet('GpuOverlay','PixelOverlay')][string]$Case='GpuOverlay')
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$app=Join-Path $root 'dist/url2spout.exe'
if (!(Test-Path $app)) { throw 'Missing staged sender executable' }
$profile=Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
$name='Url2spoutTest-'+[Guid]::NewGuid().ToString('N').Substring(0,8)
$env:URL2SPOUT_PROFILE=$profile
$env:URL2SPOUT_TEST_FILE=(Resolve-Path (Join-Path $root 'tests/fixtures/overlay.html')).Path
$env:URL2SPOUT_TEST_NAME=$name
$env:URL2SPOUT_FRAME_MODE=$Case
try {
    $process=Start-Process -FilePath $app -WindowStyle Hidden -PassThru
    & (Join-Path $root 'target/native/Release/receiver.exe') $name
    $status=Get-Content (Join-Path $profile "sender-status.txt") -ErrorAction SilentlyContinue
    if ($LASTEXITCODE) { throw "Receiver verification failed ($LASTEXITCODE): $status" }
    $expected=if ($Case -eq "GpuOverlay"){1}else{2}; if ($status -notlike "path=$expected *") { throw "Unexpected delivery: $status" }; Write-Output $status
} finally {
    if ($process -and !$process.HasExited) { [IO.File]::WriteAllText((Join-Path $profile "quit"),""); if (!$process.WaitForExit(4000)) { $process.Kill() } }
    foreach ($key in 'URL2SPOUT_PROFILE','URL2SPOUT_TEST_FILE','URL2SPOUT_TEST_NAME','URL2SPOUT_FRAME_MODE') { Remove-Item "Env:$key" -ErrorAction SilentlyContinue }
}
