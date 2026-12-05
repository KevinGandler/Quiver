// einstellungen/vorschau.rs — die Live-Vorschau des gewählten Docks.
//
// Gemalt wird mit DEMSELBEN Pixel-Maler (render.rs) und denselben Bausteinen wie das echte Dock
// (Hintergrund, Rand, Hover-Kachel, Trennlinien, Lauf-Balken, Platzhalter). Auch die Federn
// (Zoom, Welle, Aufploppen) sind dieselben. Was du hier siehst, ist also wirklich dein Dock —
// in Originalgröße, oder verkleinert, wenn es nicht in die Vorschau passt (steht dann dabei).
//
// Sparsam:
//   - Es wird nur neu gemalt, wenn sich etwas geändert hat (Regler, Maus, Animation).
//   - Steht alles still, wird das fertige Bild einfach wieder angezeigt — 0 % CPU.
//   - Die Vorschau gibt es nur auf der Dock-Seite; ist das Fenster zu, ist alles weg.

use super::thema::{self as t, A2};
use crate::anim::{self, Feder};
use crate::config::{AppEintrag, Config, Kante};
use crate::dock::{self, Stil, PLATZHALTER_FARBE};
use crate::effekte::{self, Animationen, Verformung};
use crate::icons::{self, Icon};
use crate::lage;
use crate::render::{Leinwand, Rechteck};
use crate::sprache::{tr, trf};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;

/// So lange (Sekunden) muss die Maus auf einem Icon ruhen, bis das Namensschild erscheint (wie im Dock)
const TIPP_VERZOEGERUNG: f64 = 0.35;
/// Rand der Vorschau, in den das Dock nicht hineinragen soll (Punkte)
const RAND: f32 = 14.0;
/// Höhe der angedeuteten Taskleiste (Punkte)
const TASKLEISTE: f32 = 10.0;

/// Reine Rechnungen (ohne Malen) — so lassen sie sich mit Tests prüfen.
pub mod rechnung {
    use crate::dock::TRENNER_BREITE;

    /// Breite eines Eintrags ohne Zoom (Trennlinien sind schmaler)
    pub fn breite(trenner: bool, g: f32) -> f32 {
        if trenner {
            g * TRENNER_BREITE
        } else {
            g
        }
    }

    /// Länge aller Einträge samt Abständen (ohne Innenabstand, ohne Zoom)
    pub fn grund_laenge(trenner: &[bool], g: f32, a: f32) -> f32 {
        trenner.iter().map(|t| breite(*t, g)).sum::<f32>() + trenner.len().saturating_sub(1) as f32 * a
    }

    /// Mitte jedes Eintrags entlang des Docks, ohne Zoom (wie `grund_mitten` im Dock)
    pub fn grund_mitten(trenner: &[bool], g: f32, a: f32, mitte_u: f32) -> Vec<f32> {
        let mut u = mitte_u - grund_laenge(trenner, g, a) / 2.0;
        trenner
            .iter()
            .map(|t| {
                let b = breite(*t, g);
                let m = u + b / 2.0;
                u += b + a;
                m
            })
            .collect()
    }

    /// Wie stark wächst ein Icon, das `entfernung` Icon-Schritte von der Maus weg ist? (0..1)
    pub fn zoom_anteil(entfernung: f32, welle: bool) -> f32 {
        if welle {
            (-(entfernung * entfernung)).exp()
        } else if entfernung <= 0.5 {
            1.0
        } else {
            0.0
        }
    }

    /// Mitte und Länge jedes Eintrags mit Zoom — alles mittig um `mitte_u` (wie im Dock).
    /// `da`: 0 = gerade nicht da (Hinzufügen/Entfernen), 1 = ganz da — Platz und Lücke wachsen mit.
    pub fn anordnen(trenner: &[bool], zooms: &[f32], da: &[f32], g: f32, a: f32, mitte_u: f32) -> Vec<(f32, f32)> {
        let anteil = |k: usize| da.get(k).copied().unwrap_or(1.0);
        let laengen: Vec<f32> = trenner
            .iter()
            .zip(zooms)
            .enumerate()
            .map(|(k, (t, z))| if *t { breite(true, g) } else { g * z } * anteil(k).clamp(0.0, 1.2))
            .collect();
        let luecken: Vec<f32> = (0..laengen.len()).map(|k| a * anteil(k).clamp(0.0, 1.0)).collect();
        let gesamt = laengen.iter().sum::<f32>() + luecken.iter().skip(1).sum::<f32>();
        let mut u = mitte_u - gesamt / 2.0;
        laengen
            .into_iter()
            .enumerate()
            .map(|(k, l)| {
                if k > 0 {
                    u += luecken[k];
                }
                let m = u + l / 2.0;
                u += l;
                (m, l)
            })
            .collect()
    }

    /// Maßstab, damit das Dock in die Vorschau passt: 1.0 = Originalgröße, sonst kleiner.
    pub fn massstab(lang_noetig: f32, quer_noetig: f32, lang_platz: f32, quer_platz: f32) -> f32 {
        let m = (lang_platz / lang_noetig.max(1.0)).min(quer_platz / quer_noetig.max(1.0));
        m.clamp(0.05, 1.0)
    }

    /// Wo sitzt die Dock-Mitte entlang der Vorschau? (`position` 0..1 wie in der Config)
    pub fn mitte_entlang(anfang: f32, ende: f32, laenge: f32, position: f32) -> f32 {
        let spiel = ((ende - anfang) - laenge).max(0.0);
        if ende - anfang <= laenge {
            (anfang + ende) / 2.0
        } else {
            anfang + laenge / 2.0 + position.clamp(0.0, 1.0) * spiel
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn mitten_sind_symmetrisch() {
            let t = [false, false, true, false];
            let m = grund_mitten(&t, 48.0, 10.0, 500.0);
            let laenge = grund_laenge(&t, 48.0, 10.0);
            assert!((m[0] - (500.0 - laenge / 2.0 + 24.0)).abs() < 1e-3);
            assert!((m[3] - (500.0 + laenge / 2.0 - 24.0)).abs() < 1e-3);
            // Trennlinie ist schmaler
            assert!((m[2] - m[1]) < 48.0 + 10.0);
        }

        #[test]
        fn ohne_zoom_gleich_wie_grund() {
            let t = [false, true, false, false, false];
            let z = [1.0; 5];
            let a = anordnen(&t, &z, &[], 40.0, 8.0, 300.0);
            let g = grund_mitten(&t, 40.0, 8.0, 300.0);
            for (x, y) in a.iter().zip(&g) {
                assert!((x.0 - y).abs() < 1e-3);
            }
        }

        #[test]
        fn zoom_bleibt_mittig() {
            let t = [false; 3];
            let a = anordnen(&t, &[1.0, 1.6, 1.0], &[], 48.0, 10.0, 0.0);
            let anfang = a[0].0 - a[0].1 / 2.0;
            let ende = a[2].0 + a[2].1 / 2.0;
            assert!((anfang + ende).abs() < 1e-3);
            assert!((a[1].1 - 48.0 * 1.6).abs() < 1e-3);
        }

        #[test]
        fn leeres_dock() {
            assert!(grund_mitten(&[], 48.0, 10.0, 0.0).is_empty());
            assert_eq!(grund_laenge(&[], 48.0, 10.0), 0.0);
            assert!(anordnen(&[], &[], &[], 48.0, 10.0, 0.0).is_empty());
        }

        #[test]
        fn halb_da_macht_halb_platz() {
            let t = [false; 3];
            let voll = anordnen(&t, &[1.0; 3], &[1.0; 3], 48.0, 10.0, 0.0);
            let halb = anordnen(&t, &[1.0; 3], &[1.0, 1.0, 0.5], 48.0, 10.0, 0.0);
            let laenge = |v: &[(f32, f32)]| v[2].0 + v[2].1 / 2.0 - (v[0].0 - v[0].1 / 2.0);
            assert!((laenge(&voll) - laenge(&halb) - 29.0).abs() < 1e-3); // (48 + 10) / 2
        }

        #[test]
        fn welle() {
            assert!((zoom_anteil(0.0, true) - 1.0).abs() < 1e-6);
            assert!(zoom_anteil(1.0, true) < 0.4 && zoom_anteil(1.0, true) > 0.3);
            assert_eq!(zoom_anteil(0.6, false), 0.0);
            assert_eq!(zoom_anteil(0.4, false), 1.0);
        }

        #[test]
        fn massstab_passt_immer() {
            // passt → Originalgröße
            assert_eq!(massstab(500.0, 100.0, 800.0, 200.0), 1.0);
            // zu lang → genau so klein, dass es passt
            let m = massstab(1600.0, 100.0, 800.0, 200.0);
            assert!((m - 0.5).abs() < 1e-6);
            // extreme Werte: nie 0, nie größer 1
            assert!(massstab(1e9, 1e9, 10.0, 10.0) >= 0.05);
            assert!(massstab(0.0, 0.0, 10.0, 10.0) <= 1.0);
        }

        #[test]
        fn position_entlang() {
            assert_eq!(mitte_entlang(0.0, 1000.0, 200.0, 0.5), 500.0);
            assert_eq!(mitte_entlang(0.0, 1000.0, 200.0, 0.0), 100.0);
            assert_eq!(mitte_entlang(0.0, 1000.0, 200.0, 1.0), 900.0);
            // länger als der Platz → mittig
            assert_eq!(mitte_entlang(0.0, 100.0, 200.0, 0.0), 50.0);
        }
    }
}

/// Was man in der Vorschau vorführen kann (Knöpfe auf der Seite "Animationen")
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Vorfuehrung {
    Drueberfahren,
    Klicken,
    Starten,
    Hinzufuegen,
    Entfernen,
    Sortieren,
    Laufend,
    Namensschild,
    Einblenden,
    Ausblenden,
}

/// Animations-Zustand eines Eintrags (wie DockApp im echten Dock)
#[derive(Clone, Copy)]
struct VApp {
    zoom: Feder,
    kachel: Feder,
    punkt: Feder,
    da: Feder,
    druck: Feder,
    hoch: Feder,
    glanz: Feder,
    versatz: Feder,
    start: Option<f64>, // "App startet" seit (egui-Zeit)
    stups: Option<f64>, // "Hüpfer" beim Drüberfahren seit
    weg: bool,          // Vorführung "Entfernen": verschwindet gerade
    aussehen: Verformung,
}

impl VApp {
    fn neu(da: f32, punkt: f32) -> Self {
        VApp {
            zoom: Feder::neu(1.0),
            kachel: Feder::neu(0.0),
            punkt: Feder::neu(punkt),
            da: Feder::neu(da),
            druck: Feder::neu(1.0),
            hoch: Feder::neu(0.0),
            glanz: Feder::neu(0.0),
            versatz: Feder::neu(0.0),
            start: None,
            stups: None,
            weg: false,
            aussehen: Verformung::default(),
        }
    }
}

/// Zustand der Vorschau (Federn, Icons, das fertige Bild)
#[derive(Default)]
pub struct Vorschau {
    dock_id: Option<u32>,
    apps: Vec<AppEintrag>, // für diese Apps sind die Icons geladen
    originale: HashMap<(String, Option<String>), Option<Icon>>, // Icons (192 px) — über Dock-Wechsel hinweg
    icons: Vec<Option<Icon>>, // je App (Trennlinie → None)
    klein: Vec<(Option<Icon>, Option<Icon>)>, // fertig verkleinert: normal + vergrößert
    klein_fuer: (i32, i32), // ... für diese Pixelgrößen

    // Federn wie im echten Dock
    bereit: bool,
    g: Feder,       // Icon-Größe (Config-Pixel)
    lage: Feder,    // Position entlang der Kante 0..1
    abstand: Feder, // Abstand zum Rand (Config-Pixel)
    zustand: Vec<VApp>,
    sicht: Feder,     // Deckkraft des ganzen Docks (Vorführung "Dock erscheint")
    einfahren: Feder, // ... "Hereingleiten"
    versteckt: Feder, // Vorführung "Automatisch ausblenden"
    hover_zuletzt: Option<usize>,
    vorfuehrung: Option<(Vorfuehrung, usize, f64)>, // was, an welchem Icon, seit wann
    tipp: Option<(usize, f64)>,                     // Maus ruht auf Icon k seit Zeitpunkt
    tipp_deck: Feder,
    tipp_zuletzt: Option<(String, Rect)>, // Name + Icon (zum Ausblenden)

    // Vom letzten Bild (für die Maus — wie im Dock)
    trenner: Vec<bool>,
    letzte_bg: Rechteck,
    letzte_icons: Vec<Rechteck>,

    // Das fertige Bild
    puffer: Vec<u32>,
    textur: Option<egui::TextureHandle>,
    signatur: u64,
}

impl Vorschau {
    /// Dock gewechselt → Federn neu einrichten (kein Hereinfliegen)
    fn wechsel(&mut self, id: u32) {
        self.dock_id = Some(id);
        self.bereit = false;
        self.tipp = None;
        self.tipp_deck = Feder::neu(0.0);
        self.tipp_zuletzt = None;
        self.letzte_icons.clear();
        self.letzte_bg = Rechteck::default();
        self.vorfuehrung = None;
        self.hover_zuletzt = None;
    }

    /// Eine Animation vorführen (Knöpfe auf der Seite "Animationen")
    pub fn vorfuehren(&mut self, was: Vorfuehrung, an: &Animationen, jetzt: f64) {
        let apps: Vec<usize> =
            (0..self.zustand.len()).filter(|&k| !self.trenner.get(k).copied().unwrap_or(true)).collect();
        // Eine laufende Vorführung abbrechen (ein "entferntes" Icon gleich wieder holen)
        for z in self.zustand.iter_mut().filter(|z| z.weg) {
            z.weg = false;
        }
        let mitte = apps.get(apps.len() / 2).copied();
        let k = match was {
            Vorfuehrung::Hinzufuegen | Vorfuehrung::Entfernen => apps.last().copied(),
            _ => mitte,
        };
        match (was, k) {
            (Vorfuehrung::Starten, Some(k)) => self.zustand[k].start = Some(jetzt),
            (Vorfuehrung::Hinzufuegen, Some(k)) => self.zustand[k].da = Feder::neu(0.0),
            (Vorfuehrung::Entfernen, Some(k)) => self.zustand[k].weg = true,
            (Vorfuehrung::Sortieren, Some(k)) => {
                // Zwei Nachbarn tauschen sichtbar die Plätze (gleiten an ihren Platz zurück)
                let naechster = apps.iter().copied().find(|&j| j > k);
                if let (Some(j), Some(a), Some(b)) =
                    (naechster, self.letzte_icons.get(k), naechster.and_then(|j| self.letzte_icons.get(j)))
                {
                    let d = (b.x + b.b / 2.0) - (a.x + a.b / 2.0);
                    self.zustand[k].versatz = Feder::neu(d);
                    self.zustand[j].versatz = Feder::neu(-d);
                }
            }
            (Vorfuehrung::Laufend, _) => {
                for z in self.zustand.iter_mut().filter(|z| z.punkt.wert > 0.5) {
                    z.punkt = Feder::neu(0.0);
                }
            }
            (Vorfuehrung::Einblenden, _) => {
                let n = self.zustand.len();
                for (i, z) in self.zustand.iter_mut().enumerate() {
                    if let Some(start) = effekte::einblenden_start(&an.einblenden, i, n) {
                        z.da = Feder::neu(start);
                    }
                }
                if effekte::einblenden_gleiten(&an.einblenden) {
                    self.einfahren = Feder::neu(1.0);
                }
                self.sicht = Feder::neu(if effekte::einblenden_sofort(&an.einblenden) { 1.0 } else { 0.0 });
            }
            _ => {}
        }
        self.vorfuehrung = Some((was, k.unwrap_or(0), jetzt));
    }

    /// Icons der Apps laden (aus dem Icon-Zwischenspeicher — schnell)
    fn icons_laden(&mut self, apps: &[AppEintrag]) {
        self.apps = apps.to_vec();
        self.icons = apps
            .iter()
            .map(|app| {
                if app.ist_trenner() {
                    return None;
                }
                self.originale
                    .entry((app.pfad.clone(), app.icon.clone()))
                    .or_insert_with(|| icons::lade_fuer(app))
                    .clone()
            })
            .collect();
        self.klein.clear();
        self.klein_fuer = (0, 0);
    }

    /// Icons in passender Größe bereitlegen (gute Qualität — wie das Dock es auch macht)
    fn icons_skalieren(&mut self, normal: i32, gross: i32) {
        self.klein = self
            .icons
            .iter()
            .map(|i| match i {
                Some(i) => (Some(icons::verkleinern(i, normal.max(4))), Some(icons::verkleinern(i, gross.max(4)))),
                None => (None, None),
            })
            .collect();
        self.klein_fuer = (normal, gross);
    }

    /// Die Vorschau zeigen. `index`: welches Dock aus `config`, `hoehe`: Höhe in Punkten.
    pub fn zeigen(&mut self, ui: &mut egui::Ui, config: &Config, index: usize, hoehe: f32) {
        let ctx = ui.ctx().clone();
        let Some(dock) = config.docks.get(index) else { return };
        if self.dock_id != Some(dock.id) {
            self.wechsel(dock.id);
        }
        if self.apps != dock.apps {
            self.icons_laden(&dock.apps);
        }
        let e = &dock.einstellungen;
        let kante = dock.kante;
        let waagrecht = kante.waagrecht();
        let n = dock.apps.len();
        let trenner: Vec<bool> = dock.apps.iter().map(|a| a.ist_trenner()).collect();

        // ── Zielwerte (in Config-Pixeln bei 100 %) ──────────
        // Icon-Größe wie im Dock: wie eingestellt — oder kleiner, wenn sonst nicht alle auf den Bildschirm passen
        let umfeld = lage::umfeld_aus_config(config, index);
        let g_ziel = lage::icon_px(kante, e, n, &umfeld) / umfeld.s;
        let (a, innen) = (e.icon_abstand as f32, e.innenabstand as f32);
        let zoom_max = e.hover_zoom.max(1.0);

        // ── Fläche ──────────────────────────────────────────
        let breite = ui.available_width();
        let (rahmen, antwort) = ui.allocate_exact_size(Vec2::new(breite, hoehe), Sense::click());
        let p = ui.painter_at(rahmen);
        tapete(&p, rahmen);
        let mut bereich = rahmen;
        if kante == Kante::Unten {
            taskleiste(&p, rahmen);
            bereich.max.y -= TASKLEISTE;
        }
        let (lang_platz, quer_platz) = if waagrecht {
            (bereich.width() - 2.0 * RAND, bereich.height() - RAND)
        } else {
            (bereich.height() - 2.0 * RAND, bereich.width() - RAND)
        };

        // ── Maßstab: passt das Dock in Originalgröße? ───────
        let ruhe_laenge =
            rechnung::grund_laenge(&trenner, g_ziel, a).max(if n == 0 { g_ziel } else { 0.0 }) + 2.0 * innen;
        let welle_extra = g_ziel * (zoom_max - 1.0) * if e.welle { 1.8 } else { 1.0 };
        let tipp_platz = if e.namen_zeigen { 34.0 } else { 8.0 };
        let dicke = 2.0 * innen + g_ziel;
        let quer_dock = dicke + g_ziel * (zoom_max - 1.0) + tipp_platz;
        let m = rechnung::massstab(
            ruhe_laenge + welle_extra,
            quer_dock + e.abstand_unten.min(8) as f32,
            lang_platz,
            quer_platz,
        );

        // ── Federn einen Schritt weiter (dieselben Animationen wie im Dock, effekte.rs) ──
        let an = config.allgemein.animationen;
        let jetzt = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 1.0 / 30.0);
        let laeuft_demo = |k: usize| {
            // "Läuft gerade": in der Vorschau die 1. und 3. App, damit man die Anzeige sieht
            let nr = trenner[..k].iter().filter(|t| !**t).count();
            !trenner[k] && (nr == 0 || nr == 2)
        };
        let punkt_start: Vec<f32> = (0..n).map(|k| if laeuft_demo(k) && e.laeuft_punkt { 1.0 } else { 0.0 }).collect();
        if !self.bereit {
            self.g = Feder::neu(g_ziel);
            self.lage = Feder::neu(dock.position);
            self.abstand = Feder::neu(e.abstand_unten as f32);
            self.zustand = (0..n).map(|k| VApp::neu(1.0, punkt_start[k])).collect();
            self.sicht = Feder::neu(1.0);
            self.einfahren = Feder::neu(0.0);
            self.versteckt = Feder::neu(0.0);
            self.bereit = true;
        }
        // Apps dazugekommen (z. B. im Reiter "Apps")? Die neuen ploppen auf — wie im Dock
        while self.zustand.len() < n {
            let k = self.zustand.len();
            self.zustand.push(VApp::neu(0.0, punkt_start[k]));
        }
        self.zustand.truncate(n);
        self.trenner = trenner.clone();
        let mut bewegt = false;
        let g_bewegt = self.g.schritt(g_ziel, dt, anim::POSITION, 0.05);
        bewegt |= g_bewegt;
        bewegt |= self.lage.schritt(dock.position, dt, anim::POSITION, 0.0005);
        bewegt |= self.abstand.schritt(e.abstand_unten as f32, dt, anim::POSITION, 0.05);

        // Vorführung (Knöpfe auf der Seite "Animationen") — läuft ein paar Sekunden
        let vorf = self.vorfuehrung.filter(|(_, _, seit)| jetzt - seit < 2.6);
        if vorf.is_none() {
            self.vorfuehrung = None;
        } else {
            bewegt = true;
        }
        let alter =
            |was: Vorfuehrung| vorf.filter(|(v, _, _)| *v == was).map(|(_, k, seit)| (k, (jetzt - seit) as f32));

        // ── Maße in Punkten ─────────────────────────────────
        let g = self.g.wert * m;
        let (a_p, innen_p) = (a * m, innen * m);
        let dicke_p = 2.0 * innen_p + g;
        // Abstand zum Rand: maßstabsgetreu — passt er nicht ganz, wird er gekürzt (steht dann dran)
        let abstand_voll = self.abstand.wert * m;
        let abstand_max = (quer_platz - (dicke_p + g * (zoom_max - 1.0) + tipp_platz * m)).max(0.0);
        let abstand_p = abstand_voll.min(abstand_max);
        let gekuerzt = e.abstand_unten as f32 * m > abstand_max + 0.5;
        let (anfang, ende) = if waagrecht { (RAND, bereich.width() - RAND) } else { (RAND, bereich.height() - RAND) };
        let ruhe_p = rechnung::grund_laenge(&trenner, g, a_p).max(if n == 0 { g } else { 0.0 }) + 2.0 * innen_p;
        let mitte_u = rechnung::mitte_entlang(anfang, ende, ruhe_p, self.lage.wert);

        // Ganzes Dock: erscheinen / in den Rand fahren (nur bei den Vorführungen)
        let versteckt_ziel = if alter(Vorfuehrung::Ausblenden).is_some_and(|(_, t)| t < 1.0) { 1.0 } else { 0.0 };
        bewegt |= self.versteckt.schritt(versteckt_ziel, dt, effekte::ausblenden_feder(&an), 0.002);
        bewegt |= self.einfahren.schritt(0.0, dt, effekte::einblenden_feder(&an.einblenden, true), 0.002);
        bewegt |= self.sicht.schritt(1.0, dt, effekte::einblenden_feder(&an.einblenden, false), 0.01);
        let draussen = (self.versteckt.wert.clamp(0.0, 1.05) + self.einfahren.wert.clamp(0.0, 1.05)).min(1.05);
        let kante_w = abstand_p - draussen * (abstand_p + dicke_p + 6.0 * m);

        // ── Maus (in Dock-Koordinaten: u entlang, w von der Kante weg) ──
        let maus = antwort.hover_pos().map(|pos| zu_dock(kante, bereich, pos));
        let mut maus_drin = maus
            .is_some_and(|(u, w)| self.letzte_bg.enthaelt(u, w) || self.letzte_icons.iter().any(|r| r.enthaelt(u, w)));
        let mut mu = maus.map_or(f32::MIN, |(u, _)| u);
        let schritt = (g + a_p).max(1.0);
        let grund = rechnung::grund_mitten(&trenner, g, a_p, mitte_u);
        // Vorführung "Drüberfahren": so, als wäre die Maus auf dem mittleren Icon
        if let Some(u) = alter(Vorfuehrung::Drueberfahren).filter(|(_, t)| *t < 1.4).and_then(|(k, _)| grund.get(k)) {
            maus_drin = true;
            mu = *u;
        }
        let hover = (0..n).find(|&k| maus_drin && !trenner[k] && (mu - grund[k]).abs() <= schritt / 2.0);
        // Klicken in der Vorschau: wie im Dock eindrücken — beim Loslassen "startet" die App
        if antwort.clicked() {
            if let Some(k) = hover {
                self.zustand[k].start = Some(jetzt);
            }
        }
        let gedrueckt = if antwort.is_pointer_button_down_on() { hover } else { None }
            .or(alter(Vorfuehrung::Klicken).filter(|(_, t)| *t < 0.3).map(|(k, _)| k));

        let hz = effekte::hover(&an.hover);
        let hover_art = effekte::hover_feder(&an.hover);
        for k in 0..n {
            let entfernung = (mu - grund[k]).abs() / schritt;
            let anteil = if maus_drin && !trenner[k] { rechnung::zoom_anteil(entfernung, e.welle) } else { 0.0 };
            let z = &mut self.zustand[k];
            bewegt |= z.zoom.schritt(1.0 + (zoom_max - 1.0) * anteil * hz.zoom, dt, hover_art, 0.001);
            bewegt |= z.hoch.schritt(anteil * hz.hoch * g, dt, hover_art, 0.02);
            bewegt |= z.glanz.schritt(if hover == Some(k) { hz.glanz } else { 0.0 }, dt, hover_art, 0.005);
            bewegt |= z.kachel.schritt(if hover == Some(k) { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
            bewegt |= z.punkt.schritt(punkt_start[k], dt, effekte::laufend_feder(&an.laufend), 0.005);
            bewegt |= z.da.schritt(if z.weg { 0.0 } else { 1.0 }, dt, effekte::da_feder(&an, !z.weg), 0.002);
            let druck_ziel = if gedrueckt == Some(k) { effekte::klick_ziel(&an.klick) } else { 1.0 };
            bewegt |= z.druck.schritt(druck_ziel, dt, effekte::klick_feder(&an.klick), 0.002);
            bewegt |= z.versatz.schritt(0.0, dt, effekte::sortieren_feder(&an), 0.05);
            // Vorführung "Entfernen": kurz weg lassen, dann ploppt es wieder auf
            if z.weg && z.da.wert < 0.01 && alter(Vorfuehrung::Entfernen).is_none_or(|(_, t)| t > 1.1) {
                z.weg = false;
                z.da = Feder::neu(0.0);
                bewegt = true;
            }
            if z.start.is_some() || z.stups.is_some() {
                bewegt = true;
            }
        }
        // "Hüpfer" beim Drüberfahren: einmal, sobald die Maus auf ein neues Icon kommt
        if hover != self.hover_zuletzt {
            if let Some(k) = hover.filter(|_| hz.huepfer) {
                self.zustand[k].stups = Some(jetzt);
            }
            self.hover_zuletzt = hover;
        }

        // ── Layout ──────────────────────────────────────────
        let zooms: Vec<f32> = self.zustand.iter().map(|z| z.zoom.wert).collect();
        let das: Vec<f32> = self.zustand.iter().map(|z| z.da.wert).collect();
        let plaetze = rechnung::anordnen(&trenner, &zooms, &das, g, a_p, mitte_u);
        let mut icon_rects: Vec<Rechteck> = Vec::with_capacity(n);
        for (k, (mitte, laenge)) in plaetze.iter().enumerate() {
            let z = &mut self.zustand[k];
            let mitte = mitte + z.versatz.wert;
            if trenner[k] {
                icon_rects.push(Rechteck { x: mitte - laenge / 2.0, y: kante_w + innen_p, b: *laenge, h: g });
                continue;
            }
            let start = z.start.and_then(|s| effekte::starten(&an.starten, (jetzt - s) as f32));
            if start.is_none() {
                z.start = None;
            }
            let huepfer = z.stups.and_then(|s| effekte::hover_huepfer(&an.hover, (jetzt - s) as f32));
            if huepfer.is_none() {
                z.stups = None;
            }
            let v = effekte::erscheinen(&an, z.da.wert, z.weg)
                .mit(effekte::klick(&an.klick, z.druck.wert))
                .mit(start.unwrap_or_default());
            z.aussehen = v;
            let groesse = g * z.zoom.wert * v.skala;
            icon_rects.push(Rechteck {
                x: mitte - groesse / 2.0 + v.du * g,
                y: kante_w + innen_p + v.dw * g + z.hoch.wert + huepfer.unwrap_or(0.0) * g,
                b: groesse,
                h: groesse,
            });
        }
        let (von, bis) = plaetze
            .iter()
            .zip(&self.zustand)
            .map(|((m, l), z)| (m + z.versatz.wert - l / 2.0, m + z.versatz.wert + l / 2.0))
            .fold((f32::MAX, f32::MIN), |(x, y), (p, q)| (x.min(p), y.max(q)));
        let bg = if n == 0 || von > bis {
            Rechteck { x: mitte_u - g / 2.0 - innen_p, y: kante_w, b: g + 2.0 * innen_p, h: dicke_p }
        } else {
            Rechteck { x: von - innen_p, y: kante_w, b: bis - von + 2.0 * innen_p, h: dicke_p }
        };
        self.letzte_bg = bg;
        self.letzte_icons = icon_rects.clone();

        // ── Icons in passender Pixelgröße (erst wenn die Größe zur Ruhe gekommen ist) ──
        let ppp = ctx.pixels_per_point();
        let ziel_px = ((g_ziel * m * ppp).round() as i32, (g_ziel * m * zoom_max * ppp).round() as i32);
        let fehlen = self.klein.len() != self.icons.len();
        if ziel_px != self.klein_fuer && (!g_bewegt || fehlen) {
            self.icons_skalieren(ziel_px.0, ziel_px.1);
        } else if ziel_px != self.klein_fuer {
            bewegt = true;
        }

        // ── Malen (nur wenn sich etwas geändert hat) ────────
        // Fläche: das Dock + alles, was gerade hüpft, fällt oder leuchtet (wie im Dock)
        let polster = 4.0 * m * zoom_max + 3.0;
        let (mut von_u, mut bis_u) = (bg.x - polster, bg.x + bg.b + polster);
        let mut bis_w = kante_w + dicke_p + g * (zoom_max - 1.0) + polster;
        for r in &icon_rects {
            let r = r.vergroessert((r.b * 0.22).max(6.0 * m));
            von_u = von_u.min(r.x);
            bis_u = bis_u.max(r.x + r.b);
            bis_w = bis_w.max(r.y + r.h);
        }
        let flaeche_d = Rechteck { x: von_u, y: kante_w - 2.0, b: bis_u - von_u, h: bis_w - (kante_w - 2.0) };
        let flaeche = abbilden(kante, bereich, flaeche_d);
        let (px_b, px_h) = ((flaeche.width() * ppp).ceil() as i32, (flaeche.height() * ppp).ceil() as i32);
        let stil = Stil::von(e);
        let signatur = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let q = |v: f32| (v * 16.0).round() as i64;
            (
                px_b,
                px_h,
                kante as u8,
                e.hintergrund,
                e.rand,
                e.hover_farbe,
                q(e.ecken_radius),
                q(e.rand_breite),
                q(m),
                q(ppp),
            )
                .hash(&mut h);
            (q(flaeche_d.x), q(flaeche_d.y), self.klein_fuer).hash(&mut h);
            // Welche Icons in welcher Reihenfolge (sonst bliebe nach Umsortieren das alte Bild stehen)
            for app in &self.apps {
                (&app.pfad, &app.icon).hash(&mut h);
            }
            (an.trennlinie, an.punkt, an.laufend.stil).hash(&mut h);
            for (r, z) in icon_rects.iter().zip(&self.zustand) {
                let v = z.aussehen;
                (q(r.x), q(r.y), q(r.b), q(r.h), q(z.kachel.wert), q(z.punkt.wert), q(z.da.wert)).hash(&mut h);
                (q(v.deck), q(v.glanz + z.glanz.wert), q(v.hell)).hash(&mut h);
            }
            h.finish()
        };
        if signatur != self.signatur || self.textur.is_none() {
            self.signatur = signatur;
            self.malen(
                &ctx,
                MalAuftrag {
                    px: (px_b.max(1), px_h.max(1)),
                    flaeche_d,
                    kante,
                    m,
                    ppp,
                    bg,
                    icon_rects: &icon_rects,
                    trenner: &trenner,
                    g,
                    e,
                    stil: &stil,
                    an,
                },
            );
        }
        if let Some(tex) = &self.textur {
            let deck = if dock.aktiv { 1.0 } else { 0.35 } * self.sicht.wert.clamp(0.0, 1.0);
            // Was in den Rand fährt, verschwindet dort (wie am echten Bildschirm)
            let p = p.with_clip_rect(bereich.intersect(rahmen));
            p.image(
                tex.id(),
                flaeche,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::from_white_alpha((deck * 255.0) as u8),
            );
        }

        // ── Namensschild ────────────────────────────────────
        let tipp_vorf = alter(Vorfuehrung::Namensschild).filter(|(_, t)| *t < 1.8).map(|(k, _)| k);
        let tipp_fuer = tipp_vorf.or(hover.filter(|_| e.namen_zeigen));
        match (tipp_fuer, self.tipp) {
            (Some(k), Some((alt, _))) if alt == k => {}
            (Some(k), _) => self.tipp = Some((k, jetzt)),
            (None, _) => self.tipp = None,
        }
        let schon_da = self.tipp_deck.wert > 0.05;
        let zeigen = match tipp_vorf {
            Some(k) => Some((k, jetzt)), // Vorführung: ohne Warten
            None => self.tipp.filter(|(_, seit)| schon_da || jetzt - seit >= TIPP_VERZOEGERUNG),
        };
        if let Some((k, _)) = zeigen {
            let anker = abbilden(kante, bereich, icon_rects[k]);
            self.tipp_zuletzt = Some((dock.apps[k].name.clone(), anker));
        } else if let Some((_, seit)) = self.tipp {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (TIPP_VERZOEGERUNG - (jetzt - seit)).max(0.0),
            ));
        }
        let tipp_art = effekte::namensschild_feder(&an.namensschild);
        bewegt |= self.tipp_deck.schritt(if zeigen.is_some() { 1.0 } else { 0.0 }, dt, tipp_art, 0.01);
        if let Some((name, anker)) = &self.tipp_zuletzt {
            if self.tipp_deck.wert > 0.01 {
                let versatz = effekte::namensschild(&an.namensschild, self.tipp_deck.wert);
                namensschild(&p, rahmen, name, *anker, kante, m, self.tipp_deck.wert, versatz, &stil);
            } else if zeigen.is_none() {
                self.tipp_zuletzt = None;
            }
        }

        // ── Beschriftungen ──────────────────────────────────
        // Das Maß zählt für die Info-Ecke wie das Dock: sie sucht sich eine Ecke, die beides frei lässt
        let mut belegt = flaeche;
        if gekuerzt && abstand_p > 12.0 {
            belegt = belegt.union(abstand_mass(&p, rahmen, kante, bereich, bg, abstand_p, e.abstand_unten));
        }
        // Die Info-Ecke tritt zurück, solange die Maus in der Vorschau ist (sie könnte sonst Zoom/Schild verdecken)
        let leise = ctx.animate_bool_with_time(antwort.id.with("leise"), antwort.hovered(), 0.2);
        let mut leiser = p.clone();
        leiser.multiply_opacity(1.0 - 0.8 * leise);
        infoecke(&leiser, rahmen, belegt, config, index, m, dock.aktiv);

        // Runde Ecken: die Ecken außerhalb mit der Fensterfarbe übermalen, dann ein feiner Rand
        let r = t::R_GROSS as f32;
        p.rect_stroke(
            rahmen.expand(6.0),
            CornerRadius::same((r + 6.0) as u8),
            Stroke::new(12.0, t::FENSTER),
            StrokeKind::Middle,
        );
        p.rect_stroke(rahmen, CornerRadius::same(t::R_GROSS), Stroke::new(1.0, t::LINIE), StrokeKind::Inside);

        if bewegt {
            ctx.request_repaint();
        }
        ui.add_space(A2);
    }

    /// Das Dock pixelgenau in den Puffer malen und als Bild hochladen
    fn malen(&mut self, ctx: &egui::Context, auftrag: MalAuftrag) {
        let MalAuftrag { px: (b_px, h_px), flaeche_d, kante, m, ppp, bg, icon_rects, trenner, g, e, stil, an } =
            auftrag;
        let groesse = (b_px * h_px) as usize;
        self.puffer.clear();
        self.puffer.resize(groesse, 0);
        let mut l = Leinwand { pixel: &mut self.puffer, breite: b_px, hoehe: h_px };

        // Dock-Koordinaten (Punkte) → Pixel im Puffer
        let ursprung = abbilden(kante, Rect::ZERO, flaeche_d);
        let lokal = |r: Rechteck| {
            let s = abbilden(kante, Rect::ZERO, r);
            Rechteck {
                x: (s.left() - ursprung.left()) * ppp,
                y: (s.top() - ursprung.top()) * ppp,
                b: s.width() * ppp,
                h: s.height() * ppp,
            }
        };
        let s = m * ppp; // entspricht der Skalierung "s" im echten Dock

        // 1) Hintergrund mit Rand
        l.abgerundet(
            lokal(bg),
            e.ecken_radius * s,
            e.rand_breite.max(0.0) * s,
            dock::farbe(e.hintergrund),
            dock::farbe(e.rand),
        );
        // Leeres Dock: "+"
        if icon_rects.is_empty() {
            dock::male_leer_plus(&mut l, lokal(bg).mitte(), g * ppp, s);
        }
        // 2) Leuchten, Hover-Kacheln, Icons, Lauf-Anzeige — wie im Dock (dock/malen.rs)
        for (k, r) in icon_rects.iter().enumerate() {
            let Some(z) = self.zustand.get(k) else { continue };
            if trenner[k] {
                dock::male_trenner(&mut l, &lokal, *r, an.trennlinie, m, e, z.da.wert.clamp(0.0, 1.0));
                continue;
            }
            let v = z.aussehen;
            let glanz = z.glanz.wert + v.glanz;
            if glanz > 0.01 {
                dock::male_glanz(&mut l, lokal(*r), stil.akzent, glanz * v.deck);
            }
            let kachel = (z.kachel.wert + v.hell).min(1.0);
            if kachel > 0.01 {
                let k_px = lokal(r.vergroessert(4.0 * m * z.zoom.wert));
                l.kachel(k_px, k_px.b * 0.24, dock::farbe(e.hover_farbe), kachel * v.deck);
                if v.hell > 1.0 {
                    let weiss = crate::render::Farbe { r: 255, g: 255, b: 255, a: 40 };
                    l.kachel(k_px, k_px.b * 0.24, weiss, (v.hell - 1.0).min(1.0));
                }
            }
            let ziel = lokal(*r);
            let icon = self.klein.get(k).and_then(|(normal, gross)| {
                if r.b <= g * 1.04 {
                    normal.as_ref()
                } else {
                    gross.as_ref().or(normal.as_ref())
                }
            });
            match icon {
                Some(icon) => l.icon(icon, ziel, v.deck),
                None => l.kachel(ziel, ziel.b * 0.22, PLATZHALTER_FARBE, v.deck),
            }
            if z.punkt.wert > 0.01 {
                let deck = v.deck.min(z.da.wert.clamp(0.0, 1.0));
                // Die 3. App hat in der Vorschau zwei Fenster offen, damit man "Mehrere Fenster" sieht
                let zweite_laufende = trenner[..k].iter().filter(|t| !**t).count() == 2;
                let fenster = if e.fenster_zahl && zweite_laufende { 2 } else { 1 };
                dock::male_laeuft(
                    &mut l,
                    &lokal,
                    *r,
                    kante,
                    an.punkt,
                    &an.laufend,
                    z.punkt.wert,
                    deck,
                    m,
                    stil,
                    fenster,
                );
            }
        }

        // 3) Hochladen (BGRA vormultipliziert → RGBA vormultipliziert)
        let bytes: Vec<u8> =
            self.puffer.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
        let bild = egui::ColorImage::from_rgba_premultiplied([b_px as usize, h_px as usize], &bytes);
        match &mut self.textur {
            Some(tex) => tex.set(bild, egui::TextureOptions::LINEAR),
            None => self.textur = Some(ctx.load_texture("dock_vorschau", bild, egui::TextureOptions::LINEAR)),
        }
    }
}

/// Alles, was zum Malen eines Bildes gebraucht wird
struct MalAuftrag<'a> {
    px: (i32, i32),
    flaeche_d: Rechteck,
    kante: Kante,
    m: f32,
    ppp: f32,
    bg: Rechteck,
    icon_rects: &'a [Rechteck],
    trenner: &'a [bool],
    g: f32,
    e: &'a crate::config::Einstellungen,
    stil: &'a Stil,
    an: Animationen,
}

/// Dock-Koordinaten (u entlang, w von der Kante weg; in Punkten) → Rechteck in der Vorschau
fn abbilden(kante: Kante, bereich: Rect, r: Rechteck) -> Rect {
    let (x, y, b, h) = match kante {
        Kante::Unten => (bereich.left() + r.x, bereich.bottom() - r.y - r.h, r.b, r.h),
        Kante::Oben => (bereich.left() + r.x, bereich.top() + r.y, r.b, r.h),
        Kante::Links => (bereich.left() + r.y, bereich.top() + r.x, r.h, r.b),
        Kante::Rechts => (bereich.right() - r.y - r.h, bereich.top() + r.x, r.h, r.b),
    };
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(b, h))
}

/// Punkt in der Vorschau → Dock-Koordinaten (u, w)
fn zu_dock(kante: Kante, bereich: Rect, p: Pos2) -> (f32, f32) {
    match kante {
        Kante::Unten => (p.x - bereich.left(), bereich.bottom() - p.y),
        Kante::Oben => (p.x - bereich.left(), p.y - bereich.top()),
        Kante::Links => (p.y - bereich.top(), p.x - bereich.left()),
        Kante::Rechts => (p.y - bereich.top(), bereich.right() - p.x),
    }
}

/// Hintergrund wie ein Desktop: ein ruhiges Schiefergrau, oben heller (nur ein Farbton,
/// damit die Farben des Docks selbst das Bunteste in der Vorschau sind)
fn tapete(p: &egui::Painter, r: Rect) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), Color32::from_rgb(58, 66, 86));
    mesh.colored_vertex(r.right_top(), Color32::from_rgb(48, 55, 74));
    mesh.colored_vertex(r.right_bottom(), Color32::from_rgb(30, 34, 46));
    mesh.colored_vertex(r.left_bottom(), Color32::from_rgb(38, 43, 58));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

/// Angedeutete Taskleiste unten
fn taskleiste(p: &egui::Painter, rahmen: Rect) {
    let leiste = Rect::from_min_max(Pos2::new(rahmen.left(), rahmen.bottom() - TASKLEISTE), rahmen.max);
    p.rect_filled(leiste, 0.0, Color32::from_rgba_unmultiplied(10, 10, 16, 215));
    for i in -2..=2 {
        let m = Pos2::new(leiste.center().x + i as f32 * 9.0, leiste.center().y);
        p.rect_filled(
            Rect::from_center_size(m, Vec2::splat(4.0)),
            CornerRadius::same(1),
            Color32::from_white_alpha(70),
        );
    }
}

/// Namensschild über dem Icon — gleiche Farben, Rundung und Abstände wie im Dock (tipp.rs)
#[allow(clippy::too_many_arguments)]
fn namensschild(
    p: &egui::Painter,
    rahmen: Rect,
    name: &str,
    icon: Rect,
    kante: Kante,
    m: f32,
    deck: f32,
    versatz: (f32, f32),
    stil: &Stil,
) {
    let farbe = |f: crate::render::Farbe, a: u8| Color32::from_rgba_unmultiplied(f.r, f.g, f.b, a);
    let schrift = t::fett((13.5 * m).max(9.0));
    let text = p.layout_no_wrap(name.to_string(), schrift, farbe(stil.schrift, 255));
    let (rand_x, rand_y) = (11.0 * m, 5.0 * m);
    let groesse = text.size() + Vec2::new(2.0 * rand_x, 2.0 * rand_y);
    let abstand = 8.0 * m + versatz.0 * m;
    let mitte = icon.center();
    let seitlich = if kante.waagrecht() { Vec2::new(versatz.1 * m, 0.0) } else { Vec2::new(0.0, versatz.1 * m) };
    let links_oben = match kante {
        Kante::Unten => Pos2::new(mitte.x - groesse.x / 2.0, icon.top() - groesse.y - abstand),
        Kante::Oben => Pos2::new(mitte.x - groesse.x / 2.0, icon.bottom() + abstand),
        Kante::Links => Pos2::new(icon.right() + abstand, mitte.y - groesse.y / 2.0),
        Kante::Rechts => Pos2::new(icon.left() - groesse.x - abstand, mitte.y - groesse.y / 2.0),
    } + seitlich;
    let x = links_oben.x.clamp(rahmen.left() + 4.0, (rahmen.right() - groesse.x - 4.0).max(rahmen.left() + 4.0));
    let y = links_oben.y.clamp(rahmen.top() + 4.0, (rahmen.bottom() - groesse.y - 4.0).max(rahmen.top() + 4.0));
    let r = Rect::from_min_size(Pos2::new(x, y), groesse);
    let a = |x: u8| (x as f32 * deck.clamp(0.0, 1.0)) as u8;
    let rund = CornerRadius::same((groesse.y * 0.32) as u8);
    p.rect_filled(r, rund, farbe(stil.schild, a(stil.schild.a)));
    p.rect_stroke(r, rund, Stroke::new(1.0 * m, farbe(stil.akzent, a(110))), StrokeKind::Inside);
    p.galley_with_override_text_color(
        Pos2::new(r.left() + rand_x, r.top() + rand_y),
        text,
        farbe(stil.schrift, a(255)),
    );
}

/// Ist der Abstand zum Rand gekürzt dargestellt? Dann ein kleines Maß mit dem echten Wert.
/// Gibt die Fläche zurück, die Linie und Beschriftung belegen.
#[allow(clippy::too_many_arguments)]
fn abstand_mass(
    p: &egui::Painter,
    rahmen: Rect,
    kante: Kante,
    bereich: Rect,
    bg: Rechteck,
    abstand_p: f32,
    wert: i32,
) -> Rect {
    let u = bg.x - 14.0;
    let linie = abbilden(kante, bereich, Rechteck { x: u, y: 0.0, b: 1.0, h: abstand_p });
    let farbe = Color32::from_white_alpha(150);
    let s = Stroke::new(1.0, farbe);
    let (a, b_) = if kante.waagrecht() {
        (Pos2::new(linie.center().x, linie.top()), Pos2::new(linie.center().x, linie.bottom()))
    } else {
        (Pos2::new(linie.left(), linie.center().y), Pos2::new(linie.right(), linie.center().y))
    };
    p.line_segment([a, b_], s);
    let quer = if kante.waagrecht() { Vec2::new(4.0, 0.0) } else { Vec2::new(0.0, 4.0) };
    for e in [a, b_] {
        p.line_segment([e - quer, e + quer], s);
    }
    let text = p.layout_no_wrap(format!("{wert} px"), t::normal(t::S_KLEIN), farbe);
    let g = text.size();
    let text_rect = if kante.waagrecht() {
        // Links neben die Linie — ist da kein Platz (Dock ganz links), dann rechts daneben
        let links = Rect::from_center_size(linie.center() - Vec2::new(8.0 + g.x / 2.0, 0.0), g);
        if links.left() >= rahmen.left() + 4.0 {
            links
        } else {
            Rect::from_center_size(linie.center() + Vec2::new(8.0 + g.x / 2.0, 0.0), g)
        }
    } else {
        let oben = Rect::from_center_size(linie.center() - Vec2::new(0.0, 10.0 + g.y / 2.0), g);
        if oben.top() >= rahmen.top() + 4.0 {
            oben
        } else {
            Rect::from_center_size(linie.center() + Vec2::new(0.0, 10.0 + g.y / 2.0), g)
        }
    };
    p.galley(text_rect.min, text, farbe);
    Rect::from_two_pos(a, b_).expand(4.0).union(text_rect)
}

/// Kleine Ecke mit Bildschirm-Übersicht (wo sitzen die Docks?) und Maßstab
/// `dock`: wo das Dock in der Vorschau liegt — die Info-Ecke sucht sich die Ecke, die es nicht verdeckt
fn infoecke(p: &egui::Painter, rahmen: Rect, dock_flaeche: Rect, config: &Config, index: usize, m: f32, aktiv: bool) {
    let schirme = lage::bildschirme();
    let dock = &config.docks[index];
    let schirm = lage::aufloesen(&schirme, &dock.bildschirm).clone();
    let (sb, sh) = ((schirm.ganz.right - schirm.ganz.left) as f32, (schirm.ganz.bottom - schirm.ganz.top) as f32);
    let karte_h = 34.0;
    let karte_b = (karte_h * sb / sh.max(1.0)).clamp(40.0, 70.0);

    // Text daneben
    let nummer = schirme.iter().position(|b| b.name == schirm.name).unwrap_or(0) + 1;
    let zeile1 = match (aktiv, schirme.len() > 1) {
        (false, _) => tr("Ausgeschaltet").to_string(),
        (true, true) => trf("Bildschirm {nummer}", &[("nummer", &nummer)]),
        (true, false) => tr("Vorschau").to_string(),
    };
    let zeile2 = if m >= 0.995 {
        tr("Originalgröße").to_string()
    } else {
        trf("Verkleinert · {prozent} %", &[("prozent", &format!("{:.0}", m * 100.0))])
    };
    let schrift = t::normal(t::S_KLEIN);
    let text_b = [&zeile1, &zeile2]
        .iter()
        .map(|z| p.layout_no_wrap(z.to_string(), schrift.clone(), Color32::WHITE).size().x)
        .fold(0.0, f32::max);
    let gesamt = Vec2::new(karte_b + 10.0 + text_b + 20.0, karte_h + 14.0);

    // In die Ecke, die das Dock frei lässt
    let rand = 8.0;
    // Erste Ecke (oben links, oben rechts, unten links, unten rechts), die das Dock nicht
    // überdeckt — feste Reihenfolge, damit die Ecke beim Regler-Ziehen nicht hin und her springt.
    // Überdeckt jede das Dock, nimmt sie die, die am weitesten weg ist.
    let ecken = [
        rahmen.left_top() + Vec2::new(rand, rand),
        Pos2::new(rahmen.right() - rand - gesamt.x, rahmen.top() + rand),
        Pos2::new(rahmen.left() + rand, rahmen.bottom() - rand - gesamt.y),
        Pos2::new(rahmen.right() - rand - gesamt.x, rahmen.bottom() - rand - gesamt.y),
    ];
    let frei = |ecke: &Pos2| !Rect::from_min_size(*ecke, gesamt).expand(4.0).intersects(dock_flaeche);
    let weite = |ecke: &Pos2| Rect::from_min_size(*ecke, gesamt).center().distance(dock_flaeche.center());
    let ecke = ecken
        .iter()
        .copied()
        .find(frei)
        .or_else(|| ecken.iter().copied().max_by(|a, b| weite(a).total_cmp(&weite(b))))
        .unwrap_or(rahmen.min);
    let kasten = Rect::from_min_size(ecke, gesamt);
    p.rect_filled(kasten, CornerRadius::same(t::R_MITTEL), Color32::from_black_alpha(90));

    // Mini-Bildschirm mit allen eingeschalteten Docks darauf
    let karte = Rect::from_min_size(kasten.min + Vec2::new(7.0, 7.0), Vec2::new(karte_b, karte_h));
    p.rect_filled(karte, CornerRadius::same(3), Color32::from_white_alpha(18));
    p.rect_stroke(karte, CornerRadius::same(3), Stroke::new(1.0, Color32::from_white_alpha(70)), StrokeKind::Inside);
    let fx = karte.width() / sb.max(1.0);
    let fy = karte.height() / sh.max(1.0);
    for (i, d) in config.docks.iter().enumerate() {
        if !d.aktiv && i != index {
            continue;
        }
        if lage::aufloesen(&schirme, &d.bildschirm).name != schirm.name {
            continue;
        }
        let u = lage::umfeld_aus_config(config, i);
        let r = lage::rechteck(d.kante, d.position, &d.einstellungen, d.apps.len(), &u);
        let mini = Rect::from_min_size(
            Pos2::new(
                karte.left() + (r.x - schirm.ganz.left as f32) * fx,
                karte.top() + (r.y - schirm.ganz.top as f32) * fy,
            ),
            Vec2::new((r.b * fx).max(3.0), (r.h * fy).max(3.0)),
        );
        let farbe = if i == index { t::AKZENT } else { Color32::from_white_alpha(120) };
        p.rect_filled(mini.intersect(karte.shrink(1.0)), CornerRadius::same(1), farbe);
    }

    let x = karte.right() + 10.0;
    p.text(
        Pos2::new(x, karte.center().y - 7.0),
        egui::Align2::LEFT_CENTER,
        zeile1,
        schrift.clone(),
        Color32::from_white_alpha(225),
    );
    p.text(
        Pos2::new(x, karte.center().y + 8.0),
        egui::Align2::LEFT_CENTER,
        zeile2,
        schrift,
        Color32::from_white_alpha(150),
    );
}
