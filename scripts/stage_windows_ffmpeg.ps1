# Stages the FFmpeg this repository built at the place the Flutter hook looks for it.
# Copying rather than linking because Windows symlinks need a privilege the packaging path
# does not have, and the hook resolves symbolic links anyway.
$source = "C:\orb\tmp\ffmpeg-8.1.3-install"
$destination = Join-Path $PSScriptRoot "..\apps\or_app\.dart_tool\windows-ffmpeg-install"
$destination = [System.IO.Path]::GetFullPath($destination)
if (-not (Test-Path $source)) { Write-Error "no FFmpeg at $source"; exit 1 }
if (Test-Path $destination) { Remove-Item -Recurse -Force $destination }
New-Item -ItemType Directory -Force -Path $destination | Out-Null
Copy-Item -Recurse -Force (Join-Path $source "lib") $destination
Copy-Item -Recurse -Force (Join-Path $source "include") $destination
Write-Host "staged $destination"
