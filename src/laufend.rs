// laufend.rs — Welche Apps laufen gerade? (für den Punkt unter dem Icon)
//
// So wie die Taskleiste: Wir schauen, welche Programme ein sichtbares Hauptfenster haben.
// Statt ständig nachzusehen (das würde CPU kosten), sagt uns Windows über einen "Hook"
// Bescheid, wenn irgendwo ein Fenster auftaucht oder verschwindet. Dann prüfen wir einmal.

use std::ffi::c_void;
use std::path::Path;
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
    /// App aus dem Startmenü, die sich nur über ihre App-Kennung zu erkennen gibt (z. B.
    /// Chromium-Browser wie Helium): Windows hängt diese Kennung an jedes ihrer Fenster
    Aumid(String),
    /// Lässt sich nicht erkennen (Ordner, Webseite ...)
    Unbekannt,
}

/// Findet heraus, welche EXE hinter einem Dock-Eintrag steckt.
pub fn ziel_von(pfad: &str) -> Ziel {
    let klein = pfad.to_lowercase();
    if let Some(rest) = klein.strip_prefix(r"shell:appsfolder\") {
        if let Some(nummer) = steam_nummer(rest) {
            return Ziel::Steam(nummer); // "shell:AppsFolder\steam://rungameid/123"
        }
        // "Paketname_Kennung!App" → Paketname + Kennung
        let familie = rest.split('!').next().unwrap_or(rest);
        if let Some((name, kennung)) = familie.rsplit_once('_') {
            return Ziel::Store(name.to_string(), kennung.to_string());
        }
        // Keine Store-App, sondern ein normales Programm aus dem Startmenü → dessen EXE
        return match crate::ablage::startmenue_ziel(pfad) {
            Some(exe) => Ziel::Exe(exe.to_lowercase()),
            None => Ziel::Aumid(rest.to_string()),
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
        if let Ok(text) = std::fs::read_to_string(crate::dock::original_oder_kopie(pfad)) {
            let url = text.lines().find_map(|z| z.trim().strip_prefix("URL=")).unwrap_or("").to_lowercase();
            if let Some(nummer) = steam_nummer(&url) {
                return Ziel::Steam(nummer);
            }
        }
    }
    if klein.ends_with(".lnk") {
        let datei = crate::dock::original_oder_kopie(pfad);
        if let Some(ziel) = verknuepfung_aufloesen(&datei.to_string_lossy()) {
            if ziel.to_lowercase().ends_with(".exe") {
                return Ziel::Exe(ziel.to_lowercase());
            }
        }
    }
    Ziel::Unbekannt
}

/// Alle Fenster, die auch die Taskleiste zeigen würde: (Fenster, Pfad der EXE in klein).
/// Ein Eintrag pro Fenster — hat ein Programm 3 Fenster offen, steht es 3-mal drin.
pub fn laufende_programme() -> Vec<(HWND, String)> {
    hauptfenster()
}

/// (Wie viele Fenster hat die App offen? Sind alle minimiert?) — keine Fenster = (0, nein)
pub fn fenster_stand(ziel: &Ziel, programme: &[(HWND, String)]) -> (usize, bool) {
    // Steam-Spiele erkennen wir nur am Spielstatus, nicht an Fenstern
    if let Ziel::Steam(nummer) = ziel {
        return (steam_laeuft(*nummer) as usize, false);
    }
    let fenster = passende_fenster(ziel, programme);
    let minimiert = !fenster.is_empty() && fenster.iter().all(|&f| unsafe { IsIconic(f) } != 0);
    (fenster.len(), minimiert)
}

/// Die Fenster aus `liste`, die zur App gehören.
/// App-Kennung: Chromium-Browser (Helium …) hängen sie nicht an jedes Fenster — darum zählen alle
/// Fenster derselben EXE wie ein Fenster mit der Kennung.
/// shortcut: Web-Apps (PWAs) desselben Browsers zählen dann mit, eigene Kennung pro Fenster wäre genauer.
fn passende_fenster(ziel: &Ziel, liste: &[(HWND, String)]) -> Vec<HWND> {
    let exes: Vec<&str> = match ziel {
        Ziel::Aumid(_) => liste.iter().filter(|(f, p)| fenster_passt(ziel, *f, p)).map(|(_, p)| p.as_str()).collect(),
        _ => Vec::new(),
    };
    liste
        .iter()
        .filter(|(f, p)| if exes.is_empty() { fenster_passt(ziel, *f, p) } else { exes.contains(&p.as_str()) })
        .map(|(f, _)| *f)
        .collect()
}

/// Läuft das Programm, auch ohne sichtbares Fenster (z. B. nur unten rechts im Infobereich wie
/// Steam oder der Epic Launcher)? `prozesse`: von `laufende_prozesse`
pub fn im_hintergrund(ziel: &Ziel, prozesse: &[String]) -> bool {
    matches!(ziel, Ziel::Exe(pfad) if prozesse.iter().any(|p| exe_passt(pfad, p)))
}

/// Pfade aller laufenden Programme (klein geschrieben), mit und ohne Fenster
pub fn laufende_prozesse() -> Vec<String> {
    let mut pfade: Vec<String> = alle_prozesse().into_iter().map(|(_, pfad)| pfad).collect();
    pfade.sort();
    pfade.dedup();
    pfade
}

/// Alle Prozesse, deren Pfad wir lesen dürfen: (Prozess-Nummer, Pfad klein)
fn alle_prozesse() -> Vec<(u32, String)> {
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
    let mut ids = vec![0u32; 4096];
    let mut bytes = 0u32;
    if unsafe { K32EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut bytes) } == 0 {
        return Vec::new();
    }
    ids.truncate(bytes as usize / 4);
    ids.into_iter().filter_map(|id| unsafe { pfad_von_prozess(id) }.map(|p| (id, p))).collect()
}

/// Schließt alle Fenster der App, wie mit dem X (die App darf noch nachfragen, z. B. "Speichern?")
pub fn alle_schliessen(ziel: &Ziel) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    for fenster in fenster_von(ziel) {
        unsafe { PostMessageW(fenster, WM_CLOSE, 0, 0) };
    }
}

/// Beendet die App sofort (auch wenn sie hängt). Nicht gespeicherte Daten gehen verloren!
/// `false` = nichts gefunden, was wir beenden dürfen.
pub fn beenden_erzwingen(ziel: &Ziel) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, TerminateProcess, PROCESS_TERMINATE};
    let exes: Vec<String> = match ziel {
        Ziel::Exe(pfad) => vec![pfad.clone()],
        // Browser ohne eigene EXE im Dock: die EXE hinter ihren Fenstern
        Ziel::Aumid(_) => fenster_von(ziel).into_iter().filter_map(|f| unsafe { prozess_pfad(f) }).collect(),
        _ => Vec::new(),
    };
    let ids = zu_beenden(&exes, &alle_prozesse(), unsafe { GetCurrentProcessId() });
    for &id in &ids {
        unsafe {
            let prozess = OpenProcess(PROCESS_TERMINATE, 0, id);
            if !prozess.is_null() {
                TerminateProcess(prozess, 1);
                CloseHandle(prozess);
            }
        }
    }
    !ids.is_empty()
}

/// Welche Prozesse gehören zu diesen EXEs? Nie Quiver selbst und nie den Explorer (das wäre die
/// ganze Taskleiste samt Desktop).
fn zu_beenden(exes: &[String], prozesse: &[(u32, String)], eigene: u32) -> Vec<u32> {
    prozesse
        .iter()
        .filter(|(id, pfad)| {
            *id != eigene && !pfad.ends_with("\\explorer.exe") && exes.iter().any(|exe| exe_passt(exe, pfad))
        })
        .map(|(id, _)| *id)
        .collect()
}

/// Gehört ein Fenster (mit dem Pfad seines Programms) zu diesem Ziel?
fn fenster_passt(ziel: &Ziel, fenster: HWND, pfad: &str) -> bool {
    match ziel {
        Ziel::Aumid(kennung) => unsafe { app_kennung(fenster) }.is_some_and(|k| k.eq_ignore_ascii_case(kennung)),
        _ => gehoert_zu(ziel, pfad),
    }
}

/// Dieselbe EXE — oder eine gleichnamige in einem Versions-Ordner direkt darunter. So erkennen wir
/// Programme, die sich so aktualisieren (Discord: …\Discord\app-1.0.9270\Discord.exe). Andere
/// Unterordner zählen nicht: D:\Spiele\launcher.exe ≠ D:\Spiele\Anderes\launcher.exe.
pub(crate) fn exe_passt(ziel: &str, programm: &str) -> bool {
    if programm == ziel {
        return true;
    }
    let Some((ordner, name)) = ziel.rsplit_once('\\') else { return false };
    programm
        .strip_prefix(ordner)
        .and_then(|rest| rest.strip_prefix('\\'))
        .and_then(|rest| rest.split_once('\\'))
        .is_some_and(|(unter, datei)| {
            datei == name && (unter.starts_with("app-") || unter == "current" || crate::icons::ist_versioniert(unter))
        })
}

/// Gehört ein Programm (Pfad der EXE, klein geschrieben) zu diesem Ziel?
fn gehoert_zu(ziel: &Ziel, programm: &str) -> bool {
    match ziel {
        Ziel::Exe(pfad) => exe_passt(pfad, programm),
        // Store-Apps liegen in "…\WindowsApps\Paketname_1.2.3.0_x64__Kennung\…"
        Ziel::Store(name, kennung) => {
            programm.contains(&format!(r"\{name}_")) && programm.contains(&format!("__{kennung}"))
        }
        Ziel::Steam(_) | Ziel::Aumid(_) | Ziel::Unbekannt => false, // Aumid: siehe fenster_passt
    }
}

/// Gehört dieses Fenster zur App mit diesem Ziel?
/// `programme`: von `laufende_programme`
pub fn fenster_gehoert_zu(ziel: &Ziel, fenster: HWND, programme: &[(HWND, String)]) -> bool {
    passende_fenster(ziel, programme).contains(&fenster)
}

/// Die Hauptfenster einer App — das vorderste zuerst (so liefert Windows sie)
pub fn fenster_von(ziel: &Ziel) -> Vec<HWND> {
    if matches!(ziel, Ziel::Steam(_) | Ziel::Unbekannt) {
        return Vec::new(); // da wissen wir nicht, welche EXE dahintersteckt
    }
    passende_fenster(ziel, &hauptfenster())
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
pub unsafe fn nach_vorne(fenster: HWND) {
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

/// Ist ein Steam-Spiel sicher nicht mehr installiert? Steam legt für jedes installierte Spiel in
/// einer seiner Bibliotheken eine Datei "appmanifest_<Nummer>.acf" an.
pub fn steam_deinstalliert(nummer: u64) -> bool {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    if nummer > u32::MAX as u64 {
        return false; // selbst hinzugefügtes Nicht-Steam-Spiel
    }
    crate::update::registry_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
        .and_then(|steam| std::fs::read_to_string(format!("{steam}/steamapps/libraryfolders.vdf")).ok())
        .is_some_and(|vdf| manifest_fehlt(&vdf, nummer))
}

/// `vdf`: Steams Liste der Bibliotheken. Ist eine gerade nicht erreichbar (Platte abgesteckt),
/// könnte das Spiel dort liegen → gilt als vorhanden.
fn manifest_fehlt(vdf: &str, nummer: u64) -> bool {
    let ordner: Vec<std::path::PathBuf> = vdf
        .lines()
        .filter_map(|z| z.trim().strip_prefix("\"path\""))
        .map(|z| Path::new(&z.trim().trim_matches('"').replace("\\\\", "\\")).join("steamapps"))
        .collect();
    !ordner.is_empty()
        && ordner
            .iter()
            .all(|o| o.is_dir() && matches!(o.join(format!("appmanifest_{nummer}.acf")).try_exists(), Ok(false)))
}

/// Eine Zahl (DWORD) aus HKEY_CURRENT_USER lesen
fn registry_zahl(schluessel: &str, wert: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let (s, w) = (crate::icons::breit(schluessel), crate::icons::breit(wert));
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
    pfad_von_prozess(pid)
}

/// Pfad der EXE eines Prozesses (klein geschrieben)
unsafe fn pfad_von_prozess(pid: u32) -> Option<String> {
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

/// Wohin zeigt eine Verknüpfung (.lnk)?
/// None, wenn die Verknüpfung Zusätze hat (z. B. Valorant: RiotClientServices.exe
/// --launch-product=valorant). Dann ist die EXE nur ein Starter für etwas anderes — sie zu
/// beobachten würde das falsche Programm treffen.
pub(crate) fn verknuepfung_aufloesen(pfad: &str) -> Option<String> {
    verknuepfung_lesen(pfad).filter(|(_, hat_zusaetze)| !hat_zusaetze).map(|(ziel, _)| ziel)
}

/// Eine Verknüpfung (.lnk) lesen: (Ziel, hat sie Zusätze?). Über den Windows-Baustein "ShellLink".
/// (COM-Objekt: wir rufen seine Funktionen direkt über ihre Nummer in der Funktionstabelle auf.)
pub(crate) fn verknuepfung_lesen(pfad: &str) -> Option<(String, bool)> {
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

            let pfad_w: Vec<u16> = crate::icons::breit(pfad);
            if load(datei, pfad_w.as_ptr(), 0) >= 0 {
                let mut puffer = [0u16; 1024];
                // WIN32_FIND_DATAW ist 592 Bytes groß — wir brauchen sie nicht, geben aber Platz
                let mut find_daten = [0u8; 600];
                if get_path(link, puffer.as_mut_ptr(), puffer.len() as i32, find_daten.as_mut_ptr() as *mut c_void, 0)
                    >= 0
                {
                    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(0);
                    let mut zusaetze = [0u16; 512];
                    let hat_zusaetze = get_arguments(link, zusaetze.as_mut_ptr(), zusaetze.len() as i32) >= 0
                        && zusaetze.iter().take_while(|&&z| z != 0).any(|&z| z != b' ' as u16);
                    if laenge > 0 {
                        ergebnis = Some((String::from_utf16_lossy(&puffer[..laenge]), hat_zusaetze));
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
    fn beenden_trifft_nur_die_app() {
        let discord = r"c:\users\k\appdata\local\discord\discord.exe".to_string();
        let explorer = r"c:\windows\explorer.exe".to_string();
        let prozesse = [
            (1, discord.clone()),
            (2, r"c:\users\k\appdata\local\discord\app-1.0\discord.exe".to_string()),
            (3, r"c:\program files\quiver\quiver.exe".to_string()),
            (4, explorer.clone()),
        ];
        assert_eq!(zu_beenden(&[discord], &prozesse, 3), vec![1, 2]);
        assert!(zu_beenden(&[explorer], &prozesse, 3).is_empty());
        assert!(zu_beenden(&[r"c:\program files\quiver\quiver.exe".into()], &prozesse, 3).is_empty());
    }

    #[test]
    fn steam_spiel_deinstalliert() {
        let tmp = std::env::temp_dir().join(format!("quiver_steam_{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("steamapps")).unwrap();
        std::fs::write(tmp.join("steamapps/appmanifest_10.acf"), "").unwrap();
        let vdf = format!("\"0\"\n{{\n\t\"path\"\t\t\"{}\"\n}}\n", tmp.display());
        assert!(!manifest_fehlt(&vdf, 10));
        assert!(manifest_fehlt(&vdf, 20));
        // Zweite Bibliothek nicht erreichbar → unsicher → gilt als vorhanden
        assert!(!manifest_fehlt(&format!("{vdf}\t\"path\"\t\t\"/platte/abgesteckt\"\n"), 20));
        assert!(!manifest_fehlt("", 20));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn exe_in_versions_ordner() {
        let ziel = r"c:\users\k\appdata\local\discord\discord.exe";
        assert!(exe_passt(ziel, ziel));
        assert!(exe_passt(ziel, r"c:\users\k\appdata\local\discord\app-1.0.9270\discord.exe"));
        assert!(!exe_passt(ziel, r"c:\users\k\appdata\local\discord\app-1.0.9270\update.exe"));
        assert!(!exe_passt(ziel, r"c:\users\k\appdata\local\discordptb\discord.exe"));
        assert!(exe_passt(r"c:\x\a.exe", r"c:\x\current\a.exe"));
        assert!(exe_passt(r"c:\x\a.exe", r"c:\x\2.10.1\a.exe"));
        assert!(!exe_passt(r"d:\spiele\launcher.exe", r"d:\spiele\anderes\launcher.exe"));
    }

    #[test]
    fn helium_wird_app_kennung() {
        assert!(matches!(ziel_von(r"shell:AppsFolder\Helium.UJWQB7"), Ziel::Aumid(k) if k == "helium.ujwqb7"));
    }

    #[test]
    fn store_app_erkennen() {
        let ziel = ziel_von(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        let pfad = r"c:\program files\windowsapps\microsoft.windowscalculator_11.2405.2.0_x64__8wekyb3d8bbwe\calculatorapp.exe";
        assert!(gehoert_zu(&ziel, pfad));
        assert!(!gehoert_zu(&ziel, r"c:\windows\explorer.exe"));
        assert_eq!(fenster_stand(&ziel, &[(null_mut(), pfad.to_string()), (null_mut(), pfad.to_string())]).0, 2);
    }

    #[test]
    fn exe_erkennen() {
        let ziel = ziel_von(r"C:\Windows\explorer.exe");
        assert!(gehoert_zu(&ziel, r"c:\windows\explorer.exe"));
        // ein Eintrag pro Fenster
        let liste = [r"c:\a.exe", r"c:\windows\explorer.exe", r"c:\windows\explorer.exe", r"c:\z.exe"]
            .map(|p| (null_mut(), p.to_string()));
        assert_eq!(fenster_stand(&ziel, &liste).0, 2);
        assert_eq!(fenster_stand(&ziel_von(r"C:\b.exe"), &liste).0, 0);
        assert!(fenster_von(&Ziel::Unbekannt).is_empty());
    }
}

/// Die App-Kennung (AppUserModelID), die ein Programm seinem Fenster gegeben hat — falls es eine hat.
unsafe fn app_kennung(fenster: HWND) -> Option<String> {
    use windows_sys::Win32::Foundation::PROPERTYKEY;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::PropertiesSystem::SHGetPropertyStoreForWindow;
    const IID_PROPERTY_STORE: GUID = GUID::from_u128(0x886D8EEB_8CF2_4446_8D02_CDBA1DBDCF99);
    const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    let mut speicher: *mut c_void = null_mut();
    if SHGetPropertyStoreForWindow(fenster, &IID_PROPERTY_STORE, &mut speicher) < 0 || speicher.is_null() {
        return None;
    }
    let tabelle = *(speicher as *const *const usize);
    type GetValue = unsafe extern "system" fn(*mut c_void, *const PROPERTYKEY, *mut [u64; 3]) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    let get_value: GetValue = std::mem::transmute(*tabelle.add(5));
    let release: Release = std::mem::transmute(*tabelle.add(2));
    // PROPVARIANT: Typ in den ersten 2 Bytes, bei Text (VT_LPWSTR = 31) der Zeiger ab Byte 8
    let mut wert = [0u64; 3];
    let mut kennung = None;
    if get_value(speicher, &APP_ID, &mut wert) >= 0 && (wert[0] & 0xFFFF) == 31 {
        let text = wert[1] as *mut u16;
        if !text.is_null() {
            let laenge = (0..).take_while(|&i| *text.add(i) != 0).count();
            kennung = Some(String::from_utf16_lossy(std::slice::from_raw_parts(text, laenge)));
            CoTaskMemFree(text as *const c_void);
        }
    }
    release(speicher);
    kennung
}
