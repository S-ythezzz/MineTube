# Downloads yt-dlp and ffmpeg into src-tauri/binaries as Tauri sidecars.
# Run once before `npm run tauri dev` / `npm run tauri build`.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$triple = 'x86_64-pc-windows-msvc'
$root = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $root 'src-tauri\binaries'
New-Item -ItemType Directory -Force $bin | Out-Null

$ytdlp = Join-Path $bin "yt-dlp-$triple.exe"
Write-Host 'Downloading yt-dlp...'
Invoke-WebRequest 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe' -OutFile $ytdlp

$ffmpeg = Join-Path $bin "ffmpeg-$triple.exe"
if (-not (Test-Path $ffmpeg)) {
    Write-Host 'Downloading ffmpeg (essentials build, ~100 MB)...'
    $tmp = Join-Path $env:TEMP 'minetube-ffmpeg'
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $tmp | Out-Null
    $zip = Join-Path $tmp 'ffmpeg.zip'
    Invoke-WebRequest 'https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip' -OutFile $zip
    Expand-Archive $zip -DestinationPath $tmp
    $exe = Get-ChildItem $tmp -Recurse -Filter ffmpeg.exe | Select-Object -First 1
    Copy-Item $exe.FullName $ffmpeg
    Remove-Item -Recurse -Force $tmp
}
Write-Host 'Done:'
Get-ChildItem $bin | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,1)}}
