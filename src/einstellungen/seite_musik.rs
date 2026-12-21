// einstellungen/seite_musik.rs — Seite "Widgets": kleine Karten, die an einem Dock hängen
// (Lautstärke, Musik-Player — weitere kommen dazu). Jedes Widget gibt es nur einmal. Hier wählt man, an welchem Dock und auf welcher Seite sie sitzen.

use super::bausteine as b;
use super::thema::{self as t, A1, A5};
use super::EinstellungsApp;
use crate::config::{DockConfig, Kante, Lautstaerke, Player};
use crate::sprache::{tr, trk};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

impl EinstellungsApp {
    pub(super) fn seite_musik(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, tr("Widgets"), tr("Kleine Karten, die an einem Dock hängen"));
        ui.add_space(A5 - A1);
        b::rollbereich(ui, "musik", |ui| self.musik_inhalt(ui));
    }

    pub(super) fn musik_inhalt(&mut self, ui: &mut egui::Ui) {
        self.lautstaerke_gruppe(ui);
        self.player_gruppe(ui);
    }

    fn lautstaerke_gruppe(&mut self, ui: &mut egui::Ui) {
        let docks = &self.config.docks;
        let player = self.config.allgemein.player.as_ref().map(|p| (p.dock, p.seite));
        let laut = &mut self.config.allgemein.lautstaerke;
        let status = status(docks, laut.as_ref().map(|l| (l.dock, l.seite)));
        b::aufklappbar(ui, egui::Id::unique("laut_menue"), tr("Lautstärke"), &status, |g| {
            let hinweis = tr("Regler für Windows — auch mit dem Mausrad");
            if let Some(dock) = dock_auswahl(g, "laut_dock", hinweis, docks, laut.as_ref().map(|l| l.dock)) {
                *laut = dock.map(|d| match laut.take() {
                    Some(alt) => Lautstaerke { dock: d.id, ..alt },
                    None => Lautstaerke { dock: d.id, seite: freie_seite(d, player), prozent: true },
                });
            }
            let Some(l) = laut.as_mut().filter(|l| docks.iter().any(|d| d.id == l.dock)) else { return };
            let gleich = player == Some((l.dock, l.seite));
            let hinweis = if gleich {
                tr("Der Musik-Player reiht sich dahinter ein")
            } else {
                tr("Zum Rand hin rückt das Dock nach innen")
            };
            seiten_auswahl(g, "laut_seite", hinweis, &mut l.seite);
            g.schalter(tr("Prozentzahl"), "", &mut l.prozent);
        });
    }

    fn player_gruppe(&mut self, ui: &mut egui::Ui) {
        let docks = &self.config.docks;
        let laut = self.config.allgemein.lautstaerke.as_ref().map(|l| (l.dock, l.seite));
        let player = &mut self.config.allgemein.player;
        let status = status(docks, player.as_ref().map(|p| (p.dock, p.seite)));
        b::aufklappbar(ui, egui::Id::unique("player_menue"), tr("Musik-Player"), &status, |g| {
            let hinweis = tr("Für Spotify, YouTube & Co.");
            if let Some(dock) = dock_auswahl(g, "player_dock", hinweis, docks, player.as_ref().map(|p| p.dock)) {
                *player = dock.map(|d| match player.take() {
                    Some(alt) => Player { dock: d.id, ..alt },
                    None => Player { dock: d.id, seite: freie_seite(d, laut), immer: false, fortschritt: 1 },
                });
            }
            let Some(p) = player.as_mut().filter(|p| docks.iter().any(|d| d.id == p.dock)) else { return };
            seiten_auswahl(g, "player_seite", tr("Zum Rand hin rückt das Dock nach innen"), &mut p.seite);
            if let Some(neu) = g.auswahl(
                tr("Anzeigen"),
                tr("Nur beim Abspielen: verschwindet 10 s nach Pause"),
                egui::Id::unique("player_immer"),
                &[tr("Nur beim Abspielen"), tr("Immer")],
                p.immer as usize,
                &[],
                "",
            ) {
                p.immer = neu == 1;
            }
            // Fortschrittsleiste: Kacheln mit kleiner, laufender Vorschau
            let zeit = g.ui.input(|i| i.time) as f32;
            g.frei_mit(tr("Fortschritt"), |ui| {
                ui.label(egui::RichText::new(tr("Fortschritt")).size(t::S_ZEILE).color(t::text()));
                let gewaehlt = super::seite_animationen::form_kacheln(
                    ui,
                    "fortschritt",
                    &FORTSCHRITT,
                    p.fortschritt,
                    |pt, r, stil| fortschritt_bild(pt, r, stil, zeit),
                );
                if let Some(neu) = gewaehlt {
                    p.fortschritt = neu;
                }
                if ui.is_rect_visible(ui.min_rect()) {
                    ui.ctx().request_repaint(); // Vorschauen bewegen sich
                }
            });
        });
    }
}

fn dock_name(d: &DockConfig) -> String {
    if d.name.trim().is_empty() {
        "Dock".into()
    } else {
        d.name.clone()
    }
}

/// Text im zugeklappten Kopf: "Hauptdock · Rechts" oder "Aus"
fn status(docks: &[DockConfig], karte: Option<(u32, Kante)>) -> String {
    karte
        .and_then(|(id, seite)| Some(format!("{} · {}", dock_name(docks.iter().find(|d| d.id == id)?), seite.name())))
        .unwrap_or_else(|| tr("Aus").into())
}

/// Zeile "Dock": Aus oder eines der Docks. Gibt die neue Wahl zurück (None = nichts geändert).
fn dock_auswahl<'a>(
    g: &mut b::Gruppe,
    id: &str,
    hinweis: &str,
    docks: &'a [DockConfig],
    aktuell: Option<u32>,
) -> Option<Option<&'a DockConfig>> {
    let jetzt = aktuell.and_then(|id| docks.iter().find(|d| d.id == id));
    let mut neu = None;
    g.zeile(tr("Dock"), hinweis, 220.0, |ui| {
        let text = jetzt.map_or_else(|| tr("Aus").to_string(), dock_name);
        egui::ComboBox::from_id_salt(id).selected_text(text).width(200.0).show_ui(ui, |ui| {
            if ui.selectable_label(jetzt.is_none(), tr("Aus")).clicked() && aktuell.is_some() {
                neu = Some(None);
            }
            for d in docks {
                let an = jetzt.is_some_and(|j| j.id == d.id);
                if ui.push_id(d.id, |ui| ui.selectable_label(an, dock_name(d))).inner.clicked() && !an {
                    neu = Some(Some(d));
                }
            }
        });
    });
    neu
}

fn seiten_auswahl(g: &mut b::Gruppe, id: &str, hinweis: &str, seite: &mut Kante) {
    let namen: Vec<&str> = Kante::ALLE.iter().map(|k| k.name()).collect();
    let jetzt = Kante::ALLE.iter().position(|k| k == seite).unwrap_or(0);
    if let Some(neu) = g.auswahl(tr("Seite"), hinweis, egui::Id::unique(id), &namen, jetzt, &[], "") {
        *seite = Kante::ALLE[neu];
    }
}

/// Seite für eine neue Karte: neben dem Dock (unten/oben) bzw. darunter (links/rechts) —
/// sitzt dort schon die andere Karte, gegenüber.
fn freie_seite(d: &DockConfig, andere: Option<(u32, Kante)>) -> Kante {
    let (zuerst, sonst) = if d.kante.waagrecht() { (Kante::Rechts, Kante::Links) } else { (Kante::Unten, Kante::Oben) };
    if andere == Some((d.id, zuerst)) {
        sonst
    } else {
        zuerst
    }
}

/// Die Fortschritts-Stile (Reihenfolge = Nummer in der Config)
const FORTSCHRITT: [&str; 7] = [
    trk("Gerade"),
    trk("Welle"),
    trk("Glanzlicht"),
    trk("Spektrum"),
    trk("Perlen"),
    trk("Doppelhelix"),
    trk("Herzschlag"),
];

/// Kleine laufende Vorschau eines Fortschritts-Stils (spielt alle 4 s kurz Pause, damit man auch
/// das Ein- und Ausblenden sieht)
fn fortschritt_bild(p: &egui::Painter, r: Rect, stil: u8, zeit: f32) {
    use std::f32::consts::{PI, TAU};
    let akzent = Color32::from_rgb(236, 64, 122);
    let weiss = Color32::WHITE;
    let blass = Color32::from_white_alpha(45);
    let (x0, x1, y) = (r.left() + 12.0, r.right() - 12.0, r.center().y);
    let zyklus = zeit % 4.0;
    // an: weich 0..1 (3 s spielen, 1 s Pause)
    let an = ((zyklus * 4.0).min((3.2 - zyklus) * 4.0)).clamp(0.0, 1.0);
    let k = x0 + (x1 - x0) * (0.55 + 0.05 * ((zeit / 4.0).fract()));
    let rest = |ab: f32| p.line_segment([Pos2::new(ab, y), Pos2::new(x1, y)], Stroke::new(2.0, blass));
    let kurve = |von: f32, bis: f32, f: &dyn Fn(f32) -> f32, b: f32, c: Color32| {
        let pts: Vec<Pos2> =
            (0..=((bis - von).max(1.0) as i32)).map(|i| Pos2::new(von + i as f32, f(von + i as f32))).collect();
        p.add(egui::Shape::line(pts, Stroke::new(b, c)));
    };
    let glatt = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    match stil {
        1 => {
            rest(k + 4.0);
            let f = |x: f32| {
                y + 3.0
                    * an
                    * glatt(((x - x0) / 8.0).min((k - 3.0 - x) / 8.0))
                    * ((x - x0) / 14.0 * TAU - zeit * 5.0).sin()
            };
            kurve(x0, k - 3.0, &f, 3.0, akzent);
            p.rect_filled(Rect::from_center_size(Pos2::new(k, y), Vec2::new(3.0, 11.0)), 1.5, akzent);
        }
        2 => {
            rest(k);
            p.line_segment([Pos2::new(x0, y), Pos2::new(k, y)], Stroke::new(4.0, akzent));
            let gx = x0 + (k - x0) * glatt((zeit % 1.8) / 1.8);
            p.line_segment(
                [Pos2::new((gx - 8.0).max(x0), y), Pos2::new((gx + 8.0).min(k), y)],
                Stroke::new(4.0, Color32::from_white_alpha((150.0 * an) as u8)),
            );
            let q = (zeit % 1.2) / 1.2;
            p.circle_stroke(
                Pos2::new(k, y),
                4.0 + q * 7.0,
                Stroke::new(1.2, akzent.gamma_multiply((1.0 - q) * 0.7 * an)),
            );
            p.circle_filled(Pos2::new(k, y), 4.0, weiss);
        }
        3 => {
            let mut x = k + 5.0;
            while x < x1 {
                p.circle_filled(Pos2::new(x, y), 0.9, blass);
                x += 4.0;
            }
            let mut i = 0;
            let mut x = x0;
            while x < k - 2.0 {
                let ton = (zeit * (5.1 + (i * 7 % 5) as f32 * 0.9) + i as f32 * 1.7).sin().abs();
                let h = 2.0 + an * (2.0 + 9.0 * ton);
                p.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::new(2.0, h)), 1.0, akzent);
                x += 4.0;
                i += 1;
            }
            p.rect_filled(Rect::from_center_size(Pos2::new(k, y), Vec2::new(3.0, 13.0)), 1.5, weiss);
        }
        4 => {
            let mut i = 0;
            let mut x = x0;
            while x <= x1 {
                if x <= k {
                    let w = 0.5 + 0.5 * (i as f32 * 0.7 - zeit * 7.0).sin();
                    p.circle_filled(Pos2::new(x, y), 2.0 + 0.9 * w * an, akzent);
                } else {
                    p.circle_filled(Pos2::new(x, y), 1.0, blass);
                }
                x += 7.0;
                i += 1;
            }
            p.circle_filled(Pos2::new(k, y), 4.5, weiss);
        }
        5 => {
            rest(k + 5.0);
            for teil in [1.0f32, 0.0] {
                let f = |x: f32| {
                    y + 3.5
                        * an
                        * glatt(((x - x0) / 9.0).min((k - 4.0 - x) / 9.0))
                        * ((x - x0) / 20.0 * TAU - zeit * 4.4 - teil * PI).sin()
                };
                kurve(
                    x0,
                    k - 4.0,
                    &f,
                    if teil > 0.5 { 2.0 } else { 3.0 },
                    akzent.gamma_multiply(if teil > 0.5 { 0.55 } else { 1.0 }),
                );
            }
            p.rect_filled(Rect::from_center_size(Pos2::new(k, y), Vec2::new(3.0, 11.0)), 1.5, weiss);
        }
        6 => {
            rest(k + 5.0);
            let px = x0 + (k - x0) * ((zeit % 1.1) / 1.1);
            let f = |x: f32| {
                let u = (x - px) / 0.7;
                y - an
                    * (8.0 * (-((u + 2.0) / 1.6).powi(2)).exp()
                        - 5.0 * (-((u - 2.5) / 1.7).powi(2)).exp()
                        - 2.0 * (-((u - 12.0) / 4.0).powi(2)).exp())
            };
            kurve(x0, k - 4.0, &f, 2.4, akzent);
            p.circle_filled(Pos2::new(k, y), 4.0, weiss);
        }
        _ => {
            p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(3.0, blass));
            p.line_segment([Pos2::new(x0, y), Pos2::new(k, y)], Stroke::new(3.0, akzent));
        }
    }
}
