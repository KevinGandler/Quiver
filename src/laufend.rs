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
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindowAsync, GA_ROOTOWNER, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE, SW_RESTORE,
    WS_EX_TOOLWINDOW,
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
    let mut pfade: Vec<String> = hauptfenster().into_iter().map(|(_, pfad)| pfad).collect();
    pfade.sort();
    pfade.dedup();
    pfade
}

/// Läuft eine App mit diesem Ziel?
pub fn laeuft(ziel: &Ziel, programme: &[String]) -> bool {
    match ziel {
        Ziel::Exe(pfad) => programme.binary_search(pfad).is_ok(),
        Ziel::Steam(nummer) => steam_laeuft(*nummer),
        _ => programme.iter().any(|p| gehoert_zu(ziel, p)),
    }
}

/// Gehört ein Programm (Pfad der EXE, klein geschrieben) zu diesem Ziel?
fn gehoert_zu(ziel: &Ziel, programm: &str) -> bool {
    match ziel {
        Ziel::Exe(pfad) => programm == pfad,
        // Store-Apps liegen in "…\WindowsApps\Paketname_1.2.3.0_x64__Kennung\…"
        Ziel::Store(name, kennung) => {
            programm.contains(&format!(r"\{name}_")) && programm.contains(&format!("__{kennung}"))
        }
        Ziel::Steam(_) | Ziel::Unbekannt => false,
    }
}

/// Die Hauptfenster einer App — das vorderste zuerst (so liefert Windows sie)
pub fn fenster_von(ziel: &Ziel) -> Vec<HWND> {
    if matches!(ziel, Ziel::Steam(_) | Ziel::Unbekannt) {
        return Vec::new(); // da wissen wir nicht, welche EXE dahintersteckt
    }
    hauptfenster().into_iter().filter(|(_, pfad)| gehoert_zu(ziel, pfad)).map(|(f, _)| f).collect()
}

/// Klick auf eine App, die schon läuft — wie bei der Taskleiste:
///   - ist sie gerade vorne → ihre Fenster minimieren
///   - sonst → ihr vorderstes Fenster nach vorne holen (minimierte werden wiederhergestellt)
///
/// `false` = kein Fenster gefunden (dann startet das Dock die App ganz normal).
pub fn umschalten(ziel: &Ziel) -> bool {
    let fenster = fenster_von(ziel);
    let Some(&erstes) = fenster.first() else { return false };
    unsafe {
        // Vorderes Fenster → sein Hauptfenster (falls gerade ein Dialog der App vorne ist)
        let vorne = GetAncestor(GetForegroundWindow(), GA_ROOTOWNER);
        if fenster.contains(&vorne) {
            for f in fenster.iter().filter(|f| IsIconic(**f) == 0) {
                ShowWindowAsync(*f, SW_MINIMIZE); // "Async": hängt die App, hängt das Dock nicht mit
            }
            return true;
        }
        // Lieber ein sichtbares Fenster als ein minimiertes
        let ziel_fenster = fenster.iter().copied().find(|f| IsIconic(*f) == 0).unwrap_or(erstes);
        nach_vorne(ziel_fenster);
    }
    true
}

/// Holt ein Fenster nach vorne. Windows erlaubt das nicht immer (Schutz davor, dass Programme
/// sich ungefragt vordrängeln). Klappt es nicht direkt, hängen wir uns kurz an den Eingabe-Thread
/// des vorderen Fensters an — dann gilt der Klick aufs Dock als "vom selben Programm".
unsafe fn nach_vorne(fenster: HWND) {
    if IsIconic(fenster) != 0 {
        ShowWindowAsync(fenster, SW_RESTORE);
    }
    if SetForegroundWindow(fenster) != 0 {
        return;
    }
    let vorne = GetForegroundWindow();
    let fremd = GetWindowThreadProcessId(vorne, null_mut());
    let eigen = GetCurrentThreadId();
    if fremd != 0 && fremd != eigen {
        AttachThreadInput(eigen, fremd, 1);
        BringWindowToTop(fenster);
        SetForegroundWindow(fenster);
        AttachThreadInput(eigen, fremd, 0);
    }
}

/// Alle Fenster, die auch die Taskleiste zeigen würde: (Fenster, Pfad der EXE in klein)
fn hauptfenster() -> Vec<(HWND, String)> {
    let mut sammler = Sammler { liste: Vec::new(), rahmen: null_mut() };
    unsafe {
        EnumWindows(Some(fenster_pruefen), &mut sammler as *mut Sammler as LPARAM);
    }
    sammler.liste
}

/// Sammelt beim Durchgehen aller Fenster
struct Sammler {
    liste: Vec<(HWND, String)>,
    rahmen: HWND, // Store-Apps: das äußere Fenster, dessen Unterfenster gerade geprüft werden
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
    let sammler = &mut *(daten as *mut Sammler);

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
            sammler.rahmen = fenster;
            EnumChildWindows(fenster, Some(kind_pruefen), daten);
        } else {
            sammler.liste.push((fenster, pfad));
        }
    }
    1
}

/// Unterfenster einer Store-App: das "CoreWindow" gehört zum echten App-Prozess.
/// Gemerkt wird aber das äußere Fenster — das ist das, was man nach vorne holt.
unsafe extern "system" fn kind_pruefen(fenster: HWND, daten: LPARAM) -> i32 {
    if klassen_name(fenster) == "Windows.UI.Core.CoreWindow" {
        if let Some(pfad) = prozess_pfad(fenster) {
            let sammler = &mut *(daten as *mut Sammler);
            sammler.liste.push((sammler.rahmen, pfad));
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
/// None, wenn die Verknüpfung Zusätze hat (dann startet die EXE etwas anderes, z. B. ein Spiel).
/// (COM-Objekt: wir rufen seine Funktionen direkt über ihre Nummer in der Funktionstabelle auf.)
fn verknuepfung_aufloesen(pfad: &str) -> Option<String> {
    const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
    const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
    const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010B_0000_0000_C000_000000000046);

    type QueryInterface = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type Load = unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32;
    type GetPath = unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32;
    type GetArguments = unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32;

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
        let get_arguments: GetArguments = std::mem::transmute(*tabelle.add(10));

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
                    // Verknüpfung MIT Zusätzen (z. B. Valorant: RiotClientServices.exe
                    // --launch-product=valorant)? Dann ist die EXE nur ein Starter für etwas
                    // anderes — sie zu beobachten würde das falsche Programm treffen.
                    let mut zusaetze = [0u16; 512];
                    let hat_zusaetze = get_arguments(link, zusaetze.as_mut_ptr(), zusaetze.len() as i32) >= 0
                        && zusaetze.iter().take_while(|&&z| z != 0).any(|&z| z != b' ' as u16);
                    if laenge > 0 && !hat_zusaetze {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_app_erkennen() {
        let ziel = ziel_von(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        let pfad = r"c:\program files\windowsapps\microsoft.windowscalculator_11.2405.2.0_x64__8wekyb3d8bbwe\calculatorapp.exe";
        assert!(gehoert_zu(&ziel, pfad));
        assert!(!gehoert_zu(&ziel, r"c:\windows\explorer.exe"));
        assert!(laeuft(&ziel, &[pfad.to_string()]));
    }

    #[test]
    fn exe_erkennen() {
        let ziel = ziel_von(r"C:\Windows\explorer.exe");
        assert!(gehoert_zu(&ziel, r"c:\windows\explorer.exe"));
        assert!(laeuft(&ziel, &[r"c:\a.exe".into(), r"c:\windows\explorer.exe".into()]));
        assert!(fenster_von(&Ziel::Unbekannt).is_empty());
    }
}
