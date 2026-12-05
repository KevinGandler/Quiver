// effekte.rs — alle einstellbaren Animationen und Formen (gelten für ALLE Docks).
//
// Jede Animation hat 6 Varianten (Stil 0–5), dazu Tempo und Stärke. Stil 0 mit Tempo 1 und
// Stärke 1 ist genau das, was Quiver schon immer gemacht hat — wer nichts einstellt, merkt
// also keinen Unterschied.
//
// Hier steht nur die Rechnung ("wie groß / wo / wie durchsichtig ist das Icon gerade?").
// Gemalt wird in dock/malen.rs — und mit denselben Funktionen in der Live-Vorschau
// (einstellungen/vorschau.rs). So sieht die Vorschau immer genau aus wie das Dock.
//
// Alle Längen hier sind ANTEILE der Icon-Größe (0.1 = 10 % eines Icons), damit sie bei jeder
// Icon-Größe und Skalierung gleich wirken.

use crate::anim::{self, Art};
use crate::sprache::trk;
use serde::{Deserialize, Serialize};

/// Eine Animation: welche Variante + wie schnell + wie stark
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Effekt {
    pub stil: u8,     // 0–5 (0 = wie bisher)
    pub tempo: f32,   // 0.5 = halb so schnell, 2.0 = doppelt so schnell
    pub staerke: f32, // 0.5 = halb so stark, 1.5 = anderthalbmal so stark
}

impl Default for Effekt {
    fn default() -> Self {
        Effekt { stil: 0, tempo: 1.0, staerke: 1.0 }
    }
}

impl Effekt {
    pub fn stil(&self) -> u8 {
        self.stil.min(5)
    }
    fn tempo(&self) -> f32 {
        self.tempo.clamp(0.25, 4.0)
    }
    fn staerke(&self) -> f32 {
        self.staerke.clamp(0.0, 3.0)
    }
    /// Feder schneller/langsamer machen (Steifheit wächst mit dem Quadrat → Tempo wirkt linear)
    fn feder(&self, art: Art) -> Art {
        let t = self.tempo();
        Art { steifheit: art.steifheit * t * t, daempfung: art.daempfung }
    }
}

/// Alle Animationen + Formen
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Animationen {
    pub hover: Effekt,        // Maus über einem Icon
    pub klick: Effekt,        // Maustaste gedrückt
    pub starten: Effekt,      // App wird gestartet
    pub einfuegen: Effekt,    // neues Icon kommt dazu
    pub entfernen: Effekt,    // Icon wird entfernt
    pub sortieren: Effekt,    // Icons machen Platz / gleiten an ihren Platz
    pub laufend: Effekt,      // Anzeige trk("läuft") erscheint
    pub namensschild: Effekt, // Namensschild erscheint
    pub einblenden: Effekt,   // Dock erscheint (Start, Strg+Alt+D, nach Vollbild)
    pub ausblenden: Effekt,   // trk("Automatisch ausblenden"): Dock fährt weg und zurück
    pub trennlinie: u8,       // Form der Trennlinien (0–5)
    pub punkt: u8,            // Form der Anzeige für laufende Apps (0–5)
}

impl Animationen {
    pub fn ist_standard(&self) -> bool {
        *self == Animationen::default()
    }
}

// ═══════════════════════════════════════════════════════════════
//  Namen (für die Einstellungen)
// ═══════════════════════════════════════════════════════════════

/// Eine Gruppe in den Einstellungen: Titel, Erklärung, Namen der 6 Varianten,
/// was "Stärke" bewirkt (None = Regler wird nicht gezeigt)
pub struct Gruppe {
    pub titel: &'static str,
    pub hinweis: &'static str,
    pub namen: [&'static str; 6],
    pub staerke: Option<&'static str>,
}

pub const HOVER: Gruppe = Gruppe {
    titel: trk("Drüberfahren"),
    hinweis: trk("Wenn die Maus über ein Icon fährt"),
    namen: [
        trk("Vergrößern"),
        trk("Anheben"),
        trk("Vergrößern + Anheben"),
        trk("Leuchten"),
        trk("Hüpfer"),
        trk("Nur Kachel"),
    ],
    staerke: Some(trk("Wie hoch / wie hell (die Vergrößerung selbst: Reiter Verhalten beim Dock)")),
};
pub const KLICK: Gruppe = Gruppe {
    titel: trk("Klicken"),
    hinweis: trk("Solange die Maustaste auf einem Icon gedrückt ist"),
    namen: [
        trk("Eindrücken"),
        trk("Verblassen"),
        trk("Runterdrücken"),
        trk("Aufploppen"),
        trk("Aufhellen"),
        trk("Keine"),
    ],
    staerke: Some(trk("Wie tief / wie deutlich")),
};
pub const STARTEN: Gruppe = Gruppe {
    titel: trk("App starten"),
    hinweis: trk("Nach dem Klick, während die App startet"),
    namen: [
        trk("Zweimal hüpfen"),
        trk("Einmal hüpfen"),
        trk("Pulsieren"),
        trk("Wackeln"),
        trk("Aufleuchten"),
        trk("Keine"),
    ],
    staerke: Some(trk("Wie hoch / wie weit")),
};
pub const EINFUEGEN: Gruppe = Gruppe {
    titel: trk("Icon hinzufügen"),
    hinweis: trk("Wenn eine neue App ins Dock kommt"),
    namen: [trk("Aufploppen"), trk("Wachsen"), trk("Einblenden"), trk("Hereinfallen"), trk("Aufsteigen"), trk("Gummi")],
    staerke: Some(trk("Wie stark es federt / wie weit es herkommt")),
};
pub const ENTFERNEN: Gruppe = Gruppe {
    titel: trk("Icon entfernen"),
    hinweis: trk("Wenn eine App aus dem Dock verschwindet"),
    namen: [
        trk("Schrumpfen"),
        trk("Ausblenden"),
        trk("Wegfallen"),
        trk("Davonfliegen"),
        trk("Verpuffen"),
        trk("Sofort"),
    ],
    staerke: Some(trk("Wie weit / wie groß")),
};
pub const SORTIEREN: Gruppe = Gruppe {
    titel: trk("Platz machen"),
    hinweis: trk("Icons gleiten beim Umsortieren und Reinziehen zur Seite"),
    namen: [trk("Gleiten"), trk("Weich"), trk("Federnd"), trk("Knackig"), trk("Träge"), trk("Sofort")],
    staerke: None,
};
pub const LAUFEND: Gruppe = Gruppe {
    titel: trk("Laufende App"),
    hinweis: trk("Wie die Anzeige unter einer gestarteten App erscheint"),
    namen: [trk("Ploppen"), trk("Wachsen"), trk("Einblenden"), trk("Hereingleiten"), trk("Pulsieren"), trk("Sofort")],
    staerke: None,
};
pub const NAMENSSCHILD: Gruppe = Gruppe {
    titel: trk("Namensschild"),
    hinweis: trk("Wie das Schild mit dem App-Namen erscheint"),
    namen: [trk("Gleiten"), trk("Einblenden"), trk("Weit gleiten"), trk("Seitlich"), trk("Federnd"), trk("Sofort")],
    staerke: Some(trk("Wie weit es gleitet")),
};
pub const EINBLENDEN: Gruppe = Gruppe {
    titel: trk("Dock erscheint"),
    hinweis: trk("Beim Start, mit Strg + Alt + D und nach einem Spiel im Vollbild"),
    namen: [
        trk("Nacheinander"),
        trk("Alle zusammen"),
        trk("Von der Mitte"),
        trk("Hereingleiten"),
        trk("Nur einblenden"),
        trk("Sofort"),
    ],
    staerke: Some(trk("Wie lange die Icons nacheinander warten")),
};
pub const AUSBLENDEN: Gruppe = Gruppe {
    titel: trk("Automatisch ausblenden"),
    hinweis: trk("Wie ein Dock mit \"Automatisch ausblenden\" in den Rand fährt und zurückkommt"),
    namen: [trk("Gleiten"), trk("Weich"), trk("Federnd"), trk("Knackig"), trk("Träge"), trk("Sofort")],
    staerke: None,
};

pub const TRENNLINIEN: [&str; 6] =
    [trk("Linie"), trk("Gestrichelt"), trk("Punkt"), trk("Drei Punkte"), trk("Doppellinie"), trk("Unsichtbar")];
pub const PUNKTE: [&str; 6] =
    [trk("Balken"), trk("Punkt"), trk("Langer Strich"), trk("Leuchten"), trk("Rahmen"), trk("Ecken-Punkt")];

// ═══════════════════════════════════════════════════════════════
//  Rechnungen
// ═══════════════════════════════════════════════════════════════

/// Wie ein Icon gerade verformt ist. Längen in Anteilen der Icon-Größe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verformung {
    pub du: f32,    // seitlich verschoben (entlang des Docks)
    pub dw: f32,    // nach innen (+) bzw. zur Bildschirmkante (−) verschoben
    pub skala: f32, // Größe (1 = normal)
    pub deck: f32,  // Deckkraft (1 = voll)
    pub glanz: f32, // Leuchten hinter dem Icon (0 = keins)
    pub hell: f32,  // Hover-Kachel kräftiger (Klick trk("Aufhellen"))
}

impl Default for Verformung {
    fn default() -> Self {
        Verformung { du: 0.0, dw: 0.0, skala: 1.0, deck: 1.0, glanz: 0.0, hell: 0.0 }
    }
}

impl Verformung {
    /// Zwei Verformungen hintereinander (Verschiebungen addieren, Größen multiplizieren)
    pub fn mit(self, o: Verformung) -> Verformung {
        Verformung {
            du: self.du + o.du,
            dw: self.dw + o.dw,
            skala: self.skala * o.skala,
            deck: self.deck * o.deck,
            glanz: self.glanz + o.glanz,
            hell: self.hell + o.hell,
        }
    }
}

/// Langsam und weich, ohne Überschwingen — für "Wachsen" und langsames Einblenden
const LANGSAM: Art = Art { steifheit: 70.0, daempfung: 1.0 };

/// Grund-Feder mit anderem "Charakter" (für Platz machen, Ausblenden)
fn charakter(stil: u8, basis: Art) -> Art {
    match stil {
        1 => Art { steifheit: basis.steifheit * 0.4, daempfung: 1.0 }, // weich
        2 => Art { steifheit: basis.steifheit * 0.8, daempfung: 0.3 }, // federnd
        3 => Art { steifheit: basis.steifheit * 4.0, daempfung: 1.0 }, // knackig
        4 => Art { steifheit: basis.steifheit * 0.15, daempfung: 1.0 }, // träge
        5 => Art { steifheit: basis.steifheit * 60.0, daempfung: 1.0 }, // sofort
        _ => basis,
    }
}

// ── Drüberfahren ────────────────────────────────────────────

/// Was beim Drüberfahren passiert: (Anteil der Vergrößerung, Anheben, Leuchten, Hüpfer?)
pub struct HoverZiel {
    pub zoom: f32,  // 1 = volle Vergrößerung (wie beim Dock eingestellt), 0 = keine
    pub hoch: f32,  // so weit wird das Icon angehoben (Anteil der Icon-Größe)
    pub glanz: f32, // so hell leuchtet es
    pub huepfer: bool,
}

pub fn hover(e: &Effekt) -> HoverZiel {
    let s = e.staerke();
    let (zoom, hoch, glanz, huepfer) = match e.stil() {
        1 => (0.0, 0.2 * s, 0.0, false),
        2 => (1.0, 0.25 * s, 0.0, false),
        3 => (0.0, 0.0, 0.9 * s, false),
        4 => (0.4, 0.0, 0.0, true),
        5 => (0.0, 0.0, 0.0, false),
        _ => (1.0, 0.0, 0.0, false),
    };
    HoverZiel { zoom, hoch, glanz, huepfer }
}

/// Feder fürs Drüberfahren (Vergrößern, Anheben, Leuchten)
pub fn hover_feder(e: &Effekt) -> Art {
    e.feder(anim::ZOOM)
}

/// Hüpfer beim Drüberfahren: kurzer Hopser nach `t` Sekunden (None = vorbei)
pub fn hover_huepfer(e: &Effekt, t: f32) -> Option<f32> {
    let dauer = 0.32 / e.tempo();
    (t < dauer).then(|| (std::f32::consts::PI * t / dauer).sin() * 0.3 * e.staerke())
}

// ── Klicken ─────────────────────────────────────────────────

/// Zielwert der Druck-Feder, solange gedrückt wird (1 = nicht gedrückt)
pub fn klick_ziel(e: &Effekt) -> f32 {
    if e.stil() == 5 {
        1.0
    } else {
        1.0 - 0.16 * e.staerke().min(2.5)
    }
}

pub fn klick_feder(e: &Effekt) -> Art {
    e.feder(anim::DRUCK)
}

/// Verformung aus dem Wert der Druck-Feder (1 = nicht gedrückt)
pub fn klick(e: &Effekt, druck: f32) -> Verformung {
    let tief = 1.0 - druck; // 0 = nicht gedrückt, 0.16 = ganz gedrückt (bei Stärke 1)
    let mut v = Verformung::default();
    match e.stil() {
        1 => v.deck = (1.0 - tief * 3.0).clamp(0.2, 1.0),
        2 => v.dw = -tief * 1.5,
        3 => v.skala = 1.0 + tief * 1.5,
        4 => v.hell = tief * 5.0,
        5 => {}
        _ => {
            // Eindrücken: kleiner werden, Mitte bleibt, wo sie ist
            v.skala = druck;
            v.dw = (1.0 - druck) / 2.0;
        }
    }
    v
}

// ── App starten ─────────────────────────────────────────────

/// Verformung `t` Sekunden nach dem Start (None = Animation vorbei)
pub fn starten(e: &Effekt, t: f32) -> Option<Verformung> {
    let (s, tempo) = (e.staerke(), e.tempo());
    let pi = std::f32::consts::PI;
    let mut v = Verformung::default();
    match e.stil() {
        1 => {
            let dauer = 0.55 / tempo;
            if t >= dauer {
                return None;
            }
            v.dw = 0.45 * s * (pi * t / dauer).sin();
        }
        2 => {
            let dauer = 0.8 / tempo;
            if t >= dauer {
                return None;
            }
            v.skala = 1.0 + 0.3 * s * (2.0 * pi * t / dauer).sin().abs() * (1.0 - t / dauer);
        }
        3 => {
            let dauer = 0.6 / tempo;
            if t >= dauer {
                return None;
            }
            v.du = 0.28 * s * (6.0 * pi * t / dauer).sin() * (1.0 - t / dauer);
        }
        4 => {
            let dauer = 0.9 / tempo;
            if t >= dauer {
                return None;
            }
            v.glanz = s * (1.0 - t / dauer).powf(1.5) * (t * 12.0 * tempo).min(1.0);
        }
        5 => return None,
        _ => {
            // Zweimal hüpfen, immer flacher (so war es schon immer)
            let dauer = 0.9 / tempo;
            if t >= dauer {
                return None;
            }
            let huepfer = (pi * t / (dauer / 2.0)).sin().abs();
            v.dw = 0.38 * s * huepfer * (1.0 - t / dauer).powf(1.3);
        }
    }
    Some(v)
}

// ── Icon hinzufügen / entfernen ─────────────────────────────

/// Feder für `da` (0 = weg, 1 = da). `rein`: kommt gerade dazu (sonst: verschwindet)
pub fn da_feder(an: &Animationen, rein: bool) -> Art {
    if rein {
        let e = &an.einfuegen;
        let federn = e.staerke().max(0.2);
        let art = match e.stil() {
            1 => LANGSAM,
            2 => anim::SANFT,
            3 | 4 => Art { steifheit: 340.0, daempfung: (0.7 / federn).clamp(0.25, 1.0) },
            5 => Art { steifheit: 300.0, daempfung: (0.3 / federn).clamp(0.15, 1.0) },
            _ => Art { steifheit: anim::POP.steifheit, daempfung: (anim::POP.daempfung / federn).clamp(0.2, 1.0) },
        };
        e.feder(art)
    } else {
        let e = &an.entfernen;
        let art =
            if e.stil() == 5 { Art { steifheit: anim::SANFT.steifheit * 30.0, daempfung: 1.0 } } else { anim::SANFT };
        e.feder(art)
    }
}

/// Wie ein Icon aussieht, während es kommt (`entfernt == false`) oder geht. `da`: 0..1
pub fn erscheinen(an: &Animationen, da: f32, entfernt: bool) -> Verformung {
    let mut v = Verformung { skala: da.max(0.0), deck: da.clamp(0.0, 1.0), ..Default::default() };
    let rest = 1.0 - da.clamp(0.0, 1.3); // 0 = ganz da, 1 = ganz weg
    if entfernt {
        let s = an.entfernen.staerke();
        match an.entfernen.stil() {
            1 => {
                v.skala = 1.0;
                v.deck = da.clamp(0.0, 1.0).powi(2);
            }
            2 => {
                v.skala = 1.0;
                v.dw = -rest * 0.9 * s;
            }
            3 => {
                v.skala = 1.0;
                v.dw = rest * 1.2 * s;
            }
            4 => v.skala = 1.0 + rest * 0.5 * s,
            _ => {}
        }
    } else {
        let s = an.einfuegen.staerke();
        match an.einfuegen.stil() {
            2 => {
                v.skala = if da > 0.0 { 1.0 } else { 0.0 };
                v.deck = da.clamp(0.0, 1.0).powi(2);
            }
            3 => {
                v.skala = if da > 0.0 { 1.0 } else { 0.0 };
                v.dw = rest * 1.0 * s;
            }
            4 => {
                v.skala = if da > 0.0 { 1.0 } else { 0.0 };
                v.dw = -rest * 0.9 * s;
            }
            _ => {}
        }
    }
    v
}

/// Ein aus dem Dock ins Leere gezogenes Icon verschwindet. `rest`: 1 → 0
pub fn verpuffen(an: &Animationen, rest: f32) -> Verformung {
    let weg = 1.0 - rest;
    let s = an.entfernen.staerke();
    let mut v = Verformung { deck: rest, ..Default::default() };
    match an.entfernen.stil() {
        1 => {}
        2 => v.dw = -weg * 0.9 * s,
        3 => v.dw = weg * 1.2 * s,
        4 => v.skala = 1.0 + weg * 0.6 * s,
        5 => v.deck = 0.0,
        _ => {
            // So war es schon immer: etwas größer werden und verblassen
            v.skala = 1.0 + 0.5 * weg;
            v.deck = rest * 0.8;
        }
    }
    v
}

/// Feder fürs Verpuffen
pub fn verpuffen_feder(an: &Animationen) -> Art {
    da_feder(an, false)
}

// ── Platz machen / Automatisch ausblenden ───────────────────

pub fn sortieren_feder(an: &Animationen) -> Art {
    an.sortieren.feder(charakter(an.sortieren.stil(), anim::POSITION))
}

pub fn ausblenden_feder(an: &Animationen) -> Art {
    an.ausblenden.feder(charakter(an.ausblenden.stil(), anim::POSITION))
}

// ── Laufende App ────────────────────────────────────────────

pub fn laufend_feder(e: &Effekt) -> Art {
    let art = match e.stil() {
        1 => LANGSAM,
        2 | 3 => anim::SANFT,
        4 => Art { steifheit: 300.0, daempfung: 0.25 },
        5 => Art { steifheit: anim::SANFT.steifheit * 60.0, daempfung: 1.0 },
        _ => anim::POP,
    };
    e.feder(art)
}

/// Aus dem Wert der Feder `p` (0 → 1): (Größe, Deckkraft, Versatz zur Kante hin in Anteilen
/// der Icon-Größe)
pub fn laufend(e: &Effekt, p: f32) -> (f32, f32, f32) {
    let p = p.max(0.0);
    match e.stil() {
        2 => (if p > 0.01 { 1.0 } else { 0.0 }, p.min(1.0), 0.0),
        3 => (if p > 0.01 { 1.0 } else { 0.0 }, p.min(1.0), (1.0 - p.min(1.0)) * 0.25),
        _ => (p, 1.0, 0.0),
    }
}

// ── Namensschild ────────────────────────────────────────────

pub fn namensschild_feder(e: &Effekt) -> Art {
    let art = match e.stil() {
        1 => LANGSAM,
        4 => Art { steifheit: 300.0, daempfung: 0.35 },
        5 => Art { steifheit: anim::SANFT.steifheit * 60.0, daempfung: 1.0 },
        _ => anim::SANFT,
    };
    e.feder(art)
}

/// Wie weit das Schild gerade verschoben ist (in Pixeln bei 100 %): (weg vom Icon, seitlich).
/// `deck`: Wert der Feder (0 → 1)
pub fn namensschild(e: &Effekt, deck: f32) -> (f32, f32) {
    let rest = 1.0 - deck;
    let s = e.staerke();
    match e.stil() {
        1 | 5 => (0.0, 0.0),
        2 => (rest * 28.0 * s, 0.0),
        3 => (0.0, rest * 20.0 * s),
        4 => (rest * 20.0 * s, 0.0),
        _ => (rest * 6.0 * s, 0.0),
    }
}

// ── Dock erscheint ──────────────────────────────────────────

/// Startwert der `da`-Feder für Icon `i` von `n` beim Erscheinen des Docks.
/// (Negativ = wartet noch kurz, bevor es aufploppt.) None = Icons bleiben, wie sie sind.
pub fn einblenden_start(e: &Effekt, i: usize, n: usize) -> Option<f32> {
    let warten = 0.05 * e.staerke() / e.tempo();
    match e.stil() {
        1 => Some(0.0),
        2 => {
            let mitte = (n as f32 - 1.0) / 2.0;
            Some((-(i as f32 - mitte).abs() * warten * 1.6).max(-0.4))
        }
        3..=5 => None,
        _ => Some((-warten * i as f32).max(-0.4)),
    }
}

/// Gleitet das ganze Dock beim Erscheinen aus dem Rand herein?
pub fn einblenden_gleiten(e: &Effekt) -> bool {
    e.stil() == 3
}

/// Erscheint das Dock ohne Einblenden (sofort voll sichtbar)?
pub fn einblenden_sofort(e: &Effekt) -> bool {
    e.stil() == 5
}

/// Feder für das Einblenden des ganzen Docks (Deckkraft) bzw. das Hereingleiten
pub fn einblenden_feder(e: &Effekt, gleiten: bool) -> Art {
    e.feder(if gleiten { anim::POSITION } else { anim::SANFT })
}

// ═══════════════════════════════════════════════════════════════
//  Tests: Standard = genau wie bisher
// ═══════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_ist_wie_bisher() {
        let an = Animationen::default();
        // Hüpfen: 0,9 s, 38 % hoch, zweimal
        let alt = |t: f32| {
            let h = (std::f32::consts::PI * t / 0.45).sin().abs();
            0.38 * h * (1.0 - t / 0.9).powf(1.3)
        };
        for t in [0.0, 0.1, 0.3, 0.6, 0.85] {
            let v = starten(&an.starten, t).unwrap();
            assert!((v.dw - alt(t)).abs() < 1e-5);
            assert_eq!((v.du, v.skala), (0.0, 1.0));
        }
        assert!(starten(&an.starten, 0.95).is_none());
        // Klick: auf 84 % eindrücken, Mitte bleibt
        assert!((klick_ziel(&an.klick) - 0.84).abs() < 1e-6);
        let v = klick(&an.klick, 0.84);
        assert!((v.skala - 0.84).abs() < 1e-6 && (v.dw - 0.08).abs() < 1e-6);
        // Neues Icon: wie bisher mit der Pop-Feder, Größe + Deckkraft = da
        let f = da_feder(&an, true);
        assert_eq!((f.steifheit, f.daempfung), (anim::POP.steifheit, anim::POP.daempfung));
        let f = da_feder(&an, false);
        assert_eq!((f.steifheit, f.daempfung), (anim::SANFT.steifheit, anim::SANFT.daempfung));
        assert_eq!(erscheinen(&an, 0.5, false), Verformung { skala: 0.5, deck: 0.5, ..Default::default() });
        assert_eq!(erscheinen(&an, 0.5, true), Verformung { skala: 0.5, deck: 0.5, ..Default::default() });
        // Verpuffen wie bisher
        let v = verpuffen(&an, 0.4);
        assert!((v.skala - 1.3).abs() < 1e-6 && (v.deck - 0.32).abs() < 1e-6);
        // Drüberfahren: nur Vergrößern
        let h = hover(&an.hover);
        assert_eq!((h.zoom, h.hoch, h.glanz, h.huepfer), (1.0, 0.0, 0.0, false));
        // Federn unverändert
        let gleich = |a: Art, b: Art| a.steifheit == b.steifheit && a.daempfung == b.daempfung;
        assert!(gleich(sortieren_feder(&an), anim::POSITION));
        assert!(gleich(ausblenden_feder(&an), anim::POSITION));
        assert!(gleich(laufend_feder(&an.laufend), anim::POP));
        assert!(gleich(namensschild_feder(&an.namensschild), anim::SANFT));
        assert_eq!(laufend(&an.laufend, 0.7), (0.7, 1.0, 0.0));
        assert_eq!(namensschild(&an.namensschild, 0.5), (3.0, 0.0));
        // Dock erscheint: nacheinander, 0,05 s Abstand, höchstens 0,4 s
        assert_eq!(einblenden_start(&an.einblenden, 0, 5), Some(0.0));
        assert!((einblenden_start(&an.einblenden, 3, 5).unwrap() + 0.15).abs() < 1e-6);
        assert_eq!(einblenden_start(&an.einblenden, 20, 25), Some(-0.4));
        assert!(an.ist_standard());
    }

    #[test]
    fn alle_varianten_bleiben_im_rahmen() {
        // Keine Variante darf NaN liefern oder endlos laufen
        for stil in 0..6u8 {
            for (tempo, staerke) in [(0.5, 0.5), (1.0, 1.0), (2.0, 1.5)] {
                let e = Effekt { stil, tempo, staerke };
                let an = Animationen {
                    hover: e,
                    klick: e,
                    starten: e,
                    einfuegen: e,
                    entfernen: e,
                    sortieren: e,
                    laufend: e,
                    namensschild: e,
                    einblenden: e,
                    ausblenden: e,
                    ..Default::default()
                };
                assert!(starten(&e, 3.0).is_none(), "Starten {stil} hört nie auf");
                for da in [-0.3, 0.0, 0.5, 1.0, 1.15] {
                    for entfernt in [false, true] {
                        let v = erscheinen(&an, da, entfernt);
                        assert!(v.skala.is_finite() && v.dw.is_finite() && (0.0..=1.0).contains(&v.deck));
                    }
                }
                let v = klick(&e, klick_ziel(&e));
                assert!(v.skala > 0.5 && v.deck > 0.1);
                assert!(hover_huepfer(&e, 2.0).is_none());
            }
        }
    }

    // ── Jede Variante muss sichtbar anders aussehen ──────────

    const SCHRITT: f32 = 1.0 / 120.0;
    type Bild = [f32; 6];

    fn bild(v: Verformung) -> Bild {
        // Leuchten/Aufhellen sind Helligkeiten, keine Längen: schwächer gewichten
        [v.du, v.dw, v.skala - 1.0, v.deck - 1.0, v.glanz * 0.3, v.hell * 0.3]
    }

    /// 1,5 s einer Feder von `start` nach `ziel`, jeder Wert durch `f` in ein Bild
    fn feder_bahn(art: Art, start: f32, ziel: f32, mut f: impl FnMut(f32) -> Bild) -> Vec<Bild> {
        let mut feder = anim::Feder::neu(start);
        (0..180)
            .map(|_| {
                feder.schritt(ziel, SCHRITT, art, 0.001);
                f(feder.wert)
            })
            .collect()
    }

    /// Größter Unterschied zwischen zwei Bahnen (in Anteilen der Icon-Größe)
    fn abstand(a: &[Bild], b: &[Bild]) -> f32 {
        a.iter().zip(b).flat_map(|(x, y)| x.iter().zip(y).map(|(p, q)| (p - q).abs())).fold(0.0, f32::max)
    }

    fn alle_verschieden(fehler: &mut Vec<String>, gruppe: &str, bahn: impl Fn(Effekt) -> Vec<Bild>) {
        let bahnen: Vec<Vec<Bild>> = (0..6).map(|stil| bahn(Effekt { stil, ..Default::default() })).collect();
        for a in 0..6 {
            for b in a + 1..6 {
                let d = abstand(&bahnen[a], &bahnen[b]);
                // 15 % der Icon-Größe (Standard-Klick vs. "Keine" liegt bei 17 % — Standard bleibt, wie er ist)
                if d < 0.15 {
                    fehler.push(format!("{gruppe}: Variante {a} und {b} sehen fast gleich aus ({d:.3})"));
                }
            }
        }
    }

    #[test]
    fn varianten_unterscheiden_sich_deutlich() {
        let mut fehler = Vec::new();
        alle_verschieden(&mut fehler, "Drüberfahren", |e| {
            let ziel = hover(&e);
            let mut t = 0.0;
            feder_bahn(hover_feder(&e), 0.0, 1.0, |p| {
                t += SCHRITT;
                let hopser = if ziel.huepfer { hover_huepfer(&e, t).unwrap_or(0.0) } else { 0.0 };
                // volle Vergrößerung = +45 % (Standard-Zoom)
                bild(Verformung {
                    dw: ziel.hoch * p + hopser,
                    skala: 1.0 + 0.45 * ziel.zoom * p,
                    glanz: ziel.glanz * p,
                    ..Default::default()
                })
            })
        });
        alle_verschieden(&mut fehler, "Klicken", |e| {
            feder_bahn(klick_feder(&e), 1.0, klick_ziel(&e), |d| bild(klick(&e, d)))
        });
        alle_verschieden(&mut fehler, "App starten", |e| {
            (0..180).map(|i| bild(starten(&e, i as f32 * SCHRITT).unwrap_or_default())).collect()
        });
        alle_verschieden(&mut fehler, "Icon hinzufügen", |e| {
            let an = Animationen { einfuegen: e, ..Default::default() };
            feder_bahn(da_feder(&an, true), 0.0, 1.0, |da| bild(erscheinen(&an, da, false)))
        });
        alle_verschieden(&mut fehler, "Icon entfernen", |e| {
            let an = Animationen { entfernen: e, ..Default::default() };
            feder_bahn(da_feder(&an, false), 1.0, 0.0, |da| bild(erscheinen(&an, da, true)))
        });
        alle_verschieden(&mut fehler, "Platz machen", |e| {
            let an = Animationen { sortieren: e, ..Default::default() };
            feder_bahn(sortieren_feder(&an), 0.0, 1.0, |x| [x, 0.0, 0.0, 0.0, 0.0, 0.0])
        });
        alle_verschieden(&mut fehler, "Laufende App", |e| {
            feder_bahn(laufend_feder(&e), 0.0, 1.0, |p| {
                let (gross, deck, weg) = laufend(&e, p);
                [gross - 1.0, deck - 1.0, weg, 0.0, 0.0, 0.0]
            })
        });
        alle_verschieden(&mut fehler, "Namensschild", |e| {
            feder_bahn(namensschild_feder(&e), 0.0, 1.0, |deck| {
                let (weg, seite) = namensschild(&e, deck);
                // Pixel → Anteil eines 48er-Icons
                [weg / 48.0, seite / 48.0, deck.clamp(0.0, 1.0) - 1.0, 0.0, 0.0, 0.0]
            })
        });
        alle_verschieden(&mut fehler, "Dock erscheint", |e| {
            let mut b: Bild = [0.0; 6];
            for (i, w) in b.iter_mut().take(4).enumerate() {
                *w = einblenden_start(&e, i * 2, 7).map_or(1.0, |s| s * 2.0);
            }
            b[4] = einblenden_gleiten(&e) as u8 as f32;
            b[5] = einblenden_sofort(&e) as u8 as f32;
            vec![b]
        });
        assert!(fehler.is_empty(), "{}", fehler.join("\n"));
    }
}
