// dock/geloescht.rs — Programme erkennen, die es nicht mehr gibt (deinstalliert, Datei gelöscht).
//
// Ihr Icon zerfällt im Dock in Pixel und bekommt ein Warndreieck (icons::zerfallen). Quiver entfernt nie etwas von selbst: Ein
// Klick fragt nach, und ist das Programm wieder da, wird das Icon wieder normal.
//
// Nachgesehen wird beim Start und wenn die Maus aufs Dock kommt (höchstens einmal pro Minute), in
// einem eigenen Thread — ein schlafendes Laufwerk darf das Dock nicht aufhalten.
//
// Im Zweifel gilt ein Programm als vorhanden: Laufwerk abgesteckt, kein Zugriff, Webseite …

use super::*;
use crate::sprache::trf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Eigene Nachricht ans Steuerfenster: "Prüfung fertig, Ergebnis liegt in FEHLEN"
pub(super) const WM_GELOESCHT: u32 = WM_APP + 6;

static FEHLEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PRUEFT: AtomicBool = AtomicBool::new(false);

thread_local! {
    static ZULETZT: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Beim nächsten Mal sofort nachsehen, auch wenn die Minute noch nicht um ist (neue App im Dock)
pub(super) fn bald_wieder() {
    ZULETZT.with(|z| z.set(None));
}

/// Im Hintergrund nachsehen, welche Programme fehlen. Nicht aufrufen, solange der Zustand geliehen ist.
pub(super) fn nachsehen() {
    if ZULETZT.with(|z| z.get()).is_some_and(|t| t.elapsed().as_secs() < 60) || PRUEFT.swap(true, Ordering::AcqRel) {
        return;
    }
    ZULETZT.with(|z| z.set(Some(Instant::now())));
    let pfade: Vec<String> =
        mit_zustand(|z| z.docks.iter().flat_map(|d| d.apps.iter()).map(|a| a.eintrag.pfad.clone()).collect())
            .unwrap_or_default();
    let steuer = STEUER.with(|s| s.get()) as isize;
    std::thread::spawn(move || unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let fehlen = pfade.into_iter().filter(|p| fehlt(p)).collect();
        CoUninitialize();
        *FEHLEN.lock().unwrap_or_else(|e| e.into_inner()) = fehlen;
        PRUEFT.store(false, Ordering::Release);
        PostMessageW(steuer as HWND, WM_GELOESCHT, 0, 0);
    });
}

/// Ergebnis übernehmen: betroffene Icons zerfallen lassen bzw. wieder heil machen
pub(super) fn uebernehmen(z: &mut Zustand) {
    let fehlen = FEHLEN.lock().unwrap_or_else(|e| e.into_inner());
    for dock in z.docks.iter_mut() {
        for i in 0..dock.apps.len() {
            let app = &dock.apps[i];
            let weg = !app.laeuft && fehlen.contains(&app.eintrag.pfad);
            markieren(dock, i, weg);
        }
    }
}

fn markieren(dock: &mut Dock, i: usize, weg: bool) {
    if dock.apps[i].geloescht != weg {
        dock.apps[i].geloescht = weg;
        dock.skaliert_fuer = 0.0; // Icons neu machen
        dock.wecken();
    }
}

/// Klick auf ein zerfallenes Icon: inzwischen wieder da → `false` (normal starten).
/// Sonst fragen, ob es aus dem Dock soll.
pub(super) fn angeklickt(fenster: HWND, pfad: &str) -> bool {
    let finden = |d: &Dock| d.apps.iter().position(|a| a.eintrag.pfad == pfad && !a.wird_entfernt);
    if !fehlt(pfad) {
        mit_dock(fenster, |d| {
            if let Some(i) = finden(d) {
                markieren(d, i, false);
            }
        });
        return false;
    }
    let gefunden = mit_dock(fenster, |d| {
        d.wackeln = Some(Instant::now());
        d.wecken();
        finden(d).filter(|_| !d.e.gesperrt).map(|i| d.apps[i].eintrag.name.clone())
    });
    // Gesperrtes Dock: nichts entfernen, nur wackeln
    let Some(name) = gefunden.flatten() else { return true };
    let frage = breit(&trf("„{name}“ wurde nicht gefunden. Aus dem Dock entfernen?", &[("name", &name)]));
    let ja = unsafe {
        MessageBoxW(fenster, frage.as_ptr(), w!("Quiver"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
    };
    if ja {
        mit_dock(fenster, |d| {
            if let Some(i) = finden(d) {
                d.apps[i].wird_entfernt = true;
                d.wecken();
            }
        });
        mit_zustand(|z| speichern(z));
    }
    true
}

/// Gibt es das, was hinter einem Dock-Eintrag steckt, sicher nicht mehr?
fn fehlt(pfad: &str) -> bool {
    let klein = pfad.to_lowercase();
    if let Ziel::Steam(nummer) = laufend::ziel_von(pfad) {
        return laufend::steam_deinstalliert(nummer);
    }
    if klein.starts_with(r"shell:appsfolder\") {
        // Kennt Windows die App nicht mehr? (Gegenprobe: Der Ordner selbst muss lesbar sein.)
        return !ablage::shell_kennt(pfad) && ablage::shell_kennt("shell:AppsFolder");
    }
    if klein.ends_with(".lnk") || klein.ends_with(".url") {
        let datei = original_oder_kopie(pfad);
        if !datei.is_file() {
            return datei_fehlt(pfad);
        }
        // Die Verknüpfung ist da — aber auch das Programm dahinter?
        return klein.ends_with(".lnk")
            && laufend::verknuepfung_lesen(&datei.to_string_lossy()).is_some_and(|(ziel, _)| datei_fehlt(&ziel));
    }
    datei_fehlt(pfad)
}

/// Fehlt eine Datei (oder ein Ordner), obwohl das Laufwerk da ist?
fn datei_fehlt(pfad: &str) -> bool {
    let laufwerk_da = pfad.get(1..3) == Some(":\\") && Path::new(&pfad[..3]).exists();
    laufwerk_da && fehlt_sicher(Path::new(pfad)) && icons::pfad_reparieren(pfad).is_none()
}

/// "Kein Zugriff" zählt nicht als gelöscht
fn fehlt_sicher(pfad: &Path) -> bool {
    matches!(pfad.try_exists(), Ok(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn im_zweifel_nicht_geloescht() {
        // Unter Linux gibt es kein Laufwerk "C:\" → wie eine abgesteckte Platte: nie gelöscht
        for pfad in [
            r"C:\weg\app.exe",
            r"\\server\freigabe\app.exe",
            "---",
            "quiver:hdr",
            "shell:RecycleBinFolder",
            "https://example.com",
            "",
            "ä:\\x",
        ] {
            assert!(!fehlt(pfad), "{pfad}");
        }
        assert!(fehlt_sicher(Path::new("/gibt/es/nicht")));
        assert!(!fehlt_sicher(Path::new("/")));
    }
}
