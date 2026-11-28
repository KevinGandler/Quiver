// installation.rs — Quiver bei Windows als "installiertes Programm" eintragen und wieder entfernen.
//
// Quiver braucht keinen Installer: Die EXE läuft einfach. Damit es trotzdem in den
// Windows-Einstellungen unter "Apps → Installierte Apps" auftaucht (zum Deinstallieren),
// trägt es sich beim Start selbst in die Registry ein:
//   HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Quiver
// "Current User" heißt: nur für dein Konto, keine Admin-Rechte nötig.
//
// Klickt man dort auf "Deinstallieren", startet Windows "quiver.exe --deinstallieren".

use std::ptr::null_mut;
use windows_sys::w;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_SZ,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MessageBoxW, PostMessageW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, WM_CLOSE,
};

const SCHLUESSEL: *const u16 = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Quiver");

fn breit(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Quiver als installierte App eintragen (bei jedem Start — so stimmen Pfad und Version immer)
pub fn registrieren() {
    // Mit dem Installer installiert? Dann kümmert der sich um den Apps-Eintrag. Unseren eigenen
    // (von früher) entfernen, sonst stünde Quiver doppelt in der Liste.
    if crate::update::ist_installiert() {
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, SCHLUESSEL);
        }
        return;
    }
    // Eine Test-Version (z. B. aus target\release), während Quiver richtig installiert ist →
    // den Eintrag nicht auf die Test-Version umbiegen
    if crate::update::installierte_kopie_vorhanden() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let ordner = exe.parent().map(|o| o.display().to_string()).unwrap_or_default();
    let exe = exe.display().to_string();
    let groesse_kb = std::fs::metadata(&exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);

    unsafe {
        let mut schluessel: HKEY = null_mut();
        // Öffnen — oder anlegen, falls es den Schlüssel noch nicht gibt
        let ok = RegCreateKeyW(HKEY_CURRENT_USER, SCHLUESSEL, &mut schluessel);
        if ok != 0 {
            return;
        }
        let text = |name: &str, wert: &str| {
            let (n, w) = (breit(name), breit(wert));
            RegSetValueExW(schluessel, n.as_ptr(), 0, REG_SZ, w.as_ptr() as *const u8, (w.len() * 2) as u32);
        };
        let zahl = |name: &str, wert: u32| {
            let n = breit(name);
            RegSetValueExW(schluessel, n.as_ptr(), 0, REG_DWORD, &wert as *const u32 as *const u8, 4);
        };
        text("DisplayName", "Quiver");
        text("DisplayVersion", env!("CARGO_PKG_VERSION"));
        text("Publisher", "Kevin Gandler");
        text("DisplayIcon", &format!("{exe},0"));
        text("InstallLocation", &ordner);
        text("UninstallString", &format!("\"{exe}\" --deinstallieren"));
        text("URLInfoAbout", "https://github.com/KevinGandler/quiver");
        text("HelpLink", "https://github.com/KevinGandler/quiver/issues");
        zahl("EstimatedSize", groesse_kb);
        zahl("NoModify", 1);
        zahl("NoRepair", 1);
        RegCloseKey(schluessel);
    }
}

/// "quiver.exe --deinstallieren": nachfragen, dann alles entfernen
pub fn deinstallieren() {
    unsafe {
        let frage = breit(
            "Quiver wirklich deinstallieren?\n\n\
             Das Dock wird beendet. Autostart, alle Docks und Einstellungen werden entfernt \
             und quiver.exe wird gelöscht.\n\n\
             Verknüpfungen auf deinem Desktop und deine Programme bleiben erhalten.",
        );
        if MessageBoxW(null_mut(), frage.as_ptr(), w!("Quiver deinstallieren"), MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }

        // 1) Laufendes Quiver beenden (das schließt auch ein offenes Einstellungsfenster)
        let klasse = breit(crate::dock::STEUER_KLASSE);
        let steuer = FindWindowW(klasse.as_ptr(), std::ptr::null());
        if !steuer.is_null() {
            PostMessageW(steuer, WM_CLOSE, 0, 0);
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if FindWindowW(klasse.as_ptr(), std::ptr::null()).is_null() {
                    break;
                }
            }
        }

        // 2) Autostart + Eintrag bei den installierten Apps entfernen
        crate::autostart::entfernen();
        RegDeleteTreeW(HKEY_CURRENT_USER, SCHLUESSEL);

        // 3) Einstellungen, Icon-Zwischenspeicher, Protokolle löschen (%APPDATA%\Quiver)
        if let Some(ordner) = crate::config::config_pfad().parent() {
            let _ = std::fs::remove_dir_all(ordner);
        }

        // 4) Die EXE selbst. Ein laufendes Programm kann sich nicht selbst löschen — darum
        //    erledigt das ein unsichtbares Kommandozeilen-Fenster, 2 Sekunden nachdem wir weg sind.
        if let Ok(exe) = std::env::current_exe() {
            let mut befehl = std::process::Command::new("cmd.exe");
            befehl.args(["/c", "ping", "127.0.0.1", "-n", "3", ">", "nul", "&", "del", "/f", "/q"]).arg(&exe);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                befehl.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: kein schwarzes Fenster
            }
            let _ = befehl.spawn();
        }

        MessageBoxW(
            null_mut(),
            w!("Quiver wurde entfernt. Danke fürs Ausprobieren!"),
            w!("Quiver"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
