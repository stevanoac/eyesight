# Builds Eyesight and its installer: target\installer\Eyesight setup.exe
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$inno = @("$env:LOCALAPPDATA\Programs\Inno Setup 6", "${env:ProgramFiles(x86)}\Inno Setup 6") |
    ForEach-Object { Join-Path $_ 'ISCC.exe' } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $inno) { throw 'Inno Setup 6 is missing. It is free at https://jrsoftware.org/isdl.php' }

# From the project folder, because that is where cargo looks for .cargo\config.toml.
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'The build failed.' }
    & "$PSScriptRoot\make-notices.ps1"
    & $inno /Qp installer\eyesight.iss
    if ($LASTEXITCODE) { throw 'The installer could not be made.' }
} finally { Pop-Location }
