// dock/starten.rs — Programme starten (auch als Admin), Speicherort öffnen, Icon-Datei wählen.

use super::*;
use crate::sprache::tr;

/// Arbeitsordner für eine App: der Ordner der EXE, falls es ihn gibt
pub(super) fn arbeitsordner(pfad: &str) -> Option<String> {
    // Verknüpfungen bringen ihren eigenen Arbeitsordner mit — den dürfen wir nicht
    // überschreiben (sonst starten manche Launcher, z. B. Riot/Valorant, einfach nicht)
    let klein = pfad.to_lowercase();
    if klein.ends_with(".lnk") || klein.ends_with(".url") {
        return None;
    }
    let ordner = Path::new(pfad).parent()?;
    ordner.is_dir().then(|| ordner.to_string_lossy().into_owned())
}

/// Startet eine App (EXE, Verknüpfung, Ordner, Store-App ... alles, was Windows "öffnen" kann).
/// `false` = ließ sich nicht starten (z. B. Datei gelöscht).
pub(super) fn starte_app(pfad: &str) -> bool {
    if pfad.contains(":\\") && !Path::new(pfad).exists() {
        // Verknüpfung gelöscht (z. B. das Desktop-Icon)? Dann unsere Sicherheitskopie nehmen.
        if let Some(kopie) = kopie_von(pfad).filter(|k| k.is_file()) {
            return starte_mit(&kopie.to_string_lossy(), None, false);
        }
        // App hat sich in einen neuen Versions-Ordner aktualisiert? Dann die neue Version suchen
        // und im Dock gleich mit ausbessern.
        if let Some(neu) = icons::pfad_reparieren(pfad) {
            mit_zustand(|z| {
                pfade_ersetzen(z, pfad, &neu);
                speichern(z);
            });
            return starte_mit(&neu, None, false);
        }
    }
    starte_mit(pfad, None, false)
}

// ── Sicherheitskopien von Verknüpfungen ─────────────────────
// Zieht man eine Verknüpfung (z. B. vom Desktop) ins Dock und löscht danach das Original,
// würde der Klick ins Leere gehen. Darum legt Quiver von jeder Verknüpfung im Dock eine Kopie
// in %APPDATA%\Quiver\Verknuepfungen an. Gestartet wird trotzdem das Original, solange es da ist
// (Programme aktualisieren ihre Verknüpfungen manchmal) — die Kopie springt nur ein, wenn es fehlt.

/// Wo die Kopie einer Verknüpfung liegt (nur für .lnk und .url)
pub(crate) fn kopie_von(pfad: &str) -> Option<PathBuf> {
    let klein = pfad.to_lowercase();
    if !(klein.ends_with(".lnk") || klein.ends_with(".url")) {
        return None;
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    klein.hash(&mut h);
    let name = pfad.rsplit(['\\', '/']).next().filter(|n| !n.is_empty())?;
    // Hash vorne dran: zwei gleichnamige Verknüpfungen aus verschiedenen Ordnern kommen sich nicht in die Quere
    Some(config::config_pfad().with_file_name("Verknuepfungen").join(format!("{:08x} {name}", h.finish() as u32)))
}

/// Die Verknüpfung selbst — oder unsere Sicherheitskopie, wenn das Original gelöscht ist
pub(crate) fn original_oder_kopie(pfad: &str) -> PathBuf {
    let original = PathBuf::from(pfad);
    if original.exists() {
        return original;
    }
    kopie_von(pfad).filter(|k| k.is_file()).unwrap_or(original)
}

/// Was beim Rausziehen aus dem Dock übergeben wird: das Original — oder, wenn das gelöscht ist,
/// unsere Sicherheitskopie unter dem ursprünglichen Namen (damit auf dem Desktop wieder
/// "VALORANT.lnk" landet und nicht "a1b2c3d4 VALORANT.lnk").
pub(super) fn zum_ziehen(pfad: &str) -> String {
    if Path::new(pfad).exists() {
        return pfad.to_string();
    }
    let Some(kopie) = kopie_von(pfad).filter(|k| k.is_file()) else { return pfad.to_string() };
    let Some(name) = pfad.rsplit(['\\', '/']).next().filter(|n| !n.is_empty()) else { return pfad.to_string() };
    let ordner = std::env::temp_dir().join("Quiver");
    let ziel = ordner.join(name);
    let _ = std::fs::create_dir_all(&ordner);
    match std::fs::copy(&kopie, &ziel) {
        Ok(_) => ziel.to_string_lossy().into_owned(),
        Err(_) => pfad.to_string(),
    }
}

/// Kopien löschen, zu denen es in keinem Dock mehr einen Eintrag gibt (App entfernt).
/// `pfade`: alle Einträge aller Docks.
pub(super) fn kopien_aufraeumen<'a>(pfade: impl Iterator<Item = &'a str>) {
    // Läuft Quiver gerade mit Ersatz-Docks, gehören die Kopien zu den echten — nicht anfassen
    if config::nur_lesen() {
        return;
    }
    let behalten: Vec<PathBuf> = pfade.filter_map(kopie_von).collect();
    let ordner = config::config_pfad().with_file_name("Verknuepfungen");
    let Ok(dateien) = std::fs::read_dir(&ordner) else { return };
    for datei in dateien.flatten() {
        let pfad = datei.path();
        // Windows-Dateinamen: groß/klein egal
        let gebraucht = behalten.iter().any(|b| b.to_string_lossy().eq_ignore_ascii_case(&pfad.to_string_lossy()));
        if !gebraucht && pfad.is_file() {
            let _ = std::fs::remove_file(&pfad);
        }
    }
}

/// Kopie anlegen bzw. auffrischen, falls das Original da ist und sich geändert hat
pub(super) fn verknuepfung_sichern(pfad: &str) {
    let Some(kopie) = kopie_von(pfad) else { return };
    let Ok(original) = std::fs::metadata(pfad) else { return };
    let veraltet = std::fs::metadata(&kopie)
        .map_or(true, |k| k.len() != original.len() || original.modified().ok() > k.modified().ok());
    if veraltet {
        if let Some(ordner) = kopie.parent() {
            let _ = std::fs::create_dir_all(ordner);
        }
        let _ = std::fs::copy(pfad, &kopie);
    }
}

/// Einen alten Pfad in allen Docks durch einen neuen ersetzen (Icon + "läuft"-Erkennung neu)
pub(super) fn pfade_ersetzen(z: &mut Zustand, alt: &str, neu: &str) {
    for dock in z.docks.iter_mut() {
        let mut geaendert = false;
        for app in dock.apps.iter_mut().filter(|a| a.eintrag.pfad.eq_ignore_ascii_case(alt)) {
            app.eintrag.pfad = neu.to_string();
            app.ziel = laufend::ziel_von(neu);
            app.ist_ordner = Path::new(neu).is_dir();
            app.geloescht = false;
            app.gross = icons::lade_fuer(&app.eintrag);
            app.normal = None;
            geaendert = true;
        }
        if geaendert {
            dock.skaliert_fuer = 0.0;
            dock.wecken();
        }
    }
}

/// Startet eine App — optional mit Dateien/Argumenten und optional als Administrator.
///
/// Normal startet der Explorer die App für uns (in einem eigenen Thread, damit das Dock nicht
/// hakt). Dann ist der Explorer ihr "Elternprozess" und der Task-Manager zeigt Steam & Co. nicht
/// mehr unter Quiver an. Als Admin starten wir weiter selbst (Windows fragt da sowieso nach).
pub(super) fn starte_mit(pfad: &str, argumente: Option<&str>, als_admin: bool) -> bool {
    if als_admin {
        return selbst_starten(pfad, argumente, true);
    }
    // Datei weg? Gleich melden (dann wackelt das Dock), statt es erst im Hintergrund zu merken
    if pfad.contains(":\\") && !Path::new(pfad).exists() {
        eprintln!("Konnte nicht gestartet werden (fehlt): {pfad}");
        return false;
    }
    let pfad = pfad.to_string();
    let argumente = argumente.map(str::to_string);
    std::thread::spawn(move || unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let ordner = arbeitsordner(&pfad);
        if !ueber_explorer::starten(&pfad, argumente.as_deref(), ordner.as_deref()) {
            selbst_starten(&pfad, argumente.as_deref(), false);
        }
        CoUninitialize();
    });
    true
}

/// Startet eine App direkt (Quiver wird ihr Elternprozess)
fn selbst_starten(pfad: &str, argumente: Option<&str>, als_admin: bool) -> bool {
    let pfad_w = breit(pfad);
    let argumente_w = argumente.map(breit);
    let ordner = arbeitsordner(pfad).map(|o| breit(&o));
    let ordner_zeiger = ordner.as_ref().map_or(null(), |o| o.as_ptr());
    let verb = if als_admin { w!("runas") } else { w!("open") };
    let ergebnis = unsafe {
        ShellExecuteW(
            null_mut(),
            verb,
            pfad_w.as_ptr(),
            argumente_w.as_ref().map_or(null(), |a| a.as_ptr()),
            ordner_zeiger,
            SW_SHOWNORMAL,
        )
    };
    if (ergebnis as isize) <= 32 {
        eprintln!("Konnte nicht gestartet werden: {pfad}");
        return false;
    }
    true
}

/// Explorer öffnen und die Datei darin markieren
pub(super) fn speicherort_oeffnen(pfad: &str) {
    let argumente = breit(&format!("/select,\"{pfad}\""));
    unsafe {
        ShellExecuteW(null_mut(), w!("open"), w!("explorer.exe"), argumente.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

/// Windows-Dialog "Datei öffnen" für ein eigenes Icon. Gibt den gewählten Pfad zurück.
pub(super) fn icon_datei_waehlen(besitzer: HWND) -> Option<String> {
    let mut puffer = [0u16; 1024];
    // Filter: Paare aus "Beschreibung" und "Muster", jeweils mit 0 getrennt, am Ende doppelt 0
    let filter: Vec<u16> = format!(
        "{}\0*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.exe;*.dll\0{}\0*.*\0\0",
        tr("Bilder & Icons"),
        tr("Alle Dateien")
    )
    .encode_utf16()
    .collect();
    let titel = breit(tr("Eigenes Icon wählen"));
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = besitzer;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = puffer.as_mut_ptr();
        dialog.nMaxFile = puffer.len() as u32;
        dialog.lpstrTitle = titel.as_ptr();
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(0);
    (laenge > 0).then(|| String::from_utf16_lossy(&puffer[..laenge]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kopien_eindeutig() {
        // Eigener %APPDATA% nur für diesen Test (alles in EINEM Test, weil Umgebungsvariablen
        // für alle Tests gleichzeitig gelten)
        let _sperre = crate::config::APPDATA_SPERRE.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("quiver_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("APPDATA", &tmp) };

        let a = kopie_von(r"C:\Users\k\Desktop\VALORANT.lnk").unwrap();
        let b = kopie_von(r"C:\Users\k\Downloads\VALORANT.lnk").unwrap();
        assert_ne!(a, b); // gleicher Name, anderer Ordner → andere Kopie
                          // Groß/klein egal (Windows-Dateinamen unterscheiden das nicht)
        let c = kopie_von(r"c:\users\k\desktop\valorant.lnk").unwrap();
        assert!(a.to_string_lossy().eq_ignore_ascii_case(&c.to_string_lossy()));
        assert!(a.to_string_lossy().ends_with("VALORANT.lnk"));
        assert!(kopie_von(r"C:\Spiele\spiel.exe").is_none()); // nur Verknüpfungen

        // Sichern + Aufräumen mit echten Dateien
        let eins = tmp.join("Eins.lnk");
        let zwei = tmp.join("Zwei.url");
        std::fs::write(&eins, b"eins").unwrap();
        std::fs::write(&zwei, b"zwei").unwrap();
        let (eins, zwei) = (eins.to_string_lossy().into_owned(), zwei.to_string_lossy().into_owned());
        verknuepfung_sichern(&eins);
        verknuepfung_sichern(&zwei);
        std::fs::remove_file(&eins).unwrap(); // Original gelöscht → Kopie bleibt, solange im Dock
        kopien_aufraeumen([eins.as_str(), zwei.as_str()].into_iter());
        assert!(kopie_von(&eins).unwrap().is_file());
        assert!(kopie_von(&zwei).unwrap().is_file());
        // Rausziehen: Original weg → Kopie mit dem alten Namen wird übergeben
        let gezogen = zum_ziehen(&eins);
        assert!(gezogen.ends_with("Eins.lnk") && gezogen != eins);
        assert_eq!(std::fs::read(&gezogen).unwrap(), b"eins");
        assert_eq!(zum_ziehen(&zwei), zwei); // Original noch da → das Original
        kopien_aufraeumen([zwei.as_str()].into_iter()); // "Eins" aus dem Dock entfernt
        assert!(!kopie_von(&eins).unwrap().exists());
        assert!(kopie_von(&zwei).unwrap().is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Desktop aufgeräumt, Verknüpfung weg → der Punkt unter dem Icon muss trotzdem gehen
    #[test]
    fn geloeschte_verknuepfung_wird_ueber_die_kopie_erkannt() {
        let _sperre = config::APPDATA_SPERRE.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("quiver_kopie_{}", std::process::id()));
        unsafe { std::env::set_var("APPDATA", &tmp) };
        let pfad = r"C:\weg\Spiel.url";
        assert!(matches!(laufend::ziel_von(pfad), Ziel::Unbekannt));
        let kopie = kopie_von(pfad).unwrap();
        std::fs::create_dir_all(kopie.parent().unwrap()).unwrap();
        std::fs::write(&kopie, "[InternetShortcut]\r\nURL=steam://rungameid/739630\r\n").unwrap();
        assert!(matches!(laufend::ziel_von(pfad), Ziel::Steam(739630)));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
