# Plays each file for four seconds, one after another, and lists what was measured.
# Example: tools\probe.ps1 clip.mp4, photo.jpg -Out results
# Screenshots land in the -Out folder as .ppm files.
param(
    [Parameter(Mandatory)][string[]]$Files,
    [Parameter(Mandatory)][string]$Out,
    [string]$Hwdec = 'auto-safe'
)
$exe = Join-Path $PSScriptRoot '..\target\release\eyesight.exe'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$env:EYESIGHT_HWDEC = $Hwdec
# Opens on the second monitor when there is one, out of the way.
Add-Type -AssemblyName System.Windows.Forms
$screen = [Windows.Forms.Screen]::AllScreens | Sort-Object Primary | Select-Object -First 1
$env:EYESIGHT_POSITION = "$($screen.Bounds.X + 100),$($screen.Bounds.Y + 100)"
# Settings of its own, so it opens a window of its own and leaves the user's settings alone.
$settings = $env:APPDATA
$env:APPDATA = Join-Path $Out 'settings'
foreach ($file in $Files) {
    $env:EYESIGHT_PROBE = Join-Path $Out "$(Split-Path $file -Leaf).$Hwdec"
    Remove-Item "$env:EYESIGHT_PROBE.*" -ErrorAction SilentlyContinue
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $app = Start-Process $exe -ArgumentList "`"$((Resolve-Path $file).Path)`"" -PassThru
    if (-not $app.WaitForExit(15000)) { $app.Kill() }
    $result = [ordered]@{ file = Split-Path $file -Leaf }
    if (Test-Path "$env:EYESIGHT_PROBE.txt") {
        foreach ($line in Get-Content "$env:EYESIGHT_PROBE.txt") {
            $name, $value = $line -split '=', 2
            $result[$name] = $value
        }
        $result['first-picture-ms'] = [long]$result['first-picture-at'] - $start
        $result.Remove('first-picture-at')
    } else { $result['failed'] = 'no picture within 15 seconds' }
    [pscustomobject]$result
}
$env:APPDATA = $settings
Remove-Item env:EYESIGHT_PROBE, env:EYESIGHT_HWDEC, env:EYESIGHT_POSITION
