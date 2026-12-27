# Downloads the LGPL build of libmpv that Eyesight is tested with into vendor\mpv.
$ErrorActionPreference = 'Stop'
$tag = '2026-12-26-b7b815eabe'
$file = 'mpv-dev-lgpl-x86_64-20261226-git-b7b815eabe.7z'
$hash = '9919897592937602b174658177b70ed88b73a6a713ea44fcf805cb611222b18c'

$to = Join-Path $PSScriptRoot '..\vendor\mpv'
$archive = Join-Path $env:TEMP $file
Invoke-WebRequest "https://github.com/zhongfly/mpv-winbuild/releases/download/$tag/$file" -OutFile $archive -UseBasicParsing
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $hash) { throw 'The download does not match its checksum.' }
New-Item -ItemType Directory -Force $to | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $archive -C $to
if ($LASTEXITCODE) { throw 'Could not unpack the download.' }
Remove-Item $archive
