// dock/mod.rs — die Docks: Fenster, Animationen, Maus & Klicks.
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

// Die Teile des Docks (je eine Datei im Ordner dock/)
mod ablegen; // Drag & Drop von außen: Dateien/Programme aus dem Explorer (oder anderen Docks) ablegen.
mod ereignisse; // Die Fenster-Prozeduren: hier kommen alle Windows-Nachrichten an.
mod geloescht; // Programme erkennen, die es nicht mehr gibt → Icon zerfällt in Pixel.
mod malen; // Ein Bild vom Dock malen: Icons anordnen, Animationen, Hintergrund, Trennlinien, Puffer.
mod maus; // Maus im Dock: Drüberfahren, Klicken, Icons umsortieren, Docks verschieben, Loslassen.
mod menues; // Rechtsklick-Menüs: Dock-Menü und Tray-Menü.
mod papierkorb; // Der Papierkorb im Dock: Icon leer/voll, Dateien draufziehen = löschen, leeren.
mod sichtbar; // Sichtbarkeit: ein-/ausblenden, Fensterebene (Desktop/oben), Vollbild, AppBar.
mod starten; // Programme starten (auch als Admin), Speicherort öffnen, Icon-Datei wählen.
mod ueber_explorer; // Programme vom Explorer starten lassen (damit sie nicht unter Quiver hängen).

use crate::icons::breit;
use ablegen::*;
pub use ablegen::{ablage_betreten, ablage_fallen, ablage_ueber, ablage_verlassen};
use ereignisse::*;
use malen::*;
// Die Live-Vorschau im Einstellungsfenster malt mit genau denselben Bausteinen wie das Dock
pub(crate) use malen::{male_glanz, male_laeuft, male_leer_plus, male_trenner};
pub use maus::nummer_name;
use maus::*;
use menues::*;
pub use sichtbar::nummern_zeigen;
use sichtbar::*;
use starten::*;
pub(crate) use starten::{kopie_von, original_oder_kopie};

use crate::ablage::{self, Gezogen};
use crate::anim::{self, Feder};
use crate::config::{self, Allgemein, AppEintrag, Config, DockConfig, Einstellungen, Kante};
use crate::effekte::{self, Animationen, Verformung};
use crate::icons::{self, Icon};
use crate::laufend::{self, Ziel};
use crate::render::{maus_verlassen_melden, Bild, Farbe, Leinwand, Rechteck, WM_MOUSELEAVE};
use crate::schrift::TextMaske;
use crate::tipp::{self, Tipp};
use crate::{einstellungen, lage, tray};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryPoint, SHAppBarMessage, ShellExecuteW, ABM_NEW, ABM_REMOVE,
    ABN_FULLSCREENAPP, APPBARDATA, HDROP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Feste Werte (die verstellbaren stehen in config.rs / im Einstellungsfenster)
pub(crate) const PLATZHALTER_FARBE: Farbe = Farbe { r: 120, g: 120, b: 130, a: 220 };
const RAUSZIEH_ABSTAND: f32 = 40.0; // So weit aus dem Dock ziehen = Icon entfernen
pub(crate) const TRENNER_BREITE: f32 = 0.4; // Platz für eine Trennlinie (Anteil der Icon-Größe)
const AUSLOESER: f32 = 3.0; // Automatisch ausblenden: so dick ist der unsichtbare Streifen am Rand

/// Eigene Nachricht vom Einstellungsfenster: "Config hat sich geändert, bitte neu laden"
pub const WM_CONFIG_NEU: u32 = WM_APP + 1;
/// Eigene Nachricht vom Tray-Icon (Klick aufs Symbol neben der Uhr)
pub const WM_TRAY: u32 = WM_APP + 2;
/// Vom Player: er braucht am Rand mehr/weniger Platz → Dock neu ausrichten
pub const WM_PLATZ: u32 = WM_APP + 4;
/// Eigene Nachricht von Windows: "Vollbild-App gestartet/beendet" (wie bei der Taskleiste)
const WM_APPBAR: u32 = WM_APP + 3;
/// Vom Zahlenfenster (nummer.rs): fertig — in `w` steht die Nummer der App, 0 = abgebrochen
pub const WM_NUMMER: u32 = WM_APP + 7;
/// Timer: "Laufende Apps neu prüfen" (kurz nach einem Fenster-Ereignis)
const TIMER_LAUFEND: usize = 7;
/// Timer (am Dock-Fenster): "Ist die Maus noch da?" — nur bei Automatisch ausblenden
const TIMER_AUSBLENDEN: usize = 8;
/// Timer (Steuerfenster): Steam meldet Start/Ende eines Spiels etwas verzögert → später nochmal schauen
const TIMER_STEAM: usize = 9;
/// Timer (Steuerfenster): nach Updates schauen — 5 s nach dem Start, dann alle 24 Stunden
const TIMER_UPDATE: usize = 10;
/// Timer (Steuerfenster): anderes Fenster im Vordergrund → kurz danach Vollbild prüfen
const TIMER_VOLLBILD: usize = 11;
/// Timer (Steuerfenster): während des Windows-Drag & Drops weiter Bilder malen
const TIMER_ZIEH_BILD: usize = 12;
/// Timer (Steuerfenster): nach dem Laden von Icons kurz warten, dann Speicher aufräumen
const TIMER_SPEICHER: usize = 13;
/// Timer (Steuerfenster): alte Icons im Zwischenspeicher nach und nach frisch holen
const TIMER_ICONS: usize = 14;
/// Timer (Steuerfenster): kurz nach einer Meldung vom Papierkorb nachsehen, ob er voll ist
const TIMER_PAPIERKORB: usize = 15;
/// Fenster-Wahl mit Pfeiltasten/Mausrad: 0,65 s nach dem letzten Druck wird geöffnet
const TIMER_WAHL: usize = 16;
/// Kurz nach einem HDR-Klick: Stand der HDR-Schalter nochmal lesen
const TIMER_HDR: usize = 17;
/// Fenster-Vorschau steht an: einmal wecken, wenn die Wartezeit um ist
const TIMER_VORSCHAU: usize = 18;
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
    nochmal: u8,                      // so oft nach diesem Hüpfen noch einmal (Aufmerksamkeit)
    aufmerksam_seit: Option<Instant>, // zuletzt wegen Aufmerksamkeit gehüpft
    wird_entfernt: bool,
    nummer: Option<(usize, TextMaske)>, // für "App per Nummer starten" — gemalt nur, solange das offen ist
    rect: Option<Rechteck>,             // wo es zuletzt gemalt wurde (Dock-Koordinaten u/w)

    ziel: Ziel,           // woran wir erkennen, ob die App läuft
    ist_ordner: bool,     // gemerkt, damit nicht jede Mausbewegung die Platte fragt
    laeuft: bool,         // läuft sie gerade?
    fenster: u8,          // so viele Fenster hat sie offen (höchstens 3)
    minimiert: bool,      // alle ihre Fenster sind minimiert
    geloescht: bool,      // Programm gibt es nicht mehr → Icon zerfällt (geloescht.rs)
    hdr_an: Option<bool>, // HDR-Schalter: zuletzt gezeigter Stand
    punkt: Feder,         // Punkt unter dem Icon (0 = weg, 1 = da)

    // Einstellbare Animationen (effekte.rs)
    hoch: Feder,            // beim Drüberfahren angehoben (Pixel)
    glanz: Feder,           // beim Drüberfahren leuchtend (0..1)
    stups: Option<Instant>, // "Hüpfer" beim Drüberfahren: seit wann
    aussehen: Verformung,   // so wurde es zuletzt gemalt (Deckkraft, Leuchten ...)
}

impl DockApp {
    /// `vorlage`: ein Icon in beliebiger Größe — wird beim nächsten Bild passend verkleinert
    fn neu(eintrag: AppEintrag, vorlage: Option<Icon>, sichtbar: bool) -> Self {
        let eintrag_pfad = eintrag.pfad.clone();
        bald_pruefen(); // läuft die neue App vielleicht schon? → gleich nachsehen
        geloescht::bald_wieder();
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
            nochmal: 0,
            aufmerksam_seit: None,
            wird_entfernt: false,
            nummer: None,
            rect: None,
            ziel: laufend::ziel_von(&eintrag_pfad),
            ist_ordner: Path::new(&eintrag_pfad).is_dir(),
            laeuft: false,
            fenster: 0,
            minimiert: false,
            geloescht: false,
            hdr_an: None,
            punkt: Feder::neu(0.0),
            hoch: Feder::neu(0.0),
            glanz: Feder::neu(0.0),
            stups: None,
            aussehen: Verformung::default(),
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
    index: usize,             // welches Icon (wandert beim Umsortieren mit)
    start: (f32, f32),        // wo die Maus gedrückt wurde (Bildschirm)
    aktiv: bool,              // erst nach ein paar Pixeln Bewegung zählt es als Ziehen
    u: Feder,                 // gezogenes Icon folgt der Maus (entlang des Docks)
    raus: Feder,              // 0 = im Dock, 1 = rausgezogen
    ziel_dock: Option<usize>, // über einem anderen Dock? (Index in der Dock-Liste)
    windows: bool,            // aus allen Docks raus → Windows-Drag & Drop läuft (Desktop, Ordner ...)
}

/// Läuft gerade ein Windows-Drag & Drop, das in einem unserer Docks angefangen hat?
struct WindowsZiehen {
    quelle: HWND,        // Dock, aus dem das Icon kommt
    index: usize,        // ... an welcher Stelle es dort steht
    eintrag: AppEintrag, // ... mit Name + eigenem Icon (wandert mit ins andere Dock)
    zurueck: bool,       // bleibt im Quell-Dock (zurückgelegt oder Ziel voll) → dort nicht löschen
}

thread_local! {
    /// Ein eigenes Icon wurde per WM_DROPFILES fallen gelassen, die Nachricht steht noch aus
    static EIGENES_FALLEN: Cell<bool> = const { Cell::new(false) };
    static WINDOWS_ZIEHEN: RefCell<Option<WindowsZiehen>> = const { RefCell::new(None) };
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
    nur_programme: bool,    // nur Programme/Verknüpfungen → immer aufnehmen
    loeschbar: bool,        // echte Dateien, NICHT aus einem unserer Docks → dürfen in den Papierkorb
    stelle: Option<usize>,  // hier würde es eingefügt (Lücke)
    oeffnen: Option<usize>, // ... oder mit dieser App geöffnet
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
    position: f32,         // 0..1 entlang der Kante (0.5 = Mitte)
    fixiert: bool,         // true = nicht mit der Maus verschiebbar
    nur_desktop: bool,     // true = liegt hinter allen Fenstern
    auto_ausblenden: bool, // true = fährt weg, wenn die Maus woanders ist
    bildschirm: String,    // auf welchem Bildschirm ("" = Hauptbildschirm)
    fenster: HWND,
    apps: Vec<DockApp>,
    e: Einstellungen,
    skalierung: f32,

    groesse: Feder, // Icon-Größe in Pixeln (animiert)
    lage_u: Feder,  // Mitte des Docks entlang der Kante (animiert)
    lage_w: Feder,  // Abstand zum Rand (animiert)
    lage_bereit: bool,
    verschieben: Option<Verschieben>,
    skaliert_fuer: f32,                   // auf welche Größe die Icons gerade verkleinert sind
    wackeln: Option<Instant>,             // "Dock ist voll"-Wackeln
    tipp: Option<Tipp>,                   // Namensschild (wird erst bei Bedarf angelegt)
    zeigen: bool,                         // soll das Dock gerade zu sehen sein?
    ablage: Option<Ablage>,               // wird gerade etwas von außen aufs Dock gezogen?
    luecke: Feder,                        // Lücke, die beim Drüberziehen aufgeht (0..1)
    luecke_stelle: usize,                 // ... vor welchem Eintrag
    sicht: Feder,                         // Deckkraft des ganzen Docks (für weiches Aus-/Einblenden)
    versteckt: Feder,                     // Automatisch ausblenden: 0 = da, 1 = ganz in den Rand gefahren
    einfahren: Feder,                     // Dock erscheint "Hereingleiten": 1 = noch im Rand, 0 = da
    hover_zuletzt: Option<usize>,         // Icon unter der Maus beim letzten Bild (für den "Hüpfer")
    weg_ab: Option<Instant>,              // ... seit wann die Maus nicht mehr am Dock ist
    am_rand_seit: Option<Instant>,        // ... seit wann die Maus am Rand-Streifen wartet
    pfeile_an: bool,                      // Pfeiltasten gerade abgefangen (Maus auf laufender App)
    nummern: Option<String>,              // "App per Nummer" ist offen → Nummern über den Icons (Text = bisher getippt)
    vorschau_sofort: bool,                // Fenster-Wahl läuft → Vorschau gleich zeigen
    vorschau_pause: Option<usize>, // nach einer Fenster-Wahl: Vorschau dieser App erst wieder, wenn die Maus weg war
    hover_seit: Option<(usize, Instant)>, // seit wann die Maus auf welchem Icon ruht
    geaendert_um: Instant,         // wann zuletzt Einstellungen kamen (zum Abwarten beim Regler-Ziehen)
    bg: Rechteck,                  // Dock-Hintergrund vom letzten Bild (Dock-Koordinaten)
    bg_schirm: Rechteck,           // derselbe in Bildschirm-Koordinaten (für die anderen Docks)
    fenster_pos: (i32, i32),
    puffer: Option<Bild>, // hier malen wir rein (wird wiederverwendet)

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

    /// App Nummer `i` hüpfen lassen und das Dock aufwecken
    fn huepfen(&mut self, i: Option<usize>) {
        if let Some(app) = i.and_then(|i| self.apps.get_mut(i)) {
            app.huepfen = Some(Instant::now());
        }
        self.wecken();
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
    hdr_automatik: crate::hdr::Automatik, // HDR automatisch für bestimmte Programme
    vollbild: Option<String>,             // auf welchem Bildschirm läuft gerade eine Vollbild-App?
    docks: Vec<Dock>,
    namen: Vec<(u32, String)>, // Dock-Namen (nur zum Speichern)
    alle_sichtbar: bool,
    papierkorb_voll: Option<bool>, // zuletzt gesehen (None = noch nie nachgesehen / kein Papierkorb im Dock)
}

thread_local! {
    static ZUSTAND: RefCell<Option<Zustand>> = const { RefCell::new(None) };
    static STEUER: Cell<HWND> = const { Cell::new(null_mut()) };
    static SHELLHOOK: Cell<u32> = const { Cell::new(0) }; // Nachrichten-Nummer der Shell-Meldungen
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

pub(crate) fn farbe(f: [u8; 4]) -> Farbe {
    Farbe { r: f[0], g: f[1], b: f[2], a: f[3] }
}

/// Farben, die sich nach dem Look des Docks richten (für Punkt und Namensschild)
pub struct Stil {
    pub akzent: Farbe,   // Punkt + Rand des Namensschilds
    pub kontrast: Farbe, // feiner Rand um den Punkt, damit man ihn auf jedem Icon sieht
    pub schild: Farbe,   // Hintergrund des Namensschilds
    pub schrift: Farbe,  // Schrift auf dem Namensschild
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
        let akzent = if bunt {
            Farbe { a: 255, ..farbe(rand) }
        } else if hell {
            dunkel
        } else {
            weiss
        };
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
        let steuer = CreateWindowExW(
            0,
            steuer_name.as_ptr(),
            w!("Quiver"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            programm,
            null(),
        );
        if steuer.is_null() {
            return Err("Steuerfenster konnte nicht erstellt werden".into());
        }
        // Darf vom Einstellungsfenster Nachrichten bekommen, auch wenn Quiver als Admin läuft
        ChangeWindowMessageFilterEx(steuer, WM_CONFIG_NEU, MSGFLT_ALLOW, null_mut());

        ZUSTAND.with(|z| {
            *z.borrow_mut() = Some(Zustand {
                allgemein: Allgemein::default(),
                hdr_automatik: Default::default(),
                vollbild: None,
                docks: Vec::new(),
                namen: Vec::new(),
                alle_sichtbar: true,
                papierkorb_voll: None,
            });
        });

        STEUER.with(|s| s.set(steuer));
        // Windows meldet uns, wenn ein Taskleisten-Knopf blinkt (App will Aufmerksamkeit)
        if RegisterShellHookWindow(steuer) != 0 {
            SHELLHOOK.with(|s| s.set(RegisterWindowMessageW(w!("SHELLHOOK"))));
        }
        tipp::klasse_anmelden();
        crate::player::klasse_anmelden();
        crate::lautstaerke::klasse_anmelden();
        crate::fensterbild::klasse_anmelden();
        dunkle_menues();

        config_neu_laden(true);
        papierkorb::beobachten(steuer);
        tray::hinzufuegen(steuer);
        appbar(steuer, true);

        // Windows soll uns Bescheid sagen, wenn irgendwo Fenster auftauchen/verschwinden
        // (für die "läuft"-Punkte). Kostet nichts, solange nichts passiert.
        let flags = 0x0002; // WINEVENT_OUTOFCONTEXT (0) + WINEVENT_SKIPOWNPROCESS (2)
        let _: HWINEVENTHOOK = SetWinEventHook(0x8000, 0x8003, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        let _: HWINEVENTHOOK = SetWinEventHook(0x8017, 0x8018, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        let _: HWINEVENTHOOK = SetWinEventHook(0x0003, 0x0003, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        // Fenster minimiert / wiederhergestellt (für "Minimierte Apps abdunkeln")
        let _: HWINEVENTHOOK = SetWinEventHook(0x0016, 0x0017, null_mut(), Some(fenster_ereignis_global), 0, 0, flags);
        laufend_aktualisieren(&mut None);

        // Update-Prüfung: bei jedem Start — kurz danach, damit der Start selbst schnell bleibt
        SetTimer(steuer, TIMER_UPDATE, 5_000, None);
        // Icons kommen beim Start aus dem Zwischenspeicher. Nach 30 s werden alte aufgefrischt.
        SetTimer(steuer, TIMER_ICONS, 30_000, None);
        geloescht::nachsehen();
    }
    Ok(())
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
    // Beim Start: notfalls die Beispiel-Docks. Später (Nachricht vom Einstellungsfenster):
    // Lässt sich die Datei nicht lesen, lieber alles lassen, wie es ist.
    let mut config = if erster_start {
        config::lade()
    } else {
        match config::lade_vorhanden() {
            Some(c) => c,
            None => return,
        }
    };
    // Pfade, die es nach einem App-Update nicht mehr gibt, gleich reparieren
    let mut repariert = false;
    for app in config.docks.iter_mut().flat_map(|d| d.apps.iter_mut()) {
        // Von Verknüpfungen eine Sicherheitskopie halten (falls jemand das Original löscht)
        verknuepfung_sichern(&app.pfad);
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
    // Kopien von Apps wegräumen, die nicht mehr im Dock sind (z. B. in den Einstellungen entfernt)
    kopien_aufraeumen(config.docks.iter().flat_map(|d| d.apps.iter()).map(|a| a.pfad.as_str()));

    mit_zustand(|z| {
        let mut alte_docks = std::mem::take(&mut z.docks);
        z.namen = config.docks.iter().map(|d| (d.id, d.name.clone())).collect();
        z.allgemein = config.allgemein.clone();
        if !z.allgemein.vollbild_ausblenden {
            z.vollbild = None;
        }
        crate::kuerzel::anwenden(STEUER.with(|s| s.get()), &z.allgemein);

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
                        einfahren: Feder::neu(0.0),
                        hover_zuletzt: None,
                        weg_ab: None,
                        am_rand_seit: None,
                        pfeile_an: false,
                        nummern: None,
                        vorschau_sofort: false,
                        vorschau_pause: None,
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
                        // remove statt swap_remove: Reihenfolge bleibt → gleiche Einträge (mehrere
                        // Trennlinien!) bekommen jeweils ihren eigenen alten Platz statt einen fremden
                        let mut app = alte_apps.remove(i);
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
            dock.aktiv = dc.aktiv;

            dock.neu_ordnen = true;
            dock.wecken();
            z.docks.push(dock);
        }

        sichtbarkeit_anwenden(z, true);
        // Player an sein Dock hängen (oder aus) — nur Docks, die es noch gibt
        let player = z.allgemein.player.clone().filter(|p| z.docks.iter().any(|d| d.id == p.dock));
        crate::player::einrichten(player);
        let laut = z.allgemein.lautstaerke.clone().filter(|p| z.docks.iter().any(|d| d.id == p.dock));
        crate::lautstaerke::einrichten(laut, z.allgemein.animationen.namensschild);

        // Laufende Apps gleich neu prüfen (neue Icons sollen ihren Punkt bekommen)
        bald_pruefen();
        papierkorb::bald_pruefen();

        // Gelöschte Docks: Fenster schließen
        for mut dock in alte_docks {
            dock.puffer = None;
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

/// Ein Fenster blinkt in der Taskleiste → die passende App im Dock hüpft (zweimal, höchstens alle 30 s)
fn aufmerksamkeit(fenster: HWND) {
    // Die Fenster nur einmal durchgehen, nicht für jede App neu
    let programme = laufend::laufende_programme();
    mit_zustand(|z| {
        for dock in z.docks.iter_mut().filter(|d| d.e.aufmerksam) {
            let mut geweckt = false;
            for app in dock.apps.iter_mut() {
                let frisch = app.aufmerksam_seit.is_some_and(|t| t.elapsed().as_secs() < 30);
                if !frisch && !app.eintrag.ist_trenner() && laufend::fenster_gehoert_zu(&app.ziel, fenster, &programme)
                {
                    app.huepfen = Some(Instant::now());
                    app.nochmal = 1;
                    app.aufmerksam_seit = Some(Instant::now());
                    geweckt = true;
                }
            }
            if geweckt {
                dock.wecken();
            }
        }
    });
}

/// Automatisch-HDR: Programm gestartet → HDR an, beendet → wieder aus
fn hdr_automatik(prozesse: &mut Option<Vec<String>>) {
    let geschaltet = mit_zustand(|z| {
        if z.allgemein.hdr_programme.is_empty() && z.hdr_automatik.leer() {
            return false;
        }
        let prozesse = prozesse.get_or_insert_with(laufend::laufende_prozesse);
        let vorher = z.hdr_automatik.leer();
        z.hdr_automatik.pruefen(&z.allgemein.hdr_programme, |pfad| {
            let pfad = pfad.to_lowercase();
            prozesse.iter().any(|p| laufend::exe_passt(&pfad, p))
        });
        vorher != z.hdr_automatik.leer()
    });
    if geschaltet == Some(true) {
        hdr_icons_neu();
        unsafe { SetTimer(STEUER.with(|s| s.get()), TIMER_HDR, 1500, None) };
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
/// `prozesse`: wird nur gefüllt, wenn nötig — und dann auch von `hdr_automatik` benutzt
fn laufend_aktualisieren(prozesse: &mut Option<Vec<String>>) {
    let programme = laufend::laufende_programme();
    mit_zustand(|z| {
        for dock in z.docks.iter_mut() {
            let mut geaendert = false;
            for app in dock.apps.iter_mut() {
                let (anzahl, minimiert) = laufend::fenster_stand(&app.ziel, &programme);
                let fenster = anzahl.min(3) as u8;
                // Kein Fenster → läuft sie im Infobereich? (geht nur bei einer EXE)
                let laeuft = fenster > 0
                    || matches!(app.ziel, Ziel::Exe(_))
                        && laufend::im_hintergrund(&app.ziel, prozesse.get_or_insert_with(laufend::laufende_prozesse));
                if fenster != app.fenster || laeuft != app.laeuft || minimiert != app.minimiert {
                    app.fenster = fenster;
                    app.laeuft = laeuft;
                    app.minimiert = minimiert;
                    geaendert = true;
                }
            }
            if geaendert {
                dock.wecken();
            }
        }
        // Bei der Gelegenheit: Vollbild auf einem anderen Bildschirm? (Die Windows-Meldung dafür
        // kommt nicht für jeden Bildschirm zuverlässig.)
        vollbild_pruefen(z);
    });
}

/// Das Dock erscheint (Start, Einblenden): je nach Einstellung ploppen die Icons nacheinander
/// auf, gleitet das Dock herein ... (siehe effekte.rs, "Dock erscheint")
fn aufploppen(dock: &mut Dock, e: &effekte::Effekt) {
    let n = dock.apps.len();
    for (i, app) in dock.apps.iter_mut().enumerate() {
        // Standard: kurz nacheinander — aber insgesamt höchstens ~0,4 s Verzögerung
        if let Some(start) = effekte::einblenden_start(e, i, n) {
            app.da = Feder::neu(start);
        }
    }
    if effekte::einblenden_gleiten(e) {
        dock.einfahren = Feder::neu(1.0);
    }
    if effekte::einblenden_sofort(e) {
        dock.sicht = Feder::neu(1.0);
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
        let vorlage = if app.geloescht {
            Some(icons::zerfallen(&icons::lade_fuer(&app.eintrag).unwrap_or_else(icons::platzhalter)))
        } else {
            icons::lade_fuer(&app.eintrag).or_else(|| app.gross.take())
        };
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

/// Wie weit das Dock nach innen rücken soll, damit Player/Lautstärke zwischen Dock und Rand passen
fn karten_platz(dock: u32) -> f32 {
    crate::player::rand_platz(dock) + crate::lautstaerke::rand_platz(dock)
}

/// Umfeld für Dock Nummer `i` (welche anderen Docks sind wo? → wie viel Platz bleibt?)
fn umfeld_fuer(z: &Zustand, i: usize) -> lage::Umfeld {
    let alle: Vec<lage::Nachbar> = z
        .docks
        .iter()
        .enumerate()
        .filter(|(j, d)| d.aktiv && *j != i)
        .map(|(_, d)| lage::Nachbar {
            kante: d.kante,
            bildschirm: &d.bildschirm,
            e: &d.e,
            position: d.position,
            anzahl_apps: d.apps.iter().filter(|a| !a.wird_entfernt).count(),
        })
        .collect();
    let d = &z.docks[i];
    let anzahl = d.apps.iter().filter(|a| !a.wird_entfernt).count();
    lage::umfeld(d.kante, &d.bildschirm, &d.e, d.position, anzahl, &alle)
}

/// Speichert alle Docks in die Config
fn speichern(z: &Zustand) {
    // Neue Verknüpfungen (gerade reingezogen) gleich sichern — das Original könnte gleich gelöscht werden
    for app in z.docks.iter().flat_map(|d| d.apps.iter()) {
        verknuepfung_sichern(&app.eintrag.pfad);
    }
    // ... und die Kopien entfernter Apps wegräumen (gerade rausgezogene zählen nicht mehr)
    let pfade =
        z.docks.iter().flat_map(|d| d.apps.iter().filter(|a| !a.wird_entfernt)).map(|a| a.eintrag.pfad.as_str());
    kopien_aufraeumen(pfade);
    let name = |id: u32| z.namen.iter().find(|(i, _)| *i == id).map_or_else(|| "Dock".to_string(), |(_, n)| n.clone());
    config::speichere(&Config {
        allgemein: z.allgemein.clone(),
        docks: z.docks.iter().map(|d| d.config(name(d.id))).collect(),
    });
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
    fenster_starten(&["--einstellungen"]);
}

/// Eins unserer Fenster öffnen (jedes ist ein eigener Prozess von quiver.exe)
pub fn fenster_starten(argumente: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        if let Err(fehler) = std::process::Command::new(exe).args(argumente).spawn() {
            eprintln!("Fenster konnte nicht geöffnet werden: {fehler}");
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
        let an = z.allgemein.animationen;
        let flaechen: Vec<(usize, Rechteck)> =
            z.docks.iter().enumerate().filter(|(_, d)| d.aktiv && d.zeigen).map(|(i, d)| (i, d.bg_schirm)).collect();
        for i in 0..z.docks.len() {
            if z.docks[i].laeuft {
                // Umfeld nur für Docks berechnen, die gerade wirklich ein Bild brauchen
                let umfeld = umfeld_fuer(z, i);
                let andere: Vec<(usize, Rechteck)> = flaechen.iter().filter(|(k, _)| *k != i).copied().collect();
                bild_malen(&mut z.docks[i], &andere, &umfeld, &an);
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
