param(
    [ValidateSet('WebView2','CEF')][string]$Edition='WebView2',
    [ValidateSet('GpuOverlay','PixelOverlay','Fallback')][string]$FrameMode='GpuOverlay',
    [ValidateSet('1','1.25')][string]$PageScale='1',
    [switch]$BreakpointOnly,
    [switch]$ExpectReleaseOnly,
    [ValidateRange(1,10)][int]$HoldSeconds=1,
    [switch]$InjectPreviewDelay,
    [switch]$StaticFixture,
    [switch]$DropCefPaint,
    [string]$AppDir=(Join-Path (Split-Path $PSScriptRoot) ("dist-"+$Edition.ToLowerInvariant()))
)
$ErrorActionPreference='Stop'
if($FrameMode -eq 'Fallback' -and $Edition -ne 'CEF'){throw 'Visible automatic fallback uses the CEF --disable-gpu switch'}
$previous=@{}
try {
    foreach($key in 'URL2SPOUT_TEST_APP','URL2SPOUT_FRAME_MODE','URL2SPOUT_TEST_PAGE_SCALE','URL2SPOUT_BREAKPOINT_ONLY','URL2SPOUT_EXPECT_RELEASE_ONLY','URL2SPOUT_HOLD_SECONDS','URL2SPOUT_STATIC_FIXTURE','URL2SPOUT_TEST_DROP_CEF_RESIZED_PAINT','URL2SPOUT_TEST_PREVIEW_DELAY'){
        $previous[$key]=[Environment]::GetEnvironmentVariable($key)
    }
    $env:URL2SPOUT_TEST_APP=(Resolve-Path (Join-Path $AppDir 'url2spout.exe')).Path
    $env:URL2SPOUT_FRAME_MODE=$FrameMode
    $env:URL2SPOUT_TEST_PAGE_SCALE=$PageScale
    $env:URL2SPOUT_BREAKPOINT_ONLY=if($BreakpointOnly){'1'}else{'0'}
    $env:URL2SPOUT_HOLD_SECONDS=$HoldSeconds
    if($DropCefPaint){$env:URL2SPOUT_TEST_DROP_CEF_RESIZED_PAINT='1'}
    if($StaticFixture){$env:URL2SPOUT_STATIC_FIXTURE='1'}
    if ($ExpectReleaseOnly) { $env:URL2SPOUT_EXPECT_RELEASE_ONLY='1' }
    $env:URL2SPOUT_TEST_PREVIEW_DELAY=if($InjectPreviewDelay){'1'}else{$null}
    python "$PSScriptRoot/test_live_resize.py" ($Edition.ToLowerInvariant())
    if($LASTEXITCODE){throw "$Edition visible-window test failed ($LASTEXITCODE)"}
} finally {
    foreach($key in $previous.Keys){[Environment]::SetEnvironmentVariable($key,$previous[$key])}
}
