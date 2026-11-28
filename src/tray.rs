// tray.rs — das kleine Quiver-Symbol neben der Uhr.
//
// Windows schickt Klicks auf das Symbol als unsere eigene Nachricht WM_TRAY ans Dock-Fenster.

use crate::dock::WM_TRAY;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::w;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, RegisterWindowMessageW, HICON, ICONINFO,
    SM_CXSMICON,
};

/// Nummer der Windows-Nachricht "Taskleiste wurde neu erstellt" (Explorer-Neustart)
static TASKLEISTE_NEU: AtomicU32 = AtomicU32::new(0);

pub fn taskleiste_neu() -> u32 {
    let mut nummer = TASKLEISTE_NEU.load(Ordering::Relaxed);
    if nummer == 0 {
        nummer = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        TASKLEISTE_NEU.store(nummer, Ordering::Relaxed);
    }
    nummer
}

/// Grundgerüst der Tray-Daten (Fenster + Nummer 1 = unser einziges Symbol)
fn daten(fenster: HWND) -> NOTIFYICONDATAW {
    let mut daten: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    daten.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    daten.hWnd = fenster;
    daten.uID = 1;
    daten
}

/// Symbol neben der Uhr anzeigen
pub fn hinzufuegen(fenster: HWND) {
    taskleiste_neu(); // Nachrichten-Nummer schon mal besorgen
    let mut d = daten(fenster);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = erstelle_icon();

    // Text beim Drüberfahren
    for (ziel, zeichen) in d.szTip.iter_mut().zip("Quiver".encode_utf16()) {
        *ziel = zeichen;
    }

    unsafe {
        Shell_NotifyIconW(NIM_ADD, &d);
        if !d.hIcon.is_null() {
            DestroyIcon(d.hIcon); // Windows hat sich eine eigene Kopie gemacht
        }
    }
}

/// Windows-Benachrichtigung am Tray-Symbol ("Sprechblase" unten rechts)
pub fn hinweis(fenster: HWND, titel: &str, text: &str) {
    let mut d = daten(fenster);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_INFO;
    for (ziel, zeichen) in d.szInfoTitle.iter_mut().take(63).zip(titel.encode_utf16()) {
        *ziel = zeichen;
    }
    for (ziel, zeichen) in d.szInfo.iter_mut().take(255).zip(text.encode_utf16()) {
        *ziel = zeichen;
    }
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// Symbol wieder entfernen (beim Beenden)
pub fn entfernen(fenster: HWND) {
    let d = daten(fenster);
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

/// Das Tray-Symbol: unser Logo (Köcher mit Pfeilen) in Tray-Größe.
fn erstelle_icon() -> HICON {
    let groesse = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    // Logo-Pixel (RGBA, normal) → Windows-Format BGRA (Icons wollen NICHT vormultipliziert)
    let pixel: Vec<u32> = crate::logo::rgba(groesse as u32)
        .into_iter()
        .map(|[r, g, b, a]| (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32)
        .collect();

    unsafe {
        // Farbbild anlegen und Pixel hineinkopieren
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: groesse,
            biHeight: -groesse,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut ziel: *mut c_void = null_mut();
        let farbbild = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut ziel, null_mut(), 0);
        if farbbild.is_null() || ziel.is_null() {
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(pixel.as_ptr(), ziel as *mut u32, pixel.len());

        // Leere Maske (die Transparenz steckt schon im Farbbild)
        let maske = CreateBitmap(groesse, groesse, 1, 1, null_mut());

        let icon_info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: maske, hbmColor: farbbild };
        let icon = CreateIconIndirect(&icon_info);

        DeleteObject(farbbild);
        DeleteObject(maske);
        icon
    }
}
