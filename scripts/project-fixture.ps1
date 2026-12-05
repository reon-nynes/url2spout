param([string]$Directory, [array]$Sources, [int[]]$Running, [hashtable]$Preferences=@{})
$project=Join-Path ([IO.Path]::GetFullPath($Directory)) 'Studio.url2spout'
$records=@(foreach($src in $Sources){
    $record=$src.Clone()
    $record.key="fixture-$($src.id)"
    $record.Remove('id')
    $record
})
@{version=1;sources=$records;defaults=@{width=1920;height=1080;fps=24;scale=1};transparent=$true} |
    ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM $project
$prefs=@{autostart=$true}+$Preferences
$keys=@($Running|ForEach-Object {"fixture-$_"})
@{preferences=$prefs;last_project=$project;last_running=@{("\\?\"+$project)=$keys}} |
    ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8NoBOM "$Directory/workspace-session.json"
