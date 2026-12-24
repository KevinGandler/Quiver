// einstellungen/seite_design.rs — Seite "Design": Farben des Einstellungsfensters.
//
// Zwei Reiter: "Vorlagen" (Karten mit kleinem Bild, thema.rs → VORLAGEN) und "Eigenes"
// (5 Grundfarben mit Farbwähler). Alles wirkt sofort — das Fenster selbst ist die Vorschau.

use super::bausteine::{self as b, Art};
use super::symbole;
use super::thema::{self as t, Gruppe, Vorlage, A1, A2, A3, A4, A5};
use super::EinstellungsApp;
use crate::config::{Design, Farbsatz};
use crate::sprache::{tr, trf};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

/// Was sich die Seite merkt
#[derive(Default)]
pub(super) struct Zustand {
    eigenes: bool, // Reiter "Eigenes" offen?
    feld: usize,   // welche der 5 Farben gerade bearbeitet wird
    /// Farbton/Sättigung/Helligkeit zur Farbe `fuer`. Eigens gemerkt, weil Grau und Schwarz
    /// keinen Farbton haben — sonst spränge der Regler beim Ziehen auf Rot zurück.
    hsv: [f32; 3],
    fuer: Option<[u8; 3]>,
    hex: String,
}

impl Zustand {
    pub(super) fn neu(d: &Design) -> Self {
        Zustand { eigenes: d.eigenes_an, feld: 3, ..Default::default() }
    }

    /// Reiter "Vorlagen" nach vorne (für die Ersteinrichtung)
    pub(super) fn vorlagen_zeigen(&mut self) {
        self.eigenes = false;
    }

    /// Regler und Hex-Feld auf eine Farbe stellen, die nicht vom Farbwähler kommt
    fn uebernehmen(&mut self, f: [u8; 3], hex: String) {
        let (h, s, v) = egui::ecolor::hsv_from_rgb(f.map(|x| x as f32 / 255.0));
        // Grau und Schwarz haben keinen Farbton → den bisherigen behalten
        self.hsv = [if s > 0.0 && v > 0.0 { h } else { self.hsv[0] }, s, v];
        self.fuer = Some(f);
        self.hex = hex;
    }
}

impl EinstellungsApp {
    pub(super) fn seite_design(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, tr("Design"), tr("Farben dieses Fensters — deine Docks bleiben, wie sie sind"));
        ui.add_space(A4);
        let namen = [tr("Vorlagen"), tr("Eigenes")];
        let id = egui::Id::unique("design_reiter");
        if let Some(neu) = b::segmente(ui, id, &namen, self.design.eigenes as usize, &[], "") {
            self.design.eigenes = neu == 1;
            if self.design.eigenes {
                let d = &mut self.config.allgemein.design;
                d.eigenes.get_or_insert(t::vorlage(d).farben);
                d.eigenes_an = true;
            }
        }
        ui.add_space(A4);
        b::rollbereich(ui, "design", |ui| self.design_inhalt(ui));
    }

    pub(super) fn design_inhalt(&mut self, ui: &mut egui::Ui) {
        if self.design.eigenes && !super::suche::aktiv() {
            self.eigenes_design(ui);
            return;
        }
        let d = &mut self.config.allgemein.design;
        for (gruppe, titel) in
            [(Gruppe::Dunkel, tr("Dunkel")), (Gruppe::Schwarz, tr("Schwarz")), (Gruppe::Hell, tr("Hell"))]
        {
            let vorlagen: Vec<&Vorlage> = t::VORLAGEN.iter().filter(|v| v.gruppe == gruppe).collect();
            let namen = vorlagen.iter().map(|v| v.name).collect::<Vec<_>>().join(" ");
            let aktiv = if d.eigenes_an { "" } else { t::vorlage(d).name };
            let mut gewaehlt = None;
            b::gruppe(ui, titel, |g| {
                g.frei_mit(&namen, |ui| gewaehlt = karten(ui, &vorlagen, aktiv));
            });
            if let Some(name) = gewaehlt {
                // Der Standard steht als "" in der Datei (= Abschnitt fällt ganz weg)
                d.vorlage = if name == t::VORLAGEN[0].name { String::new() } else { name.into() };
                d.eigenes_an = false;
            }
        }
    }

    /// Reiter "Eigenes": links die 5 Farben, rechts der Farbwähler
    fn eigenes_design(&mut self, ui: &mut egui::Ui) {
        let vorlage = t::vorlage(&self.config.allgemein.design);
        let Some(farben) = self.config.allgemein.design.eigenes.as_mut() else { return };
        let z = &mut self.design;
        b::gruppe(ui, tr("Eigene Farben"), |g| {
            g.frei(|ui| {
                let breite = ui.available_width();
                if breite < 460.0 {
                    farbfelder(ui, farben, &mut z.feld);
                    ui.add_space(A3);
                    farbwaehler(ui, farbe(farben, z.feld), z);
                } else {
                    let links = 210.0;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = A4;
                        ui.vertical(|ui| {
                            ui.set_width(links);
                            farbfelder(ui, farben, &mut z.feld);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(breite - links - A4);
                            farbwaehler(ui, farbe(farben, z.feld), z);
                        });
                    });
                }
            });
            // Lesbarkeit: der schlechtere Wert zählt (Text steht auf Flächen und auf dem Hintergrund)
            let c = |f: [u8; 3]| Color32::from_rgb(f[0], f[1], f[2]);
            let text = c(farben.text);
            let k = t::kontrast(text, c(farben.flaeche)).min(t::kontrast(text, c(farben.hintergrund)));
            let (hinweis, punkt) = if k >= 4.5 {
                (tr("Gut lesbar"), t::gruen())
            } else {
                (tr("Zu wenig Kontrast — der Text wird automatisch angepasst"), t::gelb())
            };
            g.zeile(tr("Lesbarkeit"), hinweis, 90.0, |ui| {
                ui.label(egui::RichText::new(format!("{k:.1} : 1")).color(t::text()));
                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, punkt);
            });
            g.zeile(tr("Neu beginnen"), tr("Nimmt wieder die Farben der letzten Vorlage"), 150.0, |ui| {
                if b::knopf(ui, &trf("Von „{name}“", &[("name", &vorlage.name)]), Art::Normal).clicked() {
                    *farben = vorlage.farben;
                }
            });
        });
    }
}

/// Die Farbe Nummer `i` in der Reihenfolge der Liste
fn farbe(f: &mut Farbsatz, i: usize) -> &mut [u8; 3] {
    match i {
        0 => &mut f.hintergrund,
        1 => &mut f.flaeche,
        2 => &mut f.text,
        3 => &mut f.akzent,
        _ => &mut f.akzent_2,
    }
}

/// Karten der Vorlagen — so viele nebeneinander, wie passen. Gibt die angeklickte zurück.
fn karten(ui: &mut egui::Ui, vorlagen: &[&Vorlage], aktiv: &str) -> Option<&'static str> {
    let breite = ui.available_width();
    let spalten = (((breite + A3) / (140.0 + A3)) as usize).clamp(1, 4);
    let b_karte = (breite - A3 * (spalten - 1) as f32) / spalten as f32;
    let h_karte = 108.0;
    let zeilen = vorlagen.len().div_ceil(spalten);
    let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, zeilen as f32 * (h_karte + A3) - A3), Sense::hover());
    let mut gewaehlt = None;
    for (k, v) in vorlagen.iter().enumerate() {
        let platz = Vec2::new((k % spalten) as f32 * (b_karte + A3), (k / spalten) as f32 * (h_karte + A3));
        let r = Rect::from_min_size(rahmen.min + platz, Vec2::new(b_karte, h_karte));
        let a = ui.interact(r, egui::Id::unique(("design", v.name)), Sense::click());
        let an = v.name == aktiv;
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered());
        let p = ui.painter();
        karte_malen(p, r, v, h);
        let rand = if an || a.has_focus() { t::akzent() } else { t::mische(t::linie(), t::text_3(), h) };
        let stroke = Stroke::new(if an { 2.0 } else { 1.0 }, rand);
        p.rect_stroke(r, CornerRadius::same(t::R_MITTEL + 2), stroke, StrokeKind::Inside);
        if an {
            let ecke = Pos2::new(r.right() - 16.0, r.bottom() - 15.0);
            symbole::haken(p, ecke, t::farben_von(v).akzent, 2.0);
        }
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            gewaehlt = Some(v.name);
        }
    }
    gewaehlt
}

/// Das Fenster in klein, in den Farben der Vorlage
fn karte_malen(p: &egui::Painter, r: Rect, v: &Vorlage, h: f32) {
    let f = t::farben_von(v);
    t::hintergrund(p, r, t::R_MITTEL + 2, &f);
    let strich = |x: f32, y: f32, b: f32, h: f32, farbe: Color32| {
        p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(b, h)), h / 2.0, farbe);
    };
    // Links die Navigation: Logo + drei Einträge
    let (x, y) = (r.left() + 11.0, r.top() + 11.0);
    t::verlauf_mit(p, Rect::from_min_size(Pos2::new(x, y), Vec2::splat(13.0)), 4, f.verlauf_a, f.verlauf_b, 1.0);
    strich(x, y + 22.0, 16.0, 3.0, f.akzent);
    strich(x, y + 30.0, 16.0, 3.0, f.text_3);
    strich(x, y + 38.0, 16.0, 3.0, f.text_3);
    // Rechts eine Gruppe mit Schalter und Knopf
    let kasten = Rect::from_min_max(Pos2::new(x + 25.0, y - 2.0), Pos2::new(r.right() - 10.0, r.bottom() - 32.0));
    p.rect_filled(kasten, 6, t::deckkraft(f.flaeche, 0.85));
    p.rect_stroke(kasten, 6, Stroke::new(1.0, f.linie), StrokeKind::Inside);
    let (kx, ky, kb) = (kasten.left() + 9.0, kasten.top() + 10.0, kasten.width() - 18.0);
    strich(kx, ky, kb * 0.45, 4.0, f.text);
    strich(kx, ky + 9.0, kb * 0.62, 3.0, f.text_2);
    let schalter = Rect::from_min_size(Pos2::new(kasten.right() - 25.0, ky - 1.0), Vec2::new(16.0, 9.0));
    t::verlauf_mit(p, schalter, 5, f.verlauf_a, f.verlauf_b, 1.0);
    p.circle_filled(Pos2::new(schalter.right() - 4.5, schalter.center().y), 3.0, t::schalter_knopf(&f));
    let knopf = Rect::from_min_size(Pos2::new(kx, kasten.bottom() - 21.0), Vec2::new(kb * (0.42 + 0.06 * h), 11.0));
    t::verlauf_mit(p, knopf, 5, f.verlauf_a, f.verlauf_b, 1.0);
    p.text(Pos2::new(x, r.bottom() - 15.0), egui::Align2::LEFT_CENTER, v.name, t::fett(13.0), f.text);
}

/// Die 5 Farben untereinander — eine ist zum Bearbeiten gewählt
fn farbfelder(ui: &mut egui::Ui, farben: &mut Farbsatz, gewaehlt: &mut usize) {
    let namen = [tr("Hintergrund"), tr("Flächen"), tr("Text"), tr("Verlauf: Anfang"), tr("Verlauf: Ende")];
    for (i, name) in namen.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(A2);
        }
        let [cr, cg, cb] = *farbe(farben, i);
        let (r, a) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
        let an = *gewaehlt == i;
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered() && !an);
        let p = ui.painter();
        let rund = CornerRadius::same(t::R_MITTEL);
        p.rect_filled(r, rund, if an { t::flaeche_aktiv() } else { t::deckkraft(t::flaeche_hover(), h) });
        let rand = if an || a.has_focus() { t::akzent() } else { t::linie() };
        p.rect_stroke(r, rund, Stroke::new(1.0, rand), StrokeKind::Inside);
        let punkt = Pos2::new(r.left() + 22.0, r.center().y);
        p.circle(punkt, 11.0, Color32::from_rgb(cr, cg, cb), Stroke::new(1.0, t::text_3()));
        let x = r.left() + 42.0;
        p.text(Pos2::new(x, r.top() + 14.0), egui::Align2::LEFT_CENTER, name, t::normal(13.0), t::text());
        let hex = format!("#{cr:02X}{cg:02X}{cb:02X}");
        p.text(Pos2::new(x, r.top() + 31.0), egui::Align2::LEFT_CENTER, hex, t::normal(11.5), t::text_2());
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *gewaehlt = i;
        }
    }
}

/// Farbwähler: Fläche (Sättigung/Helligkeit), Farbton-Leiste und Hex-Feld
fn farbwaehler(ui: &mut egui::Ui, farbe: &mut [u8; 3], z: &mut Zustand) {
    // Andere Farbe gewählt oder von außen geändert → Regler nachziehen
    if z.fuer != Some(*farbe) {
        z.uebernehmen(*farbe, hex_text(*farbe));
    }
    let aus_hsv =
        |[h, s, v]: [f32; 3]| egui::ecolor::rgb_from_hsv((h, s, v)).map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    let breite = ui.available_width();
    let mut neu = z.hsv;

    let (flaeche, a) = ui.allocate_exact_size(Vec2::new(breite, 168.0), Sense::click_and_drag());
    if let Some(m) = a.interact_pointer_pos() {
        neu[1] = ((m.x - flaeche.left()) / flaeche.width()).clamp(0.0, 1.0);
        neu[2] = 1.0 - ((m.y - flaeche.top()) / flaeche.height()).clamp(0.0, 1.0);
    }
    a.on_hover_cursor(egui::CursorIcon::Crosshair);
    ui.add_space(A3);
    let (leiste, a) = ui.allocate_exact_size(Vec2::new(breite, 16.0), Sense::click_and_drag());
    if let Some(m) = a.interact_pointer_pos() {
        neu[0] = ((m.x - leiste.left() - 8.0) / (leiste.width() - 16.0)).clamp(0.0, 1.0);
    }
    a.on_hover_cursor(egui::CursorIcon::PointingHand);

    if neu != z.hsv {
        z.hsv = neu;
        *farbe = aus_hsv(neu);
        z.fuer = Some(*farbe);
        z.hex = hex_text(*farbe);
    }

    // Malen
    let [h, s, v] = z.hsv;
    let c = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let ton = c(aus_hsv([h, 1.0, 1.0]));
    let p = ui.painter();
    t::ecken_verlauf(p, flaeche, t::R_MITTEL, [Color32::WHITE, ton, Color32::BLACK, Color32::BLACK], 1.0);
    let griff = |m: Pos2, farbe: Color32| {
        p.circle(m, 8.0, farbe, Stroke::new(2.5, Color32::WHITE));
        p.circle_stroke(m, 9.8, Stroke::new(1.0, Color32::from_black_alpha(140)));
    };
    let innen = flaeche.shrink(1.0);
    griff(Pos2::new(egui::lerp(innen.x_range(), s), egui::lerp(innen.y_range(), 1.0 - v)), c(*farbe));
    // Enden der Leiste in Rot, damit der Griff nie übersteht
    let mitte = leiste.shrink2(Vec2::new(8.0, 2.0));
    p.rect_filled(leiste.shrink2(Vec2::new(0.0, 2.0)), 6, Color32::from_rgb(255, 0, 0));
    t::farbton_leiste(p, mitte, 0);
    griff(Pos2::new(egui::lerp(mitte.x_range(), h), mitte.center().y), ton);

    // Hex-Feld
    ui.add_space(A3);
    ui.horizontal(|ui| {
        let (probe, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
        ui.painter().rect_filled(probe, CornerRadius::same(t::R_MITTEL), c(*farbe));
        ui.painter().rect_stroke(
            probe,
            CornerRadius::same(t::R_MITTEL),
            Stroke::new(1.0, t::linie()),
            StrokeKind::Inside,
        );
        ui.add_space(A1);
        ui.spacing_mut().interact_size.y = 0.0; // so hoch wie das Farbfeld daneben
        let feld = b::textfeld(ui, &mut z.hex, 7, 110.0);
        if feld.changed() {
            if let Some(f) = hex_lesen(&z.hex) {
                *farbe = f;
                z.uebernehmen(f, z.hex.clone()); // Getipptes stehen lassen
            }
        } else if feld.lost_focus() {
            z.hex = hex_text(*farbe); // Unfertiges verwerfen
        }
    });
    ui.add_space(A5 - A4);
}

fn hex_text([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// "#2DD4BF" oder "2dd4bf" → Farbe
fn hex_lesen(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let zahl = u32::from_str_radix(t, 16).ok()?;
    Some([(zahl >> 16) as u8, (zahl >> 8) as u8, zahl as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_hin_und_zurueck() {
        assert_eq!(hex_lesen("#2DD4BF"), Some([0x2D, 0xD4, 0xBF]));
        assert_eq!(hex_lesen(" 2dd4bf "), Some([0x2D, 0xD4, 0xBF]));
        assert_eq!(hex_text([0x2D, 0xD4, 0xBF]), "#2DD4BF");
        for falsch in ["", "#", "#12345", "#1234567", "#12345G", "+12345", "äöü"] {
            assert_eq!(hex_lesen(falsch), None, "{falsch}");
        }
    }
}
