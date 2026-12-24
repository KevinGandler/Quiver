// nummer.rs — "App per Nummer starten": kleines Fenster zum Eintippen der Zahl.
//
// Die Nummern selbst stehen im Dock über den Icons, solange dieses Fenster offen ist (dock/maus.rs).
// Zahl tippen (auch mehrstellig, z. B. 25). 0,65 s nach der letzten Ziffer startet die App — oder
// sofort mit Enter. Rücktaste löscht, Esc oder ein Klick woandershin schließt.
//
// Ist es fertig, bekommt das Steuerfenster vom Dock die Nachricht WM_NUMMER.

use crate::dock::{self, Stil};
use crate::lage;
use crate::render::{klasse_anmelden, Bild, Farbe, Leinwand, Rechteck};
use crate::schrift::{self, TextMaske};
use crate::sprache::{tr, trf};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TIMER_FERTIG: usize = 1;
/// So lange nach der letzten Ziffer wird gestartet (wie bei der Fenster-Wahl)
const WARTEN_MS: u32 = 650;
/// Größe des Fensters (bei 100 % Windows-Skalierung)
const GROESSE: (f32, f32) = (210.0, 92.0);

struct Eingabe {
    fenster: HWND,
    steuer: HWND, // bekommt WM_NUMMER
    vorher: HWND, // dieses Fenster war davor aktiv → bekommt den Fokus zurück
    zahl: String,
    unbekannt: Option<String>, // diese Nummer gab es nicht
    pos: (i32, i32),
    s: f32,
    stil: (Farbe, Farbe, Farbe), // Schild, Akzent, Schrift
    bild: Bild,
}

thread_local! {
    static EINGABE: RefCell<Option<Eingabe>> = const { RefCell::new(None) };
}

fn mit<T>(f: impl FnOnce(&mut Eingabe) -> T) -> Option<T> {
    EINGABE.with(|e| e.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Fenster in der Mitte des Bildschirms zeigen, auf dem die Maus ist
pub fn oeffnen(stil: &Stil, steuer: HWND) -> bool {
    let schirm = lage::bildschirm_bei_maus();
    let (b, s) = (schirm.arbeit, schirm.s);
    let (breite, hoehe) = ((GROESSE.0 * s).ceil() as i32, (GROESSE.1 * s).ceil() as i32);
    let pos = (b.left + (b.right - b.left - breite) / 2, b.top + (b.bottom - b.top - hoehe) / 2);
    let Some(bild) = Bild::neu(breite, hoehe) else { return false };
    klasse_anmelden(w!("QuiverNummer"), Some(ereignis));
    unsafe {
        let fenster = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("QuiverNummer"),
            w!("Quiver"),
            WS_POPUP,
            pos.0,
            pos.1,
            breite,
            hoehe,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if fenster.is_null() {
            return false;
        }
        let stil = (Farbe { a: stil.schild.a.max(242), ..stil.schild }, stil.akzent, stil.schrift);
        let vorher = GetForegroundWindow();
        let neu = Eingabe { fenster, steuer, vorher, zahl: String::new(), unbekannt: None, pos, s, stil, bild };
        EINGABE.with(|e| *e.borrow_mut() = Some(neu));
        mit(malen);
        ShowWindow(fenster, SW_SHOWNOACTIVATE);
        SetForegroundWindow(fenster); // damit die Tasten hier ankommen
    }
    true
}

/// Ist das Fenster offen? Dann zu damit, ohne etwas zu starten.
pub fn schliessen() -> bool {
    fertig(0)
}

/// Fenster zu und dem Dock Bescheid geben: App Nummer `n` starten (0 = nichts)
fn fertig(n: usize) -> bool {
    // Erst herausnehmen: DestroyWindow meldet "Fokus weg" und landet sonst nochmal hier
    let Some(e) = EINGABE.with(|e| e.try_borrow_mut().ok()?.take()) else { return false };
    unsafe {
        if GetForegroundWindow() == e.fenster {
            SetForegroundWindow(e.vorher);
        }
        DestroyWindow(e.fenster); // (nimmt den Timer mit)
        PostMessageW(e.steuer, dock::WM_NUMMER, n, 0);
    }
    true
}

fn malen(e: &mut Eingabe) {
    let s = e.s;
    let (schild, akzent, schrift_farbe) = e.stil;
    let (breite, hoehe) = (e.bild.breite, e.bild.hoehe);
    let text = match (&e.unbekannt, e.zahl.parse().ok().and_then(dock::nummer_name)) {
        (_, Some(name)) => name,
        (Some(n), None) => trf("Nummer {nummer} gibt es nicht", &[("nummer", n)]),
        (None, None) => tr("Nummer der App eintippen").to_string(),
    };
    let zahl = if e.zahl.is_empty() { "–" } else { &e.zahl };
    let zahl_deck = if e.zahl.is_empty() { 0.4 } else { 1.0 };
    let zahl = schrift::maske(zahl, 38.0 * s, 600);
    let text = einzeilig(&text, 13.0 * s, breite - (24.0 * s) as i32);

    let pixel = e.bild.pixel_mut();
    let mut l = Leinwand { pixel: &mut *pixel, breite, hoehe };
    l.leeren_bis(breite, hoehe);
    let ganz = Rechteck { x: 0.0, y: 0.0, b: breite as f32, h: hoehe as f32 };
    l.abgerundet(ganz, 14.0 * s, 1.0 * s, schild, Farbe { a: 90, ..akzent });
    let farbe = [schrift_farbe.r as u32, schrift_farbe.g as u32, schrift_farbe.b as u32];
    for (m, y, deck) in [(&zahl, 36.0, zahl_deck), (&text, 72.0, 0.75)] {
        let (x, y) = ((breite - m.breite) / 2, (y * s) as i32 - m.hoehe / 2);
        m.malen(pixel, breite, hoehe, x, y, farbe, deck);
    }

    unsafe {
        let schirm = GetDC(null_mut());
        let position = POINT { x: e.pos.0, y: e.pos.1 };
        let groesse = SIZE { cx: breite, cy: hoehe };
        let quelle = POINT { x: 0, y: 0 };
        let mischung = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(e.fenster, schirm, &position, &groesse, e.bild.dc(), &quelle, 0, &mischung, ULW_ALPHA);
        ReleaseDC(null_mut(), schirm);
    }
}

/// Text als Maske — zu lange Namen enden mit "…"
fn einzeilig(text: &str, groesse: f32, platz: i32) -> TextMaske {
    let mut kurz = text.to_string();
    let mut maske = schrift::maske(&kurz, groesse, 400);
    while maske.breite > platz && kurz.pop().is_some() {
        maske = schrift::maske(&format!("{}…", kurz.trim_end()), groesse, 400);
    }
    maske
}

/// Neu malen — hier und die Nummern im Dock
fn aktualisieren() {
    if let Some(zahl) = mit(|e| e.zahl.clone()) {
        dock::nummern_zeigen(Some(&zahl));
        mit(malen);
    }
}

/// Eingabe ist fertig (Zeit um oder Enter)
fn bestaetigen() {
    let zahl = mit(|e| {
        unsafe { KillTimer(e.fenster, TIMER_FERTIG) };
        std::mem::take(&mut e.zahl)
    });
    let Some(zahl) = zahl.filter(|z| !z.is_empty()) else { return };
    match zahl.parse().ok().filter(|n| dock::nummer_name(*n).is_some()) {
        Some(n) => {
            fertig(n);
        }
        None => {
            mit(|e| e.unbekannt = Some(zahl));
            aktualisieren();
        }
    }
}

fn taste(code: u16) {
    match code {
        VK_ESCAPE => {
            fertig(0);
        }
        VK_RETURN => bestaetigen(),
        VK_BACK => {
            mit(|e| {
                e.zahl.pop();
                unsafe { KillTimer(e.fenster, TIMER_FERTIG) }; // verbessert sich gerade → in Ruhe lassen
            });
            aktualisieren();
        }
        // Zahlen oben (0x30…) und auf dem Ziffernblock (0x60…)
        0x30..=0x39 | 0x60..=0x69 => {
            mit(|e| {
                if e.zahl.len() < 3 {
                    e.zahl.push((b'0' + (code & 0x0F) as u8) as char);
                }
                e.unbekannt = None;
                unsafe { SetTimer(e.fenster, TIMER_FERTIG, WARTEN_MS, None) }; // jede Ziffer startet die Wartezeit neu
            });
            aktualisieren();
        }
        _ => {}
    }
}

unsafe extern "system" fn ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match nachricht {
        // (SYSKEYDOWN: Alt vom Tastenkürzel ist noch gedrückt)
        WM_KEYDOWN | WM_SYSKEYDOWN => taste(w as u16),
        WM_TIMER if w == TIMER_FERTIG => bestaetigen(),
        WM_ACTIVATE if (w & 0xFFFF) as u32 == WA_INACTIVE => {
            fertig(0);
        }
        _ => return DefWindowProcW(fenster, nachricht, w, l),
    }
    0
}
