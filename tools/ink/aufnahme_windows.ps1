# Starts Kritzel while recording pen data and frame times. Closing the app ends the recording.
#   powershell -ExecutionPolicy Bypass -File tools/ink/aufnahme_windows.ps1 [short-name]
# Storage, evaluation and comparison with Linux: trainingsdaten/vergleich/README.md
param([string]$Name = "")
Set-Location (Join-Path $PSScriptRoot "../..")
$stem = "trainingsdaten/vergleich/windows/" + (Get-Date -Format "yyyyMMdd-HHmmss")
if ($Name) { $stem += "-$Name" }
$exe = Get-ChildItem "target/release/kritzel-desktop.exe", "target/ink-release/release/kritzel-desktop.exe" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $exe) { throw "Kein Release gefunden. Zuerst: cargo build --release -p kritzel-desktop" }
Write-Host "Programm: $($exe.FullName), gebaut $($exe.LastWriteTime)"
Write-Host "Aufnahme: $stem.log und .csv. Zum Beenden die App schliessen."
$env:KRITZEL_PEN_LOG = Join-Path $PWD "$stem.log"
$env:KRITZEL_TRACE = Join-Path $PWD "$stem.csv"
# GUI programs return immediately under PowerShell; Out-Null waits until the app is closed.
& $exe.FullName | Out-Null
Remove-Item Env:KRITZEL_PEN_LOG, Env:KRITZEL_TRACE
Write-Host "Aufnahme beendet. Eintrag in trainingsdaten/vergleich/README.md ergänzen und mitpushen: $stem.*"
