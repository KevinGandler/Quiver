// fensterbild.rs — Vorschau der offenen Fenster einer App (beim Drüberfahren, wie die Taskleiste).
//
// Die Bilder malt Windows selbst (DWM-"Thumbnails"): live, ohne dass Quiver Pixel kopiert.
// Dafür braucht es ein normales (nicht durchsichtiges) Fenster — darum ist die Vorschau ein
// eigenes kleines Fenster mit dunklem Hintergrund und den Fenstertiteln darüber.
// Ein Klick auf ein Bild holt das Fenster nach vorne. Die Vorschau verschwindet von selbst,
// sobald die Maus weder auf dem Icon noch auf der Vorschau ist.

use crate::config::Kante;
use crate::render::Rechteck;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW,
    GetStockObject, InvalidateRect, MonitorFromRect, RoundRect, SelectObject, SetBkMode, SetTextColor,
    ANTIALIASED_QUALITY, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, NULL_BRUSH, PAINTSTRUCT, PS_INSIDEFRAME, PS_SOLID, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetWindowTextW, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassW, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE,
    SW_HIDE, SW_SHOWNOACTIVATE, WM_CLOSE, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT,
    WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const HOECHSTENS: usize = 5; // mehr Fenster passen nicht sinnvoll nebeneinander
const PRUEFEN: usize = 1; // Timer: ist die Maus noch da?

struct Eintrag {
    quelle: HWND,
    bild: isize, // DWM-Thumbnail
    titel: Vec<u16>,
    platz: RECT, // ganzer Eintrag (Titel + Bild), Fenster-Koordinaten
}

struct Vorschau {
    fenster: HWND,
    schluessel: String, // zu welcher App (Pfad des Dock-Eintrags)
    anker: Rechteck,    // Icon, zu dem die Vorschau gehört (Bildschirm)
    eintraege: Vec<Eintrag>,
    hover: Option<usize>,
    s: f32,
    kante: Kante,
}

thread_local! {
    static VORSCHAU: RefCell<Option<Vorschau>> = const { RefCell::new(None) };
    // Mit Pfeiltasten/Mausrad gewähltes Fenster + Rahmenfarbe (0x00BBGGRR)
    static MARKIERT: std::cell::Cell<(HWND, u32)> = const { std::cell::Cell::new((null_mut(), 0)) };
}

/// Ein Fenster in der Vorschau mit einem Rahmen hervorheben (null = keins)
pub fn markieren(quelle: HWND, farbe: (u8, u8, u8)) {
    MARKIERT.with(|m| m.set((quelle, farbe.0 as u32 | (farbe.1 as u32) << 8 | (farbe.2 as u32) << 16)));
    if let Some(f) = VORSCHAU.with(|v| v.borrow().as_ref().map(|v| v.fenster)) {
        unsafe { InvalidateRect(f, null(), 1) };
    }
}

/// Die Fenster in der Reihenfolge der Bilder — falls die Vorschau gerade diese App zeigt
pub fn quellen_fuer(schluessel: &str) -> Option<Vec<HWND>> {
    VORSCHAU.with(|v| {
        let v = v.borrow();
        let v = v.as_ref().filter(|v| v.schluessel == schluessel)?;
        Some(v.eintraege.iter().map(|e| e.quelle).collect())
    })
}

/// Fensterklasse einmalig anmelden
pub fn klasse_anmelden() {
    unsafe {
        let mut klasse: WNDCLASSW = std::mem::zeroed();
        klasse.lpfnWndProc = Some(ereignis);
        klasse.hInstance = GetModuleHandleW(null());
        klasse.lpszClassName = w!("QuiverFensterbild");
        klasse.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&klasse);
    }
}

/// Ist gerade eine Vorschau offen?
pub fn offen() -> bool {
    VORSCHAU.with(|v| v.borrow().is_some())
}

/// Zeigt die Vorschau schon diese App? Dann nur die Lage des Icons nachführen (es wächst beim
/// Drüberfahren noch).
pub fn zeigt_fuer(schluessel: &str, anker: Rechteck) -> bool {
    VORSCHAU.with(|v| {
        let mut v = v.borrow_mut();
        let Some(v) = v.as_mut().filter(|v| v.schluessel == schluessel) else { return false };
        v.anker = anker;
        true
    })
}

/// Vorschau für diese Fenster am Icon `anker` (Bildschirm) zeigen
pub fn zeigen(schluessel: &str, quellen: &[HWND], anker: Rechteck, kante: Kante, s: f32) {
    schliessen();
    if quellen.is_empty() {
        return;
    }
    let fenster = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("QuiverFensterbild"),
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
    if fenster.is_null() {
        return;
    }

    // Maße (physische Pixel): Bild höchstens 220×140, darüber eine Zeile für den Titel
    let p = |v: f32| (v * s).round() as i32;
    let (bild_b, bild_h, titel_h, rand) = (p(220.0), p(140.0), p(24.0), p(8.0));
    let zelle = (bild_b + 2 * rand, titel_h + bild_h + 2 * rand);
    let waagrecht = matches!(kante, Kante::Unten | Kante::Oben);

    let mut eintraege = Vec::new();
    for (i, &quelle) in quellen.iter().take(HOECHSTENS).enumerate() {
        let (zx, zy) = if waagrecht { (i as i32 * zelle.0, 0) } else { (0, i as i32 * zelle.1) };
        let platz = RECT { left: zx + rand, top: zy + rand, right: zx + zelle.0 - rand, bottom: zy + zelle.1 - rand };
        let mut bild = 0isize;
        unsafe {
            if DwmRegisterThumbnail(fenster, quelle, &mut bild) < 0 {
                continue;
            }
            // Seitenverhältnis des Fensters behalten, mittig in den Bildbereich
            let mut quelle_groesse = SIZE { cx: 1, cy: 1 };
            DwmQueryThumbnailSourceSize(bild, &mut quelle_groesse);
            let (qb, qh) = (quelle_groesse.cx.max(1) as f32, quelle_groesse.cy.max(1) as f32);
            let faktor = (bild_b as f32 / qb).min(bild_h as f32 / qh).min(1.0);
            let (b, h) = ((qb * faktor) as i32, (qh * faktor) as i32);
            let x = platz.left + (bild_b - b) / 2;
            let y = platz.top + titel_h + (bild_h - h) / 2;
            let mut eigenschaften: DWM_THUMBNAIL_PROPERTIES = std::mem::zeroed();
            eigenschaften.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE;
            eigenschaften.rcDestination = RECT { left: x, top: y, right: x + b, bottom: y + h };
            eigenschaften.fVisible = 1;
            DwmUpdateThumbnailProperties(bild, &eigenschaften);
        }
        let mut puffer = [0u16; 256];
        let laenge = unsafe { GetWindowTextW(quelle, puffer.as_mut_ptr(), puffer.len() as i32) }.max(0) as usize;
        eintraege.push(Eintrag { quelle, bild, titel: puffer[..laenge].to_vec(), platz });
    }
    let n = eintraege.len() as i32;
    let (breite, hoehe) = if waagrecht { (zelle.0 * n, zelle.1) } else { (zelle.0, zelle.1 * n) };

    // Neben das Icon, Richtung Bildschirmmitte — und nicht über den Bildschirmrand hinaus
    let abstand = 10.0 * s;
    let (mx, my) = (anker.x + anker.b / 2.0, anker.y + anker.h / 2.0);
    let (x, y) = match kante {
        Kante::Unten => (mx - breite as f32 / 2.0, anker.y - abstand - hoehe as f32),
        Kante::Oben => (mx - breite as f32 / 2.0, anker.y + anker.h + abstand),
        Kante::Links => (anker.x + anker.b + abstand, my - hoehe as f32 / 2.0),
        Kante::Rechts => (anker.x - abstand - breite as f32, my - hoehe as f32 / 2.0),
    };
    let (x, y) = im_bildschirm(x as i32, y as i32, breite, hoehe);
    unsafe {
        // Windows 11: runde Ecken wie bei den eigenen Vorschauen (Windows 10 ignoriert das)
        let rund: u32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(fenster, 33, &rund as *const u32 as *const _, 4);
        SetWindowPos(fenster, HWND_TOPMOST, x, y, breite, hoehe, SWP_NOACTIVATE);
        ShowWindow(fenster, SW_SHOWNOACTIVATE);
        SetTimer(fenster, PRUEFEN, 150, None);
    }
    VORSCHAU.with(|v| {
        *v.borrow_mut() =
            Some(Vorschau { fenster, schluessel: schluessel.to_string(), anker, eintraege, hover: None, s, kante })
    });
    // Das erste Malen kam evtl. schon während ShowWindow — da gab es noch nichts zu malen
    unsafe { InvalidateRect(fenster, null(), 1) };
}

/// Vorschau zu (Bilder abmelden, Fenster weg)
pub fn schliessen() {
    let Some(v) = VORSCHAU.with(|v| v.borrow_mut().take()) else { return };
    unsafe {
        KillTimer(v.fenster, PRUEFEN);
        for e in &v.eintraege {
            DwmUnregisterThumbnail(e.bild);
        }
        ShowWindow(v.fenster, SW_HIDE);
        windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(v.fenster);
    }
}

/// Ganz auf den Bildschirm schieben, auf dem die Vorschau liegt
fn im_bildschirm(x: i32, y: i32, b: i32, h: i32) -> (i32, i32) {
    unsafe {
        let r = RECT { left: x, top: y, right: x + b, bottom: y + h };
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return (x, y);
        }
        let a = info.rcWork;
        (x.clamp(a.left, (a.right - b).max(a.left)), y.clamp(a.top, (a.bottom - h).max(a.top)))
    }
}

fn innen(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

unsafe extern "system" fn ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match nachricht {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_PAINT => {
            unsafe { malen(fenster) };
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32);
            let neu = VORSCHAU.with(|v| {
                let mut v = v.borrow_mut();
                let v = v.as_mut()?;
                let neu = v.eintraege.iter().position(|e| innen(&e.platz, x, y));
                (neu != v.hover).then(|| v.hover = neu)
            });
            if neu.is_some() {
                unsafe { InvalidateRect(fenster, null(), 1) };
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32);
            let ziel = VORSCHAU.with(|v| {
                v.borrow().as_ref().and_then(|v| v.eintraege.iter().find(|e| innen(&e.platz, x, y)).map(|e| e.quelle))
            });
            schliessen();
            if let Some(quelle) = ziel {
                unsafe { crate::laufend::nach_vorne(quelle) };
            }
            0
        }
        // Mittelklick auf ein Bild: dieses Fenster schließen, die übrigen bleiben in der Vorschau
        WM_MBUTTONUP => {
            let (x, y) = ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32);
            let neu = VORSCHAU.with(|v| {
                let v = v.borrow();
                let v = v.as_ref()?;
                let weg = v.eintraege.iter().find(|e| innen(&e.platz, x, y))?.quelle;
                let rest: Vec<HWND> = v.eintraege.iter().map(|e| e.quelle).filter(|&q| q != weg).collect();
                Some((weg, rest, v.schluessel.clone(), v.anker, v.kante, v.s))
            });
            if let Some((weg, rest, schluessel, anker, kante, s)) = neu {
                unsafe { PostMessageW(weg, WM_CLOSE, 0, 0) };
                zeigen(&schluessel, &rest, anker, kante, s);
            }
            0
        }
        WM_TIMER => {
            // Maus weder auf der Vorschau noch auf dem Icon (mit etwas Spielraum dazwischen)? → zu
            let mut maus = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut maus) };
            let (mx, my) = (maus.x as f32, maus.y as f32);
            let bleiben = VORSCHAU.with(|v| {
                let v = v.borrow();
                let Some(v) = v.as_ref() else { return false };
                let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(v.fenster, &mut r) };
                let spiel = 14.0 * v.s; // Lücke zwischen Icon und Vorschau überbrücken
                let fl = Rechteck {
                    x: r.left as f32 - spiel,
                    y: r.top as f32 - spiel,
                    b: (r.right - r.left) as f32 + 2.0 * spiel,
                    h: (r.bottom - r.top) as f32 + 2.0 * spiel,
                };
                fl.enthaelt(mx, my) || v.anker.vergroessert(spiel).enthaelt(mx, my)
            });
            if !bleiben {
                schliessen();
            }
            0
        }
        _ => unsafe { DefWindowProcW(fenster, nachricht, w, l) },
    }
}

/// Hintergrund, Hover-Kachel und Titel malen (die Bilder selbst malt Windows darüber)
unsafe fn malen(fenster: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(fenster, &mut ps);
        VORSCHAU.with(|v| {
            let v = v.borrow();
            let Some(v) = v.as_ref() else { return };
            let farbe = |r: u32, g: u32, b: u32| r | (g << 8) | (b << 16);
            let grund = CreateSolidBrush(farbe(32, 33, 39));
            FillRect(dc, &ps.rcPaint, grund);
            DeleteObject(grund);
            if let Some(e) = v.hover.and_then(|i| v.eintraege.get(i)) {
                let kachel = CreateSolidBrush(farbe(52, 54, 64));
                FillRect(dc, &e.platz, kachel);
                DeleteObject(kachel);
            }
            // Gewähltes Fenster (Pfeiltasten/Mausrad): runder Rahmen in der Akzentfarbe — UM den Eintrag
            // herum (im Rand zwischen den Einträgen). Innen würde ihn das Vorschaubild verdecken,
            // denn das malt Windows über alles, was wir malen.
            let (markiert, rahmen_farbe) = MARKIERT.with(|m| m.get());
            if let Some(e) = v.eintraege.iter().find(|e| !markiert.is_null() && e.quelle == markiert) {
                let d = (2.5 * v.s).round().max(2.0) as i32;
                let luft = (5.0 * v.s).round() as i32; // Abstand außen um den Eintrag, Rahmen liegt darin
                let stift = CreatePen(PS_SOLID as i32 | PS_INSIDEFRAME as i32, d, rahmen_farbe);
                let alter_stift = SelectObject(dc, stift);
                let alter_pinsel = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let p = e.platz;
                let rund = (10.0 * v.s).round() as i32;
                RoundRect(dc, p.left - luft, p.top - luft, p.right + luft, p.bottom + luft, rund, rund);
                SelectObject(dc, alter_pinsel);
                SelectObject(dc, alter_stift);
                DeleteObject(stift);
            }
            let schrift = CreateFontW(
                -(12.5 * v.s).round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                0,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                w!("Segoe UI"),
            );
            let alt = SelectObject(dc, schrift);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, farbe(230, 231, 236));
            let einzug = (8.0 * v.s) as i32;
            for e in &v.eintraege {
                let mut zeile = RECT {
                    left: e.platz.left + einzug,
                    top: e.platz.top,
                    right: e.platz.right - einzug,
                    bottom: e.platz.top + (24.0 * v.s) as i32,
                };
                let mut titel = e.titel.clone();
                DrawTextW(
                    dc,
                    titel.as_mut_ptr(),
                    titel.len() as i32,
                    &mut zeile,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(dc, alt);
            DeleteObject(schrift);
        });
        EndPaint(fenster, &ps);
    }
}
