// player.rs — Der Musik-Player: eine eigene Karte, die an einem Dock hängt.
//
// Zeigt, was Windows gerade abspielt (siehe medien.rs): Cover, Titel, Künstler, Fortschritt,
// Zurück / Pause / Weiter. Die Karte übernimmt Hintergrund, Rand und Rundung vom Dock und färbt
// sich leicht nach dem Cover ein (das Cover wird dafür auf 4×4 Pixel eingedampft und weich über
// die Karte gezogen). Gemalt wird wie beim Dock: Pixel für Pixel in einen Puffer.
//
// Nur ein Player gleichzeitig. Das Dock meldet bei jedem Bild, wo es gerade ist (`dock_lage`);
// der Player hängt sich daneben und blendet mit dem Dock ein und aus.

use crate::anim::{self, Feder};
use crate::config::{self, Einstellungen, Kante};
use crate::icons::Icon;
use crate::medien::{self, Befehl, Stand};
pub use crate::render::abstand_rund; // auch für lautstaerke.rs
use crate::render::{self, pixel as pack, Bild, Rechteck, WM_MOUSELEAVE};
use crate::schrift::{self, TextMaske};
use crate::sprache::tr;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::Instant;
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TIMER: usize = 1;
const WM_MEDIEN: u32 = WM_APP + 21; // medien.rs: es gibt einen neuen Stand
const PAUSE_BLEIBT: f32 = 10.0; // "Nur beim Abspielen": so lange bleibt er nach Pause noch da

/// Was das Dock dem Player (und der Lautstärke) bei jedem Bild mitteilt
#[derive(Clone)]
pub struct Lage {
    pub dock: u32,
    pub fenster: HWND,  // Dock-Fenster (wird Besitzer des Players → liegt immer direkt drüber)
    pub rect: Rechteck, // Dock-Hintergrund in Bildschirm-Koordinaten
    pub kante: Kante,
    pub s: f32,
    pub deck: f32,  // wie sichtbar das Dock gerade ist (Ein-/Ausblenden, weggefahren)
    pub oben: bool, // Dock "immer oben"?
    pub bereich: RECT,
    pub e: Einstellungen,
}

#[derive(Clone, Copy, PartialEq)]
enum Teil {
    Zurueck,
    Play,
    Weiter,
    Leiste,
}

/// Unsichtbares, rahmenloses Fenster für eine Karte
pub fn karten_fenster(klasse: *const u16) -> HWND {
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            klasse,
            klasse,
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
    }
}

/// Wo sitzt eine Karte der Größe `(b, h)` auf der `seite` des Docks `d`?
pub fn neben(kante: Kante, seite: Kante, d: Rechteck, (b, h): (f32, f32), abstand: f32) -> (f32, f32) {
    let rand_unten = kante == Kante::Unten;
    let rand_rechts = kante == Kante::Rechts;
    match (kante.waagrecht(), seite) {
        (true, Kante::Links) => (d.x - abstand - b, if rand_unten { d.y + d.h - h } else { d.y }),
        (true, Kante::Rechts) => (d.x + d.b + abstand, if rand_unten { d.y + d.h - h } else { d.y }),
        (true, Kante::Oben) => (d.x + d.b / 2.0 - b / 2.0, d.y - abstand - h),
        (true, Kante::Unten) => (d.x + d.b / 2.0 - b / 2.0, d.y + d.h + abstand),
        (false, Kante::Oben) => (if rand_rechts { d.x + d.b - b } else { d.x }, d.y - abstand - h),
        (false, Kante::Unten) => (if rand_rechts { d.x + d.b - b } else { d.x }, d.y + d.h + abstand),
        (false, Kante::Links) => (d.x - abstand - b, d.y + d.h / 2.0 - h / 2.0),
        (false, Kante::Rechts) => (d.x + d.b + abstand, d.y + d.h / 2.0 - h / 2.0),
    }
}

/// Beim Erscheinen ein Stück vom Dock her gleiten — und immer im Bildschirm bleiben
pub fn hereingleiten(
    (mut x, mut y): (f32, f32),
    seite: Kante,
    sicht: f32,
    (b, h): (f32, f32),
    r: &RECT,
    s: f32,
) -> (f32, f32) {
    let weg = (1.0 - sicht) * 14.0 * s;
    match seite {
        Kante::Links => x += weg,
        Kante::Rechts => x -= weg,
        Kante::Oben => y += weg,
        Kante::Unten => y -= weg,
    }
    (
        x.clamp(r.left as f32 + 4.0, (r.right as f32 - b - 4.0).max(r.left as f32 + 4.0)),
        y.clamp(r.top as f32 + 4.0, (r.bottom as f32 - h - 4.0).max(r.top as f32 + 4.0)),
    )
}

/// Karten-Fenster an seine Stelle setzen: über dem Dock, mit dieser Deckkraft (0..1)
pub fn hinstellen(
    fenster: HWND,
    besitzer: &mut HWND,
    oben: &mut bool,
    lage: &Lage,
    bild: &Bild,
    (x, y): (f32, f32),
    deck: f32,
) {
    unsafe {
        // Besitzer = Dock: liegt dann immer direkt über ihm (auch "Nur Desktop")
        if *besitzer != lage.fenster {
            *besitzer = lage.fenster;
            SetWindowLongPtrW(fenster, GWLP_HWNDPARENT, lage.fenster as isize);
        }
        if IsWindowVisible(fenster) == 0 || *oben != lage.oben {
            *oben = lage.oben;
            let ebene = if lage.oben { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(fenster, ebene, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let bildschirm = GetDC(null_mut());
        let position = POINT { x: x.round() as i32, y: y.round() as i32 };
        let groesse = SIZE { cx: bild.breite, cy: bild.hoehe };
        let quelle = POINT { x: 0, y: 0 };
        let mischung = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (deck * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(fenster, bildschirm, &position, &groesse, bild.dc(), &quelle, 0, &mischung, ULW_ALPHA);
        ReleaseDC(null_mut(), bildschirm);
        if IsWindowVisible(fenster) == 0 {
            ShowWindow(fenster, SW_SHOWNOACTIVATE);
        }
    }
}

/// Wo was auf der Karte sitzt (Pixel)
struct Aufbau {
    b: f32,
    h: f32,
    cover: Rechteck,
    text_x: f32,
    text_b: f32,
    titel_y: f32,
    titel_px: f32,
    kuenstler_y: f32,
    kuenstler_px: f32,
    zeit_px: f32,
    zeit_y: f32,
    leiste: Rechteck,              // Mittellinie der Leiste (h = Dicke im Ruhezustand)
    knoepfe: [(f32, f32, f32); 3], // Mitte x, Mitte y, Durchmesser — Zurück, Play, Weiter
}

struct Player {
    fenster: HWND,
    cfg: Option<config::Player>,
    lage: Option<Lage>,
    besitzer: HWND,
    oben: bool,
    stand: Option<Stand>,
    pause_seit: Option<Instant>,
    sicht: Feder,
    bild: Option<Bild>,
    puffer: Vec<u32>,         // fertiges Bild
    grund: Vec<u32>,          // Karte ohne Inhalt (ändert sich nur mit Farben/Größe)
    grund_kennung: [u32; 10], // wofür `grund` gemalt wurde

    // Farben (0–255, fließen weich zur neuen Farbe)
    flaeche: [[f32; 3]; 16], // 4×4 Cover-Farben
    flaeche_ziel: [[f32; 3]; 16],
    akzent: [f32; 3],
    akzent_ziel: [f32; 3],
    mit_cover: Feder, // 0 = Karte in Dock-Farben, 1 = vom Cover eingefärbt

    cover: Option<(Arc<Icon>, Icon)>, // Original + passend verkleinert
    cover_alt: Option<Icon>,
    wechsel: Feder, // 0 → 1: altes Cover blendet ins neue über

    texte: Vec<(String, u32, TextMaske)>, // Zwischenspeicher: Text, Größe×10 → Maske

    // Maus
    drin: bool,
    maus: (f32, f32),
    hover: Option<Teil>,
    gedrueckt: Option<Teil>,
    ziehen: Option<f32>, // Leiste wird gezogen: Anteil 0..1
    knopf: [Feder; 3],   // Hover der Knöpfe 0..1
    druck: [Feder; 3],   // Eindrücken 0..1
    leiste_hover: Feder,
    pp: Feder,     // 0 = Play-Symbol, 1 = Pause-Symbol
    belebt: Feder, // 0..1 sanft: spielt gerade (Glanz, Perlen, Herzschlag)
    zeit: f32,     // läuft beim Spielen (Schimmer, Ringe, Pulse …)
    dt: f32,
    saeulen: Vec<Feder>,                           // Spektrum: eine Feder pro Balken
    perlen: Vec<Feder>,                            // Perlen: eine Feder pro Punkt
    federn_laufen: bool,                           // Spektrum/Perlen: beim letzten Malen noch in Bewegung
    zeit_texte: Option<((u64, u64), [String; 3])>, // Sekunde → Position, Dauer, "Position / Dauer"
    nachsehen: u8,                                 // Start: Dock-Fenster noch unsichtbar → ein paar Mal nachsehen
    spiel_wechsel: Instant,                        // wann zuletzt Play/Pause (Spektrum wächst gestaffelt)
    lief: bool,
    blitz: Feder,                       // Herzschlag: Griff blitzt kurz auf
    platz: f32,                         // Platz, den der Player zwischen Dock und Rand braucht
    pos: (f32, f32),                    // wo das Fenster gerade ist
    seite_alt: Option<(Kante, Kante)>,  // (Dock-Kante, Player-Seite) beim letzten Bild
    flug: Option<Flug>,                 // Umzug auf eine andere Seite
    welle: Feder,                       // Wellenhöhe 0..1 (federt beim Play hoch, glättet sich bei Pause/Ziehen)
    phase: f32,                         // läuft durch → die Welle wandert
    gesprungen: Option<(Instant, f64)>, // eben gesprungen: Ziel (alte Meldungen von Windows ignorieren)
    lauftext_seit: Instant,

    letztes: Instant,
    takt_ms: u32,
    fluessig: bool, // gerade im Bildschirmtakt (statt Timer)
}

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
    /// (Dock, Platz): so weit soll das Dock vom Rand wegrücken, weil der Player außen sitzt
    static PLATZ: std::cell::Cell<(u32, f32)> = const { std::cell::Cell::new((0, 0.0)) };
    /// Wo die Player-Karte gerade auf dem Bildschirm ist (Dock, Rechteck) — andere Docks dürfen da nicht hin
    static KARTE: std::cell::Cell<Option<(u32, Rechteck)>> = const { std::cell::Cell::new(None) };
    /// (Dock, Seite, belegter Platz samt Lücke) — die Lautstärke reiht sich dahinter ein
    static AUSSEN: std::cell::Cell<Option<(u32, Kante, f32)>> = const { std::cell::Cell::new(None) };
}

/// Für die Lautstärke: Sitzt der Player auf derselben Seite, das Dock-Rechteck um ihn verlängern
pub fn weiter_aussen(dock: u32, seite: Kante, d: Rechteck) -> Rechteck {
    let Some((_, _, p)) = AUSSEN.with(|a| a.get()).filter(|a| a.0 == dock && a.1 == seite) else { return d };
    match seite {
        Kante::Links => Rechteck { x: d.x - p, b: d.b + p, ..d },
        Kante::Rechts => Rechteck { b: d.b + p, ..d },
        Kante::Oben => Rechteck { y: d.y - p, h: d.h + p, ..d },
        Kante::Unten => Rechteck { h: d.h + p, ..d },
    }
}

fn aussen_setzen(neu: Option<(u32, Kante, f32)>) {
    if AUSSEN.with(|a| a.replace(neu)) != neu {
        crate::lautstaerke::wecken(); // sitzt dahinter → rückt mit
    }
}

/// Wo der Player gerade sichtbar ist (an welchem Dock, wo auf dem Bildschirm)
pub fn karten_lage() -> Option<(u32, Rechteck)> {
    KARTE.with(|k| k.get())
}

/// Für main.rs: braucht der Player gerade flüssige Bilder? Dann malt er im selben Takt wie der
/// Bildschirm (DwmFlush), nicht per Windows-Timer — die werden bei Hintergrund-Programmen
/// zusammengelegt und ruckeln dann sichtbar.
pub fn braucht_bild() -> bool {
    mit(|p| p.fluessig).unwrap_or(false)
}

/// Für main.rs: ein Bild
pub fn bild() {
    mit(|p| {
        if p.fluessig {
            p.takt();
        }
    });
}

/// Wie weit das Dock nach innen rücken soll, damit der Player zwischen Dock und Rand passt
pub fn rand_platz(dock: u32) -> f32 {
    let (d, platz) = PLATZ.with(|p| p.get());
    if d == dock {
        platz
    } else {
        0.0
    }
}

fn mit<T>(f: impl FnOnce(&mut Player) -> T) -> Option<T> {
    PLAYER.with(|p| p.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn klasse_anmelden() {
    render::klasse_anmelden(w!("QuiverPlayer"), Some(fenster_proc));
}

/// Nach dem (Neu-)Laden der Config: Player an, aus oder an ein anderes Dock
pub fn einrichten(cfg: Option<config::Player>) {
    let neu = PLAYER.with(|p| p.borrow().is_none());
    if neu && cfg.is_some() {
        let fenster = karten_fenster(w!("QuiverPlayer"));
        if fenster.is_null() {
            return;
        }
        PLAYER.with(|p| *p.borrow_mut() = Some(Player::neu(fenster)));
    }
    mit(|p| {
        let an = cfg.is_some();
        if p.cfg.as_ref().map(|c| c.dock) != cfg.as_ref().map(|c| c.dock) {
            p.lage = None; // anderes Dock → auf dessen Meldung warten
                           // Vom alten Dock lösen: Wird es gelöscht, nähme Windows unser Fenster sonst mit
            p.besitzer = null_mut();
            unsafe {
                SetWindowLongPtrW(p.fenster, GWLP_HWNDPARENT, 0);
            }
            // Das alte Dock darf wieder an den Rand
            p.platz = 0.0;
            PLATZ.set((0, 0.0));
        }
        p.cfg = cfg;
        medien::senden(Befehl::An(an), p.fenster as isize, WM_MEDIEN);
        p.wecken();
    });
}

/// Hängt der Player an diesem Dock?
pub fn gehoert(dock: u32) -> bool {
    mit(|p| p.cfg.as_ref().is_some_and(|c| c.dock == dock)).unwrap_or(false)
}

/// Farben des Covers, falls gerade eins da ist: Fläche (4×4), Akzent, Stärke 0..1.
/// (Die Lautstärke-Karte färbt sich damit passend ein.)
pub fn cover_farben() -> Option<([[f32; 3]; 16], [f32; 3], f32)> {
    mit(|p| (p.cfg.is_some() && p.mit_cover.wert > 0.0).then_some((p.flaeche, p.akzent, p.mit_cover.wert))).flatten()
}

/// Das Dock hat sich versteckt oder gezeigt → Player neu hinstellen
pub fn nachruecken() {
    mit(|p| p.wecken());
}

/// Ist die Maus gerade auf dem Player dieses Docks? (dann fährt ein Auto-Ausblenden-Dock nicht weg)
pub fn maus_drauf(dock: u32) -> bool {
    mit(|p| p.drin && p.lage.as_ref().is_some_and(|l| l.dock == dock)).unwrap_or(false)
}

/// Das Dock meldet, wo es gerade ist
pub fn dock_lage(lage: Lage) {
    mit(|p| {
        if p.cfg.as_ref().is_some_and(|c| c.dock == lage.dock) {
            // Fenster weg? (Explorer-Neustart nimmt Docks auf dem Desktop samt Player mit) → neues
            if unsafe { IsWindow(p.fenster) } == 0 {
                p.fenster = karten_fenster(w!("QuiverPlayer"));
                p.besitzer = null_mut();
                p.takt_ms = 0;
                p.befehl(Befehl::An(true));
            }
            // Ändert sich am Bild selbst etwas? Lage und Deckkraft allein brauchen kein neues Malen
            let dicke = |l: &Lage| if l.kante.waagrecht() { l.rect.h } else { l.rect.b };
            let gleiches_bild = p
                .lage
                .as_ref()
                .is_some_and(|a| a.s == lage.s && a.kante == lage.kante && dicke(a) == dicke(&lage) && a.e == lage.e);
            p.lage = Some(lage);
            // Nur verschieben (das Bild malt der eigene Takt) — sonst würde bei jedem Dock-Bild
            // doppelt gemalt und beides zusammen ruckelt
            let fliegt = p.bild.is_some() && p.sicht.wert > 0.0 && p.zeigen();
            let ruhig = gleiches_bild && p.bild.is_some() && p.sicht.wert >= 1.0 && p.soll_zeigen();
            if fliegt || !ruhig {
                p.wecken();
            }
        }
    });
}

unsafe extern "system" fn fenster_proc(fenster: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = (l & 0xFFFF) as i16 as f32;
    let y = ((l >> 16) & 0xFFFF) as i16 as f32;
    let erledigt = match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_TIMER if w == TIMER => mit(|p| {
            if !p.fluessig {
                p.takt();
            }
        })
        .is_some(),
        WM_MEDIEN => mit(|p| p.neuer_stand()).is_some(),
        WM_MOUSEMOVE => mit(|p| {
            if !p.drin {
                p.drin = true;
                p.lauftext_seit = Instant::now();
                render::maus_verlassen_melden(fenster);
            }
            p.maus = (x, y);
            p.maus_bewegt();
        })
        .is_some(),
        WM_MOUSELEAVE => mit(|p| {
            p.drin = false;
            if p.ziehen.is_none() {
                p.hover = None;
            }
            p.wecken();
        })
        .is_some(),
        // Ziehen abgebrochen (z. B. UAC-Fenster) → nicht hängen bleiben
        WM_CAPTURECHANGED => mit(|p| {
            if p.ziehen.is_some() || p.gedrueckt.is_some() {
                p.ziehen = None;
                p.gedrueckt = None;
                if !p.drin {
                    p.hover = None;
                }
                p.wecken();
            }
        })
        .is_some(),
        WM_SETCURSOR => {
            if mit(|p| p.hover.is_some()).unwrap_or(false) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            false
        }
        WM_LBUTTONDOWN => {
            let fangen = mit(|p| {
                p.maus = (x, y);
                p.maus_bewegt();
                p.gedrueckt = p.hover;
                if p.hover == Some(Teil::Leiste) {
                    p.ziehen = Some(p.leisten_anteil());
                }
                p.wecken();
                p.gedrueckt.is_some()
            });
            if fangen == Some(true) {
                SetCapture(fenster);
            }
            true
        }
        WM_LBUTTONUP => {
            mit(|p| {
                p.maus = (x, y);
                p.loslassen();
            });
            ReleaseCapture();
            true
        }
        _ => false,
    };
    if erledigt && msg != WM_SETCURSOR {
        return 0;
    }
    DefWindowProcW(fenster, msg, w, l)
}

impl Player {
    fn neu(fenster: HWND) -> Player {
        Player {
            fenster,
            cfg: None,
            lage: None,
            besitzer: null_mut(),
            oben: false,
            stand: None,
            pause_seit: None,
            sicht: Feder::neu(0.0),
            bild: None,
            puffer: Vec::new(),
            grund: Vec::new(),
            grund_kennung: [0; 10],
            flaeche: [[0.0; 3]; 16],
            flaeche_ziel: [[0.0; 3]; 16],
            akzent: [255.0; 3],
            akzent_ziel: [255.0; 3],
            mit_cover: Feder::neu(0.0),
            cover: None,
            cover_alt: None,
            wechsel: Feder::neu(1.0),
            texte: Vec::new(),
            drin: false,
            maus: (0.0, 0.0),
            hover: None,
            gedrueckt: None,
            ziehen: None,
            knopf: [Feder::neu(0.0); 3],
            druck: [Feder::neu(0.0); 3],
            leiste_hover: Feder::neu(0.0),
            pp: Feder::neu(0.0),
            welle: Feder::neu(0.0),
            belebt: Feder::neu(0.0),
            zeit: 0.0,
            dt: 0.0,
            saeulen: Vec::new(),
            perlen: Vec::new(),
            federn_laufen: false,
            zeit_texte: None,
            nachsehen: 0,
            spiel_wechsel: Instant::now(),
            lief: false,
            blitz: Feder::neu(0.0),
            platz: 0.0,
            pos: (0.0, 0.0),
            seite_alt: None,
            flug: None,
            phase: 0.0,
            gesprungen: None,
            lauftext_seit: Instant::now(),
            letztes: Instant::now(),
            takt_ms: 0,
            fluessig: false,
        }
    }

    /// Gleich das nächste Bild malen
    fn wecken(&mut self) {
        self.takt_setzen(16);
    }

    fn takt_setzen(&mut self, ms: u32) {
        // Flüssige Animation: im Bildschirmtakt der Hauptschleife (siehe braucht_bild)
        self.fluessig = ms == 16;
        let ms = if self.fluessig { 500 } else { ms }; // Timer nur als Wecker im Hintergrund
        if self.takt_ms != ms || ms == 0 {
            self.takt_ms = ms;
            unsafe {
                if ms == 0 {
                    KillTimer(self.fenster, TIMER); // Ruhe: erst ein Ereignis weckt uns wieder
                } else {
                    SetTimer(self.fenster, TIMER, ms, None);
                }
            }
        }
    }

    // ── Medien ─────────────────────────────────────────────

    fn neuer_stand(&mut self) {
        let neu = medien::STAND.lock().map(|s| s.clone()).unwrap_or_default();
        let lief = self.stand.as_ref().is_some_and(|s| s.spielt);
        let laeuft = neu.as_ref().is_some_and(|s| s.spielt);
        if lief && !laeuft {
            self.pause_seit = Some(Instant::now());
        }
        if laeuft {
            self.pause_seit = None;
        }
        // Neues Cover → Farben neu ausrechnen, altes Cover blendet über
        let cover_neu = neu.as_ref().and_then(|s| s.cover.clone());
        let gleich = match (&cover_neu, &self.cover) {
            (Some(a), Some((b, _))) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !gleich {
            self.cover_alt = self.cover.take().map(|(_, klein)| klein);
            self.wechsel = Feder::neu(0.0);
            if let Some(c) = cover_neu {
                let (flaeche, akzent) = farben_aus(&c);
                self.flaeche_ziel = flaeche;
                self.akzent_ziel = akzent;
                self.cover = Some((c, Icon { breite: 0, hoehe: 0, pixel: Vec::new() }));
            }
        }
        // Ohne Text-Änderung bleiben die Masken; sonst alte wegwerfen (Speicher)
        if self.stand.as_ref().map(|s| (&s.titel, &s.kuenstler)) != neu.as_ref().map(|s| (&s.titel, &s.kuenstler)) {
            self.texte.clear();
            self.lauftext_seit = Instant::now();
        }
        self.stand = neu;
        // Direkt nach dem Springen meldet Windows oft noch kurz die alte Stelle → Sprung zurück vermeiden
        if let (Some((t, ziel)), Some(s)) = (self.gesprungen, self.stand.as_mut()) {
            if t.elapsed().as_secs_f32() < 1.5 && (s.position_jetzt() - ziel).abs() > 2.0 {
                s.position = ziel + t.elapsed().as_secs_f64() * s.spielt as u8 as f64;
                s.aktualisiert = medien::jetzt_windows();
            } else {
                self.gesprungen = None;
            }
        }
        self.wecken();
    }

    fn befehl(&self, b: Befehl) {
        medien::senden(b, self.fenster as isize, WM_MEDIEN);
    }

    // ── Maus ───────────────────────────────────────────────

    fn maus_bewegt(&mut self) {
        let alt = self.hover;
        self.hover = self.teil_bei(self.maus);
        if self.ziehen.is_some() {
            self.ziehen = Some(self.leisten_anteil());
        }
        if alt != self.hover || self.ziehen.is_some() {
            self.wecken();
        }
    }

    fn teil_bei(&self, (x, y): (f32, f32)) -> Option<Teil> {
        let lage = self.lage.as_ref()?;
        let a = aufbau(lage, self.hoch());
        let st = self.stand.as_ref();
        for (i, (mx, my, d)) in a.knoepfe.iter().enumerate() {
            let aktiv = match i {
                0 => st.is_some_and(|s| s.kann_zurueck),
                1 => st.is_some(),
                _ => st.is_some_and(|s| s.kann_weiter),
            };
            if aktiv && (x - mx).hypot(y - my) <= d / 2.0 + 2.0 * lage.s {
                return Some([Teil::Zurueck, Teil::Play, Teil::Weiter][i]);
            }
        }
        let l = a.leiste;
        let greifbar = 7.0 * lage.s;
        if st.is_some_and(|s| s.kann_springen && s.dauer > 0.0)
            && x >= l.x - 4.0 * lage.s
            && x <= l.x + l.b + 4.0 * lage.s
            && (y - l.y).abs() <= greifbar
        {
            return Some(Teil::Leiste);
        }
        None
    }

    fn leisten_anteil(&self) -> f32 {
        let Some(lage) = &self.lage else { return 0.0 };
        let l = aufbau(lage, self.hoch()).leiste;
        ((self.maus.0 - l.x) / l.b.max(1.0)).clamp(0.0, 1.0)
    }

    fn loslassen(&mut self) {
        let teil = self.gedrueckt.take();
        if let Some(anteil) = self.ziehen.take() {
            if let Some(s) = self.stand.as_mut() {
                let ziel = anteil as f64 * s.dauer;
                self.befehl_springen(ziel);
                self.gesprungen = Some((Instant::now(), ziel));
                // Gleich so anzeigen, nicht erst auf Windows warten
                if let Some(s) = self.stand.as_mut() {
                    s.position = ziel;
                    s.aktualisiert = medien::jetzt_windows();
                }
            }
        } else if teil.is_some() && teil == self.teil_bei(self.maus) {
            match teil {
                Some(Teil::Play) => {
                    self.befehl(Befehl::PlayPause);
                    if let Some(s) = self.stand.as_mut() {
                        // Sofort umschalten (Windows meldet es gleich nochmal richtig)
                        s.position = s.position_jetzt();
                        s.aktualisiert = medien::jetzt_windows();
                        s.spielt = !s.spielt;
                    }
                }
                Some(Teil::Zurueck) => self.befehl(Befehl::Zurueck),
                Some(Teil::Weiter) => self.befehl(Befehl::Weiter),
                _ => {}
            }
        }
        self.hover = if self.drin { self.teil_bei(self.maus) } else { None };
        self.wecken();
    }

    fn befehl_springen(&self, sek: f64) {
        self.befehl(Befehl::Springen(sek));
    }

    // ── Ablauf ─────────────────────────────────────────────

    fn hoch(&self) -> bool {
        self.lage.as_ref().is_some_and(|l| !l.kante.waagrecht())
    }

    /// Soll der Player gerade zu sehen sein?
    fn soll_zeigen(&self) -> bool {
        let Some(lage) = &self.lage else { return false };
        let dock_da = unsafe { IsWindowVisible(lage.fenster) != 0 } && lage.deck > 0.02;
        let immer = self.cfg.as_ref().is_some_and(|c| c.immer);
        let spielt = self.stand.as_ref().is_some_and(|s| s.spielt);
        let gerade_pausiert =
            self.stand.is_some() && self.pause_seit.is_some_and(|t| t.elapsed().as_secs_f32() < PAUSE_BLEIBT);
        self.cfg.is_some() && dock_da && (immer || spielt || gerade_pausiert || self.drin)
    }

    /// Ein Schritt: Federn bewegen, malen, Fenster setzen, nächsten Takt wählen
    fn takt(&mut self) {
        let jetzt = Instant::now();
        let dt = jetzt.duration_since(self.letztes).as_secs_f32().clamp(0.0, 0.05);
        self.letztes = jetzt;

        let soll = self.soll_zeigen();
        if soll {
            self.nachsehen = 0;
        }
        self.platz_melden(soll);
        let mut bewegt = self.sicht.schritt(if soll { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.004);
        if !soll && self.sicht.wert <= 0.0 {
            // Ganz weg: Fenster verstecken, Speicher frei, nur noch selten nachsehen
            unsafe {
                ShowWindow(self.fenster, SW_HIDE);
            }
            self.bild = None;
            self.grund = Vec::new();
            self.puffer = Vec::new();
            self.texte.clear();
            self.seite_alt = None; // beim nächsten Erscheinen nicht von der alten Stelle herfliegen
            self.flug = None;
            KARTE.with(|k| k.set(None));
            aussen_setzen(None);
            // Ganz weg: schlafen (das Dock weckt uns wieder). Ausnahme: Das Dock will sichtbar
            // sein, sein Fenster ist es aber noch nicht (Start) → kurz nochmal nachsehen (≤ 3 s)
            let gleich = self.cfg.is_some()
                && self.lage.as_ref().is_some_and(|l| l.deck > 0.02 && unsafe { IsWindowVisible(l.fenster) } == 0)
                && self.nachsehen < 10;
            self.nachsehen += gleich as u8;
            self.takt_ms = 0; // neu stellen, auch wenn der Abstand derselbe ist
            self.takt_setzen(if gleich { 300 } else { 0 });
            return;
        }

        // Federn
        let spielt = self.stand.as_ref().is_some_and(|s| s.spielt);
        bewegt |= self.pp.schritt(if spielt { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
        bewegt |= self.wechsel.schritt(1.0, dt, anim::SANFT, 0.01);
        let cover_da = self.cover.is_some();
        bewegt |= self.mit_cover.schritt(if cover_da { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
        for i in 0..3 {
            let teil = [Teil::Zurueck, Teil::Play, Teil::Weiter][i];
            bewegt |= self.knopf[i].schritt((self.hover == Some(teil)) as u8 as f32, dt, anim::ZOOM, 0.01);
            let gedrueckt = self.gedrueckt == Some(teil) && self.hover == Some(teil);
            bewegt |= self.druck[i].schritt(gedrueckt as u8 as f32, dt, anim::DRUCK, 0.01);
        }
        // Fortschritt: Welle/Helix federn beim Play hoch (leicht überschwingend), bei Pause/Ziehen glatt;
        // die anderen Stile blenden sanft ein und aus
        self.dt = dt;
        let stil = self.stil();
        let lebt_ziel = (stil > 0 && spielt && self.ziehen.is_none()) as u8 as f32;
        let art = if lebt_ziel > 0.5 { anim::POP } else { anim::ZOOM };
        bewegt |= self.welle.schritt(lebt_ziel, dt, art, 0.002);
        bewegt |= self.belebt.schritt(lebt_ziel, dt, anim::SANFT, 0.004);
        bewegt |= self.blitz.schritt(0.0, dt, anim::SANFT, 0.01);
        if spielt != self.lief {
            self.lief = spielt;
            self.spiel_wechsel = Instant::now();
        }
        let wellt = stil > 0 && (spielt || self.welle.wert.abs() > 0.002 || self.belebt.wert > 0.004);
        if wellt {
            let tempo = if stil == 5 { 0.7 } else { 0.8 };
            self.phase = (self.phase + dt * std::f32::consts::TAU * tempo) % std::f32::consts::TAU;
            self.zeit += dt;
        }
        let leiste_an = self.hover == Some(Teil::Leiste) || self.ziehen.is_some();
        bewegt |= self.leiste_hover.schritt(leiste_an as u8 as f32, dt, anim::ZOOM, 0.01);
        // Farben fließen weich zum Ziel
        let k = (dt * 5.0).min(1.0);
        let mut farbe_bewegt = false;
        for (f, z) in self
            .flaeche
            .iter_mut()
            .zip(self.flaeche_ziel.iter())
            .chain(std::iter::once((&mut self.akzent, &self.akzent_ziel)))
        {
            for c in 0..3 {
                let d = z[c] - f[c];
                if d.abs() > 0.4 {
                    f[c] += d * k;
                    farbe_bewegt = true;
                } else {
                    f[c] = z[c];
                }
            }
        }
        bewegt |= farbe_bewegt;
        if farbe_bewegt || (self.mit_cover.wert > 0.0 && self.mit_cover.wert < 1.0) {
            crate::lautstaerke::wecken(); // färbt sich mit
        }

        let lauftext = self.malen();
        bewegt |= self.federn_laufen; // Spektrum/Perlen (erst beim Malen bewegt)
        let fliegt = self.zeigen();

        // Nächster Takt: flüssig solange sich was bewegt, sonst gemütlich
        let ms = if bewegt || self.ziehen.is_some() || lauftext || wellt || fliegt {
            16
        } else if spielt {
            50 // Equalizer-Balken + Fortschritt
        } else {
            0
        };
        // Pausiert und "Nur beim Abspielen": genau einmal wecken, wenn er verschwinden soll
        let immer = self.cfg.as_ref().is_some_and(|c| c.immer);
        match self.pause_seit {
            Some(seit) if ms == 0 && soll && !immer && !self.drin => {
                let rest = (PAUSE_BLEIBT - seit.elapsed().as_secs_f32()).max(0.0);
                self.takt_ms = 0;
                self.takt_setzen((rest * 1000.0) as u32 + 20);
            }
            _ => self.takt_setzen(ms),
        }
    }

    /// Fortschritts-Stil: 0 Gerade, 1 Welle, 2 Glanz, 3 Spektrum, 4 Perlen, 5 Helix, 6 Herzschlag
    fn stil(&self) -> u8 {
        if self.stand.as_ref().is_some_and(|s| s.dauer > 0.0) {
            self.cfg.as_ref().map_or(1, |c| c.fortschritt)
        } else {
            0
        }
    }

    /// Sitzt der Player zwischen Dock und Bildschirmrand, braucht er dort Platz → das Dock rückt
    /// nach innen. Ändert sich das, das Dock wecken (es gleitet dann weich an die neue Stelle).
    fn platz_melden(&mut self, soll: bool) {
        let platz = match (&self.lage, &self.cfg) {
            (Some(lage), Some(c)) if soll && c.seite == lage.kante => {
                let a = aufbau(lage, self.hoch());
                (if self.hoch() { a.b } else { a.h }) + 12.0 * lage.s
            }
            _ => 0.0,
        };
        if (platz - self.platz).abs() > 0.5 {
            self.platz = platz;
            if let Some(lage) = &self.lage {
                PLATZ.with(|p| p.set((lage.dock, platz)));
                unsafe {
                    PostMessageW(lage.fenster, crate::dock::WM_PLATZ, 0, 0);
                }
            }
        }
    }

    /// Fenster an die richtige Stelle neben dem Dock, mit der aktuellen Deckkraft.
    /// Gibt `true` zurück, solange es gerade auf eine andere Seite fliegt.
    fn zeigen(&mut self) -> bool {
        let (Some(lage), Some(bild)) = (&self.lage, &self.bild) else { return false };
        let (b, h) = (bild.breite as f32, bild.hoehe as f32);
        let s = lage.s;
        let abstand = 10.0 * s;
        let d = lage.rect;
        let seite = self.cfg.as_ref().map_or(Kante::Rechts, |c| c.seite);
        let r = lage.bereich;
        let platz = neben(lage.kante, seite, d, (b, h), abstand);
        let (mut x, mut y) = hereingleiten(platz, seite, self.sicht.wert, (b, h), &r, s);
        let deck = (self.sicht.wert * lage.deck).clamp(0.0, 1.0);

        // Andere Seite gewählt? Nicht springen, sondern ums Dock herum hingleiten
        let ziel = (x, y);
        let schluessel = (lage.kante, seite);
        let bildschirm =
            Rechteck { x: r.left as f32, y: r.top as f32, b: (r.right - r.left) as f32, h: (r.bottom - r.top) as f32 };
        if self.seite_alt.is_some_and(|alt| alt != schluessel) {
            let sichtbar = unsafe { IsWindowVisible(self.fenster) != 0 } && self.sicht.wert > 0.3;
            if sichtbar {
                let (richtung, weg) = flug_richtung(self.pos, ziel, d, (b, h), abstand, bildschirm);
                // längerer Weg = etwas mehr Zeit, aber immer flott
                let dauer = (0.36 + weg / (1700.0 * s)).clamp(0.42, 0.8);
                self.flug = Some(Flug { von: self.pos, start: Instant::now(), richtung, dauer });
            }
        }
        self.seite_alt = Some(schluessel);
        if let Some(f) = &self.flug {
            let t = f.start.elapsed().as_secs_f32() / f.dauer;
            if t >= 1.0 {
                self.flug = None;
            } else {
                (x, y) = flug_punkt(f.von, ziel, d, (b, h), abstand, f.richtung, t);
            }
        }
        self.pos = (x, y);
        KARTE.with(|k| k.set(Some((lage.dock, Rechteck { x, y, b, h }))));
        let laengs = if matches!(seite, Kante::Links | Kante::Rechts) { b } else { h };
        aussen_setzen(Some((lage.dock, seite, (laengs + abstand) * self.sicht.wert)));
        let fliegt = self.flug.is_some();

        hinstellen(self.fenster, &mut self.besitzer, &mut self.oben, lage, bild, (x, y), deck);
        fliegt
    }

    // ── Malen ──────────────────────────────────────────────

    /// Malt die ganze Karte. Gibt `true` zurück, wenn ein Lauftext gerade läuft (→ flüssig weitermalen).
    fn malen(&mut self) -> bool {
        let Some(lage) = &self.lage else { return false };
        let hoch = self.hoch();
        let a = aufbau(lage, hoch);
        let s = lage.s;
        let (bb, hh) = (a.b.round() as i32, a.h.round() as i32);
        let stil = crate::dock::Stil::von(&lage.e);
        let hell_schrift = stil.schrift.r > 128; // weiße Schrift = dunkle Karte
        let schrift_farbe = [stil.schrift.r as f32, stil.schrift.g as f32, stil.schrift.b as f32];
        let radius = (lage.e.ecken_radius * s).min(if hoch { a.b * 0.2 } else { a.h / 2.0 });
        let rand_breite = lage.e.rand_breite * s;
        let hg = lage.e.hintergrund;
        let rand = lage.e.rand;

        // 1) Karte (nur neu, wenn sich Farben oder Größe ändern)
        let mc = self.mit_cover.wert;
        let q = |v: f32| v as u32;
        let kennung = [
            (bb as u32) << 16 | hh as u32,
            u32::from_le_bytes(hg),
            u32::from_le_bytes(rand),
            q(radius * 10.0) << 16 | q(rand_breite * 10.0),
            q(mc * 1000.0),
            self.flaeche.iter().flatten().fold(0u32, |h, v| h.wrapping_mul(31).wrapping_add(q(*v))),
            hell_schrift as u32,
            hoch as u32,
            s.to_bits(), // mit cover.b: alles, wovon der Cover-Schatten abhängt
            a.cover.b.to_bits(),
        ];
        if self.grund_kennung != kennung || self.grund.len() != (bb * hh) as usize {
            self.grund_kennung = kennung;
            self.grund = karte(bb, hh, radius, rand_breite, hg, rand, &self.flaeche, mc, hell_schrift, hoch);
            // Weicher Cover-Schatten: mehrere, nach außen immer blassere Schichten, leicht nach unten
            let c = a.cover;
            let cover_r = (c.b * 0.14).max(4.0 * s);
            let mut l = Mal { pixel: &mut self.grund, b: bb, h: hh };
            for i in 0..6 {
                let um = (i as f32 + 1.0) * 1.2 * s;
                let r = Rechteck { y: c.y + 1.5 * s + um * 0.5, ..c.vergroessert(um * 0.6) };
                l.rundrect(r, cover_r + um * 0.6, [0.0; 3], 0.045);
            }
        }
        let mut puffer = std::mem::take(&mut self.puffer);
        puffer.clear();
        puffer.extend_from_slice(&self.grund);
        let mut l = Mal { pixel: &mut puffer, b: bb, h: hh };

        let akzent = if self.cover.is_some() || self.mit_cover.wert > 0.0 {
            let ohne = standard_akzent(&stil);
            mische3(ohne, self.akzent, self.mit_cover.wert)
        } else {
            standard_akzent(&stil)
        };

        // 2) Cover (abgerundet; der Schatten steckt schon in `grund`), beim Liedwechsel überblendet
        let c = a.cover;
        let cover_r = (c.b * 0.14).max(4.0 * s);
        let seite = c.b.round() as i32;
        if let Some((_, klein)) = self.cover.as_mut() {
            if klein.breite != seite {
                let gross = &self.cover.as_ref().unwrap().0;
                let k = auf_groesse(gross, seite);
                self.cover.as_mut().unwrap().1 = k;
            }
        }
        let w = self.wechsel.wert;
        let mit_bild = self.cover.is_some();
        if let Some(alt) = self.cover_alt.as_ref().filter(|_| w < 1.0) {
            l.bild(alt, c, cover_r, 1.0);
        }
        if let Some((_, klein)) = &self.cover {
            l.bild(klein, c, cover_r, if self.cover_alt.is_some() { w } else { 1.0 });
        }
        if w >= 1.0 {
            self.cover_alt = None;
        }
        if !mit_bild {
            // Platzhalter: getönte Kachel mit Note
            let deck_alt = if self.cover_alt.is_some() { 1.0 - w } else { 1.0 };
            l.rundrect(c, cover_r, akzent, 0.16 * deck_alt);
            l.note(c, schrift_farbe, 0.55 * deck_alt);
        }

        self.federn_laufen = false;
        let stand = self.stand.as_ref(); // geliehen statt kopiert
        let aktiv = [stand.is_some_and(|s| s.kann_zurueck), stand.is_some(), stand.is_some_and(|s| s.kann_weiter)];
        let hat_stand = stand.is_some();
        let spur = stand.filter(|s| s.dauer > 0.0).map(|s| (s.position_jetzt() / s.dauer).clamp(0.0, 1.0) as f32);
        // Equalizer: drei hüpfende Balken unten rechts auf dem Cover
        if let Some(st) = stand.filter(|s| s.spielt || self.pp.wert > 0.01) {
            let t = self.lauftext_seit.elapsed().as_secs_f32() + 100.0;
            let bh = (c.h * 0.16).min(13.0 * s);
            let (bx, by) = (c.x + c.b - 7.0 * s - bh * 1.15, c.y + c.h - 7.0 * s - bh);
            let pille = Rechteck { x: bx - 4.0 * s, y: by - 3.0 * s, b: bh * 1.15 + 8.0 * s, h: bh + 6.0 * s };
            l.rundrect(pille, 5.0 * s, [0.0; 3], 0.42 * self.pp.wert.max(0.3));
            for i in 0..3 {
                let phase = [0.0, 1.9, 3.7][i];
                let hub = if st.spielt {
                    0.35 + 0.65 * ((t * (6.0 + i as f32 * 1.3) + phase).sin() * 0.5 + 0.5)
                } else {
                    0.25
                };
                let breite = bh * 0.27;
                let x = bx + i as f32 * bh * 0.44;
                let hoehe = (bh * hub).max(breite);
                l.rundrect(Rechteck { x, y: by + bh - hoehe, b: breite, h: hoehe }, breite / 2.0, [255.0; 3], 0.95);
            }
        }

        // 3) Texte
        let (titel, kuenstler): (&str, &str) = match stand {
            Some(s) => (if s.titel.is_empty() { tr("Unbekannter Titel") } else { &s.titel }, &s.kuenstler),
            None => (tr("Gerade läuft nichts"), tr("Spiel Musik oder ein Video ab")),
        };
        // Zeit-Texte nur neu schreiben, wenn sich die angezeigte Sekunde ändert
        let zeit = stand.filter(|s| s.dauer > 0.0).map(|s| {
            let pos = self.ziehen.map_or(s.position_jetzt(), |a| a as f64 * s.dauer);
            let sekunden = (pos.max(0.0) as u64, s.dauer as u64);
            if self.zeit_texte.as_ref().is_none_or(|(alt, _)| *alt != sekunden) {
                let (p, d) = (zeit_text(pos), zeit_text(s.dauer));
                let beide = format!("{p} / {d}");
                self.zeit_texte = Some((sekunden, [p, d, beide]));
            }
        });
        let zeit = zeit.and(self.zeit_texte.as_ref()).map(|(_, t)| t);
        let mut lauftext = false;
        let text_x = a.text_x;
        let mut kuenstler_b = a.text_b;
        // Zeit (Quer: rechts in der Künstler-Zeile, Hoch: unter der Leiste)
        if let Some([pos, dauer, beide]) = zeit {
            if hoch {
                let m = text_maske(&mut self.texte, pos, a.zeit_px, 500);
                l.text(m, text_x, a.zeit_y, (text_x, text_x + a.text_b), 0.0, schrift_farbe, 0.55, false);
                let m = text_maske(&mut self.texte, dauer, a.zeit_px, 500);
                let x = text_x + a.text_b - m.breite as f32;
                l.text(m, x, a.zeit_y, (x, x + m.breite as f32), 0.0, schrift_farbe, 0.55, false);
            } else {
                let m = text_maske(&mut self.texte, beide, a.zeit_px, 500);
                let x = text_x + a.text_b - m.breite as f32;
                let y = a.kuenstler_y + (a.kuenstler_px - a.zeit_px) * 0.55;
                l.text(m, x, y, (x, x + m.breite as f32), 0.0, schrift_farbe, 0.5, false);
                kuenstler_b -= m.breite as f32 + 10.0 * s;
            }
        }
        let m = text_maske(&mut self.texte, titel, a.titel_px, 600);
        let breite = m.breite as f32;
        let versatz = if breite > a.text_b && self.drin {
            lauftext = true;
            lauf_versatz(self.lauftext_seit.elapsed().as_secs_f32(), breite - a.text_b, s)
        } else {
            0.0
        };
        l.text(m, text_x, a.titel_y, (text_x, text_x + a.text_b), versatz, schrift_farbe, 1.0, breite > a.text_b);
        if !kuenstler.is_empty() {
            let m = text_maske(&mut self.texte, kuenstler, a.kuenstler_px, 400);
            let zu_lang = m.breite as f32 > kuenstler_b;
            l.text(
                m,
                text_x,
                a.kuenstler_y,
                (text_x, text_x + kuenstler_b.max(0.0)),
                0.0,
                schrift_farbe,
                0.62,
                zu_lang,
            );
        }

        // 4) Fortschritt
        if let Some(spur) = spur {
            let anteil = self.ziehen.unwrap_or(spur);
            self.fortschritt_malen(&mut l, a.leiste, anteil, s, akzent, schrift_farbe);
        } else if hat_stand {
            // Livestream / ohne Länge: ruhige, leere Bahn
            let r = a.leiste;
            l.rundrect(Rechteck { x: r.x, y: r.y - r.h / 2.0, b: r.b, h: r.h }, r.h / 2.0, schrift_farbe, 0.1);
        }

        // 5) Knöpfe
        for i in 0..3 {
            let (mx, my, d) = a.knoepfe[i];
            let hover = self.knopf[i].wert;
            let skala = 1.0 + 0.06 * hover - 0.1 * self.druck[i].wert;
            let d = d * skala;
            let deck = if aktiv[i] { 1.0 } else { 0.3 };
            if i == 1 {
                // Großer runder Play-Knopf in der Akzentfarbe
                let kreis = Rechteck { x: mx - d / 2.0, y: my - d / 2.0, b: d, h: d };
                for j in 0..3 {
                    let um = (j as f32 + 1.0) * 1.5 * s;
                    let r = Rechteck { y: kreis.y + um * 0.7, ..kreis.vergroessert(um * 0.5) };
                    l.rundrect(r, r.b / 2.0, [0.0; 3], 0.06 * deck);
                }
                l.rundrect(kreis, d / 2.0, akzent, deck);
                l.rundrect(kreis, d / 2.0, [255.0; 3], 0.12 * hover);
                let symbol = if helligkeit(akzent) > 150.0 { [20.0, 20.0, 26.0] } else { [255.0; 3] };
                let g = d * 0.36;
                l.play(mx, my, g, symbol, deck * (1.0 - self.pp.wert));
                l.pause(mx, my, g, symbol, deck * self.pp.wert);
            } else {
                if hover > 0.01 {
                    let kreis = Rechteck { x: mx - d / 2.0, y: my - d / 2.0, b: d, h: d };
                    l.rundrect(kreis, d / 2.0, schrift_farbe, 0.1 * hover);
                }
                l.springen(mx, my, d * 0.38, i == 2, schrift_farbe, deck * (0.85 + 0.15 * hover));
            }
        }
        // Fertiges Bild ins Fenster-Bild kopieren
        Bild::fuellen(&mut self.bild, bb, hh, &puffer);
        self.puffer = puffer;
        lauftext
    }
}

impl Player {
    /// Die Fortschrittsleiste im gewählten Stil. `r`: Mittellinie der Leiste (h = Grunddicke).
    #[allow(clippy::too_many_arguments)]
    fn fortschritt_malen(
        &mut self,
        l: &mut Mal,
        r: Rechteck,
        anteil: f32,
        s: f32,
        akzent: [f32; 3],
        schrift: [f32; 3],
    ) {
        let lh = self.leiste_hover.wert;
        let (x0, x1, y) = (r.x, r.x + r.b, r.y);
        let k = x0 + r.b * anteil; // Griff
        let weiss = [255.0; 3];
        // Rest rechts vom Griff: dünne, blasse Linie
        let rest = |l: &mut Mal, ab: f32| {
            if ab < x1 {
                l.rundrect(Rechteck { x: ab, y: y - r.h / 2.0, b: x1 - ab, h: r.h }, r.h / 2.0, schrift, 0.16);
            }
        };
        let w = self.welle.wert;
        let b = self.belebt.wert.clamp(0.0, 1.0);
        let t = self.zeit;
        match self.stil() {
            // Welle (One UI): wandernder Sinus, läuft zum Anfang und zum Griff flach aus
            1 => {
                let luecke = 5.0 * s;
                rest(l, k + luecke);
                let dicke = r.h + 1.0 * s + 1.5 * s * lh;
                l.welle(x0, k - luecke * 0.6, y, w * (2.6 + 0.6 * lh) * s, 24.0 * s, self.phase, dicke, akzent, 1.0);
                griff_pille(l, k, y, s, lh, akzent);
            }
            // Glanzlicht: Schimmer gleitet durch, Ringwellen vom Griff
            2 => {
                rest(l, k);
                let dicke = (5.0 + 1.0 * lh) * s;
                let bahn = Rechteck { x: x0, y: y - dicke / 2.0, b: (k - x0).max(dicke), h: dicke };
                l.rundrect(bahn, dicke / 2.0, akzent, 1.0);
                if b > 0.01 {
                    let p = (t % 1.8) / 1.8;
                    let gx = x0 - 40.0 * s + (k - x0 + 80.0 * s) * glatt(p);
                    let (mx, my) = bahn.mitte();
                    l.form_mit(
                        bahn,
                        |px, py| abstand_rund(px - mx, py - my, bahn.b / 2.0, bahn.h / 2.0, dicke / 2.0),
                        |px, _| ([255.0; 3], 0.75 * b * (-((px - gx) / (30.0 * s)).powi(2)).exp()),
                    );
                    for i in 0..2 {
                        let q = ((t + i as f32 * 0.6) % 1.2) / 1.2;
                        l.ring(k, y, 6.0 * s + q * 11.0 * s, 1.6 * s, akzent, (1.0 - q).powi(2) * 0.6 * b);
                    }
                }
                l.kreis(k, y, (5.2 + 0.8 * b + 1.0 * lh) * s, weiss, 1.0);
                l.kreis(k, y, 2.4 * s * b, akzent, 1.0);
            }
            // Spektrum: hüpfende Balken, wachsen beim Play gestaffelt von links nach rechts
            3 => {
                let mut x = k + 6.0 * s;
                while x < x1 {
                    l.kreis(x, y, 1.2 * s, weiss, 0.22);
                    x += 6.0 * s;
                }
                let schritt = 5.0 * s;
                let n = (((k - 2.0 * s - x0) / schritt).floor() as i32 + 1).max(0) as usize;
                let seit = self.spiel_wechsel.elapsed().as_secs_f32();
                let an = self.lief && self.ziehen.is_none();
                if self.saeulen.len() < n {
                    self.saeulen.resize(n, Feder::neu(if an { 1.0 } else { 0.0 }));
                }
                for i in 0..n {
                    // Play: von links nach rechts einschalten; Pause: von rechts nach links aus
                    let ziel = if an {
                        seit >= i as f32 * 0.022
                    } else {
                        self.saeulen[i].wert > 0.5 && seit < (n - i) as f32 * 0.013
                    };
                    self.federn_laufen |= self.saeulen[i].schritt(ziel as u8 as f32, self.dt, anim::POP, 0.002);
                    let f = self.saeulen[i].wert.max(0.0);
                    let ton = 0.5
                        + 0.5
                            * (t * (5.1 + (i * 7 % 5) as f32 * 0.9) + i as f32 * 1.7).sin()
                            * (t * 2.3 + i as f32 * 0.4).sin();
                    let h = 2.6 * s + f * (3.0 + 10.0 * ton.abs()) * s;
                    l.pille(x0 + i as f32 * schritt, y, 2.6 * s, h, akzent, 1.0);
                }
                l.pille(k, y, (4.0 + lh) * s, (16.0 + 4.0 * lh) * s, weiss, 1.0);
            }
            // Perlen: Punkte ploppen auf, wenn der Fortschritt sie erreicht; Größenwelle beim Spielen
            4 => {
                let abst = 9.0 * s;
                let n = ((r.b / abst) as usize) + 1;
                if self.perlen.len() != n {
                    self.perlen = (0..n).map(|i| Feder::neu((x0 + i as f32 * abst <= k) as u8 as f32)).collect();
                }
                for i in 0..n {
                    let x = x0 + i as f32 * abst;
                    let drin = x <= k;
                    self.federn_laufen |= self.perlen[i].schritt(drin as u8 as f32, self.dt, anim::POP, 0.002);
                    let f = self.perlen[i].wert;
                    if drin {
                        let welle = 0.5 + 0.5 * (i as f32 * 0.7 - t * 7.0).sin();
                        l.kreis(x, y, (2.6 + 1.1 * welle * b) * s * f.max(0.0), akzent, 1.0);
                    } else {
                        l.kreis(x, y, 1.3 * s, weiss, 0.25);
                        if f > 0.02 {
                            l.kreis(x, y, 3.0 * s * f, akzent, f.min(1.0));
                        }
                    }
                }
                l.kreis(k, y, (6.0 + 1.0 * lh) * s, weiss, 1.0);
            }
            // Doppelhelix: zwei gegenläufige Wellen mit Tiefe, verschmelzen bei Pause zu einer Linie
            5 => {
                rest(l, k + 6.0 * s);
                let (laenge, h, aus) = (30.0 * s, (4.2 + 0.6 * lh) * s * w, 14.0 * s);
                let ende = k - 4.0 * s;
                let strang = |xx: f32, teil: f32| {
                    let tt = glatt(((xx - x0) / aus).min((ende - xx) / aus));
                    y + h
                        * tt
                        * ((xx - x0) / laenge * std::f32::consts::TAU - self.phase - teil * std::f32::consts::PI).sin()
                };
                // kleine Stücke, nach Tiefe sortiert: hinten zuerst
                let mut stuecke = Vec::new();
                let mut x = x0;
                while x < ende {
                    let x2 = (x + 2.0).min(ende);
                    for teil in [0.0f32, 1.0] {
                        let tiefe =
                            ((x - x0) / laenge * std::f32::consts::TAU - self.phase - teil * std::f32::consts::PI)
                                .cos();
                        stuecke.push((tiefe * w, x, x2, teil));
                    }
                    x = x2;
                }
                stuecke.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (tiefe, xa, xb, teil) in stuecke {
                    let hell = 0.5 + 0.5 * tiefe.clamp(-1.0, 1.0);
                    let farbe = [
                        akzent[0] * (0.55 + 0.45 * hell),
                        akzent[1] * (0.55 + 0.45 * hell),
                        akzent[2] * (0.55 + 0.45 * hell),
                    ];
                    let hh = h.abs() + 1.0;
                    l.kurve(
                        xa,
                        xb,
                        y - hh,
                        y + hh,
                        |xx| strang(xx, teil),
                        (3.0 + 1.6 * hell) * s,
                        farbe,
                        0.55 + 0.45 * hell,
                    );
                }
                if w.abs() < 0.02 {
                    // ganz ruhig: eine saubere Linie statt vieler Stückchen
                    l.kurve(x0, ende, y - 1.0, y + 1.0, |_| y, 4.0 * s, akzent, 1.0);
                }
                griff_pille(l, k, y, s, lh, weiss);
            }
            // Herzschlag: EKG-Ausschlag mit Leuchtspur läuft zum Griff, der Griff blitzt auf
            6 => {
                rest(l, k + 6.0 * s);
                let p = (t % 1.1) / 1.1;
                let px = x0 + (k - x0) * p;
                let ende = k - 4.0 * s;
                let ekg = |u: f32| {
                    let u = u / s;
                    -3.0 * (-((u + 14.0) / 3.0).powi(2)).exp() + 12.0 * (-((u + 2.0) / 1.6).powi(2)).exp()
                        - 7.0 * (-((u - 2.5) / 1.7).powi(2)).exp()
                        - 3.5 * (-((u - 13.0) / 4.0).powi(2)).exp()
                };
                let linie = |xx: f32| {
                    let rand = glatt(((xx - x0) / (10.0 * s)).min((ende - xx) / (10.0 * s)));
                    y - ekg(xx - px) * s * b * rand
                };
                let (oben, unten) = (y - 13.0 * s, y + 8.0 * s);
                if b > 0.05 {
                    // Leuchtspur: mehrere breite, blasse Schichten um den Puls
                    let (sa, sb) = ((px - 60.0 * s).max(x0), (px + 18.0 * s).min(ende));
                    for i in (1..=6).rev() {
                        l.kurve(sa, sb, oben, unten, linie, 3.0 * s + i as f32 * 2.6 * s, akzent, 0.05 * b);
                    }
                }
                l.kurve(x0, ende, oben, unten, linie, 3.2 * s, akzent, 1.0);
                if p > 0.93 && b > 0.5 {
                    self.blitz = Feder::neu(1.0);
                }
                let bl = self.blitz.wert.max(0.0);
                l.kreis(k, y, (8.0 + 8.0 * bl) * s, akzent, 0.35 * bl);
                l.kreis(k, y, (5.2 + 1.0 * lh) * s, weiss, 1.0);
            }
            // Gerade
            _ => {
                let dicke = r.h + 2.5 * s * lh;
                let bahn = Rechteck { x: x0, y: y - dicke / 2.0, b: r.b, h: dicke };
                l.rundrect(bahn, dicke / 2.0, schrift, 0.16);
                l.rundrect(Rechteck { b: (r.b * anteil).max(dicke), ..bahn }, dicke / 2.0, akzent, 1.0);
                if lh > 0.01 {
                    let d = 11.0 * s * lh;
                    let kreis = Rechteck { x: k - d / 2.0, y: y - d / 2.0, b: d, h: d };
                    l.rundrect(kreis.vergroessert(1.0 * s), d / 2.0 + s, [0.0; 3], 0.18 * lh);
                    l.rundrect(kreis, d / 2.0, weiss, lh);
                }
            }
        }
    }
}

/// Text-Maske aus dem Zwischenspeicher (oder neu)
fn text_maske<'a>(texte: &'a mut Vec<(String, u32, TextMaske)>, text: &str, px: f32, gewicht: i32) -> &'a TextMaske {
    let groesse = (px * 10.0) as u32 + gewicht as u32 * 10_000;
    let i = texte.iter().position(|(t, g, _)| t == text && *g == groesse).unwrap_or_else(|| {
        if texte.len() > 24 {
            texte.remove(0); // Uhrzeiten ändern sich laufend
        }
        texte.push((text.to_string(), groesse, schrift::maske(text, px, gewicht)));
        texte.len() - 1
    });
    &texte[i].2
}

/// Griff als senkrechte Pille mit feinem Schatten (wird beim Hover/Ziehen größer)
fn griff_pille(l: &mut Mal, k: f32, y: f32, s: f32, lh: f32, farbe: [f32; 3]) {
    let (gb, gh) = ((4.0 + 1.0 * lh) * s, (13.0 + 5.0 * lh) * s);
    let griff = Rechteck { x: k - gb / 2.0, y: y - gh / 2.0, b: gb, h: gh };
    l.rundrect(griff.vergroessert(1.0 * s), gb / 2.0 + s, [0.0; 3], 0.15);
    l.rundrect(griff, gb / 2.0, farbe, 1.0);
}

pub fn glatt(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Umzug auf eine andere Seite (auch von der Lautstärke-Karte benutzt)
pub struct Flug {
    pub von: (f32, f32),
    pub start: Instant,
    pub richtung: f32, // +1 im Uhrzeigersinn ums Dock, −1 dagegen
    pub dauer: f32,
}

/// Umlaufbahn ums Dock: ein abgerundetes Rechteck, auf dem die Mitte der Karte in jeder Ruhelage
/// liegt (über, unter, neben dem Dock). Darauf gleitet die Karte beim Seitenwechsel — so kommt
/// sie nie übers Dock und nimmt immer denselben ruhigen Weg.
struct Umlauf {
    r: Rechteck,
    rund: f32,
}

impl Umlauf {
    fn neu(dock: Rechteck, karte: (f32, f32), abstand: f32) -> Umlauf {
        let (hb, hh) = (karte.0 / 2.0, karte.1 / 2.0);
        let r = Rechteck {
            x: dock.x - hb - abstand,
            y: dock.y - hh - abstand,
            b: dock.b + 2.0 * (hb + abstand),
            h: dock.h + 2.0 * (hh + abstand),
        };
        // Runde Ecken, aber nur so rund, dass die Karte an der Ecke nicht übers Dock streift
        // (bei 45° rückt sie um rund·(1−cos 45°) ≈ 0,29·rund nach innen — das muss in den Abstand passen)
        let rund = (3.2 * abstand).min(hb).min(hh).min(r.b / 2.0).min(r.h / 2.0);
        Umlauf { r, rund }
    }

    fn laenge(&self) -> f32 {
        2.0 * (self.r.b + self.r.h - 4.0 * self.rund) + std::f32::consts::TAU * self.rund
    }

    /// Punkt nach Weg `u` (im Uhrzeigersinn, ab dem Anfang der oberen Kante)
    fn punkt(&self, u: f32) -> (f32, f32) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let (r, p) = (self.r, self.rund);
        let (wb, wh, bogen) = (r.b - 2.0 * p, r.h - 2.0 * p, FRAC_PI_2 * p);
        let ecke = |cx: f32, cy: f32, winkel: f32| (cx + p * winkel.cos(), cy + p * winkel.sin());
        let mut u = u.rem_euclid(self.laenge());
        if u < wb {
            return (r.x + p + u, r.y);
        }
        u -= wb;
        if u < bogen {
            return ecke(r.x + r.b - p, r.y + p, -FRAC_PI_2 + u / p.max(0.001));
        }
        u -= bogen;
        if u < wh {
            return (r.x + r.b, r.y + p + u);
        }
        u -= wh;
        if u < bogen {
            return ecke(r.x + r.b - p, r.y + r.h - p, u / p.max(0.001));
        }
        u -= bogen;
        if u < wb {
            return (r.x + r.b - p - u, r.y + r.h);
        }
        u -= wb;
        if u < bogen {
            return ecke(r.x + p, r.y + r.h - p, FRAC_PI_2 + u / p.max(0.001));
        }
        u -= bogen;
        if u < wh {
            return (r.x, r.y + r.h - p - u);
        }
        u -= wh;
        ecke(r.x + p, r.y + p, PI + u / p.max(0.001))
    }

    /// Wo auf der Bahn liegt der Punkt `q` am nächsten?
    fn weg_zu(&self, q: (f32, f32)) -> f32 {
        let l = self.laenge();
        let (mut beste, mut abst) = (0.0, f32::MAX);
        for i in 0..720 {
            let u = l * i as f32 / 720.0;
            let p = self.punkt(u);
            let d = (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2);
            if d < abst {
                (beste, abst) = (u, d);
            }
        }
        beste
    }
}

/// Weich los, weich an
fn sanft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Position beim Seitenwechsel (`von`/`ziel` = linke obere Ecke der Karte), `t` 0..1
pub fn flug_punkt(
    von: (f32, f32),
    ziel: (f32, f32),
    dock: Rechteck,
    karte: (f32, f32),
    abstand: f32,
    richtung: f32,
    t: f32,
) -> (f32, f32) {
    let um = Umlauf::neu(dock, karte, abstand);
    let (hb, hh) = (karte.0 / 2.0, karte.1 / 2.0);
    let (a, z) = ((von.0 + hb, von.1 + hh), (ziel.0 + hb, ziel.1 + hh));
    let (u0, u1) = (um.weg_zu(a), um.weg_zu(z));
    let vor = (u1 - u0).rem_euclid(um.laenge());
    let strecke = if richtung > 0.0 { vor } else { vor - um.laenge() };
    let e = sanft(t);
    let p = um.punkt(u0 + strecke * e);
    // Start und Ziel liegen nicht ganz genau auf der Bahn → Rest weich mit einblenden (exakte Enden)
    let (p0, p1) = (um.punkt(u0), um.punkt(u1));
    let x = p.0 + (a.0 - p0.0) * (1.0 - e) + (z.0 - p1.0) * e;
    let y = p.1 + (a.1 - p0.1) * (1.0 - e) + (z.1 - p1.1) * e;
    (x - hb, y - hh)
}

/// In welche Richtung ums Dock? Die kürzere — außer sie führt aus dem Bildschirm (z. B. unter einem
/// Dock am unteren Rand durch). Gibt (Richtung, Weglänge) zurück.
pub fn flug_richtung(
    von: (f32, f32),
    ziel: (f32, f32),
    dock: Rechteck,
    karte: (f32, f32),
    abstand: f32,
    bildschirm: Rechteck,
) -> (f32, f32) {
    let um = Umlauf::neu(dock, karte, abstand);
    let (hb, hh) = (karte.0 / 2.0, karte.1 / 2.0);
    let vor = (um.weg_zu((ziel.0 + hb, ziel.1 + hh)) - um.weg_zu((von.0 + hb, von.1 + hh))).rem_euclid(um.laenge());
    let passt = |richtung: f32| {
        (1..16).all(|i| {
            let (x, y) = flug_punkt(von, ziel, dock, karte, abstand, richtung, i as f32 / 16.0);
            x >= bildschirm.x - 2.0
                && y >= bildschirm.y - 2.0
                && x + karte.0 <= bildschirm.x + bildschirm.b + 2.0
                && y + karte.1 <= bildschirm.y + bildschirm.h + 2.0
        })
    };
    let (kurz, lang) = if vor <= um.laenge() / 2.0 { (1.0, -1.0) } else { (-1.0, 1.0) };
    let richtung = if passt(kurz) || !passt(lang) { kurz } else { lang };
    let weg = if richtung > 0.0 { vor } else { um.laenge() - vor };
    (richtung, weg)
}

/// Cover genau auf `seite` Pixel bringen — kleine Vorschaubilder (z. B. 120 px) werden weich vergrößert
fn auf_groesse(bild: &Icon, seite: i32) -> Icon {
    if bild.breite >= seite || bild.breite <= 1 || seite <= 0 {
        return crate::icons::verkleinern(bild, seite);
    }
    let q = bild.breite as usize;
    let f = (q - 1) as f32 / (seite - 1).max(1) as f32;
    let kanal = |p: u32, v: u32| ((p >> v) & 255) as f32;
    let mut pixel = Vec::with_capacity((seite * seite) as usize);
    for y in 0..seite {
        let fy = y as f32 * f;
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(q - 1);
        for x in 0..seite {
            let fx = x as f32 * f;
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(q - 1);
            let [a, b, c, d] =
                [bild.pixel[y0 * q + x0], bild.pixel[y0 * q + x1], bild.pixel[y1 * q + x0], bild.pixel[y1 * q + x1]];
            let mut wert = 0u32;
            for v in [24, 16, 8, 0] {
                let oben = kanal(a, v) * (1.0 - tx) + kanal(b, v) * tx;
                let unten = kanal(c, v) * (1.0 - tx) + kanal(d, v) * tx;
                wert |= ((oben * (1.0 - ty) + unten * ty).round() as u32).min(255) << v;
            }
            pixel.push(wert);
        }
    }
    Icon { breite: seite, hoehe: seite, pixel }
}

/// Größe und Aufteilung der Karte. Quer (Dock unten/oben) oder hoch (Dock links/rechts).
/// Wächst mit der Dicke des Docks mit.
fn aufbau(lage: &Lage, hoch: bool) -> Aufbau {
    let s = lage.s;
    let dicke = if lage.kante.waagrecht() { lage.rect.h } else { lage.rect.b };
    if !hoch {
        let h = dicke.clamp(72.0 * s, 112.0 * s);
        let k = h / (72.0 * s);
        let pad = 0.15 * h;
        let cover = h - 2.0 * pad;
        let text_b = (190.0 + 50.0 * (k - 1.0)) * s;
        let text_x = pad + cover + 0.2 * h;
        let (play, klein, luecke) = (0.5 * h, 0.4 * h, 0.04 * h);
        let rest = text_x + text_b + 0.2 * h;
        let b = rest + klein * 2.0 + play + luecke * 2.0 + pad * 1.2;
        let y = h / 2.0;
        let titel_px = 14.5 * s * k.sqrt();
        let kuenstler_px = 12.5 * s * k.sqrt();
        let titel_y = pad - 0.03 * h;
        Aufbau {
            b,
            h,
            cover: Rechteck { x: pad, y: pad, b: cover, h: cover },
            text_x,
            text_b,
            titel_y,
            titel_px,
            kuenstler_y: titel_y + titel_px * 1.35,
            kuenstler_px,
            zeit_px: 11.0 * s * k.sqrt(),
            zeit_y: 0.0,
            leiste: Rechteck { x: text_x, y: h - pad - 0.07 * h, b: text_b, h: 3.5 * s },
            knoepfe: [
                (rest + klein / 2.0, y, klein),
                (rest + klein + luecke + play / 2.0, y, play),
                (rest + klein * 1.5 + luecke * 2.0 + play, y, klein),
            ],
        }
    } else {
        let b = (dicke * 2.3).clamp(156.0 * s, 220.0 * s);
        let k = b / (168.0 * s);
        let pad = 12.0 * s * k;
        let cover = b - 2.0 * pad;
        let text_x = pad + 2.0 * s;
        let text_b = b - 2.0 * text_x;
        let titel_px = 14.5 * s * k.sqrt();
        let kuenstler_px = 12.5 * s * k.sqrt();
        let zeit_px = 10.5 * s * k.sqrt();
        let titel_y = pad + cover + 10.0 * s * k;
        let kuenstler_y = titel_y + titel_px * 1.35;
        let leiste_y = kuenstler_y + kuenstler_px * 1.5 + 10.0 * s;
        let zeit_y = leiste_y + 6.0 * s;
        let (play, klein) = (44.0 * s * k, 34.0 * s * k);
        let knopf_y = zeit_y + zeit_px * 1.4 + 6.0 * s + play / 2.0;
        let h = knopf_y + play / 2.0 + pad;
        let mx = b / 2.0;
        let abstand = play / 2.0 + klein / 2.0 + 10.0 * s * k;
        Aufbau {
            b,
            h,
            cover: Rechteck { x: pad, y: pad, b: cover, h: cover },
            text_x,
            text_b,
            titel_y,
            titel_px,
            kuenstler_y,
            kuenstler_px,
            zeit_px,
            zeit_y,
            leiste: Rechteck { x: text_x, y: leiste_y, b: text_b, h: 3.5 * s },
            knoepfe: [(mx - abstand, knopf_y, klein), (mx, knopf_y, play), (mx + abstand, knopf_y, klein)],
        }
    }
}

/// 0:42 · 3:07 · 1:02:33
fn zeit_text(sek: f64) -> String {
    let s = sek.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Lauftext: kurz warten, langsam nach links bis zum Ende, kurz warten, zurück — von vorn
fn lauf_versatz(t: f32, ueber: f32, s: f32) -> f32 {
    let tempo = 28.0 * s;
    let fahrt = ueber / tempo;
    let runde = 1.2 + fahrt + 1.2 + fahrt;
    let t = t % runde;
    if t < 1.2 {
        0.0
    } else if t < 1.2 + fahrt {
        (t - 1.2) * tempo
    } else if t < 2.4 + fahrt {
        ueber
    } else {
        ueber - (t - 2.4 - fahrt) * tempo
    }
}

pub fn helligkeit(c: [f32; 3]) -> f32 {
    c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11
}

pub fn mische3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Akzent ohne Cover: kräftige Rand-Farbe des Looks, sonst die Schriftfarbe (weiß / dunkel)
pub fn standard_akzent(stil: &crate::dock::Stil) -> [f32; 3] {
    [stil.akzent.r as f32, stil.akzent.g as f32, stil.akzent.b as f32]
}

/// Aus dem Cover: 4×4 Farbfläche (für die Karte) + die kräftigste Farbe (Akzent).
/// Der Akzent wird so hell gezogen, dass er auf dunklen und hellen Karten gut aussieht.
fn farben_aus(cover: &Icon) -> ([[f32; 3]; 16], [f32; 3]) {
    let klein = crate::icons::verkleinern(cover, 4);
    let mut flaeche = [[0.0f32; 3]; 16];
    for (i, f) in flaeche.iter_mut().enumerate() {
        let p = klein.pixel.get(i).copied().unwrap_or(0);
        *f = [((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32];
    }
    let fein = crate::icons::verkleinern(cover, 12);
    let mut beste = (0.0f32, [200.0f32; 3]);
    for p in &fein.pixel {
        let c = [((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32];
        let max = c[0].max(c[1]).max(c[2]);
        let min = c[0].min(c[1]).min(c[2]);
        let saettigung = if max > 0.0 { (max - min) / max } else { 0.0 };
        let punkte = saettigung * (max / 255.0).powf(0.6);
        if punkte > beste.0 {
            beste = (punkte, c);
        }
    }
    let mut akzent = beste.1;
    if beste.0 < 0.12 {
        akzent = [235.0, 235.0, 240.0]; // graues Cover → neutral
    }
    // Hell genug für einen Knopf mit Symbol drauf
    let max = akzent[0].max(akzent[1]).max(akzent[2]).max(1.0);
    let ziel = 235.0;
    for c in akzent.iter_mut() {
        *c = (*c * ziel / max).min(255.0);
    }
    (flaeche, akzent)
}

/// Die leere Karte: Dock-Hintergrund, nach dem Cover eingefärbt (links/oben stärker), feiner Glanz
/// oben, Rand wie beim Dock.
#[allow(clippy::too_many_arguments)]
pub fn karte(
    b: i32,
    h: i32,
    radius: f32,
    rand_breite: f32,
    hg: [u8; 4],
    rand: [u8; 4],
    flaeche: &[[f32; 3]; 16],
    mit_cover: f32,
    dunkel: bool,
    hoch: bool,
) -> Vec<u32> {
    let mut pixel = vec![0u32; (b * h) as usize];
    let (bf, hf) = (b as f32, h as f32);
    let (mx, my) = (bf / 2.0, hf / 2.0);
    let grund = [hg[0] as f32, hg[1] as f32, hg[2] as f32];
    // Glas-Looks sind sehr durchsichtig — für lesbare Schrift etwas dichter
    let deck_grund = (hg[3] as f32 / 255.0).max(0.82);
    let randf = [rand[0] as f32, rand[1] as f32, rand[2] as f32];
    let rand_a = rand[3] as f32 / 255.0;
    for y in 0..h {
        for x in 0..b {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = abstand_rund(px - mx, py - my, mx, my, radius);
            let gesamt = (0.5 - d).clamp(0.0, 1.0);
            if gesamt <= 0.0 {
                continue;
            }
            let mut c = grund;
            if mit_cover > 0.0 {
                // Cover-Farbe an dieser Stelle (4×4 weich gestreckt)
                let fx = (px / bf * 4.0 - 0.5).clamp(0.0, 3.0);
                let fy = (py / hf * 4.0 - 0.5).clamp(0.0, 3.0);
                let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(3), (y0 + 1).min(3));
                let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
                let mut f = [0.0f32; 3];
                for k in 0..3 {
                    let oben = flaeche[y0 * 4 + x0][k] * (1.0 - tx) + flaeche[y0 * 4 + x1][k] * tx;
                    let unten = flaeche[y1 * 4 + x0][k] * (1.0 - tx) + flaeche[y1 * 4 + x1][k] * tx;
                    f[k] = oben * (1.0 - ty) + unten * ty;
                }
                // Dunkle Karte: Farbe abdunkeln. Helle Karte: Farbe aufhellen. → Schrift bleibt lesbar
                let f = if dunkel {
                    let l = helligkeit(f).max(1.0);
                    let faktor = (70.0 / l).min(1.0) * 0.9;
                    [f[0] * faktor, f[1] * faktor, f[2] * faktor]
                } else {
                    mische3(f, [255.0; 3], 0.62)
                };
                // Zum Cover hin stärker
                let naehe = if hoch { 1.0 - py / hf } else { 1.0 - px / bf };
                let staerke = mit_cover * (0.45 + 0.4 * naehe);
                c = mische3(c, f, staerke);
            }
            // Feiner Glanz oben (wirkt wie eine leicht gewölbte Fläche)
            let glanz = ((1.0 - py / (hf * 0.5)).max(0.0)).powi(2) * if dunkel { 0.07 } else { 0.25 };
            c = mische3(c, [255.0; 3], glanz);
            let innen = (0.5 - (d + rand_breite)).clamp(0.0, 1.0);
            // Fläche + Rand zusammen (vormultipliziert)
            let a_f = deck_grund * innen;
            let a_r = rand_a * (gesamt - innen);
            let a = a_f + a_r * (1.0 - a_f);
            let r = c[0] * a_f + randf[0] * a_r * (1.0 - a_f);
            let g = c[1] * a_f + randf[1] * a_r * (1.0 - a_f);
            let bl = c[2] * a_f + randf[2] * a_r * (1.0 - a_f);
            pixel[(y * b + x) as usize] = pack(r, g, bl, a * 255.0);
        }
    }
    pixel
}

/// Abstand zu einem Dreieck (< 0 = innen)
pub fn abstand_dreieck(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let kante = |p0: (f32, f32), p1: (f32, f32)| {
        let e = (p1.0 - p0.0, p1.1 - p0.1);
        let v = (p.0 - p0.0, p.1 - p0.1);
        let t = ((v.0 * e.0 + v.1 * e.1) / (e.0 * e.0 + e.1 * e.1)).clamp(0.0, 1.0);
        let d = (v.0 - e.0 * t, v.1 - e.1 * t);
        let seite = e.0 * v.1 - e.1 * v.0;
        (d.0 * d.0 + d.1 * d.1, seite)
    };
    let (d1, s1) = kante(a, b);
    let (d2, s2) = kante(b, c);
    let (d3, s3) = kante(c, a);
    let d = d1.min(d2).min(d3).sqrt();
    let innen = (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
    if innen {
        -d
    } else {
        d
    }
}

/// Malfläche (BGRA vormultipliziert)
pub struct Mal<'a> {
    pub pixel: &'a mut [u32],
    pub b: i32,
    pub h: i32,
}

impl Mal<'_> {
    /// Ein Pixel mit Farbe `c` und Deckkraft `a` (0..1) drüberlegen
    fn setze(&mut self, x: i32, y: i32, c: [f32; 3], a: f32) {
        if a <= 0.0 || x < 0 || y < 0 || x >= self.b || y >= self.h {
            return;
        }
        let i = (y * self.b + x) as usize;
        let p = self.pixel[i];
        let rest = 1.0 - a.min(1.0);
        let k = |v: u32| ((p >> v) & 255) as f32 * rest;
        self.pixel[i] = pack(c[0] * a + k(16), c[1] * a + k(8), c[2] * a + k(0), 255.0 * a + k(24));
    }

    /// Fläche aus einer Abstandsfunktion malen (weiche Kanten)
    pub fn form(&mut self, r: Rechteck, c: [f32; 3], deck: f32, abstand: impl Fn(f32, f32) -> f32) {
        if deck <= 0.003 {
            return;
        }
        let x0 = (r.x.floor() as i32 - 1).max(0);
        let y0 = (r.y.floor() as i32 - 1).max(0);
        let x1 = ((r.x + r.b).ceil() as i32 + 1).min(self.b);
        let y1 = ((r.y + r.h).ceil() as i32 + 1).min(self.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let a = (0.5 - abstand(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.setze(x, y, c, a * deck);
                }
            }
        }
    }

    pub fn rundrect(&mut self, r: Rechteck, radius: f32, c: [f32; 3], deck: f32) {
        let (mx, my) = r.mitte();
        self.form(r, c, deck, |x, y| abstand_rund(x - mx, y - my, r.b / 2.0, r.h / 2.0, radius));
    }

    /// Bild (gleich groß wie `r`) mit runden Ecken
    fn bild(&mut self, bild: &Icon, r: Rechteck, radius: f32, deck: f32) {
        if bild.breite <= 0 || deck <= 0.003 {
            return;
        }
        let (mx, my) = r.mitte();
        let (ox, oy) = (r.x.round() as i32, r.y.round() as i32);
        // Kreuz aus zwei Rechtecken, das sicher ganz innen liegt → dort direkt schreiben
        let (hb, hh) = (r.b / 2.0, r.h / 2.0);
        let eck = radius.min(hb).min(hh).max(0.0);
        let voll = deck >= 1.0;
        for by in 0..bild.hoehe {
            for bx in 0..bild.breite {
                let (x, y) = (ox + bx, oy + by);
                let (dx, dy) = ((x as f32 + 0.5 - mx).abs(), (y as f32 + 0.5 - my).abs());
                let innen = (dx <= hb - eck && dy <= hh - 0.51) || (dy <= hh - eck && dx <= hb - 0.51);
                if voll && innen && x >= 0 && y >= 0 && x < self.b && y < self.h {
                    let p = bild.pixel[(by * bild.breite + bx) as usize];
                    self.pixel[(y * self.b + x) as usize] = p | 0xFF00_0000;
                    continue;
                }
                let d = abstand_rund(x as f32 + 0.5 - mx, y as f32 + 0.5 - my, hb, hh, radius);
                let a = (0.5 - d).clamp(0.0, 1.0) * deck;
                if a <= 0.0 {
                    continue;
                }
                let p = bild.pixel[(by * bild.breite + bx) as usize];
                let c = [((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32];
                self.setze(x, y, c, a);
            }
        }
    }

    /// Text malen, auf `clip` (x von–bis) beschnitten, um `versatz` nach links geschoben.
    /// `blenden`: an abgeschnittenen Kanten weich ausblenden statt hart abschneiden.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        m: &TextMaske,
        x: f32,
        y: f32,
        clip: (f32, f32),
        versatz: f32,
        c: [f32; 3],
        deck: f32,
        blenden: bool,
    ) {
        let (x, y) = ((x - versatz).round() as i32, y.round() as i32);
        let fade = 14.0;
        for ty in 0..m.hoehe {
            for tx in 0..m.breite {
                let v = m.deckung[(ty * m.breite + tx) as usize];
                if v == 0 {
                    continue;
                }
                let sx = (x + tx) as f32 + 0.5;
                if sx < clip.0 || sx > clip.1 {
                    continue;
                }
                let mut a = v as f32 / 255.0 * deck;
                if blenden {
                    let links = if versatz > 0.5 { ((sx - clip.0) / fade).min(1.0) } else { 1.0 };
                    a *= links * ((clip.1 - sx) / fade).min(1.0);
                }
                self.setze(x + tx, y + ty, c, a);
            }
        }
    }

    fn play(&mut self, mx: f32, my: f32, g: f32, c: [f32; 3], deck: f32) {
        // Optisch mittig: Dreiecke wirken links-lastig → etwas nach rechts
        let (a, b, cc) = ((mx - g * 0.38, my - g * 0.5), (mx - g * 0.38, my + g * 0.5), (mx + g * 0.52, my));
        let r = Rechteck { x: mx - g, y: my - g, b: 2.0 * g, h: 2.0 * g };
        let rund = g * 0.08;
        self.form(r, c, deck, |x, y| abstand_dreieck((x, y), a, b, cc) - rund);
    }

    fn pause(&mut self, mx: f32, my: f32, g: f32, c: [f32; 3], deck: f32) {
        let (bb, hh) = (g * 0.3, g);
        for dx in [-g * 0.27, g * 0.27] {
            let r = Rechteck { x: mx + dx - bb / 2.0, y: my - hh / 2.0, b: bb, h: hh };
            self.rundrect(r, bb * 0.3, c, deck);
        }
    }

    /// Zurück / Weiter: Strich + Dreieck
    fn springen(&mut self, mx: f32, my: f32, g: f32, weiter: bool, c: [f32; 3], deck: f32) {
        let r0 = if weiter { 1.0 } else { -1.0 };
        let strich = Rechteck { x: mx + r0 * g * 0.55 - g * 0.11, y: my - g * 0.5, b: g * 0.22, h: g };
        self.rundrect(strich, g * 0.08, c, deck);
        let spitze = (mx + r0 * g * 0.45, my);
        let hinten = mx - r0 * g * 0.55;
        let (a, b) = ((hinten, my - g * 0.52), (hinten, my + g * 0.52));
        let r = Rechteck { x: mx - g, y: my - g, b: 2.0 * g, h: 2.0 * g };
        self.form(r, c, deck, |x, y| abstand_dreieck((x, y), a, b, spitze) - g * 0.06);
    }

    /// Linie entlang einer Kurve y = f(x) von x0 bis x1 (runde Enden, weiche Kanten).
    /// `oben`/`unten`: wie weit die Kurve höchstens ausschlägt.
    #[allow(clippy::too_many_arguments)]
    fn kurve(
        &mut self,
        x0: f32,
        x1: f32,
        oben: f32,
        unten: f32,
        f: impl Fn(f32) -> f32,
        dicke: f32,
        c: [f32; 3],
        deck: f32,
    ) {
        if x1 <= x0 || deck <= 0.003 {
            return;
        }
        let hd = dicke / 2.0;
        let r = Rechteck { x: x0 - dicke, y: oben - dicke, b: x1 - x0 + 2.0 * dicke, h: unten - oben + 2.0 * dicke };
        let ax = (r.x.floor() as i32 - 1).max(0);
        let ay = (r.y.floor() as i32 - 1).max(0);
        let ex = ((r.x + r.b).ceil() as i32 + 1).min(self.b);
        let ey = ((r.y + r.h).ceil() as i32 + 1).min(self.h);
        // Spaltenweise: Höhe und Steigung hängen nur von x ab → einmal je Spalte rechnen
        for x in ax..ex {
            let px = x as f32 + 0.5;
            let xc = px.clamp(x0, x1);
            let fy = f(xc);
            let auf_kurve = px == xc;
            let teiler = if auf_kurve {
                let steigung = (f(xc + 0.5) - f(xc - 0.5)).clamp(-50.0, 50.0);
                (1.0 + steigung * steigung).sqrt()
            } else {
                1.0
            };
            for y in ay..ey {
                let py = y as f32 + 0.5;
                let abstand = if auf_kurve {
                    (py - fy).abs() / teiler - hd
                } else {
                    (px - xc).hypot(py - fy) - hd // runde Kappe
                };
                let a = (0.5 - abstand).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.setze(x, y, c, a * deck);
                }
            }
        }
    }

    /// Fläche, deren Farbe/Deckkraft sich von Pixel zu Pixel ändert
    fn form_mit(
        &mut self,
        r: Rechteck,
        abstand: impl Fn(f32, f32) -> f32,
        farbe: impl Fn(f32, f32) -> ([f32; 3], f32),
    ) {
        let x0 = (r.x.floor() as i32 - 1).max(0);
        let y0 = (r.y.floor() as i32 - 1).max(0);
        let x1 = ((r.x + r.b).ceil() as i32 + 1).min(self.b);
        let y1 = ((r.y + r.h).ceil() as i32 + 1).min(self.h);
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let a = (0.5 - abstand(px, py)).clamp(0.0, 1.0);
                if a > 0.0 {
                    let (c, d) = farbe(px, py);
                    self.setze(x, y, c, a * d);
                }
            }
        }
    }

    /// Ring (Kreislinie)
    fn ring(&mut self, mx: f32, my: f32, radius: f32, dicke: f32, c: [f32; 3], deck: f32) {
        let aussen = radius + dicke;
        let r = Rechteck { x: mx - aussen, y: my - aussen, b: 2.0 * aussen, h: 2.0 * aussen };
        self.form(r, c, deck, |x, y| ((x - mx).hypot(y - my) - radius).abs() - dicke / 2.0);
    }

    pub fn kreis(&mut self, mx: f32, my: f32, radius: f32, c: [f32; 3], deck: f32) {
        let r = Rechteck { x: mx - radius, y: my - radius, b: 2.0 * radius, h: 2.0 * radius };
        self.rundrect(r, radius, c, deck);
    }

    /// Senkrechte Pille um (mx, my)
    fn pille(&mut self, mx: f32, my: f32, b: f32, h: f32, c: [f32; 3], deck: f32) {
        self.rundrect(Rechteck { x: mx - b / 2.0, y: my - h / 2.0, b, h }, b / 2.0, c, deck);
    }

    /// Wellenlinie von x0 bis x1 um die Mittellinie y (runde Enden). Die Höhe läuft an beiden
    /// Enden weich auf 0 aus, damit die Welle sauber an Anfang und Griff andockt.
    #[allow(clippy::too_many_arguments)]
    fn welle(
        &mut self,
        x0: f32,
        x1: f32,
        y: f32,
        hoehe: f32,
        laenge: f32,
        phase: f32,
        dicke: f32,
        c: [f32; 3],
        deck: f32,
    ) {
        if x1 <= x0 {
            return;
        }
        let k = std::f32::consts::TAU / laenge;
        let auslauf = laenge * 0.5;
        // Höhe läuft an beiden Enden weich aus
        let kurve = |x: f32| {
            let t = ((x - x0) / auslauf).min((x1 - x) / auslauf).clamp(0.0, 1.0);
            y + hoehe * t * t * (3.0 - 2.0 * t) * ((x - x0) * k - phase).sin()
        };
        let h = hoehe.abs();
        self.kurve(x0, x1, y - h, y + h, kurve, dicke, c, deck);
    }

    /// Notensymbol (Platzhalter ohne Cover)
    fn note(&mut self, r: Rechteck, c: [f32; 3], deck: f32) {
        let (mx, my) = r.mitte();
        let g = r.b * 0.3;
        // Kopf (schräge Ellipse ≈ Kreis), Hals, Fähnchen
        let kopf = (mx - g * 0.25, my + g * 0.42);
        let kr = g * 0.24;
        self.form(r, c, deck, |x, y| ((x - kopf.0) / 1.2).hypot(y - kopf.1) - kr);
        let hals = Rechteck { x: kopf.0 + kr * 1.05, y: my - g * 0.55, b: g * 0.1, h: g * 0.97 };
        self.rundrect(hals, g * 0.05, c, deck);
        let f = Rechteck { x: hals.x, y: hals.y, b: g * 0.42, h: g * 0.14 };
        self.rundrect(f, g * 0.07, c, deck);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lautstaerke_reiht_sich_dahinter_ein() {
        let unten = Rechteck { x: 600.0, y: 1000.0, b: 600.0, h: 64.0 };
        AUSSEN.with(|a| a.set(Some((1, Kante::Oben, 82.0))));
        let d = weiter_aussen(1, Kante::Oben, unten);
        assert_eq!((d.y, d.h), (918.0, 146.0)); // Dock + Player samt Lücke
        assert_eq!(weiter_aussen(1, Kante::Rechts, unten).y, unten.y); // andere Seite
        assert_eq!(weiter_aussen(2, Kante::Oben, unten).h, unten.h); // anderes Dock
        AUSSEN.with(|a| a.set(None));
    }

    use super::*;

    /// Malt Beispiel-Karten nach /tmp/player_*.raw (zum Anschauen; Schrift fehlt unter Linux)
    #[test]
    #[ignore]
    fn beispiel_bilder() {
        let looks: [([u8; 4], [u8; 4]); 3] = [
            ([25, 25, 30, 190], [255, 255, 255, 40]),
            ([245, 245, 248, 230], [0, 0, 0, 30]),
            ([12, 10, 30, 210], [140, 90, 255, 200]),
        ];
        for (n, (hg, rand)) in looks.iter().enumerate() {
            for (kante, rect) in [
                (Kante::Unten, Rechteck { x: 500.0, y: 1000.0, b: 500.0, h: 102.0 }),
                (Kante::Links, Rechteck { x: 0.0, y: 300.0, b: 102.0, h: 500.0 }),
            ] {
                let mut p = Player::neu(null_mut());
                let e = Einstellungen { hintergrund: *hg, rand: *rand, ..Default::default() };
                p.lage = Some(Lage {
                    dock: 1,
                    fenster: null_mut(),
                    rect,
                    kante,
                    s: 1.5,
                    deck: 1.0,
                    oben: true,
                    bereich: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
                    e,
                });
                let mut bild = Vec::new();
                for y in 0..120 {
                    for x in 0..120 {
                        let (r, g, b) = (230 - y * 3 / 4, 60 + x / 3, 90 + (x + y) / 4);
                        bild.push(0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32);
                    }
                }
                let cover = Arc::new(Icon { breite: 120, hoehe: 120, pixel: bild });
                let (f, a) = farben_aus(&cover);
                p.flaeche = f;
                p.akzent = a;
                p.cover = Some((cover.clone(), Icon { breite: 0, hoehe: 0, pixel: Vec::new() }));
                p.mit_cover = Feder::neu(1.0);
                p.pp = Feder::neu(1.0);
                p.knopf[1] = Feder::neu(1.0);
                p.leiste_hover = Feder::neu(1.0);
                p.stand = Some(Stand {
                    titel: "T".into(),
                    spielt: true,
                    position: 70.0,
                    dauer: 200.0,
                    kann_weiter: true,
                    kann_zurueck: true,
                    kann_springen: true,
                    cover: Some(cover),
                    ..Default::default()
                });
                p.cfg = Some(config::Player { dock: 1, seite: Kante::Rechts, immer: true, fortschritt: n as u8 });
                p.welle = Feder::neu(1.0);
                p.phase = 1.0;
                p.malen();
                let a = aufbau(p.lage.as_ref().unwrap(), kante != Kante::Unten);
                let name = format!("/tmp/player_{n}_{}_{}x{}.raw", kante != Kante::Unten, a.b.round(), a.h.round());
                let bytes: Vec<u8> = p.puffer.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::fs::write(name, bytes).unwrap();
            }
        }
    }

    /// Fortschritts-Film für alle Stile: Pause → Play → Pause. Bilder nach /tmp/stile/<stil>/
    #[test]
    #[ignore]
    fn stile_film() {
        for stil in 0..7u8 {
            let mut p = Player::neu(null_mut());
            let e = Einstellungen { hintergrund: [25, 25, 30, 190], rand: [255, 255, 255, 40], ..Default::default() };
            let rect = Rechteck { x: 500.0, y: 1000.0, b: 500.0, h: 102.0 };
            let bereich = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
            p.lage = Some(Lage {
                dock: 1,
                fenster: null_mut(),
                rect,
                kante: Kante::Unten,
                s: 1.5,
                deck: 1.0,
                oben: true,
                bereich,
                e,
            });
            p.cfg = Some(config::Player { dock: 1, seite: Kante::Rechts, immer: true, fortschritt: stil });
            p.stand = Some(Stand {
                titel: "T".into(),
                position: 70.0,
                dauer: 200.0,
                kann_weiter: true,
                kann_zurueck: true,
                kann_springen: true,
                ..Default::default()
            });
            p.akzent = [236.0, 64.0, 122.0];
            p.akzent_ziel = p.akzent;
            p.mit_cover = Feder::neu(1.0);
            p.cover = Some((
                Arc::new(Icon { breite: 2, hoehe: 2, pixel: vec![0xFF30_3040; 4] }),
                Icon { breite: 0, hoehe: 0, pixel: Vec::new() },
            ));
            let ordner = format!("/tmp/stile/{stil}");
            let _ = std::fs::create_dir_all(&ordner);
            let dt = 1.0 / 30.0;
            for f in 0..150 {
                let spielt = (12..100).contains(&f);
                if let Some(st) = p.stand.as_mut() {
                    st.spielt = spielt;
                    st.position = 70.0 + f as f64 * 0.25;
                }
                if spielt != p.lief {
                    p.lief = spielt;
                    p.spiel_wechsel = Instant::now();
                }
                let ziel = spielt as u8 as f32;
                p.dt = dt;
                p.welle.schritt(ziel, dt, if spielt { anim::POP } else { anim::ZOOM }, 0.002);
                p.belebt.schritt(ziel, dt, anim::SANFT, 0.004);
                p.blitz.schritt(0.0, dt, anim::SANFT, 0.01);
                p.pp.schritt(ziel, dt, anim::SANFT, 0.01);
                p.phase = (p.phase + dt * std::f32::consts::TAU * 0.8) % std::f32::consts::TAU;
                p.zeit += dt;
                // Spektrum-Staffelung braucht echte Zeit
                std::thread::sleep(std::time::Duration::from_millis(if stil == 3 { 33 } else { 0 }));
                p.malen();
                let a = aufbau(p.lage.as_ref().unwrap(), false);
                let bytes: Vec<u8> = p.puffer.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::fs::write(format!("{ordner}/{f:03}_{}x{}.raw", a.b.round(), a.h.round()), bytes).unwrap();
            }
        }
    }

    /// Pixel-Vergleich für Umbauten am Malen: fester Zustand, Rohbilder nach $PERF_DIR
    #[test]
    #[ignore]
    fn perf_bilder() {
        let ziel = std::env::var("PERF_DIR").unwrap_or_else(|_| "/tmp/perf_vorher".into());
        std::fs::create_dir_all(&ziel).unwrap();
        let schreib = |name: String, pixel: &[u32]| {
            let bytes: Vec<u8> = pixel.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(format!("{ziel}/{name}.raw"), bytes).unwrap();
        };
        let mut dauer = std::time::Duration::ZERO;
        for stil in 0..7u8 {
            for (n, (kante, s, rect, variante)) in [
                (Kante::Unten, 1.5, Rechteck { x: 500.0, y: 1000.0, b: 500.0, h: 102.0 }, 0),
                (Kante::Links, 1.25, Rechteck { x: 0.0, y: 300.0, b: 83.0, h: 500.0 }, 0),
                (Kante::Unten, 1.0, Rechteck { x: 500.0, y: 1000.0, b: 500.0, h: 83.3 }, 1),
                (Kante::Links, 2.0, Rechteck { x: 0.0, y: 300.0, b: 160.0, h: 500.0 }, 2),
            ]
            .into_iter()
            .enumerate()
            {
                let mut p = Player::neu(null_mut());
                let e =
                    Einstellungen { hintergrund: [25, 25, 30, 190], rand: [140, 90, 255, 200], ..Default::default() };
                let bereich = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
                p.lage = Some(Lage { dock: 1, fenster: null_mut(), rect, kante, s, deck: 1.0, oben: true, bereich, e });
                let bild: Vec<u32> =
                    (0..120u32 * 120).map(|i| 0xFF00_0000 | (i % 120) << 17 | (i / 120) << 9 | (i % 251)).collect();
                let cover = Arc::new(Icon { breite: 120, hoehe: 120, pixel: bild });
                if variante != 1 {
                    let (f, a) = farben_aus(&cover);
                    p.flaeche = f;
                    p.akzent = a;
                    p.cover = Some((cover.clone(), Icon { breite: 0, hoehe: 0, pixel: Vec::new() }));
                    p.mit_cover = Feder::neu(1.0);
                }
                if variante == 2 {
                    p.cover_alt = Some(crate::icons::verkleinern(&cover, 90));
                    p.wechsel = Feder::neu(0.4);
                    p.mit_cover = Feder::neu(0.6);
                }
                p.pp = Feder::neu(0.7);
                p.knopf[1] = Feder::neu(1.0);
                p.knopf[0] = Feder::neu(0.5);
                p.leiste_hover = Feder::neu(0.5);
                p.welle = Feder::neu(1.0);
                p.belebt = Feder::neu(1.0);
                p.blitz = Feder::neu(0.5);
                p.phase = 1.0;
                p.zeit = 0.7;
                p.lief = true;
                p.spiel_wechsel = Instant::now() - std::time::Duration::from_secs(100);
                p.stand = Some(Stand {
                    titel: "Titel".into(),
                    kuenstler: "K".into(),
                    position: 130.0,
                    dauer: 200.0,
                    kann_weiter: true,
                    kann_zurueck: true,
                    kann_springen: true,
                    ..Default::default()
                });
                p.cfg = Some(config::Player { dock: 1, seite: Kante::Rechts, immer: true, fortschritt: stil });
                p.malen();
                schreib(format!("player_{stil}_{n}_a"), &p.puffer);
                let start = Instant::now();
                for _ in 0..50 {
                    p.malen();
                }
                dauer += start.elapsed();
                schreib(format!("player_{stil}_{n}_b"), &p.puffer);
            }
        }
        println!("player: {dauer:?}");
        // Dock-Hintergrund, über buntem Untergrund
        let mut dauer = std::time::Duration::ZERO;
        for (n, (r, radius, rand, a)) in [
            (Rechteck { x: 10.3, y: 7.6, b: 700.0, h: 80.0 }, 20.0, 1.5, 190),
            (Rechteck { x: 2.0, y: 2.0, b: 90.0, h: 600.0 }, 45.0, 0.0, 255),
            (Rechteck { x: -5.5, y: 3.25, b: 300.0, h: 100.0 }, 4.0, 9.0, 255),
            (Rechteck { x: 20.5, y: 20.5, b: 41.0, h: 41.0 }, 100.0, 2.0, 90),
            (Rechteck { x: 20.0, y: 20.0, b: 6.0, h: 5.0 }, 2.0, 4.0, 200),
        ]
        .into_iter()
        .enumerate()
        {
            let grund: Vec<u32> = (0..800u32 * 640).map(|i| (i % 97) << 24 | (i % 89) << 16 | (i % 83)).collect();
            let mut pixel = grund.clone();
            let mut l = crate::render::Leinwand { pixel: &mut pixel, breite: 800, hoehe: 640 };
            let f = crate::render::Farbe { r: 25, g: 40, b: 60, a };
            let rf = crate::render::Farbe { r: 200, g: 100, b: 255, a: 120 };
            let start = Instant::now();
            for _ in 0..20 {
                l.pixel.copy_from_slice(&grund);
                l.abgerundet(r, radius, rand, f, rf);
            }
            dauer += start.elapsed();
            schreib(format!("dock_{n}"), l.pixel);
        }
        println!("dock: {dauer:?}");
    }

    #[test]
    fn kleines_cover_wird_genau_gross() {
        let klein = Icon { breite: 2, hoehe: 2, pixel: vec![0xFF00_0000, 0xFFFF_FFFF, 0xFF00_0000, 0xFFFF_FFFF] };
        let g = auf_groesse(&klein, 5);
        assert_eq!((g.breite, g.hoehe, g.pixel.len()), (5, 5, 25));
        assert_eq!(g.pixel[0], 0xFF00_0000);
        assert_eq!(g.pixel[4], 0xFFFF_FFFF);
        assert_eq!(auf_groesse(&Icon { breite: 8, hoehe: 8, pixel: vec![0; 64] }, 4).breite, 4);
    }

    #[test]
    fn zeiten() {
        assert_eq!(zeit_text(42.9), "0:42");
        assert_eq!(zeit_text(187.0), "3:07");
        assert_eq!(zeit_text(3753.0), "1:02:33");
    }

    #[test]
    fn flug_ums_dock_ohne_ueberlappen_und_im_bild() {
        // Dock unten am Rand, Karte quer: alle Seitenwechsel durchprobieren
        let bild = Rechteck { x: 0.0, y: 0.0, b: 2560.0, h: 1400.0 };
        let dock = Rechteck { x: 900.0, y: 1250.0, b: 760.0, h: 80.0 };
        let karte = (420.0, 100.0);
        let abstand = 15.0;
        let ruhe = |seite: &str| match seite {
            "oben" => (dock.x + dock.b / 2.0 - karte.0 / 2.0, dock.y - abstand - karte.1),
            "links" => (dock.x - abstand - karte.0, dock.y + dock.h - karte.1),
            _ => (dock.x + dock.b + abstand, dock.y + dock.h - karte.1),
        };
        for (a, b) in [("oben", "links"), ("links", "rechts"), ("rechts", "oben"), ("links", "oben")] {
            let (von, ziel) = (ruhe(a), ruhe(b));
            let (richtung, weg) = flug_richtung(von, ziel, dock, karte, abstand, bild);
            assert!(weg > 0.0);
            let start = flug_punkt(von, ziel, dock, karte, abstand, richtung, 0.0);
            let ende = flug_punkt(von, ziel, dock, karte, abstand, richtung, 1.0);
            assert!((start.0 - von.0).abs() < 0.5 && (start.1 - von.1).abs() < 0.5, "{a}→{b} Start {start:?}");
            assert!((ende.0 - ziel.0).abs() < 0.5 && (ende.1 - ziel.1).abs() < 0.5, "{a}→{b} Ende {ende:?}");
            for i in 1..40 {
                let (x, y) = flug_punkt(von, ziel, dock, karte, abstand, richtung, i as f32 / 40.0);
                let ueber_dock =
                    x < dock.x + dock.b && x + karte.0 > dock.x && y < dock.y + dock.h && y + karte.1 > dock.y;
                assert!(!ueber_dock, "{a}→{b} Schritt {i}: ({x}, {y}) auf dem Dock");
                assert!(y + karte.1 <= bild.h + 2.0, "{a}→{b} Schritt {i}: aus dem Bild ({y})");
            }
        }
    }

    /// Flugbahnen als Text nach /tmp/flug.txt (für die Vorschau)
    #[test]
    #[ignore]
    fn flug_vorschau() {
        let bild = Rechteck { x: 0.0, y: 0.0, b: 1600.0, h: 600.0 };
        let dock = Rechteck { x: 520.0, y: 500.0, b: 560.0, h: 70.0 };
        let karte = (330.0, 76.0);
        let abstand = 12.0;
        let ruhe = |seite: &str| match seite {
            "oben" => (dock.x + dock.b / 2.0 - karte.0 / 2.0, dock.y - abstand - karte.1),
            "links" => (dock.x - abstand - karte.0, dock.y + dock.h - karte.1),
            _ => (dock.x + dock.b + abstand, dock.y + dock.h - karte.1),
        };
        let mut text = String::new();
        for (a, b) in [("oben", "rechts"), ("rechts", "links"), ("links", "oben")] {
            let (von, ziel) = (ruhe(a), ruhe(b));
            let (richtung, weg) = flug_richtung(von, ziel, dock, karte, abstand, bild);
            let dauer = (0.36 + weg / 1700.0).clamp(0.42, 0.8);
            let n = (dauer * 60.0) as i32;
            for _ in 0..30 {
                text += &format!("{} {}\n", von.0, von.1);
            }
            for i in 0..=n {
                let (x, y) = flug_punkt(von, ziel, dock, karte, abstand, richtung, i as f32 / n as f32);
                text += &format!("{x} {y}\n");
            }
        }
        std::fs::write("/tmp/flug.txt", text).unwrap();
    }

    #[test]
    fn umlauf_punkt_und_weg_passen_zusammen() {
        let um = Umlauf::neu(Rechteck { x: 100.0, y: 100.0, b: 300.0, h: 50.0 }, (100.0, 40.0), 10.0);
        for i in 0..50 {
            let u = um.laenge() * i as f32 / 50.0;
            let zurueck = um.weg_zu(um.punkt(u));
            let d = (zurueck - u).abs().min(um.laenge() - (zurueck - u).abs());
            assert!(d < um.laenge() / 300.0, "u={u} → {zurueck}");
        }
    }

    #[test]
    fn lauftext_hin_und_zurueck() {
        assert_eq!(lauf_versatz(0.5, 100.0, 1.0), 0.0);
        let fahrt = 100.0 / 28.0;
        assert_eq!(lauf_versatz(1.2 + fahrt + 0.5, 100.0, 1.0), 100.0);
        assert!(lauf_versatz(2.4 + fahrt * 1.5, 100.0, 1.0) > 0.0);
    }

    #[test]
    fn dreieck_innen_aussen() {
        let (a, b, c) = ((0.0, 0.0), (10.0, 0.0), (0.0, 10.0));
        assert!(abstand_dreieck((2.0, 2.0), a, b, c) < 0.0);
        assert!(abstand_dreieck((9.0, 9.0), a, b, c) > 0.0);
    }
}
