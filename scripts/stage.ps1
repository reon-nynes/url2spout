param([switch]$Release, [switch]$Verification)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
Push-Location $root
try {
    $lock=Get-Content -Raw native/deps.lock.json | ConvertFrom-Json
    $deps=Join-Path $root 'target/deps'
    New-Item -ItemType Directory -Force $deps | Out-Null
    $archive=Join-Path $deps ($lock.cef+'.tar.bz2')
    if(!(Test-Path (Join-Path $deps ("cef-"+$lock.cefSha1))) -and (!(Test-Path $archive) -or (Get-FileHash $archive -Algorithm SHA1).Hash -ne $lock.cefSha1)){
        $oldArchive=Join-Path $deps 'cef.tar.bz2'
        if((Test-Path $oldArchive) -and (Get-FileHash $oldArchive -Algorithm SHA1).Hash -eq $lock.cefSha1){
            $archive=$oldArchive
        }else{
            curl.exe -fsSL --retry 3 -o $archive ("https://cef-builds.spotifycdn.com/"+$lock.cef.Replace('+','%2B')+".tar.bz2")
            if($LASTEXITCODE){throw 'CEF download failed'}
        }
    }
    $cef=& "$PSScriptRoot/cef-sdk.ps1" $deps $archive $lock.cefSha1
    $version=$lock.webview2
    $sdk=Join-Path $env:USERPROFILE ".nuget/packages/microsoft.web.webview2/$version"
    if(!(Test-Path "$sdk/build/native/include/WebView2.h")){
        $sdk=Join-Path $deps "webview2-$version"
        if(!(Test-Path "$sdk/build/native/include/WebView2.h")){
            $archive=Join-Path $deps "webview2-$version.nupkg"
            curl.exe -fLsS --retry 2 "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$version/microsoft.web.webview2.$version.nupkg" -o $archive
            if($LASTEXITCODE -or (Get-FileHash $archive).Hash -ne $lock.webview2Sha256){throw 'WebView2 SDK download or SHA-256 failed'}
            [IO.Compression.ZipFile]::ExtractToDirectory($archive,$sdk,$true)
        }
    }
    if (!(Test-Path "$deps/spout/.git")) {
        git clone --no-checkout https://github.com/leadedge/Spout2.git "$deps/spout"
        if ($LASTEXITCODE) {throw 'Spout download failed'}
    }
    git -C "$deps/spout" checkout --quiet $lock.spout
    if ($LASTEXITCODE) {throw 'Pinned Spout SDK unavailable'}
    cmake -S native -B target/native -G 'Visual Studio 17 2022' -A x64 "-DCEF_ROOT=$cef" "-DWEBVIEW2_SDK=$sdk" "-DURL2SPOUT_VERIFY=$($Verification.IsPresent)"
    if ($LASTEXITCODE) {throw 'CMake configuration failed'}
    cmake --build target/native --config Release --target portable_hosts --parallel 6
    if ($LASTEXITCODE) {throw 'Native build failed'}
    $cargoArgs=@('rustc','--lib','--locked')
    if ($Verification) {$cargoArgs+=@('--features','verification')}
    $cargoProfile='debug'
    if ($Release) {$cargoArgs+='--release'; $cargoProfile='release'}
    # Statically link the CRT in the UI DLL so a clean Windows machine can load it.
    cargo @cargoArgs -- -C target-feature=+crt-static
    if ($LASTEXITCODE) {throw 'Rust build failed'}
    foreach($engine in 'cef','webview2'){
        $dest=if($Verification){"target/$engine-verification"}else{"dist-$engine"}
        New-Item -Type Directory -Force $dest | Out-Null
        if($Verification){Copy-Item target/native/Release/receiver.exe,target/native/Release/graphics_check.exe $dest}
        $payload=@('url2spout.exe','url2spout_ui.dll','Spout-LICENSE.txt','NotoSansSC-LICENSE.txt','Coolicons-LICENSE.txt','LICENSE','README.md')
        Copy-Item "target/$cargoProfile/url2spout_ui.dll" $dest
        Copy-Item "$deps/spout/LICENSE" "$dest/Spout-LICENSE.txt"
        Copy-Item assets/fonts/OFL.txt "$dest/NotoSansSC-LICENSE.txt"
        Copy-Item assets/coolicons/LICENSE.txt "$dest/Coolicons-LICENSE.txt"
        Copy-Item LICENSE,README.md $dest
        if($engine -eq 'webview2'){
            Copy-Item target/native/Release/url2spout_webview2.exe "$dest/url2spout.exe"
            Copy-Item "$sdk/LICENSE.txt" "$dest/WebView2-SDK-LICENSE.txt"
            Copy-Item "$sdk/NOTICE.txt" "$dest/WebView2-SDK-NOTICE.txt"
            $payload+=@('WebView2-SDK-LICENSE.txt','WebView2-SDK-NOTICE.txt')
        }else{
            Copy-Item "$cef/Release/bootstrap.exe" "$dest/url2spout.exe"
            Copy-Item target/native/Release/url2spout.dll $dest
            Copy-Item "$cef/LICENSE.txt" "$dest/CEF-LICENSE.txt"
            Copy-Item "$cef/CREDITS.html" "$dest/CEF-CREDITS.html"
            $payload+=@('url2spout.dll','CEF-LICENSE.txt','CEF-CREDITS.html')
            # Match the archive to the pinned SDK even when the staging directory is reused.
            robocopy "$cef/Release" $dest /XF *.lib *.exe /MT:8 /R:2 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
            if($LASTEXITCODE -ge 8){throw 'Could not copy CEF binaries'}
            $payload+=@(Get-ChildItem "$cef/Release" -File | Where-Object Extension -NotIn '.lib','.exe' | ForEach-Object Name)
            robocopy "$cef/Resources" $dest /E /MT:8 /R:2 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
            if($LASTEXITCODE -ge 8){throw 'Could not copy CEF resources'}
            $global:LASTEXITCODE=0
            $payload+=@(Get-ChildItem "$cef/Resources" -File -Recurse | ForEach-Object {
                [IO.Path]::GetRelativePath("$cef/Resources",$_.FullName)
            })
        }
        if($Release -and !$Verification){
            $zip="target/url2spout-$engine-windows-x64.zip"
            tar -caf $zip -C $dest @payload
            if($LASTEXITCODE){throw "$engine ZIP creation failed"}
            ./scripts/bundle-portable.ps1 -Archive $zip -Output "target/url2spout-$engine-portable.exe"
        }
    }
} finally { Pop-Location }
