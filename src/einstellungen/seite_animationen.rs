// einstellungen/seite_animationen.rs — Seite "Animationen": gilt für ALLE Docks.
//
// Oben die Live-Vorschau (das gerade gewählte Dock) — darin kann man drüberfahren und klicken.
// Darunter:
//   - 10 Animationen, je 6 Varianten als bewegte Kacheln (rechnen mit effekte.rs wie das Dock)
//     + Tempo (+ Stärke). Ein Klick auf eine Variante führt sie sofort in der Vorschau vor.
// Farben passen sich immer dem Look des jeweiligen Docks an.

use super::bausteine::{self as b, Art};
use super::symbole;
use super::thema::{self as t, A2, A3};
use super::vorschau::{rechnung, Vorfuehrung};
use super::EinstellungsApp;
use crate::anim::{self, Feder};
use crate::dock::Stil;
use crate::effekte::{self, Animationen, Effekt, Gruppe, Verformung};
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
        let hoehe = self.vorschau_hoehe(ui);
        self.vorschau.zeigen(ui, &self.config, i, hoehe);
        let name = &self.config.docks[i].name;
        let name = if name.trim().is_empty() { tr("Dock") } else { name.as_str() };
        b::hinweis(
            ui,
            &trf("Vorschau von „{name}“ — drüberfahren, Icon anklicken oder eine Variante wählen", &[("name", &name)]),
            t::text_3(),
        );
        ui.add_space(A3);

        b::rollbereich(ui, "animationen", |ui| self.animationen_inhalt(ui));
    }

    /// Gruppe "Formen" (steht auf der Seite "Allgemein"): Trennlinie und Anzeige für laufende Apps
    pub(super) fn formen_gruppe(&mut self, ui: &mut egui::Ui) {
        let e = self.config.docks[self.index()].einstellungen.clone();
        let stil = Stil::von(&e);
        let an = &mut self.config.allgemein.animationen;
        b::gruppe(ui, tr("Formen"), |g| {
            g.frei_mit(tr("Trennlinie"), |ui| {
                ui.label(egui::RichText::new(tr("Trennlinie")).size(t::S_ZEILE).color(t::text()));
                if let Some(neu) = form_kacheln(ui, "trennlinie", &effekte::TRENNLINIEN, an.trennlinie, |p, r, form| {
                    trenner_bild(p, r, form, &e)
                }) {
                    an.trennlinie = neu;
                }
            });
            g.frei_mit(tr("Anzeige für laufende Apps"), |ui| {
                ui.label(egui::RichText::new(tr("Anzeige für laufende Apps")).size(t::S_ZEILE).color(t::text()));
                if let Some(neu) = form_kacheln(ui, "punkt", &effekte::PUNKTE, an.punkt, |p, r, form| {
                    punkt_bild(p, r, form, &e, &stil)
                }) {
                    an.punkt = neu;
                }
            });
        });
    }

    pub(super) fn animationen_inhalt(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);
        let i = self.index();
        let stil = Stil::von(&self.config.docks[i].einstellungen);
        let e = self.config.docks[i].einstellungen.clone();
        let mut vorfuehren: Option<Vorfuehrung> = None;
        let an = &mut self.config.allgemein.animationen;

        // ── Die 10 Animationen ──────────────────────────────
        let alle = *an; // Kacheln brauchen auch die anderen Effekte (Lauf-Form, "Hinzufügen")
        let zeit = ui.input(|i| i.time);
        b::gruppe(ui, tr("Bewegung"), |g| {
            for (gruppe, effekt, vorfuehrung) in gruppen(an) {
                let aktuell = tr(gruppe.namen[effekt.stil() as usize]);
                let hinweis = if effekt.tempo != 1.0 || effekt.staerke != 1.0 {
                    trf("{aktuell} · angepasst", &[("aktuell", &aktuell)])
                } else {
                    aktuell.to_string()
                };
                let id = egui::Id::unique(("anim", gruppe.titel));
                g.klappzeile(id, tr(gruppe.titel), &hinweis, |g| {
                    g.frei(|ui| {
                        b::hinweis(ui, tr(gruppe.hinweis), t::text_2());
                        let basis = *effekt;
                        if let Some(neu) =
                            form_kacheln(ui, gruppe.titel, &gruppe.namen, basis.stil(), |p, r, variante| {
                                let demo = Effekt { stil: variante, ..basis };
                                demo_bild(p, r, vorfuehrung, demo, &alle, &e, &stil, zeit);
                                if p.clip_rect().intersects(r) {
                                    p.ctx().request_repaint();
                                }
                            })
                        {
                            effekt.stil = neu;
                            vorfuehren = Some(vorfuehrung);
                        }
                    });
                    g.regler(tr("Tempo"), tr("Langsamer ← → schneller"), &mut effekt.tempo, 0.5..=2.0, |v| {
                        format!("{:.0} %", v * 100.0)
                    });
                    if let Some(was) = gruppe.staerke {
                        g.regler(tr("Stärke"), tr(was), &mut effekt.staerke, 0.5..=1.5, |v| {
                            format!("{:.0} %", v * 100.0)
                        });
                    }
                    g.zeile("", "", 280.0, |ui| {
                        if b::knopf(ui, tr("Vorführen"), Art::Normal).clicked() {
                            vorfuehren = Some(vorfuehrung);
                        }
                        let standard = *effekt == Effekt::default();
                        ui.add_enabled_ui(!standard, |ui| {
                            if b::knopf(ui, tr("Standard"), Art::Normal)
                                .on_hover_text(tr("So wie es immer war"))
                                .clicked()
                            {
                                *effekt = Effekt::default();
                                vorfuehren = Some(vorfuehrung);
                            }
                        });
                    });
                });
            }
        });

        // ── Zurücksetzen ────────────────────────────────────
        let an = &mut self.config.allgemein.animationen;
        // Die Formen haben ihren Platz auf der Seite "Allgemein" → hier nicht mit zurücksetzen
        let standard = Animationen { trennlinie: an.trennlinie, punkt: an.punkt, ..Default::default() };
        let alles_standard = *an == standard;
        b::gruppe(ui, "", |g| {
            g.zeile(tr("Alles zurücksetzen"), tr("Alle Animationen wieder wie am Anfang"), 130.0, |ui| {
                ui.add_enabled_ui(!alles_standard, |ui| {
                    if b::knopf(ui, tr("Zurücksetzen"), Art::Gefahr).clicked() {
                        *an = standard;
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

/// 6 Kacheln mit kleinem Bild + Namen (Formen, Animationen, Fortschritt). Gibt die gewählte zurück.
pub(super) fn form_kacheln(
    ui: &mut egui::Ui,
    id: &str,
    namen: &[&'static str],
    aktuell: u8,
    bild: impl Fn(&egui::Painter, Rect, u8),
) -> Option<u8> {
    let abstand = A2;
    let breite = ui.available_width();
    // So viele Spalten wie passen (≥ 88 px und so breit wie der längste Name), Zeilen gleichmäßig füllen
    let n = namen.len().max(1);
    let kachel_min = namen
        .iter()
        .map(|name| ui.painter().layout_no_wrap(tr(name).to_string(), t::normal(12.5), t::text()).size().x + 6.0)
        .fold(88.0, f32::max);
    let passen = (((breite + abstand) / (kachel_min + abstand)) as usize).clamp(1, n);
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
        p.rect_filled(feld, CornerRadius::same(t::R_MITTEL), t::mische(t::KACHEL_GRUND, Color32::WHITE, 0.04 * h));
        bild(p, feld, k as u8);
        let rand = if an { t::akzent() } else { t::mische(t::linie(), t::text_3(), h) };
        p.rect_stroke(
            feld,
            CornerRadius::same(t::R_MITTEL),
            Stroke::new(if an { 2.0 } else { 1.0 }, rand),
            StrokeKind::Inside,
        );
        let farbe = if an { t::text() } else { t::mische(t::text_2(), t::text(), h) };
        p.text(
            Pos2::new(r.center().x, feld.bottom() + 13.0),
            egui::Align2::CENTER_CENTER,
            tr(name),
            t::normal(12.5),
            farbe,
        );
        if an {
            symbole::haken(p, Pos2::new(feld.right() - 10.0, feld.top() + 10.0), t::akzent(), 1.8);
        }
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            gewaehlt = Some(k as u8);
        }
    }
    gewaehlt
}

/// Größe eines Icon-Platzhalters in einer Kachel
const ICON: f32 = 20.0;
const ICON_FARBEN: [Color32; 3] =
    [Color32::from_rgb(94, 129, 255), Color32::from_rgb(255, 150, 60), Color32::from_rgb(80, 200, 140)];

/// Hintergrund (mit Rand) eines Mini-Docks
fn dock_grund(p: &egui::Painter, dock: Rect, e: &crate::config::Einstellungen) {
    p.rect_filled(dock, CornerRadius::same(7), t::aus_config(e.hintergrund));
    if e.rand_breite > 0.05 {
        p.rect_stroke(dock, CornerRadius::same(7), Stroke::new(1.0, t::aus_config(e.rand)), StrokeKind::Inside);
    }
}

/// Mini-Dock in einer Kachel: Hintergrund + zwei Icon-Platzhalter. Gibt die beiden Icons zurück.
fn mini_dock(p: &egui::Painter, r: Rect, e: &crate::config::Einstellungen, luecke: f32) -> (Rect, Rect, Rect) {
    let dock =
        Rect::from_center_size(r.center() + Vec2::new(0.0, 4.0), Vec2::new(2.0 * ICON + luecke + 16.0, ICON + 10.0));
    dock_grund(p, dock, e);
    let links = Rect::from_min_size(Pos2::new(dock.left() + 8.0, dock.top() + 5.0), Vec2::splat(ICON));
    let rechts = Rect::from_min_size(Pos2::new(links.right() + luecke, links.top()), Vec2::splat(ICON));
    p.rect_filled(links, CornerRadius::same(5), ICON_FARBEN[0]);
    p.rect_filled(rechts, CornerRadius::same(5), ICON_FARBEN[1]);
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
    lauf_anzeige(p, icon, form, stil, (1.0, 1.0, 0.0));
}

/// Die Anzeige an einem Icon. `laufend`: (Größe, Deckkraft, Versatz) wie aus `effekte::laufend`
fn lauf_anzeige(p: &egui::Painter, icon: Rect, form: u8, stil: &Stil, laufend: (f32, f32, f32)) {
    let (f, deck, versatz) = laufend;
    if f <= 0.001 || deck <= 0.001 {
        return;
    }
    let akzent = egui_farbe(stil.akzent).gamma_multiply(deck);
    let kontrast = egui_farbe(stil.kontrast).gamma_multiply(deck);
    let unten = icon.bottom() - icon.height() * 0.07 + versatz * icon.height();
    let pille = |p: &egui::Painter, mitte: Pos2, b: f32, h: f32| {
        let r = Rect::from_center_size(mitte, Vec2::new(b, h));
        p.rect_filled(r.expand(1.0), CornerRadius::same(((h + 2.0) / 2.0) as u8), kontrast);
        p.rect_filled(r, CornerRadius::same((h / 2.0) as u8), akzent);
    };
    let punkt = |p: &egui::Painter, mitte: Pos2, d: f32| pille(p, mitte, d * f.min(1.3), d * f.min(1.3));
    let strich = |p: &egui::Painter, b: f32, h: f32| {
        pille(p, Pos2::new(icon.center().x, unten), (b * f).max(h * f.min(1.0)), h);
    };
    match form {
        1 => punkt(p, Pos2::new(icon.center().x, unten), 4.5),
        2 => strich(p, 14.0, 2.4),
        3 => {
            for i in 0..3 {
                let k = i as f32;
                let farbe = akzent.gamma_multiply(0.55 / (1.0 + k * 1.4));
                let r = Rect::from_center_size(
                    Pos2::new(icon.center().x, unten),
                    Vec2::new((10.0 + 3.0 * k) * f.min(1.3), 3.0 + 2.0 * k),
                );
                p.rect_filled(r, CornerRadius::same(4), farbe);
            }
        }
        4 => {
            let farbe = akzent.gamma_multiply(f.min(1.0));
            p.rect_stroke(icon.expand(1.5), CornerRadius::same(6), Stroke::new(1.4, farbe), StrokeKind::Middle);
        }
        5 => punkt(p, Pos2::new(icon.right() - 2.5, icon.top() + 2.5), 5.0),
        _ => strich(p, 7.0, 3.0),
    }
}

// ── Bewegte Kacheln für die 10 Animationen ──────────────────

const SCHRITT: f32 = 1.0 / 120.0;

/// Wo im Demo-Durchlauf sind wir? (Zeit seit Beginn, Länge des Durchlaufs) — schnelleres Tempo,
/// kürzerer Durchlauf (höchstens 2,5 s = 300 Feder-Schritte)
fn zyklus(zeit: f64, tempo: f32) -> (f32, f32) {
    let dauer = (2.4 / tempo.max(0.25)).clamp(1.6, 2.5);
    (zeit.rem_euclid(dauer as f64) as f32, dauer)
}

/// Wert einer Feder `t` Sekunden nach Beginn — jedes Bild neu und immer gleich nachgerechnet
fn feder_bei(art: anim::Art, start: f32, t: f32, ziel: impl Fn(f32) -> f32) -> f32 {
    let mut feder = Feder::neu(start);
    for i in 0..(t / SCHRITT) as usize {
        feder.schritt(ziel(i as f32 * SCHRITT), SCHRITT, art, 0.001);
    }
    feder.wert
}

/// Eines der drei Icons einer Demo
#[derive(Clone, Copy)]
struct Teil {
    zoom: f32,
    da: f32,
    versatz: f32, // seitlich in Punkten (Platz tauschen)
    kachel: f32,  // Hover-Kachel
    v: Verformung,
}

impl Default for Teil {
    fn default() -> Self {
        Teil { zoom: 1.0, da: 1.0, versatz: 0.0, kachel: 0.0, v: Verformung::default() }
    }
}

/// Mini-Dock mit 3 Icons, angeordnet wie im Dock. `runter`: so weit zur Kante (unten) geschoben.
/// Gibt die Icon-Rechtecke zurück.
fn demo_dock(
    p: &egui::Painter,
    r: Rect,
    e: &crate::config::Einstellungen,
    stil: &Stil,
    teile: [Teil; 3],
    runter: f32,
) -> [Rect; 3] {
    let zooms = teile.map(|x| x.zoom);
    let das = teile.map(|x| x.da);
    let plaetze = rechnung::anordnen(&[false; 3], &zooms, &das, ICON, 4.0, r.center().x);
    let mitte_y = r.center().y + 4.0 + runter;
    let von = plaetze[0].0 - plaetze[0].1 / 2.0;
    let bis = plaetze[2].0 + plaetze[2].1 / 2.0;
    dock_grund(p, Rect::from_min_max(Pos2::new(von - 6.0, mitte_y - 15.0), Pos2::new(bis + 6.0, mitte_y + 15.0)), e);
    std::array::from_fn(|k| {
        let Teil { zoom, versatz, kachel, v, .. } = teile[k];
        let g = ICON * zoom * v.skala.max(0.0);
        let x = plaetze[k].0 + versatz + v.du * ICON;
        let unten = mitte_y + ICON / 2.0 - v.dw * ICON;
        let icon = Rect::from_min_max(Pos2::new(x - g / 2.0, unten - g), Pos2::new(x + g / 2.0, unten));
        let deck = v.deck.clamp(0.0, 1.0);
        let rund = |r: Rect, anteil: f32| CornerRadius::same((r.width() * anteil) as u8);
        for i in (1..=4).rev() {
            if v.glanz > 0.01 {
                let n = i as f32;
                let schein = icon.expand(g * 0.045 * n);
                let a = (70.0 * v.glanz.min(1.5) / n / 255.0) * deck;
                p.rect_filled(schein, rund(schein, 0.3), egui_farbe(stil.akzent).gamma_multiply(a));
            }
        }
        let kachel = (kachel + v.hell).clamp(0.0, 1.0);
        if kachel > 0.01 {
            let feld = icon.expand(ICON / 12.0 * zoom);
            p.rect_filled(feld, rund(feld, 0.24), t::aus_config(e.hover_farbe).gamma_multiply(kachel * deck));
            if v.hell > 1.0 {
                let weiss = Color32::from_white_alpha((40.0 * (v.hell - 1.0).min(1.0) * deck) as u8);
                p.rect_filled(feld, rund(feld, 0.24), weiss);
            }
        }
        if g > 0.5 {
            p.rect_filled(icon, rund(icon, 0.25), ICON_FARBEN[k].gamma_multiply(deck));
        }
        icon
    })
}

/// Eine Kachel: Variante `effekt` der Animation `was`, als kurze Schleife
#[allow(clippy::too_many_arguments)]
fn demo_bild(
    p: &egui::Painter,
    r: Rect,
    was: Vorfuehrung,
    effekt: Effekt,
    alle: &Animationen,
    e: &crate::config::Einstellungen,
    stil: &Stil,
    zeit: f64,
) {
    let p = &p.with_clip_rect(r);
    let (t, dauer) = zyklus(zeit, effekt.tempo);
    // Kurz Ruhe → Aktion → halten → zurück
    let ruhe = dauer / 6.0;
    let zurueck = dauer * 0.62;
    let aktiv = |x: f32| if x >= ruhe && x < zurueck { 1.0 } else { 0.0 };
    let ab_ruhe = |x: f32| if x >= ruhe { 1.0 } else { 0.0 };
    let mut teile = [Teil::default(); 3];
    let mut runter = 0.0;
    match was {
        Vorfuehrung::Drueberfahren => {
            let hz = effekte::hover(&effekt);
            let art = effekte::hover_feder(&effekt);
            let anteil = feder_bei(art, 0.0, t, aktiv);
            let hopser = if hz.huepfer && t >= ruhe { effekte::hover_huepfer(&effekt, t - ruhe) } else { None };
            // Vergrößerung höchstens 160 %, sonst passt sie nicht in die Kachel
            teile[1].zoom = 1.0 + (e.hover_zoom.clamp(1.0, 1.6) - 1.0) * hz.zoom * anteil;
            teile[1].kachel = feder_bei(anim::SANFT, 0.0, t, aktiv);
            teile[1].v.dw = hz.hoch * anteil + hopser.unwrap_or(0.0);
            teile[1].v.glanz = hz.glanz * anteil;
        }
        Vorfuehrung::Klicken => {
            let ziel = effekte::klick_ziel(&effekt);
            let druck = feder_bei(effekte::klick_feder(&effekt), 1.0, t, |x| {
                if x >= ruhe && x < dauer * 0.45 {
                    ziel
                } else {
                    1.0
                }
            });
            teile[1].v = effekte::klick(&effekt, druck);
        }
        Vorfuehrung::Starten => {
            if t >= ruhe {
                teile[1].v = effekte::starten(&effekt, t - ruhe).unwrap_or_default();
            }
        }
        Vorfuehrung::Hinzufuegen | Vorfuehrung::Entfernen => {
            let entfernt = was == Vorfuehrung::Entfernen;
            let an = Animationen { einfuegen: effekt, entfernen: effekt, ..*alle };
            let start = if entfernt { 1.0 } else { 0.0 };
            let da = feder_bei(effekte::da_feder(&an, !entfernt), start, t, |x| (start - ab_ruhe(x)).abs());
            teile[1].da = da;
            teile[1].v = effekte::erscheinen(&an, da, entfernt);
            if entfernt {
                // Schleifen-Anfang: das Icon kommt weich zurück statt aufzutauchen
                let ein = egui::emath::easing::cubic_out((t / 0.3).min(1.0));
                teile[1].da *= ein;
                teile[1].v.deck *= ein;
                teile[1].v.skala *= 0.6 + 0.4 * ein;
            }
        }
        Vorfuehrung::Sortieren => {
            let an = Animationen { sortieren: effekt, ..*alle };
            // 0 → 1: mittleres und rechtes Icon haben die Plätze getauscht (und wieder zurück)
            let x = feder_bei(effekte::sortieren_feder(&an), 0.0, t, aktiv);
            teile[1].versatz = x * (ICON + 4.0);
            teile[2].versatz = -x * (ICON + 4.0);
        }
        Vorfuehrung::Einblenden => {
            if t < ruhe {
                return;
            }
            let t = t - ruhe;
            let an = Animationen { einblenden: effekt, ..*alle };
            for (i, teil) in teile.iter_mut().enumerate() {
                if let Some(start) = effekte::einblenden_start(&effekt, i, 3) {
                    // wie im Dock: die Icons kommen mit der Feder und dem Stil von "Hinzufügen"
                    teil.da = feder_bei(effekte::da_feder(&an, true), start, t, |_| 1.0);
                    teil.v = effekte::erscheinen(&an, teil.da, false);
                }
            }
            if effekte::einblenden_gleiten(&effekt) {
                let draussen = feder_bei(effekte::einblenden_feder(&effekt, true), 1.0, t, |_| 0.0);
                runter = draussen.clamp(0.0, 1.05) * 34.0;
            }
            let start = if effekte::einblenden_sofort(&effekt) { 1.0 } else { 0.0 };
            let sicht = feder_bei(effekte::einblenden_feder(&effekt, false), start, t, |_| 1.0);
            let mut p = p.clone();
            p.multiply_opacity(sicht.clamp(0.0, 1.0));
            demo_dock(&p, r, e, stil, teile, runter);
            return;
        }
        Vorfuehrung::Ausblenden => {
            let an = Animationen { ausblenden: effekt, ..*alle };
            let draussen = feder_bei(effekte::ausblenden_feder(&an), 0.0, t, aktiv);
            runter = draussen.clamp(0.0, 1.05) * 34.0;
        }
        Vorfuehrung::Laufend | Vorfuehrung::Namensschild => {}
    }
    let icon = demo_dock(p, r, e, stil, teile, runter)[1];
    match was {
        Vorfuehrung::Laufend => {
            let wert = feder_bei(effekte::laufend_feder(&effekt), 0.0, t, ab_ruhe);
            lauf_anzeige(p, icon, alle.punkt, stil, effekte::laufend(&effekt, wert));
        }
        Vorfuehrung::Namensschild => {
            let wert = feder_bei(effekte::namensschild_feder(&effekt), 0.0, t, aktiv);
            if wert > 0.01 {
                // Versatz gilt für ein 48er-Icon → auf die Kachel verkleinern
                let m = ICON / 48.0;
                let (weg, seite) = effekte::namensschild(&effekt, wert);
                let schild = Rect::from_center_size(
                    Pos2::new(icon.center().x + seite * m, icon.top() - (8.0 + weg) * m - 4.5),
                    Vec2::new(30.0, 9.0),
                );
                let deck = wert.clamp(0.0, 1.0);
                p.rect_filled(schild, CornerRadius::same(3), egui_farbe(stil.schild).gamma_multiply(deck));
                p.rect_stroke(
                    schild,
                    CornerRadius::same(3),
                    Stroke::new(1.0, egui_farbe(stil.akzent).gamma_multiply(0.43 * deck)),
                    StrokeKind::Inside,
                );
                // angedeuteter Name
                p.rect_filled(
                    schild.shrink2(Vec2::new(6.0, 3.5)),
                    CornerRadius::same(1),
                    egui_farbe(stil.schrift).gamma_multiply(deck),
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_schleife_und_feder() {
        for tempo in [0.5, 1.0, 2.0] {
            for zeit in [0.0, 1.7, 1234.5] {
                let (t, dauer) = zyklus(zeit, tempo);
                assert!(t >= 0.0 && t <= dauer && dauer / SCHRITT <= 300.5);
            }
        }
        assert_eq!(feder_bei(anim::SANFT, 0.0, 0.0, |_| 1.0), 0.0);
        assert!((feder_bei(anim::SANFT, 0.0, 2.4, |_| 1.0) - 1.0).abs() < 1e-3);
    }
}
