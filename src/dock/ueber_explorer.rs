// dock/ueber_explorer.rs — Programme vom Explorer starten lassen statt selbst.
//
// Startet Quiver ein Programm direkt (ShellExecute), wird Quiver sein "Elternprozess" — und der
// Task-Manager hängt dann Steam & Co. samt ihrem ganzen RAM unter Quiver. Darum bitten wir den
// laufenden Explorer (den Desktop), das Programm für uns zu öffnen. Für Windows ist das wie ein
// Doppelklick auf dem Desktop, und jede App steht im Task-Manager für sich.
//
// Der Weg zum Explorer geht über ein paar COM-Schnittstellen (Shell-Fenster → Desktop-Ansicht →
// Shell.Application). Klappt irgendwas davon nicht (z. B. Explorer gerade neu gestartet), gibt
// `starten` false zurück und Quiver startet das Programm wie bisher selbst.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::core::{BSTR, GUID, HRESULT};
use windows_sys::Win32::Foundation::{SysAllocString, SysFreeString};
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows_sys::Win32::UI::Shell::{ShellWindows, CSIDL_DESKTOP, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH};

const IID_SHELL_WINDOWS: GUID = GUID::from_u128(0x85cb6900_4d95_11cf_960c_0080c7f4ee85);
const IID_SERVICE_PROVIDER: GUID = GUID::from_u128(0x6d5140c1_7436_11ce_8034_00aa006009fa);
const SID_TOP_LEVEL_BROWSER: GUID = GUID::from_u128(0x4c96be40_915c_11cf_99d3_00aa004ae837);
const IID_SHELL_BROWSER: GUID = GUID::from_u128(0x000214e2_0000_0000_c000_000000000046);
const IID_DISPATCH: GUID = GUID::from_u128(0x00020400_0000_0000_c000_000000000046);
const IID_ORDNER_ANSICHT: GUID = GUID::from_u128(0xe7a1af80_4d96_11cf_960c_0080c7f4ee85); // IShellFolderViewDual
const IID_SHELL_DISPATCH2: GUID = GUID::from_u128(0xa4c6892c_3ba9_11d2_9dea_00c04fb16162);

// Nummern der Methoden in den Schnittstellen (Reihenfolge wie in den Windows-Headern)
const QUERY_INTERFACE: usize = 0;
const RELEASE: usize = 2;
const FIND_WINDOW_SW: usize = 15; // IShellWindows
const QUERY_SERVICE: usize = 3; // IServiceProvider
const QUERY_ACTIVE_SHELL_VIEW: usize = 15; // IShellBrowser
const GET_ITEM_OBJECT: usize = 15; // IShellView
const GET_APPLICATION: usize = 7; // IShellFolderViewDual
const SHELL_EXECUTE: usize = 31; // IShellDispatch2

/// Ein VARIANT (der "kann alles"-Wert von COM): 24 Bytes auf 64 Bit
#[repr(C)]
struct Wert {
    art: u16,
    frei: [u16; 3],
    daten: usize,
    rest: usize,
}

impl Wert {
    fn leer() -> Self {
        Wert { art: 0, frei: [0; 3], daten: 0, rest: 0 } // VT_EMPTY
    }
    fn zahl(n: i32) -> Self {
        Wert { art: 3, frei: [0; 3], daten: n as u32 as usize, rest: 0 } // VT_I4
    }
    fn text(t: &Text) -> Self {
        Wert { art: 8, frei: [0; 3], daten: t.0 as usize, rest: 0 } // VT_BSTR
    }
}

/// Ein COM-Text (BSTR), der sich selbst wieder freigibt
struct Text(BSTR);

impl Text {
    fn neu(s: &str) -> Self {
        let breit: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
        Text(unsafe { SysAllocString(breit.as_ptr()) })
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SysFreeString(self.0) };
        }
    }
}

/// Ein COM-Objekt, das beim Wegwerfen freigegeben wird
struct Objekt(*mut c_void);

impl Objekt {
    /// Methode Nr. `n` aus der Methodentabelle holen
    unsafe fn methode(&self, n: usize) -> *const c_void {
        unsafe { *(*(self.0 as *const *const *const c_void)).add(n) }
    }

    /// Dasselbe Objekt über eine andere Schnittstelle ansprechen
    fn als(&self, iid: &GUID) -> Option<Objekt> {
        type Qi = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        let mut aus = null_mut();
        let ok = unsafe {
            let qi: Qi = std::mem::transmute(self.methode(QUERY_INTERFACE));
            qi(self.0, iid, &mut aus)
        };
        Objekt::aus(ok, aus)
    }

    fn aus(ergebnis: HRESULT, zeiger: *mut c_void) -> Option<Objekt> {
        (ergebnis >= 0 && !zeiger.is_null()).then_some(Objekt(zeiger))
    }
}

impl Drop for Objekt {
    fn drop(&mut self) {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        unsafe {
            let release: Release = std::mem::transmute(self.methode(RELEASE));
            release(self.0);
        }
    }
}

/// "Shell.Application" des laufenden Explorers (Desktop) holen
fn shell_des_explorers() -> Option<Objekt> {
    unsafe {
        // 1. Liste aller Explorer-Fenster
        let mut zeiger = null_mut();
        let ok = CoCreateInstance(&ShellWindows, null_mut(), CLSCTX_ALL, &IID_SHELL_WINDOWS, &mut zeiger);
        let fenster = Objekt::aus(ok, zeiger)?;

        // 2. Darin den Desktop finden
        type FindWindowSw = unsafe extern "system" fn(
            *mut c_void,
            *const Wert,
            *const Wert,
            i32,
            *mut i32,
            i32,
            *mut *mut c_void,
        ) -> HRESULT;
        let finden: FindWindowSw = std::mem::transmute(fenster.methode(FIND_WINDOW_SW));
        let ort = Wert::zahl(CSIDL_DESKTOP as i32);
        let wurzel = Wert::leer();
        let mut hwnd = 0i32;
        let mut zeiger = null_mut();
        let ok = finden(fenster.0, &ort, &wurzel, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH, &mut zeiger);
        let desktop = Objekt::aus(ok, zeiger)?;

        // 3. Vom Desktop zum "Browser" und seiner aktiven Ansicht
        type QueryService =
            unsafe extern "system" fn(*mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
        let dienste = desktop.als(&IID_SERVICE_PROVIDER)?;
        let abfragen: QueryService = std::mem::transmute(dienste.methode(QUERY_SERVICE));
        let mut zeiger = null_mut();
        let ok = abfragen(dienste.0, &SID_TOP_LEVEL_BROWSER, &IID_SHELL_BROWSER, &mut zeiger);
        let browser = Objekt::aus(ok, zeiger)?;

        type ZeigerHolen = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let aktive_ansicht: ZeigerHolen = std::mem::transmute(browser.methode(QUERY_ACTIVE_SHELL_VIEW));
        let mut zeiger = null_mut();
        let ok = aktive_ansicht(browser.0, &mut zeiger);
        let ansicht = Objekt::aus(ok, zeiger)?;

        // 4. Hintergrund der Ansicht → Ordner-Ansicht → Shell.Application
        type ItemObject = unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT;
        let element: ItemObject = std::mem::transmute(ansicht.methode(GET_ITEM_OBJECT));
        let mut zeiger = null_mut();
        let ok = element(ansicht.0, SVGIO_BACKGROUND as u32, &IID_DISPATCH, &mut zeiger);
        let hintergrund = Objekt::aus(ok, zeiger)?;
        let ordner = hintergrund.als(&IID_ORDNER_ANSICHT)?;

        let anwendung: ZeigerHolen = std::mem::transmute(ordner.methode(GET_APPLICATION));
        let mut zeiger = null_mut();
        let ok = anwendung(ordner.0, &mut zeiger);
        let app = Objekt::aus(ok, zeiger)?;
        app.als(&IID_SHELL_DISPATCH2)
    }
}

/// Lässt den Explorer `datei` öffnen (EXE, Verknüpfung, Ordner, Store-App, steam:// ...).
/// Braucht COM auf dem aktuellen Thread. `false` = ging nicht, bitte selbst starten.
pub(super) fn starten(datei: &str, argumente: Option<&str>, ordner: Option<&str>) -> bool {
    let Some(shell) = shell_des_explorers() else { return false };
    type ShellExecute = unsafe extern "system" fn(*mut c_void, BSTR, Wert, Wert, Wert, Wert) -> HRESULT;
    let datei = Text::neu(datei);
    let argumente = argumente.map(Text::neu);
    let ordner = ordner.map(Text::neu);
    let oeffnen = Text::neu("open");
    unsafe {
        let ausfuehren: ShellExecute = std::mem::transmute(shell.methode(SHELL_EXECUTE));
        let ergebnis = ausfuehren(
            shell.0,
            datei.0,
            argumente.as_ref().map_or(Wert::leer(), Wert::text),
            ordner.as_ref().map_or(Wert::leer(), Wert::text),
            Wert::text(&oeffnen),
            Wert::zahl(1), // SW_SHOWNORMAL
        );
        ergebnis >= 0
    }
}
