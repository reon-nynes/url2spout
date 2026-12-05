param([string]$Deps,[string]$Archive,[ValidatePattern('^[0-9a-fA-F]{40}$')][string]$Digest)
$ErrorActionPreference='Stop'
$deps=[IO.Path]::GetFullPath($Deps)
$destination=Join-Path $deps ("cef-"+$Digest.ToLowerInvariant())
if(Test-Path -LiteralPath $destination -PathType Container){return $destination}
if((Get-FileHash -LiteralPath $Archive -Algorithm SHA1).Hash -ne $Digest){throw 'CEF digest check failed'}
# Publish a complete directory. Interrupted extractions are never reused.
$staging=Join-Path $deps ("unpack-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $staging | Out-Null
try {
    tar -xf $Archive --strip-components=1 -C $staging
    if($LASTEXITCODE){throw 'CEF extraction failed'}
    if([IO.Path]::GetDirectoryName($staging) -ne $deps -or [IO.Path]::GetDirectoryName($destination) -ne $deps){throw 'Invalid SDK directory'}
    try { [IO.Directory]::Move($staging,$destination) }
    catch { if(!(Test-Path -LiteralPath $destination -PathType Container)){throw} }
} finally {
    if([IO.Path]::GetDirectoryName($staging) -eq $deps -and (Test-Path -LiteralPath $staging)){
        [IO.Directory]::Delete($staging,$true)
    }
}
$destination
