param([string[]]$Executable,[string[]]$Archive,[switch]$KeepArtifacts)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$receiver=Join-Path $root 'target/native/Release/receiver.exe'
if(!(Test-Path $receiver)){throw 'Build the verification receiver first.'}
if(!$Executable){
    $Executable=@('cef','webview2') | ForEach-Object {Join-Path $root "target/url2spout-$_-portable.exe"}
}
Add-Type -Path "$root/tests/support/AppWindow.cs"
$uiHash=$null
$work=Join-Path $env:TEMP ('url2spout portable '+[Guid]::NewGuid().ToString('N'))
$delivery=New-Item -Type Directory -Force "$work/单文件"
$profile=New-Item -Type Directory -Force "$work/profile"
$exe=Join-Path $delivery.FullName '直播输出.exe'
$sender="Portable-$PID"
$fixture=(Resolve-Path "$root/tests/fixtures/overlay.html").Path
$sources=@(@{id=1;label='演播室字幕';name=$sender;address=$fixture;css='';canvas=@{width=1920;height=1080;fps=30;scale=1}})
& "$PSScriptRoot/project-fixture.ps1" $profile.FullName $sources @(1) @{language='zh-CN'}
$localBefore=$env:LOCALAPPDATA
$profileBefore=$env:URL2SPOUT_PROFILE
$passed=$false
try{
    $env:LOCALAPPDATA=Join-Path $work 'Local AppData'
    $env:URL2SPOUT_PROFILE=$profile.FullName
    $runtimeRoot=Join-Path $env:LOCALAPPDATA 'url2spout/runtime'
    $priorRuntimes=@()
    foreach($package in $Executable){
        Write-Output "Testing $(Split-Path $package -Leaf)"
        Copy-Item -LiteralPath $package -Destination $exe -Force
        foreach($mode in 'cold','warm','repair','same-length-repair'){
            if($mode -eq 'repair'){Remove-Item -LiteralPath (Join-Path $runtime 'url2spout_ui.dll')}
            if($mode -eq 'same-length-repair'){
                $file=[IO.File]::Open((Join-Path $runtime 'url2spout_ui.dll'),'Open','ReadWrite','None')
                try {
                    $null=$file.Seek(-1,[IO.SeekOrigin]::End)
                    $byte=$file.ReadByte()
                    $null=$file.Seek(-1,[IO.SeekOrigin]::End)
                    $file.WriteByte($byte -bxor 1)
                } finally {$file.Dispose()}
            }
            $launcher=Start-Process $exe -WorkingDirectory $delivery -PassThru -WindowStyle Hidden
            if(!$launcher.WaitForExit(120000) -or $launcher.ExitCode -ne 0){throw "Launcher failed during $mode run"}
            if($mode -eq 'cold'){
                $ready=@(Get-ChildItem -LiteralPath $runtimeRoot -Recurse -Force -File -Filter '.ready' |
                    Where-Object DirectoryName -NotIn $priorRuntimes)
                if($ready.Count -ne 1){throw 'Each edition must extract into its own runtime directory'}
                $runtime=$ready[0].DirectoryName
                $initialTime=$ready[0].LastWriteTimeUtc
                $hash=(Get-FileHash -LiteralPath "$runtime/url2spout_ui.dll").Hash
                if($uiHash -and $uiHash -ne $hash){throw 'The portable editions contain different Rust UI libraries'}
                $uiHash=$hash
                $hasCef=Test-Path -LiteralPath "$runtime/libcef.dll"
                switch(Split-Path $package -Leaf){
                    'url2spout-cef-portable.exe' {if(!$hasCef){throw 'CEF runtime missing from the CEF edition'}}
                    'url2spout-webview2-portable.exe' {if($hasCef){throw 'CEF runtime found in the WebView2 edition'}}
                }
            }
            if($mode -eq 'warm' -and (Get-Item -Force -LiteralPath "$runtime/.ready").LastWriteTimeUtc -ne $initialTime){throw 'Warm launch extracted twice'}
            if(!(Test-Path -LiteralPath "$runtime/url2spout_ui.dll")){throw 'Missing unpacked UI library'}
            if($mode -eq 'same-length-repair' -and (Get-FileHash -LiteralPath "$runtime/url2spout_ui.dll").Hash -ne $uiHash){throw 'Damaged DLL was not repaired'}
            $end=(Get-Date).AddSeconds(60)
            $window=[IntPtr]::Zero
            do{
                foreach($child in Get-Process -Name url2spout -ErrorAction SilentlyContinue){
                    if($child.Path -ne (Join-Path $runtime 'url2spout.exe')){continue}
                    $window=[AppWindow]::Find($child.Id)
                    if($window -ne [IntPtr]::Zero){
                        $app=$child
                        # Retain a handle so its exit code is available after the process terminates.
                        $null=$app.Handle
                        break
                    }
                }
                if($window -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 150}
            }while($window -eq [IntPtr]::Zero -and (Get-Date) -lt $end)
            if($window -eq [IntPtr]::Zero){throw 'Native desktop did not open'}
            try{
                & $receiver $sender
                if($LASTEXITCODE){throw 'External Spout pixel check failed'}
            }finally{
                [AppWindow]::Quit($app.Id)
                $shutdownMs=if($hasCef){60000}else{15000}
                if(!$app.WaitForExit($shutdownMs)){throw "Native desktop did not exit within $shutdownMs ms"}
                if($app.ExitCode -ne 0){throw "Native desktop PID $($app.Id) exited with code [$($app.ExitCode)]"}
            }
            $saved=Get-Content -Raw "$profile/Studio.url2spout" | ConvertFrom-Json
            if((Get-Content -Raw "$profile/workspace-session.json" | ConvertFrom-Json).preferences.language -ne 'zh-CN' -or $saved.sources[0].label -ne '演播室字幕' -or $saved.sources[0].name -ne $sender){throw 'Source identity or language was lost'}
            if(@(Get-ChildItem -LiteralPath $delivery -Force).Count -ne 1){throw 'Unexpected files beside the launcher'}
            Write-Output "PASS $mode launch, single-file delivery, Chinese profile, Spout transparency and motion"
        }
        $priorRuntimes+=$runtime
        foreach($dir in $priorRuntimes){
            if(!(Test-Path -LiteralPath "$dir/.ready")){throw 'An edition displaced a previously extracted runtime'}
        }
    }
    # The public folder distributions should match the tested embedded payloads
    # and work when extracted directly, without the self-extracting launcher.
    foreach($zip in $Archive){
        $digest=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        if($digest -notin @($priorRuntimes | ForEach-Object {Get-Content -Raw -LiteralPath "$_/.ready"})){
            throw "ZIP is not the embedded payload of a tested launcher: $zip"
        }
        $unpacked=Join-Path $work "ZIP $digest"
        [IO.Compression.ZipFile]::ExtractToDirectory((Resolve-Path -LiteralPath $zip).Path,$unpacked)
        $app=Start-Process -FilePath "$unpacked/url2spout.exe" -WorkingDirectory $unpacked -WindowStyle Hidden -PassThru
        try{
            $deadline=(Get-Date).AddSeconds(60)
            while([AppWindow]::Find($app.Id) -eq [IntPtr]::Zero){
                if($app.HasExited -or (Get-Date) -ge $deadline){throw "No desktop window from $zip"}
                Start-Sleep -Milliseconds 100
            }
            & $receiver $sender
            if($LASTEXITCODE){throw "External Spout pixel check failed for $zip"}
            [AppWindow]::Quit($app.Id)
            if(!$app.WaitForExit(60000) -or $app.ExitCode -ne 0){throw "Extracted host failed to exit for $zip"}
        }finally{
            if(!$app.HasExited){$app.Kill(); $app.WaitForExit()}
        }
        Write-Output "PASS $(Split-Path $zip -Leaf) matches tested payload, extracted launch, Spout transparency and motion"
    }
    $passed=$true
    if($KeepArtifacts){Write-Output "Test directory: $work"}
}finally{
    $env:LOCALAPPDATA=$localBefore
    $env:URL2SPOUT_PROFILE=$profileBefore
    if($passed -and !$KeepArtifacts){
        $resolved=(Resolve-Path -LiteralPath $work).Path
        $tempDir=(Resolve-Path -LiteralPath $env:TEMP).Path
        if((Split-Path $resolved) -ne $tempDir -or (Split-Path $resolved -Leaf) -notmatch '^url2spout portable [a-f0-9]{32}$'){throw 'Unexpected test folder'}
        # Evergreen subprocesses can briefly retain profile files after the host exits.
        $deadline=(Get-Date).AddSeconds(15)
        do {
            try { Remove-Item -LiteralPath $resolved -Recurse -Force; break }
            catch [IO.IOException] {
                if((Get-Date) -ge $deadline){throw}
                Start-Sleep -Milliseconds 250
            }
        } while(Test-Path -LiteralPath $resolved)
    }
}
