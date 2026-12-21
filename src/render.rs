// render.rs — malt das Dock Pixel für Pixel in einen Speicherbereich.
//
// Jeder Pixel ist eine Zahl (u32) im Format BGRA: Blau, Grün, Rot, Alpha (Deckkraft).
// Windows will die Farben "vormultipliziert": Farbe * Deckkraft.
//
// Alle Positionen sind Kommazahlen (f32): So kann sich etwas auch um einen halben Pixel
// bewegen — das macht Animationen butterweich statt ruckelig.

use crate::icons::Icon;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::{LoadCursorW, RegisterClassW, IDC_ARROW, WNDCLASSW, WNDPROC};

/// Windows-Nachricht "Maus hat das Fenster verlassen"
pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// Fensterklasse mit Pfeil-Mauszeiger anmelden
pub fn klasse_anmelden(name: *const u16, proc: WNDPROC) {
    unsafe {
        let mut k: WNDCLASSW = std::mem::zeroed();
        k.lpfnWndProc = proc;
        k.hInstance = GetModuleHandleW(null());
        k.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        k.lpszClassName = name;
        RegisterClassW(&k);
    }
}

/// Einmal WM_MOUSELEAVE bestellen, wenn die Maus das Fenster verlässt
pub fn maus_verlassen_melden(fenster: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: fenster,
        dwHoverTime: 0,
    };
    unsafe {
        TrackMouseEvent(&mut t);
    }
}

/// Bild im Speicher zum Reinmalen (für UpdateLayeredWindow): 32 Bit, Zeile 0 oben
pub struct Bild {
    dc: HDC,
    bitmap: HBITMAP,
    altes: HGDIOBJ,
    pixel: *mut u32,
    pub breite: i32,
    pub hoehe: i32,
}

impl Bild {
    pub fn neu(breite: i32, hoehe: i32) -> Option<Bild> {
        unsafe {
            let bildschirm = GetDC(null_mut());
            let dc = CreateCompatibleDC(bildschirm);
            ReleaseDC(null_mut(), bildschirm);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: breite,
                biHeight: -hoehe, // negativ = Zeile 0 ist oben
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
                DeleteDC(dc);
                return None;
            }
            let altes = SelectObject(dc, bitmap);
            Some(Bild { dc, bitmap, altes, pixel: zeiger as *mut u32, breite, hoehe })
        }
    }

    /// Fertig gemalte Pixel ins Bild kopieren (legt es bei anderer Größe neu an)
    pub fn fuellen(bild: &mut Option<Bild>, breite: i32, hoehe: i32, pixel: &[u32]) {
        if !bild.as_ref().is_some_and(|b| b.breite == breite && b.hoehe == hoehe) {
            *bild = None;
            *bild = Bild::neu(breite, hoehe);
        }
        if let Some(b) = bild {
            b.pixel_mut()[..pixel.len()].copy_from_slice(pixel);
        }
    }

    pub fn pixel_mut(&mut self) -> &mut [u32] {
        // Der Speicher gehört der Bitmap und lebt genau so lange wie `self`
        unsafe { std::slice::from_raw_parts_mut(self.pixel, (self.breite * self.hoehe) as usize) }
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }
}

impl Drop for Bild {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.altes);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Eine Farbe: Rot, Grün, Blau, Deckkraft — jeweils 0 bis 255.
#[derive(Clone, Copy)]
pub struct Farbe {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Ein Rechteck mit Kommazahlen
#[derive(Clone, Copy, Default)]
pub struct Rechteck {
    pub x: f32,
    pub y: f32,
    pub b: f32,
    pub h: f32,
}

impl Rechteck {
    pub fn mitte(&self) -> (f32, f32) {
        (self.x + self.b / 2.0, self.y + self.h / 2.0)
    }
    pub fn vergroessert(&self, um: f32) -> Rechteck {
        Rechteck { x: self.x - um, y: self.y - um, b: self.b + 2.0 * um, h: self.h + 2.0 * um }
    }
    /// Überschneiden sich zwei Rechtecke?
    pub fn schneidet(&self, o: &Rechteck) -> bool {
        self.x < o.x + o.b && o.x < self.x + self.b && self.y < o.y + o.h && o.y < self.y + self.h
    }
    pub fn enthaelt(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.b && y >= self.y && y < self.y + self.h
    }
}

/// Die Leinwand: alle Pixel + Größe
pub struct Leinwand<'a> {
    pub pixel: &'a mut [u32],
    pub breite: i32,
    pub hoehe: i32,
}

impl Leinwand<'_> {
    /// Den Bereich oben links (breite × hoehe) durchsichtig machen
    pub fn leeren_bis(&mut self, breite: i32, hoehe: i32) {
        let b = breite.clamp(0, self.breite) as usize;
        for y in 0..hoehe.clamp(0, self.hoehe) as usize {
            let start = y * self.breite as usize;
            self.pixel[start..start + b].fill(0);
        }
    }

    /// Welche Pixel-Zeilen/-Spalten berührt ein Rechteck? (auf die Leinwand begrenzt)
    fn bereich(&self, r: &Rechteck) -> (i32, i32, i32, i32) {
        let x0 = (r.x.floor() as i32).max(0);
        let y0 = (r.y.floor() as i32).max(0);
        let x1 = ((r.x + r.b).ceil() as i32).min(self.breite);
        let y1 = ((r.y + r.h).ceil() as i32).min(self.hoehe);
        (x0, y0, x1, y1)
    }

    /// Abgerundetes Rechteck mit Rand (der Dock-Hintergrund)
    pub fn abgerundet(&mut self, r: Rechteck, radius: f32, rand_breite: f32, fuellung: Farbe, rand: Farbe) {
        let (mx, my) = r.mitte();
        let (hb, hh) = (r.b / 2.0, r.h / 2.0);
        let radius = radius.min(hb).min(hh).max(0.0);
        let (x0, y0, x1, y1) = self.bereich(&r.vergroessert(1.0));
        // So tief im Inneren ist jeder Pixel gleich (volle Füllung, kein Rand) → nicht einzeln rechnen
        let tief = rand_breite.max(0.0) + 0.51;
        let voll = mische(fuellung, 1.0, rand, 0.0);
        for y in y0..y1 {
            let dy = (y as f32 + 0.5 - my).abs();
            // Zeilenstück, das ganz innen liegt: von `a` bis vor `b`
            let (mut a, mut b) = (x1, x1);
            if dy <= hh - tief {
                let halb = hb - if dy <= hh - radius { tief } else { radius.max(tief) };
                let von = ((mx - halb - 0.5).ceil() as i32).max(x0);
                let bis = ((mx + halb - 0.5).floor() as i32 + 1).min(x1);
                if von < bis {
                    (a, b) = (von, bis);
                    let start = (y * self.breite) as usize;
                    let zeile = &mut self.pixel[start + a as usize..start + b as usize];
                    if voll >> 24 == 255 {
                        zeile.fill(voll);
                    } else {
                        zeile.iter_mut().for_each(|p| *p = drueber_legen(voll, *p));
                    }
                }
            }
            for x in (x0..a).chain(b..x1) {
                let abstand = abstand_rund(x as f32 + 0.5 - mx, y as f32 + 0.5 - my, hb, hh, radius);
                let gesamt = (0.5 - abstand).clamp(0.0, 1.0);
                if gesamt <= 0.0 {
                    continue;
                }
                let innen = (0.5 - (abstand + rand_breite)).clamp(0.0, 1.0);
                let p = mische(fuellung, innen, rand, gesamt - innen);
                let i = (y * self.breite + x) as usize;
                self.pixel[i] = drueber_legen(p, self.pixel[i]);
            }
        }
    }

    /// Kachel = abgerundetes Quadrat/Rechteck ohne Rand
    pub fn kachel(&mut self, r: Rechteck, radius: f32, farbe: Farbe, deckkraft: f32) {
        let f = Farbe { a: (farbe.a as f32 * deckkraft.clamp(0.0, 1.0)) as u8, ..farbe };
        self.abgerundet(r, radius, 0.0, f, f);
    }

    /// Icon in ein Rechteck malen (weich skaliert, auch an halben Pixeln)
    pub fn icon(&mut self, icon: &Icon, r: Rechteck, deckkraft: f32) {
        if r.b <= 0.5 || r.h <= 0.5 || deckkraft <= 0.0 {
            return;
        }
        let sx = icon.breite as f32 / r.b;
        let sy = icon.hoehe as f32 / r.h;
        let (x0, y0, x1, y1) = self.bereich(&r);
        for y in y0..y1 {
            for x in x0..x1 {
                // Welche Stelle im Icon entspricht diesem Pixel?
                let ix = (x as f32 + 0.5 - r.x) * sx - 0.5;
                let iy = (y as f32 + 0.5 - r.y) * sy - 0.5;
                let quelle = abschwaechen(lies_weich(icon, ix, iy), deckkraft);
                if quelle == 0 {
                    continue;
                }
                let i = (y * self.breite + x) as usize;
                self.pixel[i] = drueber_legen(quelle, self.pixel[i]);
            }
        }
    }
}

/// Abstand zum Rand eines abgerundeten Rechtecks (< 0 = innen), "Signed Distance Function".
/// Musst du nicht verstehen — wichtig ist nur: Ergebnis < 0 heißt "Punkt ist innen".
pub fn abstand_rund(x: f32, y: f32, hb: f32, hh: f32, radius: f32) -> f32 {
    let radius = radius.min(hb).min(hh).max(0.0);
    let qx = x.abs() - (hb - radius);
    let qy = y.abs() - (hh - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

/// Mischt zwei Farben mit Anteilen zu einem fertigen (vormultiplizierten) Pixel.
fn mische(f1: Farbe, anteil1: f32, f2: Farbe, anteil2: f32) -> u32 {
    let a1 = f1.a as f32 / 255.0 * anteil1;
    let a2 = f2.a as f32 / 255.0 * anteil2;
    pixel(
        f1.r as f32 * a1 + f2.r as f32 * a2,
        f1.g as f32 * a1 + f2.g as f32 * a2,
        f1.b as f32 * a1 + f2.b as f32 * a2,
        (a1 + a2) * 255.0,
    )
}

/// Baut aus vier Werten eine Pixel-Zahl im BGRA-Format.
pub fn pixel(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let k = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    (k(a) << 24) | (k(r) << 16) | (k(g) << 8) | k(b)
}

/// Liest das Icon an einer Kommastelle und mischt die 4 Nachbarpixel → weiche Skalierung.
/// Außerhalb des Icons ist alles durchsichtig (so werden auch die Kanten weich).
fn lies_weich(icon: &Icon, x: f32, y: f32) -> u32 {
    let x0 = x.floor();
    let y0 = y.floor();
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);

    let hole = |px: i32, py: i32| -> [f32; 4] {
        if px < 0 || py < 0 || px >= icon.breite || py >= icon.hoehe {
            return [0.0; 4];
        }
        let p = icon.pixel[(py * icon.breite + px) as usize];
        [(p >> 24 & 255) as f32, (p >> 16 & 255) as f32, (p >> 8 & 255) as f32, (p & 255) as f32]
    };
    let (a, b, c, d) = (hole(x0, y0), hole(x0 + 1, y0), hole(x0, y0 + 1), hole(x0 + 1, y0 + 1));

    let mut k = [0.0f32; 4];
    for i in 0..4 {
        let oben = a[i] + (b[i] - a[i]) * fx;
        let unten = c[i] + (d[i] - c[i]) * fx;
        k[i] = oben + (unten - oben) * fy;
    }
    let r = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    r(k[0]) << 24 | r(k[1]) << 16 | r(k[2]) << 8 | r(k[3])
}

/// Macht einen Pixel durchsichtiger (alle Kanäle mal `faktor`).
fn abschwaechen(p: u32, faktor: f32) -> u32 {
    if faktor >= 1.0 {
        return p;
    }
    let mut ergebnis = 0u32;
    for verschiebung in [0, 8, 16, 24] {
        let k = (((p >> verschiebung) & 255) as f32 * faktor).round() as u32;
        ergebnis |= k.min(255) << verschiebung;
    }
    ergebnis
}

/// Legt einen Pixel (mit Transparenz) über einen anderen.
fn drueber_legen(oben: u32, unten: u32) -> u32 {
    let a_oben = (oben >> 24) & 255;
    if a_oben == 255 {
        return oben;
    }
    let rest = 255 - a_oben; // so viel scheint vom unteren Pixel noch durch
    let mut ergebnis = 0u32;
    for verschiebung in [0, 8, 16, 24] {
        let o = (oben >> verschiebung) & 255;
        let u = (unten >> verschiebung) & 255;
        ergebnis |= (o + u * rest / 255).min(255) << verschiebung;
    }
    ergebnis
}
