// autostart.rs — Quiver beim Windows-Start automatisch starten.
//
// Genau wie andere Programme: ein Eintrag in der Registry unter
//   HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run
// "Current User" heißt: nur für dein Konto, keine Admin-Rechte nötig.
// Du siehst den Eintrag auch im Task-Manager unter "Autostart-Apps".

use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const PFAD: *const u16 = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: *const u16 = w!("Quiver");

/// Den Run-Schlüssel öffnen
fn oeffnen(rechte: u32) -> Option<HKEY> {
    let mut schluessel: HKEY = null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PFAD, 0, rechte, &mut schluessel) };
    (ok == 0).then_some(schluessel)
}

/// Ist Quiver im Autostart eingetragen?
pub fn ist_an() -> bool {
    let Some(schluessel) = oeffnen(KEY_QUERY_VALUE) else { return false };
    let mut groesse = 0u32;
    let ok = unsafe { RegQueryValueExW(schluessel, NAME, null(), null_mut(), null_mut(), &mut groesse) };
    unsafe {
        RegCloseKey(schluessel);
    }
    ok == 0
}

/// Autostart ein- oder ausschalten. Gibt `true` zurück, wenn es geklappt hat.
pub fn setzen(an: bool) -> bool {
    let Some(schluessel) = oeffnen(KEY_SET_VALUE) else { return false };
    let ok = if an {
        // Pfad zu genau dieser quiver.exe, in Anführungszeichen (falls Leerzeichen drin sind)
        let Ok(exe) = std::env::current_exe() else {
            unsafe { RegCloseKey(schluessel) };
            return false;
        };
        let text: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegSetValueExW(schluessel, NAME, 0, REG_SZ, text.as_ptr() as *const u8, (text.len() * 2) as u32) == 0 }
    } else {
        let ergebnis = unsafe { RegDeleteValueW(schluessel, NAME) };
        ergebnis == 0 || ergebnis == 2 // 2 = war gar nicht eingetragen → auch gut
    };
    unsafe {
        RegCloseKey(schluessel);
    }
    ok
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
