param([switch]$Release, [switch]$Verification)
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
    $targets=@('url2spout')
    if($Verification){$targets+='receiver'}
    cmake --build target/native --config Release --target @targets --parallel 6
    if ($LASTEXITCODE) {throw 'Native build failed'}
    $cargoArgs=@('rustc','--lib','--locked')
    if ($Verification) {$cargoArgs+=@('--features','verification')}
    $dest=if($Verification){'target/verification-app'}else{'dist'}
    $cargoProfile='debug'
    if ($Release) {$cargoArgs+='--release'; $cargoProfile='release'}
    # Statically link the CRT in the UI DLL so a clean Windows machine can load it.
    cargo @cargoArgs -- -C target-feature=+crt-static
    if ($LASTEXITCODE) {throw 'Rust build failed'}
    New-Item -Type Directory -Force $dest | Out-Null
    # Robocopy skips identical files and preserves the resource directory tree.
    robocopy "$cef/Release" $dest /XF *.lib *.exe /R:2 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) {throw 'Could not copy Chromium binaries'}
    robocopy "$cef/Resources" $dest /E /R:2 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) {throw 'Could not copy Chromium resources'}
    $global:LASTEXITCODE=0
    Copy-Item "$cef/Release/bootstrap.exe" "$dest/url2spout.exe"
    Copy-Item target/native/Release/url2spout.dll, "target/$cargoProfile/url2spout_ui.dll" $dest
    Copy-Item "$cef/LICENSE.txt" "$dest/CEF-LICENSE.txt"
    Copy-Item "$cef/CREDITS.html" "$dest/CEF-CREDITS.html"
    Copy-Item "$deps/spout/LICENSE" "$dest/Spout-LICENSE.txt"
    Copy-Item assets/fonts/OFL.txt "$dest/NotoSansSC-LICENSE.txt"
    Copy-Item README.md "$dest/README.md"
    if ($Release -and !$Verification) {
        tar -caf target/url2spout-windows-x64.zip -C dist .
        if ($LASTEXITCODE) {throw 'ZIP creation failed'}
        ./scripts/bundle-portable.ps1 -Archive target/url2spout-windows-x64.zip -Output target/url2spout-portable.exe
    }
} finally { Pop-Location }
