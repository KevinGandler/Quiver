// einstellungen/seite_animationen.rs — Seite "Animationen": gilt für ALLE Docks.
//
// Oben die Live-Vorschau (das gerade gewählte Dock) — darin kann man drüberfahren und klicken.
// Darunter:
//   - Formen: Trennlinie und Anzeige für laufende Apps (je 6 zum Anklicken)
//   - 10 Animationen, je 6 Varianten + Tempo (+ Stärke). Ein Klick auf eine Variante führt sie
//     sofort in der Vorschau vor.
// Farben passen sich immer dem Look des jeweiligen Docks an.

use super::bausteine::{self as b, Art};
use super::symbole;
use super::thema::{self as t, A1, A2, A3};
use super::vorschau::Vorfuehrung;
use super::EinstellungsApp;
use crate::dock::Stil;
use crate::effekte::{self, Animationen, Effekt, Gruppe};
use crate::sprache::{tr, trf};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

/// Die einstellbaren Animationen in der Reihenfolge auf der Seite
fn gruppen(an: &mut Animationen) -> [(&'static Gruppe, &mut Effekt, Vorfuehrung); 10] {
    [
        (&effekte::HOVER, &mut an.hover, Vorfuehrung::Drueberfahren),
        (&effekte::KLICK, &mut an.klick, Vorfuehrung::Klicken),
        (&effekte::STARTEN, &mut an.starten, Vorfuehrung::Starten),
        (&effekte::EINFUEGEN, &mut an.einfuegen, Vorfuehrung::Hinzufuegen),
        (&effekte::ENTFERNEN, &mut an.entfernen, Vorfuehrung::Entfernen),
        (&effekte::SORTIEREN, &mut an.sortieren, Vorfuehrung::Sortieren),
        (&effekte::LAUFEND, &mut an.laufend, Vorfuehrung::Laufend),
        (&effekte::NAMENSSCHILD, &mut an.namensschild, Vorfuehrung::Namensschild),
        (&effekte::EINBLENDEN, &mut an.einblenden, Vorfuehrung::Einblenden),
        (&effekte::AUSBLENDEN, &mut an.ausblenden, Vorfuehrung::Ausblenden),
    ]
}

/// render::Farbe → egui
fn egui_farbe(f: crate::render::Farbe) -> Color32 {
    Color32::from_rgba_unmultiplied(f.r, f.g, f.b, f.a)
}

impl EinstellungsApp {
    pub(super) fn seite_animationen(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(
            ui,
            tr("Animationen"),
            tr("Gilt für alle Docks — die Farben kommen vom Look des jeweiligen Docks"),
        );
        ui.add_space(A2);

        // Vorschau des gewählten Docks (dieselbe wie auf der Dock-Seite)
        let i = self.index();
        let hoehe = (ui.available_height() * 0.3).clamp(132.0, 220.0);
        self.vorschau.zeigen(ui, &self.config, i, hoehe);
        let name = &self.config.docks[i].name;
        let name = if name.trim().is_empty() { tr("Dock") } else { name.as_str() };
        b::hinweis(
            ui,
            &trf("Vorschau von „{name}“ — drüberfahren, Icon anklicken oder eine Variante wählen", &[("name", &name)]),
            t::TEXT_3,
        );
        ui.add_space(A3);

        b::rollbereich(ui, "animationen", |ui| self.animationen_inhalt(ui));
    }

    pub(super) fn animationen_inhalt(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);
        let i = self.index();
        let stil = Stil::von(&self.config.docks[i].einstellungen);
        let e = self.config.docks[i].einstellungen.clone();
        let mut vorfuehren: Option<Vorfuehrung> = None;
        let an = &mut self.config.allgemein.animationen;

        // ── Formen ──────────────────────────────────────────
        b::gruppe(ui, tr("Formen"), |g| {
            g.frei_mit(tr("Trennlinie"), |ui| {
                ui.label(egui::RichText::new(tr("Trennlinie")).size(t::S_ZEILE).color(t::TEXT));
                if let Some(neu) = form_kacheln(ui, "trennlinie", &effekte::TRENNLINIEN, an.trennlinie, |p, r, form| {
                    trenner_bild(p, r, form, &e)
                }) {
                    an.trennlinie = neu;
                }
            });
            g.frei_mit(tr("Anzeige für laufende Apps"), |ui| {
                ui.label(egui::RichText::new(tr("Anzeige für laufende Apps")).size(t::S_ZEILE).color(t::TEXT));
                if let Some(neu) = form_kacheln(ui, "punkt", &effekte::PUNKTE, an.punkt, |p, r, form| {
                    punkt_bild(p, r, form, &e, &stil)
                }) {
                    an.punkt = neu;
                    vorfuehren = Some(Vorfuehrung::Laufend);
                }
            });
        });

        // ── Die 10 Animationen ──────────────────────────────
        if !super::suche::aktiv() {
            ui.add(egui::Label::new(
                egui::RichText::new(tr("Bewegung")).font(t::fett(t::S_ABSCHNITT)).color(t::TEXT_2),
            ));
            ui.add_space(A1);
        }
        for (gruppe, effekt, vorfuehrung) in gruppen(an) {
            let aktuell = tr(gruppe.namen[effekt.stil() as usize]);
            let hinweis = if effekt.tempo != 1.0 || effekt.staerke != 1.0 {
                trf("{aktuell} · angepasst", &[("aktuell", &aktuell)])
            } else {
                aktuell.to_string()
            };
            let id = egui::Id::unique(("anim", gruppe.titel));
            b::aufklappbar_mit_abstand(ui, id, tr(gruppe.titel), &hinweis, A2, |g| {
                g.frei(|ui| {
                    b::hinweis(ui, tr(gruppe.hinweis), t::TEXT_2);
                    if let Some(neu) = varianten(ui, gruppe.titel, &gruppe.namen, effekt.stil()) {
                        effekt.stil = neu;
                        vorfuehren = Some(vorfuehrung);
                    }
                });
                g.regler(tr("Tempo"), tr("Langsamer ← → schneller"), &mut effekt.tempo, 0.5..=2.0, |v| {
                    format!("{:.0} %", v * 100.0)
                });
                if let Some(was) = gruppe.staerke {
                    g.regler(tr("Stärke"), tr(was), &mut effekt.staerke, 0.5..=1.5, |v| format!("{:.0} %", v * 100.0));
                }
                g.zeile("", "", 280.0, |ui| {
                    if b::knopf(ui, tr("Vorführen"), Art::Normal).clicked() {
                        vorfuehren = Some(vorfuehrung);
                    }
                    let standard = *effekt == Effekt::default();
                    ui.add_enabled_ui(!standard, |ui| {
                        if b::knopf(ui, tr("Standard"), Art::Normal).on_hover_text(tr("So wie es immer war")).clicked()
                        {
                            *effekt = Effekt::default();
                            vorfuehren = Some(vorfuehrung);
                        }
                    });
                });
            });
        }

        // ── Zurücksetzen ────────────────────────────────────
        ui.add_space(A1);
        let an = &mut self.config.allgemein.animationen;
        let alles_standard = an.ist_standard();
        b::gruppe(ui, "", |g| {
            g.zeile(tr("Alles zurücksetzen"), tr("Alle Animationen und Formen wieder wie am Anfang"), 130.0, |ui| {
                ui.add_enabled_ui(!alles_standard, |ui| {
                    if b::knopf(ui, tr("Zurücksetzen"), Art::Gefahr).clicked() {
                        *an = Animationen::default();
                    }
                });
            });
        });

        if let Some(was) = vorfuehren {
            let an = self.config.allgemein.animationen;
            self.vorschau.vorfuehren(was, &an, jetzt);
            ui.ctx().request_repaint();
        }
    }
}

/// Die 6 Varianten als Chips (brechen bei schmalem Fenster um). Gibt die neu gewählte zurück.
fn varianten(ui: &mut egui::Ui, id: &str, namen: &[&'static str; 6], aktuell: u8) -> Option<u8> {
    let schrift = t::normal(13.0);
    let breite = ui.available_width();
    let groessen: Vec<Vec2> = namen
        .iter()
        .map(|n| {
            Vec2::new(ui.painter().layout_no_wrap(tr(n).to_string(), schrift.clone(), t::TEXT).size().x + 26.0, 30.0)
        })
        .collect();
    // Zeilen bilden
    let mut plaetze = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    for g in &groessen {
        if x > 0.0 && x + g.x > breite {
            x = 0.0;
            y += g.y + A2;
        }
        plaetze.push(Rect::from_min_size(Pos2::new(x, y), *g));
        x += g.x + A2;
    }
    let hoehe = y + 30.0;
    let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, hoehe), Sense::hover());
    let mut gewaehlt = None;
    for (k, (platz, name)) in plaetze.iter().zip(namen).enumerate() {
        let r = platz.translate(rahmen.min.to_vec2());
        let a = ui.interact(r, egui::Id::unique(("variante", id, k)), Sense::click());
        let an = k as u8 == aktuell;
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered() && !an);
        let p = ui.painter();
        let grund = if an { t::deckkraft(t::AKZENT, 0.22) } else { t::mische(t::FELD, t::STEUER, 0.5 + 0.5 * h) };
        p.rect_filled(r, CornerRadius::same(t::R_MITTEL), grund);
        let rand = if an { t::AKZENT } else { t::mische(t::LINIE, t::TEXT_3, h) };
        p.rect_stroke(r, CornerRadius::same(t::R_MITTEL), Stroke::new(1.0, rand), StrokeKind::Inside);
        let farbe = if an { t::TEXT } else { t::mische(t::TEXT_2, t::TEXT, h) };
        p.text(r.center(), egui::Align2::CENTER_CENTER, tr(name), schrift.clone(), farbe);
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            gewaehlt = Some(k as u8);
        }
    }
    gewaehlt
}

/// 6 Kacheln mit kleinem Bild + Namen (für Trennlinie / Lauf-Anzeige). Gibt die gewählte zurück.
pub(super) fn form_kacheln(
    ui: &mut egui::Ui,
    id: &str,
    namen: &[&'static str],
    aktuell: u8,
    bild: impl Fn(&egui::Painter, Rect, u8),
) -> Option<u8> {
    let abstand = A2;
    let breite = ui.available_width();
    // So viele Spalten wie (mit ≥ 88 px pro Kachel) passen, die Zeilen dann gleichmäßig füllen
    let n = namen.len().max(1);
    let passen = (((breite + abstand) / (88.0 + abstand)) as usize).clamp(1, n);
    let zeilen = n.div_ceil(passen);
    let spalten = n.div_ceil(zeilen);
    let kachel_b = (breite - abstand * (spalten - 1) as f32) / spalten as f32;
    let hoehe = 72.0;
    let (rahmen, _) = ui
        .allocate_exact_size(Vec2::new(breite, zeilen as f32 * hoehe + (zeilen - 1) as f32 * abstand), Sense::hover());
    let mut gewaehlt = None;
    for (k, name) in namen.iter().enumerate() {
        let (z, s) = (k / spalten, k % spalten);
        let r = Rect::from_min_size(
            rahmen.min + Vec2::new(s as f32 * (kachel_b + abstand), z as f32 * (hoehe + abstand)),
            Vec2::new(kachel_b, hoehe),
        );
        let a = ui.interact(r, egui::Id::unique(("form", id, k)), Sense::click());
        let an = k as u8 == aktuell;
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered());
        let p = ui.painter();
        let feld = Rect::from_min_size(r.min, Vec2::new(r.width(), 46.0));
        p.rect_filled(
            feld,
            CornerRadius::same(t::R_MITTEL),
            t::mische(Color32::from_rgb(44, 56, 104), Color32::WHITE, 0.04 * h),
        );
        bild(p, feld, k as u8);
        let rand = if an { t::AKZENT } else { t::mische(t::LINIE, t::TEXT_3, h) };
        p.rect_stroke(
            feld,
            CornerRadius::same(t::R_MITTEL),
            Stroke::new(if an { 2.0 } else { 1.0 }, rand),
            StrokeKind::Inside,
        );
        let farbe = if an { t::TEXT } else { t::mische(t::TEXT_2, t::TEXT, h) };
        p.text(
            Pos2::new(r.center().x, feld.bottom() + 13.0),
            egui::Align2::CENTER_CENTER,
            tr(name),
            t::normal(12.5),
            farbe,
        );
        if an {
            symbole::haken(p, Pos2::new(feld.right() - 10.0, feld.top() + 10.0), t::AKZENT, 1.8);
        }
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            gewaehlt = Some(k as u8);
        }
    }
    gewaehlt
}

/// Mini-Dock in einer Kachel: Hintergrund + zwei Icon-Platzhalter. Gibt die beiden Icons zurück.
fn mini_dock(p: &egui::Painter, r: Rect, e: &crate::config::Einstellungen, luecke: f32) -> (Rect, Rect, Rect) {
    let icon = 20.0;
    let dock =
        Rect::from_center_size(r.center() + Vec2::new(0.0, 4.0), Vec2::new(2.0 * icon + luecke + 16.0, icon + 10.0));
    p.rect_filled(dock, CornerRadius::same(7), t::aus_config(e.hintergrund));
    if e.rand_breite > 0.05 {
        p.rect_stroke(dock, CornerRadius::same(7), Stroke::new(1.0, t::aus_config(e.rand)), StrokeKind::Inside);
    }
    let links = Rect::from_min_size(Pos2::new(dock.left() + 8.0, dock.top() + 5.0), Vec2::splat(icon));
    let rechts = Rect::from_min_size(Pos2::new(links.right() + luecke, links.top()), Vec2::splat(icon));
    p.rect_filled(links, CornerRadius::same(5), Color32::from_rgb(94, 129, 255));
    p.rect_filled(rechts, CornerRadius::same(5), Color32::from_rgb(255, 150, 60));
    (dock, links, rechts)
}

/// Kleines Bild einer Trennlinien-Form (gleiche Form wie im Dock, in der Randfarbe)
fn trenner_bild(p: &egui::Painter, r: Rect, form: u8, e: &crate::config::Einstellungen) {
    let (_, links, rechts) = mini_dock(p, r, e, 12.0);
    let f = e.rand;
    let farbe = Color32::from_rgba_unmultiplied(f[0], f[1], f[2], (f[3] as u16 * 2).clamp(80, 200) as u8);
    let mitte = Pos2::new((links.right() + rechts.left()) / 2.0, links.center().y);
    let lang = links.height() * 0.62;
    let strich = |p: &egui::Painter, x: f32, von: f32, bis: f32| {
        p.rect_filled(
            Rect::from_min_max(Pos2::new(x - 0.9, von), Pos2::new(x + 0.9, bis)),
            CornerRadius::same(1),
            farbe,
        );
    };
    let (oben, unten) = (mitte.y - lang / 2.0, mitte.y + lang / 2.0);
    match form {
        1 => {
            let stueck = lang / 4.0;
            for i in 0..4 {
                let von = oben + i as f32 * stueck + stueck * 0.2;
                strich(p, mitte.x, von, von + stueck * 0.6);
            }
        }
        2 => {
            p.circle_filled(mitte, 2.2, farbe);
        }
        3 => {
            for k in [-0.32, 0.0, 0.32] {
                p.circle_filled(mitte + Vec2::new(0.0, k * lang), 1.8, farbe);
            }
        }
        4 => {
            strich(p, mitte.x - 2.0, oben, unten);
            strich(p, mitte.x + 2.0, oben, unten);
        }
        5 => {}
        _ => strich(p, mitte.x, oben, unten),
    }
}

/// Kleines Bild einer Lauf-Anzeige (gleiche Form wie im Dock, in der Akzentfarbe des Looks)
fn punkt_bild(p: &egui::Painter, r: Rect, form: u8, e: &crate::config::Einstellungen, stil: &Stil) {
    let (_, icon, _) = mini_dock(p, r, e, 6.0);
    let akzent = egui_farbe(stil.akzent);
    let kontrast = egui_farbe(stil.kontrast);
    let unten = icon.bottom() - icon.height() * 0.07;
    let pille = |p: &egui::Painter, mitte: Pos2, b: f32, h: f32| {
        let r = Rect::from_center_size(mitte, Vec2::new(b, h));
        p.rect_filled(r.expand(1.0), CornerRadius::same(((h + 2.0) / 2.0) as u8), kontrast);
        p.rect_filled(r, CornerRadius::same((h / 2.0) as u8), akzent);
    };
    match form {
        1 => pille(p, Pos2::new(icon.center().x, unten), 4.5, 4.5),
        2 => pille(p, Pos2::new(icon.center().x, unten), 14.0, 2.4),
        3 => {
            for i in 0..3 {
                let k = i as f32;
                let farbe = t::deckkraft(akzent, 0.55 / (1.0 + k * 1.4));
                let r =
                    Rect::from_center_size(Pos2::new(icon.center().x, unten), Vec2::new(10.0 + 3.0 * k, 3.0 + 2.0 * k));
                p.rect_filled(r, CornerRadius::same(4), farbe);
            }
        }
        4 => {
            p.rect_stroke(icon.expand(1.5), CornerRadius::same(6), Stroke::new(1.4, akzent), StrokeKind::Middle);
        }
        5 => pille(p, Pos2::new(icon.right() - 2.5, icon.top() + 2.5), 5.0, 5.0),
        _ => pille(p, Pos2::new(icon.center().x, unten), 7.0, 3.0),
    }
}
