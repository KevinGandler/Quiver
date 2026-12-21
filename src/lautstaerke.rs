// lautstaerke.rs — Lautstärke-Regler: eine kleine Karte, die wie der Musik-Player an einem Dock hängt.
//
// Lautsprecher-Knopf (stumm an/aus), Regler und Prozentzahl. Ziehen, Klicken oder Mausrad ändert
// die Lautstärke von Windows (ton.rs). Gemalt wird mit den Bausteinen des Players, und läuft dort
// etwas mit Cover, färbt sich diese Karte genauso ein.
//
// Ruht alles, passiert hier gar nichts: Windows meldet Änderungen von selbst.

use crate::anim::{self, Feder};
use crate::config::{self, Kante};
use crate::effekte::Effekt;
use crate::player::{self, abstand_dreieck, abstand_rund, glatt, helligkeit, mische3, Lage, Mal};
use crate::render::{self, Bild, Rechteck, WM_MOUSELEAVE};
use crate::schrift::{self, TextMaske};
use crate::tipp::Tipp;
use crate::ton::{Ton, WM_TON};
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::time::Instant;
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TIMER: usize = 1;
/// Ein Raster am Mausrad ändert so viel (wie bei Windows: 2 %)
const RAD_SCHRITT: f32 = 0.02;
/// Lücke zwischen Dock und Karte (Punkte) — wie beim Player
const ABSTAND: f32 = 10.0;
/// So lange bleibt die Zahl über dem Regler nach dem Mausrad stehen
const RAD_ZAHL: f32 = 0.9;

#[derive(Clone, Copy, PartialEq)]
enum Teil {
    Knopf,
    Regler,
}

/// Wo was auf der Karte sitzt (Pixel)
struct Aufbau {
    b: f32,
    h: f32,
    knopf: (f32, f32, f32), // Mitte x, Mitte y, Durchmesser
    regler: Rechteck,       // Bahn im Ruhezustand
    zahl: (f32, f32),       // Mitte der Prozentzahl
    zahl_px: f32,
}

struct Karte {
    fenster: HWND,
    cfg: Option<config::Lautstaerke>,
    lage: Option<Lage>,
    besitzer: HWND,
    oben: bool,
    ton: Option<Ton>,
    stand: Option<(f32, bool)>, // Lautstärke 0..1, stumm (None = kein Wiedergabegerät)
    sicht: Feder,
    bild: Option<Bild>,
    puffer: Vec<u32>,
    grund: Vec<u32>, // Karte ohne Inhalt
    grund_kennung: [u32; 7],
    zahl: Option<(String, u32, TextMaske)>, // Zwischenspeicher: Text, Größe×10 → Maske

    // Maus
    drin: bool,
    maus: (f32, f32),
    hover: Option<Teil>,
    gedrueckt: Option<Teil>,

    // Animation
    wert: Feder, // gezeigte Lautstärke 0..1
    stumm: Feder,
    knopf: Feder, // Hover 0..1
    druck: Feder,
    regler: Feder, // Hover/Ziehen 0..1
    platz: f32,
    letztes: Instant,
    fluessig: bool,
    nachsehen: u8, // wie oft schon auf ein noch unsichtbares Dock gewartet

    // Zahl über dem Regler (beim Ziehen und kurz nach dem Mausrad) — das Namensschild vom Dock
    tipp: Option<Tipp>,
    griff: Rechteck, // wo der Regler-Griff gerade sitzt (auf der Karte)
    rad_bis: Option<Instant>,
    schild: Effekt, // wie Namensschilder erscheinen (Einstellung "Animationen")

    // Umzug auf eine andere Seite: wie der Player ums Dock herumfliegen
    seite_alt: Option<(Kante, Kante)>,
    flug: Option<player::Flug>,
    pos: (f32, f32),
}

/// Was der Player und das Dock über diese Karte wissen müssen
#[derive(Clone, Copy)]
struct Aussen {
    dock: u32,
    seite: Kante,
    rect: Rechteck,
    platz: f32, // wie viel sie auf ihrer Seite gerade belegt (samt Lücke, wächst beim Erscheinen)
}

thread_local! {
    static KARTE: RefCell<Option<Karte>> = const { RefCell::new(None) };
    static AUSSEN: Cell<Option<Aussen>> = const { Cell::new(None) };
    /// (Dock, Platz): so weit soll das Dock vom Rand wegrücken
    static PLATZ: Cell<(u32, f32)> = const { Cell::new((0, 0.0)) };
}

fn mit<T>(f: impl FnOnce(&mut Karte) -> T) -> Option<T> {
    KARTE.with(|k| k.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Wo die Karte gerade sichtbar ist (an welchem Dock, wo auf dem Bildschirm)
pub fn karten_lage() -> Option<(u32, Rechteck)> {
    AUSSEN.get().map(|a| (a.dock, a.rect))
}

/// Wie weit das Dock nach innen rücken soll, damit die Karte zwischen Dock und Rand passt
pub fn rand_platz(dock: u32) -> f32 {
    let (d, platz) = PLATZ.get();
    if d == dock {
        platz
    } else {
        0.0
    }
}

/// Für main.rs: braucht die Karte gerade flüssige Bilder?
pub fn braucht_bild() -> bool {
    mit(|k| k.fluessig).unwrap_or(false)
}

/// Für main.rs: ein Bild
pub fn bild() {
    mit(|k| k.fluessig && k.takt());
}

/// Gleich das nächste Bild malen
pub fn wecken() {
    mit(|k| k.fluessig = k.cfg.is_some() || k.sicht.wert > 0.0);
}

pub fn klasse_anmelden() {
    render::klasse_anmelden(w!("QuiverLautstaerke"), Some(fenster_proc));
}

/// Nach dem (Neu-)Laden der Config: Karte an, aus oder an ein anderes Dock
pub fn einrichten(cfg: Option<config::Lautstaerke>, schild: Effekt) {
    if cfg.is_some() && KARTE.with(|k| k.borrow().is_none()) {
        let fenster = player::karten_fenster(w!("QuiverLautstaerke"));
        if fenster.is_null() {
            return;
        }
        KARTE.with(|k| *k.borrow_mut() = Some(Karte::neu(fenster)));
    }
    mit(|k| {
        if k.cfg.as_ref().map(|c| c.dock) != cfg.as_ref().map(|c| c.dock) {
            k.lage = None; // anderes Dock → auf dessen Meldung warten
                           // Vom alten Dock lösen: Wird es gelöscht, nähme Windows unser Fenster sonst mit
            k.besitzer = null_mut();
            unsafe {
                SetWindowLongPtrW(k.fenster, GWLP_HWNDPARENT, 0);
            }
            // Das alte Dock darf wieder an den Rand
            k.platz = 0.0;
            PLATZ.set((0, 0.0));
        }
        k.cfg = cfg;
        k.schild = schild;
        if k.cfg.is_some() && k.ton.is_none() {
            k.ton = Ton::neu(k.fenster);
            k.lesen();
            k.wert = Feder::neu(k.stand.map_or(0.0, |s| s.0));
        }
        k.fluessig = true;
    });
}

/// Hängt die Karte an diesem Dock?
pub fn gehoert(dock: u32) -> bool {
    mit(|k| k.cfg.as_ref().is_some_and(|c| c.dock == dock)).unwrap_or(false)
}

/// Ist die Maus gerade auf der Karte dieses Docks? (dann fährt ein Auto-Ausblenden-Dock nicht weg)
pub fn maus_drauf(dock: u32) -> bool {
    mit(|k| (k.drin || k.gedrueckt.is_some()) && k.lage.as_ref().is_some_and(|l| l.dock == dock)).unwrap_or(false)
}

/// Das Dock meldet, wo es gerade ist
pub fn dock_lage(lage: Lage) {
    mit(|k| {
        if !k.cfg.as_ref().is_some_and(|c| c.dock == lage.dock) {
            return;
        }
        // Fenster weg? (Explorer-Neustart nimmt Docks auf dem Desktop samt Karte mit) → neues
        if unsafe { IsWindow(k.fenster) } == 0 {
            k.fenster = player::karten_fenster(w!("QuiverLautstaerke"));
            k.besitzer = null_mut();
            if let Some(t) = k.ton.take() {
                t.schliessen(); // meldet sonst ans alte Fenster
            }
            k.ton = Ton::neu(k.fenster);
            k.lesen();
        }
        k.lage = Some(lage);
        k.nachsehen = 0;
        // Gleich mitwandern, das Bild malt der eigene Takt
        if k.bild.is_some() && k.sicht.wert > 0.0 {
            k.hinstellen();
        }
        k.fluessig = true;
    });
}

unsafe extern "system" fn fenster_proc(fenster: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = (l & 0xFFFF) as i16 as f32;
    let y = ((l >> 16) & 0xFFFF) as i16 as f32;
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_TON => {
            mit(|k| {
                if w == 1 {
                    if let Some(t) = k.ton.as_mut() {
                        t.geraet_holen();
                    }
                }
                k.lesen();
                k.fluessig = true;
            });
        }
        WM_TIMER if w == TIMER => {
            mit(|k| k.fluessig = true);
            KillTimer(fenster, TIMER);
        }
        WM_MOUSEMOVE => {
            mit(|k| {
                if !k.drin {
                    k.drin = true;
                    render::maus_verlassen_melden(fenster);
                }
                k.maus = (x, y);
                k.hover = k.teil_bei(k.maus);
                if k.gedrueckt == Some(Teil::Regler) {
                    k.einstellen(k.anteil());
                }
                k.fluessig = true;
            });
        }
        WM_MOUSELEAVE => {
            mit(|k| {
                k.drin = false;
                k.hover = None;
                k.fluessig = true;
            });
        }
        WM_SETCURSOR if mit(|k| k.hover.is_some()).unwrap_or(false) => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_LBUTTONDOWN => {
            let fangen = mit(|k| {
                k.maus = (x, y);
                k.hover = k.teil_bei(k.maus);
                k.gedrueckt = k.hover;
                if k.hover == Some(Teil::Regler) {
                    k.einstellen(k.anteil());
                }
                k.fluessig = true;
                k.gedrueckt.is_some()
            });
            if fangen == Some(true) {
                SetCapture(fenster);
            }
        }
        WM_LBUTTONUP => {
            mit(|k| {
                let teil = k.gedrueckt.take();
                if teil == Some(Teil::Knopf) && k.teil_bei((x, y)) == teil {
                    k.stumm_umschalten();
                }
                k.fluessig = true;
            });
            ReleaseCapture();
        }
        // Ziehen abgebrochen (z. B. UAC-Fenster) → nicht hängen bleiben
        WM_CAPTURECHANGED => {
            mit(|k| k.gedrueckt = None);
        }
        WM_MOUSEWHEEL => {
            let raster = ((w >> 16) & 0xFFFF) as u16 as i16 as f32 / WHEEL_DELTA as f32;
            mit(|k| {
                if let Some((wert, _)) = k.stand {
                    k.einstellen(wert + raster * RAD_SCHRITT);
                    k.rad_bis = Some(Instant::now() + std::time::Duration::from_secs_f32(RAD_ZAHL));
                    k.fluessig = true;
                }
            });
        }
        _ => return DefWindowProcW(fenster, msg, w, l),
    }
    0
}

impl Karte {
    fn neu(fenster: HWND) -> Karte {
        Karte {
            fenster,
            cfg: None,
            lage: None,
            besitzer: null_mut(),
            oben: false,
            ton: None,
            stand: None,
            sicht: Feder::neu(0.0),
            bild: None,
            puffer: Vec::new(),
            grund: Vec::new(),
            grund_kennung: [0; 7],
            zahl: None,
            drin: false,
            maus: (0.0, 0.0),
            hover: None,
            gedrueckt: None,
            wert: Feder::neu(0.0),
            stumm: Feder::neu(0.0),
            knopf: Feder::neu(0.0),
            druck: Feder::neu(0.0),
            regler: Feder::neu(0.0),
            platz: 0.0,
            letztes: Instant::now(),
            fluessig: false,
            nachsehen: 0,
            tipp: None,
            griff: Rechteck::default(),
            rad_bis: None,
            schild: Effekt::default(),
            seite_alt: None,
            flug: None,
            pos: (0.0, 0.0),
        }
    }

    // ── Lautstärke ─────────────────────────────────────────

    fn lesen(&mut self) {
        // Beim Ziehen gilt die Maus — verspätete Meldungen würden den Regler zurückzucken lassen
        if self.gedrueckt != Some(Teil::Regler) {
            self.stand = self.ton.as_ref().and_then(|t| t.lesen());
        }
    }

    /// Neue Lautstärke. Lauter oder leiser stellen hebt "stumm" auf (wie bei Windows).
    fn einstellen(&mut self, wert: f32) {
        let (Some(ton), Some((_, stumm))) = (&self.ton, self.stand) else { return };
        let wert = wert.clamp(0.0, 1.0);
        ton.setzen(wert);
        if stumm {
            ton.stumm_setzen(false);
        }
        self.stand = Some((wert, false));
    }

    fn stumm_umschalten(&mut self) {
        if let (Some(ton), Some((_, stumm))) = (&self.ton, self.stand.as_mut()) {
            *stumm = !*stumm;
            ton.stumm_setzen(*stumm);
        }
    }

    // ── Maus ───────────────────────────────────────────────

    fn teil_bei(&self, (x, y): (f32, f32)) -> Option<Teil> {
        self.stand?;
        let a = self.aufbau()?;
        let s = self.lage.as_ref()?.s;
        let (mx, my, d) = a.knopf;
        if (x - mx).hypot(y - my) <= d / 2.0 + 2.0 * s {
            return Some(Teil::Knopf);
        }
        // Großzügig greifbar: die ganze Dicke der Karte zählt
        let r = a.regler;
        let (dx, dy) = if self.hoch() { (a.b, 8.0 * s) } else { (8.0 * s, a.h) };
        (x >= r.x - dx && x <= r.x + r.b + dx && y >= r.y - dy && y <= r.y + r.h + dy).then_some(Teil::Regler)
    }

    /// Lautstärke an der Mausposition
    fn anteil(&self) -> f32 {
        let Some(a) = self.aufbau() else { return 0.0 };
        let r = a.regler;
        if self.hoch() {
            1.0 - (self.maus.1 - r.y) / r.h.max(1.0)
        } else {
            (self.maus.0 - r.x) / r.b.max(1.0)
        }
    }

    // ── Ablauf ─────────────────────────────────────────────

    fn hoch(&self) -> bool {
        self.lage.as_ref().is_some_and(|l| !l.kante.waagrecht())
    }

    fn aufbau(&self) -> Option<Aufbau> {
        let prozent = self.cfg.as_ref().is_none_or(|c| c.prozent);
        self.lage.as_ref().map(|l| aufbau(l, prozent))
    }

    /// Ein Schritt: Federn bewegen, malen, Fenster setzen. Gibt `true` zurück, solange die Karte
    /// erscheint, verschwindet oder wandert (dann muss der Player nachrücken).
    fn takt(&mut self) -> bool {
        let jetzt = Instant::now();
        let dt = jetzt.duration_since(self.letztes).as_secs_f32().clamp(0.0, 0.05);
        self.letztes = jetzt;

        let dock_da = self.lage.as_ref().is_some_and(|l| unsafe { IsWindowVisible(l.fenster) != 0 } && l.deck > 0.02);
        let soll = self.cfg.is_some() && dock_da;
        self.platz_melden(soll);
        let kommt = self.sicht.schritt(soll as u8 as f32, dt, anim::SANFT, 0.004);
        if !soll && self.sicht.wert <= 0.0 {
            // Ganz weg: Fenster verstecken, Speicher frei, schlafen (das Dock weckt uns wieder)
            unsafe {
                ShowWindow(self.fenster, SW_HIDE);
                // Dock will sichtbar sein, sein Fenster ist es aber noch nicht (Start) → kurz nochmal
                // nachsehen, höchstens 3 s lang. Ein ausgeblendetes Dock meldet sich selbst wieder.
                if self.cfg.is_some() && self.lage.as_ref().is_some_and(|l| l.deck > 0.02) && self.nachsehen < 10 {
                    self.nachsehen += 1;
                    SetTimer(self.fenster, TIMER, 300, None);
                }
            }
            self.bild = None;
            self.grund = Vec::new();
            self.puffer = Vec::new();
            self.zahl = None;
            self.tipp = None;
            self.flug = None;
            self.seite_alt = None; // neu erscheinen = nicht hinfliegen
            if self.cfg.is_none() {
                if let Some(t) = self.ton.take() {
                    t.schliessen(); // Windows muss nichts mehr melden
                }
            }
            self.fluessig = false;
            return AUSSEN.take().is_some();
        }

        let (wert, stumm) = self.stand.unwrap_or((0.0, true));
        let zieht = self.gedrueckt == Some(Teil::Regler);
        let mut bewegt = kommt;
        if zieht {
            self.wert = Feder::neu(wert); // klebt an der Maus
        } else {
            bewegt |= self.wert.schritt(wert, dt, anim::POSITION, 0.0015);
        }
        bewegt |= self.stumm.schritt(stumm as u8 as f32, dt, anim::ZOOM, 0.01);
        bewegt |= self.knopf.schritt((self.hover == Some(Teil::Knopf)) as u8 as f32, dt, anim::ZOOM, 0.01);
        let druck = self.gedrueckt == Some(Teil::Knopf) && self.hover == self.gedrueckt;
        bewegt |= self.druck.schritt(druck as u8 as f32, dt, anim::DRUCK, 0.01);
        let regler = self.hover == Some(Teil::Regler) || zieht;
        bewegt |= self.regler.schritt(regler as u8 as f32, dt, anim::ZOOM, 0.01);

        self.malen();
        let vorher = AUSSEN.get().map(|a| (a.seite, a.platz));
        bewegt |= self.hinstellen();
        bewegt |= self.zahl_schild(dt);
        self.fluessig = bewegt;
        kommt || vorher != AUSSEN.get().map(|a| (a.seite, a.platz))
    }

    /// Sitzt die Karte zwischen Dock und Bildschirmrand, rückt das Dock nach innen
    fn platz_melden(&mut self, soll: bool) {
        let platz = match (&self.lage, &self.cfg, self.aufbau()) {
            (Some(l), Some(c), Some(a)) if soll && c.seite == l.kante => {
                (if self.hoch() { a.b } else { a.h }) + (ABSTAND + 2.0) * l.s
            }
            _ => 0.0,
        };
        if (platz - self.platz).abs() > 0.5 {
            self.platz = platz;
            if let Some(lage) = &self.lage {
                PLATZ.set((lage.dock, platz));
                unsafe {
                    PostMessageW(lage.fenster, crate::dock::WM_PLATZ, 0, 0);
                }
            }
        }
    }

    /// Karte an ihren Platz setzen. Gibt `true` zurück, solange sie zu einer anderen Seite fliegt.
    fn hinstellen(&mut self) -> bool {
        let (Some(lage), Some(bild), Some(c)) = (&self.lage, &self.bild, &self.cfg) else { return false };
        let groesse = (bild.breite as f32, bild.hoehe as f32);
        let sicht = self.sicht.wert.clamp(0.0, 1.0);
        let abstand = ABSTAND * lage.s;
        // Hängt der Player auf derselben Seite, sitzt die Lautstärke dahinter (weiter außen)
        let anker = player::weiter_aussen(lage.dock, c.seite, lage.rect);
        let platz = player::neben(lage.kante, c.seite, anker, groesse, abstand);
        let (mut x, mut y) = player::hereingleiten(platz, c.seite, sicht, groesse, &lage.bereich, lage.s);

        // Andere Seite gewählt? Nicht springen, sondern wie der Player ums Dock herum hingleiten
        let ziel = (x, y);
        let schluessel = (lage.kante, c.seite);
        if self.seite_alt.is_some_and(|alt| alt != schluessel) && sicht > 0.3 {
            let r = &lage.bereich;
            let bildschirm = Rechteck {
                x: r.left as f32,
                y: r.top as f32,
                b: (r.right - r.left) as f32,
                h: (r.bottom - r.top) as f32,
            };
            let (richtung, weg) = player::flug_richtung(self.pos, ziel, lage.rect, groesse, abstand, bildschirm);
            let dauer = (0.36 + weg / (1700.0 * lage.s)).clamp(0.42, 0.8); // wie beim Player
            self.flug = Some(player::Flug { von: self.pos, start: Instant::now(), richtung, dauer });
        }
        self.seite_alt = Some(schluessel);
        if let Some(f) = &self.flug {
            let t = f.start.elapsed().as_secs_f32() / f.dauer;
            if t >= 1.0 {
                self.flug = None;
            } else {
                (x, y) = player::flug_punkt(f.von, ziel, lage.rect, groesse, abstand, f.richtung, t);
            }
        }
        self.pos = (x, y);
        let laengs = if matches!(c.seite, Kante::Links | Kante::Rechts) { groesse.0 } else { groesse.1 };
        AUSSEN.set(Some(Aussen {
            dock: lage.dock,
            seite: c.seite,
            rect: Rechteck { x, y, b: groesse.0, h: groesse.1 },
            platz: (laengs + ABSTAND * lage.s) * sicht,
        }));
        let deck = (sicht * lage.deck).clamp(0.0, 1.0);
        player::hinstellen(self.fenster, &mut self.besitzer, &mut self.oben, lage, bild, (x, y), deck);
        self.flug.is_some()
    }

    /// Beim Ziehen und kurz nach dem Mausrad: Zahl als Namensschild über dem Griff (nur wenn
    /// "Prozentzahl" an ist). Gibt `true` zurück, solange sich etwas bewegt.
    fn zahl_schild(&mut self, dt: f32) -> bool {
        let Some(lage) = &self.lage else { return false };
        let rad = self.rad_bis.is_some_and(|bis| Instant::now() < bis);
        if !rad {
            self.rad_bis = None;
        }
        let prozent = self.cfg.as_ref().is_some_and(|c| c.prozent);
        let zeigen = prozent && self.stand.is_some() && (self.gedrueckt == Some(Teil::Regler) || rad);
        if zeigen {
            let (x, y) = self.pos;
            let anker = Rechteck { x: x + self.griff.x, y: y + self.griff.y, ..self.griff };
            let text = format!("{} %", (self.wert.wert.clamp(0.0, 1.0) * 100.0).round() as i32);
            let stil = crate::dock::Stil::von(&lage.e);
            self.tipp.get_or_insert_with(Tipp::neu).zeige(&text, anker, lage.kante, lage.s, &stil);
        } else if let Some(t) = self.tipp.as_mut() {
            t.verstecke();
        }
        let bewegt = self.tipp.as_mut().is_some_and(|t| t.schritt(dt, lage.s, &lage.bereich, &self.schild));
        if !zeigen && !bewegt {
            self.tipp = None; // ganz weg → Fenster und Speicher frei
        }
        bewegt || rad
    }

    // ── Malen ──────────────────────────────────────────────

    fn malen(&mut self) {
        let (Some(lage), Some(a)) = (&self.lage, self.aufbau()) else { return };
        let (hoch, s) = (self.hoch(), lage.s);
        let (bb, hh) = (a.b.round() as i32, a.h.round() as i32);
        let stil = crate::dock::Stil::von(&lage.e);
        let dunkel = stil.schrift.r > 128; // weiße Schrift = dunkle Karte
        let schrift_farbe = [stil.schrift.r as f32, stil.schrift.g as f32, stil.schrift.b as f32];
        let radius = (lage.e.ecken_radius * s).min(a.b.min(a.h) / 2.0);
        let rand_breite = lage.e.rand_breite * s;
        let (hg, rand) = (lage.e.hintergrund, lage.e.rand);

        // Farben: wie das Dock — oder wie der Player, wenn der gerade ein Cover zeigt
        let ohne = player::standard_akzent(&stil);
        let (flaeche, akzent, mc) = match player::cover_farben() {
            Some((f, akzent, mc)) => (f, mische3(ohne, akzent, mc), mc),
            None => ([[0.0; 3]; 16], ohne, 0.0),
        };

        // 1) Karte (nur neu, wenn sich Farben oder Größe ändern)
        let kennung = [
            (bb as u32) << 16 | hh as u32,
            u32::from_le_bytes(hg),
            u32::from_le_bytes(rand),
            ((radius * 10.0) as u32) << 16 | (rand_breite * 10.0) as u32,
            (mc * 1000.0) as u32,
            flaeche.iter().flatten().fold(0u32, |h, v| h.wrapping_mul(31).wrapping_add(*v as u32)),
            dunkel as u32,
        ];
        if self.grund_kennung != kennung || self.grund.len() != (bb * hh) as usize {
            self.grund_kennung = kennung;
            self.grund = player::karte(bb, hh, radius, rand_breite, hg, rand, &flaeche, mc, dunkel, hoch);
        }
        let mut puffer = std::mem::take(&mut self.puffer);
        puffer.clear();
        puffer.extend_from_slice(&self.grund);
        let mut l = Mal { pixel: &mut puffer, b: bb, h: hh };

        let da = if self.stand.is_some() { 1.0 } else { 0.35 };
        let wert = self.wert.wert.clamp(0.0, 1.0);
        let stumm = self.stumm.wert.clamp(0.0, 1.0);
        let an = self.regler.wert;

        // 2) Regler: Bahn, gefüllter Teil, Griff (dicker, wenn die Maus dran ist)
        let r = a.regler;
        let dicke = (4.0 + 2.0 * an) * s;
        let fuell_farbe = mische3(akzent, schrift_farbe, stumm);
        let fuell_deck = da * (1.0 - 0.65 * stumm);
        let (mx, my) = r.mitte();
        let bahn = if hoch {
            Rechteck { x: mx - dicke / 2.0, b: dicke, ..r }
        } else {
            Rechteck { y: my - dicke / 2.0, h: dicke, ..r }
        };
        l.rundrect(bahn, dicke / 2.0, schrift_farbe, 0.16);
        let (gx, gy) = if hoch { (mx, r.y + r.h * (1.0 - wert)) } else { (r.x + r.b * wert, my) };
        let voll = if hoch { Rechteck { y: gy, h: r.y + r.h - gy, ..bahn } } else { Rechteck { b: gx - r.x, ..bahn } };
        if voll.b.min(voll.h) >= 1.0 {
            l.rundrect(voll, dicke / 2.0, fuell_farbe, fuell_deck);
        }
        let (lang, breit) = ((14.0 + 3.0 * an) * s, (4.0 + 1.0 * an) * s);
        let (gb, gh) = if hoch { (lang, breit) } else { (breit, lang) };
        let griff = Rechteck { x: gx - gb / 2.0, y: gy - gh / 2.0, b: gb, h: gh };
        self.griff = griff;
        l.rundrect(griff.vergroessert(s), breit / 2.0 + s, [0.0; 3], 0.15 * da);
        l.rundrect(griff, breit / 2.0, mische3(fuell_farbe, schrift_farbe, 0.15), da * (1.0 - 0.45 * stumm));

        // 3) Lautsprecher-Knopf: rund in der Akzentfarbe wie Play, stumm nur noch ein Hauch davon
        let (kx, ky, d) = a.knopf;
        let d = d * (1.0 + 0.06 * self.knopf.wert - 0.1 * self.druck.wert);
        let kreis = Rechteck { x: kx - d / 2.0, y: ky - d / 2.0, b: d, h: d };
        let voll = da * (1.0 - stumm);
        for j in 0..3 {
            let um = (j as f32 + 1.0) * 1.2 * s;
            let schatten = Rechteck { y: kreis.y + um * 0.7, ..kreis.vergroessert(um * 0.5) };
            l.rundrect(schatten, schatten.b / 2.0, [0.0; 3], 0.06 * voll);
        }
        l.rundrect(kreis, d / 2.0, schrift_farbe, 0.12 * stumm + 0.08 * self.knopf.wert * stumm);
        l.rundrect(kreis, d / 2.0, akzent, voll);
        l.rundrect(kreis, d / 2.0, [255.0; 3], 0.12 * self.knopf.wert * (1.0 - stumm));
        let auf_akzent = if helligkeit(akzent) > 150.0 { [20.0, 20.0, 26.0] } else { [255.0; 3] };
        lautsprecher(&mut l, kx, ky, d * 0.58, wert, stumm, mische3(auf_akzent, schrift_farbe, stumm), da);

        // 4) Zahl
        if self.cfg.as_ref().is_some_and(|c| c.prozent) {
            let text = if self.stand.is_some() { format!("{}", (wert * 100.0).round() as i32) } else { "–".into() };
            let px = (a.zahl_px * 10.0) as u32;
            if !self.zahl.as_ref().is_some_and(|(t, p, _)| *t == text && *p == px) {
                let maske = schrift::maske(&text, a.zahl_px, 600);
                self.zahl = Some((text, px, maske));
            }
            if let Some((_, _, m)) = &self.zahl {
                let (x, y) = (a.zahl.0 - m.breite as f32 / 2.0, a.zahl.1 - m.hoehe as f32 / 2.0);
                l.text(m, x, y, (0.0, a.b), 0.0, schrift_farbe, 0.9 - 0.45 * stumm, false);
            }
        }

        Bild::fuellen(&mut self.bild, bb, hh, &puffer);
        self.puffer = puffer;
    }
}

/// Größe und Aufteilung: quer an Docks oben/unten, hoch an Docks links/rechts. So dick wie das Dock
/// (in Grenzen), damit beides zusammen wie aus einem Guss wirkt.
fn aufbau(lage: &Lage, prozent: bool) -> Aufbau {
    let s = lage.s;
    let quer = lage.kante.waagrecht();
    let dicke = (if quer { lage.rect.h } else { lage.rect.b }).clamp(44.0 * s, 64.0 * s);
    let (rand, knopf, bahn) = (0.17 * dicke, 0.62 * dicke, 112.0 * s);
    let luecke = 0.24 * dicke;
    let zahl_px = 12.5 * s * (dicke / (52.0 * s)).sqrt();
    let mitte = dicke / 2.0;
    let anfang = rand + knopf + luecke; // hier beginnt die Bahn
    if quer {
        let zahl_b = if prozent { 0.18 * dicke + zahl_px * 2.0 } else { 0.0 };
        let b = anfang + bahn + zahl_b + luecke;
        Aufbau {
            b,
            h: dicke,
            knopf: (rand + knopf / 2.0, mitte, knopf),
            regler: Rechteck { x: anfang, y: mitte - 2.0 * s, b: bahn, h: 4.0 * s },
            zahl: (anfang + bahn + 0.18 * dicke + zahl_px, mitte),
            zahl_px,
        }
    } else {
        // Knopf unten, Bahn darüber, Zahl ganz oben
        let kopf = if prozent { rand + zahl_px * 1.3 + 0.18 * dicke } else { luecke };
        let h = kopf + bahn + luecke + knopf + rand;
        Aufbau {
            b: dicke,
            h,
            knopf: (mitte, h - rand - knopf / 2.0, knopf),
            regler: Rechteck { x: mitte - 2.0 * s, y: kopf, b: 4.0 * s, h: bahn },
            zahl: (mitte, rand + zahl_px * 0.65),
            zahl_px,
        }
    }
}

/// Lautsprecher um (mx, my), ca. `g` breit. Je lauter, desto mehr Schallwellen — stumm: ein Strich quer durch.
#[allow(clippy::too_many_arguments)]
fn lautsprecher(l: &mut Mal, mx: f32, my: f32, g: f32, wert: f32, stumm: f32, c: [f32; 3], deck: f32) {
    let feld = Rechteck { x: mx - g, y: my - g, b: 2.0 * g, h: 2.0 * g };
    let x0 = mx - 0.08 * g; // rechte Kante der Membran
                            // Korpus: Kästchen + Trichter in einem Zug, damit nichts doppelt gemalt wird
    let kasten = |x: f32, y: f32| abstand_rund(x - (x0 - 0.2 * g), y - my, 0.16 * g, 0.17 * g, 0.05 * g);
    let trichter = |x: f32, y: f32| {
        abstand_dreieck((x, y), (x0 - 0.26 * g, my), (x0, my - 0.34 * g), (x0, my + 0.34 * g)) - 0.04 * g
    };
    // Schallwellen: Bögen mit runden Enden
    let bogen = |x: f32, y: f32, radius: f32| {
        let (dx, dy) = (x - x0, (y - my).abs());
        let oeffnung = 0.8f32; // halber Winkel
        let d = if dy.atan2(dx) <= oeffnung {
            (dx.hypot(dy) - radius).abs()
        } else {
            (dx - radius * oeffnung.cos()).hypot(dy - radius * oeffnung.sin())
        };
        d - 0.055 * g
    };
    l.form(feld, c, deck, |x, y| kasten(x, y).min(trichter(x, y)));
    for (radius, ab) in [(0.24, 0.0), (0.46, 0.45)] {
        let da = glatt((wert - ab) / 0.12) * (1.0 - stumm);
        l.form(feld, c, deck * da, |x, y| bogen(x, y, radius * g));
    }
    if stumm > 0.01 {
        // Kleines Kreuz rechts daneben, wächst beim Stummschalten auf
        let (kx, arm) = (mx + 0.32 * g, 0.15 * g * stumm);
        let strich = |x: f32, y: f32, r: f32| {
            let (dx, dy) = (x - kx, (y - my) * r);
            let t = ((dx + dy) / 2.0).clamp(-arm, arm);
            (dx - t).hypot(dy - t) - 0.055 * g
        };
        l.form(feld, c, deck * stumm, |x, y| strich(x, y, 1.0).min(strich(x, y, -1.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Einstellungen;
    use windows_sys::Win32::Foundation::RECT;

    fn lage(kante: Kante, rect: Rechteck, e: Einstellungen) -> Lage {
        let bereich = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        Lage { dock: 1, fenster: null_mut(), rect, kante, s: 1.0, deck: 1.0, oben: true, bereich, e }
    }

    const UNTEN: Rechteck = Rechteck { x: 700.0, y: 1000.0, b: 500.0, h: 64.0 };
    const LINKS: Rechteck = Rechteck { x: 10.0, y: 300.0, b: 64.0, h: 500.0 };

    #[test]
    fn alles_passt_auf_die_karte() {
        for (kante, rect) in [(Kante::Unten, UNTEN), (Kante::Links, LINKS)] {
            for prozent in [true, false] {
                let a = aufbau(&lage(kante, rect, Einstellungen::default()), prozent);
                let (x, y, d) = a.knopf;
                assert!(x - d / 2.0 > 0.0 && x + d / 2.0 < a.b && y - d / 2.0 > 0.0 && y + d / 2.0 < a.h);
                let r = a.regler;
                assert!(r.x > 0.0 && r.x + r.b < a.b && r.y > 0.0 && r.y + r.h < a.h);
                // Knopf und Regler überdecken sich nicht
                assert!(if kante.waagrecht() { r.x > x + d / 2.0 } else { r.y + r.h < y - d / 2.0 });
            }
        }
    }

    #[test]
    fn maus_trifft_die_richtige_lautstaerke() {
        for (kante, rect) in [(Kante::Unten, UNTEN), (Kante::Links, LINKS)] {
            let mut k = Karte::neu(null_mut());
            k.lage = Some(lage(kante, rect, Einstellungen::default()));
            k.stand = Some((0.5, false));
            let r = k.aufbau().unwrap().regler;
            let (leise, laut) =
                if kante.waagrecht() { ((r.x, r.y), (r.x + r.b, r.y)) } else { ((r.x, r.y + r.h), (r.x, r.y)) };
            for (punkt, soll) in [(leise, 0.0), (laut, 1.0)] {
                k.maus = punkt;
                assert!((k.anteil() - soll).abs() < 0.001);
                assert!(k.teil_bei(punkt) == Some(Teil::Regler));
            }
            k.stand = None; // kein Gerät → nichts zum Anfassen
            assert!(k.teil_bei(laut).is_none());
        }
    }

    /// Malt Beispiel-Karten nach /tmp/laut_*.raw (zum Anschauen; Schrift fehlt unter Linux)
    #[test]
    #[ignore]
    fn beispiel_bilder() {
        let looks: [([u8; 4], [u8; 4]); 3] = [
            ([25, 25, 30, 190], [255, 255, 255, 40]),
            ([245, 245, 248, 230], [0, 0, 0, 30]),
            ([12, 10, 30, 210], [140, 90, 255, 200]),
        ];
        for (n, (hg, rand)) in looks.iter().enumerate() {
            for (m, (wert, stumm, hover)) in [(0.7, 0.0, 0.0), (0.25, 0.0, 1.0), (0.5, 1.0, 0.0)].iter().enumerate() {
                for (kante, rect) in
                    [(Kante::Unten, Rechteck { h: 128.0, ..UNTEN }), (Kante::Links, Rechteck { b: 128.0, ..LINKS })]
                {
                    let mut k = Karte::neu(null_mut());
                    let e = Einstellungen { hintergrund: *hg, rand: *rand, ..Default::default() };
                    k.lage = Some(Lage { s: 2.0, ..lage(kante, rect, e) });
                    k.cfg = Some(config::Lautstaerke { dock: 1, seite: Kante::Rechts, prozent: true });
                    k.stand = Some((*wert, *stumm > 0.5));
                    (k.wert, k.stumm, k.regler) = (Feder::neu(*wert), Feder::neu(*stumm), Feder::neu(*hover));
                    k.malen();
                    let a = k.aufbau().unwrap();
                    let name = format!("/tmp/laut_{n}_{m}_{}_{}x{}.raw", kante as u8, a.b.round(), a.h.round());
                    let bytes: Vec<u8> = k.puffer.iter().flat_map(|v| v.to_le_bytes()).collect();
                    std::fs::write(name, bytes).unwrap();
                }
            }
        }
    }
}
