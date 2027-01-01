# Collects the licenses of everything inside Eyesight into target\THIRD-PARTY-LICENSES.txt, for the installer.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    $meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | Out-String | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed.' }
} finally { Pop-Location }

$packages = @{}; $meta.packages | ForEach-Object { $packages[$_.id] = $_ }
$nodes = @{}; $meta.resolve.nodes | ForEach-Object { $nodes[$_.id] = $_ }

# Only what ends up in the app, not what is used to build or test it.
$seen = @{}; $todo = New-Object Collections.Stack; $todo.Push($meta.resolve.root)
while ($todo.Count) {
    $id = $todo.Pop()
    if ($seen[$id]) { continue }
    $seen[$id] = $true
    $nodes[$id].deps | Where-Object { @($_.dep_kinds | Where-Object { $null -eq $_.kind }).Count } | ForEach-Object { $todo.Push($_.pkg) }
}
$seen.Remove($meta.resolve.root)
$shipped = $seen.Keys | ForEach-Object { $packages[$_] } | Sort-Object name, version

# The same text is printed once, with every package that uses it.
$texts = [ordered]@{}; $apache = $null; $lgpl = $null; $bare = @()
foreach ($package in $shipped) {
    $folder = Split-Path $package.manifest_path
    $files = @(Get-ChildItem $folder -File | Where-Object Name -match '^(licen[sc]e|copying|notice|unlicense|copyright)')
    if (Test-Path "$folder\fonts") { $files += Get-ChildItem "$folder\fonts" -Filter *.txt }
    if (-not ($files | Where-Object DirectoryName -eq $folder)) { $bare += $package }
    foreach ($file in $files) {
        $text = [IO.File]::ReadAllText($file.FullName).Replace("`r", '').Trim()
        if (-not $apache -and $file.Name -match 'apache' -and $text -match 'END OF TERMS') { $apache = $text }
        if ($package.name -eq 'libmpv2-sys') { $lgpl = $text }
        if (-not $texts.Contains($text)) { $texts[$text] = @() }
        $texts[$text] += "$($package.name) $($package.version)"
    }
}
# A package without a license file in it is used under Apache 2.0, which they all offer.
$odd = $bare | Where-Object license -notmatch 'Apache-2.0'
if ($odd -or -not $apache -or -not $lgpl) { throw "A license text is missing: $($odd.name -join ', ')" }

$line = "`n`n" + ('=' * 80) + "`n"
$out = @"
Eyesight contains the work of others. These are their licenses.

mpv and FFmpeg (libmpv-2.dll) are used under the LGPL, version 2.1 or later.
The file is an unchanged build from https://github.com/zhongfly/mpv-winbuild,
which also shows how it is made and from which sources. tools\get-mpv.ps1 names
the exact build. You may replace libmpv-2.dll with your own build of it.
Sources: https://github.com/mpv-player/mpv and https://ffmpeg.org
"@
$out += $line + "Used under the Apache License 2.0, printed below:`n`n" + (($bare | ForEach-Object { "$($_.name) $($_.version)  $($_.repository)" }) -join "`n") + "`n`n$apache"
foreach ($text in $texts.Keys) { $out += $line + ($texts[$text] -join ', ') + "`n`n$text" }
New-Item -ItemType Directory -Force "$root\target" | Out-Null
[IO.File]::WriteAllText("$root\target\THIRD-PARTY-LICENSES.txt", $out.Replace("`r", '').Replace("`n", "`r`n"))
