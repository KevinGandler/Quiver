// einstellungen/symbole.rs — kleine Strich-Symbole (selbst gemalt, keine Bilddateien).
//
// Alle Symbole sind ca. 16 × 16 Punkte groß, um `mitte` herum gemalt, mit gleicher Strichstärke.

use super::thema::{self as t};
use crate::config::Kante;
use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

const STRICH: f32 = 1.5;

fn linie(p: &Painter, a: Pos2, b: Pos2, farbe: Color32) {
    p.line_segment([a, b], Stroke::new(STRICH, farbe));
}

/// Mini-Bildschirm mit einem Balken an der Kante, an der das Dock sitzt
pub fn kante(p: &Painter, kante: Kante, mitte: Pos2, farbe: Color32) {
    let schirm = Rect::from_center_size(mitte, Vec2::new(18.0, 14.0));
    p.rect_stroke(schirm, CornerRadius::same(3), Stroke::new(1.3, t::deckkraft(farbe, 0.7)), StrokeKind::Middle);
    let balken = match kante {
        Kante::Unten => Rect::from_center_size(Pos2::new(mitte.x, schirm.bottom() - 3.0), Vec2::new(10.0, 2.6)),
        Kante::Oben => Rect::from_center_size(Pos2::new(mitte.x, schirm.top() + 3.0), Vec2::new(10.0, 2.6)),
        Kante::Links => Rect::from_center_size(Pos2::new(schirm.left() + 3.0, mitte.y), Vec2::new(2.6, 7.0)),
        Kante::Rechts => Rect::from_center_size(Pos2::new(schirm.right() - 3.0, mitte.y), Vec2::new(2.6, 7.0)),
    };
    p.rect_filled(balken, CornerRadius::same(1), farbe);
}

/// Plus (z. B. "Neues Dock")
pub fn plus(p: &Painter, mitte: Pos2, farbe: Color32) {
    linie(p, mitte + Vec2::new(-5.5, 0.0), mitte + Vec2::new(5.5, 0.0), farbe);
    linie(p, mitte + Vec2::new(0.0, -5.5), mitte + Vec2::new(0.0, 5.5), farbe);
}

/// Zahnrad (Allgemein)
pub fn zahnrad(p: &Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte, 3.6, Stroke::new(STRICH, farbe));
    for i in 0..8 {
        let winkel = i as f32 * std::f32::consts::TAU / 8.0;
        let r = Vec2::new(winkel.cos(), winkel.sin());
        p.line_segment([mitte + r * 5.4, mitte + r * 7.6], Stroke::new(2.2, farbe));
    }
}

/// Animationen: ein Kreis mit Bewegungsspuren dahinter (wie etwas, das vorbeisaust)
pub fn animation(p: &Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte + Vec2::new(3.0, 0.0), 4.2, Stroke::new(STRICH, farbe));
    linie(p, mitte + Vec2::new(-7.5, -3.0), mitte + Vec2::new(-3.5, -3.0), t::deckkraft(farbe, 0.8));
    linie(p, mitte + Vec2::new(-8.0, 0.0), mitte + Vec2::new(-3.0, 0.0), farbe);
    linie(p, mitte + Vec2::new(-7.5, 3.0), mitte + Vec2::new(-3.5, 3.0), t::deckkraft(farbe, 0.8));
}

/// Kreis mit "i" (Updates & Info)
pub fn info(p: &Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte, 7.0, Stroke::new(STRICH, farbe));
    linie(p, mitte + Vec2::new(0.0, -0.5), mitte + Vec2::new(0.0, 3.8), farbe);
    p.circle_filled(mitte + Vec2::new(0.0, -3.4), 1.0, farbe);
}

/// Mülleimer: Deckel mit Griff, Eimer mit zwei Rillen
pub fn muell(p: &Painter, mitte: Pos2, farbe: Color32) {
    let m = mitte + Vec2::new(0.0, 0.5);
    linie(p, m + Vec2::new(-6.0, -4.5), m + Vec2::new(6.0, -4.5), farbe);
    linie(p, m + Vec2::new(-2.0, -6.5), m + Vec2::new(2.0, -6.5), farbe);
    linie(p, m + Vec2::new(-2.0, -6.5), m + Vec2::new(-2.0, -4.5), farbe);
    linie(p, m + Vec2::new(2.0, -6.5), m + Vec2::new(2.0, -4.5), farbe);
    let e = [m + Vec2::new(-4.5, -2.5), m + Vec2::new(-3.6, 6.5), m + Vec2::new(3.6, 6.5), m + Vec2::new(4.5, -2.5)];
    linie(p, e[0], e[1], farbe);
    linie(p, e[1], e[2], farbe);
    linie(p, e[2], e[3], farbe);
    p.line_segment([m + Vec2::new(-1.3, -0.5), m + Vec2::new(-1.1, 4.3)], Stroke::new(1.2, farbe));
    p.line_segment([m + Vec2::new(1.3, -0.5), m + Vec2::new(1.1, 4.3)], Stroke::new(1.2, farbe));
}

/// Pfeil nach unten in eine Schale (Herunterladen / Update)
pub fn herunterladen(p: &Painter, mitte: Pos2, farbe: Color32) {
    linie(p, mitte + Vec2::new(0.0, -6.0), mitte + Vec2::new(0.0, 3.0), farbe);
    linie(p, mitte + Vec2::new(-3.8, -0.5), mitte + Vec2::new(0.0, 3.3), farbe);
    linie(p, mitte + Vec2::new(3.8, -0.5), mitte + Vec2::new(0.0, 3.3), farbe);
    linie(p, mitte + Vec2::new(-6.0, 6.0), mitte + Vec2::new(6.0, 6.0), farbe);
}

/// Haken (✓)
pub fn haken(p: &Painter, mitte: Pos2, farbe: Color32, breite: f32) {
    let s = Stroke::new(breite, farbe);
    p.line_segment([mitte + Vec2::new(-4.5, 0.2), mitte + Vec2::new(-1.4, 3.3)], s);
    p.line_segment([mitte + Vec2::new(-1.4, 3.3), mitte + Vec2::new(4.6, -3.6)], s);
}

/// Ausrufezeichen im Kreis (Warnung)
pub fn warnung(p: &Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte, 7.0, Stroke::new(STRICH, farbe));
    linie(p, mitte + Vec2::new(0.0, -3.8), mitte + Vec2::new(0.0, 1.0), farbe);
    p.circle_filled(mitte + Vec2::new(0.0, 3.6), 1.0, farbe);
}

/// Pfeil für aufklappbare Abschnitte. `offen`: 0 = zeigt nach rechts, 1 = nach unten
pub fn pfeil(p: &Painter, mitte: Pos2, farbe: Color32, offen: f32) {
    let winkel = offen * std::f32::consts::FRAC_PI_2;
    let (s, c) = winkel.sin_cos();
    let drehen = |v: Vec2| mitte + Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c);
    linie(p, drehen(Vec2::new(-1.8, -4.0)), drehen(Vec2::new(2.2, 0.0)), farbe);
    linie(p, drehen(Vec2::new(2.2, 0.0)), drehen(Vec2::new(-1.8, 4.0)), farbe);
}

// ── Fensterknöpfe ───────────────────────────────────────────

pub fn minimieren(p: &Painter, mitte: Pos2, farbe: Color32) {
    linie(p, mitte + Vec2::new(-5.5, 0.0), mitte + Vec2::new(5.5, 0.0), farbe);
}

pub fn maximieren(p: &Painter, mitte: Pos2, farbe: Color32) {
    let r = Rect::from_center_size(mitte, Vec2::splat(10.0));
    p.rect_stroke(r, CornerRadius::same(2), Stroke::new(STRICH, farbe), StrokeKind::Middle);
}

/// Wiederherstellen: zwei versetzte Rechtecke. `fuellung` = Farbe hinter dem Knopf.
pub fn wiederherstellen(p: &Painter, mitte: Pos2, farbe: Color32, fuellung: Color32) {
    let hinten = Rect::from_center_size(mitte + Vec2::new(1.5, -1.5), Vec2::splat(8.5));
    let vorne = Rect::from_center_size(mitte + Vec2::new(-1.5, 1.5), Vec2::splat(8.5));
    p.rect_stroke(hinten, CornerRadius::same(2), Stroke::new(STRICH, farbe), StrokeKind::Middle);
    p.rect_filled(vorne, CornerRadius::same(2), fuellung);
    p.rect_stroke(vorne, CornerRadius::same(2), Stroke::new(STRICH, farbe), StrokeKind::Middle);
}

pub fn schliessen(p: &Painter, mitte: Pos2, farbe: Color32) {
    let d = 5.0;
    linie(p, mitte + Vec2::new(-d, -d), mitte + Vec2::new(d, d), farbe);
    linie(p, mitte + Vec2::new(-d, d), mitte + Vec2::new(d, -d), farbe);
}

/// Lupe (Suche)
pub fn lupe(p: &Painter, mitte: Pos2, farbe: Color32) {
    let s = Stroke::new(1.5, farbe);
    p.circle_stroke(mitte + Vec2::new(-1.5, -1.5), 4.5, s);
    p.line_segment([mitte + Vec2::new(1.8, 1.8), mitte + Vec2::new(5.0, 5.0)], s);
}

/// Halb gefüllter Kreis (Design)
pub fn design(p: &Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte, 7.0, Stroke::new(1.4, farbe));
    let bogen = (0..=16).map(|i| {
        let w = std::f32::consts::PI * (i as f32 / 16.0 - 0.5);
        mitte + 4.6 * Vec2::new(w.cos(), w.sin())
    });
    p.add(eframe::egui::Shape::convex_polygon(bogen.collect(), farbe, Stroke::NONE));
}

/// Vier Kästchen (Widgets)
pub fn widgets(p: &Painter, mitte: Pos2, farbe: Color32) {
    for (x, y) in [(-4.0, -4.0), (4.0, -4.0), (-4.0, 4.0), (4.0, 4.0)] {
        let r = Rect::from_center_size(mitte + Vec2::new(x, y), Vec2::splat(6.4));
        p.rect_stroke(r, 2.0, Stroke::new(1.4, farbe), StrokeKind::Inside);
    }
}
