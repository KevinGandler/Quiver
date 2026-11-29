// tipp.rs — das kleine Namensschild (Tooltip) über einem Icon.
//
// Eigenes, durchklickbares Fenster (Mausklicks gehen einfach hindurch).
// Text malt Windows (GDI) in eine Schwarz-Weiß-"Maske"; daraus bauen wir weiche, durchsichtige
// Schrift auf einem abgerundeten Schild — passend zum Dock.
// Der Mal-Puffer existiert nur, solange das Schild sichtbar ist.

use crate::anim::Feder;
use crate::config::Kante;
use crate::dock::Stil;
use crate::render::{Farbe, Leinwand, Rechteck};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GdiFlush, GetDC, GetTextExtentPoint32W,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, TextOutW, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassW, SetWindowPos, ShowWindow, UpdateLayeredWindow, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Das fertig gemalte Schild im Speicher
struct Bild {
    dc: HDC,
    bitmap: HBITMAP,
    altes: HGDIOBJ,
    breite: i32,
    hoehe: i32,
}

pub struct Tipp {
    fenster: HWND,
    text: String,
    stil_kennung: [u8; 12], // damit wir merken, wenn sich der Look ändert
    bild: Option<Bild>,
    anker: Rechteck, // Icon, an dem das Schild hängt (Bildschirm)
    kante: Kante,
    sichtbar: bool,
    deck: Feder, // Deckkraft 0..1
}

/// Fensterklasse einmalig anmelden
pub fn klasse_anmelden() {
    unsafe {
        let mut klasse: WNDCLASSW = std::mem::zeroed();
        klasse.lpfnWndProc = Some(DefWindowProcW);
        klasse.hInstance = GetModuleHandleW(null());
        klasse.lpszClassName = w!("QuiverTipp");
        RegisterClassW(&klasse);
    }
}

impl Tipp {
    pub fn neu() -> Tipp {
        let fenster = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("QuiverTipp"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        Tipp {
            fenster,
            text: String::new(),
            stil_kennung: [0; 12],
            bild: None,
            anker: Rechteck::default(),
            kante: Kante::Unten,
            sichtbar: false,
            deck: Feder::neu(0.0),
        }
    }

    /// Schild für `text` an einem Icon zeigen — in den Farben des Docks.
    pub fn zeige(&mut self, text: &str, anker: Rechteck, kante: Kante, s: f32, stil: &Stil) {
        let f = |c: &Farbe| [c.r, c.g, c.b];
        let kennung: [u8; 12] = [f(&stil.schild), f(&stil.akzent), f(&stil.schrift), [stil.schild.a, stil.akzent.a, 0]]
            .concat()
            .try_into()
            .unwrap();
        if self.text != text || self.bild.is_none() || self.stil_kennung != kennung {
            self.text = text.to_string();
            self.stil_kennung = kennung;
            self.malen(s, stil);
        }
        if !self.sichtbar {
            self.sichtbar = true;
            unsafe {
                ShowWindow(self.fenster, SW_SHOWNOACTIVATE);
                SetWindowPos(self.fenster, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        self.anker = anker;
        self.kante = kante;
    }

    pub fn verstecke(&mut self) {
        self.sichtbar = false;
    }

    /// Ist das Schild gerade (zumindest teilweise) zu sehen?
    pub fn ist_sichtbar(&self) -> bool {
        self.sichtbar && self.deck.wert > 0.05
    }

    /// Ein Animationsschritt. Gibt `true` zurück, solange sich noch etwas bewegt.
    /// `e`: wie es erscheint (Einstellung "Namensschild", siehe effekte.rs)
    pub fn schritt(&mut self, dt: f32, s: f32, bereich: &RECT, e: &crate::effekte::Effekt) -> bool {
        let art = crate::effekte::namensschild_feder(e);
        let bewegt = self.deck.schritt(if self.sichtbar { 1.0 } else { 0.0 }, dt, art, 0.01);
        if !self.sichtbar && self.deck.wert <= 0.0 {
            // Ganz ausgeblendet → Fenster weg, Speicher frei
            if self.bild.is_some() {
                unsafe {
                    ShowWindow(self.fenster, SW_HIDE);
                }
                self.bild_freigeben();
            }
            return false;
        }
        let Some(bild) = &self.bild else { return bewegt };

        // Position: neben dem Icon, Richtung Bildschirmmitte. Gleitet beim Einblenden ein Stück.
        let (b, h) = (bild.breite as f32, bild.hoehe as f32);
        let (weg, seitlich) = crate::effekte::namensschild(e, self.deck.wert);
        let abstand = 8.0 * s + weg * s;
        let r = self.anker;
        let (mx, my) = r.mitte();
        let (mut x, mut y) = match self.kante {
            Kante::Unten => (mx - b / 2.0, r.y - h - abstand),
            Kante::Oben => (mx - b / 2.0, r.y + r.h + abstand),
            Kante::Links => (r.x + r.b + abstand, my - h / 2.0),
            Kante::Rechts => (r.x - b - abstand, my - h / 2.0),
        };
        if matches!(self.kante, Kante::Unten | Kante::Oben) {
            x += seitlich * s;
        } else {
            y += seitlich * s;
        }
        // Nicht aus dem Bildschirm ragen
        x = x.clamp(bereich.left as f32 + 4.0, (bereich.right as f32 - b - 4.0).max(bereich.left as f32));
        y = y.clamp(bereich.top as f32 + 4.0, (bereich.bottom as f32 - h - 4.0).max(bereich.top as f32));

        unsafe {
            let bildschirm = GetDC(null_mut());
            let position = POINT { x: x.round() as i32, y: y.round() as i32 };
            let groesse = SIZE { cx: bild.breite, cy: bild.hoehe };
            let quelle = POINT { x: 0, y: 0 };
            let mischung = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (self.deck.wert.clamp(0.0, 1.0) * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                self.fenster,
                bildschirm,
                &position,
                &groesse,
                bild.dc,
                &quelle,
                0,
                &mischung,
                ULW_ALPHA,
            );
            ReleaseDC(null_mut(), bildschirm);
        }
        bewegt
    }

    /// Malt das Schild mit dem aktuellen Text in einen neuen Puffer.
    fn malen(&mut self, s: f32, stil: &Stil) {
        self.bild_freigeben();
        let text_w: Vec<u16> = self.text.encode_utf16().collect();
        if text_w.is_empty() {
            return;
        }
        unsafe {
            let bildschirm = GetDC(null_mut());
            let dc = CreateCompatibleDC(bildschirm);
            ReleaseDC(null_mut(), bildschirm);

            // Schrift: Segoe UI (die Windows-Systemschrift), halbfett
            let schrift = CreateFontW(
                -(13.5 * s).round() as i32,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                1,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                w!("Segoe UI"),
            );
            let alte_schrift = SelectObject(dc, schrift);

            // Textgröße messen → Schildgröße
            let mut text_groesse = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, text_w.as_ptr(), text_w.len() as i32, &mut text_groesse);
            let (rand_x, rand_y) = ((11.0 * s).round() as i32, (5.0 * s).round() as i32);
            let breite = text_groesse.cx + 2 * rand_x;
            let hoehe = text_groesse.cy + 2 * rand_y;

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
            let mut zeiger: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut zeiger, null_mut(), 0);
            if bitmap.is_null() || zeiger.is_null() {
                SelectObject(dc, alte_schrift);
                DeleteObject(schrift);
                DeleteDC(dc);
                return;
            }
            let altes = SelectObject(dc, bitmap);

            // 1) Text weiß auf Schwarz malen → das ist unsere Maske (wie stark ist jeder Pixel Schrift?)
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF);
            TextOutW(dc, rand_x, rand_y, text_w.as_ptr(), text_w.len() as i32);
            GdiFlush();
            let pixel = std::slice::from_raw_parts_mut(zeiger as *mut u32, (breite * hoehe) as usize);
            let maske: Vec<u8> = pixel.iter().map(|p| ((p >> 8) & 255) as u8).collect();

            // 2) Schild malen
            let hintergrund = stil.schild;
            let rand = Farbe { a: 110, ..stil.akzent };
            let schrift_farbe = [stil.schrift.r as u32, stil.schrift.g as u32, stil.schrift.b as u32];
            let mut l = Leinwand { pixel, breite, hoehe };
            l.leeren_bis(breite, hoehe);
            l.abgerundet(
                Rechteck { x: 0.0, y: 0.0, b: breite as f32, h: hoehe as f32 },
                hoehe as f32 * 0.32,
                1.0 * s,
                hintergrund,
                rand,
            );

            // 3) Schrift drüberlegen (Farbe × Maske)
            for (p, &m) in l.pixel.iter_mut().zip(maske.iter()) {
                if m == 0 {
                    continue;
                }
                let a = m as u32;
                let rest = 255 - a;
                let mische = |kanal: usize, unten: u32| (schrift_farbe[kanal] * a / 255 + unten * rest / 255).min(255);
                let alpha = (a + ((*p >> 24) & 255) * rest / 255).min(255);
                *p = alpha << 24
                    | mische(0, (*p >> 16) & 255) << 16
                    | mische(1, (*p >> 8) & 255) << 8
                    | mische(2, *p & 255);
            }

            SelectObject(dc, alte_schrift);
            DeleteObject(schrift);
            self.bild = Some(Bild { dc, bitmap, altes, breite, hoehe });
        }
    }

    fn bild_freigeben(&mut self) {
        if let Some(b) = self.bild.take() {
            unsafe {
                SelectObject(b.dc, b.altes);
                DeleteObject(b.bitmap);
                DeleteDC(b.dc);
            }
        }
    }
}

impl Drop for Tipp {
    fn drop(&mut self) {
        self.bild_freigeben();
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.fenster);
        }
    }
}
