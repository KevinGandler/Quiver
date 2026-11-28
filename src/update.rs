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
    pub version: String, // z. B. "0.14.0"
    pub link: String,    // Download-Seite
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
    let pfad: Vec<u16> = format!("/repos/{REPO}/releases/latest").encode_utf16().chain(std::iter::once(0)).collect();
    let kopf: Vec<u16> = "Accept: application/vnd.github+json\r\n".encode_utf16().collect();
    unsafe {
        let sitzung = WinHttpOpen(w!("Quiver-Updatepruefung"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        if sitzung.is_null() {
            return None;
        }
        // Höchstens 10 Sekunden auf eine Antwort warten
        WinHttpSetTimeouts(sitzung, 10_000, 10_000, 10_000, 10_000);
        let mut ergebnis = None;
        let verbindung = WinHttpConnect(sitzung, w!("api.github.com"), 443, 0);
        if !verbindung.is_null() {
            let anfrage = WinHttpOpenRequest(verbindung, w!("GET"), pfad.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
            if !anfrage.is_null() {
                if WinHttpSendRequest(anfrage, kopf.as_ptr(), kopf.len() as u32, null(), 0, 0, 0) != 0
                    && WinHttpReceiveResponse(anfrage, null_mut()) != 0
                    && status(anfrage) == 200
                {
                    ergebnis = lesen(anfrage);
                }
                WinHttpCloseHandle(anfrage);
            }
            WinHttpCloseHandle(verbindung);
        }
        WinHttpCloseHandle(sitzung);
        ergebnis
    }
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
unsafe fn lesen(anfrage: *mut c_void) -> Option<String> {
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
        if daten.len() > 2 * 1024 * 1024 {
            return None;
        }
    }
    String::from_utf8(daten).ok()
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
    Some(NeueVersion { version, link })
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
        let j = r#"{"url":"x","html_url":"https://github.com/a/b/releases/tag/v0.14.0","id":1,"tag_name":"v0.14.0"}"#;
        let v = auswerten(j).unwrap();
        assert_eq!(v.version, "0.14.0");
        assert!(v.link.ends_with("v0.14.0"));
    }
}
