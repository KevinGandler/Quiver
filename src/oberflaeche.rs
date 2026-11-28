// oberflaeche.rs — Farben, Animationen und eigene Bausteine fürs Einstellungsfenster.

use eframe::egui::{self, emath::easing, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::ops::RangeInclusive;
use std::sync::Arc;

// ── Farbpalette ─────────────────────────────────────────────
pub const HINTERGRUND: Color32 = Color32::from_rgb(16, 17, 22);
pub const SEITENLEISTE: Color32 = Color32::from_rgb(21, 22, 29);
pub const KARTE: Color32 = Color32::from_rgb(27, 29, 38);
pub const KARTE_RAND: Color32 = Color32::from_rgb(38, 41, 54);
pub const TEXT: Color32 = Color32::from_rgb(232, 233, 239);
pub const TEXT_LEISE: Color32 = Color32::from_rgb(139, 143, 163);
pub const AKZENT: Color32 = Color32::from_rgb(91, 140, 255);
pub const AKZENT_2: Color32 = Color32::from_rgb(166, 107, 255);
pub const ROT: Color32 = Color32::from_rgb(232, 72, 85);

/// Schriftfamilie für Überschriften (Segoe UI Semibold)
pub fn fett(groesse: f32) -> egui::FontId {
    egui::FontId::new(groesse, egui::FontFamily::Name("fett".into()))
}

/// Lädt die Windows-Systemschrift "Segoe UI" (normal + halbfett) direkt aus C:\Windows\Fonts.
/// Wird nichts mitgeliefert → keine Lizenzfragen, und das Fenster sieht aus wie Windows selbst.
/// Fehlt eine Datei, bleibt einfach die eingebaute Ersatzschrift.
fn schriften_laden(ctx: &egui::Context) {
    use egui::FontFamily;
    let mut schriften = egui::FontDefinitions::default();
    let ordner =
        std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
    let mut laden = |name: &str, datei: &str| -> bool {
        match std::fs::read(ordner.join(datei)) {
            Ok(bytes) => {
                schriften.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let normal = laden("segoe", "segoeui.ttf");
    let halbfett = laden("segoe_fett", "seguisb.ttf");

    // Normale Schrift: Segoe UI zuerst, die eingebauten Schriften als Ersatz (z. B. für Sonderzeichen)
    let mut standard = schriften.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if normal {
        standard.insert(0, "segoe".into());
    }
    let mut fett_liste = standard.clone();
    if halbfett {
        fett_liste.insert(0, "segoe_fett".into());
    }
    schriften.families.insert(FontFamily::Proportional, standard);
    schriften.families.insert(FontFamily::Name("fett".into()), fett_liste);
    ctx.set_fonts(schriften);
}

/// Stellt das ganze Aussehen von egui auf unseren Stil um.
pub fn stil_setzen(ctx: &egui::Context) {
    schriften_laden(ctx);
    let mut stil = (*ctx.global_style()).clone();
    let v = &mut stil.visuals;
    *v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = HINTERGRUND;
    v.window_fill = KARTE;
    v.extreme_bg_color = Color32::from_rgb(20, 21, 28);
    v.selection.bg_fill = AKZENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;

    let rund = CornerRadius::same(8);
    for (w, fuellung) in [
        (&mut v.widgets.inactive, Color32::from_rgb(40, 43, 57)),
        (&mut v.widgets.hovered, Color32::from_rgb(50, 54, 72)),
        (&mut v.widgets.active, AKZENT),
        (&mut v.widgets.open, Color32::from_rgb(50, 54, 72)),
    ] {
        w.bg_fill = fuellung;
        w.weak_bg_fill = fuellung;
        w.corner_radius = rund;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.5, TEXT);
    }
    v.widgets.noninteractive.corner_radius = rund;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, KARTE_RAND);

    stil.spacing.slider_width = 190.0;
    stil.spacing.item_spacing = Vec2::new(8.0, 8.0);
    stil.spacing.interact_size.y = 26.0;
    stil.spacing.button_padding = Vec2::new(14.0, 7.0);

    use egui::{FontFamily::Proportional, FontId, TextStyle};
    stil.text_styles = [
        (TextStyle::Heading, FontId::new(25.0, egui::FontFamily::Name("fett".into()))),
        (TextStyle::Body, FontId::new(14.0, Proportional)),
        (TextStyle::Button, FontId::new(14.0, Proportional)),
        (TextStyle::Small, FontId::new(12.0, Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace)),
    ]
    .into();

    ctx.all_styles_mut(|s| *s = stil.clone()); // für helles UND dunkles Windows-Design
}

// ── Animationen ─────────────────────────────────────────────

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
    ctx.animate_bool_with_time_and_easing(id, an, 0.18, easing::cubic_out)
}

/// Zwei Farben mischen (t = 0 → a, t = 1 → b)
pub fn mische(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Farbe mit anderer Deckkraft (0.0–1.0)
pub fn deckkraft(farbe: Color32, faktor: f32) -> Color32 {
    farbe.gamma_multiply(faktor.clamp(0.0, 1.0))
}

/// Config-Farbe [r, g, b, a] → egui-Farbe
pub fn farbe(f: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(f[0], f[1], f[2], f[3])
}

// ── Zeichen-Helfer ──────────────────────────────────────────

/// Farbverlauf von links oben nach rechts unten (für die Vorschau-"Tapete")
pub fn verlauf(painter: &egui::Painter, rect: Rect, oben_links: Color32, unten_rechts: Color32) {
    let mitte = mische(oben_links, unten_rechts, 0.5);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), oben_links);
    mesh.colored_vertex(rect.right_top(), mitte);
    mesh.colored_vertex(rect.right_bottom(), unten_rechts);
    mesh.colored_vertex(rect.left_bottom(), mitte);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Das Quiver-Logo: blaue Kachel mit drei weißen Punkten
pub fn logo(painter: &egui::Painter, rect: Rect) {
    // Das Logo wird in genau der Pixelgröße gemalt, in der es erscheint (immer scharf),
    // und dann als Bild gemerkt — gemalt wird es also nur einmal pro Größe.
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

// ── Eigene Bausteine ────────────────────────────────────────

/// Eine abgerundete Karte mit kleiner Überschrift
pub fn karte(ui: &mut egui::Ui, titel: &str, inhalt: impl FnOnce(&mut egui::Ui)) {
    ui.label(egui::RichText::new(titel.to_uppercase()).font(fett(11.5)).color(TEXT_LEISE).extra_letter_spacing(0.6));
    ui.add_space(2.0);
    egui::Frame::new()
        .fill(KARTE)
        .stroke(Stroke::new(1.0, KARTE_RAND))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            inhalt(ui);
        });
    ui.add_space(14.0);
}

/// Linke Seite einer Zeile: Name + kleine Erklärung darunter
fn beschriftung(ui: &mut egui::Ui, name: &str, hinweis: &str) {
    // Höchstens gut die Hälfte der Breite — rechts brauchen Regler/Knöpfe ihren Platz.
    // Längere Erklärungen brechen in die nächste Zeile um, statt unter den Knöpfen zu landen.
    let max = (ui.available_width() * 0.52).max(160.0);
    ui.vertical(|ui| {
        ui.set_max_width(max);
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add(egui::Label::new(egui::RichText::new(name).size(14.5)).wrap());
        ui.add(egui::Label::new(egui::RichText::new(hinweis).size(12.0).color(TEXT_LEISE)).wrap());
    });
}

/// Eine Zeile mit Schieberegler und Wert-Anzeige rechts
pub fn regler<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    name: &str,
    hinweis: &str,
    wert: &mut T,
    bereich: RangeInclusive<T>,
    anzeige: impl Fn(f64) -> String,
) {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        beschriftung(ui, name, hinweis);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Wert-Plakette ganz rechts
            let text = anzeige(wert.to_f64());
            let (rect, _) = ui.allocate_exact_size(Vec2::new(62.0, 26.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(7), Color32::from_rgb(36, 39, 52));
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), TEXT);
            ui.add_space(6.0);
            ui.add(egui::Slider::new(wert, bereich).show_value(false));
        });
    });
}

/// Eine Zeile mit Farbwähler + Hex-Code + Deckkraft
pub fn farb_zeile(ui: &mut egui::Ui, name: &str, hinweis: &str, wert: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        beschriftung(ui, name, hinweis);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().interact_size = Vec2::new(46.0, 28.0);
            // Mit einer Kopie arbeiten: der Farbwähler rundet sonst schon beim Anzeigen minimal
            let mut kopie = *wert;
            if ui.color_edit_button_srgba_unmultiplied(&mut kopie).changed() {
                *wert = kopie;
            }
            let text = format!("#{:02X}{:02X}{:02X}  ·  {:.0} %", wert[0], wert[1], wert[2], wert[3] as f32 / 2.55);
            ui.label(egui::RichText::new(text).monospace().color(TEXT_LEISE));
        });
    });
}

/// Eine Zeile mit beliebigem Inhalt rechts
pub fn zeile(ui: &mut egui::Ui, name: &str, hinweis: &str, rechts: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        beschriftung(ui, name, hinweis);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), rechts);
    });
}

/// Eine Zeile mit Texteingabe
pub fn text_zeile(ui: &mut egui::Ui, name: &str, hinweis: &str, text: &mut String) {
    zeile(ui, name, hinweis, |ui| {
        egui::Frame::new()
            .fill(Color32::from_rgb(20, 21, 28))
            .stroke(Stroke::new(1.0, KARTE_RAND))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.add(egui::TextEdit::singleline(text).frame(egui::Frame::NONE).desired_width(180.0).char_limit(24));
            });
    });
}

/// Mehrere Knöpfe nebeneinander, einer ist gewählt — die Markierung gleitet zum gewählten.
/// `gesperrt[i] == true` → Knopf i kann nicht gewählt werden. Gibt den neu gewählten zurück.
pub fn segmente(ui: &mut egui::Ui, id: egui::Id, namen: &[String], aktuell: usize, gesperrt: &[bool]) -> Option<usize> {
    let schrift = egui::FontId::proportional(13.5);
    let breiten: Vec<f32> =
        namen.iter().map(|n| ui.painter().layout_no_wrap(n.clone(), schrift.clone(), TEXT).size().x + 26.0).collect();
    let gesamt = Vec2::new(breiten.iter().sum::<f32>() + 8.0, 34.0);
    let (rahmen, _) = ui.allocate_exact_size(gesamt, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rahmen, CornerRadius::same(10), Color32::from_rgb(20, 21, 28));
    p.rect_stroke(rahmen, CornerRadius::same(10), Stroke::new(1.0, KARTE_RAND), StrokeKind::Inside);

    // Position jedes Knopfs
    let mut x = rahmen.left() + 4.0;
    let knoepfe: Vec<Rect> = breiten
        .iter()
        .map(|b| {
            let r = Rect::from_min_size(Pos2::new(x, rahmen.top() + 4.0), Vec2::new(*b, rahmen.height() - 8.0));
            x += b;
            r
        })
        .collect();

    // Gleitende Markierung. Animiert wird die NUMMER des Knopfs (nicht die Pixel-Position) —
    // so bleibt sie auch beim Vergrößern/Verkleinern des Fensters genau auf ihrem Knopf.
    let n = knoepfe.len().max(1);
    let stelle =
        ui.ctx().animate_value_with_time(id.with("stelle"), aktuell.min(n - 1) as f32, 0.2).clamp(0.0, (n - 1) as f32);
    let (unten, oben) = (stelle.floor() as usize, stelle.ceil() as usize);
    let anteil = stelle - stelle.floor();
    let (a, b) = (knoepfe.get(unten).copied().unwrap_or(rahmen), knoepfe.get(oben).copied().unwrap_or(rahmen));
    let links = egui::lerp(a.left()..=b.left(), anteil);
    let breite = egui::lerp(a.width()..=b.width(), anteil);
    let markierung = Rect::from_min_size(Pos2::new(links, a.top()), Vec2::new(breite, a.height()));
    p.rect_filled(markierung, CornerRadius::same(7), AKZENT);

    let mut gewaehlt = None;
    for (i, (rect, name)) in knoepfe.iter().zip(namen).enumerate() {
        let gesperrt = gesperrt.get(i).copied().unwrap_or(false);
        let a = ui.interact(*rect, id.with(i), if gesperrt { Sense::hover() } else { Sense::click() });
        let t = hover_anim(ui.ctx(), a.id, a.hovered() && !gesperrt && i != aktuell);
        let farbe = if i == aktuell {
            Color32::WHITE
        } else if gesperrt {
            deckkraft(TEXT_LEISE, 0.35)
        } else {
            mische(TEXT_LEISE, TEXT, t)
        };
        p.text(rect.center(), egui::Align2::CENTER_CENTER, name, schrift.clone(), farbe);
        if gesperrt {
            a.on_hover_text("Hier sitzt schon ein anderes Dock");
        } else if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && i != aktuell {
            gewaehlt = Some(i);
        }
    }
    gewaehlt
}

/// Ein-/Aus-Schalter mit gleitendem Knopf
pub fn schalter(ui: &mut egui::Ui, name: &str, hinweis: &str, wert: &mut bool) {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        beschriftung(ui, name, hinweis);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            kippschalter(ui, wert);
        });
    });
}

/// Nur der Schalter selbst (ohne Beschriftung) — z. B. oben im Seitenkopf
pub fn kippschalter(ui: &mut egui::Ui, wert: &mut bool) -> egui::Response {
    let (rect, mut antwort) = ui.allocate_exact_size(Vec2::new(46.0, 26.0), Sense::click());
    if antwort.clicked() {
        *wert = !*wert;
        antwort.mark_changed();
    }
    let an = ui.ctx().animate_bool_with_time_and_easing(antwort.id, *wert, 0.22, easing::cubic_out);
    let hover = hover_anim(ui.ctx(), antwort.id.with("h"), antwort.hovered());
    let aus_farbe = mische(Color32::from_rgb(40, 43, 57), Color32::from_rgb(52, 56, 74), hover);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(13), mische(aus_farbe, AKZENT, an));
    let x = egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, an);
    let knopf = 9.0 + 1.0 * hover;
    p.circle_filled(Pos2::new(x, rect.center().y), knopf, Color32::WHITE);
    antwort.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Reiter-Leiste über die ganze Breite (gleich breite Felder, gleitende Markierung).
/// Gibt den neu gewählten Reiter zurück.
pub fn reiter(ui: &mut egui::Ui, id: egui::Id, namen: &[&str], aktuell: usize) -> Option<usize> {
    let breite = ui.available_width();
    let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, 40.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rahmen, CornerRadius::same(12), Color32::from_rgb(20, 21, 28));
    p.rect_stroke(rahmen, CornerRadius::same(12), Stroke::new(1.0, KARTE_RAND), StrokeKind::Inside);

    let feld_b = (rahmen.width() - 8.0) / namen.len().max(1) as f32;
    let feld = |i: usize| {
        Rect::from_min_size(
            Pos2::new(rahmen.left() + 4.0 + i as f32 * feld_b, rahmen.top() + 4.0),
            Vec2::new(feld_b, rahmen.height() - 8.0),
        )
    };
    // Animiert wird die Nummer des Reiters, nicht die Pixel-Position → beim Ziehen am
    // Fensterrand bleibt die Markierung genau auf ihrem Reiter
    let stelle = ui.ctx().animate_value_with_time(id.with("stelle"), aktuell as f32, 0.22);
    let x = rahmen.left() + 4.0 + stelle * feld_b;
    let markierung = Rect::from_min_size(Pos2::new(x, rahmen.top() + 4.0), feld(0).size());
    p.rect_filled(markierung, CornerRadius::same(9), deckkraft(AKZENT, 0.22));
    p.rect_stroke(markierung, CornerRadius::same(9), Stroke::new(1.0, deckkraft(AKZENT, 0.55)), StrokeKind::Inside);

    let mut gewaehlt = None;
    for (i, name) in namen.iter().enumerate() {
        let rect = feld(i);
        let a = ui.interact(rect, id.with(i), Sense::click());
        let t = hover_anim(ui.ctx(), a.id, a.hovered() && i != aktuell);
        let farbe = if i == aktuell { Color32::WHITE } else { mische(TEXT_LEISE, TEXT, t) };
        p.text(rect.center(), egui::Align2::CENTER_CENTER, *name, egui::FontId::proportional(14.0), farbe);
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && i != aktuell {
            gewaehlt = Some(i);
        }
    }
    gewaehlt
}

/// Dünne Trennlinie zwischen Zeilen
pub fn trenner(ui: &mut egui::Ui) {
    let breite = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(breite, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(34, 37, 49));
}

/// Ein Knopf mit Akzent-Hover (z. B. "Zurücksetzen")
pub fn knopf(ui: &mut egui::Ui, text: &str, farbe: Color32) -> egui::Response {
    let galerie = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(14.0), TEXT);
    let groesse = galerie.size() + Vec2::new(28.0, 16.0);
    let (rect, antwort) = ui.allocate_exact_size(groesse, Sense::click());
    let t = hover_anim(ui.ctx(), antwort.id, antwort.hovered());
    let druck = if antwort.is_pointer_button_down_on() { 0.97 } else { 1.0 };
    let rect = Rect::from_center_size(rect.center(), rect.size() * druck);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(9),
        mische(Color32::from_rgb(36, 39, 52), deckkraft(farbe, 0.9), t),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, deckkraft(farbe, 0.3 + 0.7 * t)),
        StrokeKind::Inside,
    );
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(14.0), TEXT);
    antwort.on_hover_cursor(egui::CursorIcon::PointingHand)
}
