param([switch]$Release, [switch]$Verification)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
Push-Location $root
try {
    $lock=Get-Content -Raw native/deps.lock.json | ConvertFrom-Json
    $deps=Join-Path $root 'target/deps'
    New-Item -ItemType Directory -Force $deps | Out-Null
    $version=$lock.webview2
    $sdk=Join-Path $env:USERPROFILE ".nuget/packages/microsoft.web.webview2/$version"
    if(!(Test-Path "$sdk/build/native/include/WebView2.h")){
        $sdk=Join-Path $deps "webview2-$version"
        if(!(Test-Path "$sdk/build/native/include/WebView2.h")){
            $archive=Join-Path $deps "webview2-$version.nupkg"
            curl.exe -fLsS --retry 2 "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$version/microsoft.web.webview2.$version.nupkg" -o $archive
            if($LASTEXITCODE -or (Get-FileHash $archive).Hash -ne $lock.sha256){throw 'WebView2 SDK download or SHA-256 failed'}
            [IO.Compression.ZipFile]::ExtractToDirectory($archive,$sdk,$true)
        }
    }
    if (!(Test-Path "$deps/spout/.git")) {
        git clone --no-checkout https://github.com/leadedge/Spout2.git "$deps/spout"
        if ($LASTEXITCODE) {throw 'Spout download failed'}
    }
    git -C "$deps/spout" checkout --quiet $lock.spout
    if ($LASTEXITCODE) {throw 'Pinned Spout SDK unavailable'}
    cmake -S native -B target/webview2-native -G 'Visual Studio 17 2022' -A x64 "-DWEBVIEW2_SDK=$sdk" "-DURL2SPOUT_VERIFY=$($Verification.IsPresent)"
    if ($LASTEXITCODE) {throw 'CMake configuration failed'}
    $targets=@('url2spout')
    if($Verification){$targets+='receiver'}
    cmake --build target/webview2-native --config Release --target @targets --parallel 6
    if ($LASTEXITCODE) {throw 'Native build failed'}
    $cargoArgs=@('rustc','--lib','--locked')
    if ($Verification) {$cargoArgs+=@('--features','verification')}
    $dest=if($Verification){'target/webview2-verification'}else{'dist-webview2'}
    $cargoProfile='debug'
    if ($Release) {$cargoArgs+='--release'; $cargoProfile='release'}
    # Statically link the CRT in the UI DLL so a clean Windows machine can load it.
    cargo @cargoArgs -- -C target-feature=+crt-static
    if ($LASTEXITCODE) {throw 'Rust build failed'}
    New-Item -Type Directory -Force $dest | Out-Null
    Copy-Item target/webview2-native/Release/url2spout.exe,"target/$cargoProfile/url2spout_ui.dll" $dest
    Copy-Item "$sdk/LICENSE.txt" "$dest/WebView2-SDK-LICENSE.txt"
    Copy-Item "$sdk/NOTICE.txt" "$dest/WebView2-SDK-NOTICE.txt"
    Copy-Item "$deps/spout/LICENSE" "$dest/Spout-LICENSE.txt"
    Copy-Item assets/fonts/OFL.txt "$dest/NotoSansSC-LICENSE.txt"
    Copy-Item README.md "$dest/README.md"
    if ($Release -and !$Verification) {
        tar -caf target/url2spout-webview2-windows-x64.zip -C $dest url2spout.exe url2spout_ui.dll README.md WebView2-SDK-LICENSE.txt WebView2-SDK-NOTICE.txt Spout-LICENSE.txt NotoSansSC-LICENSE.txt
        if ($LASTEXITCODE) {throw 'ZIP creation failed'}
        ./scripts/bundle-portable.ps1 -Archive target/url2spout-webview2-windows-x64.zip -Output target/url2spout-webview2-portable.exe
    }
} finally { Pop-Location }
