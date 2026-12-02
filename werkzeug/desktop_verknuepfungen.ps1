# desktop_verknuepfungen.ps1 — legt für alle Apps, die vorher im Dock waren, eine Verknüpfung auf
# den Desktop (zeigt aufs Originalprogramm). Überschreibt nichts, was schon auf dem Desktop liegt.

$desktop = [Environment]::GetFolderPath("Desktop")
$sm_alle = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs"
$sm_ich = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
$wsh = New-Object -ComObject WScript.Shell
$bericht = New-Object System.Collections.Generic.List[string]

function Melden($name, $ok, $text) {
    $zeichen = if ($ok) { "OK  " } else { "FEHLT" }
    $bericht.Add("$zeichen  $name  —  $text")
}
function Frei($name, $endung) {
    $ziel = Join-Path $desktop ($name + $endung)
    if (Test-Path -LiteralPath $ziel) { return $null }
    return $ziel
}

# Startmenü-Verknüpfung kopieren (behält Zusätze, Arbeitsordner und Icon)
function AusStartmenue($name, $relativ) {
    foreach ($basis in @($sm_alle, $sm_ich)) {
        $quelle = Join-Path $basis $relativ
        if (Test-Path -LiteralPath $quelle) {
            $endung = [IO.Path]::GetExtension($quelle)
            $ziel = Frei $name $endung
            if ($ziel) { Copy-Item -LiteralPath $quelle -Destination $ziel }
            Melden $name $true "aus dem Startmenü"
            return
        }
    }
    Melden $name $false "nicht im Startmenü gefunden ($relativ)"
}

# Verknüpfung auf eine EXE anlegen
function AufExe($name, $exe, $argumente = "", $icon = "") {
    if (-not (Test-Path -LiteralPath $exe)) { Melden $name $false "nicht gefunden: $exe"; return }
    $ziel = Frei $name ".lnk"
    if ($ziel) {
        $s = $wsh.CreateShortcut($ziel)
        $s.TargetPath = $exe
        $s.Arguments = $argumente
        $s.WorkingDirectory = Split-Path $exe
        if ($icon) { $s.IconLocation = $icon }
        $s.Save()
    }
    Melden $name $true $exe
}

# Erste passende EXE unter einem Ordner suchen
function SucheExe($name, $ordner, $muster) {
    foreach ($o in $ordner) {
        if (Test-Path $o) {
            $f = Get-ChildItem -Path $o -Recurse -Filter $muster -File -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($f) { AufExe $name $f.FullName; return }
        }
    }
    Melden $name $false "keine $muster gefunden"
}

# Steam-Spiel: .url wie die von Steam selbst, Icon von der Spiel-EXE
function SteamSpiel($name, $id) {
    $steam = "C:\Program Files (x86)\Steam"
    $bib = @("$steam\steamapps")
    $vdf = "$steam\steamapps\libraryfolders.vdf"
    if (Test-Path $vdf) {
        Select-String -Path $vdf -Pattern '"path"\s+"([^"]+)"' | ForEach-Object {
            $bib += (($_.Matches[0].Groups[1].Value -replace '\\\\', '\') + "\steamapps")
        }
    }
    $icon = ""
    foreach ($b in ($bib | Select-Object -Unique)) {
        $acf = "$b\appmanifest_$id.acf"
        if (Test-Path $acf) {
            $dir = (Select-String -Path $acf -Pattern '"installdir"\s+"([^"]+)"').Matches[0].Groups[1].Value
            $exe = Get-ChildItem -Path "$b\common\$dir" -Recurse -Filter *.exe -File -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -notmatch "crash|unins|redist|setup|helper|report|launcher_|vc_|dxsetup|ue4prereq|easyanticheat|be_service|install" } |
                Sort-Object Length -Descending | Select-Object -First 1
            if ($exe) { $icon = $exe.FullName }
        }
    }
    $ziel = Frei $name ".url"
    if ($ziel) {
        $text = "[InternetShortcut]`r`nURL=steam://rungameid/$id`r`n"
        if ($icon) { $text += "IconFile=$icon`r`nIconIndex=0`r`n" }
        Set-Content -LiteralPath $ziel -Value $text -Encoding ASCII
    }
    Melden $name $true "Steam-Spiel $id"
}

# Epic-Spiel über sein Manifest (richtiger Startlink + Icon von der Spiel-EXE)
function EpicSpiel($name, $anzeige) {
    $m = Get-ChildItem "$env:ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item" -ErrorAction SilentlyContinue |
        ForEach-Object { Get-Content $_.FullName -Raw | ConvertFrom-Json } |
        Where-Object { $_.DisplayName -like "*$anzeige*" } | Select-Object -First 1
    if (-not $m) { Melden $name $false "nicht in Epic installiert"; return }
    $ziel = Frei $name ".url"
    if ($ziel) {
        $exe = Join-Path $m.InstallLocation $m.LaunchExecutable
        $text = "[InternetShortcut]`r`nURL=com.epicgames.launcher://apps/$($m.AppName)?action=launch&silent=true`r`n"
        if (Test-Path -LiteralPath $exe) { $text += "IconFile=$exe`r`nIconIndex=0`r`n" }
        Set-Content -LiteralPath $ziel -Value $text -Encoding ASCII
    }
    Melden $name $true "Epic-Spiel $($m.AppName)"
}

# Store-App (z. B. Forza): Start über den Explorer
function StoreApp($name, $kennung) {
    $ziel = Frei $name ".lnk"
    if ($ziel) {
        $s = $wsh.CreateShortcut($ziel)
        $s.TargetPath = "$env:WINDIR\explorer.exe"
        $s.Arguments = "shell:AppsFolder\$kennung"
        $s.Save()
    }
    Melden $name $true "Store-App"
}

# ── Die Apps ────────────────────────────────────────────────
# Programme
AusStartmenue "Discord"              "Discord Inc\Discord.lnk"
AusStartmenue "Steam"                "Steam\Steam.lnk"
AusStartmenue "Epic Games Launcher"  "Epic Games Launcher.lnk"
AusStartmenue "NVIDIA App"           "NVIDIA Corporation\NVIDIA App.lnk"
AusStartmenue "Helium"               "Helium.lnk"
AusStartmenue "Hytale Launcher"      "Hytale Launcher\Hytale Launcher.lnk"
AusStartmenue "Riot Client"          "Riot Games\Riot Client.lnk"
AusStartmenue "VALORANT"             "Riot Games\VALORANT.lnk"
AusStartmenue "CurseForge"           "CurseForge.lnk"
AusStartmenue "Iriun Webcam"         "Iriun Webcam\Iriun Webcam.lnk"
AusStartmenue "Datei-Explorer"       "File Explorer.lnk"
AusStartmenue "SignalRgb"            "WhirlwindFX\SignalRgb.lnk"
AusStartmenue "MSI Display Kit"      "MSI\MSI Display Kit(x64)\MSIDisplayKit.lnk"
AusStartmenue "Comfy Desktop"        "Comfy Desktop.lnk"
AusStartmenue "Laby Launcher"        "Laby Launcher.lnk"
AusStartmenue "ArtCraft Launcher"    "ArtCraft Launcher.lnk"
AusStartmenue "BCUninstaller"        "BCUninstaller\BCUninstaller.lnk"
AusStartmenue "PyAutoActions"        "PyAutoActions.lnk"
AufExe "EdenUpdater"                 "G:\Emulator\Eden\EdenUpdater.exe"
AufExe "Editor"                      "$env:WINDIR\notepad.exe"
AufExe "Rechner"                     "$env:WINDIR\System32\calc.exe"
AufExe "Task-Manager"                "$env:WINDIR\System32\Taskmgr.exe"
AufExe "PlayStation Accessories"     "C:\Program Files\Sony\PlayStationAccessories\PlayStationAccessories.exe"
SucheExe "iCUE" @("C:\Program Files\Corsair", "C:\Program Files (x86)\Corsair") "iCUE.exe"
# Spiele
SteamSpiel "Call of Duty"            1938090
SteamSpiel "F1 25"                   3059520
SteamSpiel "Phasmophobia"            739630
SteamSpiel "Kena Bridge of Spirits"  1954200
SteamSpiel "Lossless Scaling"        993090
EpicSpiel  "Rocket League"           "Rocket League"
StoreApp   "Forza Horizon 6"         "Microsoft.ForteBaseGame_8wekyb3d8bbwe!Forzahorizon6"

Write-Host ""
$bericht | ForEach-Object { if ($_ -like "OK*") { Write-Host $_ -ForegroundColor Green } else { Write-Host $_ -ForegroundColor Yellow } }
Write-Host ""
Write-Host "Fertig. Die Verknüpfungen liegen auf dem Desktop." -ForegroundColor Green
