// einstellungen/system.rs — ALLE Windows-Aufrufe des Einstellungsfensters an einer Stelle:
// Dock benachrichtigen, Datei-Dialoge, Ordner/Webseite öffnen, Deinstallieren starten und
// die Fensterlage merken.
//
// Der Rest des Fensters ist reine Oberfläche (egui) — so bleibt er übersichtlich.

use super::TITEL;
use crate::config;
use crate::dock::{STEUER_KLASSE, WM_CONFIG_NEU};
use crate::icons::breit;
use crate::sprache::tr;
use std::path::PathBuf;
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowPlacement, PostMessageW, SetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED,
    SW_SHOWNORMAL, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

/// COM einschalten (braucht Windows für die Icons in der Vorschau)
pub fn com_starten() {
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    }
}

/// Quiver Bescheid sagen: "Config hat sich geändert, neu laden"
pub fn dock_benachrichtigen() {
    unsafe {
        let klasse = breit(STEUER_KLASSE);
        let steuer = FindWindowW(klasse.as_ptr(), null());
        if !steuer.is_null() {
            PostMessageW(steuer, WM_CONFIG_NEU, 0, 0);
        }
    }
}

/// Ordner im Explorer öffnen
pub fn ordner_oeffnen(ordner: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(ordner).spawn();
}

/// Webseite im Standard-Browser (oder Datei mit ihrem Programm) öffnen
pub fn webseite_oeffnen(adresse: &str) {
    // (Nicht über "explorer <adresse>": Der verschluckt sich an Adressen mit "?" und "=")
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let adresse = breit(adresse);
    unsafe {
        let oeffnen = windows_sys::w!("open");
        ShellExecuteW(std::ptr::null_mut(), oeffnen, adresse.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

/// Hat ein anderes Programm dieses Tastenkürzel schon? (weiß nur das laufende Dock)
pub fn kuerzel_belegt(nummer: usize) -> bool {
    let steuer = unsafe { FindWindowW(breit(STEUER_KLASSE).as_ptr(), null()) };
    !steuer.is_null() && crate::kuerzel::belegt(steuer, nummer)
}

/// Deinstallieren starten. Eigener Prozess: fragt nach, beendet Quiver (samt diesem Fenster)
/// und räumt auf. Installiert → der Uninstaller vom Installer, sonst unser eigener.
pub fn deinstallieren_starten() {
    if let Ok(exe) = std::env::current_exe() {
        let uninstaller = exe.with_file_name("unins000.exe");
        if uninstaller.exists() {
            let _ = std::process::Command::new(uninstaller).spawn();
        } else {
            let _ = std::process::Command::new(exe).arg("--deinstallieren").spawn();
        }
    }
}

/// Windows-Dialog "Speichern unter" (speichern = true) bzw. "Öffnen" für Sicherungsdateien
pub fn datei_dialog(speichern: bool) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT};
    let filter = format!("{}\0*.toml\0{}\0*.*\0\0", tr("Quiver-Sicherung (*.toml)"), tr("Alle Dateien"));
    let titel = if speichern { tr("Einstellungen exportieren") } else { tr("Einstellungen importieren") };
    let vorschlag = if speichern { "Quiver-Sicherung.toml" } else { "" };
    let flags = if speichern { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    dialog(speichern, &filter, titel, vorschlag, Some("toml"), flags)
}

/// Windows-Dialog "Öffnen" für ein Programm/eine Datei (`icon = false`) oder ein eigenes Icon
pub fn waehlen(icon: bool) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS};
    // Filter: Paare aus "Beschreibung" und "Muster", jeweils mit 0 getrennt, am Ende doppelt 0
    let filter = if icon {
        format!("{}\0*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.exe;*.dll\0{}\0*.*\0\0", tr("Bilder & Icons"), tr("Alle Dateien"))
    } else {
        format!("{}\0*.exe;*.lnk;*.url;*.bat;*.cmd\0{}\0*.*\0\0", tr("Programme & Verknüpfungen"), tr("Alle Dateien"))
    };
    let titel = if icon { tr("Eigenes Icon wählen") } else { tr("Programm oder Datei hinzufügen") };
    // Verknüpfungen NICHT auflösen: die .lnk selbst ins Dock (wie beim Reinziehen)
    dialog(false, &filter, titel, "", None, OFN_FILEMUSTEXIST | OFN_NODEREFERENCELINKS)
}

/// Der gemeinsame Teil beider Datei-Dialoge (gehört zu unserem Fenster → modal)
fn dialog(
    speichern: bool,
    filter: &str,
    titel: &str,
    vorschlag: &str,
    endung: Option<&str>,
    flags: u32,
) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut puffer = [0u16; 1024];
    for (z, c) in puffer.iter_mut().zip(vorschlag.encode_utf16()) {
        *z = c;
    }
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let titel = breit(titel);
    let endung = endung.map(breit);
    unsafe {
        let mut d: OPENFILENAMEW = std::mem::zeroed();
        d.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        d.hwndOwner = eigenes_fenster();
        d.lpstrFilter = filter.as_ptr();
        d.lpstrFile = puffer.as_mut_ptr();
        d.nMaxFile = puffer.len() as u32;
        d.lpstrTitle = titel.as_ptr();
        d.lpstrDefExt = endung.as_ref().map_or(null(), |e| e.as_ptr());
        d.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | flags;
        let ok = if speichern { GetSaveFileNameW(&mut d) } else { GetOpenFileNameW(&mut d) };
        if ok == 0 {
            return None;
        }
    }
    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(0);
    (laenge > 0).then(|| String::from_utf16_lossy(&puffer[..laenge]))
}

// ── Fensterlage merken ──────────────────────────────────────
//
// Gespeichert wird in %APPDATA%\Quiver\fenster.txt (eine Zeile: links oben rechts unten maximiert).
// Direkt über Windows (Get/SetWindowPlacement) statt egui, weil Windows dabei gleich alles richtig
// macht: verschiedene Skalierungen pro Bildschirm, maximiert, und wenn der Bildschirm von damals
// nicht mehr da ist, holt es das Fenster auf einen sichtbaren.

fn lage_datei() -> PathBuf {
    config::config_pfad().with_file_name("fenster.txt")
}

/// Unser eigenes Fenster (am Titel erkennbar — es gibt nur eins)
fn eigenes_fenster() -> HWND {
    let titel = breit(TITEL);
    unsafe { FindWindowW(null(), titel.as_ptr()) }
}

/// Fenster an die gemerkte Stelle setzen (gibt's noch keine, bleibt es in der Mitte)
pub fn lage_wiederherstellen() {
    let Ok(text) = std::fs::read_to_string(lage_datei()) else { return };
    let z: Vec<i32> = text.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    let [links, oben, rechts, unten, maximiert] = z[..] else { return };
    if rechts - links < 200 || unten - oben < 150 {
        return; // kaputte Werte → lieber Standard
    }
    let fenster = eigenes_fenster();
    if fenster.is_null() {
        return;
    }
    unsafe {
        let mut lage: WINDOWPLACEMENT = std::mem::zeroed();
        lage.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        lage.showCmd = (if maximiert == 1 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }) as u32;
        lage.rcNormalPosition = RECT { left: links, top: oben, right: rechts, bottom: unten };
        SetWindowPlacement(fenster, &lage);
    }
}

/// Aktuelle Lage in die Datei schreiben
pub fn lage_merken() {
    let fenster = eigenes_fenster();
    if fenster.is_null() {
        return;
    }
    unsafe {
        let mut lage: WINDOWPLACEMENT = std::mem::zeroed();
        lage.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(fenster, &mut lage) == 0 {
            return;
        }
        // Minimiert geschlossen? Dann zählt, wie es vorher war
        let befehl = lage.showCmd as i32;
        let maximiert =
            befehl == SW_SHOWMAXIMIZED || (befehl == SW_SHOWMINIMIZED && lage.flags & WPF_RESTORETOMAXIMIZED != 0);
        let r = lage.rcNormalPosition;
        let text = format!("{} {} {} {} {}\n", r.left, r.top, r.right, r.bottom, maximiert as i32);
        let _ = std::fs::write(lage_datei(), text);
    }
}
