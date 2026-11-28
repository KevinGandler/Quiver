# setup-bauen.ps1 — baut quiver.exe und daraus den Installer QuiverSetup.exe
# Aufruf im Projektordner:  .\setup-bauen.ps1
# Ergebnis:                 target\installer\QuiverSetup.exe

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "1/2  quiver.exe bauen ..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build ist fehlgeschlagen" }

# Inno Setup suchen (winget installiert es je nach Einstellung an eine dieser Stellen)
$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup nicht gefunden. Installieren mit: winget install JRSoftware.InnoSetup" }

Write-Host "2/2  Installer bauen ..." -ForegroundColor Cyan
& $iscc "installer\quiver.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup ist fehlgeschlagen" }

Write-Host ""
Write-Host "Fertig: target\installer\QuiverSetup.exe" -ForegroundColor Green
