// menue.rs — eigenes Rechtsklick-Menü im Look des Docks.
//
// Das normale Windows-Menü lässt sich farblich nicht anpassen. Darum malen wir unser eigenes:
// ein kleines Fenster mit abgerundeten Ecken in den Farben des Docks.
// Bedienung: Maus, oder Pfeiltasten + Enter, Esc schließt. Klick daneben schließt auch.
//
// `zeigen()` wartet (wie das Windows-Menü), bis etwas gewählt oder das Menü geschlossen wurde,
// und gibt die Nummer des gewählten Eintrags zurück (0 = nichts).

use crate::dock::Stil;
use crate::lage;
use crate::render::{Farbe, Leinwand, Rechteck};
use crate::schrift::{self, TextMaske};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Ein Eintrag, fertig vorbereitet zum Malen
struct Zeile {
    nummer: usize, // 0 = Trennlinie
    text: Option<TextMaske>,
    oben: f32,
    hoehe: f32,
}

struct Menue {
    fenster: HWND,
    zeilen: Vec<Zeile>,
    breite: i32,
    hoehe: i32,
    pos: (i32, i32),
    s: f32,
    stil_schild: Farbe,
    stil_akzent: Farbe,
    stil_schrift: Farbe,
    hover: Option<usize>, // Index in `zeilen`
    deck: f32,            // Einblenden 0..1
    ergebnis: Option<usize>,
    // Mal-Puffer
    dc: HDC,
    bild: HBITMAP,
    altes: HGDIOBJ,
    pixel: *mut u32,
}

thread_local! {
    static MENUE: RefCell<Option<Menue>> = const { RefCell::new(None) };
}

const TIMER_EINBLENDEN: usize = 1;

fn mit_menue<T>(f: impl FnOnce(&mut Menue) -> T) -> Option<T> {
    MENUE.with(|m| m.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Menü an der Mausposition zeigen und auf eine Auswahl warten.
/// `eintraege`: (Nummer, Text) — Nummer 0 bedeutet Trennlinie.
pub fn zeigen(stil: &Stil, eintraege: &[(usize, String)]) -> usize {
    let s = lage::skalierung();
    unsafe {
        // Fensterklasse (einmalig)
        let mut klasse: WNDCLASSW = std::mem::zeroed();
        klasse.lpfnWndProc = Some(menue_ereignis);
        klasse.hInstance = GetModuleHandleW(null());
        klasse.lpszClassName = w!("QuiverMenue");
        klasse.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&klasse); // schlägt beim 2. Mal still fehl — passt

        // Zeilen vorbereiten (Text einmal rendern)
        let (zeilen_hoehe, trenner_hoehe, rand) = (32.0 * s, 11.0 * s, 6.0 * s);
        let mut y = rand;
        let mut breiteste = 0;
        let zeilen: Vec<Zeile> = eintraege
            .iter()
            .map(|(nummer, text)| {
                let (text, hoehe) = if *nummer == 0 {
                    (None, trenner_hoehe)
                } else {
                    let m = schrift::maske(text, 13.5 * s, 400);
                    breiteste = breiteste.max(m.breite);
                    (Some(m), zeilen_hoehe)
                };
                let zeile = Zeile { nummer: *nummer, text, oben: y, hoehe };
                y += hoehe;
                zeile
            })
            .collect();
        let breite = ((breiteste as f32 + 2.0 * 16.0 * s + 2.0 * rand) as i32).max((200.0 * s) as i32);
        let hoehe = (y + rand).ceil() as i32;

        // Position: an der Maus, aber nicht aus dem Bildschirm ragen
        let mut maus = POINT { x: 0, y: 0 };
        GetCursorPos(&mut maus);
        let b = lage::arbeitsbereich();
        let x = if maus.x + breite > b.right { maus.x - breite } else { maus.x };
        let y = if maus.y + hoehe > b.bottom { maus.y - hoehe } else { maus.y };

        let fenster = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("QuiverMenue"),
            w!("Quiver Menü"),
            WS_POPUP,
            x,
            y,
            breite,
            hoehe,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if fenster.is_null() {
            return 0;
        }

        // Mal-Puffer
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: breite,
            biHeight: -hoehe,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let bildschirm = GetDC(null_mut());
        let dc = CreateCompatibleDC(bildschirm);
        ReleaseDC(null_mut(), bildschirm);
        let mut zeiger: *mut c_void = null_mut();
        let bild = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut zeiger, null_mut(), 0);
        if bild.is_null() || zeiger.is_null() {
            DeleteDC(dc);
            DestroyWindow(fenster);
            return 0;
        }
        let altes = SelectObject(dc, bild);

        MENUE.with(|m| {
            *m.borrow_mut() = Some(Menue {
                fenster,
                zeilen,
                breite,
                hoehe,
                pos: (x, y),
                s,
                stil_schild: Farbe { a: stil.schild.a.max(242), ..stil.schild },
                stil_akzent: stil.akzent,
                stil_schrift: stil.schrift,
                hover: None,
                deck: 0.0,
                ergebnis: None,
                dc,
                bild,
                altes,
                pixel: zeiger as *mut u32,
            })
        });
        mit_menue(malen);

        ShowWindow(fenster, SW_SHOW);
        SetForegroundWindow(fenster);
        SetCapture(fenster);
        SetTimer(fenster, TIMER_EINBLENDEN, 10, None);

        // Warten, bis etwas gewählt wurde (eigene kleine Nachrichten-Schleife, wie beim Windows-Menü)
        let mut nachricht: MSG = std::mem::zeroed();
        loop {
            if mit_menue(|m| m.ergebnis.is_some()).unwrap_or(true) {
                break;
            }
            if GetMessageW(&mut nachricht, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0); // Programm soll beendet werden → weiterreichen
                break;
            }
            TranslateMessage(&nachricht);
            DispatchMessageW(&nachricht);
        }

        // Aufräumen
        let ergebnis = MENUE.with(|m| m.borrow_mut().take()).map(|m| {
            ReleaseCapture();
            KillTimer(m.fenster, TIMER_EINBLENDEN);
            DestroyWindow(m.fenster);
            SelectObject(m.dc, m.altes);
            DeleteObject(m.bild);
            DeleteDC(m.dc);
            m.ergebnis.unwrap_or(0)
        });
        ergebnis.unwrap_or(0)
    }
}

/// Malt das Menü (Hintergrund, Hover, Texte) und zeigt es an.
fn malen(m: &mut Menue) {
    let s = m.s;
    let pixel = unsafe { std::slice::from_raw_parts_mut(m.pixel, (m.breite * m.hoehe) as usize) };
    {
        let mut l = Leinwand { pixel: &mut *pixel, breite: m.breite, hoehe: m.hoehe };
        l.leeren_bis(m.breite, m.hoehe);
        let ganz = Rechteck { x: 0.0, y: 0.0, b: m.breite as f32, h: m.hoehe as f32 };
        l.abgerundet(ganz, 10.0 * s, 1.0 * s, m.stil_schild, Farbe { a: 90, ..m.stil_akzent });

        for (i, z) in m.zeilen.iter().enumerate() {
            let innen = 6.0 * s;
            if z.nummer == 0 {
                // Trennlinie
                let linie = Rechteck {
                    x: innen + 8.0 * s,
                    y: z.oben + z.hoehe / 2.0 - 0.5 * s,
                    b: m.breite as f32 - 2.0 * (innen + 8.0 * s),
                    h: (1.0 * s).max(1.0),
                };
                l.kachel(linie, 0.0, Farbe { a: 45, ..m.stil_schrift }, 1.0);
            } else if m.hover == Some(i) {
                // Hover: abgerundete Fläche in der Akzentfarbe
                let flaeche =
                    Rechteck { x: innen, y: z.oben + 1.0 * s, b: m.breite as f32 - 2.0 * innen, h: z.hoehe - 2.0 * s };
                l.kachel(flaeche, 7.0 * s, Farbe { a: 55, ..m.stil_akzent }, 1.0);
            }
        }
    }
    let farbe = [m.stil_schrift.r as u32, m.stil_schrift.g as u32, m.stil_schrift.b as u32];
    for z in m.zeilen.iter() {
        if let Some(text) = &z.text {
            let y = (z.oben + (z.hoehe - text.hoehe as f32) / 2.0).round() as i32;
            text.malen(pixel, m.breite, m.hoehe, (16.0 * s).round() as i32, y, farbe, 1.0);
        }
    }
    anzeigen(m);
}

/// Bild ans Fenster übergeben (mit aktueller Einblende-Deckkraft)
fn anzeigen(m: &Menue) {
    unsafe {
        let bildschirm = GetDC(null_mut());
        let position = POINT { x: m.pos.0, y: m.pos.1 };
        let groesse = SIZE { cx: m.breite, cy: m.hoehe };
        let quelle = POINT { x: 0, y: 0 };
        let mischung = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (m.deck.clamp(0.0, 1.0) * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(m.fenster, bildschirm, &position, &groesse, m.dc, &quelle, 0, &mischung, ULW_ALPHA);
        ReleaseDC(null_mut(), bildschirm);
    }
}

/// Welche Zeile liegt an Position y (Fenster-Pixel)? Nur echte Einträge, keine Trennlinien.
fn zeile_bei(m: &Menue, x: i32, y: i32) -> Option<usize> {
    if x < 0 || x >= m.breite {
        return None;
    }
    let y = y as f32;
    m.zeilen.iter().position(|z| z.nummer != 0 && y >= z.oben && y < z.oben + z.hoehe)
}

/// Nächste/vorige echte Zeile (für die Pfeiltasten)
fn naechste(m: &Menue, richtung: i32) -> Option<usize> {
    let n = m.zeilen.len() as i32;
    let mut i = m.hover.map_or(if richtung > 0 { -1 } else { n }, |h| h as i32);
    for _ in 0..n {
        i = (i + richtung).rem_euclid(n);
        if m.zeilen[i as usize].nummer != 0 {
            return Some(i as usize);
        }
    }
    None
}

unsafe extern "system" fn menue_ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    let schliessen = |ergebnis: usize| {
        mit_menue(|m| m.ergebnis = Some(ergebnis));
    };

    match nachricht {
        WM_MOUSEMOVE => {
            mit_menue(|m| {
                let neu = zeile_bei(m, x, y);
                if neu != m.hover {
                    m.hover = neu;
                    malen(m);
                }
            });
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let gewaehlt = mit_menue(|m| zeile_bei(m, x, y).map(|i| m.zeilen[i].nummer)).flatten();
            if let Some(nummer) = gewaehlt {
                schliessen(nummer);
            }
            0
        }
        // Klick außerhalb des Menüs → schließen
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let draussen = mit_menue(|m| x < 0 || y < 0 || x >= m.breite || y >= m.hoehe).unwrap_or(true);
            if draussen {
                schliessen(0);
            }
            0
        }
        WM_KEYDOWN => {
            match w as u16 {
                VK_ESCAPE => schliessen(0),
                VK_DOWN | VK_UP => {
                    mit_menue(|m| {
                        m.hover = naechste(m, if w as u16 == VK_DOWN { 1 } else { -1 });
                        malen(m);
                    });
                }
                VK_RETURN => {
                    if let Some(nummer) = mit_menue(|m| m.hover.map(|i| m.zeilen[i].nummer)).flatten() {
                        schliessen(nummer);
                    }
                }
                _ => {}
            }
            0
        }
        // Woanders hingeklickt / Fenster gewechselt → schließen
        WM_ACTIVATE if (w & 0xFFFF) as u32 == WA_INACTIVE => {
            schliessen(0);
            0
        }
        WM_CAPTURECHANGED if l as HWND != fenster => {
            schliessen(0);
            0
        }
        // Weich einblenden (~70 ms)
        WM_TIMER if w == TIMER_EINBLENDEN => {
            mit_menue(|m| {
                m.deck = (m.deck + 0.16).min(1.0);
                anzeigen(m);
                if m.deck >= 1.0 {
                    KillTimer(fenster, TIMER_EINBLENDEN);
                }
            });
            0
        }
        _ => DefWindowProcW(fenster, nachricht, w, l),
    }
}
