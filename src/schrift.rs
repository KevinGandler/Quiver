// schrift.rs — Text in Pixel verwandeln (für Menü und Namensschild).
//
// Windows (GDI) malt den Text weiß auf Schwarz. Daraus lesen wir für jeden Pixel ab, wie stark
// er zur Schrift gehört (0–255) — eine "Maske". Mit der Maske können wir die Schrift dann in
// jeder Farbe und mit weichen Kanten auf unsere eigenen Bilder legen.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::w;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GdiFlush, GetDC, GetTextExtentPoint32W,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, TRANSPARENT,
};

/// Ein Stück Text als Maske
pub struct TextMaske {
    pub breite: i32,
    pub hoehe: i32,
    pub deckung: Vec<u8>, // 0 = kein Text, 255 = voll Text
}

impl TextMaske {
    /// Legt die Schrift in `farbe` (r, g, b) auf ein Bild (BGRA, vormultipliziert) an Stelle (x, y).
    pub fn malen(
        &self,
        pixel: &mut [u32],
        bild_breite: i32,
        bild_hoehe: i32,
        x: i32,
        y: i32,
        farbe: [u32; 3],
        deckkraft: f32,
    ) {
        for ty in 0..self.hoehe {
            let zy = y + ty;
            if zy < 0 || zy >= bild_hoehe {
                continue;
            }
            for tx in 0..self.breite {
                let zx = x + tx;
                if zx < 0 || zx >= bild_breite {
                    continue;
                }
                let a = (self.deckung[(ty * self.breite + tx) as usize] as f32 * deckkraft) as u32;
                if a == 0 {
                    continue;
                }
                let p = &mut pixel[(zy * bild_breite + zx) as usize];
                let rest = 255 - a;
                let mische = |k: usize, unten: u32| (farbe[k] * a / 255 + unten * rest / 255).min(255);
                let alpha = (a + ((*p >> 24) & 255) * rest / 255).min(255);
                *p = alpha << 24
                    | mische(0, (*p >> 16) & 255) << 16
                    | mische(1, (*p >> 8) & 255) << 8
                    | mische(2, *p & 255);
            }
        }
    }
}

/// Text mit Segoe UI rendern. `groesse` in Pixeln, `gewicht`: 400 = normal, 600 = halbfett.
pub fn maske(text: &str, groesse: f32, gewicht: i32) -> TextMaske {
    let text_w: Vec<u16> = text.encode_utf16().collect();
    let leer = TextMaske { breite: 1, hoehe: 1, deckung: vec![0] };
    if text_w.is_empty() {
        return leer;
    }
    unsafe {
        let bildschirm = GetDC(null_mut());
        let dc = CreateCompatibleDC(bildschirm);
        ReleaseDC(null_mut(), bildschirm);
        let schrift = CreateFontW(
            -groesse.round() as i32,
            0,
            0,
            0,
            gewicht,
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

        let mut masse = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, text_w.as_ptr(), text_w.len() as i32, &mut masse);
        let (breite, hoehe) = (masse.cx.max(1) + 2, masse.cy.max(1));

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
            return leer;
        }
        let altes = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00FF_FFFF);
        TextOutW(dc, 1, 0, text_w.as_ptr(), text_w.len() as i32);
        GdiFlush();

        let pixel = std::slice::from_raw_parts(zeiger as *const u32, (breite * hoehe) as usize);
        let deckung = pixel.iter().map(|p| ((p >> 8) & 255) as u8).collect();

        SelectObject(dc, altes);
        DeleteObject(bitmap);
        SelectObject(dc, alte_schrift);
        DeleteObject(schrift);
        DeleteDC(dc);
        TextMaske { breite, hoehe, deckung }
    }
}
