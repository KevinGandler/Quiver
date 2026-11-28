// dock.rs — die Docks: Fenster, Animationen, Maus & Klicks.
//
// Es gibt zwei Arten von Fenstern:
//   - Ein unsichtbares STEUERFENSTER: hält das Tray-Icon und empfängt Nachrichten vom
//     Einstellungsfenster. Davon gibt es genau eins.
//   - Pro Dock ein DOCK-FENSTER (unten, oben, links oder rechts am Bildschirm).
//
// Rechnen in "Dock-Koordinaten": Damit dieselbe Logik für alle vier Kanten funktioniert,
// rechnet jedes Dock intern mit
//   u = Position ENTLANG des Docks   (waagrecht: x, senkrecht: y)
//   w = Abstand VON der Bildschirmkante nach innen
// Erst beim Malen und bei Mausklicks wird in echte Bildschirm-Koordinaten umgerechnet
// (siehe `Achse`).
//
// Animationen: Jedes Icon hängt an "Federn" (anim.rs). Maus & Klicks ändern nur deren Ziele
// und wecken das Dock. main.rs malt dann ein Bild pro Bildschirm-Aktualisierung, bis alles
// angekommen ist — danach schläft das Dock (0 % CPU).

use crate::anim::{self, Feder};
use crate::config::{self, Allgemein, AppEintrag, Config, DockConfig, Einstellungen, Kante};
use crate::icons::{self, Icon};
use crate::render::{Farbe, Leinwand, Rechteck};
use crate::laufend::{self, Ziel};
use crate::tipp::{self, Tipp};
use crate::ablage::{self, Gezogen};
use crate::{einstellungen, lage, tray};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, SHAppBarMessage, ShellExecuteW, ABM_NEW,
    ABM_REMOVE, ABN_FULLSCREENAPP, APPBARDATA, HDROP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Feste Werte (die verstellbaren stehen in config.rs / im Einstellungsfenster)
const RAND_BREITE: f32 = 1.0; // Dicke des Rands
const PLATZHALTER_FARBE: Farbe = Farbe { r: 120, g: 120, b: 130, a: 220 };
const RAUSZIEH_ABSTAND: f32 = 40.0; // So weit aus dem Dock ziehen = Icon entfernen
const HUEPF_DAUER: f32 = 0.9; // Sekunden, die ein Icon beim Starten hüpft
const HUEPF_HOEHE: f32 = 0.38; // wie hoch (Anteil der Icon-Größe)
const TRENNER_BREITE: f32 = 0.4; // Platz für eine Trennlinie (Anteil der Icon-Größe)
const AUSLOESER: f32 = 3.0; // Automatisch ausblenden: so dick ist der unsichtbare Streifen am Rand
const WEG_NACH: f32 = 0.5; // ... und nach so vielen Sekunden ohne Maus fährt das Dock weg

/// Eigene Nachricht vom Einstellungsfenster: "Config hat sich geändert, bitte neu laden"
pub const WM_CONFIG_NEU: u32 = WM_APP + 1;
/// Eigene Nachricht vom Tray-Icon (Klick aufs Symbol neben der Uhr)
pub const WM_TRAY: u32 = WM_APP + 2;
/// Eigene Nachricht von Windows: "Vollbild-App gestartet/beendet" (wie bei der Taskleiste)
const WM_APPBAR: u32 = WM_APP + 3;
/// Windows-Nachricht "Maus hat das Fenster verlassen"
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Timer: "Laufende Apps neu prüfen" (kurz nach einem Fenster-Ereignis)
const TIMER_LAUFEND: usize = 7;
/// Timer (am Dock-Fenster): "Ist die Maus noch da?" — nur bei Automatisch ausblenden
const TIMER_AUSBLENDEN: usize = 8;
/// Timer (Steuerfenster): Steam meldet Start/Ende eines Spiels etwas verzögert → später nochmal schauen
const TIMER_STEAM: usize = 9;
/// Timer (Steuerfenster): nach Updates schauen — 20 s nach dem Start, dann alle 24 Stunden
const TIMER_UPDATE: usize = 10;
/// Timer (Steuerfenster): anderes Fenster im Vordergrund → kurz danach Vollbild prüfen
const TIMER_VOLLBILD: usize = 11;
/// So lange (Sekunden) muss die Maus auf einem Icon ruhen, bis das Namensschild erscheint
const TIPP_VERZOEGERUNG: f32 = 0.35;

/// Fensterklassen-Namen (darüber finden sich die Programmteile gegenseitig)
pub const STEUER_KLASSE: &str = "QuiverSteuerung";

// ═══════════════════════════════════════════════════════════════
//  Datenstrukturen
// ═══════════════════════════════════════════════════════════════

/// Eine App im Dock: Eintrag aus der Config, Icons und ihre Animations-Federn
struct DockApp {
    eintrag: AppEintrag,
    // Nur zwei fertige Größen im Speicher (das 256-px-Original wird nach dem Verkleinern
    // weggeworfen und nur bei Bedarf neu von Windows geholt → spart viel RAM):
    gross: Option<Icon>,  // Icon-Größe × Zoom (für die Vergrößerung) — dient auch als Vorlage
    normal: Option<Icon>, // Icon-Größe

    zoom: Feder,    // 1.0 = normal, 1.5 = 50 % größer
    da: Feder,      // 0.0 = unsichtbar, 1.0 = voll da (Auf-/Abtauchen)
    druck: Feder,   // 1.0 = normal, < 1.0 = eingedrückt
    kachel: Feder,  // Deckkraft der Hover-Kachel
    versatz: Feder, // Verschiebung beim Umsortieren (gleitet zu 0)
    huepfen: Option<Instant>,
    wird_entfernt: bool,
    rect: Option<Rechteck>, // wo es zuletzt gemalt wurde (Dock-Koordinaten u/w)

    ziel: Ziel,   // woran wir erkennen, ob die App läuft
    laeuft: bool, // läuft sie gerade?
    punkt: Feder, // Punkt unter dem Icon (0 = weg, 1 = da)
}

impl DockApp {
    /// `vorlage`: ein Icon in beliebiger Größe — wird beim nächsten Bild passend verkleinert
    fn neu(eintrag: AppEintrag, vorlage: Option<Icon>, sichtbar: bool) -> Self {
        let eintrag_pfad = eintrag.pfad.clone();
        bald_pruefen(); // läuft die neue App vielleicht schon? → gleich nachsehen
        DockApp {
            eintrag,
            gross: vorlage,
            normal: None,
            zoom: Feder::neu(1.0),
            da: Feder::neu(if sichtbar { 1.0 } else { 0.0 }),
            druck: Feder::neu(1.0),
            kachel: Feder::neu(0.0),
            versatz: Feder::neu(0.0),
            huepfen: None,
            wird_entfernt: false,
            rect: None,
            ziel: laufend::ziel_von(&eintrag_pfad),
            laeuft: false,
            punkt: Feder::neu(0.0),
        }
    }
}

/// Ein entferntes Icon, das noch kurz "verpufft"
struct Verpuffen {
    icon: Option<Icon>,
    rect: Rechteck, // Dock-Koordinaten
    rest: Feder,    // 1 → 0
}

/// Merkt sich, was beim Ziehen eines Icons passiert
struct Ziehen {
    index: usize,      // welches Icon (wandert beim Umsortieren mit)
    start: (f32, f32), // wo die Maus gedrückt wurde (Bildschirm)
    aktiv: bool,       // erst nach ein paar Pixeln Bewegung zählt es als Ziehen
    u: Feder,          // gezogenes Icon folgt der Maus (entlang des Docks)
    raus: Feder,       // 0 = im Dock, 1 = rausgezogen
    ziel_dock: Option<usize>, // über einem anderen Dock? (Index in der Dock-Liste)
    windows: bool,     // aus allen Docks raus → Windows-Drag & Drop läuft (Desktop, Ordner ...)
}

/// Läuft gerade ein Windows-Drag & Drop, das in einem unserer Docks angefangen hat?
struct WindowsZiehen {
    quelle: HWND,        // Dock, aus dem das Icon kommt
    index: usize,        // ... an welcher Stelle es dort steht
    eintrag: AppEintrag, // ... mit Name + eigenem Icon (wandert mit ins andere Dock)
    zurueck: bool,       // bleibt im Quell-Dock (zurückgelegt oder Ziel voll) → dort nicht löschen
}

thread_local! {
    static WINDOWS_ZIEHEN: RefCell<Option<WindowsZiehen>> = const { RefCell::new(None) };
}

/// Timer (Steuerfenster): während des Windows-Drag & Drops weiter Bilder malen
const TIMER_ZIEH_BILD: usize = 12;
/// Timer (Steuerfenster): nach dem Laden von Icons kurz warten, dann Speicher aufräumen
const TIMER_SPEICHER: usize = 13;
/// Timer (Steuerfenster): alte Icons im Zwischenspeicher nach und nach frisch holen
const TIMER_ICONS: usize = 14;

/// Das Bild im Speicher, in das wir malen (wird wiederverwendet)
struct Puffer {
    dc: HDC,
    bild: HBITMAP,
    altes: HGDIOBJ,
    pixel: *mut u32,
    breite: i32,
    hoehe: i32,
}

/// Rechnet zwischen Dock-Koordinaten (u, w) und Bildschirm-Koordinaten um (siehe lage.rs).
#[derive(Clone, Copy)]
struct Achse {
    kante: Kante,
    bereich: RECT, // Bildschirm ohne Taskleiste
}

impl Achse {
    fn zu_bildschirm(&self, r: Rechteck) -> Rechteck {
        lage::zu_bildschirm(self.kante, &self.bereich, r)
    }
    fn zu_dock(&self, x: f32, y: f32) -> (f32, f32) {
        lage::zu_dock(self.kante, &self.bereich, x, y)
    }
}

/// Etwas wird gerade von außen aufs Dock gezogen
struct Ablage {
    gezogen: Vec<Gezogen>,
    nur_programme: bool,     // nur Programme/Verknüpfungen → immer aufnehmen
    stelle: Option<usize>,   // hier würde es eingefügt (Lücke)
    oeffnen: Option<usize>,  // ... oder mit dieser App geöffnet
}

/// Merkt sich, wo das Verschieben des ganzen Docks angefangen hat
struct Verschieben {
    start: (f32, f32), // Mausposition beim Drücken (Bildschirm)
    start_mitte: f32,
    start_abstand: f32,
}

/// Ein Dock
struct Dock {
    id: u32,
    kante: Kante,
    aktiv: bool,
    position: f32, // 0..1 entlang der Kante (0.5 = Mitte)
    fixiert: bool, // true = nicht mit der Maus verschiebbar
    nur_desktop: bool, // true = liegt hinter allen Fenstern
    auto_ausblenden: bool, // true = fährt weg, wenn die Maus woanders ist
    bildschirm: String, // auf welchem Bildschirm ("" = Hauptbildschirm)
    fenster: HWND,
    apps: Vec<DockApp>,
    e: Einstellungen,
    skalierung: f32,

    groesse: Feder, // Icon-Größe in Pixeln (animiert)
    lage_u: Feder,  // Mitte des Docks entlang der Kante (animiert)
    lage_w: Feder,  // Abstand zum Rand (animiert)
    lage_bereit: bool,
    verschieben: Option<Verschieben>,
    skaliert_fuer: f32,          // auf welche Größe die Icons gerade verkleinert sind
    wackeln: Option<Instant>,    // "Dock ist voll"-Wackeln
    tipp: Option<Tipp>,          // Namensschild (wird erst bei Bedarf angelegt)
    zeigen: bool,                // soll das Dock gerade zu sehen sein?
    ablage: Option<Ablage>,      // wird gerade etwas von außen aufs Dock gezogen?
    luecke: Feder,               // Lücke, die beim Drüberziehen aufgeht (0..1)
    luecke_stelle: usize,        // ... vor welchem Eintrag
    sicht: Feder,                // Deckkraft des ganzen Docks (für weiches Aus-/Einblenden)
    versteckt: Feder,            // Automatisch ausblenden: 0 = da, 1 = ganz in den Rand gefahren
    weg_ab: Option<Instant>,     // ... seit wann die Maus nicht mehr am Dock ist
    hover_seit: Option<(usize, Instant)>, // seit wann die Maus auf welchem Icon ruht
    geaendert_um: Instant,       // wann zuletzt Einstellungen kamen (zum Abwarten beim Regler-Ziehen)
    bg: Rechteck,   // Dock-Hintergrund vom letzten Bild (Dock-Koordinaten)
    bg_schirm: Rechteck, // derselbe in Bildschirm-Koordinaten (für die anderen Docks)
    fenster_pos: (i32, i32),
    puffer: Option<Puffer>,

    maus_verfolgt: bool,
    gedrueckt: Option<usize>,
    ziehen: Option<Ziehen>,
    verpuffen: Vec<Verpuffen>,
    neu_ordnen: bool,

    laeuft: bool,
    letztes_bild: Instant,
}

impl Dock {
    fn abstand_px(&self) -> f32 {
        self.e.icon_abstand as f32 * self.skalierung
    }
    fn innen_px(&self) -> f32 {
        self.e.innenabstand as f32 * self.skalierung
    }
    fn achse(&self) -> Achse {
        Achse { kante: self.kante, bereich: lage::arbeitsbereich_von(&self.bildschirm) }
    }

    /// Dock aufwecken: ab jetzt werden wieder Bilder gemalt
    fn wecken(&mut self) {
        if !self.laeuft {
            self.laeuft = true;
            self.letztes_bild = Instant::now() - std::time::Duration::from_millis(16);
        }
    }

    fn config(&self, name: String) -> DockConfig {
        DockConfig {
            id: self.id,
            name,
            kante: self.kante,
            aktiv: self.aktiv,
            position: self.position,
            fixiert: self.fixiert,
            nur_desktop: self.nur_desktop,
            auto_ausblenden: self.auto_ausblenden,
            bildschirm: self.bildschirm.clone(),
            einstellungen: self.e.clone(),
            apps: self.apps.iter().filter(|a| !a.wird_entfernt).map(|a| a.eintrag.clone()).collect(),
        }
    }
}

/// Alles zusammen: Steuerfenster + alle Docks
struct Zustand {
    allgemein: Allgemein,
    vollbild: Option<String>, // auf welchem Bildschirm läuft gerade eine Vollbild-App?
    programme: Vec<String>, // laufende Programme (für die Punkte)
    docks: Vec<Dock>,
    namen: Vec<(u32, String)>, // Dock-Namen (nur zum Speichern)
    alle_sichtbar: bool,
}

thread_local! {
    static ZUSTAND: RefCell<Option<Zustand>> = const { RefCell::new(None) };
    static STEUER: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// Kurzform: mit dem Gesamtzustand etwas machen.
/// Ist der Zustand gerade "in Benutzung" (Windows ruft uns manchmal mitten in einer anderen
/// Aktion nochmal auf), wird die Nachricht einfach übersprungen statt abzustürzen.
fn mit_zustand<T>(f: impl FnOnce(&mut Zustand) -> T) -> Option<T> {
    ZUSTAND.with(|z| z.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Kurzform: mit dem Dock zu einem Fenster etwas machen
fn mit_dock<T>(fenster: HWND, f: impl FnOnce(&mut Dock) -> T) -> Option<T> {
    mit_zustand(|z| z.docks.iter_mut().find(|d| d.fenster == fenster).map(f)).flatten()
}

fn farbe(f: [u8; 4]) -> Farbe {
    Farbe { r: f[0], g: f[1], b: f[2], a: f[3] }
}

/// Farben, die sich nach dem Look des Docks richten (für Punkt und Namensschild)
pub struct Stil {
    pub akzent: Farbe,    // Punkt + Rand des Namensschilds
    pub kontrast: Farbe,  // feiner Rand um den Punkt, damit man ihn auf jedem Icon sieht
    pub schild: Farbe,    // Hintergrund des Namensschilds
    pub schrift: Farbe,   // Schrift auf dem Namensschild
}

impl Stil {
    pub fn von(e: &Einstellungen) -> Stil {
        let hg = e.hintergrund;
        let rand = e.rand;
        // Wie hell ist das Dock? (Glas mit wenig Deckkraft zählt als dunkel)
        let helligkeit = (hg[0] as f32 * 0.3 + hg[1] as f32 * 0.59 + hg[2] as f32 * 0.11) * (hg[3] as f32 / 255.0)
            + 30.0 * (1.0 - hg[3] as f32 / 255.0);
        let hell = helligkeit > 140.0;
        // Hat der Rand eine kräftige Farbe (Neon, Mitternacht ...)? Dann ist das die Akzentfarbe.
        let max = rand[0].max(rand[1]).max(rand[2]) as i32;
        let min = rand[0].min(rand[1]).min(rand[2]) as i32;
        let bunt = max - min > 60;

        let weiss = Farbe { r: 255, g: 255, b: 255, a: 255 };
        let dunkel = Farbe { r: 30, g: 30, b: 36, a: 255 };
        let akzent = if bunt { Farbe { a: 255, ..farbe(rand) } } else if hell { dunkel } else { weiss };
        let schild = Farbe { r: hg[0], g: hg[1], b: hg[2], a: hg[3].max(238) };
        let schild_hell = (hg[0] as f32 * 0.3 + hg[1] as f32 * 0.59 + hg[2] as f32 * 0.11) > 140.0;
        Stil {
            akzent,
            kontrast: if hell { Farbe { a: 150, ..weiss } } else { Farbe { a: 140, ..dunkel } },
            schild,
            schrift: if schild_hell { dunkel } else { weiss },
        }
    }
}

fn breit(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

// ═══════════════════════════════════════════════════════════════
//  Start, Config, Fenster
// ═══════════════════════════════════════════════════════════════

/// Läuft Quiver schon?
pub fn laeuft_schon() -> bool {
    unsafe { !FindWindowW(breit(STEUER_KLASSE).as_ptr(), null()).is_null() }
}

/// Startet Quiver: Steuerfenster + Tray-Icon + alle Docks aus der Config.
pub fn starte() -> Result<(), String> {
    unsafe {
        let programm = GetModuleHandleW(null());

        // Zwei Fensterklassen anmelden: Steuerung + Dock
        let steuer_name = breit(STEUER_KLASSE);
        let mut klasse: WNDCLASSW = std::mem::zeroed();
        klasse.lpfnWndProc = Some(steuer_ereignis);
        klasse.hInstance = programm;
        klasse.lpszClassName = steuer_name.as_ptr();
        if RegisterClassW(&klasse) == 0 {
            return Err("Fensterklasse konnte nicht angemeldet werden".into());
        }
        let mut klasse: WNDCLASSW = std::mem::zeroed();
        klasse.lpfnWndProc = Some(dock_ereignis);
        klasse.hInstance = programm;
        klasse.lpszClassName = w!("QuiverFenster");
        klasse.hCursor = LoadCursorW(null_mut(), IDC_HAND);
        if RegisterClassW(&klasse) == 0 {
            return Err("Fensterklasse konnte nicht angemeldet werden".into());
        }

        // Steuerfenster (bleibt unsichtbar)
        let steuer = CreateWindowExW(0, steuer_name.as_ptr(), w!("Quiver"), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), programm, null());
        if steuer.is_null() {
            return Err("Steuerfenster konnte nicht erstellt werden".into());
        }
        // Darf vom Einstellungsfenster Nachrichten bekommen, auch wenn Quiver als Admin läuft
        ChangeWindowMessageFilterEx(steuer, WM_CONFIG_NEU, MSGFLT_ALLOW, null_mut());

        ZUSTAND.with(|z| {
            *z.borrow_mut() = Some(Zustand { allgemein: Allgemein::default(), vollbild: None, programme: Vec::new(), docks: Vec::new(), namen: Vec::new(), alle_sichtbar: true });
        });

        STEUER.with(|s| s.set(steuer));
        tipp::klasse_anmelden();
        dunkle_menues();

        config_neu_laden(true);
        tray::hinzufuegen(steuer);
        appbar(steuer, true);

        // Windows soll uns Bescheid sagen, wenn irgendwo Fenster auftauchen/verschwinden
        // (für die "läuft"-Punkte). Kostet nichts, solange nichts passiert.
        let flags = 0x0000 /* OUTOFCONTEXT */ | 0x0002 /* SKIPOWNPROCESS */;
        let _: HWINEVENTHOOK = SetWinEventHook(0x8000, 0x8003, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        let _: HWINEVENTHOOK = SetWinEventHook(0x8017, 0x8018, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        let _: HWINEVENTHOOK = SetWinEventHook(0x0003, 0x0003, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        laufend_aktualisieren();

        // Update-Prüfung: bei jedem Start — kurz danach, damit der Start selbst schnell bleibt
        SetTimer(steuer, TIMER_UPDATE, 5_000, None);
        // Icons kommen beim Start aus dem Zwischenspeicher. Nach 30 s werden alte aufgefrischt.
        SetTimer(steuer, TIMER_ICONS, 30_000, None);
    }
    Ok(())
}

/// Tastenkürzel Strg + Alt + D an- oder abmelden (blendet alle Docks ein/aus).
/// (Win + Alt + D ist unter Windows 11 schon für den Kalender belegt.)
fn tastenkuerzel_anwenden(an: bool) {
    let steuer = STEUER.with(|s| s.get());
    if steuer.is_null() {
        return;
    }
    unsafe {
        UnregisterHotKey(steuer, 1);
        if an && RegisterHotKey(steuer, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'D' as u32) == 0 {
            eprintln!("Tastenkürzel Strg+Alt+D ist schon von einem anderen Programm belegt");
        }
    }
}

/// Rechtsklick-Menüs (Tray + Dock) im dunklen Windows-Design.
/// Windows bietet das offiziell nur für eigene Apps an — Notepad++, Explorer-Erweiterungen usw.
/// nutzen dafür zwei versteckte Funktionen aus "uxtheme.dll" (Nummer 135 und 136).
/// Gibt es sie nicht (ältere Windows-Version), bleiben die Menüs einfach hell.
fn dunkle_menues() {
    unsafe {
        let bibliothek = LoadLibraryW(w!("uxtheme.dll"));
        if bibliothek.is_null() {
            return;
        }
        // 135 = SetPreferredAppMode(2 = immer dunkel), 136 = FlushMenuThemes()
        if let Some(modus) = GetProcAddress(bibliothek, 135 as *const u8) {
            let modus: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(modus);
            modus(2);
        }
        if let Some(neu_laden) = GetProcAddress(bibliothek, 136 as *const u8) {
            let neu_laden: unsafe extern "system" fn() = std::mem::transmute(neu_laden);
            neu_laden();
        }
    }
}

/// Legt das Fenster für ein Dock an.
unsafe fn dock_fenster() -> HWND {
    // LAYERED = durchsichtig, TOPMOST = immer oben, TOOLWINDOW = nicht in der Taskleiste,
    // NOACTIVATE = Klick aufs Dock klaut anderen Fenstern nicht den Fokus
    let fenster = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("QuiverFenster"),
        w!("Quiver"),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if !fenster.is_null() {
        // Modernes Drag & Drop (auch aus dem Startmenü). Klappt das nicht → alte Methode.
        if !ablage::anmelden(fenster) {
            DragAcceptFiles(fenster, 1);
        }
        for nachricht in [WM_DROPFILES, WM_COPYDATA, 0x0049 /* WM_COPYGLOBALDATA */] {
            ChangeWindowMessageFilterEx(fenster, nachricht, MSGFLT_ALLOW, null_mut());
        }
    }
    fenster
}

/// Liest die Config (neu) ein: legt neue Docks an, entfernt gelöschte, übernimmt Änderungen.
/// Schon geladene Icons und ihre Animationen werden wiederverwendet.
fn config_neu_laden(erster_start: bool) {
    let mut config = config::lade();
    // Pfade, die es nach einem App-Update nicht mehr gibt, gleich reparieren
    let mut repariert = false;
    for app in config.docks.iter_mut().flat_map(|d| d.apps.iter_mut()) {
        if app.pfad.contains(":\\") && !Path::new(&app.pfad).exists() {
            if let Some(neu) = icons::pfad_reparieren(&app.pfad) {
                app.pfad = neu;
                repariert = true;
            }
        }
    }
    if repariert {
        config::speichere(&config);
    }

    mit_zustand(|z| {
        let mut alte_docks = std::mem::take(&mut z.docks);
        z.namen = config.docks.iter().map(|d| (d.id, d.name.clone())).collect();
        z.allgemein = config.allgemein.clone();
        if !z.allgemein.vollbild_ausblenden {
            z.vollbild = None;
        }
        tastenkuerzel_anwenden(z.allgemein.tastenkuerzel);

        for dc in config.docks {
            let mut dock = match alte_docks.iter().position(|d| d.id == dc.id) {
                Some(i) => alte_docks.swap_remove(i),
                None => {
                    let fenster = unsafe { dock_fenster() };
                    if fenster.is_null() {
                        continue;
                    }
                    let skalierung = lage::bildschirm(&dc.bildschirm).s;
                    Dock {
                        id: dc.id,
                        kante: dc.kante,
                        aktiv: false,
                        position: dc.position,
                        fixiert: dc.fixiert,
                        nur_desktop: !dc.nur_desktop, // absichtlich "falsch" → wird unten gleich gesetzt
                        auto_ausblenden: dc.auto_ausblenden,
                        bildschirm: dc.bildschirm.clone(),
                        fenster,
                        apps: Vec::new(),
                        e: dc.einstellungen.clone(),
                        skalierung,
                        groesse: Feder::neu(dc.einstellungen.icon_groesse as f32 * skalierung),
                        lage_u: Feder::neu(0.0),
                        lage_w: Feder::neu(0.0),
                        lage_bereit: false,
                        verschieben: None,
                        skaliert_fuer: 0.0,
                        wackeln: None,
                        tipp: None,
                        hover_seit: None,
                        geaendert_um: Instant::now(),
                        zeigen: false,
                        sicht: Feder::neu(0.0),
                        versteckt: Feder::neu(0.0),
                        weg_ab: None,
                        ablage: None,
                        luecke: Feder::neu(0.0),
                        luecke_stelle: 0,
                        bg: Rechteck::default(),
                        bg_schirm: Rechteck::default(),
                        fenster_pos: (0, 0),
                        puffer: None,
                        maus_verfolgt: false,
                        gedrueckt: None,
                        ziehen: None,
                        verpuffen: Vec::new(),
                        neu_ordnen: false,
                        laeuft: false,
                        letztes_bild: Instant::now(),
                    }
                }
            };

            // Kante oder Bildschirm geändert? Dann Positionen vergessen (sonst gleitet alles quer
            // über den Schirm)
            if dock.kante != dc.kante || dock.bildschirm != dc.bildschirm {
                for app in dock.apps.iter_mut() {
                    app.rect = None;
                }
                dock.lage_bereit = false;
            }
            if dock.e.hover_zoom != dc.einstellungen.hover_zoom {
                dock.skaliert_fuer = 0.0; // anderer Zoom → andere Vergrößerungs-Icons
            }
            dock.geaendert_um = Instant::now();
            // Die App-Liste wird gleich neu aufgebaut → ein angefangenes Ziehen/Drücken passt
            // dann nicht mehr zu den Nummern. Abbrechen (sonst landet es bei der falschen App).
            if dock.ziehen.as_ref().is_some_and(|z| !z.windows) {
                dock.ziehen = None;
                dock.gedrueckt = None;
            }
            dock.kante = dc.kante;
            dock.position = dc.position;
            dock.fixiert = dc.fixiert;
            dock.bildschirm = dc.bildschirm;
            if dock.auto_ausblenden != dc.auto_ausblenden {
                dock.auto_ausblenden = dc.auto_ausblenden;
                dock.versteckt = Feder::neu(0.0);
                dock.weg_ab = None;
            }
            if dock.nur_desktop != dc.nur_desktop {
                dock.nur_desktop = dc.nur_desktop;
                ebene_setzen(&dock);
            }
            dock.e = dc.einstellungen;

            // Apps übernehmen (vorhandene Icons behalten)
            let mut alte_apps = std::mem::take(&mut dock.apps);
            dock.apps = dc
                .apps
                .into_iter()
                .map(|eintrag| match alte_apps.iter().position(|a| a.eintrag.pfad == eintrag.pfad) {
                    Some(i) => {
                        let mut app = alte_apps.swap_remove(i);
                        app.eintrag = eintrag;
                        app
                    }
                    None => {
                        let vorlage = icons::lade_fuer(&eintrag);
                        if vorlage.is_none() && !eintrag.ist_trenner() {
                            eprintln!("Kein Icon gefunden für: {}", eintrag.pfad);
                        }
                        DockApp::neu(eintrag, vorlage, false)
                    }
                })
                .collect();
            dock.skaliert_fuer = 0.0; // Icons beim nächsten Bild passend verkleinern

            // Ein-/Ausschalten (das eigentliche Zeigen/Verstecken macht sichtbarkeit_anwenden)
            let _ = erster_start;
            dock.aktiv = dc.aktiv;

            dock.neu_ordnen = true;
            dock.wecken();
            z.docks.push(dock);
        }

        sichtbarkeit_anwenden(z, true);

        // Laufende Apps gleich neu prüfen (neue Icons sollen ihren Punkt bekommen)
        bald_pruefen();

        // Gelöschte Docks: Fenster schließen
        for mut dock in alte_docks {
            puffer_freigeben(&mut dock);
            ablage::abmelden(dock.fenster);
            unsafe {
                DestroyWindow(dock.fenster);
            }
        }
    });
}

/// Windows meldet: irgendwo hat sich ein Fenster geändert. Wir warten kurz (falls gleich noch
/// mehr passiert) und prüfen dann einmal, welche Apps laufen.
unsafe extern "system" fn fenster_ereignis_global(
    _hook: HWINEVENTHOOK,
    ereignis: u32,
    _fenster: HWND,
    objekt: i32,
    kind: i32,
    _thread: u32,
    _zeit: u32,
) {
    let steuer = STEUER.with(|s| s.get());
    if steuer.is_null() {
        return;
    }
    if ereignis == 0x0003 {
        // EVENT_SYSTEM_FOREGROUND: anderes Fenster vorne (z. B. Alt+Tab aus einem Spiel)
        // → nur Vollbild neu prüfen, das ist billig
        SetTimer(steuer, TIMER_VOLLBILD, 150, None);
    } else if objekt == 0 && kind == 0 {
        SetTimer(steuer, TIMER_LAUFEND, 300, None); // setzt den Timer jedes Mal neu
    }
}

/// In Kürze prüfen, welche Apps laufen (z. B. nachdem ein neues Icon dazugekommen ist)
fn bald_pruefen() {
    let steuer = STEUER.with(|s| s.get());
    if !steuer.is_null() {
        unsafe {
            SetTimer(steuer, TIMER_LAUFEND, 50, None);
        }
    }
}

/// Prüft, welche Dock-Apps laufen, und weckt die Docks, bei denen sich etwas geändert hat.
fn laufend_aktualisieren() {
    let programme = laufend::laufende_programme();
    mit_zustand(|z| {
        for dock in z.docks.iter_mut() {
            let mut geaendert = false;
            for app in dock.apps.iter_mut() {
                let jetzt = laufend::laeuft(&app.ziel, &programme);
                if jetzt != app.laeuft {
                    app.laeuft = jetzt;
                    geaendert = true;
                }
            }
            if geaendert {
                dock.wecken();
            }
        }
        z.programme = programme;
        // Bei der Gelegenheit: Vollbild auf einem anderen Bildschirm? (Die Windows-Meldung dafür
        // kommt nicht für jeden Bildschirm zuverlässig.)
        vollbild_pruefen(z);
    });
}

/// Alle Icons ploppen nacheinander auf (beim Start und beim Einblenden)
fn aufploppen(dock: &mut Dock) {
    for (i, app) in dock.apps.iter_mut().enumerate() {
        // Kurz nacheinander — aber auch bei vielen Icons insgesamt höchstens ~0,4 s Verzögerung
        app.da = Feder::neu((-0.05 * i as f32).max(-0.4));
    }
}

/// Bringt alle Icons auf die Größe `g` (normal + vergrößert).
/// Immer frisch aus dem Original von Windows verkleinert — so stapeln sich keine Rundungsfehler.
/// (Das große Original wird danach gleich wieder weggeworfen → spart RAM.)
fn icons_skalieren(dock: &mut Dock, g: f32) {
    let ziel_gross = (g * dock.e.hover_zoom).round().max(1.0) as i32;
    let ziel_normal = g.round().max(1.0) as i32;
    for app in dock.apps.iter_mut() {
        if app.eintrag.ist_trenner() {
            continue;
        }
        let vorlage = icons::lade_fuer(&app.eintrag).or_else(|| app.gross.take());
        match vorlage {
            Some(vorlage) => {
                app.gross = Some(icons::verkleinern(&vorlage, ziel_gross));
                app.normal = Some(icons::verkleinern(&vorlage, ziel_normal));
            }
            None => {
                app.gross = None;
                app.normal = None;
            }
        }
    }
    dock.skaliert_fuer = g;
}

/// Umfeld für Dock Nummer `i` (welche anderen Docks sind wo? → wie viel Platz bleibt?)
fn umfeld_fuer(z: &Zustand, i: usize) -> lage::Umfeld {
    let alle: Vec<(Kante, &str, &Einstellungen)> =
        z.docks.iter().filter(|d| d.aktiv).map(|d| (d.kante, d.bildschirm.as_str(), &d.e)).collect();
    lage::umfeld(z.docks[i].kante, &z.docks[i].bildschirm, &alle)
}

/// Alle Docks ein- oder ausblenden (Tray)
fn alle_umschalten(z: &mut Zustand) {
    z.alle_sichtbar = !z.alle_sichtbar;
    sichtbarkeit_anwenden(z, true);
}

/// Entscheidet für jedes Dock, ob es zu sehen sein soll (eingeschaltet, nicht per Tray
/// versteckt, kein Vollbild) — und blendet es weich ein oder aus.
/// `ploppen`: Icons beim Einblenden aufploppen lassen (nicht nach einem Spiel, das wäre zu viel).
fn sichtbarkeit_anwenden(z: &mut Zustand, ploppen: bool) {
    let schirme = lage::bildschirme();
    // Bildschirm abgesteckt? Dann rutscht das Dock auf den Hauptbildschirm — außer dort sitzt an
    // derselben Kante schon ein Dock. Dann wartet es versteckt, bis sein Bildschirm wieder da ist.
    let fehlt = |d: &Dock| !d.bildschirm.is_empty() && !schirme.iter().any(|b| b.name == d.bildschirm);
    let wartet: Vec<bool> = z
        .docks
        .iter()
        .map(|d| {
            fehlt(d)
                && z.docks.iter().any(|o| {
                    o.id != d.id && o.aktiv && o.kante == d.kante && !fehlt(o)
                        && lage::aufloesen(&schirme, &o.bildschirm).name == schirme[0].name
                })
        })
        .collect();
    for (i, dock) in z.docks.iter_mut().enumerate() {
        // Vollbild nur auf DEM Bildschirm, auf dem das Dock sitzt
        let vollbild_hier = z.vollbild.as_ref().is_some_and(|n| lage::aufloesen(&schirme, &dock.bildschirm).name == *n);
        let soll = dock.aktiv && z.alle_sichtbar && !vollbild_hier && !wartet[i];
        if soll && !dock.zeigen {
            unsafe {
                ShowWindow(dock.fenster, SW_SHOWNOACTIVATE);
            }
            if ploppen {
                aufploppen(dock);
            }
        }
        if !soll && dock.zeigen {
            // Ausblenden: sofort, ohne Animation
            unsafe {
                ShowWindow(dock.fenster, SW_HIDE);
            }
            puffer_freigeben(dock);
            dock.tipp = None;
            dock.sicht = Feder::neu(0.0);
            dock.zeigen = false;
            dock.laeuft = false;
            continue;
        }
        dock.zeigen = soll;
        if soll {
            dock.wecken();
        }
    }
}

/// Ebene des Dock-Fensters:
///   - Immer oben: über allen Fenstern ("topmost").
///   - Nur Desktop: Das Dock "gehört" zum Desktop (der Desktop ist sein Besitzer). Dadurch liegt
///     es immer direkt über dem Hintergrund, unter allen Programmen — und kommt bei Win+D
///     automatisch mit nach vorne. (So machen es auch Nexus und Rainmeter.)
fn ebene_setzen(dock: &Dock) {
    unsafe {
        if dock.nur_desktop {
            SetWindowPos(dock.fenster, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetWindowLongPtrW(dock.fenster, GWLP_HWNDPARENT, desktop_fenster() as isize);
        } else {
            SetWindowLongPtrW(dock.fenster, GWLP_HWNDPARENT, 0);
            SetWindowPos(dock.fenster, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Das Fenster, das die Desktop-Symbole trägt. Meist "Progman" — manchmal hängen die Symbole
/// aber in einem "WorkerW"-Fenster (z. B. bei Hintergrund-Diashow). Dann nehmen wir das.
fn desktop_fenster() -> HWND {
    unsafe {
        let progman = FindWindowW(w!("Progman"), null());
        if !progman.is_null() && !FindWindowExW(progman, null_mut(), w!("SHELLDLL_DefView"), null()).is_null() {
            return progman;
        }
        let mut gefunden: HWND = null_mut();
        let mut worker = FindWindowExW(null_mut(), null_mut(), w!("WorkerW"), null());
        while !worker.is_null() {
            if !FindWindowExW(worker, null_mut(), w!("SHELLDLL_DefView"), null()).is_null() {
                gefunden = worker;
                break;
            }
            worker = FindWindowExW(null_mut(), worker, w!("WorkerW"), null());
        }
        if gefunden.is_null() {
            progman
        } else {
            gefunden
        }
    }
}

/// Nach einem Explorer-Neustart: Der alte Desktop ist weg — und mit ihm alle Fenster, die
/// zu ihm gehörten. Fehlende Dock-Fenster neu anlegen und alle wieder richtig einhängen.
fn nach_explorer_neustart(z: &mut Zustand) {
    for dock in z.docks.iter_mut() {
        if dock.fenster.is_null() {
            dock.fenster = unsafe { dock_fenster() };
            dock.puffer = None;
            dock.tipp = None;
            dock.zeigen = false;
            dock.sicht = Feder::neu(0.0);
        }
        if !dock.fenster.is_null() {
            ebene_setzen(dock);
        }
    }
    sichtbarkeit_anwenden(z, true);
}

/// Liegt gerade ein Fenster im Vollbild vorne? Wenn ja: auf welchem Bildschirm (Gerätename)?
fn vordergrund_vollbild() -> Option<String> {
    unsafe {
        let vorne = GetForegroundWindow();
        if vorne.is_null() {
            return None;
        }
        let mut klasse = [0u16; 64];
        let n = GetClassNameW(vorne, klasse.as_mut_ptr(), klasse.len() as i32);
        let klasse = String::from_utf16_lossy(&klasse[..n.max(0) as usize]);
        if matches!(klasse.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
            || klasse.starts_with("Quiver")
        {
            return None; // der Desktop / die Taskleiste / Quiver selbst sind kein Vollbild-Programm
        }
        let mut fenster: RECT = std::mem::zeroed();
        GetWindowRect(vorne, &mut fenster);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(vorne, MONITOR_DEFAULTTONEAREST), &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) == 0 {
            return None;
        }
        let m = info.monitorInfo.rcMonitor;
        let voll = fenster.left <= m.left && fenster.top <= m.top && fenster.right >= m.right && fenster.bottom >= m.bottom;
        let laenge = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        voll.then(|| String::from_utf16_lossy(&info.szDevice[..laenge]))
    }
}

/// Vollbild neu prüfen und Docks auf dem betroffenen Bildschirm aus-/einblenden
fn vollbild_pruefen(z: &mut Zustand) {
    let neu = if z.allgemein.vollbild_ausblenden { vordergrund_vollbild() } else { None };
    if neu != z.vollbild {
        z.vollbild = neu;
        sichtbarkeit_anwenden(z, false);
    }
}

/// Beim Windows-"Taskleisten-Dienst" anmelden, damit wir Vollbild-Meldungen bekommen.
/// (Wir reservieren dabei KEINEN Platz am Bildschirmrand.)
fn appbar(steuer: HWND, anmelden: bool) {
    unsafe {
        let mut daten: APPBARDATA = std::mem::zeroed();
        daten.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        daten.hWnd = steuer;
        daten.uCallbackMessage = WM_APPBAR;
        SHAppBarMessage(if anmelden { ABM_NEW } else { ABM_REMOVE }, &mut daten);
    }
}

/// Speichert alle Docks in die Config
fn speichern(z: &Zustand) {
    let name = |id: u32| z.namen.iter().find(|(i, _)| *i == id).map_or_else(|| "Dock".to_string(), |(_, n)| n.clone());
    config::speichere(&Config { allgemein: z.allgemein.clone(), docks: z.docks.iter().map(|d| d.config(name(d.id))).collect() });
}

/// Öffnet das Einstellungsfenster. Ist es schon offen, wird es nach vorne geholt.
pub fn oeffne_einstellungen() {
    unsafe {
        let offen = FindWindowW(null(), breit(einstellungen::TITEL).as_ptr());
        if !offen.is_null() {
            ShowWindow(offen, SW_RESTORE);
            SetForegroundWindow(offen);
            return;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Err(fehler) = std::process::Command::new(exe).arg("--einstellungen").spawn() {
            eprintln!("Einstellungen konnten nicht geöffnet werden: {fehler}");
        }
    }
}

// ═══════════════════════════════════════════════════════════════
//  Animation: Bilder berechnen und malen
// ═══════════════════════════════════════════════════════════════

/// Für main.rs: Muss gerade irgendein Dock animiert werden?
pub fn braucht_bild() -> bool {
    mit_zustand(|z| z.docks.iter().any(|d| d.laeuft)).unwrap_or(false)
}

/// Für main.rs: ein Animationsbild für alle Docks, die gerade laufen
pub fn naechstes_bild() {
    mit_zustand(|z| {
        let flaechen: Vec<(usize, Rechteck)> =
            z.docks.iter().enumerate().filter(|(_, d)| d.aktiv && d.zeigen).map(|(i, d)| (i, d.bg_schirm)).collect();
        for i in 0..z.docks.len() {
            if z.docks[i].laeuft {
                // Umfeld nur für Docks berechnen, die gerade wirklich ein Bild brauchen
                let umfeld = umfeld_fuer(z, i);
                let andere: Vec<(usize, Rechteck)> = flaechen.iter().filter(|(k, _)| *k != i).copied().collect();
                bild_malen(&mut z.docks[i], &andere, &umfeld);
            }
        }
        // Wurden Icons geladen und ist jetzt alles zur Ruhe gekommen? → in 2 s Speicher aufräumen
        if z.docks.iter().all(|d| !d.laeuft) && icons::NEU_GELADEN.load(std::sync::atomic::Ordering::Relaxed) {
            let steuer = STEUER.with(|s| s.get());
            unsafe {
                SetTimer(steuer, TIMER_SPEICHER, 2000, None);
            }
        }
    });
}

fn maus_jetzt() -> (f32, f32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
    }
    (p.x as f32, p.y as f32)
}

/// Grund-Layout ohne Zoom: Mitte jedes Eintrags entlang des Docks.
/// (Trennlinien sind schmaler als Icons.)
fn grund_mitten(dock: &Dock, mitte_u: f32) -> Vec<f32> {
    let (g, a) = (dock.groesse.wert, dock.abstand_px());
    let breiten: Vec<f32> =
        dock.apps.iter().map(|app| if app.eintrag.ist_trenner() { g * TRENNER_BREITE } else { g }).collect();
    let laenge = breiten.iter().sum::<f32>() + breiten.len().saturating_sub(1) as f32 * a;
    let mut u = mitte_u - laenge / 2.0;
    breiten
        .into_iter()
        .map(|b| {
            let mitte = u + b / 2.0;
            u += b + a;
            mitte
        })
        .collect()
}

/// Beim Umsortieren: An welche Stelle gehört das gezogene Icon (Nummer `gezogen`), wenn die
/// Maus bei `u` ist? Für jede mögliche Stelle wird ausgerechnet, wo der Platz dann wäre — der
/// nächste gewinnt. Das hängt NICHT davon ab, wo das Icon gerade steht → kein Hin- und
/// Herspringen (z. B. neben schmaleren Trennlinien).
fn ziel_platz(dock: &Dock, u: f32, mitte_u: f32, gezogen: usize) -> usize {
    let (g, a) = (dock.groesse.wert, dock.abstand_px());
    let breite = |app: &DockApp| if app.eintrag.ist_trenner() { g * TRENNER_BREITE } else { g };
    let Some(selbst) = dock.apps.get(gezogen) else { return gezogen };
    let w_selbst = breite(selbst);
    let andere: Vec<f32> = dock.apps.iter().enumerate().filter(|(k, _)| *k != gezogen).map(|(_, x)| breite(x)).collect();
    let laenge = andere.iter().sum::<f32>() + w_selbst + andere.len() as f32 * a;
    let mut davor = mitte_u - laenge / 2.0; // Anfang des Platzes, wenn das Icon an Stelle i steht
    let mut beste = (0, f32::MAX);
    for i in 0..=andere.len() {
        let abstand = (u - (davor + w_selbst / 2.0)).abs();
        if abstand < beste.1 {
            beste = (i, abstand);
        }
        if let Some(w) = andere.get(i) {
            davor += w + a;
        }
    }
    beste.0
}

/// Wie viele Einträge liegen VOR der Stelle `u`? (= wohin etwas Neues eingefügt wird)
fn einfuege_stelle(dock: &Dock, u: f32, mitte_u: f32) -> usize {
    grund_mitten(dock, mitte_u).iter().filter(|m| **m < u).count()
}

/// Hüpf-Höhe beim Starten einer App (zweimal hüpfen, immer flacher)
fn huepf_hoehe(start: Instant, g: f32) -> Option<f32> {
    let t = start.elapsed().as_secs_f32();
    if t >= HUEPF_DAUER {
        return None;
    }
    let huepfer = (std::f32::consts::PI * t / (HUEPF_DAUER / 2.0)).sin().abs();
    Some(g * HUEPF_HOEHE * huepfer * (1.0 - t / HUEPF_DAUER).powf(1.3))
}

/// Das Herzstück: alle Federn einen Schritt weiter, Layout berechnen, malen.
/// `andere`: Flächen der anderen Docks (für Ziehen von Dock zu Dock).
fn bild_malen(dock: &mut Dock, andere: &[(usize, Rechteck)], umfeld: &lage::Umfeld) {
    let jetzt = Instant::now();
    let dt = (jetzt - dock.letztes_bild).as_secs_f32().clamp(0.001, 1.0 / 30.0);
    dock.letztes_bild = jetzt;
    let mut bewegt = false;

    // Anderer Bildschirm / andere Windows-Skalierung? → Icons in der neuen Größe holen
    if (umfeld.s - dock.skalierung).abs() > 0.01 {
        dock.skalierung = umfeld.s;
        dock.skaliert_fuer = 0.0;
        dock.tipp = None;
    }

    // ── Grundmaße (alles in Dock-Koordinaten u/w) ─────────
    // Icon-Größe: wie eingestellt — oder kleiner, falls sonst nicht alles auf den Bildschirm passt
    let anzahl = dock.apps.iter().filter(|a| !a.wird_entfernt).count();
    let ziel_g = lage::icon_px(dock.kante, &dock.e, anzahl, umfeld);
    let groesse_bewegt = dock.groesse.schritt(ziel_g, dt, anim::POSITION, 0.05);
    bewegt |= groesse_bewegt;
    // Neu verkleinern erst, wenn die Größe zur Ruhe gekommen ist (nicht bei jedem Regler-Schritt).
    // Ganz ohne Icons (neues Dock, neue App) aber sofort.
    let fehlen = dock.apps.iter().any(|a| a.normal.is_none() && a.gross.is_some());
    let regler_ruht = dock.geaendert_um.elapsed().as_secs_f32() > 0.15;
    if (ziel_g - dock.skaliert_fuer).abs() > 0.5 && ((!groesse_bewegt && regler_ruht) || fehlen) {
        icons_skalieren(dock, ziel_g);
    } else if (ziel_g - dock.skaliert_fuer).abs() > 0.5 {
        bewegt = true; // gleich nochmal schauen
    }
    let g = dock.groesse.wert;
    let (a, innen) = (dock.abstand_px(), dock.innen_px());
    let achse = Achse { kante: dock.kante, bereich: umfeld.bereich };
    let bg_dicke = 2.0 * innen + g;

    // Wo soll das Dock sitzen? (Position entlang der Kante + Abstand zum Rand)
    let (ziel_mitte, ziel_abstand) =
        lage::mitte_und_abstand(dock.kante, dock.position, &dock.e, anzahl, umfeld);
    if !dock.lage_bereit {
        dock.lage_u = Feder::neu(ziel_mitte);
        dock.lage_w = Feder::neu(ziel_abstand);
        dock.lage_bereit = true;
    }
    // Beim Ziehen mit der Maus straff folgen, sonst weich hingleiten
    let art = if dock.verschieben.is_some() { anim::DRUCK } else { anim::POSITION };
    bewegt |= dock.lage_u.schritt(ziel_mitte, dt, art, 0.05);
    bewegt |= dock.lage_w.schritt(ziel_abstand, dt, art, 0.05);
    // "Voll"-Wackeln: kurz hin und her
    let wackeln = dock.wackeln.map(|start| start.elapsed().as_secs_f32()).filter(|t| *t < 0.45);
    if wackeln.is_none() {
        dock.wackeln = None;
    }
    let wackel_u = wackeln.map_or(0.0, |t| (t * 45.0).sin() * 7.0 * dock.skalierung * (1.0 - t / 0.45));
    bewegt |= wackeln.is_some();
    let mitte_u = dock.lage_u.wert + wackel_u;

    // ── Maus ───────────────────────────────────────────────
    let (sx, sy) = maus_jetzt();
    let (mu, mw) = achse.zu_dock(sx, sy);
    let ziehen_aktiv = dock.ziehen.as_ref().is_some_and(|z| z.aktiv);

    // ── Automatisch ausblenden ─────────────────────────────
    // Das Dock fährt in den Bildschirmrand, wenn die Maus eine Weile nicht dran ist.
    // Zurück kommt es über einen unsichtbaren, 3 px dünnen Streifen direkt am Rand.
    let ausloeser = ausloeser_streifen(dock);
    let versteckt_ziel = if !dock.auto_ausblenden {
        dock.weg_ab = None;
        0.0
    } else {
        let maus_dran = maus_haelt_dock(dock, mu, mw);
        let beschaeftigt = dock.ablage.is_some()
            || dock.ziehen.is_some()
            || dock.verschieben.is_some()
            || dock.gedrueckt.is_some()
            || dock.apps.iter().any(|a| a.huepfen.is_some());
        if maus_dran || beschaeftigt || !dock.zeigen {
            dock.weg_ab = None;
            0.0
        } else {
            let seit = *dock.weg_ab.get_or_insert(jetzt);
            if seit.elapsed().as_secs_f32() >= WEG_NACH || dock.versteckt.wert > 0.5 {
                1.0
            } else {
                // Noch warten, dann wegfahren. Dafür NICHT dauernd neu malen — der ¼-Sekunden-
                // Timer (siehe unten) weckt das Dock wieder, wenn die Maus weiterhin weg ist.
                0.0
            }
        }
    };
    bewegt |= dock.versteckt.schritt(versteckt_ziel, dt, anim::POSITION, 0.002);
    // Weggefahren: um den Abstand zum Rand + die Dicke des Docks in den Rand hinein
    let weg = dock.versteckt.wert.clamp(0.0, 1.05) * (dock.lage_w.wert + bg_dicke + 6.0 * dock.skalierung);
    let kante = dock.lage_w.wert - weg; // Abstand zur Bildschirmkante
    let ueber_icon = dock.apps.iter().filter_map(|a| a.rect).any(|r| r.enthaelt(mu, mw));
    // Auch beim Umsortieren bleibt die Vergrößerung an — sonst schrumpfen alle Icons, sobald man
    // eins anfasst. (Ist es aus dem Dock gezogen, ist die Maus ja ohnehin nicht mehr drin.)
    let maus_drin = dock.zeigen && dock.ablage.is_none() && dock.verschieben.is_none() && (dock.bg.enthaelt(mu, mw) || ueber_icon);

    // ── Federn der Icons ───────────────────────────────────
    let zoom_max = dock.e.hover_zoom;
    let punkte_an = dock.e.laeuft_punkt;
    let schritt = g + a;
    let grund = grund_mitten(dock, mitte_u);
    let mut hover = None;
    for k in 0..dock.apps.len() {
        let trenner = dock.apps[k].eintrag.ist_trenner();
        let entfernung = (mu - grund[k]).abs() / schritt.max(1.0);
        if maus_drin && !trenner && (mu - grund[k]).abs() <= (g + a) / 2.0 {
            hover = Some(k);
        }
        // Welle: Nachbarn wachsen mit, je näher an der Maus desto mehr (Trennlinien nicht)
        let anteil = if !maus_drin || trenner {
            0.0
        } else if dock.e.welle {
            (-(entfernung * entfernung)).exp()
        } else if entfernung <= 0.5 {
            1.0
        } else {
            0.0
        };

        // Beim Drüberziehen einer Datei: die App, die sie öffnen würde, hervorheben
        let ablage_ziel = dock.ablage.as_ref().is_some_and(|a| a.oeffnen == Some(k));
        let anteil = if ablage_ziel { 0.55 } else { anteil };
        let gedrueckt = dock.gedrueckt == Some(k) && !ziehen_aktiv;
        let rausgezogen = dock.ziehen.as_ref().is_some_and(|z| z.aktiv && z.index == k && z.raus.wert > 0.5);
        let app = &mut dock.apps[k];
        let da_ziel = if app.wird_entfernt || rausgezogen { 0.0 } else { 1.0 };

        bewegt |= app.zoom.schritt(1.0 + (zoom_max - 1.0) * anteil, dt, anim::ZOOM, 0.001);
        bewegt |= app.da.schritt(da_ziel, dt, if da_ziel > 0.5 { anim::POP } else { anim::SANFT }, 0.002);
        bewegt |= app.druck.schritt(if gedrueckt { 0.84 } else { 1.0 }, dt, anim::DRUCK, 0.002);
        bewegt |= app.kachel.schritt(if hover == Some(k) || ablage_ziel { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
        bewegt |= app.versatz.schritt(0.0, dt, anim::POSITION, 0.1);
        let punkt_ziel = if app.laeuft && punkte_an { 1.0 } else { 0.0 };
        bewegt |= app.punkt.schritt(punkt_ziel, dt, anim::POP, 0.005);
        if app.huepfen.is_some() {
            bewegt = true;
        }
    }

    // Fertig ausgeblendete Icons rauswerfen
    if dock.apps.iter().any(|a| a.wird_entfernt && a.da.wert < 0.01) {
        dock.apps.retain(|a| !(a.wird_entfernt && a.da.wert < 0.01));
        dock.neu_ordnen = true;
    }

    // ── Layout: jedes Icon so lang wie sein Zoom, alles mittig ──
    let laengen: Vec<f32> = dock
        .apps
        .iter()
        .map(|app| {
            let grundbreite = if app.eintrag.ist_trenner() { g * TRENNER_BREITE } else { g * app.zoom.wert };
            grundbreite * app.da.wert.clamp(0.0, 1.2)
        })
        .collect();
    let luecken: Vec<f32> = dock.apps.iter().map(|app| a * app.da.wert.clamp(0.0, 1.0)).collect();
    // Lücke für etwas, das gerade von außen drübergezogen wird
    if let Some(stelle) = dock.ablage.as_ref().and_then(|a| a.stelle) {
        dock.luecke_stelle = stelle.min(dock.apps.len());
    }
    let luecke_ziel = if dock.ablage.as_ref().is_some_and(|a| a.stelle.is_some()) { 1.0 } else { 0.0 };
    bewegt |= dock.luecke.schritt(luecke_ziel, dt, anim::POSITION, 0.002);
    let extra = (g + a) * dock.luecke.wert.max(0.0);

    let gesamt: f32 = laengen.iter().sum::<f32>() + luecken.iter().skip(1).sum::<f32>() + extra;
    let mut u = mitte_u - gesamt / 2.0;
    let mut mitten = Vec::with_capacity(dock.apps.len());
    for k in 0..dock.apps.len() {
        if k == dock.luecke_stelle {
            u += extra;
        }
        if k > 0 {
            u += luecken[k];
        }
        mitten.push(u + laengen[k] / 2.0);
        u += laengen[k];
    }

    // Nach dem Umsortieren: Icons gleiten von ihrer alten Position zur neuen
    if dock.neu_ordnen {
        dock.neu_ordnen = false;
        for (k, app) in dock.apps.iter_mut().enumerate() {
            if let Some(r) = app.rect {
                app.versatz.wert = (r.x + r.b / 2.0) - mitten[k];
                bewegt = true;
            }
        }
    }

    // Icon-Rechtecke: an der Kante bündig, wachsen nach innen
    for (k, app) in dock.apps.iter_mut().enumerate() {
        if app.eintrag.ist_trenner() {
            // Trennlinie: so breit wie ihr Platz, so hoch wie ein Icon
            let b = laengen[k];
            app.rect = Some(Rechteck { x: mitten[k] + app.versatz.wert - b / 2.0, y: kante + innen, b, h: g });
            continue;
        }
        let groesse = g * app.zoom.wert * app.da.wert.max(0.0) * app.druck.wert;
        let hoch = app.huepfen.and_then(|s| huepf_hoehe(s, g));
        if hoch.is_none() {
            app.huepfen = None;
        }
        let basis = kante + innen + g * (1.0 - app.druck.wert) / 2.0;
        app.rect = Some(Rechteck {
            x: mitten[k] + app.versatz.wert - groesse / 2.0,
            y: basis + hoch.unwrap_or(0.0),
            b: groesse,
            h: groesse,
        });
    }

    // Hintergrund umschließt alle Icons (wächst also mit der Welle mit)
    let (anfang, ende) = dock
        .apps
        .iter()
        .zip(&laengen)
        .zip(&mitten)
        .map(|((app, l), m)| (m + app.versatz.wert - l / 2.0, m + app.versatz.wert + l / 2.0))
        .fold((f32::MAX, f32::MIN), |(x, y), (p, q)| (x.min(p), y.max(q)));
    let (anfang, ende) = if dock.luecke_stelle >= dock.apps.len() && extra > 0.0 && anfang <= ende {
        (anfang, ende + extra)
    } else if dock.luecke_stelle == 0 && extra > 0.0 && anfang <= ende {
        (anfang - extra, ende)
    } else {
        (anfang, ende)
    };
    dock.bg = if dock.apps.is_empty() || anfang > ende {
        Rechteck { x: mitte_u - (g / 2.0 + innen), y: kante, b: g + 2.0 * innen, h: bg_dicke }
    } else {
        Rechteck { x: anfang - innen, y: kante, b: ende - anfang + 2.0 * innen, h: bg_dicke }
    };
    dock.bg_schirm = achse.zu_bildschirm(dock.bg);

    // ── Gezogenes Icon ─────────────────────────────────────
    let rausziehen = RAUSZIEH_ABSTAND * dock.skalierung;
    if let Some(z) = dock.ziehen.as_mut().filter(|z| z.aktiv) {
        // Läuft schon das Windows-Ziehen, bleibt das Icon "draußen", bis losgelassen wird
        let draussen = z.windows || !dock.bg.vergroessert(rausziehen).enthaelt(mu, mw);
        // Über einem anderen Dock?
        z.ziel_dock = andere.iter().find(|(_, r)| r.vergroessert(20.0).enthaelt(sx, sy)).map(|(i, _)| *i);
        // Im Dock halten. (Ist das Dock gerade schmaler als ein Icon, kann "links" größer als
        // "rechts" sein — dann einfach die Mitte nehmen, statt abzustürzen.)
        let links = dock.bg.x + innen + g / 2.0;
        let rechts = dock.bg.x + dock.bg.b - innen - g / 2.0;
        let ziel_u = if links < rechts { mu.clamp(links, rechts) } else { (links + rechts) / 2.0 };
        bewegt |= z.u.schritt(ziel_u, dt, anim::DRUCK, 0.1);
        bewegt |= z.raus.schritt(if draussen { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
    }

    // ── Verpuffende Icons ──────────────────────────────────
    for v in dock.verpuffen.iter_mut() {
        bewegt |= v.rest.schritt(0.0, dt, anim::SANFT, 0.01);
    }
    dock.verpuffen.retain(|v| v.rest.wert > 0.01);

    // ── Namensschild (Tooltip) ─────────────────────────────
    let tipp_fuer = hover.filter(|_| dock.e.namen_zeigen && dock.gedrueckt.is_none() && dock.verschieben.is_none() && !ziehen_aktiv);
    match (tipp_fuer, dock.hover_seit) {
        (Some(k), Some((alt, _))) if alt == k => {}
        (Some(k), _) => dock.hover_seit = Some((k, jetzt)),
        (None, _) => dock.hover_seit = None,
    }
    let schon_sichtbar = dock.tipp.as_ref().is_some_and(|t| t.ist_sichtbar());
    let zeigen = dock.hover_seit.filter(|(_, seit)| schon_sichtbar || seit.elapsed().as_secs_f32() >= TIPP_VERZOEGERUNG);
    match zeigen.and_then(|(k, _)| dock.apps.get(k).and_then(|app| app.rect.map(|r| (app.eintrag.name.clone(), r)))) {
        Some((name, r)) => {
            let anker = achse.zu_bildschirm(r);
            let stil = Stil::von(&dock.e);
            dock.tipp.get_or_insert_with(Tipp::neu).zeige(&name, anker, dock.kante, dock.skalierung, &stil);
        }
        None => {
            if let Some(t) = dock.tipp.as_mut() {
                t.verstecke();
            }
            // Noch am Warten auf die Verzögerung? Dann weiter Bilder malen.
            if dock.hover_seit.is_some() {
                bewegt = true;
            }
        }
    }
    if let Some(t) = dock.tipp.as_mut() {
        bewegt |= t.schritt(dt, dock.skalierung, &umfeld.bereich);
    }

    // ── Ganzes Dock ein-/ausblenden ────────────────────────
    bewegt |= dock.sicht.schritt(if dock.zeigen { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);

    // ── Malen ──────────────────────────────────────────────
    zeichnen(dock, &achse, g, kante, ausloeser);

    // Fertig ausgeblendet → Fenster verstecken, Speicher frei, schlafen
    if !dock.zeigen && dock.sicht.wert <= 0.0 {
        unsafe {
            ShowWindow(dock.fenster, SW_HIDE);
        }
        puffer_freigeben(dock);
        dock.tipp = None;
        dock.laeuft = false;
        return;
    }

    // Weiterlaufen, solange sich was bewegt, gezogen wird — oder die Maus über einem
    // vergrößerten Icon steht, das über den Rand ragt (dort meldet Windows keine Bewegungen).
    dock.laeuft = bewegt || ziehen_aktiv || dock.verschieben.is_some() || (maus_drin && !dock.maus_verfolgt);

    // Alles steht still → Mal-Puffer freigeben. Windows hat das fertige Bild schon,
    // das Dock bleibt also sichtbar. Beim nächsten Bewegen wird ein neuer Puffer angelegt.
    if !dock.laeuft {
        puffer_freigeben(dock);
    }

    // Automatisch ausblenden: Solange das Dock draußen ist, alle ¼ Sekunde kurz nachsehen, ob
    // die Maus noch da ist. (Windows meldet nicht jedes Weggehen — z. B. nach einem Menü.)
    // Ist es weggefahren, braucht es das nicht: Dann weckt der Rand-Streifen das Dock.
    unsafe {
        if !dock.laeuft && dock.auto_ausblenden && dock.zeigen && versteckt_ziel < 0.5 {
            SetTimer(dock.fenster, TIMER_AUSBLENDEN, 250, None);
        } else if dock.auto_ausblenden {
            KillTimer(dock.fenster, TIMER_AUSBLENDEN);
        }
    }
}

/// Automatisch ausblenden: der unsichtbare Streifen direkt am Rand (Dock-Koordinaten)
fn ausloeser_streifen(dock: &Dock) -> Rechteck {
    Rechteck { x: dock.bg.x, y: -1.0, b: dock.bg.b, h: AUSLOESER * dock.skalierung + 1.0 }
}

/// Automatisch ausblenden: Ist die Maus (u, w) am Rand-Streifen oder am Dock — samt Platz für
/// vergrößerte Icons? Dann bleibt es draußen.
fn maus_haelt_dock(dock: &Dock, u: f32, w: f32) -> bool {
    let g = dock.groesse.wert;
    let zoom_platz = g * (dock.e.hover_zoom - 1.0).max(0.0) + 8.0 * dock.skalierung;
    let halte = dock.bg.vergroessert(4.0 * dock.skalierung);
    let halte = Rechteck { h: halte.h + zoom_platz, ..halte };
    ausloeser_streifen(dock).enthaelt(u, w) || (dock.versteckt.wert < 0.9 && halte.enthaelt(u, w))
}

/// Malt alles ins Fenster. Das Fenster ist etwas größer als das Dock, damit vergrößerte
/// und hüpfende Icons nach innen hin Platz haben (der Rest ist durchsichtig).
fn zeichnen(dock: &mut Dock, achse: &Achse, g: f32, kante: f32, ausloeser: Rechteck) {
    let s = dock.skalierung;
    let platz = g * (dock.e.hover_zoom - 1.0) + g * HUEPF_HOEHE + 12.0 * s;

    // Fensterfläche in Dock-Koordinaten → Bildschirm
    let mut flaeche = Rechteck { x: dock.bg.x - 4.0, y: kante - 2.0, b: dock.bg.b + 8.0, h: dock.bg.h + platz + 2.0 };
    if dock.auto_ausblenden {
        // Fenster reicht immer bis an den Rand (für den Auslöse-Streifen) — aber nie darüber
        // hinaus: Was in den Rand gefahren ist, wird einfach abgeschnitten.
        let ende = (flaeche.y + flaeche.h).max(ausloeser.y + ausloeser.h);
        flaeche.y = 0.0;
        flaeche.h = ende;
    }
    let schirm = achse.zu_bildschirm(flaeche);
    let fenster_x = schirm.x.floor() as i32;
    let fenster_y = schirm.y.floor() as i32;
    let breite = ((schirm.x + schirm.b).ceil() as i32 - fenster_x).max(1);
    let hoehe = ((schirm.y + schirm.h).ceil() as i32 - fenster_y).max(1);

    if !puffer_bereit(dock, breite, hoehe) {
        return;
    }
    let puffer = dock.puffer.as_ref().unwrap();
    let pixel = unsafe { std::slice::from_raw_parts_mut(puffer.pixel, (puffer.breite * puffer.hoehe) as usize) };
    let mut l = Leinwand { pixel, breite: puffer.breite, hoehe: puffer.hoehe };
    l.leeren_bis(breite, hoehe); // nur den Teil leeren, den wir gleich benutzen

    // Dock-Koordinaten → Fenster-Pixel
    let (ox, oy) = (fenster_x as f32, fenster_y as f32);
    let lokal = |r: Rechteck| {
        let r = achse.zu_bildschirm(r);
        Rechteck { x: r.x - ox, y: r.y - oy, ..r }
    };

    // 0) Automatisch ausblenden: fast unsichtbarer Streifen am Rand. Ganz durchsichtige Pixel
    //    "sieht" Windows nicht — die Maus würde durchfallen. Deckkraft 2 von 255 reicht.
    if dock.auto_ausblenden {
        let streifen = Rechteck { y: 0.0, h: AUSLOESER * s, ..ausloeser };
        l.kachel(lokal(streifen), 0.0, Farbe { r: 0, g: 0, b: 0, a: 2 }, 1.0);
    }

    // 1) Hintergrund
    l.abgerundet(lokal(dock.bg), dock.e.ecken_radius * s, RAND_BREITE * s, farbe(dock.e.hintergrund), farbe(dock.e.rand));

    // Leeres Dock: ein "+" als Hinweis, dass man hier etwas ablegen kann
    if dock.apps.is_empty() {
        let mitte = lokal(dock.bg).mitte();
        let (lang, dick) = (g * 0.36, (2.0 * s).max(2.0));
        let weiss = Farbe { r: 255, g: 255, b: 255, a: 110 };
        l.kachel(Rechteck { x: mitte.0 - lang / 2.0, y: mitte.1 - dick / 2.0, b: lang, h: dick }, dick / 2.0, weiss, 1.0);
        l.kachel(Rechteck { x: mitte.0 - dick / 2.0, y: mitte.1 - lang / 2.0, b: dick, h: lang }, dick / 2.0, weiss, 1.0);
    }

    // 2) Hover-Kacheln + Icons
    let stil = Stil::von(&dock.e);
    let gezogen = dock.ziehen.as_ref().filter(|z| z.aktiv).map(|z| z.index);
    for (k, app) in dock.apps.iter().enumerate() {
        let Some(r) = app.rect else { continue };
        if gezogen == Some(k) {
            continue; // kommt zum Schluss obendrauf
        }
        if app.eintrag.ist_trenner() {
            male_trenner(&mut l, &dock.e, lokal(trenner_linie(r, s)), app.da.wert.clamp(0.0, 1.0));
            continue;
        }
        if app.kachel.wert > 0.01 {
            let kachel = r.vergroessert(4.0 * s * app.zoom.wert);
            l.kachel(lokal(kachel), kachel.b * 0.24, farbe(dock.e.hover_farbe), app.kachel.wert);
        }
        male_app(&mut l, app, lokal(r), g, app.da.wert.clamp(0.0, 1.0));

        // Balken für laufende Apps: sitzt an der Icon-Kante und ragt halb ins Icon hinein.
        // Unten/oben: immer optisch UNTER dem Icon. Links/rechts: zur Bildschirmkante hin.
        if app.punkt.wert > 0.01 {
            let p = app.punkt.wert.max(0.0);
            let dicke = (r.b * 0.085).max(4.5 * s);
            let laenge = (r.b * 0.32 * p).max(dicke * p.min(1.0));
            let einzug = r.h * 0.07; // Icons haben meist etwas leeren Rand → ein Stück nach innen
            let mitte_w = if dock.kante == Kante::Oben { r.y + r.h - einzug } else { r.y + einzug };
            let balken = Rechteck { x: r.x + r.b / 2.0 - laenge / 2.0, y: mitte_w - dicke / 2.0, b: laenge, h: dicke };
            let deck = app.da.wert.clamp(0.0, 1.0);
            // feiner Kontrast-Rand, dann der Balken selbst
            let aussen = balken.vergroessert(1.2 * s);
            l.kachel(lokal(aussen), aussen.h.min(aussen.b) / 2.0, stil.kontrast, deck);
            l.kachel(lokal(balken), dicke / 2.0, stil.akzent, deck);
        }
    }

    // 3) Gezogenes Icon: folgt der Maus, leicht angehoben, verblasst wenn es rausgezogen wird
    if let Some(z) = dock.ziehen.as_ref().filter(|z| z.aktiv) {
        if let Some(app) = dock.apps.get(z.index) {
            // So groß wie sein Platz gerade (mit Vergrößerung), ein kleines bisschen größer = "angehoben"
            let groesse = g * app.zoom.wert.max(1.0) * 1.04;
            let r = Rechteck { x: z.u.wert - groesse / 2.0, y: kante + dock.innen_px() + g * 0.12, b: groesse, h: groesse };
            // über einem anderen Dock nur halb verblassen (es wird ja verschoben, nicht gelöscht)
            let verblassen = if z.ziel_dock.is_some() { 0.45 } else { 0.7 };
            if app.eintrag.ist_trenner() {
                let platz = Rechteck { x: z.u.wert - g * TRENNER_BREITE / 2.0, y: r.y, b: g * TRENNER_BREITE, h: g };
                male_trenner(&mut l, &dock.e, lokal(trenner_linie(platz, s)), 1.0 - verblassen * z.raus.wert);
            } else {
                male_app(&mut l, app, lokal(r), g, 1.0 - verblassen * z.raus.wert);
            }
        }
    }

    // 4) Verpuffende Icons: werden größer und verschwinden
    for v in &dock.verpuffen {
        let t = v.rest.wert;
        let r = v.rect.vergroessert(v.rect.b * 0.25 * (1.0 - t));
        if let Some(icon) = &v.icon {
            l.icon(icon, lokal(r), t * 0.8);
        }
    }

    // An Windows übergeben (nur der benötigte Ausschnitt des Puffers)
    unsafe {
        let bildschirm = GetDC(null_mut());
        let position = POINT { x: fenster_x, y: fenster_y };
        let groesse = SIZE { cx: breite, cy: hoehe };
        let quelle = POINT { x: 0, y: 0 };
        let mischung = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (dock.sicht.wert.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(dock.fenster, bildschirm, &position, &groesse, puffer.dc, &quelle, 0, &mischung, ULW_ALPHA);
        ReleaseDC(null_mut(), bildschirm);
    }
    dock.fenster_pos = (fenster_x, fenster_y);
}

/// Die eigentliche Linie innerhalb des Platzes einer Trennlinie (Dock-Koordinaten)
fn trenner_linie(platz: Rechteck, s: f32) -> Rechteck {
    let dicke = (1.6 * s).max(1.5);
    let (mu, mw) = platz.mitte();
    Rechteck { x: mu - dicke / 2.0, y: mw - platz.h * 0.31, b: dicke, h: platz.h * 0.62 }
}

/// Trennlinie in der Randfarbe des Docks (etwas kräftiger, damit man sie sieht)
fn male_trenner(l: &mut Leinwand, e: &Einstellungen, r: Rechteck, deckkraft: f32) {
    let f = farbe(e.rand);
    let f = Farbe { a: ((f.a as u16 * 2).clamp(80, 200)) as u8, ..f };
    l.kachel(r, r.b.min(r.h) / 2.0, f, deckkraft);
}

/// Malt eine App: das passende Icon (normal oder groß), sonst einen Platzhalter.
fn male_app(l: &mut Leinwand, app: &DockApp, r: Rechteck, g: f32, deckkraft: f32) {
    let icon = if r.b <= g * 1.04 { app.normal.as_ref() } else { app.gross.as_ref().or(app.normal.as_ref()) };
    match icon {
        Some(icon) => l.icon(icon, r, deckkraft),
        None => l.kachel(r, r.b * 0.22, PLATZHALTER_FARBE, deckkraft),
    }
}

/// Sorgt dafür, dass ein Mal-Puffer existiert, der mindestens so groß ist wie nötig.
/// Er wird großzügig angelegt, damit das Dock beim Wachsen nicht ständig einen neuen braucht.
fn puffer_bereit(dock: &mut Dock, breite: i32, hoehe: i32) -> bool {
    if let Some(p) = &dock.puffer {
        if p.breite >= breite && p.hoehe >= hoehe {
            return true;
        }
    }
    // etwas Reserve, damit kleine Größenänderungen (Welle) keinen neuen Puffer brauchen
    let breite = (breite + 96) / 32 * 32;
    let hoehe = (hoehe + 16) / 16 * 16;
    puffer_freigeben(dock);
    unsafe {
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
        let bildschirm = GetDC(null_mut());
        let dc = CreateCompatibleDC(bildschirm);
        ReleaseDC(null_mut(), bildschirm);
        let mut zeiger: *mut c_void = null_mut();
        let bild = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut zeiger, null_mut(), 0);
        if bild.is_null() || zeiger.is_null() {
            DeleteDC(dc);
            return false;
        }
        let altes = SelectObject(dc, bild);
        dock.puffer = Some(Puffer { dc, bild, altes, pixel: zeiger as *mut u32, breite, hoehe });
    }
    true
}

fn puffer_freigeben(dock: &mut Dock) {
    if let Some(p) = dock.puffer.take() {
        unsafe {
            SelectObject(p.dc, p.altes);
            DeleteObject(p.bild);
            DeleteDC(p.dc);
        }
    }
}

// ═══════════════════════════════════════════════════════════════
//  Maus, Klicks, Drag & Drop
// ═══════════════════════════════════════════════════════════════

/// Mausposition aus `l` (Fenster-Pixel) → Bildschirm
fn maus_schirm(dock: &Dock, l: LPARAM) -> (f32, f32) {
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    ((x + dock.fenster_pos.0) as f32, (y + dock.fenster_pos.1) as f32)
}

/// Mausposition aus `l` → Dock-Koordinaten (u, w)
fn maus_dock(dock: &Dock, l: LPARAM) -> (f32, f32) {
    let (x, y) = maus_schirm(dock, l);
    dock.achse().zu_dock(x, y)
}

/// Welches Icon liegt unter dem Punkt? (Dock-Koordinaten)
fn icon_unter(dock: &Dock, u: f32, w: f32) -> Option<usize> {
    dock.apps.iter().position(|app| {
        app.rect.is_some_and(|r| !app.wird_entfernt && u >= r.x && u < r.x + r.b && w >= dock.bg.y && w < r.y + r.h)
    })
}

/// Arbeitsordner für eine App: der Ordner der EXE, falls es ihn gibt
fn arbeitsordner(pfad: &str) -> Option<Vec<u16>> {
    let ordner = Path::new(pfad).parent()?;
    ordner.is_dir().then(|| breit(&ordner.to_string_lossy()))
}

/// Startet eine App (EXE, Verknüpfung, Ordner, Store-App ... alles, was Windows "öffnen" kann).
fn starte_app(pfad: &str) {
    // Gibt's die Datei nicht mehr (z. B. App hat sich in einen neuen Versions-Ordner
    // aktualisiert)? Dann die neue Version suchen und im Dock gleich mit ausbessern.
    if pfad.contains(":\\") && !Path::new(pfad).exists() {
        if let Some(neu) = icons::pfad_reparieren(pfad) {
            mit_zustand(|z| {
                pfade_ersetzen(z, pfad, &neu);
                speichern(z);
            });
            starte_mit(&neu, None, false);
            return;
        }
    }
    starte_mit(pfad, None, false);
}

/// Einen alten Pfad in allen Docks durch einen neuen ersetzen (Icon + "läuft"-Erkennung neu)
fn pfade_ersetzen(z: &mut Zustand, alt: &str, neu: &str) {
    for dock in z.docks.iter_mut() {
        let mut geaendert = false;
        for app in dock.apps.iter_mut().filter(|a| a.eintrag.pfad.eq_ignore_ascii_case(alt)) {
            app.eintrag.pfad = neu.to_string();
            app.ziel = laufend::ziel_von(neu);
            app.gross = icons::lade_fuer(&app.eintrag);
            app.normal = None;
            geaendert = true;
        }
        if geaendert {
            dock.skaliert_fuer = 0.0;
            dock.wecken();
        }
    }
}

/// Startet eine App — optional mit Dateien/Argumenten und optional als Administrator.
fn starte_mit(pfad: &str, argumente: Option<&str>, als_admin: bool) {
    let pfad_w = breit(pfad);
    let argumente_w = argumente.map(breit);
    let ordner = arbeitsordner(pfad);
    let ordner_zeiger = ordner.as_ref().map_or(null(), |o| o.as_ptr());
    let verb = if als_admin { w!("runas") } else { w!("open") };
    let ergebnis = unsafe {
        ShellExecuteW(
            null_mut(),
            verb,
            pfad_w.as_ptr(),
            argumente_w.as_ref().map_or(null(), |a| a.as_ptr()),
            ordner_zeiger,
            SW_SHOWNORMAL,
        )
    };
    if (ergebnis as isize) <= 32 {
        eprintln!("Konnte nicht gestartet werden: {pfad}");
    }
}

/// Explorer öffnen und die Datei darin markieren
fn speicherort_oeffnen(pfad: &str) {
    let argumente = breit(&format!("/select,\"{pfad}\""));
    unsafe {
        ShellExecuteW(null_mut(), w!("open"), w!("explorer.exe"), argumente.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

/// Windows-Dialog "Datei öffnen" für ein eigenes Icon. Gibt den gewählten Pfad zurück.
fn icon_datei_waehlen(besitzer: HWND) -> Option<String> {
    let mut puffer = [0u16; 1024];
    // Filter: Paare aus "Beschreibung" und "Muster", jeweils mit 0 getrennt, am Ende doppelt 0
    let filter: Vec<u16> = "Bilder & Icons\0*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.exe;*.dll\0Alle Dateien\0*.*\0\0"
        .encode_utf16()
        .collect();
    let titel = breit("Eigenes Icon wählen");
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = besitzer;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = puffer.as_mut_ptr();
        dialog.nMaxFile = puffer.len() as u32;
        dialog.lpstrTitle = titel.as_ptr();
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(0);
    (laenge > 0).then(|| String::from_utf16_lossy(&puffer[..laenge]))
}

unsafe fn maus_bewegt(fenster: HWND, l: LPARAM) {
    if dock_verschieben(fenster, l) {
        return;
    }
    maus_bewegt_im_dock(fenster, l);

    // Icon aus ALLEN Docks rausgezogen? Dann übernimmt das Windows-Drag & Drop
    // (→ Desktop, Explorer-Ordner, ...). Trennlinien sind keine Dateien → die nicht.
    let starten = mit_dock(fenster, |dock| {
        // Sobald es das eigene Dock verlässt — auch auf dem Weg zu einem anderen Dock. So
        // verhält sich das Ziehen überall gleich: andere Docks machen eine Lücke auf, genau wie
        // beim Reinziehen aus dem Explorer.
        let z = dock.ziehen.as_mut().filter(|z| z.aktiv && !z.windows && z.raus.wert > 0.5)?;
        let app = dock.apps.get(z.index).filter(|a| !a.eintrag.ist_trenner())?;
        z.windows = true;
        Some((z.index, app.eintrag.clone(), app.normal.clone()))
    })
    .flatten();
    if let Some((index, eintrag, bild)) = starten {
        windows_ziehen(fenster, index, eintrag, bild);
    }
}

/// Das Windows-Drag & Drop für ein rausgezogenes Icon. Wartet, bis losgelassen wurde.
unsafe fn windows_ziehen(fenster: HWND, index: usize, eintrag: AppEintrag, bild: Option<Icon>) {
    ReleaseCapture();
    let pfad = eintrag.pfad.clone();
    let pfad = pfad.as_str();
    WINDOWS_ZIEHEN.with(|w| *w.borrow_mut() = Some(WindowsZiehen { quelle: fenster, index, eintrag, zurueck: false }));
    // Während Windows das Ziehen steuert, läuft unsere normale Schleife nicht → per Timer malen
    let steuer = STEUER.with(|s| s.get());
    SetTimer(steuer, TIMER_ZIEH_BILD, 15, None);

    let ergebnis = ablage::ziehen_starten(fenster, pfad, bild.as_ref());

    KillTimer(steuer, TIMER_ZIEH_BILD);
    let zurueck = WINDOWS_ZIEHEN.with(|w| w.borrow_mut().take()).is_some_and(|w| w.zurueck);

    mit_zustand(|z| {
        let Some(dock) = z.docks.iter_mut().find(|d| d.fenster == fenster) else { return };
        let Some(zieh) = dock.ziehen.take() else { return };
        dock.gedrueckt = None;
        dock.maus_verfolgt = false;
        dock.neu_ordnen = true;
        dock.wecken();
        let passt = dock.apps.get(zieh.index).is_some_and(|a| a.eintrag.pfad == pfad);
        match ergebnis {
            // Auf dem Desktop / in einem Ordner / in einem anderen Dock gelandet → hier weg
            ablage::ZiehErgebnis::Abgelegt if !zurueck && passt => {
                dock.apps.remove(zieh.index);
            }
            // Losgelassen, wo es niemand nimmt (z. B. Taskleiste) → verpufft wie früher
            ablage::ZiehErgebnis::Abgelehnt if !zurueck && passt => {
                let app = dock.apps.remove(zieh.index);
                let g = dock.groesse.wert;
                let rect = Rechteck { x: zieh.u.wert - g / 2.0, y: dock.bg.y + dock.innen_px() + g * 0.12, b: g, h: g };
                dock.verpuffen.push(Verpuffen { icon: app.normal, rect, rest: Feder::neu(1.0) });
            }
            // Esc gedrückt oder zurück ins Dock → Icon gleitet wieder an seinen Platz
            _ => {}
        }
        speichern(z);
    });
}

/// Mausbewegung über einem Dock (Hover, Umsortieren beim Ziehen)
unsafe fn maus_bewegt_im_dock(fenster: HWND, l: LPARAM) {
    mit_dock(fenster, |dock| {
        if !dock.maus_verfolgt {
            let mut verfolgen = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: dock.fenster,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut verfolgen);
            dock.maus_verfolgt = true;
        }

        let (x, y) = maus_schirm(dock, l);
        let (u, _) = dock.achse().zu_dock(x, y);
        let platz = dock.ziehen.as_ref().map(|z| ziel_platz(dock, u, dock.lage_u.wert, z.index));

        if let Some(z) = dock.ziehen.as_mut() {
            if !z.aktiv && ((x - z.start.0).abs() > 6.0 || (y - z.start.1).abs() > 6.0) {
                z.aktiv = true;
                dock.gedrueckt = None;
            }
            // Umsortieren: Icon an den Platz unter der Maus schieben → die anderen gleiten zur Seite
            if z.aktiv && z.raus.wert < 0.5 && z.index < dock.apps.len() {
                if let Some(neu) = platz.filter(|&p| p != z.index && p < dock.apps.len()) {
                    let alt = z.index;
                    z.index = neu;
                    let app = dock.apps.remove(alt);
                    dock.apps.insert(neu, app);
                    dock.neu_ordnen = true;
                }
            }
        }
        dock.wecken();
    });
}

unsafe fn maus_gedrueckt(fenster: HWND, l: LPARAM) {
    mit_dock(fenster, |dock| {
        let (u, w) = maus_dock(dock, l);
        if let Some(index) = icon_unter(dock, u, w) {
            let start_u = dock.apps[index].rect.map_or(u, |r| r.x + r.b / 2.0);
            dock.gedrueckt = Some(index);
            dock.ziehen = Some(Ziehen {
                index,
                start: maus_schirm(dock, l),
                aktiv: false,
                u: Feder::neu(start_u),
                raus: Feder::neu(0.0),
                ziel_dock: None,
                windows: false,
            });
            // "Capture": Maus-Ereignisse kommen weiter zu uns, auch außerhalb des Docks
            SetCapture(fenster);
            dock.wecken();
        } else if !dock.fixiert && dock.bg.enthaelt(u, w) {
            // Am Hintergrund gepackt → ganzes Dock verschieben
            dock.verschieben = Some(Verschieben {
                start: maus_schirm(dock, l),
                start_mitte: dock.lage_u.wert,
                start_abstand: dock.lage_w.wert,
            });
            SetCapture(fenster);
            dock.wecken();
        }
    });
}

/// Ganzes Dock mit der Maus verschieben. Überdeckt es dabei ein anderes Dock, bleibt es stehen.
fn dock_verschieben(fenster: HWND, l: LPARAM) -> bool {
    mit_zustand(|z| {
        let Some(i) = z.docks.iter().position(|d| d.fenster == fenster) else { return false };
        if z.docks[i].verschieben.is_none() {
            return false;
        }
        let umfelder: Vec<lage::Umfeld> = (0..z.docks.len()).map(|j| umfeld_fuer(z, j)).collect();
        let d = &z.docks[i];
        let Some(v) = &d.verschieben else { return false };
        let u = &umfelder[i];
        let (b, s) = (u.bereich, d.skalierung);
        let (sx, sy) = maus_schirm(d, l);
        let (u0, w0) = lage::zu_dock(d.kante, &b, v.start.0, v.start.1);
        let (u1, w1) = lage::zu_dock(d.kante, &b, sx, sy);
        let n = d.apps.len();

        // Neue Position entlang der Kante (nahe der Mitte rastet es ein)
        let mut position = lage::position_aus_mitte(d.kante, v.start_mitte + (u1 - u0), &d.e, n, u);
        if (position - 0.5).abs() < 0.015 {
            position = 0.5;
        }
        // Neuer Abstand zum Rand
        let max = lage::max_abstand_einstellung(d.kante, &d.e, u);
        let abstand = (((v.start_abstand + (w1 - w0)) / s).round() as i32).clamp(0, max.max(0));

        // Passt das, ohne ein anderes Dock zu überdecken?
        let andere: Vec<Rechteck> = z
            .docks
            .iter()
            .enumerate()
            .filter(|(j, o)| *j != i && o.aktiv)
            .map(|(j, o)| lage::rechteck(o.kante, o.position, &o.e, o.apps.len(), &umfelder[j]))
            .collect();
        let passt = |pos: f32, abst: i32| {
            let mut e = d.e.clone();
            e.abstand_unten = abst;
            let r = lage::rechteck(d.kante, pos, &e, n, u);
            !andere.iter().any(|o| lage::zu_nah(&r, o, s))
        };
        let (alt_pos, alt_abst) = (d.position, d.e.abstand_unten);
        let neu = [(position, abstand), (position, alt_abst), (alt_pos, abstand)].into_iter().find(|(p, a)| passt(*p, *a));

        let d = &mut z.docks[i];
        if let Some((p, a)) = neu {
            d.position = p;
            d.e.abstand_unten = a;
        }
        d.wecken();
        true
    })
    .unwrap_or(false)
}

/// Was beim Loslassen passieren soll (wird erst nach dem Loslassen des Zustands ausgeführt)
enum NachLoslassen {
    Nichts,
    Starten(String),
    Stapel(String, Rechteck, Kante), // Ordner: Inhalt neben dem Icon (Bildschirm-Rechteck) zeigen
    Speichern,
}

unsafe fn maus_losgelassen(fenster: HWND, l: LPARAM) {
    ReleaseCapture();
    let aktion = mit_zustand(|z| {
        let Some(quelle) = z.docks.iter().position(|d| d.fenster == fenster) else {
            return NachLoslassen::Nichts;
        };
        let (sx, sy) = maus_schirm(&z.docks[quelle], l);
        let dock = &mut z.docks[quelle];
        if dock.verschieben.take().is_some() {
            dock.wecken();
            return NachLoslassen::Speichern; // neue Lage merken
        }
        let (u, w) = dock.achse().zu_dock(sx, sy);
        dock.gedrueckt = None;
        dock.wecken();
        let Some(zieh) = dock.ziehen.take() else { return NachLoslassen::Nichts };

        if !zieh.aktiv {
            // Kein Ziehen → Klick → hüpfen + starten.
            // (Etwas großzügig prüfen: das Icon war ja eingedrückt, also kleiner.)
            let g = dock.groesse.wert;
            let bg_anfang = dock.bg.y;
            let Some(app) = dock.apps.get_mut(zieh.index) else { return NachLoslassen::Nichts };
            let Some(r) = app.rect.map(|r| r.vergroessert(g * 0.2)) else { return NachLoslassen::Nichts };
            if !app.eintrag.ist_trenner() && u >= r.x && u < r.x + r.b && w >= bg_anfang && w < r.y + r.h {
                let pfad = app.eintrag.pfad.clone();
                // Ordner → als Stapel aufklappen (statt im Explorer öffnen)
                if Path::new(&pfad).is_dir() {
                    let icon = app.rect.unwrap_or(r);
                    let anker = Rechteck { x: icon.x, y: dock.bg.y, b: icon.b, h: dock.bg.h };
                    return NachLoslassen::Stapel(pfad, dock.achse().zu_bildschirm(anker), dock.kante);
                }
                app.huepfen = Some(Instant::now());
                return NachLoslassen::Starten(pfad);
            }
            return NachLoslassen::Nichts;
        }

        // Über einem vollen Dock losgelassen? Dann wackelt es, und das Icon bleibt, wo es war.
        if let Some(ziel) = zieh.ziel_dock.filter(|&i| i < z.docks.len() && zieh.raus.wert > 0.5) {
            let platz = lage::max_icons(z.docks[ziel].kante, &z.docks[ziel].e, &umfeld_fuer(z, ziel));
            let belegt = z.docks[ziel].apps.iter().filter(|a| !a.wird_entfernt).count();
            if belegt >= platz {
                z.docks[ziel].wackeln = Some(Instant::now());
                z.docks[ziel].wecken();
                let dock = &mut z.docks[quelle];
                dock.neu_ordnen = true;
                return NachLoslassen::Nichts;
            }
        }
        let dock = &mut z.docks[quelle];

        if zieh.index >= dock.apps.len() {
            return NachLoslassen::Nichts; // Liste hat sich inzwischen geändert (z. B. neu geladen)
        }
        if zieh.raus.wert > 0.5 {
            let app = dock.apps.remove(zieh.index);
            dock.neu_ordnen = true;

            // Über einem anderen Dock losgelassen → dorthin verschieben
            if let Some(ziel) = zieh.ziel_dock.filter(|&i| i < z.docks.len()) {
                let ziel_dock = &mut z.docks[ziel];
                let (zu, _) = ziel_dock.achse().zu_dock(sx, sy);
                let mitte_u = ziel_dock.bg.x + ziel_dock.bg.b / 2.0;
                let stelle = einfuege_stelle(ziel_dock, zu, mitte_u);
                if !ziel_dock.apps.iter().any(|a| a.eintrag.pfad.eq_ignore_ascii_case(&app.eintrag.pfad)) {
                    let mut neu = DockApp::neu(app.eintrag, app.gross, false);
                    neu.da = Feder::neu(0.0);
                    ziel_dock.apps.insert(stelle, neu);
                    ziel_dock.skaliert_fuer = 0.0;
                    ziel_dock.neu_ordnen = true;
                    ziel_dock.wecken();
                }
            } else {
                // Ins Leere → verpuffen lassen
                let dock = &mut z.docks[quelle];
                let g = dock.groesse.wert;
                let rect = Rechteck { x: zieh.u.wert - g / 2.0, y: dock.bg.y + dock.innen_px() + g * 0.12, b: g, h: g };
                dock.verpuffen.push(Verpuffen { icon: app.normal, rect, rest: Feder::neu(1.0) });
            }
        } else if let Some(app) = dock.apps.get_mut(zieh.index) {
            // Abgelegt → gleitet von der Maus an seinen Platz
            let g = dock.groesse.wert;
            app.rect = Some(Rechteck { x: zieh.u.wert - g / 2.0, y: 0.0, b: g, h: g });
            dock.neu_ordnen = true;
        }
        NachLoslassen::Speichern
    });

    match aktion {
        Some(NachLoslassen::Starten(pfad)) => starte_app(&pfad),
        Some(NachLoslassen::Stapel(ordner, anker, kante)) => {
            let stil = stil_fuer(Some(fenster));
            if let Some(gewaehlt) = crate::stapel::zeigen(&stil, anker, kante, &ordner) {
                starte_app(&gewaehlt.to_string_lossy());
            }
            // Maus ist jetzt woanders → Dock aufwecken (Zoom zurück, ggf. ausblenden)
            mit_dock(fenster, |d| {
                d.maus_verfolgt = false;
                d.wecken();
            });
        }
        Some(NachLoslassen::Speichern) => {
            mit_zustand(|z| speichern(z));
        }
        _ => {}
    }
}

// ── Modernes Drag & Drop: wird von ablage.rs aufgerufen ──────────

/// Etwas wird aufs Dock gezogen. `true` = können wir annehmen.
pub fn ablage_betreten(fenster: HWND, gezogen: Vec<Gezogen>) -> bool {
    // Kommt aus einem unserer Docks? Dann nur aufnehmen, nie "damit öffnen"
    let von_uns = WINDOWS_ZIEHEN.with(|w| w.borrow().is_some());
    let nur_programme = von_uns || gezogen.iter().all(|g| ist_programm(&g.pfad) || g.pfad.to_lowercase().starts_with("shell:"));
    mit_dock(fenster, |dock| {
        dock.ablage = Some(Ablage { gezogen, nur_programme, stelle: None, oeffnen: None });
        dock.wecken();
    })
    .is_some()
}

/// Wird drübergezogen: Lücke aufmachen oder Ziel-App hervorheben. Gibt den Effekt zurück.
pub fn ablage_ueber(fenster: HWND, x: i32, y: i32, erlaubt: u32) -> u32 {
    let effekt = mit_zustand(|z| {
        let i = z.docks.iter().position(|d| d.fenster == fenster)?;
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        let (u, w) = dock.achse().zu_dock(x as f32, y as f32);
        let voll = dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz;
        let mitte_u = dock.lage_u.wert;

        // Unter dem Zeiger liegt eine App? (Lücke rausrechnen, sonst trifft man daneben)
        let ziel = icon_unter(dock, u, w).filter(|&k| {
            let app = &dock.apps[k];
            !app.eintrag.ist_trenner() && kann_dateien_oeffnen(&app.eintrag.pfad)
        });
        let ist_quelle = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().is_some_and(|w| w.quelle == fenster));
        let ablage = dock.ablage.as_mut()?;
        if ist_quelle {
            // Zurück ins eigene Dock gezogen → Lücke an der neuen Stelle (= umsortieren).
            // Das gezogene Icon selbst zählt dabei nicht mit.
            let weg = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.index)).unwrap_or(usize::MAX);
            let ohne = dock
                .apps
                .iter()
                .enumerate()
                .filter(|(k, a)| *k != weg && a.rect.is_some_and(|r| r.x + r.b / 2.0 < u))
                .count();
            let stelle = if ohne >= weg { ohne + 1 } else { ohne }; // Stelle in der ganzen Liste
            let ablage = dock.ablage.as_mut()?;
            ablage.oeffnen = None;
            if ablage.stelle != Some(stelle) {
                ablage.stelle = Some(stelle);
                dock.wecken();
            }
            return Some(erlaubt & (ablage::EFFEKT_VERKNUEPFEN | ablage::EFFEKT_KOPIEREN));
        }
        let (stelle, oeffnen) = match ziel {
            Some(k) if !ablage.nur_programme => (None, Some(k)),
            _ if voll => (None, None),
            _ => (Some(einfuege_stelle(dock, u, mitte_u)), None),
        };
        let ablage = dock.ablage.as_mut()?;
        if ablage.stelle != stelle || ablage.oeffnen != oeffnen {
            ablage.stelle = stelle;
            ablage.oeffnen = oeffnen;
            dock.wecken();
        }
        Some(if oeffnen.is_some() {
            if erlaubt & ablage::EFFEKT_KOPIEREN != 0 { ablage::EFFEKT_KOPIEREN } else { erlaubt & ablage::EFFEKT_VERKNUEPFEN }
        } else if stelle.is_some() {
            if erlaubt & ablage::EFFEKT_VERKNUEPFEN != 0 { ablage::EFFEKT_VERKNUEPFEN } else { erlaubt & ablage::EFFEKT_KOPIEREN }
        } else {
            ablage::EFFEKT_KEINER
        })
    })
    .flatten();
    effekt.unwrap_or(ablage::EFFEKT_KEINER)
}

/// Maus hat das Dock (beim Ziehen) wieder verlassen → Lücke schließen
pub fn ablage_verlassen(fenster: HWND) {
    mit_dock(fenster, |dock| {
        dock.ablage = None;
        dock.wecken();
    });
}

/// Losgelassen: aufnehmen oder mit der App öffnen
pub fn ablage_fallen(fenster: HWND, x: i32, y: i32, erlaubt: u32) -> u32 {
    let effekt = ablage_ueber(fenster, x, y, erlaubt);
    // Eigenes Icon zurück ins eigene Dock, oder Ziel-Dock voll → Icon bleibt im alten Dock
    let von_uns = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.quelle == fenster));
    if von_uns.is_some() {
        let voll = effekt == ablage::EFFEKT_KEINER;
        if von_uns == Some(true) || voll {
            WINDOWS_ZIEHEN.with(|w| {
                if let Some(w) = w.borrow_mut().as_mut() {
                    w.zurueck = true;
                }
            });
        }
        if von_uns == Some(true) {
            // Im eigenen Dock losgelassen → an die neue Stelle verschieben
            let weg = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.index)).unwrap_or(usize::MAX);
            mit_zustand(|z| {
                if let Some(d) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                    let stelle = d.ablage.take().and_then(|a| a.stelle);
                    d.luecke = Feder::neu(0.0);
                    if let Some(stelle) = stelle.filter(|_| weg < d.apps.len()) {
                        let ziel = if stelle > weg { stelle - 1 } else { stelle };
                        let app = d.apps.remove(weg);
                        d.apps.insert(ziel.min(d.apps.len()), app);
                        d.neu_ordnen = true;
                        // Das Ziehen merkt sich die neue Stelle (sonst würde es die falsche App zurückholen)
                        if let Some(zieh) = d.ziehen.as_mut() {
                            zieh.index = ziel.min(d.apps.len() - 1);
                        }
                    }
                    d.wecken();
                }
                speichern(z);
            });
            return effekt;
        }
    }
    // Kommt aus einem anderen Dock? Dann mit Name + eigenem Icon übernehmen
    let quell_eintrag = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.eintrag.clone()));
    let ergebnis = mit_zustand(|z| {
        let i = z.docks.iter().position(|d| d.fenster == fenster)?;
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        let ablage = dock.ablage.take()?;
        dock.wecken();

        if let Some(k) = ablage.oeffnen {
            let app = dock.apps.get_mut(k)?;
            app.huepfen = Some(Instant::now());
            let dateien = ablage.gezogen.iter().map(|g| g.pfad.clone()).collect();
            return Some(Ablage2::Oeffnen { app: app.eintrag.pfad.clone(), dateien });
        }
        let Some(mut stelle) = ablage.stelle else {
            dock.wackeln = Some(Instant::now()); // voll
            return None;
        };
        // Die Lücke sofort schließen — das neue Icon ploppt genau dort auf
        dock.luecke = Feder::neu(0.0);
        for g in ablage.gezogen {
            if dock.apps.iter().any(|a| a.eintrag.pfad.eq_ignore_ascii_case(&g.pfad)) {
                continue; // doppelt
            }
            if dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz {
                dock.wackeln = Some(Instant::now());
                break;
            }
            let eintrag = match quell_eintrag.clone().filter(|e| e.pfad.eq_ignore_ascii_case(&g.pfad)) {
                Some(e) => e,
                None => {
                    let name = g.name.unwrap_or_else(|| {
                        Path::new(&g.pfad).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| g.pfad.clone())
                    });
                    AppEintrag { name, pfad: g.pfad, icon: None }
                }
            };
            let vorlage = icons::lade_fuer(&eintrag);
            stelle = stelle.min(dock.apps.len());
            dock.apps.insert(stelle, DockApp::neu(eintrag, vorlage, false));
            stelle += 1;
        }
        dock.skaliert_fuer = 0.0;
        dock.neu_ordnen = true;
        speichern(z);
        None
    })
    .flatten();

    if let Some(Ablage2::Oeffnen { app, dateien }) = ergebnis {
        let argumente = dateien.iter().map(|d| format!("\"{d}\"")).collect::<Vec<_>>().join(" ");
        starte_mit(&app, Some(&argumente), false);
    }
    effekt
}

/// Ergebnis beim Fallenlassen (wird erst nach dem Zustand ausgeführt)
enum Ablage2 {
    Oeffnen { app: String, dateien: Vec<String> },
}

/// Was mit abgelegten Dateien passieren soll (alte Methode, falls Drag & Drop nicht angemeldet werden konnte)
enum AblageAlt {
    /// Dateien mit einer App öffnen (z. B. Bild auf PhotoCraft gezogen)
    Oeffnen { app: String, dateien: Vec<String> },
    /// Ins Dock aufnehmen (schon erledigt)
    Aufgenommen,
}

/// Kann man Dateien an diese App übergeben? (EXE oder Verknüpfung)
fn kann_dateien_oeffnen(pfad: &str) -> bool {
    let klein = pfad.to_lowercase();
    klein.ends_with(".exe") || klein.ends_with(".lnk")
}

/// Ist das ein Programm (das man ins Dock aufnehmen will, statt es zu öffnen)?
fn ist_programm(pfad: &str) -> bool {
    let klein = pfad.to_lowercase();
    klein.ends_with(".exe") || klein.ends_with(".lnk") || klein.ends_with(".url") || Path::new(pfad).is_dir()
}

/// Dateien wurden aufs Dock gezogen:
///   - Dokumente/Bilder direkt AUF ein App-Icon → mit dieser App öffnen
///   - sonst (oder Programme/Verknüpfungen) → ins Dock aufnehmen
unsafe fn dateien_abgelegt(fenster: HWND, ablage: HDROP) {
    let mut punkt = POINT { x: 0, y: 0 };
    DragQueryPoint(ablage, &mut punkt);

    let anzahl = DragQueryFileW(ablage, u32::MAX, null_mut(), 0);
    let mut pfade = Vec::new();
    for i in 0..anzahl {
        let laenge = DragQueryFileW(ablage, i, null_mut(), 0) as usize;
        let mut puffer = vec![0u16; laenge + 1];
        DragQueryFileW(ablage, i, puffer.as_mut_ptr(), puffer.len() as u32);
        pfade.push(String::from_utf16_lossy(&puffer[..laenge]));
    }
    DragFinish(ablage);

    let ergebnis = mit_zustand(|z| {
        let i = z.docks.iter().position(|d| d.fenster == fenster)?;
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        let sx = (punkt.x + dock.fenster_pos.0) as f32;
        let sy = (punkt.y + dock.fenster_pos.1) as f32;
        let (u, w) = dock.achse().zu_dock(sx, sy);

        // Auf ein App-Icon fallen gelassen — und es sind keine Programme? → damit öffnen
        if let Some(k) = icon_unter(dock, u, w) {
            let app = &mut dock.apps[k];
            if !app.eintrag.ist_trenner() && kann_dateien_oeffnen(&app.eintrag.pfad) && !pfade.iter().all(|p| ist_programm(p)) {
                app.huepfen = Some(Instant::now());
                let ziel = app.eintrag.pfad.clone();
                dock.wecken();
                return Some(AblageAlt::Oeffnen { app: ziel, dateien: pfade.clone() });
            }
        }

        let mitte_u = dock.bg.x + dock.bg.b / 2.0;
        let mut stelle = einfuege_stelle(dock, u, mitte_u);
        for pfad in pfade.iter() {
            if dock.apps.iter().any(|a| a.eintrag.pfad.eq_ignore_ascii_case(pfad)) {
                continue; // doppelt
            }
            // Dock voll? Dann wackeln statt über den Bildschirmrand hinauszuwachsen
            if dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz {
                dock.wackeln = Some(Instant::now());
                break;
            }
            let name = Path::new(pfad)
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| pfad.clone());
            let eintrag = AppEintrag { name, pfad: pfad.clone(), icon: None };
            let vorlage = icons::lade_fuer(&eintrag);
            dock.apps.insert(stelle, DockApp::neu(eintrag, vorlage, false));
            stelle += 1;
        }
        dock.skaliert_fuer = 0.0;
        dock.neu_ordnen = true;
        dock.wecken();
        speichern(z);
        Some(AblageAlt::Aufgenommen)
    })
    .flatten();

    if let Some(AblageAlt::Oeffnen { app, dateien }) = ergebnis {
        // Jede Datei in Anführungszeichen, durch Leerzeichen getrennt
        let argumente = dateien.iter().map(|d| format!("\"{d}\"")).collect::<Vec<_>>().join(" ");
        starte_mit(&app, Some(&argumente), false);
    }
}

// ═══════════════════════════════════════════════════════════════
//  Menüs
// ═══════════════════════════════════════════════════════════════

/// Zeigt unser eigenes Menü (im Look des Docks) und gibt die gewählte Nummer zurück (0 = nichts).
fn menue_zeigen(stil: &Stil, eintraege: &[(usize, String)]) -> usize {
    // Trennstriche aufräumen: keiner ganz oben/unten, nie zwei hintereinander
    // (sonst bleibt z. B. bei Store-Apps oben ein einsamer Strich übrig)
    let mut sauber: Vec<(usize, String)> = Vec::new();
    for (id, text) in eintraege {
        let ist_strich = *id == 0;
        if ist_strich && sauber.last().map_or(true, |(letzte, _)| *letzte == 0) {
            continue;
        }
        sauber.push((*id, text.clone()));
    }
    if sauber.last().is_some_and(|(id, _)| *id == 0) {
        sauber.pop();
    }
    crate::menue::zeigen(stil, &sauber)
}

/// Look für Menüs: vom angegebenen Dock — oder vom ersten Dock (Tray)
fn stil_fuer(fenster: Option<HWND>) -> Stil {
    mit_zustand(|z| {
        let dock = match fenster {
            Some(f) => z.docks.iter().find(|d| d.fenster == f),
            None => z.docks.iter().find(|d| d.aktiv).or(z.docks.first()),
        };
        dock.map(|d| Stil::von(&d.e))
    })
    .flatten()
    .unwrap_or_else(|| Stil::von(&Einstellungen::default()))
}

/// Rechtsklick aufs Dock: Menü für das Icon unter der Maus (oder fürs ganze Dock)
unsafe fn dock_menue(fenster: HWND, l: LPARAM) {
    // Weggefahrenes Dock (Automatisch ausblenden): Rechtsklick auf den Rand-Streifen ignorieren
    if mit_dock(fenster, |d| d.versteckt.wert > 0.5).unwrap_or(false) {
        return;
    }
    const ADMIN: usize = 1;
    const SPEICHERORT: usize = 2;
    const UMBENENNEN: usize = 3;
    const ICON_WAEHLEN: usize = 4;
    const ICON_ZURUECK: usize = 5;
    const TRENNER_EINFUEGEN: usize = 6;
    const ENTFERNEN: usize = 7;
    const EINSTELLUNGEN: usize = 8;
    const IM_EXPLORER: usize = 9;

    // Was liegt unter der Maus?
    let treffer = mit_dock(fenster, |dock| {
        let (u, w) = maus_dock(dock, l);
        icon_unter(dock, u, w).map(|i| (i, dock.apps[i].eintrag.clone(), dock.id))
    })
    .flatten();

    let mut eintraege: Vec<(usize, String)> = Vec::new();
    match &treffer {
        Some((_, e, _)) if e.ist_trenner() => {
            eintraege.push((ENTFERNEN, "Trennlinie entfernen".into()));
        }
        Some((_, e, _)) => {
            let echte_datei = !e.pfad.to_lowercase().starts_with("shell:");
            if Path::new(&e.pfad).is_dir() {
                eintraege.push((IM_EXPLORER, "Im Explorer öffnen".into()));
            }
            if echte_datei && kann_dateien_oeffnen(&e.pfad) {
                eintraege.push((ADMIN, "Als Administrator starten".into()));
            }
            if echte_datei {
                eintraege.push((SPEICHERORT, "Dateispeicherort öffnen".into()));
            }
            eintraege.push((0, String::new()));
            eintraege.push((UMBENENNEN, "Umbenennen …".into()));
            eintraege.push((ICON_WAEHLEN, "Eigenes Icon wählen …".into()));
            if e.icon.is_some() {
                eintraege.push((ICON_ZURUECK, "Standard-Icon wiederherstellen".into()));
            }
            eintraege.push((TRENNER_EINFUEGEN, "Trennlinie dahinter einfügen".into()));
            eintraege.push((0, String::new()));
            eintraege.push((ENTFERNEN, format!("\u{201E}{}\u{201C} entfernen", e.name)));
        }
        None => {
            eintraege.push((TRENNER_EINFUEGEN, "Trennlinie hinzufügen".into()));
        }
    }
    eintraege.push((0, String::new()));
    eintraege.push((EINSTELLUNGEN, "Einstellungen …".into()));

    let auswahl = menue_zeigen(&stil_fuer(Some(fenster)), &eintraege);

    // Hilfsfunktion: Eintrag ändern, Icon neu laden, speichern
    let aendern = |index: usize, aenderung: &dyn Fn(&mut AppEintrag)| {
        mit_zustand(|z| {
            if let Some(dock) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                if let Some(app) = dock.apps.get_mut(index) {
                    aenderung(&mut app.eintrag);
                    app.gross = icons::lade_fuer(&app.eintrag);
                    app.normal = None;
                    dock.skaliert_fuer = 0.0;
                    dock.wecken();
                }
            }
            speichern(z);
        });
    };

    match (auswahl, treffer) {
        (ADMIN, Some((_, e, _))) => starte_mit(&e.pfad, None, true),
        (IM_EXPLORER, Some((_, e, _))) => starte_app(&e.pfad),
        (SPEICHERORT, Some((_, e, _))) => speicherort_oeffnen(&e.pfad),
        (UMBENENNEN, Some((_, e, dock_id))) => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["--umbenennen", &dock_id.to_string(), &e.pfad]).spawn();
            }
        }
        (ICON_WAEHLEN, Some((i, _, _))) => {
            if let Some(datei) = icon_datei_waehlen(fenster) {
                aendern(i, &|e| e.icon = Some(datei.clone()));
            }
        }
        (ICON_ZURUECK, Some((i, _, _))) => aendern(i, &|e| e.icon = None),
        (TRENNER_EINFUEGEN, treffer) => {
            mit_zustand(|z| {
                if let Some(dock) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                    let stelle = treffer.map_or(dock.apps.len(), |(i, _, _)| i + 1);
                    dock.apps.insert(stelle, DockApp::neu(AppEintrag::trenner(), None, false));
                    dock.neu_ordnen = true;
                    dock.wecken();
                }
                speichern(z);
            });
        }
        (ENTFERNEN, Some((i, _, _))) => {
            mit_dock(fenster, |dock| {
                if let Some(app) = dock.apps.get_mut(i) {
                    app.wird_entfernt = true; // schrumpft weg, die anderen rücken nach
                    dock.wecken();
                }
            });
            mit_zustand(|z| speichern(z));
        }
        (EINSTELLUNGEN, _) => oeffne_einstellungen(),
        _ => {}
    }
}

/// Download-Seite der neuen Version im Browser öffnen
fn update_oeffnen() {
    if let Some(neu) = crate::update::gefunden() {
        // Nur Links zu GitHub öffnen — niemals irgendetwas anderes aus der Antwort
        if neu.link.starts_with("https://github.com/") {
            starte_app(&neu.link);
        }
    }
}

/// Rechtsklick aufs Tray-Icon: Einstellungen / Ein-Ausblenden / Beenden
unsafe fn tray_menue(steuer: HWND) {
    const EINSTELLUNGEN: usize = 1;
    const UMSCHALTEN: usize = 2;
    const BEENDEN: usize = 3;

    const UPDATE: usize = 4;

    let sichtbar = mit_zustand(|z| z.alle_sichtbar).unwrap_or(true);
    let mut eintraege = Vec::new();
    if let Some(neu) = crate::update::gefunden() {
        eintraege.push((UPDATE, format!("\u{2B07}  Update {} installieren …", neu.version)));
        eintraege.push((0, String::new()));
    }
    eintraege.extend([
        (EINSTELLUNGEN, "Einstellungen …".to_string()),
        (UMSCHALTEN, if sichtbar { "Docks ausblenden" } else { "Docks einblenden" }.to_string()),
        (0, String::new()),
        (BEENDEN, "Quiver beenden".to_string()),
    ]);

    match menue_zeigen(&stil_fuer(None), &eintraege) {
        UPDATE => oeffne_einstellungen(), // dort oben rechts: Klick installiert
        EINSTELLUNGEN => oeffne_einstellungen(),
        UMSCHALTEN => {
            mit_zustand(alle_umschalten);
        }
        BEENDEN => {
            DestroyWindow(steuer);
        }
        _ => {}
    }
}

// ═══════════════════════════════════════════════════════════════
//  Nachrichten von Windows
// ═══════════════════════════════════════════════════════════════

/// Nachrichten ans Steuerfenster (Tray, Einstellungen, Beenden)
unsafe extern "system" fn steuer_ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match nachricht {
        // Klick aufs Tray-Icon (welcher Klick, steht in `l`)
        WM_TRAY => {
            match l as u32 {
                WM_LBUTTONUP => {
                    mit_zustand(alle_umschalten);
                }
                WM_RBUTTONUP => tray_menue(fenster),
                // Klick auf die Update-Benachrichtigung (NIN_BALLOONUSERCLICK)
                0x405 => update_oeffnen(),
                _ => {}
            }
            0
        }
        // Einstellungsfenster meldet: Config geändert → neu laden
        WM_CONFIG_NEU => {
            config_neu_laden(false);
            0
        }
        // Tastenkürzel Strg + Alt + D gedrückt
        WM_HOTKEY => {
            mit_zustand(alle_umschalten);
            0
        }
        // Windows meldet: Vollbild-App gestartet oder beendet
        WM_APPBAR => {
            if w as u32 == ABN_FULLSCREENAPP {
                mit_zustand(vollbild_pruefen);
            }
            0
        }
        // Kurz nach Fenster-Ereignissen: laufende Apps neu prüfen
        WM_TIMER if w == TIMER_LAUFEND => {
            KillTimer(fenster, TIMER_LAUFEND);
            laufend_aktualisieren();
            // Steam-Spiele im Dock? Steam trägt "läuft" erst nach ein paar Sekunden ein bzw. aus.
            let steam = mit_zustand(|z| z.docks.iter().any(|d| d.apps.iter().any(|a| matches!(a.ziel, laufend::Ziel::Steam(_)))));
            if steam.unwrap_or(false) {
                SetTimer(fenster, TIMER_STEAM, 4000, None);
            }
            0
        }
        WM_TIMER if w == TIMER_UPDATE => {
            SetTimer(fenster, TIMER_UPDATE, 24 * 60 * 60 * 1000, None); // nächstes Mal morgen
            if mit_zustand(|z| z.allgemein.update_pruefen).unwrap_or(false) {
                crate::update::pruefen(fenster);
            }
            0
        }
        // Hintergrund-Prüfung hat eine neue Version gefunden → Benachrichtigung
        crate::update::WM_UPDATE => {
            // Keine aufdringliche Benachrichtigung — nur ein Hinweis im Tray-Text und -Menü.
            // Groß angezeigt wird das Update oben rechts im Einstellungsfenster.
            if let Some(neu) = crate::update::gefunden() {
                tray::text_setzen(fenster, &format!("Quiver – Update {} verfügbar", neu.version));
            }
            0
        }
        // Speicher aufräumen: Windows legt beim Icon-Laden für jedes Icon große Zwischenspeicher
        // in UNSEREM Prozess an (alle Größen bis 256 px) — die brauchen wir danach nicht mehr.
        // Wir sagen Windows: "Was gerade nicht benutzt wird, darf aus dem RAM raus."
        WM_TIMER if w == TIMER_SPEICHER => {
            KillTimer(fenster, TIMER_SPEICHER);
            if mit_zustand(|z| z.docks.iter().all(|d| !d.laeuft)).unwrap_or(false) {
                icons::NEU_GELADEN.store(false, std::sync::atomic::Ordering::Relaxed);
                use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
                SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            }
            0
        }
        // Ein veraltetes Icon frisch von Windows holen (eins pro Tick, damit nichts ruckelt)
        WM_TIMER if w == TIMER_ICONS => {
            thread_local! {
                // Schon versucht (in dieser Runde) — damit ein Icon, das es nicht gibt, nicht alle blockiert
                static VERSUCHT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
            }
            let noch_mehr = mit_zustand(|z| {
                for dock in z.docks.iter_mut() {
                    let offen = dock.apps.iter().position(|a| {
                        icons::cache_veraltet(&a.eintrag) && !VERSUCHT.with(|v| v.borrow().contains(&a.eintrag.pfad))
                    });
                    if let Some(k) = offen {
                        let app = &mut dock.apps[k];
                        VERSUCHT.with(|v| v.borrow_mut().push(app.eintrag.pfad.clone()));
                        if let Some(neu) = icons::lade_fuer_frisch(&app.eintrag) {
                            app.gross = Some(neu);
                            app.normal = None;
                            dock.skaliert_fuer = 0.0;
                            dock.wecken();
                        }
                        return true;
                    }
                }
                VERSUCHT.with(|v| v.borrow_mut().clear()); // Runde fertig
                false
            })
            .unwrap_or(false);
            SetTimer(fenster, TIMER_ICONS, if noch_mehr { 300 } else { 60 * 60 * 1000 }, None);
            0
        }
        WM_TIMER if w == TIMER_ZIEH_BILD => {
            naechstes_bild();
            0
        }
        WM_TIMER if w == TIMER_VOLLBILD => {
            KillTimer(fenster, TIMER_VOLLBILD);
            mit_zustand(vollbild_pruefen);
            0
        }
        WM_TIMER if w == TIMER_STEAM => {
            KillTimer(fenster, TIMER_STEAM);
            laufend_aktualisieren();
            0
        }
        // Bildschirm-Auflösung oder Taskleiste geändert → alle Docks neu ausrichten
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            lage::bildschirme_vergessen();
            mit_zustand(|z| {
                // Bildschirm an-/abgesteckt? → Docks auf fehlenden Bildschirmen prüfen
                if nachricht == WM_DISPLAYCHANGE {
                    sichtbarkeit_anwenden(z, false);
                }
                z.docks.iter_mut().for_each(|d| d.wecken());
            });
            DefWindowProcW(fenster, nachricht, w, l)
        }
        WM_DESTROY => {
            tray::entfernen(fenster);
            appbar(fenster, false);
            // Einstellungs- und Umbenennen-Fenster laufen als eigene Prozesse → mitschließen
            for titel in [einstellungen::TITEL, einstellungen::TITEL_UMBENENNEN] {
                let offen = FindWindowW(null(), breit(titel).as_ptr());
                if !offen.is_null() {
                    PostMessageW(offen, WM_CLOSE, 0, 0);
                }
            }
            mit_zustand(|z| {
                for dock in z.docks.iter_mut() {
                    puffer_freigeben(dock);
                    ablage::abmelden(dock.fenster);
                    DestroyWindow(dock.fenster);
                }
            });
            PostQuitMessage(0);
            0
        }
        // Explorer wurde neu gestartet → Tray-Icon ist weg, neu hinzufügen
        _ if nachricht == tray::taskleiste_neu() => {
            tray::hinzufuegen(fenster);
            appbar(fenster, false);
            appbar(fenster, true);
            mit_zustand(nach_explorer_neustart);
            0
        }
        _ => DefWindowProcW(fenster, nachricht, w, l),
    }
}

/// Nachrichten an ein Dock-Fenster (Maus, Klicks, Drag & Drop)
unsafe extern "system" fn dock_ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match nachricht {
        WM_MOUSEMOVE => {
            maus_bewegt(fenster, l);
            0
        }
        // Maus hat das Dock verlassen → aufwecken, damit die Icons zurückschrumpfen
        WM_MOUSELEAVE => {
            mit_dock(fenster, |dock| {
                dock.maus_verfolgt = false;
                dock.wecken();
            });
            0
        }
        WM_LBUTTONDOWN => {
            maus_gedrueckt(fenster, l);
            0
        }
        // Windows-Skalierung geändert / Fenster auf anderen Bildschirm → neu messen
        WM_DPICHANGED => {
            lage::bildschirme_vergessen();
            mit_dock(fenster, |dock| {
                dock.skaliert_fuer = 0.0;
                dock.wecken();
            });
            0
        }
        WM_TIMER if w == TIMER_AUSBLENDEN => {
            mit_dock(fenster, |dock| {
                if dock.auto_ausblenden && dock.zeigen {
                    // Nur aufwecken (= neu malen), wenn die Maus wirklich weg ist — sonst nichts
                    // tun. So kostet das Nachsehen fast nichts.
                    let (x, y) = maus_jetzt();
                    let (u, w) = dock.achse().zu_dock(x, y);
                    if !maus_haelt_dock(dock, u, w) {
                        dock.wecken();
                    }
                } else {
                    KillTimer(fenster, TIMER_AUSBLENDEN);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            maus_losgelassen(fenster, l);
            0
        }
        WM_RBUTTONUP => {
            dock_menue(fenster, l);
            0
        }
        WM_DROPFILES => {
            dateien_abgelegt(fenster, w as HDROP);
            0
        }
        // Fenster wird zerstört, ohne dass WIR das wollten (z. B. Explorer-Neustart bei
        // "Nur Desktop"-Docks) → merken, damit es neu angelegt wird
        WM_DESTROY => {
            mit_dock(fenster, |dock| {
                dock.fenster = null_mut();
                dock.laeuft = false;
            });
            0
        }
        // Mauszeiger: Hand über Icons, Verschiebe-Kreuz über dem Hintergrund (falls nicht fixiert)
        WM_SETCURSOR => {
            let zeiger = mit_dock(fenster, |d| {
                let (sx, sy) = maus_jetzt();
                let (u, w) = d.achse().zu_dock(sx, sy);
                if d.versteckt.wert > 0.5 {
                    IDC_ARROW // nur der Rand-Streifen eines weggefahrenen Docks
                } else if d.verschieben.is_some() || (icon_unter(d, u, w).is_none() && !d.fixiert && d.bg.enthaelt(u, w)) {
                    IDC_SIZEALL
                } else {
                    IDC_HAND
                }
            })
            .unwrap_or(IDC_HAND);
            SetCursor(LoadCursorW(null_mut(), zeiger));
            1
        }
        _ => DefWindowProcW(fenster, nachricht, w, l),
    }
}
