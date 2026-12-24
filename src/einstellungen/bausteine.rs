// einstellungen/bausteine.rs — die eigenen Bedienelemente: Gruppen, Zeilen, Schalter, Regler,
// Segmente, Knöpfe, Reiter, aufklappbare Abschnitte. Farben & Maße kommen aus thema.rs.
//
// Zeilen passen sich der Breite an: Ist genug Platz, steht die Beschriftung links und das
// Bedienelement rechts. Wird das Fenster schmal, rutscht das Bedienelement UNTER die
// Beschriftung — so wird nie etwas abgeschnitten oder überdeckt.

use super::thema::{self as t, A1, A2, A3, A4, A5};
use crate::sprache::tr;
use eframe::egui::{
    self, emath::easing, Align, Color32, CornerRadius, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use std::ops::RangeInclusive;

// ── Animation ───────────────────────────────────────────────

/// Ein Wert, der weich zu seinem Ziel gleitet (schnell am Anfang, sanft am Ende).
/// Solange er noch unterwegs ist, bittet er egui um das nächste Bild — danach Ruhe (0 % CPU).
#[derive(Default)]
pub struct Weich {
    wert: Option<f32>,
}

impl Weich {
    /// Bewegt den Wert Richtung `ziel`. `tempo`: höher = schneller (10–20 fühlt sich gut an).
    pub fn zu(&mut self, ctx: &egui::Context, ziel: f32, tempo: f32) -> f32 {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let wert = self.wert.get_or_insert(ziel);
        *wert += (ziel - *wert) * (1.0 - (-tempo * dt).exp());
        if (ziel - *wert).abs() > 0.002 {
            ctx.request_repaint();
        } else {
            *wert = ziel;
        }
        *wert
    }

    /// Springt sofort auf einen Wert (ohne Animation)
    pub fn setze(&mut self, wert: f32) {
        self.wert = Some(wert);
    }
}

/// Hover-Animation 0.0 → 1.0 für ein Element (mit sanftem Auslaufen)
pub fn hover_anim(ctx: &egui::Context, id: egui::Id, an: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, an, 0.16, easing::cubic_out)
}

// ── Logo ────────────────────────────────────────────────────

/// Das Quiver-Logo — in genau der Pixelgröße gemalt, in der es erscheint (immer scharf),
/// und dann als Bild gemerkt: gemalt wird es also nur einmal pro Größe.
pub fn logo(painter: &egui::Painter, rect: Rect) {
    let ctx = painter.ctx();
    let px = (rect.width() * ctx.pixels_per_point()).round().max(8.0) as u32;
    let id = egui::Id::unique(("quiver_logo", px));
    let bild = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let rgba: Vec<u8> = crate::logo::rgba(px).into_iter().flatten().collect();
        let farbe = egui::ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba);
        let tex = ctx.load_texture(format!("logo{px}"), farbe, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
        tex
    });
    painter.image(bild.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
}

/// Logo als Fenster-Icon (Taskleiste, Alt+Tab)
pub fn fenster_icon() -> egui::IconData {
    let groesse = 64;
    egui::IconData { rgba: crate::logo::rgba(groesse).into_iter().flatten().collect(), width: groesse, height: groesse }
}

// ── Texte ───────────────────────────────────────────────────

/// Seitentitel + Untertitel (gleiche Maße wie der Kopf einer Dock-Seite)
pub fn seiten_titel(ui: &mut egui::Ui, titel: &str, untertitel: &str) {
    let (kopf, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), KOPF_HOEHE), Sense::hover());
    let p = ui.painter();
    p.text(Pos2::new(kopf.left(), kopf.top() + 19.0), egui::Align2::LEFT_CENTER, titel, t::fett(t::S_TITEL), t::text());
    p.text(
        Pos2::new(kopf.left(), kopf.top() + 46.0),
        egui::Align2::LEFT_CENTER,
        untertitel,
        t::normal(t::S_HINWEIS + 0.5),
        t::text_2(),
    );
}

/// Höhe des Seitenkopfs (Titel + Untertitel)
pub const KOPF_HOEHE: f32 = 58.0;

/// Kleiner Hinweistext (z. B. unter einer Gruppe), optional farbig
pub fn hinweis(ui: &mut egui::Ui, text: &str, farbe: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(t::S_HINWEIS).color(farbe)).wrap());
}

/// Dünne Trennlinie über die ganze Breite
pub fn trennlinie(ui: &mut egui::Ui) {
    let breite = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(breite, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t::linie_fein());
}

/// Rollbarer Bereich für den Inhalt einer Seite. Der (schmale, schwebende) Rollbalken sitzt
/// rechts NEBEN dem Inhalt — so überdeckt er nie einen Regler oder Knopf.
pub fn rollbereich(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, inhalt: impl FnOnce(&mut egui::Ui)) {
    let mut r = ui.available_rect_before_wrap();
    r.max.x += A4;
    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).id_salt(id).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { right: A4 as i8, ..Default::default() }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                inhalt(ui);
                ui.add_space(t::A6);
            });
        });
    });
}

// ── Gruppen & Zeilen ────────────────────────────────────────

/// Eine Gruppe zusammengehöriger Einstellungen: kleine Überschrift, darunter ein Kasten.
/// Zwischen den Zeilen kommen die Trennlinien von selbst.
pub fn gruppe(ui: &mut egui::Ui, titel: &str, inhalt: impl FnOnce(&mut Gruppe)) {
    // Suche: nur passende Zeilen, darüber die Überschrift "Ort › Gruppe" — ohne Treffer gar kein Kasten
    if super::suche::aktiv() {
        let vorher = super::suche::treffer();
        let mut rahmen = kasten_rahmen().begin(ui);
        let innen = &mut rahmen.content_ui;
        innen.set_width(innen.available_width());
        innen.spacing_mut().item_spacing.y = 0.0;
        inhalt(&mut Gruppe { ui: innen, n: 0, titel: titel.to_string(), kopf: false });
        if super::suche::treffer() > vorher {
            rahmen.end(ui);
            ui.add_space(A3);
        }
        return;
    }
    if !titel.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(titel).font(t::fett(t::S_ABSCHNITT)).color(t::text_2())));
        ui.add_space(A1);
    }
    kasten(ui, |ui| {
        let mut g = Gruppe { ui, n: 0, titel: String::new(), kopf: true };
        inhalt(&mut g);
    });
    ui.add_space(A5);
}

/// Der Kasten einer Gruppe (Hintergrund, feiner Rand, runde Ecken)
fn kasten_rahmen() -> egui::Frame {
    egui::Frame::new()
        .fill(t::karte())
        .stroke(Stroke::new(1.0, t::linie()))
        .corner_radius(CornerRadius::same(t::R_GROSS))
        .inner_margin(egui::Margin::symmetric(A4 as i8, A1 as i8))
}

fn kasten<R>(ui: &mut egui::Ui, inhalt: impl FnOnce(&mut egui::Ui) -> R) -> R {
    kasten_rahmen()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            inhalt(ui)
        })
        .inner
}

/// Die Zeilen in einer Gruppe
pub struct Gruppe<'a> {
    pub ui: &'a mut egui::Ui,
    n: usize,
    titel: String, // für die Suche
    kopf: bool,    // Suche: Überschrift schon gemalt?
}

impl Gruppe<'_> {
    /// Vor jeder Zeile außer der ersten: Trennlinie
    fn naechste(&mut self) {
        if !self.kopf {
            self.kopf = true;
            treffer_kopf(self.ui, &self.titel);
        }
        if super::suche::aktiv() {
            super::suche::treffer_zaehlen();
        }
        if self.n > 0 {
            trennlinie(self.ui);
        }
        self.n += 1;
    }

    /// Zeile mit beliebigem Bedienelement rechts (`breite` = wie viel Platz es braucht)
    pub fn zeile(&mut self, name: &str, hinweis: &str, breite: f32, rechts: impl FnOnce(&mut egui::Ui)) {
        if !super::suche::passt(&[name, hinweis, &self.titel]) {
            return;
        }
        self.naechste();
        zeile(self.ui, name, hinweis, breite, rechts);
    }

    /// Ein-/Aus-Schalter. Gibt `true` zurück, wenn umgeschaltet wurde.
    pub fn schalter(&mut self, name: &str, hinweis: &str, wert: &mut bool) -> bool {
        let mut geaendert = false;
        self.zeile(name, hinweis, 40.0, |ui| {
            geaendert = kippschalter(ui, wert).changed();
        });
        geaendert
    }

    /// Schieberegler mit Wert-Anzeige
    pub fn regler<T: egui::emath::Numeric>(
        &mut self,
        name: &str,
        hinweis: &str,
        wert: &mut T,
        bereich: RangeInclusive<T>,
        anzeige: impl Fn(f64) -> String,
    ) {
        self.zeile(name, hinweis, REGLER_BREITE + A2 + WERT_BREITE, |ui| {
            let text = anzeige(wert.to_f64());
            wert_feld(ui, wert, bereich.clone(), &text);
            ui.add_space(A2);
            let breite = (ui.available_width()).clamp(120.0, REGLER_BREITE);
            schieber(ui, wert, bereich, breite);
        });
    }

    /// Auswahl aus wenigen Möglichkeiten (Segmente). Gibt die neu gewählte zurück.
    #[allow(clippy::too_many_arguments)]
    pub fn auswahl(
        &mut self,
        name: &str,
        hinweis: &str,
        id: egui::Id,
        namen: &[&str],
        aktuell: usize,
        gesperrt: &[bool],
        gesperrt_tipp: &str,
    ) -> Option<usize> {
        let breite = segmente_breite(self.ui, namen);
        let mut neu = None;
        self.zeile(name, hinweis, breite, |ui| {
            neu = segmente(ui, id, namen, aktuell, gesperrt, gesperrt_tipp);
        });
        neu
    }

    /// Farbe wählen (mit Deckkraft)
    pub fn farbe(&mut self, name: &str, hinweis: &str, wert: &mut [u8; 4]) {
        self.zeile(name, hinweis, 190.0, |ui| {
            ui.spacing_mut().interact_size = Vec2::new(44.0, t::KNOPF_HOEHE);
            // Mit einer Kopie arbeiten: der Farbwähler rundet sonst schon beim Anzeigen minimal
            let mut kopie = *wert;
            if ui.color_edit_button_srgba_unmultiplied(&mut kopie).changed() {
                *wert = kopie;
            }
            ui.add_space(A1);
            let text = format!("#{:02X}{:02X}{:02X} · {:.0} %", wert[0], wert[1], wert[2], wert[3] as f32 / 2.55);
            ui.label(egui::RichText::new(text).size(t::S_HINWEIS).color(t::text_2()));
        });
    }

    /// Eigener Inhalt über die ganze Breite, OHNE Innenabstand (z. B. eine Zeile der App-Liste)
    pub fn eigene(&mut self, inhalt: impl FnOnce(&mut egui::Ui)) {
        if !super::suche::passt(&[&self.titel]) {
            return;
        }
        self.naechste();
        inhalt(self.ui);
    }

    /// Freier Inhalt über die ganze Breite (z. B. die Look-Kacheln)
    pub fn frei(&mut self, inhalt: impl FnOnce(&mut egui::Ui)) {
        self.frei_mit("", inhalt);
    }

    /// Wie `frei`, aber unter `name` auch auffindbar (z. B. die Look-Kacheln unter "Look")
    pub fn frei_mit(&mut self, name: &str, inhalt: impl FnOnce(&mut egui::Ui)) {
        if !super::suche::passt(&[name, &self.titel]) {
            return;
        }
        self.naechste();
        ui_mit_rand(self.ui, inhalt);
    }

    /// Aufklappbare Zeile in der Gruppe (z. B. die Liste der Animationen), `wert` steht rechts
    pub fn klappzeile(&mut self, id: egui::Id, titel: &str, wert: &str, inhalt: impl FnOnce(&mut Gruppe)) {
        // Suche: Inhalt offen, mit eigener Überschrift vor dem ersten Treffer
        if super::suche::aktiv() {
            inhalt(&mut Gruppe { ui: self.ui, n: 0, titel: titel.to_string(), kopf: false });
            return;
        }
        self.naechste();
        klappen(self.ui, id, titel, wert, true, inhalt);
    }
}

/// Suche: Überschrift über den Treffern einer Gruppe — "Hauptdock › Verhalten › Maus", anklickbar
fn treffer_kopf(ui: &mut egui::Ui, titel: &str) {
    let ort = super::suche::ort_text();
    let text = if titel.is_empty() { ort } else { format!("{ort} › {titel}") };
    ui.add_space(A2);
    let a = ui.add(
        egui::Label::new(egui::RichText::new(text).font(t::fett(t::S_KLEIN)).color(t::akzent())).sense(Sense::click()),
    );
    if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        super::suche::springen();
    }
    ui.add_space(A1);
}

const REGLER_BREITE: f32 = 200.0;
const WERT_BREITE: f32 = 64.0;

/// Innen etwas Luft oben und unten
fn ui_mit_rand(ui: &mut egui::Ui, inhalt: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(A3);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = A2;
        inhalt(ui);
    });
    ui.add_space(A3);
}

/// Eine Zeile: Beschriftung links, Bedienelement rechts — oder untereinander, wenn's eng wird.
/// Die Höhe wird vorher ausgerechnet, damit Text und Bedienelement genau mittig stehen.
pub fn zeile(ui: &mut egui::Ui, name: &str, hinweis: &str, breite: f32, rechts: impl FnOnce(&mut egui::Ui)) {
    let platz = ui.available_width();
    let gestapelt = platz < breite + 210.0;
    let text_breite = if gestapelt { platz } else { (platz - breite - A4).max(120.0) };

    // Texte vorab setzen (mit Umbruch) → ihre Höhe ist bekannt
    let p = ui.painter();
    let name_g = p.layout(name.to_string(), t::normal(t::S_ZEILE), t::text(), text_breite);
    let hinweis_g =
        (!hinweis.is_empty()).then(|| p.layout(hinweis.to_string(), t::normal(t::S_HINWEIS), t::text_2(), text_breite));
    let text_h = name_g.size().y + hinweis_g.as_ref().map_or(0.0, |g| 2.0 + g.size().y);

    let steuer_h = 32.0;
    let hoehe = if gestapelt { A3 + text_h + A2 + steuer_h + A3 } else { (text_h + 2.0 * A3).max(t::ZEILE_HOEHE) };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(platz, hoehe), Sense::hover());

    // Texte malen
    let y = if gestapelt { rect.top() + A3 } else { rect.center().y - text_h / 2.0 };
    let unter = y + name_g.size().y + 2.0;
    let p = ui.painter();
    p.galley(Pos2::new(rect.left(), y), name_g, t::text());
    if let Some(g) = hinweis_g {
        p.galley(Pos2::new(rect.left(), unter), g, t::text_2());
    }

    // Bedienelement: rechts mittig — oder unter dem Text, links beginnend
    let feld = if gestapelt {
        Rect::from_min_size(
            Pos2::new(rect.left(), rect.bottom() - A3 - steuer_h),
            Vec2::new(breite.min(platz), steuer_h),
        )
    } else {
        Rect::from_min_max(Pos2::new(rect.right() - breite - A2, rect.top()), rect.max)
    };
    let mut kind = ui.new_child(
        egui::UiBuilder::new().max_rect(feld).layout(Layout::right_to_left(Align::Center)).id_salt(("zeile", name)),
    );
    kind.spacing_mut().item_spacing.x = A2;
    rechts(&mut kind);
}

/// Aufklappbarer Abschnitt (für seltene Einstellungen): ein Kasten mit klickbarer Kopfzeile.
pub fn aufklappbar(ui: &mut egui::Ui, id: egui::Id, titel: &str, hinweis: &str, inhalt: impl FnOnce(&mut Gruppe)) {
    // Suche: aufgeklappt wie eine normale Gruppe (Treffer sollen nicht versteckt sein)
    if super::suche::aktiv() {
        gruppe(ui, titel, inhalt);
        return;
    }
    kasten(ui, |ui| klappen(ui, id, titel, hinweis, false, inhalt));
    ui.add_space(A5);
}

/// Klickbare Kopfzeile + Inhalt zum Aufklappen. Der Hinweis steht darunter oder (`rechts`) am Zeilenende.
fn klappen(
    ui: &mut egui::Ui,
    id: egui::Id,
    titel: &str,
    hinweis: &str,
    rechts: bool,
    inhalt: impl FnOnce(&mut Gruppe),
) {
    let mut zustand = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let breite = ui.available_width();
    let (rect, a) =
        ui.allocate_exact_size(Vec2::new(breite, if rechts { 44.0 } else { t::ZEILE_HOEHE }), Sense::click());
    let offen = zustand.openness(ui.ctx());
    let h = hover_anim(ui.ctx(), a.id, a.hovered());
    let p = ui.painter();
    super::symbole::pfeil(
        p,
        Pos2::new(rect.left() + 6.0, rect.center().y),
        t::mische(t::text_2(), t::text(), h),
        offen,
    );
    let x = rect.left() + 22.0;
    if hinweis.is_empty() || rechts {
        p.text(rect.right_center(), egui::Align2::RIGHT_CENTER, hinweis, t::normal(t::S_HINWEIS), t::text_2());
        p.text(Pos2::new(x, rect.center().y), egui::Align2::LEFT_CENTER, titel, t::normal(t::S_ZEILE), t::text());
    } else {
        p.text(Pos2::new(x, rect.center().y - 8.0), egui::Align2::LEFT_CENTER, titel, t::normal(t::S_ZEILE), t::text());
        p.text(
            Pos2::new(x, rect.center().y + 9.0),
            egui::Align2::LEFT_CENTER,
            hinweis,
            t::normal(t::S_HINWEIS),
            t::text_2(),
        );
    }
    if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        zustand.toggle(ui);
    }
    zustand.show_body_unindented(ui, |ui| {
        let mut g = Gruppe { ui, n: 1, titel: String::new(), kopf: true }; // n = 1 → schon die erste Zeile bekommt eine Trennlinie
        inhalt(&mut g);
    });
}

// ── Einzelne Bedienelemente ─────────────────────────────────

/// Ein-/Aus-Schalter (wie bei Windows 11)
pub fn kippschalter(ui: &mut egui::Ui, wert: &mut bool) -> egui::Response {
    let (rect, mut antwort) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    if antwort.clicked() {
        *wert = !*wert;
        antwort.mark_changed();
    }
    let an = ui.ctx().animate_bool_with_time_and_easing(antwort.id, *wert, 0.2, easing::cubic_out);
    let h = hover_anim(ui.ctx(), antwort.id.with("h"), antwort.hovered());
    let p = ui.painter();
    let rund = CornerRadius::same(11);
    let aus = t::mische(t::steuer(), t::steuer_hover(), h);
    p.rect_filled(rect, rund, aus);
    t::verlauf(p, rect, rund, an);
    p.rect_filled(rect, rund, Color32::WHITE.gamma_multiply(0.08 * h * an));
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, an);
    let knopf = egui::lerp(6.5..=8.0, an) + 0.8 * h;
    p.circle_filled(
        Pos2::new(x, rect.center().y),
        knopf,
        t::mische(t::text_2(), t::mische(t::text(), t::schalter_knopf(&t::aktuell()), an), an.max(h)),
    );
    if antwort.has_focus() {
        p.rect_stroke(rect.expand(2.0), CornerRadius::same(13), Stroke::new(1.5, t::akzent()), StrokeKind::Outside);
    }
    antwort.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Schieberegler (eigener, damit er zum Rest passt). Pfeiltasten gehen auch.
pub fn schieber<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    wert: &mut T,
    bereich: RangeInclusive<T>,
    breite: f32,
) -> egui::Response {
    let (min, max) = (bereich.start().to_f64(), bereich.end().to_f64());
    let (rect, mut antwort) = ui.allocate_exact_size(Vec2::new(breite, 24.0), Sense::click_and_drag());
    let schiene = rect.shrink2(Vec2::new(8.0, 0.0)); // Platz für den halben Knopf links und rechts
    let spanne = (max - min).max(f64::EPSILON);
    let runden = |v: f64| if T::INTEGRAL { v.round() } else { v };

    let mut neu = wert.to_f64();
    if let Some(p) = antwort.interact_pointer_pos() {
        if antwort.dragged() || antwort.clicked() {
            let anteil = ((p.x - schiene.left()) / schiene.width().max(1.0)).clamp(0.0, 1.0) as f64;
            neu = runden(min + anteil * spanne);
        }
    }
    if antwort.has_focus() {
        let schritt = if T::INTEGRAL { 1.0 } else { spanne / 100.0 };
        ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp) {
                neu = runden(neu + schritt);
            }
            if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown) {
                neu = runden(neu - schritt);
            }
        });
    }
    let neu = neu.clamp(min, max);
    if (neu - wert.to_f64()).abs() > 1e-9 {
        *wert = T::from_f64(neu);
        antwort.mark_changed();
    }

    // Malen
    let anteil = ((wert.to_f64() - min) / spanne).clamp(0.0, 1.0) as f32;
    let x = egui::lerp(schiene.left()..=schiene.right(), anteil);
    let y = rect.center().y;
    let h = hover_anim(ui.ctx(), antwort.id, antwort.hovered() || antwort.dragged());
    let p = ui.painter();
    let leiste = Rect::from_min_max(Pos2::new(schiene.left(), y - 2.0), Pos2::new(schiene.right(), y + 2.0));
    p.rect_filled(leiste, CornerRadius::same(2), t::steuer());
    let gefuellt = Rect::from_min_max(leiste.min, Pos2::new(x, leiste.max.y));
    t::verlauf(p, gefuellt, 2, 1.0);
    if h > 0.01 {
        p.circle_filled(Pos2::new(x, y), 12.0, t::deckkraft(t::akzent(), 0.18 * h));
    }
    p.circle_filled(Pos2::new(x, y), 7.5 + 0.8 * h, if t::hell() { t::akzent() } else { Color32::WHITE });
    if antwort.has_focus() {
        p.circle_stroke(Pos2::new(x, y), 10.0, Stroke::new(1.5, t::akzent()));
    }
    antwort.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Wert-Feld rechts neben dem Regler. Zeigt den Wert an — ein Klick macht es zum Eingabefeld:
/// Zahl tippen, Enter = übernehmen, Esc = abbrechen. Zu große/kleine Zahlen werden auf den
/// erlaubten Bereich begrenzt.
fn wert_feld<T: egui::emath::Numeric>(ui: &mut egui::Ui, wert: &mut T, bereich: RangeInclusive<T>, text: &str) {
    let (min, max) = (bereich.start().to_f64(), bereich.end().to_f64());
    // Kommazahlen von 0..1 bzw. 1..1,8 werden in Prozent angezeigt (Position, Zoom) → beim Tippen auch
    let faktor = if !T::INTEGRAL && max <= 2.0 { 100.0 } else { 1.0 };
    let id = ui.scope_id().with("wert_feld");
    let feld_id = id.with("eingabe");
    let (rect, antwort) = ui.allocate_exact_size(Vec2::new(WERT_BREITE, t::KNOPF_HOEHE), Sense::click());
    let rund = CornerRadius::same(t::R_MITTEL);
    let mut puffer: Option<String> = ui.data(|d| d.get_temp(id));

    let neu_id = id.with("neu");
    if puffer.is_none() && antwort.clicked() {
        // Bearbeiten beginnen: nur die Zahl. Das Feld bekommt den Fokus erst im NÄCHSTEN Bild —
        // sonst nimmt egui ihn beim Loslassen der Maus gleich wieder weg.
        let zahl = wert.to_f64() * faktor;
        let start = if T::INTEGRAL || faktor > 1.0 { format!("{zahl:.0}") } else { format!("{zahl:.1}") };
        ui.data_mut(|d| {
            d.insert_temp(id, start.clone());
            d.insert_temp(neu_id, true);
        });
        ui.ctx().request_repaint();
        puffer = Some(start);
    }
    let gerade_begonnen = ui.data(|d| d.get_temp::<bool>(neu_id)).unwrap_or(false);

    let p = ui.painter().clone();
    match puffer {
        Some(mut eingabe) => {
            p.rect_filled(rect, rund, t::feld());
            p.rect_stroke(rect, rund, Stroke::new(1.0, t::akzent()), StrokeKind::Inside);
            let feld = ui.put(
                rect.shrink2(Vec2::new(A1, 0.0)),
                egui::TextEdit::singleline(&mut eingabe)
                    .id(feld_id)
                    .frame(egui::Frame::NONE)
                    .font(t::normal(t::S_HINWEIS))
                    .align(egui::Align2::CENTER_CENTER)
                    .char_limit(8),
            );
            if gerade_begonnen && !antwort.clicked() {
                // Fokus geben und alles markieren → einfach drüberschreiben
                let mut zustand = egui::text_edit::TextEditState::load(ui.ctx(), feld_id).unwrap_or_default();
                zustand.cursor.set_char_range(Some(egui::text_selection::CCursorRange::select_all_str(&eingabe)));
                zustand.store(ui.ctx(), feld_id);
                feld.request_focus();
                ui.data_mut(|d| d.remove::<bool>(neu_id));
            }
            if feld.lost_focus() && !gerade_begonnen {
                // Esc = abbrechen, sonst (Enter oder woanders hingeklickt) übernehmen
                if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if let Some(zahl) = zahl_lesen(&eingabe) {
                        let neu = (zahl / faktor).clamp(min, max);
                        let neu = if T::INTEGRAL { neu.round() } else { neu };
                        *wert = T::from_f64(neu);
                    }
                }
                ui.data_mut(|d| d.remove::<String>(id));
            } else {
                ui.data_mut(|d| d.insert_temp(id, eingabe));
            }
        }
        None => {
            let h = hover_anim(ui.ctx(), antwort.id, antwort.hovered());
            p.rect_filled(rect, rund, t::feld());
            p.rect_stroke(
                rect,
                rund,
                Stroke::new(1.0, t::mische(t::linie(), t::steuer_hover(), h)),
                StrokeKind::Inside,
            );
            p.text(rect.center(), egui::Align2::CENTER_CENTER, text, t::normal(t::S_HINWEIS), t::text());
            antwort.on_hover_text(tr("Klicken und Wert eintippen")).on_hover_cursor(egui::CursorIcon::Text);
        }
    }
}

/// Zahl aus einer Eingabe holen: "56", "56 px", "1,5", "150 %" → nur Ziffern, Komma/Punkt, Minus zählen
fn zahl_lesen(text: &str) -> Option<f64> {
    let sauber: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    sauber.parse().ok()
}

/// Texteingabe in einem dunklen Feld
pub fn textfeld(ui: &mut egui::Ui, text: &mut String, max_zeichen: usize, breite: f32) -> egui::Response {
    let rahmen = egui::Frame::new()
        .fill(t::feld())
        .stroke(Stroke::new(1.0, t::linie()))
        .corner_radius(CornerRadius::same(t::R_MITTEL))
        .inner_margin(egui::Margin::symmetric(A3 as i8, 1)) // (das Feld selbst ist schon KNOPF_HOEHE hoch)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .frame(egui::Frame::NONE)
                    .min_size(Vec2::ZERO)
                    .align(egui::Align2::LEFT_CENTER)
                    .desired_width(breite - 2.0 * A3)
                    .char_limit(max_zeichen),
            )
        });
    // Mit Fokus: Rand in der Akzentfarbe
    if rahmen.inner.has_focus() {
        ui.painter().rect_stroke(
            rahmen.response.rect,
            CornerRadius::same(t::R_MITTEL),
            Stroke::new(1.0, t::akzent()),
            StrokeKind::Inside,
        );
    }
    rahmen.inner
}

/// Suchfeld mit Lupe
pub fn suchfeld(ui: &mut egui::Ui, rect: Rect, id: egui::Id, text: &mut String) -> egui::Response {
    let mut feld = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let fokus = feld.memory(|m| m.has_focus(id));
    let (p, rund) = (feld.painter(), CornerRadius::same(t::R_MITTEL));
    p.rect_filled(rect, rund, t::feld());
    p.rect_stroke(rect, rund, Stroke::new(1.0, if fokus { t::akzent() } else { t::linie() }), StrokeKind::Inside);
    super::symbole::lupe(p, Pos2::new(rect.left() + 16.0, rect.center().y), t::text_3());
    let innen =
        Rect::from_min_max(Pos2::new(rect.left() + 30.0, rect.top()), Pos2::new(rect.right() - 8.0, rect.bottom()));
    feld.put(
        innen,
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new(tr("Suchen")).color(t::text_3()))
            .align(egui::Align2::LEFT_CENTER)
            .char_limit(60)
            .desired_width(innen.width()),
    )
}

/// Wie breit werden die Segmente für diese Namen?
pub fn segmente_breite(ui: &egui::Ui, namen: &[&str]) -> f32 {
    namen.iter().map(|n| text_breite(ui, n, t::normal(13.0)) + 24.0).sum::<f32>() + 6.0
}

fn text_breite(ui: &egui::Ui, text: &str, schrift: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), schrift, t::text()).size().x
}

/// Mehrere Möglichkeiten nebeneinander, eine ist gewählt — die Markierung gleitet zur gewählten.
/// `gesperrt[i] == true` → Möglichkeit i kann nicht gewählt werden. Gibt die neu gewählte zurück.
pub fn segmente(
    ui: &mut egui::Ui,
    id: egui::Id,
    namen: &[&str],
    aktuell: usize,
    gesperrt: &[bool],
    gesperrt_tipp: &str,
) -> Option<usize> {
    let schrift = t::normal(13.0);
    let breiten: Vec<f32> = namen.iter().map(|n| text_breite(ui, n, schrift.clone()) + 24.0).collect();
    let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breiten.iter().sum::<f32>() + 6.0, 30.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rahmen, CornerRadius::same(t::R_MITTEL), t::feld());
    p.rect_stroke(rahmen, CornerRadius::same(t::R_MITTEL), Stroke::new(1.0, t::linie()), StrokeKind::Inside);

    let mut x = rahmen.left() + 3.0;
    let knoepfe: Vec<Rect> = breiten
        .iter()
        .map(|b| {
            let r = Rect::from_min_size(Pos2::new(x, rahmen.top() + 3.0), Vec2::new(*b, rahmen.height() - 6.0));
            x += b;
            r
        })
        .collect();

    // Animiert wird die NUMMER der Möglichkeit (nicht die Pixel-Position) — so bleibt die
    // Markierung auch beim Vergrößern/Verkleinern des Fensters genau an ihrem Platz.
    let n = knoepfe.len().max(1);
    let stelle =
        ui.ctx().animate_value_with_time(id.with("stelle"), aktuell.min(n - 1) as f32, 0.2).clamp(0.0, (n - 1) as f32);
    let (unten, oben) = (stelle.floor() as usize, stelle.ceil() as usize);
    let anteil = stelle - stelle.floor();
    let (a, b) = (knoepfe.get(unten).copied().unwrap_or(rahmen), knoepfe.get(oben).copied().unwrap_or(rahmen));
    let markierung = Rect::from_min_size(
        Pos2::new(egui::lerp(a.left()..=b.left(), anteil), a.top()),
        Vec2::new(egui::lerp(a.width()..=b.width(), anteil), a.height()),
    );
    p.rect_filled(markierung, CornerRadius::same(t::R_KLEIN), t::flaeche_aktiv());
    p.rect_stroke(markierung, CornerRadius::same(t::R_KLEIN), Stroke::new(1.0, t::steuer_hover()), StrokeKind::Inside);

    let mut gewaehlt = None;
    for (i, (rect, name)) in knoepfe.iter().zip(namen).enumerate() {
        let gesperrt = gesperrt.get(i).copied().unwrap_or(false);
        let a = ui.interact(*rect, id.with(i), if gesperrt { Sense::hover() } else { Sense::click() });
        let h = hover_anim(ui.ctx(), a.id, a.hovered() && !gesperrt && i != aktuell);
        let farbe = if i == aktuell {
            t::text()
        } else if gesperrt {
            t::text_3()
        } else {
            t::mische(t::text_2(), t::text(), h)
        };
        p.text(rect.center(), egui::Align2::CENTER_CENTER, *name, schrift.clone(), farbe);
        if gesperrt {
            if !gesperrt_tipp.is_empty() {
                a.on_hover_text(gesperrt_tipp);
            }
        } else if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && i != aktuell {
            gewaehlt = Some(i);
        }
    }
    gewaehlt
}

/// Art eines Knopfs
#[derive(Clone, Copy, PartialEq)]
pub enum Art {
    Primaer, // die eine wichtige Aktion (Akzentfarbe)
    Normal,  // alles andere
    Gefahr,  // Löschen, Deinstallieren (wird unter der Maus rot)
}

/// Ein Knopf
pub fn knopf(ui: &mut egui::Ui, text: &str, art: Art) -> egui::Response {
    let schrift = if art == Art::Primaer { t::fett(13.5) } else { t::normal(13.5) };
    let groesse = Vec2::new(text_breite(ui, text, schrift.clone()) + 2.0 * A3 + 4.0, t::KNOPF_HOEHE);
    let (rect, antwort) = ui.allocate_exact_size(groesse, Sense::click());
    let aktiv = ui.is_enabled();
    let h = hover_anim(ui.ctx(), antwort.id, antwort.hovered() && aktiv);
    let gedrueckt = antwort.is_pointer_button_down_on();
    let (fuellung, rand, schrift_farbe) = match art {
        Art::Primaer => (Color32::WHITE.gamma_multiply(0.1 * h), Color32::TRANSPARENT, t::auf_akzent()),
        Art::Normal => (
            t::mische(t::steuer(), t::steuer_hover(), h),
            t::mische(t::steuer(), t::text(), 0.12 + 0.08 * h),
            t::text(),
        ),
        // In Ruhe wie ein normaler Knopf, erst unter der Maus rot
        Art::Gefahr => (
            t::mische(t::steuer(), t::mische(t::flaeche(), t::rot(), 0.2), h),
            t::mische(t::mische(t::steuer(), t::text(), 0.12), t::rot(), 0.65 * h),
            t::mische(t::text(), t::mische(t::rot(), t::text(), 0.25), h),
        ),
    };
    let rect = if gedrueckt { rect.shrink(0.5) } else { rect };
    let deck = if aktiv { 1.0 } else { 0.45 };
    let p = ui.painter();
    if art == Art::Primaer {
        t::verlauf(p, rect, t::R_MITTEL, deck); // `fuellung` hellt ihn beim Drüberfahren auf
    }
    p.rect_filled(rect, CornerRadius::same(t::R_MITTEL), t::deckkraft(fuellung, deck));
    if rand != Color32::TRANSPARENT {
        p.rect_stroke(rect, CornerRadius::same(t::R_MITTEL), Stroke::new(1.0, rand), StrokeKind::Inside);
    }
    if antwort.has_focus() {
        p.rect_stroke(rect.expand(2.0), CornerRadius::same(10), Stroke::new(1.5, t::akzent()), StrokeKind::Outside);
    }
    p.text(rect.center(), egui::Align2::CENTER_CENTER, text, schrift, t::deckkraft(schrift_farbe, deck));
    if aktiv {
        antwort.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        antwort
    }
}

/// Kleiner quadratischer Symbol-Knopf (z. B. Mülleimer im Seitenkopf)
pub fn symbol_knopf(
    ui: &mut egui::Ui,
    id: egui::Id,
    groesse: f32,
    scharf: bool,
    malen: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(groesse), Sense::hover());
    let a = ui.interact(rect, id, Sense::click());
    let h = hover_anim(ui.ctx(), a.id, a.hovered());
    let rot = ui.ctx().animate_bool_with_time(a.id.with("rot"), scharf, 0.15);
    let grund = t::mische(t::steuer(), t::rot(), rot);
    ui.painter().rect_filled(rect, CornerRadius::same(t::R_MITTEL), t::deckkraft(grund, 0.55 * h + 0.25 * rot));
    let farbe = t::mische(t::mische(t::text_2(), t::text(), h), t::mische(t::rot(), t::text(), 0.2), rot);
    malen(ui.painter(), rect.center(), farbe);
    a.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Reiter-Leiste: Text-Reiter mit gleitendem Strich darunter. Gibt den neu gewählten zurück.
pub fn reiter(ui: &mut egui::Ui, id: egui::Id, namen: &[&str], aktuell: usize) -> Option<usize> {
    let schrift = t::normal(14.0);
    let breite = ui.available_width();
    let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, 38.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(
        Rect::from_min_max(Pos2::new(rahmen.left(), rahmen.bottom() - 1.0), rahmen.max),
        0.0,
        t::linie_fein(),
    );

    // Plätze der Reiter (links ausgerichtet — der Text beginnt bündig mit dem Inhalt darunter)
    let mut x = rahmen.left() - A2;
    let felder: Vec<Rect> = namen
        .iter()
        .map(|n| {
            let b = text_breite(ui, n, schrift.clone()) + 2.0 * A2;
            let r = Rect::from_min_size(Pos2::new(x, rahmen.top()), Vec2::new(b, rahmen.height()));
            x += b + A3;
            r
        })
        .collect();

    // Strich unter dem gewählten Reiter (gleitet; animiert wird die Nummer, nicht die Pixel)
    let n = felder.len().max(1);
    let stelle =
        ui.ctx().animate_value_with_time(id.with("stelle"), aktuell.min(n - 1) as f32, 0.22).clamp(0.0, (n - 1) as f32);
    let (unten, oben) = (stelle.floor() as usize, stelle.ceil() as usize);
    let anteil = stelle - stelle.floor();
    let (a, b) = (felder[unten], felder[oben]);
    let links = egui::lerp(a.left()..=b.left(), anteil) + A2;
    let strich_b = egui::lerp(a.width()..=b.width(), anteil) - 2.0 * A2;
    t::verlauf(&p, Rect::from_min_size(Pos2::new(links, rahmen.bottom() - 2.0), Vec2::new(strich_b, 2.0)), 1, 1.0);

    let mut gewaehlt = None;
    for (i, (rect, name)) in felder.iter().zip(namen).enumerate() {
        let a = ui.interact(*rect, id.with(i), Sense::click());
        let h = hover_anim(ui.ctx(), a.id, a.hovered() && i != aktuell);
        let farbe = if i == aktuell { t::text() } else { t::mische(t::text_2(), t::text(), h) };
        p.text(rect.center() - Vec2::new(0.0, 1.0), egui::Align2::CENTER_CENTER, *name, schrift.clone(), farbe);
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && i != aktuell {
            gewaehlt = Some(i);
        }
    }
    gewaehlt
}

/// Listen per Ziehen umsortieren: malt beim Ziehen eine Linie an die Stelle, wo die Zeile landet.
/// Beim Loslassen kommt (Zeile, Lücke) zurück → damit `verschieben` aufrufen.
pub fn umsortieren(ui: &egui::Ui, zeilen: &[egui::Response]) -> Option<(usize, usize)> {
    let von = zeilen.iter().position(|z| z.dragged() || z.drag_stopped())?;
    let maus = ui.ctx().pointer_interact_pos()?;
    let luecke = zeilen.iter().filter(|z| z.rect.center().y < maus.y).count();
    if zeilen[von].drag_stopped() {
        // Gleiche Stelle = nur geklickt (z. B. auf einen Knopf in der Zeile) → nichts zu tun
        return (luecke != von && luecke != von + 1).then_some((von, luecke));
    }
    if ui.input(|i| i.pointer.is_decidedly_dragging()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let y = zeilen.get(luecke).map_or(zeilen[zeilen.len() - 1].rect.bottom(), |z| z.rect.top());
        ui.painter().hline(zeilen[von].rect.x_range(), y, Stroke::new(2.0, t::akzent()));
    }
    None
}

/// Eintrag `von` in die Lücke `luecke` schieben (0 = vor dem ersten, len = hinter dem letzten)
pub fn verschieben<T>(liste: &mut [T], von: usize, luecke: usize) {
    if luecke > von {
        liste[von..luecke].rotate_left(1);
    } else {
        liste[luecke..=von].rotate_right(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{verschieben, zahl_lesen};

    #[test]
    fn zahlen_lesen() {
        assert_eq!(zahl_lesen("56"), Some(56.0));
        assert_eq!(zahl_lesen(" 56 px"), Some(56.0));
        assert_eq!(zahl_lesen("1,5"), Some(1.5));
        assert_eq!(zahl_lesen("150 %"), Some(150.0));
        assert_eq!(zahl_lesen("abc"), None);
        assert_eq!(zahl_lesen(""), None);
    }

    #[test]
    fn ziehen_in_jede_luecke() {
        let nach = |von, luecke| {
            let mut l = ['a', 'b', 'c', 'd'];
            verschieben(&mut l, von, luecke);
            l.iter().collect::<String>()
        };
        assert_eq!(nach(0, 4), "bcda");
        assert_eq!(nach(3, 0), "dabc");
        assert_eq!(nach(1, 3), "acbd");
        assert_eq!(nach(2, 1), "acbd");
        // Lücke direkt davor/dahinter = nichts passiert
        assert_eq!(nach(1, 1), "abcd");
        assert_eq!(nach(1, 2), "abcd");
        assert_eq!(nach(3, 4), "abcd");
    }
}
