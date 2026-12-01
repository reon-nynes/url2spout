param([switch]$Package)
$ErrorActionPreference='Stop'
$repo=Split-Path (Split-Path $PSScriptRoot)
$version='1.0.4078.44'
$sdk=Join-Path $env:USERPROFILE ".nuget/packages/microsoft.web.webview2/$version"
if(!(Test-Path "$sdk/build/native/include/WebView2.h")){
    $sdk=Join-Path $repo "target/deps/webview2-$version"
    if(!(Test-Path "$sdk/build/native/include/WebView2.h")){
        $archive=Join-Path $repo "target/webview2-sdk-$version.nupkg"
        curl.exe -fLsS --retry 2 "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$version/microsoft.web.webview2.$version.nupkg" -o $archive
        if($LASTEXITCODE -or (Get-FileHash -LiteralPath $archive).Hash -ne 'DC4D1D9168DF26B830398303E50210B6E1729F6CE5A7AC69D2C766852F489962'){throw 'WebView2 SDK download or SHA-256 failed'}
        [IO.Compression.ZipFile]::ExtractToDirectory($archive,$sdk,$true)
    }
}
$ui=Join-Path $repo 'dist/url2spout_ui.dll'
if(!(Test-Path $ui)){throw 'Build the normal release with scripts/stage.ps1 -Release first.'}
$build=Join-Path $repo 'target/edge-build'
cmake -S $PSScriptRoot -B $build -G 'Visual Studio 17 2022' -A x64 "-DWEBVIEW2_SDK=$sdk"
if($LASTEXITCODE){throw 'CMake configuration failed'}
cmake --build $build --config Release --target edge-probe --parallel 6
if($LASTEXITCODE){throw 'Probe build failed'}
$output=New-Item -ItemType Directory -Force "$repo/target/webview2-app"
Copy-Item "$build/Release/edge-probe.exe" "$output/url2spout.exe"
Copy-Item $ui,"$repo/dist/Spout-LICENSE.txt","$repo/dist/NotoSansSC-LICENSE.txt" $output
Copy-Item "$sdk/LICENSE.txt" "$output/WebView2-SDK-LICENSE.txt"
Copy-Item "$sdk/NOTICE.txt" "$output/WebView2-SDK-NOTICE.txt"
Copy-Item "$PSScriptRoot/README.md" "$output/README.md"
if($Package){
    $zip=Join-Path $repo 'target/url2spout-webview2-experiment.zip'
    tar -caf $zip -C $output .
    if($LASTEXITCODE){throw 'Probe ZIP creation failed'}
    & "$repo/scripts/bundle-portable.ps1" -Archive $zip -Output "$repo/target/url2spout-webview2-experiment.exe"
}
