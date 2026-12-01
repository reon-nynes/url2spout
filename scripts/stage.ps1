param([switch]$Release)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
Push-Location $root
try {
    $lock=Get-Content -Raw native/deps.lock.json | ConvertFrom-Json
    $deps=Join-Path $root 'target/deps'
    $cef=Join-Path $deps 'cef'
    New-Item -Type Directory -Force $cef | Out-Null
    if (!(Test-Path "$cef/include/cef_version.h") -or !((Get-Content "$cef/include/cef_version.h" -Raw).Contains(($lock.cef -replace '^cef_binary_|_windows64_minimal$','')))) {
        $archive=Join-Path $deps ($lock.cef+'.tar.bz2')
        curl.exe -fsSL --retry 3 -o $archive ("https://cef-builds.spotifycdn.com/"+$lock.cef.Replace('+','%2B')+".tar.bz2")
        if ($LASTEXITCODE -or (Get-FileHash $archive -Algorithm SHA1).Hash -ne $lock.sha1) {throw 'CEF download or digest check failed'}
        tar -xf $archive --strip-components=1 -C $cef
        if ($LASTEXITCODE) {throw 'CEF extraction failed'}
    }
    if (!(Test-Path "$deps/spout/.git")) {
        git clone --no-checkout https://github.com/leadedge/Spout2.git "$deps/spout"
        if ($LASTEXITCODE) {throw 'Spout download failed'}
    }
    git -C "$deps/spout" checkout --quiet $lock.spout
    if ($LASTEXITCODE) {throw 'Pinned Spout SDK unavailable'}
    cmake -S native -B target/native -G 'Visual Studio 17 2022' -A x64
    if ($LASTEXITCODE) {throw 'CMake configuration failed'}
    cmake --build target/native --config Release --target url2spout receiver --parallel 6
    if ($LASTEXITCODE) {throw 'Native build failed'}
    $cargoArgs=@('build','--locked')
    $profile='debug'
    if ($Release) {$cargoArgs+='--release'; $profile='release'}
    cargo @cargoArgs
    if ($LASTEXITCODE) {throw 'Rust build failed'}
    New-Item -Type Directory -Force dist | Out-Null
    foreach ($item in Get-ChildItem "$cef/Release" -File | Where-Object { $_.Extension -notin '.lib','.exe' }) { Copy-Item $item.FullName dist }
    Copy-Item "$cef/Resources/*" dist -Recurse -Force
    Copy-Item "$cef/Release/bootstrap.exe" dist/url2spout.exe
    Copy-Item target/native/Release/url2spout.dll, "target/$profile/url2spout_ui.dll" dist
    Copy-Item "$cef/LICENSE.txt" dist/CEF-LICENSE.txt
    Copy-Item "$cef/CREDITS.html" dist/CEF-CREDITS.html
    Copy-Item "$deps/spout/LICENSE" dist/Spout-LICENSE.txt
    if ($Release) {
        tar -caf target/url2spout-windows-x64.zip -C dist .
        if ($LASTEXITCODE) {throw 'ZIP creation failed'}
    }
} finally { Pop-Location }
