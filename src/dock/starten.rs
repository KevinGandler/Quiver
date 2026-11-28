// dock/starten.rs — Programme starten (auch als Admin), Speicherort öffnen, Icon-Datei wählen.

use super::*;

/// Arbeitsordner für eine App: der Ordner der EXE, falls es ihn gibt
pub(super) fn arbeitsordner(pfad: &str) -> Option<Vec<u16>> {
    let ordner = Path::new(pfad).parent()?;
    ordner.is_dir().then(|| breit(&ordner.to_string_lossy()))
}

/// Startet eine App (EXE, Verknüpfung, Ordner, Store-App ... alles, was Windows "öffnen" kann).
pub(super) fn starte_app(pfad: &str) {
    // Gibt's die Datei nicht mehr (z. B. App hat sich in einen neuen Versions-Ordner
    // aktualisiert)? Dann die neue Version suchen und im Dock gleich mit ausbessern.
    if pfad.contains(":\\") && !Path::new(pfad).exists() {
        if let Some(neu) = icons::pfad_reparieren(pfad) {
            mit_zustand(|z| {
                pfade_ersetzen(z, pfad, &neu);
                speichern(z);
            });
            starte_mit(&neu, None, false);
            return;
        }
    }
    starte_mit(pfad, None, false);
}

/// Einen alten Pfad in allen Docks durch einen neuen ersetzen (Icon + "läuft"-Erkennung neu)
pub(super) fn pfade_ersetzen(z: &mut Zustand, alt: &str, neu: &str) {
    for dock in z.docks.iter_mut() {
        let mut geaendert = false;
        for app in dock.apps.iter_mut().filter(|a| a.eintrag.pfad.eq_ignore_ascii_case(alt)) {
            app.eintrag.pfad = neu.to_string();
            app.ziel = laufend::ziel_von(neu);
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
pub(super) fn starte_mit(pfad: &str, argumente: Option<&str>, als_admin: bool) {
    let pfad_w = breit(pfad);
    let argumente_w = argumente.map(breit);
    let ordner = arbeitsordner(pfad);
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
    }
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
    let filter: Vec<u16> =
        "Bilder & Icons\0*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.exe;*.dll\0Alle Dateien\0*.*\0\0".encode_utf16().collect();
    let titel = breit("Eigenes Icon wählen");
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
