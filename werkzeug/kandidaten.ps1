# kandidaten.ps1 — sammelt alle Pfade, die Quiver für eine App gespeichert haben könnte
# (Desktop, Startmenü, Store-/Startmenü-Apps, Steam-Spiele, Papierkorb). Ändert NICHTS am System:
# schreibt nur E:\quiver\werkzeug\kandidaten.txt und kopiert Verknüpfungen aus dem Papierkorb nach
# E:\quiver\werkzeug\papierkorb\ (die Originale bleiben im Papierkorb).

$ziel = "E:\quiver\werkzeug"
$kopien = Join-Path $ziel "papierkorb"
New-Item -ItemType Directory -Force -Path $kopien | Out-Null
$liste = New-Object System.Collections.Generic.List[string]
$shell = New-Object -ComObject Shell.Application
$wsh = New-Object -ComObject WScript.Shell

function Dazu($pfad, $name, $quelle, $kopie = "") {
    if ($pfad) { $liste.Add("$pfad|$name|$quelle|$kopie") }
}
function VerknuepfungZiel($datei) {
    if ($datei -like "*.lnk") {
        try {
            $s = $wsh.CreateShortcut($datei)
            if ($s.TargetPath) { Dazu $s.TargetPath ([IO.Path]::GetFileNameWithoutExtension($datei)) "ziel" }
        } catch {}
    }
}

# 1) Desktop (eigener, öffentlicher, OneDrive) + Startmenü (eigenes, alle Benutzer)
$ordner = @(
    [Environment]::GetFolderPath("Desktop"),
    "C:\Users\Public\Desktop",
    "$env:USERPROFILE\OneDrive\Desktop",
    "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
    "$env:ProgramData\Microsoft\Windows\Start Menu\Programs"
)
foreach ($o in $ordner) {
    if (Test-Path $o) {
        Get-ChildItem -Path $o -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object {
            Dazu $_.FullName $_.BaseName "datei"
            VerknuepfungZiel $_.FullName
        }
    }
}

# 2) Alle Apps aus dem Startmenü (auch Store-Apps) — so speichert Quiver sie beim Reinziehen
$apps = $shell.NameSpace("shell:::{4234d49b-0245-4df3-b780-3893943456e1}")
if ($apps) {
    foreach ($a in $apps.Items()) { Dazu ("shell:AppsFolder\" + $a.Path) $a.Name "startmenue" }
}

# 3) Steam-Spiele (alle Bibliotheken)
$steam = "C:\Program Files (x86)\Steam"
$bibliotheken = @("$steam\steamapps")
$vdf = "$steam\steamapps\libraryfolders.vdf"
if (Test-Path $vdf) {
    Select-String -Path $vdf -Pattern '"path"\s+"([^"]+)"' | ForEach-Object {
        $bibliotheken += (($_.Matches[0].Groups[1].Value -replace '\\\\', '\') + "\steamapps")
    }
}
foreach ($b in ($bibliotheken | Select-Object -Unique)) {
    Get-ChildItem -Path $b -Filter "appmanifest_*.acf" -ErrorAction SilentlyContinue | ForEach-Object {
        $id = $_.BaseName -replace "appmanifest_", ""
        $name = (Select-String -Path $_.FullName -Pattern '"name"\s+"([^"]+)"').Matches[0].Groups[1].Value
        Dazu "shell:AppsFolder\steam://rungameid/$id" $name "steam"
        Dazu "steam://rungameid/$id" $name "steam"
    }
}

# 4) Papierkorb: ursprünglicher Pfad + Kopie der Datei (zum Wiederherstellen)
$korb = $shell.NameSpace(10)
$nr = 0
foreach ($e in $korb.Items()) {
    $ort = $korb.GetDetailsOf($e, 1)
    $endung = [IO.Path]::GetExtension($e.Path)
    $name = $e.Name
    if ($endung -and -not $name.EndsWith($endung, "OrdinalIgnoreCase")) { $name += $endung }
    if ($ort -and $endung -in @(".lnk", ".url", ".exe")) {
        $nr++
        $kopie = Join-Path $kopien ("$nr$endung")
        try { Copy-Item -LiteralPath $e.Path -Destination $kopie -Force } catch { $kopie = "" }
        Dazu (Join-Path $ort $name) $e.Name "papierkorb" $kopie
        if ($kopie) { VerknuepfungZiel $kopie }
    }
}

$datei = Join-Path $ziel "kandidaten.txt"
$liste | Select-Object -Unique | Set-Content -Path $datei -Encoding UTF8
Write-Host ""
Write-Host "Fertig: $($liste.Count) Pfade gesammelt, $nr Verknüpfungen aus dem Papierkorb kopiert." -ForegroundColor Green
Write-Host "Gib Claude Bescheid."
