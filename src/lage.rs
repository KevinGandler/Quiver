// lage.rs — Wo sitzt ein Dock auf dem Bildschirm? Wie groß dürfen seine Icons sein?
// Und überdeckt es ein anderes Dock?
//
// Wird vom Dock UND vom Einstellungsfenster benutzt, damit beide genau gleich rechnen.
//
// Dock-Koordinaten:
//   u = Position ENTLANG der Kante   (waagrechtes Dock: x, senkrechtes Dock: y)
//   w = Abstand VON der Kante nach innen (Richtung Bildschirmmitte)
//
// Bildschirmgrößen: Zoll spielen keine Rolle — es zählen die Pixel (z. B. 1920, 2560, 3440
// breit) und die Windows-Skalierung. Beides lesen wir direkt von Windows. Ein Ultrawide bietet
// unten also automatisch viel mehr Platz als ein 24-Zöller.
//
// Ecken: Waagrechte Docks (unten/oben) bleiben ZWISCHEN den senkrechten Docks (links/rechts).
// So können sich Docks an den Bildschirmecken nie treffen.

use crate::config::{Config, Einstellungen, Kante};
use crate::render::Rechteck;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, SystemParametersInfoW, SPI_GETWORKAREA};

/// Mindestabstand zwischen zwei Docks (in Pixeln bei 100 %)
const LUECKE: f32 = 8.0;
/// Abstand zum Bildschirmende entlang der Kante (in Pixeln bei 100 %)
const RAND: f32 = 8.0;
/// Kleinste Icon-Größe, auf die automatisch verkleinert wird (in Pixeln bei 100 %)
pub const MIN_ICON: f32 = 24.0;
/// Um wie viele Icon-Breiten das Dock bei der Welle insgesamt wächst (Mitte + Nachbarn)
const WELLE_BREITE: f32 = 1.8;

// ── Bildschirme ─────────────────────────────────────────────
//
// Jeder Bildschirm hat bei Windows einen Gerätenamen wie "\\.\DISPLAY2". Den speichern wir pro
// Dock. Leer ("") heißt: Hauptbildschirm — das klappt auch noch, wenn Windows die Nummern
// mal neu verteilt. Fehlt ein Bildschirm (abgesteckt), landet das Dock auf dem Hauptbildschirm.

/// Ein angeschlossener Bildschirm
#[derive(Clone)]
pub struct Bildschirm {
    pub name: String, // Gerätename, z. B. \\.\DISPLAY2
    pub arbeit: RECT, // Fläche ohne Taskleiste
    pub ganz: RECT,   // ganze Fläche
    pub haupt: bool,  // Hauptbildschirm?
    pub s: f32,       // Windows-Skalierung auf diesem Bildschirm (1.0 = 100 %)
}

impl Bildschirm {
    /// Kurzbeschreibung fürs Einstellungsfenster, z. B. "2560 × 1440"
    pub fn aufloesung(&self) -> String {
        format!("{} × {}", self.ganz.right - self.ganz.left, self.ganz.bottom - self.ganz.top)
    }
}

/// Daten zu einem Bildschirm von Windows holen
unsafe fn bildschirm_info(monitor: HMONITOR) -> Option<Bildschirm> {
    let mut info: MONITORINFOEXW = std::mem::zeroed();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(monitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) == 0 {
        return None;
    }
    let laenge = info.szDevice.iter().position(|&z| z == 0).unwrap_or(info.szDevice.len());
    let (mut x, mut y) = (96u32, 96u32);
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0 {
        x = GetDpiForSystem();
    }
    Some(Bildschirm {
        name: String::from_utf16_lossy(&info.szDevice[..laenge]),
        arbeit: info.monitorInfo.rcWork,
        ganz: info.monitorInfo.rcMonitor,
        haupt: info.monitorInfo.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
        s: x as f32 / 96.0,
    })
}

unsafe extern "system" fn bildschirm_sammeln(monitor: HMONITOR, _: HDC, _: *mut RECT, daten: LPARAM) -> i32 {
    let liste = &mut *(daten as *mut Vec<Bildschirm>);
    if let Some(b) = bildschirm_info(monitor) {
        liste.push(b);
    }
    1 // weitermachen
}

thread_local! {
    /// Zwischenspeicher: Bildschirme abfragen kostet ein paar Windows-Aufrufe — und das Dock
    /// braucht die Liste bei jedem Animationsbild. Darum merken wir sie uns kurz.
    static ZWISCHENSPEICHER: std::cell::RefCell<Option<(std::time::Instant, std::rc::Rc<Vec<Bildschirm>>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Alle Bildschirme: Hauptbildschirm zuerst, dann von links nach rechts.
/// Kommt aus dem Zwischenspeicher (höchstens 1 Sekunde alt; bei Änderungen an den Bildschirmen
/// leert das Dock ihn sofort über `bildschirme_vergessen`).
pub fn bildschirme() -> std::rc::Rc<Vec<Bildschirm>> {
    ZWISCHENSPEICHER.with(|z| {
        let mut z = z.borrow_mut();
        if let Some((zeit, liste)) = z.as_ref() {
            if zeit.elapsed().as_secs_f32() < 1.0 {
                return liste.clone();
            }
        }
        let liste = std::rc::Rc::new(bildschirme_abfragen());
        *z = Some((std::time::Instant::now(), liste.clone()));
        liste
    })
}

/// Bildschirme wurden an-/abgesteckt, Auflösung/Skalierung/Taskleiste geändert → neu abfragen
pub fn bildschirme_vergessen() {
    ZWISCHENSPEICHER.with(|z| *z.borrow_mut() = None);
}

/// Bildschirme direkt bei Windows abfragen
fn bildschirme_abfragen() -> Vec<Bildschirm> {
    let mut liste: Vec<Bildschirm> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(bildschirm_sammeln), &mut liste as *mut Vec<Bildschirm> as LPARAM);
    }
    liste.sort_by_key(|b| (!b.haupt, b.ganz.left, b.ganz.top));
    if liste.is_empty() {
        // Notfall: Windows hat nichts gemeldet → klassischer Arbeitsbereich
        let mut bereich: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut bereich as *mut RECT as *mut c_void, 0);
        }
        liste.push(Bildschirm {
            name: String::new(),
            arbeit: bereich,
            ganz: bereich,
            haupt: true,
            s: unsafe { GetDpiForSystem() as f32 / 96.0 },
        });
    }
    liste
}

/// Den Bildschirm zu einem gespeicherten Namen aus einer Liste suchen ("" / unbekannt → Hauptbildschirm)
pub fn aufloesen<'a>(liste: &'a [Bildschirm], name: &str) -> &'a Bildschirm {
    liste.iter().find(|b| !name.is_empty() && b.name == name).unwrap_or(&liste[0])
}

/// Der Bildschirm zu einem gespeicherten Namen
pub fn bildschirm(name: &str) -> Bildschirm {
    aufloesen(&bildschirme(), name).clone()
}

/// Nur der Arbeitsbereich (ohne Taskleiste) eines Bildschirms — ohne Kopie, für ständige Aufrufe
pub fn arbeitsbereich_von(name: &str) -> RECT {
    aufloesen(&bildschirme(), name).arbeit
}

/// Der Bildschirm, auf dem gerade die Maus ist
pub fn bildschirm_bei_maus() -> Bildschirm {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        bildschirm_info(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)).unwrap_or_else(|| bildschirme()[0].clone())
    }
}

/// Bildschirm ohne Taskleiste (dort, wo die Maus ist — z. B. für Menüs)
pub fn arbeitsbereich() -> RECT {
    bildschirm_bei_maus().arbeit
}

/// Windows-Skalierung dort, wo die Maus ist (1.0 = 100 %, 1.5 = 150 % ...)
pub fn skalierung() -> f32 {
    bildschirm_bei_maus().s
}

/// Alles, was man über die Umgebung eines Docks wissen muss
#[derive(Clone, Copy)]
pub struct Umfeld {
    pub bereich: RECT,
    pub s: f32,
    vorne: f32,  // von anderen Docks belegter Platz am Anfang der Kante (links bzw. oben)
    hinten: f32, // ... am Ende der Kante (rechts bzw. unten)
}

/// Ein anderes Dock, das Platz wegnehmen könnte
pub struct Nachbar<'a> {
    pub kante: Kante,
    pub bildschirm: &'a str,
    pub e: &'a Einstellungen,
    pub position: f32,
    pub anzahl_apps: usize,
}

/// Wie dick ist der Streifen am Rand, den ein Dock belegt? (Abstand zum Rand + Dock + Zoom-Platz)
fn streifen(e: &Einstellungen, s: f32) -> f32 {
    let g = e.icon_groesse as f32 * s;
    e.abstand_unten as f32 * s + 2.0 * e.innenabstand as f32 * s + g * e.hover_zoom + LUECKE * s
}

/// Umfeld für ein Dock an `kante` auf dem Bildschirm `name`.
///
/// Ein waagrechtes Dock (oben/unten) muss einem senkrechten Dock (links/rechts) nur dann
/// ausweichen, wenn sich die beiden WIRKLICH in die Quere kommen — also das senkrechte Dock
/// bis in den Streifen oben/unten reicht. Ein Dock, das links in der Mitte sitzt oder weit
/// in den Bildschirm geschoben ist, lässt das obere Dock in Ruhe.
pub fn umfeld(
    kante: Kante,
    name: &str,
    e: &Einstellungen,
    position: f32,
    anzahl_apps: usize,
    alle: &[Nachbar],
) -> Umfeld {
    let liste = bildschirme();
    let schirm = aufloesen(&liste, name);
    let s = schirm.s;
    let b = schirm.arbeit;
    let (mut vorne, mut hinten) = (0.0f32, 0.0f32);
    if kante.waagrecht() {
        // Unser Band quer zur Kante (Bildschirm-Koordinaten, nur die Höhe zählt): vom
        // eingestellten Abstand bis zum Ende des Docks samt Zoom — der leere Raum zwischen
        // Rand und Dock zählt nicht, dort darf ein anderes Dock ruhig sitzen
        let (von, bis) = (e.abstand_unten as f32 * s, streifen(e, s));
        let (oben, unten) = match kante {
            Kante::Oben => (b.top as f32 + von, b.top as f32 + bis),
            _ => (b.bottom as f32 - bis, b.bottom as f32 - von),
        };
        let frei = Umfeld { bereich: b, s, vorne: 0.0, hinten: 0.0 };
        // Wo möchte unser Dock sitzen? (Mitte entlang der Kante, ohne auszuweichen) — danach
        // entscheidet sich, auf welcher Seite es an einem Hindernis vorbeigeht
        let (wunsch_mitte, _) = mitte_und_abstand(kante, position, e, anzahl_apps, &frei);
        let wunsch_mitte = b.left as f32 + wunsch_mitte;
        for n in alle {
            if n.kante.waagrecht() || aufloesen(&liste, n.bildschirm).name != schirm.name {
                continue;
            }
            // Wo sitzt das senkrechte Dock? (Es selbst weicht niemandem aus → keine Schleife)
            let r = rechteck(n.kante, n.position, n.e, n.anzahl_apps, &frei).vergroessert(LUECKE * s / 2.0);
            if r.y >= unten || r.y + r.h <= oben {
                continue; // reicht nicht bis zu uns
            }
            // Liegt das Hindernis links von unserer Wunsch-Mitte, bleiben wir rechts davon — und umgekehrt
            if r.x + r.b / 2.0 < wunsch_mitte {
                vorne = vorne.max(r.x + r.b - b.left as f32 + LUECKE * s / 2.0);
            } else {
                hinten = hinten.max(b.right as f32 - r.x + LUECKE * s / 2.0);
            }
        }
    }
    Umfeld { bereich: b, s, vorne, hinten }
}

/// Umfeld für Dock Nummer `i` aus der Config
pub fn umfeld_aus_config(config: &Config, i: usize) -> Umfeld {
    let alle: Vec<Nachbar> = config
        .docks
        .iter()
        .enumerate()
        .filter(|(j, d)| d.aktiv && *j != i)
        .map(|(_, d)| Nachbar {
            kante: d.kante,
            bildschirm: &d.bildschirm,
            e: &d.einstellungen,
            position: d.position,
            anzahl_apps: d.apps.len(),
        })
        .collect();
    let d = &config.docks[i];
    umfeld(d.kante, &d.bildschirm, &d.einstellungen, d.position, d.apps.len(), &alle)
}

/// Anfang und Ende der nutzbaren Strecke entlang der Kante + Bildschirmgröße quer dazu
fn bahn(kante: Kante, u: &Umfeld) -> (f32, f32, f32) {
    let b = &u.bereich;
    let rand = RAND * u.s;
    if kante.waagrecht() {
        (b.left as f32 + u.vorne + rand, b.right as f32 - u.hinten - rand, (b.bottom - b.top) as f32)
    } else {
        (b.top as f32 + rand, b.bottom as f32 - rand, (b.right - b.left) as f32)
    }
}

/// Die ganze Strecke entlang der Kante — ohne Rücksicht auf andere Docks.
/// Darauf bezieht sich die Position (0..1): Kommt links ein Dock dazu, bleibt ein Dock oben
/// trotzdem an seiner Stelle und weicht nur aus, wenn es sonst überdeckt würde.
fn bahn_voll(kante: Kante, u: &Umfeld) -> (f32, f32) {
    let frei = Umfeld { vorne: 0.0, hinten: 0.0, ..*u };
    let (anfang, ende, _) = bahn(kante, &frei);
    (anfang, ende)
}

/// Wie stark wächst das Dock beim Drüberfahren (in Icon-Breiten)?
fn zoom_breite(e: &Einstellungen) -> f32 {
    (e.hover_zoom - 1.0).max(0.0) * if e.welle { WELLE_BREITE } else { 1.0 }
}

/// Tatsächliche Icon-Größe in Pixeln: wie eingestellt — oder kleiner, wenn sonst nicht alle
/// Icons auf den Bildschirm passen würden (aber nie kleiner als MIN_ICON).
/// Wichtig: Andere Docks zählen hier NICHT — ein Dock wird nie kleiner, nur weil ein anderes
/// in die Nähe kommt (sonst schrumpft es beim Herumschieben).
pub fn icon_px(kante: Kante, e: &Einstellungen, anzahl_apps: usize, u: &Umfeld) -> f32 {
    let s = u.s;
    let (anfang, ende) = bahn_voll(kante, u);
    let (a, i) = (e.icon_abstand as f32 * s, e.innenabstand as f32 * s);
    let n = anzahl_apps.max(1) as f32;
    let passt = ((ende - anfang) - 2.0 * i - (n - 1.0) * a) / (n + zoom_breite(e));
    (e.icon_groesse as f32 * s).min(passt).max(MIN_ICON * s)
}

/// Wie viele Icons passen höchstens in dieses Dock? (bei kleinster Icon-Größe)
pub fn max_icons(kante: Kante, e: &Einstellungen, u: &Umfeld) -> usize {
    let s = u.s;
    let (anfang, ende) = bahn_voll(kante, u);
    let (a, i, g) = (e.icon_abstand as f32 * s, e.innenabstand as f32 * s, MIN_ICON * s);
    let platz = (ende - anfang) - 2.0 * i + a - zoom_breite(e) * g;
    ((platz / (g + a)).floor() as usize).max(1)
}

/// Länge und Dicke eines Docks ohne Zoom (in echten Pixeln)
pub fn grundmasse(e: &Einstellungen, anzahl_apps: usize, g: f32, s: f32) -> (f32, f32) {
    let (a, i) = (e.icon_abstand as f32 * s, e.innenabstand as f32 * s);
    let n = anzahl_apps.max(1) as f32;
    (2.0 * i + n * g + (n - 1.0) * a, 2.0 * i + g)
}

/// Platz, den vergrößerte und hüpfende Icons zusätzlich nach innen brauchen
fn platz_innen(e: &Einstellungen, g: f32, s: f32) -> f32 {
    g * (e.hover_zoom - 1.0) + g * 0.38 + 12.0 * s
}

/// Wo ist die Mitte des Docks (entlang) und wie weit ist es vom Rand weg (nach innen)?
pub fn mitte_und_abstand(kante: Kante, position: f32, e: &Einstellungen, anzahl_apps: usize, u: &Umfeld) -> (f32, f32) {
    let g = icon_px(kante, e, anzahl_apps, u);
    let (laenge, dicke) = grundmasse(e, anzahl_apps, g, u.s);
    let (anfang, ende, quer) = bahn(kante, u);
    // Position 0..1 gilt für die ganze Kante → das Dock bleibt, wo es ist, auch wenn
    // seitlich ein Dock dazukommt ...
    let (voll_anfang, voll_ende) = bahn_voll(kante, u);
    let spiel = ((voll_ende - voll_anfang) - laenge).max(0.0);
    let wunsch = voll_anfang + laenge / 2.0 + position.clamp(0.0, 1.0) * spiel;
    // ... und rückt nur so weit zur Seite, wie nötig ist, damit es nichts überdeckt
    let (min, max_mitte) = (anfang + laenge / 2.0, ende - laenge / 2.0);
    let mitte = if min <= max_mitte { wunsch.clamp(min, max_mitte) } else { (anfang + ende) / 2.0 };
    let max = (quer - dicke - platz_innen(e, g, u.s)).max(0.0);
    let abstand = (e.abstand_unten as f32 * u.s).clamp(0.0, max);
    (mitte, abstand)
}

/// Höchster sinnvoller Wert für "Abstand zum Rand" (in Pixeln bei 100 %)
pub fn max_abstand_einstellung(kante: Kante, e: &Einstellungen, u: &Umfeld) -> i32 {
    let g = e.icon_groesse as f32 * u.s;
    let (_, dicke) = grundmasse(e, 1, g, u.s);
    let (_, _, quer) = bahn(kante, u);
    ((quer - dicke - platz_innen(e, g, u.s)).max(0.0) / u.s).floor() as i32
}

/// Position (0..1) aus einer gewünschten Mitte zurückrechnen (fürs Ziehen mit der Maus)
pub fn position_aus_mitte(kante: Kante, mitte: f32, e: &Einstellungen, anzahl_apps: usize, u: &Umfeld) -> f32 {
    let g = icon_px(kante, e, anzahl_apps, u);
    let (laenge, _) = grundmasse(e, anzahl_apps, g, u.s);
    let (anfang, ende) = bahn_voll(kante, u);
    let spiel = ((ende - anfang) - laenge).max(0.0);
    if spiel < 1.0 {
        return 0.5;
    }
    ((mitte - anfang - laenge / 2.0) / spiel).clamp(0.0, 1.0)
}

/// Dock-Rechteck (u/w) → Bildschirm-Rechteck
pub fn zu_bildschirm(kante: Kante, b: &RECT, r: Rechteck) -> Rechteck {
    match kante {
        Kante::Unten => Rechteck { x: r.x, y: b.bottom as f32 - (r.y + r.h), b: r.b, h: r.h },
        Kante::Oben => Rechteck { x: r.x, y: b.top as f32 + r.y, b: r.b, h: r.h },
        Kante::Links => Rechteck { x: b.left as f32 + r.y, y: r.x, b: r.h, h: r.b },
        Kante::Rechts => Rechteck { x: b.right as f32 - (r.y + r.h), y: r.x, b: r.h, h: r.b },
    }
}

/// Bildschirm-Punkt → Dock-Punkt (u, w)
pub fn zu_dock(kante: Kante, b: &RECT, x: f32, y: f32) -> (f32, f32) {
    match kante {
        Kante::Unten => (x, b.bottom as f32 - y),
        Kante::Oben => (x, y - b.top as f32),
        Kante::Links => (y, x - b.left as f32),
        Kante::Rechts => (y, b.right as f32 - x),
    }
}

/// Wo liegt ein Dock auf dem Bildschirm? (Grundgröße ohne Zoom)
pub fn rechteck(kante: Kante, position: f32, e: &Einstellungen, anzahl_apps: usize, u: &Umfeld) -> Rechteck {
    let g = icon_px(kante, e, anzahl_apps, u);
    let (laenge, dicke) = grundmasse(e, anzahl_apps, g, u.s);
    let (mitte, abstand) = mitte_und_abstand(kante, position, e, anzahl_apps, u);
    zu_bildschirm(kante, &u.bereich, Rechteck { x: mitte - laenge / 2.0, y: abstand, b: laenge, h: dicke })
}

/// Überdecken sich zwei Dock-Rechtecke (mit etwas Luft dazwischen)?
pub fn zu_nah(a: &Rechteck, b: &Rechteck, s: f32) -> bool {
    a.vergroessert(LUECKE * s / 2.0).schneidet(&b.vergroessert(LUECKE * s / 2.0))
}

/// Überdeckt irgendein eingeschaltetes Dock ein anderes?
pub fn config_ueberlappt(config: &Config) -> bool {
    let rechtecke: Vec<(Rechteck, f32)> = config
        .docks
        .iter()
        .enumerate()
        .filter(|(_, d)| d.aktiv)
        .map(|(i, d)| {
            let u = umfeld_aus_config(config, i);
            (rechteck(d.kante, d.position, &d.einstellungen, d.apps.len(), &u), u.s)
        })
        .collect();
    for i in 0..rechtecke.len() {
        for j in i + 1..rechtecke.len() {
            if zu_nah(&rechtecke[i].0, &rechtecke[j].0, rechtecke[i].1) {
                return true;
            }
        }
    }
    false
}
