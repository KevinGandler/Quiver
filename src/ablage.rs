// ablage.rs — modernes Drag & Drop ("OLE") für die Docks.
//
// Die alte Methode (WM_DROPFILES) versteht nur echte Dateien und meldet sich erst beim
// Loslassen. Diese hier:
//   - versteht auch Einträge aus dem Startmenü (Apps, Store-Apps)
//   - meldet sich schon beim DRÜBERZIEHEN → das Dock kann eine Lücke aufmachen
//
// Technisch: Wir bauen ein kleines "COM-Objekt" (IDropTarget) — ein Bündel aus Funktionen,
// das Windows während des Ziehens aufruft (betreten, drüber, verlassen, fallen lassen).

use crate::dock;
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::core::{GUID, PWSTR};
use windows_sys::w;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::Com::{CLSIDFromString, CoTaskMemFree};
use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::{RegisterDragDrop, RevokeDragDrop};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    DragQueryFileW, ILCombine, ILFree, SHCreateItemFromIDList, SHGetKnownFolderPath, SHGetNameFromIDList, HDROP,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};

/// Etwas, das aufs Dock gezogen wird
#[derive(Clone, Debug)]
pub struct Gezogen {
    pub pfad: String,
    pub name: Option<String>, // Anzeigename (z. B. "Rechner" aus dem Startmenü)
}

// Was beim Loslassen passiert (Windows zeigt daran den passenden Mauszeiger)
pub const EFFEKT_KEINER: u32 = 0;
pub const EFFEKT_KOPIEREN: u32 = 1;
pub const EFFEKT_VERSCHIEBEN: u32 = 2;
pub const EFFEKT_VERKNUEPFEN: u32 = 4;

// ── Das COM-Objekt ─────────────────────────────────────────

#[repr(C)]
struct Punkt {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Funktionen {
    query_interface: unsafe extern "system" fn(*mut Ziel, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut Ziel) -> u32,
    release: unsafe extern "system" fn(*mut Ziel) -> u32,
    drag_enter: unsafe extern "system" fn(*mut Ziel, *mut c_void, u32, Punkt, *mut u32) -> i32,
    drag_over: unsafe extern "system" fn(*mut Ziel, u32, Punkt, *mut u32) -> i32,
    drag_leave: unsafe extern "system" fn(*mut Ziel) -> i32,
    drop: unsafe extern "system" fn(*mut Ziel, *mut c_void, u32, Punkt, *mut u32) -> i32,
}

#[repr(C)]
struct Ziel {
    funktionen: &'static Funktionen,
    zaehler: AtomicU32,
    fenster: HWND,
    gezogen: RefCell<Vec<Gezogen>>,
}

static FUNKTIONEN: Funktionen =
    Funktionen { query_interface, add_ref, release, drag_enter, drag_over, drag_leave, drop: fallen };

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_IDROPTARGET: GUID = GUID::from_u128(0x00000122_0000_0000_C000_000000000046);

fn gleich(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

unsafe extern "system" fn query_interface(ziel: *mut Ziel, iid: *const GUID, ergebnis: *mut *mut c_void) -> i32 {
    if gleich(&*iid, &IID_IUNKNOWN) || gleich(&*iid, &IID_IDROPTARGET) {
        *ergebnis = ziel as *mut c_void;
        add_ref(ziel);
        0
    } else {
        *ergebnis = null_mut();
        0x80004002u32 as i32 // E_NOINTERFACE
    }
}

unsafe extern "system" fn add_ref(ziel: *mut Ziel) -> u32 {
    (*ziel).zaehler.fetch_add(1, Ordering::SeqCst) + 1
}

unsafe extern "system" fn release(ziel: *mut Ziel) -> u32 {
    let rest = (*ziel).zaehler.fetch_sub(1, Ordering::SeqCst) - 1;
    if rest == 0 {
        drop(Box::from_raw(ziel));
    }
    rest
}

unsafe extern "system" fn drag_enter(
    ziel: *mut Ziel,
    daten: *mut c_void,
    _tasten: u32,
    pt: Punkt,
    effekt: *mut u32,
) -> i32 {
    let gezogen = auslesen(daten);
    let erlaubt = *effekt;
    *effekt = if !gezogen.is_empty() && dock::ablage_betreten((*ziel).fenster, gezogen.clone()) {
        dock::ablage_ueber((*ziel).fenster, pt.x, pt.y, erlaubt)
    } else {
        EFFEKT_KEINER
    };
    *(*ziel).gezogen.borrow_mut() = gezogen;
    0
}

unsafe extern "system" fn drag_over(ziel: *mut Ziel, _tasten: u32, pt: Punkt, effekt: *mut u32) -> i32 {
    *effekt = if (*ziel).gezogen.borrow().is_empty() {
        EFFEKT_KEINER
    } else {
        dock::ablage_ueber((*ziel).fenster, pt.x, pt.y, *effekt)
    };
    0
}

unsafe extern "system" fn drag_leave(ziel: *mut Ziel) -> i32 {
    (*ziel).gezogen.borrow_mut().clear();
    dock::ablage_verlassen((*ziel).fenster);
    0
}

unsafe extern "system" fn fallen(
    ziel: *mut Ziel,
    _daten: *mut c_void,
    _tasten: u32,
    pt: Punkt,
    effekt: *mut u32,
) -> i32 {
    let gezogen = std::mem::take(&mut *(*ziel).gezogen.borrow_mut());
    *effekt =
        if gezogen.is_empty() { EFFEKT_KEINER } else { dock::ablage_fallen((*ziel).fenster, pt.x, pt.y, *effekt) };
    0
}

/// Ein Dock-Fenster für Drag & Drop anmelden. `false` = hat nicht geklappt (dann alte Methode).
pub fn anmelden(fenster: HWND) -> bool {
    let ziel = Box::into_raw(Box::new(Ziel {
        funktionen: &FUNKTIONEN,
        zaehler: AtomicU32::new(1),
        fenster,
        gezogen: RefCell::new(Vec::new()),
    }));
    let ok = unsafe { RegisterDragDrop(fenster, ziel as *mut c_void) } >= 0;
    unsafe {
        release(ziel); // Windows hält jetzt selbst eine Referenz (oder es hat nicht geklappt → weg)
    }
    ok
}

/// Abmelden (bevor das Fenster geschlossen wird)
pub fn abmelden(fenster: HWND) {
    unsafe {
        RevokeDragDrop(fenster);
    }
}

// ── Gezogene Daten auslesen ────────────────────────────────

#[repr(C)]
struct Format {
    cf: u16,
    ptd: *mut c_void,
    aspekt: u32,
    index: i32,
    medium: u32,
}

#[repr(C)]
struct Medium {
    art: u32,
    handle: *mut c_void,
    besitzer: *mut c_void,
}

/// Holt Daten in einem bestimmten Format aus dem gezogenen Paket (IDataObject::GetData)
unsafe fn hole(daten: *mut c_void, cf: u32) -> Option<Medium> {
    type GetData = unsafe extern "system" fn(*mut c_void, *const Format, *mut Medium) -> i32;
    let tabelle = *(daten as *const *const usize);
    let get_data: GetData = std::mem::transmute(*tabelle.add(3));
    let format = Format { cf: cf as u16, ptd: null_mut(), aspekt: 1, index: -1, medium: 1 /* HGLOBAL */ };
    let mut medium = Medium { art: 0, handle: null_mut(), besitzer: null_mut() };
    (get_data(daten, &format, &mut medium) >= 0 && !medium.handle.is_null()).then_some(medium)
}

unsafe fn freigeben(medium: Medium) {
    if medium.besitzer.is_null() {
        GlobalFree(medium.handle);
    } else {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        let tabelle = *(medium.besitzer as *const *const usize);
        let release: Release = std::mem::transmute(*tabelle.add(2));
        release(medium.besitzer);
    }
}

/// Die Dateipfade aus einer HDROP-Liste
pub unsafe fn hdrop_pfade(ablage: HDROP) -> Vec<String> {
    let anzahl = DragQueryFileW(ablage, u32::MAX, null_mut(), 0);
    (0..anzahl)
        .map(|i| {
            let laenge = DragQueryFileW(ablage, i, null_mut(), 0) as usize;
            let mut puffer = vec![0u16; laenge + 1];
            DragQueryFileW(ablage, i, puffer.as_mut_ptr(), puffer.len() as u32);
            String::from_utf16_lossy(&puffer[..laenge])
        })
        .collect()
}

/// Liest aus, was gezogen wird: echte Dateien, oder Shell-Einträge (z. B. aus dem Startmenü)
unsafe fn auslesen(daten: *mut c_void) -> Vec<Gezogen> {
    if daten.is_null() {
        return Vec::new();
    }
    // 1) Echte Dateien (aus dem Explorer, vom Desktop ...)
    if let Some(medium) = hole(daten, 15 /* CF_HDROP */) {
        let ablage = medium.handle as HDROP;
        let mut liste = Vec::new();
        for pfad in hdrop_pfade(ablage) {
            protokoll(&format!("HDROP: {pfad}"));
            // Nur echte, vorhandene Dateien zählen. Manche Quellen (Startmenü) liefern hier Unsinn.
            if Path::new(&pfad).exists() {
                liste.push(Gezogen { pfad, name: None });
            }
        }
        freigeben(medium);
        if !liste.is_empty() {
            return liste;
        }
    }

    // 2) Shell-Einträge ("Shell IDList Array") — so verschickt das Startmenü seine Apps
    let cf = RegisterClipboardFormatW(w!("Shell IDList Array"));
    let Some(medium) = hole(daten, cf) else { return Vec::new() };
    let mut liste = Vec::new();
    let anfang = GlobalLock(medium.handle) as *const u8;
    if !anfang.is_null() {
        // Aufbau: Anzahl, dann Abstände zu: Ordner, Eintrag 1, Eintrag 2 ...
        let anzahl = *(anfang as *const u32) as usize;
        let abstaende = anfang.add(4) as *const u32;
        let ordner = anfang.add(*abstaende as usize) as *const ITEMIDLIST;
        for i in 1..=anzahl {
            let eintrag = anfang.add(*abstaende.add(i) as usize) as *const ITEMIDLIST;
            let ganz = ILCombine(ordner, eintrag);
            if ganz.is_null() {
                continue;
            }
            let pfad = shell_eintrag_pfad(ganz);
            if let Some(pfad) = pfad {
                liste.push(Gezogen { pfad, name: name_von(ganz, SIGDN_NORMALDISPLAY) });
            }
            ILFree(ganz);
        }
        GlobalUnlock(medium.handle);
    }
    freigeben(medium);
    liste
}

/// Findet für einen Shell-Eintrag (z. B. aus dem Startmenü) einen Pfad, mit dem wir die App
/// später starten und ihr Icon laden können. Reihenfolge – das Beste zuerst:
///   1) echte Datei (z. B. eine Verknüpfung .lnk)
///   2) das Ziel-Programm, auf das der Startmenü-Eintrag zeigt (echte EXE → "Als Admin" geht)
///   3) die App-Kennung (Store-Apps) → "shell:AppsFolder\Kennung"
///   4) der interne Shell-Name als Notlösung
unsafe fn shell_eintrag_pfad(ganz: *const ITEMIDLIST) -> Option<String> {
    let datei = name_von(ganz, SIGDN_FILESYSPATH);
    let analyse = name_von(ganz, SIGDN_DESKTOPABSOLUTEPARSING);
    let ziel = eigenschaft(ganz, &LINK_ZIEL);
    let kennung = eigenschaft(ganz, &APP_KENNUNG);
    let zusaetze = eigenschaft(ganz, &LINK_ZUSAETZE).filter(|z| !z.trim().is_empty());
    protokoll(&format!(
        "Shell: datei={datei:?} analyse={analyse:?} ziel={ziel:?} kennung={kennung:?} zusaetze={zusaetze:?}"
    ));

    if let Some(d) = datei.filter(|d| Path::new(d).exists()) {
        return Some(d);
    }
    // Verknüpfung MIT Zusätzen (z. B. Valorant = RiotClientServices.exe --launch-product=valorant,
    // Discord = Update.exe --processStart Discord.exe): NICHT die nackte EXE nehmen — die würde
    // ohne die Zusätze das Falsche starten. Stattdessen die Verknüpfung selbst.
    if zusaetze.is_some() {
        if let Some(n) = analyse.as_deref().and_then(startmenue_pfad) {
            return Some(n);
        }
        if let Some(k) = kennung.clone() {
            return Some(format!("shell:AppsFolder\\{k}"));
        }
    }
    // Echte EXE — außer sie liegt in einem Versions-Ordner (z. B. ...\app-1.2.3\) und es gibt
    // eine App-Kennung: Dann lieber die Kennung, die überlebt auch Updates der App.
    if let Some(z) = ziel.filter(|z| Path::new(z).is_file() && !(crate::icons::ist_versioniert(z) && kennung.is_some()))
    {
        return Some(z);
    }
    if let Some(n) = analyse.as_deref().and_then(startmenue_pfad) {
        // Liefert schon eine echte EXE? Dann die nehmen.
        if Path::new(&n).is_file() {
            return Some(n);
        }
    }
    if let Some(k) = kennung {
        return Some(format!("shell:AppsFolder\\{k}"));
    }
    if let Some(n) = analyse.as_deref().and_then(startmenue_pfad) {
        return Some(n);
    }
    // Notlösung: "shell:::{…}\…" versteht Windows beim Starten und für das Icon
    analyse.filter(|a| a.starts_with("::")).map(|a| format!("shell:{a}"))
}

/// Eine "Eigenschaft" (PROPERTYKEY) – Kennung + Nummer
#[repr(C)]
struct Schluessel {
    gruppe: GUID,
    nummer: u32,
}
/// System.Link.TargetParsingPath – wohin zeigt der Eintrag (z. B. C:\…\chrome.exe)
const LINK_ZIEL: Schluessel = Schluessel { gruppe: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), nummer: 2 };
/// System.Link.Arguments – Zusätze der Verknüpfung (z. B. "--launch-product=valorant")
const LINK_ZUSAETZE: Schluessel =
    Schluessel { gruppe: GUID::from_u128(0x436F2667_14E2_4FEB_B30A_146C53B5B674), nummer: 100 };
/// System.AppUserModel.ID – die App-Kennung (bei Store-Apps z. B. Microsoft.WindowsCalculator_…!App)
const APP_KENNUNG: Schluessel =
    Schluessel { gruppe: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), nummer: 5 };

/// Liest eine Text-Eigenschaft eines Shell-Eintrags (über IShellItem2::GetString)
unsafe fn eigenschaft(eintrag: *const ITEMIDLIST, schluessel: &Schluessel) -> Option<String> {
    const IID_ISHELLITEM2: GUID = GUID::from_u128(0x7E9FB0D3_919F_4307_AB2E_9B1860310C93);
    let mut objekt: *mut c_void = null_mut();
    if SHCreateItemFromIDList(eintrag, &IID_ISHELLITEM2, &mut objekt) < 0 || objekt.is_null() {
        return None;
    }
    let tabelle = *(objekt as *const *const usize);
    type GetString = unsafe extern "system" fn(*mut c_void, *const Schluessel, *mut PWSTR) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    let get_string: GetString = std::mem::transmute(*tabelle.add(17));
    let release: Release = std::mem::transmute(*tabelle.add(2));
    let mut text: PWSTR = null_mut();
    let ergebnis = if get_string(objekt, schluessel, &mut text) >= 0 && !text.is_null() {
        let laenge = (0..).take_while(|&i| *text.add(i) != 0).count();
        let t = String::from_utf16_lossy(std::slice::from_raw_parts(text, laenge));
        CoTaskMemFree(text as *const c_void);
        (!t.is_empty()).then_some(t)
    } else {
        None
    };
    release(objekt);
    ergebnis
}

/// Schreibt mit, was beim Drag & Drop ankommt: %APPDATA%\Quiver\ablage.log
/// (Hilft bei der Fehlersuche, wenn eine Quelle etwas Unerwartetes schickt.)
fn protokoll(zeile: &str) {
    use std::io::Write;
    // Nur beim Entwickeln (cargo run ohne --release) — im fertigen Programm keine Schreibzugriffe
    if !cfg!(debug_assertions) {
        return;
    }
    let pfad = crate::config::config_pfad().with_file_name("ablage.log");
    // Datei klein halten: ab 64 KB neu anfangen
    if std::fs::metadata(&pfad).map(|m| m.len() > 64 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&pfad);
    }
    if let Ok(mut datei) = std::fs::OpenOptions::new().create(true).append(true).open(&pfad) {
        let _ = writeln!(datei, "{zeile}");
    }
}

/// Name eines Shell-Eintrags in der gewünschten Form
unsafe fn name_von(eintrag: *const ITEMIDLIST, art: i32) -> Option<String> {
    let mut text: PWSTR = null_mut();
    if SHGetNameFromIDList(eintrag, art, &mut text) < 0 || text.is_null() {
        return None;
    }
    let laenge = (0..).take_while(|&i| *text.add(i) != 0).count();
    let ergebnis = String::from_utf16_lossy(std::slice::from_raw_parts(text, laenge));
    CoTaskMemFree(text as *const c_void);
    (!ergebnis.is_empty()).then_some(ergebnis)
}

/// Startmenü-Apps heißen intern z. B.
///   ::{4234D49B-…}\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App   (Store-App)
///   ::{4234D49B-…}\{6D809377-…}\Steam\steam.exe                    (normales Programm)
/// Store-Apps → "shell:AppsFolder\…". Normale Programme → echter Pfad zur EXE (besser:
/// dann gehen auch "Als Administrator", "Speicherort öffnen" und der Punkt für laufende Apps).
fn startmenue_pfad(name: &str) -> Option<String> {
    const APPS: &str = "::{4234d49b-0245-4df3-b780-3893943456e1}\\";
    let rest = name.get(APPS.len()..).filter(|_| name.to_lowercase().starts_with(APPS))?;

    // "{Ordner-Kennung}\Unterpfad" → echten Ordner nachschlagen
    if rest.starts_with('{') {
        if let Some((kennung, unterpfad)) = rest.split_once("}\\") {
            if let Some(ordner) = bekannter_ordner(&format!("{kennung}}}")) {
                let pfad = Path::new(&ordner).join(unterpfad);
                if pfad.exists() {
                    return Some(pfad.to_string_lossy().into_owned());
                }
            }
        }
    }
    Some(format!("shell:AppsFolder\\{rest}"))
}

/// Windows-"bekannter Ordner" (z. B. Programme, System32) aus seiner Kennung
fn bekannter_ordner(kennung: &str) -> Option<String> {
    unsafe {
        let kennung_w: Vec<u16> = crate::icons::breit(kennung);
        let mut guid: GUID = std::mem::zeroed();
        if CLSIDFromString(kennung_w.as_ptr(), &mut guid) < 0 {
            return None;
        }
        let mut text: PWSTR = null_mut();
        if SHGetKnownFolderPath(&guid, 0, null_mut(), &mut text) < 0 || text.is_null() {
            return None;
        }
        let laenge = (0..).take_while(|&i| *text.add(i) != 0).count();
        let ergebnis = String::from_utf16_lossy(std::slice::from_raw_parts(text, laenge));
        CoTaskMemFree(text as *const c_void);
        Some(ergebnis)
    }
}

// ═══════════════════════════════════════════════════════════════
//  Raus-Ziehen: ein Icon aus dem Dock auf den Desktop (oder in einen Ordner) ziehen
// ═══════════════════════════════════════════════════════════════
//
// Sobald ein Icon aus allen Docks herausgezogen wird, übergeben wir an das ganz normale
// Windows-Drag & Drop — als würdest du die Datei im Explorer ziehen. Dann kann der Desktop
// (oder jeder Explorer-Ordner) sie annehmen und legt dort eine Verknüpfung an.
// Wichtig: Wir erlauben nie "Verschieben" — deine echten Dateien bleiben, wo sie sind.

/// Wie das Ziehen ausging
pub enum ZiehErgebnis {
    /// Irgendwo angenommen (Desktop, Ordner, anderes Dock)
    Abgelegt,
    /// Losgelassen, aber niemand wollte es haben
    Abgelehnt,
    /// Mit Esc abgebrochen
    Abgebrochen,
    /// Ging gar nicht erst los (z. B. Datei gibt es nicht mehr) → Icon bleibt im Dock
    Fehler,
}

/// Startet das Windows-Drag & Drop für `pfad`. Kehrt erst zurück, wenn losgelassen wurde.
/// `bild`: Icon (vormultipliziert, BGRA), das unter der Maus mitwandert.
pub fn ziehen_starten(fenster: HWND, pfad: &str, bild: Option<&crate::icons::Icon>) -> ZiehErgebnis {
    use windows_sys::Win32::UI::Shell::{SHDoDragDrop, SHParseDisplayName};
    const IID_ISHELLITEM: GUID = GUID::from_u128(0x43826D1E_E718_42EE_BC55_A1E261C37BFE);
    const IID_IDATAOBJECT: GUID = GUID::from_u128(0x0000010E_0000_0000_C000_000000000046);
    const BHID_DATAOBJECT: GUID = GUID::from_u128(0xB8C0BD9F_ED24_455C_83E6_D5390C4FE8C4);
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type BindToHandler =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> i32;

    unsafe {
        // 1) Pfad → Shell-Adresse → Shell-Eintrag → "Datenobjekt" (das, was beim Ziehen übergeben wird)
        let breit: Vec<u16> = crate::icons::breit(pfad);
        let mut adresse: *mut ITEMIDLIST = null_mut();
        if SHParseDisplayName(breit.as_ptr(), null_mut(), &mut adresse, 0, null_mut()) < 0 || adresse.is_null() {
            return ZiehErgebnis::Fehler;
        }
        let mut eintrag: *mut c_void = null_mut();
        let ok = SHCreateItemFromIDList(adresse, &IID_ISHELLITEM, &mut eintrag);
        ILFree(adresse);
        if ok < 0 || eintrag.is_null() {
            return ZiehErgebnis::Fehler;
        }
        let tabelle = *(eintrag as *const *const usize);
        let binden: BindToHandler = std::mem::transmute(*tabelle.add(3));
        let freigeben_eintrag: Release = std::mem::transmute(*tabelle.add(2));
        let mut daten: *mut c_void = null_mut();
        let ok = binden(eintrag, null_mut(), &BHID_DATAOBJECT, &IID_IDATAOBJECT, &mut daten);
        freigeben_eintrag(eintrag);
        if ok < 0 || daten.is_null() {
            return ZiehErgebnis::Fehler;
        }

        // 2) Unser Icon als Bild unter der Maus
        if let Some(icon) = bild {
            ziehbild_setzen(daten, icon);
        }

        // 3) Was darf das Ziel tun? Verknüpfungen (.lnk/.url) dürfen kopiert werden (dann liegt
        //    genau dieselbe Verknüpfung auf dem Desktop). Alles andere — EXE, Ordner, Store-Apps,
        //    Dokumente — nur als neue Verknüpfung. NIE verschieben.
        let klein = pfad.to_lowercase();
        let erlaubt = if klein.ends_with(".lnk") || klein.ends_with(".url") {
            EFFEKT_KOPIEREN | EFFEKT_VERKNUEPFEN
        } else {
            EFFEKT_VERKNUEPFEN
        };
        let mut effekt: u32 = 0;
        let ergebnis = SHDoDragDrop(fenster, daten, null_mut(), erlaubt, &mut effekt);
        let tabelle = *(daten as *const *const usize);
        let freigeben_daten: Release = std::mem::transmute(*tabelle.add(2));
        freigeben_daten(daten);

        const DRAGDROP_S_DROP: i32 = 0x0004_0100;
        match ergebnis {
            DRAGDROP_S_DROP if effekt != EFFEKT_KEINER => ZiehErgebnis::Abgelegt,
            DRAGDROP_S_DROP => ZiehErgebnis::Abgelehnt,
            _ => ZiehErgebnis::Abgebrochen,
        }
    }
}

/// Gibt Windows unser Icon als Bild, das beim Ziehen unter der Maus angezeigt wird
unsafe fn ziehbild_setzen(daten: *mut c_void, icon: &crate::icons::Icon) {
    use windows_sys::Win32::Foundation::{POINT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    const CLSID_DRAGDROPHELPER: GUID = GUID::from_u128(0x4657278A_411B_11D2_839A_00C04FD918D0);
    const IID_IDRAGSOURCEHELPER: GUID = GUID::from_u128(0xDE5BF786_477A_11D2_839D_00C04FD918D0);
    #[repr(C)]
    struct ZiehBild {
        groesse: SIZE,
        versatz: POINT,
        bild: *mut c_void,
        farbschluessel: u32,
    }
    type InitializeFromBitmap = unsafe extern "system" fn(*mut c_void, *const ZiehBild, *mut c_void) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;

    let mut helfer: *mut c_void = null_mut();
    if CoCreateInstance(&CLSID_DRAGDROPHELPER, null_mut(), CLSCTX_INPROC_SERVER, &IID_IDRAGSOURCEHELPER, &mut helfer)
        < 0
        || helfer.is_null()
    {
        return;
    }
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: icon.breite,
        biHeight: -icon.hoehe,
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
    let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut ziel, null_mut(), 0);
    let tabelle = *(helfer as *const *const usize);
    let freigeben: Release = std::mem::transmute(*tabelle.add(2));
    if !bitmap.is_null() && !ziel.is_null() {
        std::ptr::copy_nonoverlapping(icon.pixel.as_ptr(), ziel as *mut u32, icon.pixel.len());
        let bild = ZiehBild {
            groesse: SIZE { cx: icon.breite, cy: icon.hoehe },
            versatz: POINT { x: icon.breite / 2, y: icon.hoehe / 2 },
            bild: bitmap as *mut c_void,
            farbschluessel: 0xFFFF_FFFF, // CLR_NONE: kein "durchsichtige Farbe"-Trick, wir haben Alpha
        };
        let init: InitializeFromBitmap = std::mem::transmute(*tabelle.add(3));
        // Bei Erfolg gehört das Bild ab jetzt Windows — sonst selbst aufräumen
        if init(helfer, &bild, daten) < 0 {
            DeleteObject(bitmap);
        }
    }
    freigeben(helfer);
}

/// Wohin zeigt ein Startmenü-Eintrag wie "shell:AppsFolder\\Kennung"? (Pfad zur EXE, falls es eine gibt)
pub fn startmenue_ziel(pfad: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::SHParseDisplayName;
    let breit: Vec<u16> = crate::icons::breit(pfad);
    unsafe {
        let mut adresse: *mut ITEMIDLIST = null_mut();
        if SHParseDisplayName(breit.as_ptr(), null_mut(), &mut adresse, 0, null_mut()) < 0 || adresse.is_null() {
            return None;
        }
        let ziel = eigenschaft(adresse, &LINK_ZIEL);
        // Mit Zusätzen startet die EXE etwas anderes (z. B. ein Spiel) → nicht beobachten
        let zusaetze = eigenschaft(adresse, &LINK_ZUSAETZE).filter(|z| !z.trim().is_empty());
        ILFree(adresse);
        ziel.filter(|z| z.to_lowercase().ends_with(".exe") && zusaetze.is_none())
    }
}

// ═══════════════════════════════════════════════════════════════
//  Alle Apps aus dem Startmenü (für "App hinzufügen …" im Einstellungsfenster)
// ═══════════════════════════════════════════════════════════════

/// Findet Windows diese Shell-Adresse (z. B. "shell:AppsFolder\…")?
pub fn shell_kennt(pfad: &str) -> bool {
    use windows_sys::Win32::UI::Shell::SHParseDisplayName;
    let breit: Vec<u16> = crate::icons::breit(pfad);
    unsafe {
        let mut adresse: *mut ITEMIDLIST = null_mut();
        let ok = SHParseDisplayName(breit.as_ptr(), null_mut(), &mut adresse, 0, null_mut()) >= 0;
        ILFree(adresse);
        ok
    }
}

/// Alle Apps, die das Startmenü unter "Alle Apps" zeigt — Programme UND Store-Apps.
/// Jeder Eintrag bekommt genau den Pfad, den er auch beim Reinziehen aus dem Startmenü bekäme.
/// Sortiert nach Name, ohne Doppelte und ohne "Deinstallieren"-Einträge. Dauert etwas
/// (bei vielen Apps ~1 s) → im Hintergrund aufrufen.
pub fn startmenue_apps() -> Vec<Gezogen> {
    if cfg!(not(windows)) {
        return beispiel_apps(); // Test-Umgebung (Linux) hat kein Startmenü
    }
    use windows_sys::Win32::UI::Shell::{SHGetIDListFromObject, SHParseDisplayName};
    const IID_ISHELLITEM: GUID = GUID::from_u128(0x43826D1E_E718_42EE_BC55_A1E261C37BFE);
    const BHID_ENUM_ITEMS: GUID = GUID::from_u128(0x94F60519_2850_4924_AA5A_D15E84868039);
    const IID_IENUM_SHELL_ITEMS: GUID = GUID::from_u128(0x70629033_E363_4A28_A567_0DB78006E6D7);
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type BindToHandler =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> i32;
    type Next = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> i32;

    let mut liste: Vec<Gezogen> = Vec::new();
    unsafe {
        // Der Ordner "Alle Apps" → Shell-Eintrag → seine Einträge der Reihe nach
        let mut ordner: *mut ITEMIDLIST = null_mut();
        if SHParseDisplayName(w!("shell:AppsFolder"), null_mut(), &mut ordner, 0, null_mut()) < 0 || ordner.is_null() {
            return liste;
        }
        let mut eintrag: *mut c_void = null_mut();
        let ok = SHCreateItemFromIDList(ordner, &IID_ISHELLITEM, &mut eintrag);
        ILFree(ordner);
        if ok < 0 || eintrag.is_null() {
            return liste;
        }
        let tabelle = *(eintrag as *const *const usize);
        let binden: BindToHandler = std::mem::transmute(*tabelle.add(3));
        let freigeben_eintrag: Release = std::mem::transmute(*tabelle.add(2));
        let mut aufzaehlung: *mut c_void = null_mut();
        let ok = binden(eintrag, null_mut(), &BHID_ENUM_ITEMS, &IID_IENUM_SHELL_ITEMS, &mut aufzaehlung);
        freigeben_eintrag(eintrag);
        if ok < 0 || aufzaehlung.is_null() {
            return liste;
        }
        let tabelle = *(aufzaehlung as *const *const usize);
        let naechster: Next = std::mem::transmute(*tabelle.add(3));
        let freigeben_liste: Release = std::mem::transmute(*tabelle.add(2));
        loop {
            let mut app: *mut c_void = null_mut();
            let mut anzahl = 0u32;
            // 0 = einer geliefert, 1 = Ende der Liste
            if naechster(aufzaehlung, 1, &mut app, &mut anzahl) != 0 || anzahl == 0 || app.is_null() {
                break;
            }
            let mut adresse: *mut ITEMIDLIST = null_mut();
            if SHGetIDListFromObject(app, &mut adresse) >= 0 && !adresse.is_null() {
                if let Some(pfad) = shell_eintrag_pfad(adresse) {
                    let name = name_von(adresse, SIGDN_NORMALDISPLAY);
                    liste.push(Gezogen { pfad, name });
                }
                ILFree(adresse);
            }
            let tabelle = *(app as *const *const usize);
            let freigeben_app: Release = std::mem::transmute(*tabelle.add(2));
            freigeben_app(app);
        }
        freigeben_liste(aufzaehlung);
    }
    aufbereiten(liste)
}

/// Nur für die Test-Umgebung (Linux): ein paar Beispiel-Apps
fn beispiel_apps() -> Vec<Gezogen> {
    let mut liste = vec![
        Gezogen { pfad: r"C:\Program Files\Mozilla Firefox\firefox.exe".into(), name: Some("Firefox".into()) },
        Gezogen {
            pfad: r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(),
            name: Some("Rechner".into()),
        },
        Gezogen { pfad: r"C:\Windows\explorer.exe".into(), name: Some("Datei-Explorer".into()) },
        Gezogen { pfad: r"C:\Windows\System32\notepad.exe".into(), name: Some("Editor".into()) },
        Gezogen { pfad: r"C:\Apps\Discord.exe".into(), name: Some("Discord".into()) },
        Gezogen { pfad: r"C:\Apps\Uninstall Discord.exe".into(), name: Some("Discord deinstallieren".into()) },
    ];
    for i in 1..=40 {
        liste.push(Gezogen {
            pfad: format!(r"C:\Programme\Beispiel {i}\app.exe"),
            name: Some(format!("Beispiel-App {i}")),
        });
    }
    aufbereiten(liste)
}

/// Vergleicht wie ein Mensch: "App 2" vor "App 10", groß/klein egal
fn natuerlich(a: &str, b: &str) -> std::cmp::Ordering {
    // In Stücke teilen: Zahlen als Zahl, alles andere als Text (klein geschrieben)
    fn stuecke(s: &str) -> Vec<(u64, String)> {
        let mut liste = Vec::new();
        let mut zahl = String::new();
        let mut text = String::new();
        for c in s.to_lowercase().chars() {
            if c.is_ascii_digit() {
                if !text.is_empty() {
                    liste.push((u64::MAX, std::mem::take(&mut text)));
                }
                zahl.push(c);
            } else {
                if !zahl.is_empty() {
                    liste.push((zahl.parse().unwrap_or(0), String::new()));
                    zahl.clear();
                }
                text.push(c);
            }
        }
        if !zahl.is_empty() {
            liste.push((zahl.parse().unwrap_or(0), String::new()));
        }
        if !text.is_empty() {
            liste.push((u64::MAX, text));
        }
        liste
    }
    stuecke(a).cmp(&stuecke(b))
}

/// Sortieren, Doppelte und Deinstallations-Einträge raus
fn aufbereiten(mut liste: Vec<Gezogen>) -> Vec<Gezogen> {
    liste.retain(|g| {
        let name = g.name.as_deref().unwrap_or("").to_lowercase();
        !(name.contains("deinstall") || name.contains("uninstall") || g.pfad.to_lowercase().contains("unins"))
    });
    for g in liste.iter_mut() {
        if g.name.is_none() {
            g.name = Path::new(&g.pfad).file_stem().map(|n| n.to_string_lossy().into_owned());
        }
    }
    liste.sort_by(|a, b| natuerlich(a.name.as_deref().unwrap_or(""), b.name.as_deref().unwrap_or("")));
    let mut gesehen: Vec<String> = Vec::new();
    liste.retain(|g| {
        let schluessel = g.pfad.to_lowercase();
        let neu = !gesehen.contains(&schluessel);
        gesehen.push(schluessel);
        neu
    });
    liste
}

#[cfg(test)]
mod tests {
    use super::natuerlich;
    use std::cmp::Ordering;

    #[test]
    fn natuerlich_sortieren() {
        assert_eq!(natuerlich("App 2", "App 10"), Ordering::Less);
        assert_eq!(natuerlich("app", "App"), Ordering::Equal);
        assert_eq!(natuerlich("Discord", "Firefox"), Ordering::Less);
        let mut v = vec!["Beispiel 10", "Beispiel 1", "Beispiel 2"];
        v.sort_by(|a, b| natuerlich(a, b));
        assert_eq!(v, ["Beispiel 1", "Beispiel 2", "Beispiel 10"]);
    }
}
