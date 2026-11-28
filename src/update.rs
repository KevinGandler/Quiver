// update.rs — Schaut auf GitHub nach, ob es eine neuere Quiver-Version gibt.
//
// Ablauf: Einmal kurz nach dem Start und dann einmal am Tag fragt ein Hintergrund-Thread
// (damit das Dock nie hängt) bei GitHub nach dem neuesten "Release". Ist dessen Versionsnummer
// höher als unsere, merken wir sie uns und schicken dem Steuerfenster eine Nachricht.
// Das zeigt dann eine Windows-Benachrichtigung und einen Eintrag im Tray-Menü.
//
// Für die Internet-Anfrage nehmen wir "WinHTTP" — das ist in Windows eingebaut, Quiver braucht
// dafür keine zusätzliche Bibliothek.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::w;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Wo Quiver auf GitHub liegt (Besitzer/Projekt)
pub const REPO: &str = "KevinGandler/quiver";

/// Nachricht ans Steuerfenster: "Es gibt ein Update"
pub const WM_UPDATE: u32 = WM_APP + 4; // +1..+3 benutzt dock.rs schon

/// Eine gefundene neuere Version
#[derive(Clone)]
pub struct NeueVersion {
    pub version: String,          // z. B. "0.14.0"
    pub link: String,             // Download-Seite
    pub datei: Option<String>,    // direkter Download-Link zur quiver.exe (für automatisches Update)
}

static GEFUNDEN: Mutex<Option<NeueVersion>> = Mutex::new(None);

/// Die zuletzt gefundene neuere Version (falls es eine gibt)
pub fn gefunden() -> Option<NeueVersion> {
    GEFUNDEN.lock().ok()?.clone()
}

/// Ergebnis einer Prüfung
#[derive(Clone)]
pub enum Stand {
    /// Läuft noch
    Pruefe,
    /// Wir haben die neueste Version
    Aktuell,
    /// Es gibt eine neuere
    Neu(NeueVersion),
    /// GitHub nicht erreichbar (kein Internet, ...)
    Fehler,
}

/// Jetzt prüfen und auf die Antwort warten (darum nur in einem eigenen Thread aufrufen!)
pub fn jetzt_pruefen() -> Stand {
    match github_fragen().and_then(|antwort| auswerten(&antwort)) {
        Some(neu) if ist_neuer(&neu.version, env!("CARGO_PKG_VERSION")) => Stand::Neu(neu),
        Some(_) => Stand::Aktuell,
        None => Stand::Fehler,
    }
}

/// Download-Seite im Browser öffnen (nur GitHub-Links — niemals etwas anderes aus der Antwort)
pub fn seite_oeffnen(neu: &NeueVersion) {
    if neu.link.starts_with("https://github.com/") {
        let _ = std::process::Command::new("explorer").arg(&neu.link).spawn();
    }
}

/// Im Hintergrund prüfen. Meldet sich per WM_UPDATE beim Steuerfenster, wenn es etwas Neues gibt.
pub fn pruefen(steuer: HWND) {
    let steuer = steuer as isize; // Fenster-Handle als Zahl, damit es in den Thread darf
    std::thread::spawn(move || {
        let Some(antwort) = github_fragen() else { return };
        let Some(neu) = auswerten(&antwort) else { return };
        if !ist_neuer(&neu.version, env!("CARGO_PKG_VERSION")) {
            return;
        }
        let schon_gemeldet = GEFUNDEN.lock().ok().and_then(|g| g.as_ref().map(|v| v.version == neu.version)).unwrap_or(false);
        if let Ok(mut g) = GEFUNDEN.lock() {
            *g = Some(neu);
        }
        if !schon_gemeldet {
            unsafe {
                PostMessageW(steuer as HWND, WM_UPDATE, 0, 0);
            }
        }
    });
}

/// Fragt die GitHub-Schnittstelle nach dem neuesten Release. Gibt den Text der Antwort zurück.
fn github_fragen() -> Option<String> {
    let daten = holen(&format!("https://api.github.com/repos/{REPO}/releases/latest"), 2 * 1024 * 1024, |_| {})?;
    String::from_utf8(daten).ok()
}

/// Lädt eine https-Adresse herunter (folgt Weiterleitungen). `max`: höchstens so viele Bytes.
/// `fortschritt` bekommt laufend den Anteil 0.0–1.0 (falls die Größe bekannt ist).
fn holen(url: &str, max: usize, fortschritt: impl Fn(f32)) -> Option<Vec<u8>> {
    let rest = url.strip_prefix("https://")?;
    let (host, pfad) = rest.split_at(rest.find('/')?);
    let breit = |t: &str| t.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (host_w, pfad_w) = (breit(host), breit(pfad));
    let kopf: Vec<u16> = "Accept: application/vnd.github+json\r\n".encode_utf16().collect();
    unsafe {
        let sitzung = WinHttpOpen(w!("Quiver-Update"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        if sitzung.is_null() {
            return None;
        }
        // Höchstens 15 Sekunden auf eine Antwort warten
        WinHttpSetTimeouts(sitzung, 15_000, 15_000, 15_000, 15_000);
        let mut ergebnis = None;
        let verbindung = WinHttpConnect(sitzung, host_w.as_ptr(), 443, 0);
        if !verbindung.is_null() {
            let anfrage = WinHttpOpenRequest(verbindung, w!("GET"), pfad_w.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
            if !anfrage.is_null() {
                let api = host.starts_with("api.");
                let (k, kl) = if api { (kopf.as_ptr(), kopf.len() as u32) } else { (null(), 0) };
                if WinHttpSendRequest(anfrage, k, kl, null(), 0, 0, 0) != 0
                    && WinHttpReceiveResponse(anfrage, null_mut()) != 0
                    && status(anfrage) == 200
                {
                    ergebnis = lesen(anfrage, max, laenge(anfrage), &fortschritt);
                }
                WinHttpCloseHandle(anfrage);
            }
            WinHttpCloseHandle(verbindung);
        }
        WinHttpCloseHandle(sitzung);
        ergebnis
    }
}

/// Größe der Antwort laut Server (0 = unbekannt)
unsafe fn laenge(anfrage: *mut c_void) -> u32 {
    let mut zahl: u32 = 0;
    let mut groesse: u32 = 4;
    WinHttpQueryHeaders(
        anfrage,
        WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
        null(),
        &mut zahl as *mut u32 as *mut c_void,
        &mut groesse,
        null_mut(),
    );
    zahl
}

/// HTTP-Status der Antwort (200 = ok, 404 = gibt's nicht ...)
unsafe fn status(anfrage: *mut c_void) -> u32 {
    let mut code: u32 = 0;
    let mut groesse: u32 = 4;
    WinHttpQueryHeaders(
        anfrage,
        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
        null(),
        &mut code as *mut u32 as *mut c_void,
        &mut groesse,
        null_mut(),
    );
    code
}

/// Die ganze Antwort einlesen (höchstens 2 MB)
unsafe fn lesen(anfrage: *mut c_void, max: usize, gesamt: u32, fortschritt: &impl Fn(f32)) -> Option<Vec<u8>> {
    let mut daten: Vec<u8> = Vec::new();
    let mut puffer = [0u8; 8192];
    loop {
        let mut gelesen: u32 = 0;
        if WinHttpReadData(anfrage, puffer.as_mut_ptr() as *mut c_void, puffer.len() as u32, &mut gelesen) == 0 {
            return None;
        }
        if gelesen == 0 {
            break;
        }
        daten.extend_from_slice(&puffer[..gelesen as usize]);
        if daten.len() > max {
            return None;
        }
        if gesamt > 0 {
            fortschritt((daten.len() as f32 / gesamt as f32).min(1.0));
        }
    }
    Some(daten)
}

/// Holt "tag_name" (Version) und "html_url" (Download-Seite) aus der Antwort.
/// Die Antwort ist JSON — wir brauchen nur zwei Werte, darum suchen wir sie einfach im Text.
fn auswerten(json: &str) -> Option<NeueVersion> {
    let wert = |schluessel: &str| -> Option<String> {
        let start = json.find(&format!("\"{schluessel}\""))?;
        let rest = &json[start + schluessel.len() + 2..];
        let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
        Some(rest[..rest.find('"')?].to_string())
    };
    let version = wert("tag_name")?.trim_start_matches(['v', 'V']).to_string();
    let link = wert("html_url").unwrap_or_else(|| format!("https://github.com/{REPO}/releases/latest"));
    // Die angehängte quiver.exe (nur aus UNSEREM Projekt — nie etwas anderes herunterladen)
    let erlaubt = format!("https://github.com/{REPO}/releases/download/").to_lowercase();
    let datei = json
        .match_indices("\"browser_download_url\"")
        .filter_map(|(i, _)| {
            let rest = json[i + 22..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .find(|u| u.to_lowercase().starts_with(&erlaubt) && u.to_lowercase().ends_with(".exe"));
    Some(NeueVersion { version, link, datei })
}

/// Ist Version `a` neuer als `b`? ("0.14.0" > "0.13.2", "1.0" > "0.99")
fn ist_neuer(a: &str, b: &str) -> bool {
    let zahlen = |v: &str| -> Vec<u32> { v.split(['.', '-', '+']).map_while(|t| t.parse().ok()).collect() };
    let (mut za, mut zb) = (zahlen(a), zahlen(b));
    let n = za.len().max(zb.len());
    za.resize(n, 0);
    zb.resize(n, 0);
    za > zb
}

// ── Automatisch installieren ───────────────────────────────
//
// 1. Neue quiver.exe herunterladen → "quiver.exe.neu" (im selben Ordner)
// 2. Prüfen, ob es wirklich ein Windows-Programm ist
// 3. Die laufende quiver.exe in "quiver.exe.alt" umbenennen (das erlaubt Windows auch während
//    sie läuft) und die neue an ihre Stelle setzen
// 4. Die NEUE quiver.exe mit "--nach-update" starten: Sie beendet das alte Quiver, räumt
//    "quiver.exe.alt" weg, startet das Dock und öffnet die Einstellungen wieder.

/// Update herunterladen und einsetzen. Blockiert (in einem eigenen Thread aufrufen!).
/// `fortschritt` bekommt 0.0–1.0 beim Herunterladen.
pub fn installieren(neu: &NeueVersion, fortschritt: impl Fn(f32)) -> Result<(), String> {
    let url = neu.datei.as_ref().ok_or("Im Release ist keine quiver.exe angehängt")?;
    let exe = std::env::current_exe().map_err(|_| "Programmpfad unbekannt")?;
    let neu_datei = exe.with_extension("exe.neu");
    let alt_datei = exe.with_extension("exe.alt");

    let daten = holen(url, 80 * 1024 * 1024, fortschritt).ok_or("Download fehlgeschlagen")?;
    // Ein Windows-Programm beginnt immer mit "MZ" — sonst ist etwas schiefgelaufen
    if daten.len() < 100 * 1024 || !daten.starts_with(b"MZ") {
        return Err("Die heruntergeladene Datei ist kein gültiges Programm".into());
    }
    std::fs::write(&neu_datei, &daten).map_err(|_| "Keine Schreibrechte im Programmordner")?;

    let _ = std::fs::remove_file(&alt_datei); // Rest von einem früheren Update
    std::fs::rename(&exe, &alt_datei).map_err(|_| {
        let _ = std::fs::remove_file(&neu_datei);
        "quiver.exe konnte nicht ersetzt werden"
    })?;
    if std::fs::rename(&neu_datei, &exe).is_err() {
        let _ = std::fs::rename(&alt_datei, &exe); // zurück wie vorher
        return Err("quiver.exe konnte nicht ersetzt werden".into());
    }
    std::process::Command::new(&exe).arg("--nach-update").spawn().map_err(|_| "Neue Version startet nicht")?;
    Ok(())
}

/// Läuft in der NEUEN Version ("--nach-update"): altes Quiver beenden + aufräumen
pub fn nach_update_aufraeumen() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, WM_CLOSE};
    let klasse: Vec<u16> = crate::dock::STEUER_KLASSE.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let steuer = FindWindowW(klasse.as_ptr(), null());
        if !steuer.is_null() {
            PostMessageW(steuer, WM_CLOSE, 0, 0);
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if FindWindowW(klasse.as_ptr(), null()).is_null() {
                    break;
                }
            }
        }
    }
    // Die alte EXE löschen, sobald sie niemand mehr benutzt (ein paar Versuche)
    if let Ok(exe) = std::env::current_exe() {
        let alt = exe.with_extension("exe.alt");
        for _ in 0..30 {
            if !alt.exists() || std::fs::remove_file(&alt).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
}

/// Beim normalen Start: Reste von einem Update wegräumen (falls das Löschen damals nicht ging)
pub fn reste_wegraeumen() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.alt"));
        let _ = std::fs::remove_file(exe.with_extension("exe.neu"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versionen() {
        assert!(ist_neuer("0.14.0", "0.13.1"));
        assert!(ist_neuer("1.0", "0.99.9"));
        assert!(!ist_neuer("0.13.1", "0.13.1"));
        assert!(!ist_neuer("0.9.0", "0.13.0"));
    }

    #[test]
    fn json_lesen() {
        let j = r#"{"url":"x","html_url":"https://github.com/a/b/releases/tag/v0.14.0","id":1,"tag_name":"v0.14.0",
            "assets":[{"browser_download_url": "https://evil.example/quiver.exe"},
                      {"browser_download_url":"https://github.com/KevinGandler/quiver/releases/download/v0.14.0/quiver.exe"}]}"#;
        let v = auswerten(j).unwrap();
        assert_eq!(v.version, "0.14.0");
        assert!(v.link.ends_with("v0.14.0"));
        assert_eq!(v.datei.as_deref(), Some("https://github.com/KevinGandler/quiver/releases/download/v0.14.0/quiver.exe"));
    }
}
