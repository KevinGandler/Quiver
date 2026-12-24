// Kein schwarzes Konsolenfenster im Release-Build (beim Testen mit `cargo run` bleibt es da,
// damit du Fehlermeldungen siehst).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Unsere eigenen Dateien ("Module") bekannt machen — grob nach Aufgabe sortiert:

// Das Dock selbst
mod anim; // Federn für alle Animationen
mod dock; // Fenster, Maus, Malen, Menüs (Ordner dock/)
mod effekte; // einstellbare Animationen + Formen (Trennlinie, Lauf-Anzeige) für alle Docks
mod fensterbild; // Vorschau der offenen Fenster beim Drüberfahren
mod hdr; // HDR der Monitore ein-/ausschalten (HDR-Schalter im Dock)
mod lage; // Wo sitzt ein Dock? Bildschirme, Position, Größe
mod lautstaerke; // Lautstärke-Regler: kleine Karte neben einem Dock
mod medien; // Was Windows gerade abspielt (Titel, Cover, Position) + Pause/Weiter/Zurück
mod menue; // dunkle Rechtsklick-Menüs
mod nummer; // App per Nummer starten (kleines Fenster zum Eintippen)
mod player; // Musik-Player: eigene Karte neben einem Dock
mod render; // Software-Maler (Pixel, Formen, Icons)
mod schrift; // Text malen
mod stapel; // Ordner-Stapel (Inhalt neben dem Icon aufklappen)
mod tipp; // Namensschild über einem Icon
mod zuletzt; // zuletzt geöffnete Dateien fürs Rechtsklick-Menü

// Apps & Icons
mod ablage; // Drag & Drop mit Windows (Explorer, Desktop)
mod icons; // Icons holen, verkleinern, zwischenspeichern
mod laufend; // Läuft eine App gerade? (Fenster, Steam)

// Einstellungen & Daten
mod config; // config.toml lesen/schreiben
mod einstellungen; // Einstellungsfenster (Ordner einstellungen/: Theme, Bausteine, Seiten, Vorschau)
mod logo; // das Quiver-Logo
mod neuigkeiten; // "Was ist neu" (Texte in neuigkeiten.toml)
mod sicherung; // Sicherungen mit Icons + Verknüpfungen, frühere Stände
mod sprache; // Übersetzungen (Texte im Code sind deutsch, sprachen/*.toml übersetzen sie)

// Windows-Anbindung
mod autostart; // Autostart an/aus
mod installation; // Eintrag in "Apps & Features", Deinstallieren
mod kuerzel; // globale Tastenkürzel
mod ton; // Lautstärke von Windows lesen und einstellen
mod tray; // Symbol neben der Uhr
mod update; // nach Updates schauen und installieren

use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::Ole::OleInitialize;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, WM_QUIT,
};

fn main() {
    // Früher hieß das Programm "KevDock" bzw. "Hafen" → alte Einstellungen einmalig übernehmen
    config::alte_daten_uebernehmen();
    absturz_protokoll_einrichten();

    // Mit "--einstellungen" gestartet? Dann NUR das Einstellungsfenster zeigen.
    let argumente: Vec<String> = std::env::args().collect();
    if argumente.iter().any(|a| a == "--einstellungen") {
        einstellungen::starte(argumente.iter().any(|a| a == "--erststart"));
        return;
    }
    // "--hinweis": kleines Fenster "Was ist neu" oder "Quiver ist abgestürzt"
    if argumente.iter().any(|a| a == "--hinweis") {
        einstellungen::hinweis();
        return;
    }
    // "--autostart an|aus": kommt vom Installer (Häkchen "Mit Windows starten")
    if let Some(i) = argumente.iter().position(|a| a == "--autostart") {
        autostart::setzen(argumente.get(i + 1).map(String::as_str) == Some("an"));
        return;
    }
    // "--deinstallieren": kommt aus den Windows-Einstellungen (Apps → Deinstallieren)
    if argumente.iter().any(|a| a == "--deinstallieren") {
        installation::deinstallieren();
        return;
    }
    // "--datei-umbenennen <pfad>": Datei aus einem Ordner-Stapel umbenennen
    if argumente.get(1).map(String::as_str) == Some("--datei-umbenennen") {
        if let Some(pfad) = argumente.get(2) {
            einstellungen::datei_umbenennen(pfad.clone());
        }
        return;
    }
    // "--umbenennen <dock> <pfad>": kleiner Dialog zum Umbenennen einer App
    if argumente.get(1).map(String::as_str) == Some("--umbenennen") {
        if let (Some(dock), Some(pfad)) = (argumente.get(2).and_then(|d| d.parse().ok()), argumente.get(3)) {
            einstellungen::umbenennen(dock, pfad.clone());
        }
        return;
    }

    // Gerade automatisch aktualisiert? Dann das alte Quiver beenden und aufräumen —
    // danach ganz normal starten und die Einstellungen wieder öffnen.
    let nach_update = argumente.iter().any(|a| a == "--nach-update");
    if nach_update {
        update::nach_update_aufraeumen();
        // Noch die alte Art (nur die EXE)? Dann jetzt einmalig richtig installieren
        if update::zum_installer_umsteigen() {
            return; // der Installer übernimmt und startet danach die installierte Version
        }
        update::alte_exe_wegraeumen();
    } else {
        update::reste_wegraeumen();
    }

    // Läuft Quiver schon? Dann statt eines zweiten Docks die Einstellungen öffnen.
    if dock::laeuft_schon() {
        dock::oeffne_einstellungen();
        return;
    }

    unsafe {
        // Windows sagen: "Ich kümmere mich selbst um Skalierung (125 %, 150 % ...)".
        // Sonst wird das Dock auf hochauflösenden Bildschirmen unscharf hochgezogen.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // COM/OLE einschalten — brauchen die Explorer-Funktionen (Icons) und Drag & Drop
        OleInitialize(std::ptr::null());
    }

    // Alter Autostart-Eintrag ("KevDock" / "Hafen") → auf Quiver umstellen
    autostart::alten_eintrag_umziehen();
    // In der Autostart-Liste (Task-Manager) immer sichtbar sein — an oder aus
    autostart::beim_start();
    // In Windows als installierte App eintragen (Einstellungen → Apps → Deinstallieren)
    installation::registrieren();

    // Noch keine Config? Dann ist das der allererste Start → danach die Ersteinrichtung zeigen
    let erster_start = !config::config_pfad().exists();

    // Steuerfenster, Tray-Icon und alle Docks starten
    if let Err(fehler) = dock::starte() {
        eprintln!("Dock konnte nicht erstellt werden: {fehler}");
        return;
    }
    if nach_update {
        std::thread::sleep(std::time::Duration::from_millis(300)); // altes Fenster ist sicher zu
    }
    if erster_start {
        neuigkeiten::gesehen_merken(); // für neue Nutzer ist alles neu
        dock::fenster_starten(&["--einstellungen", "--erststart"]);
    } else if absturz_datei().exists() || !neuigkeiten::ungesehen().is_empty() {
        dock::fenster_starten(&["--hinweis"]);
    } else if nach_update {
        dock::oeffne_einstellungen();
    }
    // Den Stand von jetzt merken — so kommst du zurück, wenn beim Umbauen etwas schiefgeht
    if let Some(c) = config::lade_vorhanden().filter(|_| !erster_start) {
        sicherung::stand_merken(&c);
    }

    // Die Nachrichten-Schleife: das Herz jedes Windows-Programms. Zwei Betriebsarten:
    //  - Ruhe:      GetMessageW SCHLÄFT, bis Windows etwas meldet → 0 % CPU.
    //  - Animation: Nachrichten abarbeiten, ein Bild malen, dann mit DwmFlush auf die nächste
    //               Bildschirm-Aktualisierung warten → genau so flüssig wie dein Monitor (60–240 Hz).
    unsafe {
        let mut nachricht: MSG = std::mem::zeroed();
        loop {
            if dock::braucht_bild() || player::braucht_bild() || lautstaerke::braucht_bild() {
                while PeekMessageW(&mut nachricht, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if nachricht.message == WM_QUIT {
                        return;
                    }
                    TranslateMessage(&nachricht);
                    DispatchMessageW(&nachricht);
                }
                dock::naechstes_bild();
                player::bild();
                lautstaerke::bild(); // nach dem Player: reiht sich dahinter ein
                if DwmFlush() < 0 {
                    std::thread::sleep(std::time::Duration::from_millis(8)); // Notlösung ohne DWM
                }
            } else {
                if GetMessageW(&mut nachricht, null_mut(), 0, 0) <= 0 {
                    return;
                }
                TranslateMessage(&nachricht);
                DispatchMessageW(&nachricht); // leitet die Nachricht an dock::fenster_ereignis weiter
            }
        }
    }
}

/// Stürzt Quiver ab, schreiben wir vorher noch auf, was passiert ist:
/// %APPDATA%\Quiver\absturz.log  (die neuesten Einträge stehen unten)
///
/// Dazu dasselbe in `absturz_datei()`: Liegt die beim nächsten Start da, fragt Quiver, ob du den
/// Fehler melden willst.
fn absturz_protokoll_einrichten() {
    let vorher = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let datei = config::config_pfad().with_file_name("absturz.log");
        let zeit = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let text = format!("[{zeit}] Quiver {} ist abgestürzt: {info}\n", env!("CARGO_PKG_VERSION"));
        if let Some(ordner) = datei.parent() {
            let _ = std::fs::create_dir_all(ordner);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&datei) {
            use std::io::Write;
            let _ = f.write_all(text.as_bytes());
        }
        let _ = std::fs::write(absturz_datei(), &text);
        vorher(info); // die normale Fehlermeldung trotzdem noch ausgeben
    }));
}

/// Der letzte Absturz, von dem du noch nichts weißt
pub fn absturz_datei() -> std::path::PathBuf {
    config::config_pfad().with_file_name("absturz.neu")
}
