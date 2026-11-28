// laufend.rs — Welche Apps laufen gerade? (für den Punkt unter dem Icon)
//
// So wie die Taskleiste: Wir schauen, welche Programme ein sichtbares Hauptfenster haben.
// Statt ständig nachzusehen (das würde CPU kosten), sagt uns Windows über einen "Hook"
// Bescheid, wenn irgendwo ein Fenster auftaucht oder verschwindet. Dann prüfen wir einmal.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

/// Woran erkennen wir, dass eine Dock-App läuft?
#[derive(Clone, PartialEq, Debug)]
pub enum Ziel {
    /// Pfad zur EXE (klein geschrieben)
    Exe(String),
    /// Store-App: Paketname + Herausgeber-Kennung (z. B. "microsoft.windowscalculator", "8wekyb3d8bbwe")
    Store(String, String),
    /// Steam-Spiel (über einen steam://rungameid/…-Link gestartet): die Spiel-Nummer
    Steam(u64),
    /// Lässt sich nicht erkennen (Ordner, Webseite ...)
    Unbekannt,
}

/// Findet heraus, welche EXE hinter einem Dock-Eintrag steckt.
pub fn ziel_von(pfad: &str) -> Ziel {
    let klein = pfad.to_lowercase();
    if let Some(rest) = klein.strip_prefix(r"shell:appsfolder\") {
        // "Paketname_Kennung!App" → Paketname + Kennung
        let familie = rest.split('!').next().unwrap_or(rest);
        if let Some((name, kennung)) = familie.rsplit_once('_') {
            return Ziel::Store(name.to_string(), kennung.to_string());
        }
        // Keine Store-App, sondern ein normales Programm aus dem Startmenü → dessen EXE
        return match crate::ablage::startmenue_ziel(pfad) {
            Some(exe) => Ziel::Exe(exe.to_lowercase()),
            None => Ziel::Unbekannt,
        };
    }
    if klein.ends_with(".exe") {
        return Ziel::Exe(klein);
    }
    // Steam-Spiele: Desktop-Verknüpfungen von Steam sind .url-Dateien mit "URL=steam://rungameid/123"
    if let Some(nummer) = steam_nummer(&klein) {
        return Ziel::Steam(nummer);
    }
    if klein.ends_with(".url") {
        if let Ok(text) = std::fs::read_to_string(pfad) {
            let url = text.lines().find_map(|z| z.trim().strip_prefix("URL=")).unwrap_or("").to_lowercase();
            if let Some(nummer) = steam_nummer(&url) {
                return Ziel::Steam(nummer);
            }
        }
    }
    if klein.ends_with(".lnk") {
        if let Some(ziel) = verknuepfung_aufloesen(pfad) {
            if ziel.to_lowercase().ends_with(".exe") {
                return Ziel::Exe(ziel.to_lowercase());
            }
        }
    }
    Ziel::Unbekannt
}

/// Alle laufenden Programme mit sichtbarem Hauptfenster (Pfade, klein geschrieben)
pub fn laufende_programme() -> Vec<String> {
    let mut pfade: Vec<String> = Vec::new();
    unsafe {
        EnumWindows(Some(fenster_pruefen), &mut pfade as *mut Vec<String> as LPARAM);
    }
    pfade.sort();
    pfade.dedup();
    pfade
}

/// Läuft eine App mit diesem Ziel?
pub fn laeuft(ziel: &Ziel, programme: &[String]) -> bool {
    match ziel {
        Ziel::Exe(pfad) => programme.binary_search(pfad).is_ok(),
        Ziel::Store(name, kennung) => {
            let ordner = format!(r"\{name}_");
            let ende = format!("__{kennung}");
            programme.iter().any(|p| p.contains(&ordner) && p.contains(&ende))
        }
        Ziel::Steam(nummer) => steam_laeuft(*nummer),
        Ziel::Unbekannt => false,
    }
}

/// "steam://rungameid/1234" → 1234
fn steam_nummer(text: &str) -> Option<u64> {
    let rest = text.strip_prefix("steam://rungameid/")?;
    rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

/// Fragt Steam (über die Registry), ob ein Spiel läuft.
/// Steam schreibt für jedes Spiel unter HKCU\Software\Valve\Steam\Apps\<Nummer> den Wert
/// "Running" (1 = läuft). Für Nicht-Steam-Spiele (riesige Nummern) steht die laufende
/// Nummer nur in "RunningAppID" — dort in den oberen 32 Bit.
fn steam_laeuft(nummer: u64) -> bool {
    if nummer > u32::MAX as u64 {
        let laufend = registry_zahl(r"Software\Valve\Steam", "RunningAppID");
        return laufend.is_some_and(|l| l != 0 && l as u64 == nummer >> 32);
    }
    registry_zahl(&format!(r"Software\Valve\Steam\Apps\{nummer}"), "Running") == Some(1)
}

/// Eine Zahl (DWORD) aus HKEY_CURRENT_USER lesen
fn registry_zahl(schluessel: &str, wert: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let breit = |t: &str| t.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (s, w) = (breit(schluessel), breit(wert));
    let mut zahl: u32 = 0;
    let mut groesse: u32 = 4;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            s.as_ptr(),
            w.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut zahl as *mut u32 as *mut c_void,
            &mut groesse,
        )
    };
    (ok == 0).then_some(zahl)
}

/// Wird für jedes Hauptfenster aufgerufen. Filtert wie die Taskleiste.
unsafe extern "system" fn fenster_pruefen(fenster: HWND, daten: LPARAM) -> i32 {
    let pfade = &mut *(daten as *mut Vec<String>);

    if IsWindowVisible(fenster) == 0
        || !GetWindow(fenster, GW_OWNER).is_null()
        || (GetWindowLongW(fenster, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW) != 0
        || GetWindowTextLengthW(fenster) == 0
        || ist_versteckt(fenster)
    {
        return 1; // weiter
    }
    let klasse = klassen_name(fenster);
    if matches!(klasse.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return 1;
    }
    // Winzige Fenster (0×0) sind keine echten App-Fenster
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(fenster, &mut r);
    if r.right - r.left <= 1 || r.bottom - r.top <= 1 {
        return 1;
    }

    if let Some(pfad) = prozess_pfad(fenster) {
        // Store-Apps stecken in einem "ApplicationFrameHost" — die echte App ist ein Unterfenster
        if pfad.ends_with(r"\applicationframehost.exe") {
            EnumChildWindows(fenster, Some(kind_pruefen), daten);
        } else {
            pfade.push(pfad);
        }
    }
    1
}

/// Unterfenster einer Store-App: das "CoreWindow" gehört zum echten App-Prozess
unsafe extern "system" fn kind_pruefen(fenster: HWND, daten: LPARAM) -> i32 {
    if klassen_name(fenster) == "Windows.UI.Core.CoreWindow" {
        if let Some(pfad) = prozess_pfad(fenster) {
            (*(daten as *mut Vec<String>)).push(pfad);
        }
    }
    1
}

/// Unsichtbar gemachte Fenster (z. B. Store-Apps im Hintergrund, andere virtuelle Desktops)
unsafe fn ist_versteckt(fenster: HWND) -> bool {
    let mut versteckt: u32 = 0;
    DwmGetWindowAttribute(fenster, DWMWA_CLOAKED as u32, &mut versteckt as *mut u32 as *mut c_void, 4) >= 0
        && versteckt != 0
}

unsafe fn klassen_name(fenster: HWND) -> String {
    let mut puffer = [0u16; 128];
    let n = GetClassNameW(fenster, puffer.as_mut_ptr(), puffer.len() as i32);
    String::from_utf16_lossy(&puffer[..n.max(0) as usize])
}

/// Pfad der EXE, zu der ein Fenster gehört (klein geschrieben)
unsafe fn prozess_pfad(fenster: HWND) -> Option<String> {
    let mut pid = 0u32;
    GetWindowThreadProcessId(fenster, &mut pid);
    let prozess = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if prozess.is_null() {
        return None;
    }
    let mut puffer = [0u16; 1024];
    let mut laenge = puffer.len() as u32;
    let ok = QueryFullProcessImageNameW(prozess, 0, puffer.as_mut_ptr(), &mut laenge);
    CloseHandle(prozess);
    (ok != 0).then(|| String::from_utf16_lossy(&puffer[..laenge as usize]).to_lowercase())
}

/// Wohin zeigt eine Verknüpfung (.lnk)? Über den Windows-Baustein "ShellLink".
/// (COM-Objekt: wir rufen seine Funktionen direkt über ihre Nummer in der Funktionstabelle auf.)
fn verknuepfung_aufloesen(pfad: &str) -> Option<String> {
    const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
    const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
    const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010B_0000_0000_C000_000000000046);

    type QueryInterface = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type Load = unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32;
    type GetPath = unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32;

    unsafe {
        let mut link: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_ISHELL_LINK_W, &mut link) < 0
            || link.is_null()
        {
            return None;
        }
        let tabelle = *(link as *const *const usize);
        let query: QueryInterface = std::mem::transmute(*tabelle.add(0));
        let release: Release = std::mem::transmute(*tabelle.add(2));
        let get_path: GetPath = std::mem::transmute(*tabelle.add(3));

        let mut ergebnis = None;
        let mut datei: *mut c_void = null_mut();
        if query(link, &IID_IPERSIST_FILE, &mut datei) >= 0 && !datei.is_null() {
            let datei_tabelle = *(datei as *const *const usize);
            let load: Load = std::mem::transmute(*datei_tabelle.add(5));
            let datei_release: Release = std::mem::transmute(*datei_tabelle.add(2));

            let pfad_w: Vec<u16> = pfad.encode_utf16().chain(std::iter::once(0)).collect();
            if load(datei, pfad_w.as_ptr(), 0) >= 0 {
                let mut puffer = [0u16; 1024];
                // WIN32_FIND_DATAW ist 592 Bytes groß — wir brauchen sie nicht, geben aber Platz
                let mut find_daten = [0u8; 600];
                if get_path(link, puffer.as_mut_ptr(), puffer.len() as i32, find_daten.as_mut_ptr() as *mut c_void, 0)
                    >= 0
                {
                    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(0);
                    if laenge > 0 {
                        ergebnis = Some(String::from_utf16_lossy(&puffer[..laenge]));
                    }
                }
            }
            datei_release(datei);
        }
        release(link);
        ergebnis
    }
}
