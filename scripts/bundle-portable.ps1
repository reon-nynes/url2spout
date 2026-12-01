param([Parameter(Mandatory)][string]$Archive,[Parameter(Mandatory)][string]$Output)
$ErrorActionPreference='Stop'
$project=Split-Path $PSScriptRoot
$payload=Get-Item -LiteralPath $Archive
$previousDigest=$env:URL2SPOUT_PAYLOAD_SHA256
$previousLength=$env:URL2SPOUT_PAYLOAD_LENGTH
$build=Join-Path $project 'target/portable-build'
try {
    $env:URL2SPOUT_PAYLOAD_SHA256=(Get-FileHash $payload.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $env:URL2SPOUT_PAYLOAD_LENGTH=$payload.Length.ToString()
    cargo rustc --release --locked --manifest-path "$project/portable/Cargo.toml" --target-dir $build -- -C target-feature=+crt-static
    if($LASTEXITCODE){throw 'Portable launcher build failed'}
    $outPath=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
    $tempPath=$outPath+'.'+[guid]::NewGuid().ToString('N')+'.tmp'
    try {
        $stream=[IO.File]::Create($tempPath)
        try {
            foreach($file in @("$build/release/url2spout-portable.exe",$payload.FullName)){
                $reader=[IO.File]::OpenRead($file)
                try{$reader.CopyTo($stream)}finally{$reader.Dispose()}
            }
        } finally {$stream.Dispose()}
        [IO.File]::Move($tempPath,$outPath,$true)
    } finally {if(Test-Path -LiteralPath $tempPath){Remove-Item -LiteralPath $tempPath}}
    Write-Output "Portable executable: $outPath"
} finally {
    $env:URL2SPOUT_PAYLOAD_SHA256=$previousDigest
    $env:URL2SPOUT_PAYLOAD_LENGTH=$previousLength
}
