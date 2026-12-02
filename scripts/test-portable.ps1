param([string]$Executable=(Join-Path (Split-Path $PSScriptRoot) 'target/url2spout-webview2-portable.exe'),[switch]$KeepArtifacts)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$receiver=Join-Path $root 'target/webview2-native/Release/receiver.exe'
if(!(Test-Path $receiver)){throw 'Build the verification receiver first.'}
$work=Join-Path $env:TEMP ('url2spout portable '+[Guid]::NewGuid().ToString('N'))
$delivery=New-Item -Type Directory -Force "$work/单文件"
$profile=New-Item -Type Directory -Force "$work/profile"
$exe=Join-Path $delivery.FullName '直播输出.exe'
Copy-Item -LiteralPath $Executable -Destination $exe
$sender="Portable-$PID"
$fixture=(Resolve-Path "$root/tests/fixtures/overlay.html").Path
@{version=1;language='zh-CN';sources=@(@{id=1;label='演播室字幕';name=$sender;address=$fixture;css='';canvas=@{width=1920;height=1080;fps=30;scale=1}});autostart=$true;last_running=@(1)} | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM "$profile/sources.json"
Add-Type -Path "$root/tests/support/AppWindow.cs"
$localBefore=$env:LOCALAPPDATA
$profileBefore=$env:URL2SPOUT_PROFILE
$passed=$false
try{
    $env:LOCALAPPDATA=Join-Path $work 'Local AppData'
    $env:URL2SPOUT_PROFILE=$profile.FullName
    $runtimeRoot=Join-Path $env:LOCALAPPDATA 'url2spout/runtime'
    foreach($mode in 'cold','warm','repair'){
        if($mode -eq 'repair'){Remove-Item -LiteralPath (Join-Path $runtime 'url2spout_ui.dll')}
        $launcher=Start-Process $exe -WorkingDirectory $delivery -PassThru -WindowStyle Hidden
        if(!$launcher.WaitForExit(120000) -or $launcher.ExitCode -ne 0){throw "Launcher failed during $mode run"}
        $ready=@(Get-ChildItem -LiteralPath $runtimeRoot -Recurse -Force -File -Filter '.ready')
        if($ready.Count -ne 1){throw 'Expected a single completed runtime'}
        $runtime=$ready[0].DirectoryName
        if($mode -eq 'cold'){$initialTime=$ready[0].LastWriteTimeUtc}
        if($mode -eq 'warm' -and $ready[0].LastWriteTimeUtc -ne $initialTime){throw 'Warm launch extracted twice'}
        if(!(Test-Path -LiteralPath "$runtime/url2spout_ui.dll")){throw 'Missing unpacked UI library'}
        $end=(Get-Date).AddSeconds(60)
        $window=[IntPtr]::Zero
        do{
            foreach($child in Get-Process -Name url2spout -ErrorAction SilentlyContinue){
                if($child.Path -ne (Join-Path $runtime 'url2spout.exe')){continue}
                $window=[AppWindow]::Find($child.Id)
                if($window -ne [IntPtr]::Zero){$app=$child;break}
            }
            if($window -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 150}
        }while($window -eq [IntPtr]::Zero -and (Get-Date) -lt $end)
        if($window -eq [IntPtr]::Zero){throw 'Native desktop did not open'}
        try{
            & $receiver $sender
            if($LASTEXITCODE){throw 'External Spout pixel check failed'}
        }finally{
            $null=[AppWindow]::PostMessage($window,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
            if(!$app.WaitForExit(15000)){throw 'Native desktop did not exit cleanly'}
        }
        $saved=Get-Content -Raw "$profile/sources.json" | ConvertFrom-Json
        if($saved.language -ne 'zh-CN' -or $saved.sources[0].label -ne '演播室字幕' -or $saved.sources[0].name -ne $sender){throw 'Source identity or language was lost'}
        if(@(Get-ChildItem -LiteralPath $delivery -Force).Count -ne 1){throw 'Unexpected files beside the launcher'}
        Write-Output "PASS $mode launch, single-file delivery, Chinese profile, Spout transparency and motion"
    }
    $passed=$true
    if($KeepArtifacts){Write-Output "Test runtime: $runtime"}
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
