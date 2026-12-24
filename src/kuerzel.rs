// kuerzel.rs — frei wählbare Tastenkürzel.
//
// In der Config stehen sie als Text ("Ctrl+Alt+D"), damit man sie lesen und ändern kann.
// Windows bekommt sie als globale Tastenkürzel (gelten überall, auch wenn Quiver nicht vorne ist).

use crate::sprache::tr;
use windows_sys::w;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetPropW, SetPropW};

/// Alle Docks ein- und ausblenden (Win+Alt+D ist unter Windows 11 schon für den Kalender belegt)
pub const STANDARD_DOCKS: &str = "Ctrl+Alt+D";
/// App per Nummer starten
pub const STANDARD_NUMMER: &str = "Ctrl+Alt+W";

/// Nummern, unter denen Windows die Kürzel meldet (WM_HOTKEY)
pub const DOCKS: usize = 1;
pub const NUMMER: usize = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Kuerzel {
    pub strg: bool,
    pub alt: bool,
    pub umschalt: bool,
    taste: u16, // Windows-Tastencode
}

impl Kuerzel {
    /// `taste`: "A"–"Z", "0"–"9", "F1"–"F12" oder "Space"
    pub fn neu(strg: bool, alt: bool, umschalt: bool, taste: &str) -> Option<Self> {
        let code = match taste.as_bytes() {
            [z] if z.is_ascii_uppercase() || z.is_ascii_digit() => *z as u16,
            b"Space" => 0x20,
            [b'F', ..] => match taste[1..].parse::<u16>() {
                Ok(n @ 1..=12) => 0x6F + n,
                _ => return None,
            },
            _ => return None,
        };
        Some(Kuerzel { strg, alt, umschalt, taste: code })
    }

    pub fn lesen(text: &str) -> Option<Self> {
        let (mut strg, mut alt, mut umschalt) = (false, false, false);
        let mut teile: Vec<&str> = text.split('+').map(str::trim).collect();
        let taste = teile.pop()?;
        for teil in teile {
            match teil {
                "Ctrl" => strg = true,
                "Alt" => alt = true,
                "Shift" => umschalt = true,
                _ => return None,
            }
        }
        Self::neu(strg, alt, umschalt, taste).filter(|k| k.erlaubt())
    }

    /// Ein globales Kürzel nimmt die Tasten ALLEN Programmen weg — Strg+C oder ein einzelner
    /// Buchstabe wären eine Katastrophe. Darum zwei Zusatztasten (bei F1–F12 reicht eine).
    pub fn erlaubt(&self) -> bool {
        let zusatz = self.strg as u8 + self.alt as u8 + self.umschalt as u8;
        // Alt+F4 & Co. gehören Windows
        zusatz >= 2 || (zusatz == 1 && !self.alt && (0x70..=0x7B).contains(&self.taste))
    }

    fn teile(&self, strg: &str, umschalt: &str, leertaste: &str) -> Vec<String> {
        let mut t = Vec::new();
        for (an, name) in [(self.strg, strg), (self.alt, "Alt"), (self.umschalt, umschalt)] {
            if an {
                t.push(name.to_string());
            }
        }
        t.push(match self.taste {
            0x20 => leertaste.to_string(),
            f @ 0x70..=0x7B => format!("F{}", f - 0x6F),
            z => (z as u8 as char).to_string(),
        });
        t
    }

    /// So steht es in der Config
    pub fn text(&self) -> String {
        self.teile("Ctrl", "Shift", "Space").join("+")
    }

    /// So sieht man es im Fenster
    pub fn anzeige(&self) -> String {
        self.teile(tr("Strg"), tr("Umschalt"), tr("Leertaste")).join(" + ")
    }

    /// Bei Windows anmelden. `false` = ein anderes Programm hat es schon.
    fn anmelden(&self, fenster: HWND, nummer: usize) -> bool {
        let mut m = MOD_NOREPEAT;
        for (an, zusatz) in [(self.strg, MOD_CONTROL), (self.alt, MOD_ALT), (self.umschalt, MOD_SHIFT)] {
            if an {
                m |= zusatz;
            }
        }
        unsafe { RegisterHotKey(fenster, nummer as i32, m, self.taste as u32) != 0 }
    }

    /// Ist es noch frei? (kurz anmelden und gleich wieder abmelden)
    pub fn frei(&self) -> bool {
        let keins = std::ptr::null_mut();
        let ok = self.anmelden(keins, 0x51);
        if ok {
            unsafe { UnregisterHotKey(keins, 0x51) };
        }
        ok
    }
}

/// Kürzel aus der Config anmelden (für das Steuerfenster). Welche davon ein anderes Programm hat,
/// merken wir uns am Fenster — dort liest es das Einstellungsfenster (ein eigener Prozess).
pub fn anwenden(steuer: HWND, a: &crate::config::Allgemein) {
    let mut belegt = 0;
    let liste = [(DOCKS, a.tastenkuerzel, &a.kuerzel_docks), (NUMMER, a.nummer_start, &a.kuerzel_nummer)];
    unsafe {
        for (nummer, ..) in liste {
            UnregisterHotKey(steuer, nummer as i32);
        }
        for (nummer, an, text) in liste {
            if an && Kuerzel::lesen(text).is_some_and(|k| !k.anmelden(steuer, nummer)) {
                belegt |= 1usize << nummer;
            }
        }
        SetPropW(steuer, w!("QuiverBelegt"), belegt as _);
    }
}

/// Hat ein anderes Programm dieses Kürzel? (`steuer`: Steuerfenster des laufenden Quiver)
pub fn belegt(steuer: HWND, nummer: usize) -> bool {
    unsafe { GetPropW(steuer, w!("QuiverBelegt")) as usize & (1 << nummer) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hin_und_zurueck() {
        for t in [STANDARD_DOCKS, STANDARD_NUMMER, "Ctrl+Shift+Space", "Ctrl+F12", "Alt+Shift+7"] {
            assert_eq!(Kuerzel::lesen(t).unwrap().text(), t);
        }
        // Zu gefährlich oder Unsinn
        for t in ["Ctrl+C", "A", "F5", "Alt+F4", "Ctrl+Alt+F13", "Ctrl+Alt+Ä", "Ctrl+Alt+", "Win+Alt+D", ""] {
            assert!(Kuerzel::lesen(t).is_none(), "{t}");
        }
    }
}
