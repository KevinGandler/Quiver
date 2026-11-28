// autostart.rs — Quiver beim Windows-Start automatisch starten.
//
// Genau wie andere Programme: ein Eintrag in der Registry unter
//   HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run
// "Current User" heißt: nur für dein Konto, keine Admin-Rechte nötig.
// Du siehst den Eintrag auch im Task-Manager unter "Autostart-Apps".

use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_SZ,
};

const PFAD: *const u16 = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: *const u16 = w!("Quiver");

/// Den Run-Schlüssel öffnen
fn oeffnen(rechte: u32) -> Option<HKEY> {
    let mut schluessel: HKEY = null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PFAD, 0, rechte, &mut schluessel) };
    (ok == 0).then_some(schluessel)
}

/// Hier merkt sich Windows, ob ein Autostart-Eintrag im Task-Manager deaktiviert wurde
const GENEHMIGT: *const u16 = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

/// Ist Quiver im Autostart eingetragen — und nicht im Task-Manager deaktiviert?
pub fn ist_an() -> bool {
    let Some(schluessel) = oeffnen(KEY_QUERY_VALUE) else { return false };
    let mut groesse = 0u32;
    let ok = unsafe { RegQueryValueExW(schluessel, NAME, null(), null_mut(), null_mut(), &mut groesse) };
    unsafe {
        RegCloseKey(schluessel);
    }
    ok == 0 && !im_taskmanager_aus()
}

/// Im Task-Manager unter "Autostart-Apps" deaktiviert? (Windows schreibt dann ein Byte
/// mit ungerader Zahl, z. B. 03 = aus, 02 = an.)
fn im_taskmanager_aus() -> bool {
    let mut schluessel: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, GENEHMIGT, 0, KEY_QUERY_VALUE, &mut schluessel) } != 0 {
        return false;
    }
    let mut daten = [0u8; 12];
    let mut groesse = daten.len() as u32;
    let ok = unsafe { RegQueryValueExW(schluessel, NAME, null(), null_mut(), daten.as_mut_ptr(), &mut groesse) };
    unsafe {
        RegCloseKey(schluessel);
    }
    ok == 0 && groesse > 0 && daten[0] & 1 == 1
}

/// Der Schalter, den auch der Task-Manager benutzt: 02 = an, 03 = aus
fn taskmanager_schalter(an: bool) {
    let mut schluessel: HKEY = null_mut();
    // Öffnen — oder anlegen, falls Windows den Schlüssel noch nie gebraucht hat
    if unsafe { RegCreateKeyW(HKEY_CURRENT_USER, GENEHMIGT, &mut schluessel) } != 0 {
        return;
    }
    let daten = [if an { 2u8 } else { 3u8 }, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    unsafe {
        RegSetValueExW(schluessel, NAME, 0, REG_BINARY, daten.as_ptr(), daten.len() as u32);
        RegCloseKey(schluessel);
    }
}

/// Ist Quiver überhaupt in der Autostart-Liste (egal ob an oder aus)?
fn eingetragen() -> bool {
    let Some(schluessel) = oeffnen(KEY_QUERY_VALUE) else { return false };
    let mut groesse = 0u32;
    let ok = unsafe { RegQueryValueExW(schluessel, NAME, null(), null_mut(), null_mut(), &mut groesse) };
    unsafe {
        RegCloseKey(schluessel);
    }
    ok == 0
}

/// Unseren Eintrag in die Autostart-Liste schreiben (Pfad zu genau dieser quiver.exe)
fn eintragen() -> bool {
    let Some(schluessel) = oeffnen(KEY_SET_VALUE) else { return false };
    let Ok(exe) = std::env::current_exe() else {
        unsafe { RegCloseKey(schluessel) };
        return false;
    };
    // In Anführungszeichen (falls Leerzeichen im Pfad sind)
    let text: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(std::iter::once(0)).collect();
    let ok = unsafe {
        RegSetValueExW(schluessel, NAME, 0, REG_SZ, text.as_ptr() as *const u8, (text.len() * 2) as u32) == 0
    };
    unsafe {
        RegCloseKey(schluessel);
    }
    ok
}

/// Autostart ein- oder ausschalten. Gibt `true` zurück, wenn es geklappt hat.
///
/// Quiver bleibt dabei IMMER in der Autostart-Liste stehen — nur der Schalter ändert sich.
/// So siehst du es auch im Task-Manager unter "Autostart-Apps" und kannst es dort ein- und
/// ausschalten. Beide Wege zeigen immer dasselbe an.
pub fn setzen(an: bool) -> bool {
    let ok = eintragen();
    taskmanager_schalter(an);
    ok
}

/// Beim Start: Pfad aktuell halten (falls quiver.exe verschoben wurde) und sicherstellen, dass
/// Quiver in der Autostart-Liste auftaucht. Neu eingetragen ist es erst mal AUS.
pub fn beim_start() {
    // Test-Version, während Quiver richtig installiert ist → Autostart nicht auf sie umbiegen
    if !crate::update::ist_installiert() && crate::update::installierte_kopie_vorhanden() {
        return;
    }
    if eingetragen() {
        eintragen(); // Pfad auffrischen — an/aus bleibt, wie es war
    } else {
        eintragen();
        taskmanager_schalter(false);
    }
}

/// Komplett aus der Autostart-Liste entfernen (beim Deinstallieren)
pub fn entfernen() {
    if let Some(schluessel) = oeffnen(KEY_SET_VALUE) {
        unsafe {
            RegDeleteValueW(schluessel, NAME);
            RegCloseKey(schluessel);
        }
    }
    let mut schluessel: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, GENEHMIGT, 0, KEY_SET_VALUE, &mut schluessel) } == 0 {
        unsafe {
            RegDeleteValueW(schluessel, NAME);
            RegCloseKey(schluessel);
        }
    }
}

/// Umzug von alten Namen: War noch ein Autostart-Eintrag "KevDock" oder "Hafen" da, wird er
/// durch unseren ersetzt (zeigt dann auf die neue quiver.exe).
pub fn alten_eintrag_umziehen() {
    let Some(schluessel) = oeffnen(KEY_QUERY_VALUE | KEY_SET_VALUE) else { return };
    let mut gefunden = false;
    for alt in [w!("KevDock"), w!("Hafen")] {
        let mut groesse = 0u32;
        if unsafe { RegQueryValueExW(schluessel, alt, null(), null_mut(), null_mut(), &mut groesse) } == 0 {
            unsafe {
                RegDeleteValueW(schluessel, alt);
            }
            gefunden = true;
        }
    }
    unsafe {
        RegCloseKey(schluessel);
    }
    if gefunden {
        setzen(true);
    }
}
