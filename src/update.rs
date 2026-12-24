// update.rs — Schaut auf GitHub nach, ob es eine neuere Quiver-Version gibt.
//
// Ablauf: Einmal kurz nach dem Start und dann einmal am Tag fragt ein Hintergrund-Thread
// (damit das Dock nie hängt) bei GitHub nach dem neuesten "Release". Ist dessen Versionsnummer
// höher als unsere, merken wir sie uns und schicken dem Steuerfenster eine Nachricht.
// Das zeigt dann eine Windows-Benachrichtigung und einen Eintrag im Tray-Menü.
//
// Für die Internet-Anfrage nehmen wir "WinHTTP" — das ist in Windows eingebaut, Quiver braucht
// dafür keine zusätzliche Bibliothek.

use crate::sprache::tr;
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
pub const WM_UPDATE: u32 = WM_APP + 4; // +1..+3 und +5 benutzt das Dock (dock/mod.rs, dock/papierkorb.rs)

/// Eine gefundene neuere Version
#[derive(Clone)]
pub struct NeueVersion {
    pub version: String,       // z. B. "0.14.0"
    pub link: String,          // Download-Seite
    pub datei: Option<String>, // direkter Download-Link zur quiver.exe (ohne Installer)
    pub setup: Option<String>, // direkter Download-Link zum Installer QuiverSetup.exe
    summen: Option<String>,    // Link zu SHA256SUMS.txt (Prüfsummen der beiden, legt GitHub beim Bauen dazu)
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
        let schon_gemeldet =
            GEFUNDEN.lock().ok().and_then(|g| g.as_ref().map(|v| v.version == neu.version)).unwrap_or(false);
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
    let (host_w, pfad_w) = (crate::icons::breit(host), crate::icons::breit(pfad));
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
            let anfrage =
                WinHttpOpenRequest(verbindung, w!("GET"), pfad_w.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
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
    // Abgebrochene Übertragung: nie eine halbe EXE annehmen
    vollstaendig(daten.len(), gesamt).then_some(daten)
}

/// `gesamt`: Größe laut Server (0 = unbekannt)
fn vollstaendig(gelesen: usize, gesamt: u32) -> bool {
    gesamt == 0 || gelesen == gesamt as usize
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
    let dateien: Vec<String> = json
        .match_indices("\"browser_download_url\"")
        .filter_map(|(i, _)| {
            let rest = json[i + 22..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .filter(|u| u.to_lowercase().starts_with(&erlaubt))
        .collect();
    let name = |u: &String| u.rsplit('/').next().unwrap_or("").to_lowercase();
    let setup = dateien.iter().find(|u| name(u).contains("setup") && name(u).ends_with(".exe")).cloned();
    let datei = dateien.iter().find(|u| name(u) == "quiver.exe").cloned();
    let summen = dateien.iter().find(|u| name(u) == "sha256sums.txt").cloned();
    Some(NeueVersion { version, link, datei, setup, summen })
}

/// Ist Version `a` neuer als `b`? ("0.14.0" > "0.13.2", "1.0" > "0.99")
pub fn ist_neuer(a: &str, b: &str) -> bool {
    let zahlen = |v: &str| -> Vec<u32> { v.split(['.', '-', '+']).map_while(|t| t.parse().ok()).collect() };
    let (mut za, mut zb) = (zahlen(a), zahlen(b));
    let n = za.len().max(zb.len());
    za.resize(n, 0);
    zb.resize(n, 0);
    za > zb
}

// ── Automatisch installieren ───────────────────────────────
//
// Es gibt zwei Arten, wie Quiver auf dem PC liegt:
//   • INSTALLIERT (mit QuiverSetup.exe): Im Programmordner liegt auch "unins000.exe".
//     Update = neuen Installer herunterladen und unsichtbar ausführen. Der beendet Quiver,
//     tauscht die Dateien und startet Quiver mit "--nach-update" wieder.
//   • NUR DIE EXE (ältere Versionen / zum Ausprobieren): Liegt irgendwo allein.
//     Gibt es im Release einen Installer, wird Quiver beim Update gleich richtig installiert
//     (die alte EXE räumt die neue Version danach weg). Sonst wie früher: EXE austauschen.

/// Wurde Quiver mit dem Installer installiert?
pub fn ist_installiert() -> bool {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|o| o.join("unins000.exe").exists())).unwrap_or(false)
}

/// Gibt es irgendwo eine installierte Kopie? (Dann soll z. B. eine Test-Version aus
/// "target\release" nicht den Autostart oder den Apps-Eintrag auf sich umbiegen.)
pub fn installierte_kopie_vorhanden() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    installiert_in(HKEY_CURRENT_USER).is_some() || installiert_in(HKEY_LOCAL_MACHINE).is_some()
}

/// Ordner der installierten Kopie laut Installer: HKEY_CURRENT_USER = "nur für mich",
/// HKEY_LOCAL_MACHINE = "für alle Benutzer". None = so nicht installiert.
fn installiert_in(wurzel: windows_sys::Win32::System::Registry::HKEY) -> Option<String> {
    registry_text(
        wurzel,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{2E1DD8B0-F4AC-49BD-B785-14E6D43295C3}_is1",
        "InstallLocation",
    )
}

/// Einen Text (REG_SZ) aus der Registry lesen
pub fn registry_text(
    wurzel: windows_sys::Win32::System::Registry::HKEY,
    schluessel: &str,
    wert: &str,
) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let (s, w) = (crate::icons::breit(schluessel), crate::icons::breit(wert));
    let mut puffer = [0u16; 1024];
    let mut bytes = std::mem::size_of_val(&puffer) as u32;
    let ok = unsafe {
        RegGetValueW(
            wurzel,
            s.as_ptr(),
            w.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            puffer.as_mut_ptr() as *mut c_void,
            &mut bytes,
        )
    };
    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(puffer.len());
    (ok == 0).then(|| String::from_utf16_lossy(&puffer[..laenge]))
}

/// Muss das Update "nur für mich" installieren? Der Installer behandelt die beiden Arten als zwei
/// getrennte Programme — die falsche Art gäbe eine zweite Kopie. Gibt es schon beide, zählt die,
/// die gerade läuft (`exe_ordner`).
fn nur_fuer_mich(fuer_mich: Option<&str>, fuer_alle: bool, exe_ordner: &str) -> bool {
    let kurz = |p: &str| p.trim_end_matches('\\').to_lowercase();
    fuer_mich.is_some_and(|ordner| !fuer_alle || kurz(ordner) == kurz(exe_ordner))
}

/// Hier merkt sich eine nur-EXE-Version, wo sie lag — die installierte Version löscht sie dann
fn alte_exe_vermerk() -> std::path::PathBuf {
    crate::config::config_pfad().with_file_name("alte_exe.txt")
}

/// Update herunterladen und einsetzen. Blockiert (in einem eigenen Thread aufrufen!).
/// `fortschritt` bekommt 0.0–1.0 beim Herunterladen.
pub fn installieren(neu: &NeueVersion, fortschritt: impl Fn(f32)) -> Result<(), String> {
    let installiert = ist_installiert();
    if let Some(setup) = &neu.setup {
        return mit_installer(neu, setup, installiert, fortschritt);
    }
    if installiert {
        return Err(tr("Im Release ist kein Installer angehängt").into());
    }
    exe_austauschen(neu, fortschritt)
}

/// Herunterladen und mit der Prüfsumme aus dem Release vergleichen. Stimmt sie nicht (oder fehlt
/// sie), wird NICHTS ausgeführt — der Download war kaputt oder jemand hat daran gedreht.
fn holen_geprueft(neu: &NeueVersion, url: &str, fortschritt: impl Fn(f32)) -> Result<Vec<u8>, String> {
    let summen = neu.summen.as_ref().and_then(|u| holen(u, 64 * 1024, |_| {})).ok_or(tr("Prüfsumme fehlt"))?;
    let soll = pruefsumme_von(&String::from_utf8_lossy(&summen), url).ok_or(tr("Prüfsumme fehlt"))?;
    let daten = holen(url, 120 * 1024 * 1024, fortschritt).ok_or(tr("Download fehlgeschlagen"))?;
    if sha256(&daten).as_deref() != Some(&soll) {
        return Err(tr("Die Prüfsumme stimmt nicht").into());
    }
    Ok(daten)
}

/// Prüfsumme der Datei hinter `url` aus SHA256SUMS.txt ("<64 Hex-Zeichen>  <Name>" pro Zeile)
fn pruefsumme_von(summen: &str, url: &str) -> Option<String> {
    let datei = url.rsplit('/').next()?;
    summen.lines().find_map(|zeile| {
        let (summe, name) = zeile.trim_start_matches('\u{feff}').split_once(char::is_whitespace)?;
        let gueltig = summe.len() == 64 && summe.bytes().all(|z| z.is_ascii_hexdigit());
        (gueltig && name.trim().trim_start_matches('*').eq_ignore_ascii_case(datei)).then(|| summe.to_lowercase())
    })
}

/// SHA-256 als Hex-Text (rechnet Windows aus)
fn sha256(daten: &[u8]) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut summe = [0u8; 32];
    let ok = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            daten.as_ptr(),
            u32::try_from(daten.len()).ok()?,
            summe.as_mut_ptr(),
            32,
        )
    };
    (ok == 0).then(|| summe.iter().map(|b| format!("{b:02x}")).collect())
}

/// Neuen Installer herunterladen und unsichtbar ausführen
fn mit_installer(neu: &NeueVersion, url: &str, installiert: bool, fortschritt: impl Fn(f32)) -> Result<(), String> {
    let daten = holen_geprueft(neu, url, fortschritt)?;
    if daten.len() < 100 * 1024 || !daten.starts_with(b"MZ") {
        return Err(tr("Der heruntergeladene Installer ist ungültig").into());
    }
    let setup = std::env::temp_dir().join("QuiverSetup.exe");
    std::fs::write(&setup, &daten).map_err(|_| tr("Installer konnte nicht gespeichert werden"))?;

    // Nur-EXE-Version, die jetzt richtig installiert wird: merken, wo sie liegt (zum Aufräumen)
    if !installiert {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::write(alte_exe_vermerk(), exe.display().to_string());
        }
    }
    // Wie bisher installiert: "nur für mich" bleibt so. Sonst (und beim Umstieg von der reinen
    // EXE) in den Programme-Ordner — dafür fragt Windows einmal nach Admin-Rechten.
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let ordner = std::env::current_exe().ok().and_then(|e| e.parent().map(|o| o.display().to_string()));
    let fuer_alle = installiert_in(HKEY_LOCAL_MACHINE).is_some();
    let fuer_mich = installiert_in(HKEY_CURRENT_USER);
    let modus = if installiert && nur_fuer_mich(fuer_mich.as_deref(), fuer_alle, &ordner.unwrap_or_default()) {
        "/CURRENTUSER"
    } else {
        "/ALLUSERS"
    };
    std::process::Command::new(&setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", modus])
        .spawn()
        .map_err(|_| tr("Installer startet nicht"))?;
    Ok(())
}

/// Alter Weg (ohne Installer): quiver.exe direkt austauschen
fn exe_austauschen(neu: &NeueVersion, fortschritt: impl Fn(f32)) -> Result<(), String> {
    let url = neu.datei.as_ref().ok_or(tr("Im Release ist keine quiver.exe angehängt"))?;
    let exe = std::env::current_exe().map_err(|_| tr("Programmpfad unbekannt"))?;
    let neu_datei = exe.with_extension("exe.neu");
    let alt_datei = exe.with_extension("exe.alt");

    let daten = holen_geprueft(neu, url, fortschritt)?;
    // Ein Windows-Programm beginnt immer mit "MZ" — sonst ist etwas schiefgelaufen
    if daten.len() < 100 * 1024 || !daten.starts_with(b"MZ") {
        return Err(tr("Die heruntergeladene Datei ist kein gültiges Programm").into());
    }
    std::fs::write(&neu_datei, &daten).map_err(|_| tr("Keine Schreibrechte im Programmordner"))?;

    let _ = std::fs::remove_file(&alt_datei); // Rest von einem früheren Update
    std::fs::rename(&exe, &alt_datei).map_err(|_| {
        let _ = std::fs::remove_file(&neu_datei);
        tr("quiver.exe konnte nicht ersetzt werden")
    })?;
    if std::fs::rename(&neu_datei, &exe).is_err() {
        let _ = std::fs::rename(&alt_datei, &exe); // zurück wie vorher
        return Err(tr("quiver.exe konnte nicht ersetzt werden").into());
    }
    std::process::Command::new(&exe).arg("--nach-update").spawn().map_err(|_| tr("Neue Version startet nicht"))?;
    Ok(())
}

/// Umstieg: Eine nur-EXE-Version wurde gerade (vom alten Update-Weg) auf diese Version
/// gebracht. Gibt es einen Installer, installieren wir uns jetzt richtig.
/// `true` = Installer läuft, dieses Programm soll sich beenden.
pub fn zum_installer_umsteigen() -> bool {
    if ist_installiert() {
        return false;
    }
    let Some(neueste) = github_fragen().and_then(|a| auswerten(&a)) else { return false };
    match &neueste.setup {
        Some(setup) => mit_installer(&neueste, setup, false, |_| {}).is_ok(),
        None => false,
    }
}

/// In der installierten Version nach einem Umstieg: die alte, lose quiver.exe wegräumen
pub fn alte_exe_wegraeumen() {
    let vermerk = alte_exe_vermerk();
    let Ok(alt) = std::fs::read_to_string(&vermerk) else { return };
    let alt = std::path::PathBuf::from(alt.trim());
    let selbst = std::env::current_exe().ok();
    if alt.exists() && Some(&alt) != selbst.as_ref() {
        for _ in 0..30 {
            if std::fs::remove_file(&alt).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let _ = std::fs::remove_file(alt.with_extension("exe.alt"));
    }
    let _ = std::fs::remove_file(vermerk);
}

/// Läuft in der NEUEN Version ("--nach-update"): altes Quiver beenden + aufräumen
pub fn nach_update_aufraeumen() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, WM_CLOSE};
    let klasse = crate::icons::breit(crate::dock::STEUER_KLASSE);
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
    fn halbe_downloads() {
        assert!(vollstaendig(10, 10));
        assert!(vollstaendig(10, 0)); // Größe unbekannt
        assert!(!vollstaendig(9, 10));
    }

    #[test]
    fn update_behaelt_die_installationsart() {
        let mein = r"C:\Users\k\AppData\Local\Programs\Quiver";
        assert!(nur_fuer_mich(Some(mein), false, mein));
        assert!(!nur_fuer_mich(None, true, r"E:\Programme\Quiver")); // für alle, eigener Pfad
        assert!(nur_fuer_mich(Some(r"C:\Users\k\AppData\Local\Programs\Quiver\"), true, mein)); // beide da
        assert!(!nur_fuer_mich(Some(mein), true, r"E:\Programme\Quiver"));
    }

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
        assert_eq!(
            v.datei.as_deref(),
            Some("https://github.com/KevinGandler/quiver/releases/download/v0.14.0/quiver.exe")
        );
        assert_eq!(v.setup, None);
        let j2 = r#"{"tag_name":"v1.0.0","assets":[
            {"browser_download_url":"https://github.com/KevinGandler/quiver/releases/download/v1.0.0/quiver.exe"},
            {"browser_download_url":"https://github.com/KevinGandler/quiver/releases/download/v1.0.0/QuiverSetup.exe"}]}"#;
        let v2 = auswerten(j2).unwrap();
        assert!(v2.setup.as_deref().unwrap().ends_with("QuiverSetup.exe"));
        assert!(v2.datei.as_deref().unwrap().ends_with("/quiver.exe"));
        assert!(v2.summen.is_none());
        let v3 = auswerten(&j2.replace("QuiverSetup.exe", "SHA256SUMS.txt")).unwrap();
        assert!(v3.summen.is_some() && v3.setup.is_none());
    }

    #[test]
    fn pruefsummen() {
        let (a, b) = ("A".repeat(64), "b".repeat(64));
        let text = format!("\u{feff}{a}  quiver.exe\r\n{b}  QuiverSetup.exe\r\n");
        assert_eq!(pruefsumme_von(&text, "https://x/v1/quiver.exe"), Some(a.to_lowercase()));
        assert_eq!(pruefsumme_von(&text, "https://x/v1/QuiverSetup.exe"), Some(b));
        assert_eq!(pruefsumme_von(&text, "https://x/v1/anderes.exe"), None);
        assert_eq!(pruefsumme_von("abc  quiver.exe", "https://x/quiver.exe"), None);
    }

    #[cfg(windows)]
    #[test]
    fn sha256_von_windows() {
        let soll = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256(b"abc").as_deref(), Some(soll));
    }
}
