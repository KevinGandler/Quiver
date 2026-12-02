// einstellungen/thema.rs — das Aussehen des Einstellungsfensters an EINER Stelle:
// Farben, Abstände, Rundungen, Schriftgrößen und Fenster-Maße.
//
// Alle anderen Dateien nehmen ihre Werte von hier — keine "Zauberzahlen" verstreut im Code.
// Willst du z. B. eine andere Akzentfarbe, reicht es, sie hier zu ändern.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ── Farben (dunkel) ─────────────────────────────────────────
pub const FENSTER: Color32 = Color32::from_rgb(14, 15, 19); // Fensterhintergrund
pub const LEISTE: Color32 = Color32::from_rgb(18, 19, 24); // Navigation links
pub const FLAECHE: Color32 = Color32::from_rgb(23, 24, 30); // Gruppen (Kästen mit Einstellungen)
pub const FLAECHE_HOVER: Color32 = Color32::from_rgb(31, 32, 40); // Navigationseintrag unter der Maus
pub const FLAECHE_AKTIV: Color32 = Color32::from_rgb(36, 38, 48); // gewählter Navigationseintrag
pub const FELD: Color32 = Color32::from_rgb(12, 13, 16); // Eingabefelder, Segment-Hintergrund
pub const LINIE: Color32 = Color32::from_rgb(37, 39, 48); // Rahmen um Gruppen
pub const LINIE_FEIN: Color32 = Color32::from_rgb(31, 33, 41); // Trennlinien zwischen Zeilen
pub const STEUER: Color32 = Color32::from_rgb(44, 46, 57); // Schalter aus, Regler-Schiene, Knöpfe
pub const STEUER_HOVER: Color32 = Color32::from_rgb(56, 59, 72);
pub const TEXT: Color32 = Color32::from_rgb(236, 237, 241); // Haupttext
pub const TEXT_2: Color32 = Color32::from_rgb(150, 154, 168); // Erklärungen
pub const TEXT_3: Color32 = Color32::from_rgb(100, 104, 118); // ganz leise (Überschriften, Version)
pub const AKZENT: Color32 = Color32::from_rgb(94, 129, 255);
pub const GRUEN: Color32 = Color32::from_rgb(70, 196, 132);
pub const GELB: Color32 = Color32::from_rgb(240, 182, 84);
pub const ROT: Color32 = Color32::from_rgb(236, 92, 92);

// ── Abstände (immer Vielfache von 4) ────────────────────────
pub const A1: f32 = 4.0;
pub const A2: f32 = 8.0;
pub const A3: f32 = 12.0;
pub const A4: f32 = 16.0;
pub const A5: f32 = 24.0;
pub const A6: f32 = 32.0;

// ── Rundungen ───────────────────────────────────────────────
pub const R_KLEIN: u8 = 6;
pub const R_MITTEL: u8 = 8;
pub const R_GROSS: u8 = 12;
pub const R_FENSTER: u8 = 12;

// ── Schriftgrößen ───────────────────────────────────────────
pub const S_TITEL: f32 = 22.0; // Seitentitel
pub const S_ABSCHNITT: f32 = 13.0; // Überschrift über einer Gruppe
pub const S_ZEILE: f32 = 14.0; // Name einer Einstellung
pub const S_HINWEIS: f32 = 12.5; // Erklärung darunter
pub const S_KLEIN: f32 = 11.5; // Version, Plaketten
pub const S_NAV: f32 = 13.5; // Einträge in der Navigation

// ── Fenster & Aufteilung ────────────────────────────────────
pub const FENSTER_START: [f32; 2] = [980.0, 720.0];
pub const FENSTER_MIN: [f32; 2] = [640.0, 520.0];
pub const TITELLEISTE: f32 = 44.0; // Höhe der Zone oben (Fenster ziehen, Knöpfe)
pub const LEISTE_BREIT: f32 = 232.0; // Navigation mit Text
pub const LEISTE_SCHMAL: f32 = 60.0; // Navigation nur mit Symbolen
pub const UMBRUCH_LEISTE: f32 = 900.0; // schmaler als das → Navigation klappt zu Symbolen ein
pub const INHALT_MAX: f32 = 760.0; // breiter wird der Inhalt nie (bleibt gut lesbar)
pub const ZEILE_HOEHE: f32 = 52.0; // Mindesthöhe einer Einstellungszeile
pub const NAV_HOEHE: f32 = 34.0; // Höhe eines Navigationseintrags
pub const KNOPF_HOEHE: f32 = 30.0;

/// Halbfette Schrift (Segoe UI Semibold, sonst die eingebaute)
pub fn fett(groesse: f32) -> egui::FontId {
    egui::FontId::new(groesse, egui::FontFamily::Name("fett".into()))
}

/// Normale Schrift
pub fn normal(groesse: f32) -> egui::FontId {
    egui::FontId::proportional(groesse)
}

// ── Farb-Helfer ─────────────────────────────────────────────

/// Zwei Farben mischen (t = 0 → a, t = 1 → b)
pub fn mische(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Farbe mit anderer Deckkraft (0.0–1.0)
pub fn deckkraft(farbe: Color32, faktor: f32) -> Color32 {
    farbe.gamma_multiply(faktor.clamp(0.0, 1.0))
}

/// Config-Farbe [r, g, b, a] → egui-Farbe
pub fn aus_config(f: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(f[0], f[1], f[2], f[3])
}

// ── Schriften + egui-Grundstil ──────────────────────────────

/// Lädt die Windows-Systemschrift "Segoe UI" (normal + halbfett) direkt aus C:\Windows\Fonts.
/// Nichts wird mitgeliefert → keine Lizenzfragen, und das Fenster sieht aus wie Windows selbst.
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
    // Chinesisch/Japanisch: Segoe UI hat diese Zeichen nicht. Die Windows-Schriften dafür sind
    // groß (10–20 MB), darum nur, wenn sie gebraucht werden (Sprache oder Sprachauswahl offen).
    // Die Schrift der eingestellten Sprache kommt zuerst (manche Zeichen sehen in CN/JP anders aus).
    let mut asien: Vec<&str> = Vec::new();
    if ASIEN.load(Ordering::Relaxed) {
        let ja_zuerst = crate::sprache::aktiv().code == "ja";
        let reihe = if ja_zuerst {
            [("ja", "YuGothM.ttc"), ("zh", "msyh.ttc")]
        } else {
            [("zh", "msyh.ttc"), ("ja", "YuGothM.ttc")]
        };
        for (name, datei) in reihe {
            if laden(name, datei) || (name == "ja" && laden(name, "meiryo.ttc")) {
                asien.push(name);
            }
        }
    }

    // Normale Schrift: Segoe UI zuerst, die eingebauten Schriften als Ersatz (z. B. für Sonderzeichen)
    let mut standard = schriften.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if normal {
        standard.insert(0, "segoe".into());
    }
    let mut fett_liste = standard.clone();
    if halbfett {
        fett_liste.insert(0, "segoe_fett".into());
    }
    for name in asien {
        standard.push(name.into());
        fett_liste.push(name.into());
    }
    schriften.families.insert(FontFamily::Proportional, standard);
    schriften.families.insert(FontFamily::Name("fett".into()), fett_liste);
    ctx.set_fonts(schriften);
}

/// Chinesische/japanische Schrift dazuladen (einmal) — für die Sprachauswahl und für zh/ja
pub fn asien_schriften(ctx: &egui::Context) {
    if !ASIEN.swap(true, Ordering::Relaxed) {
        schriften_laden(ctx);
    }
}

static ASIEN: AtomicBool = AtomicBool::new(false);

/// Stellt das ganze Aussehen von egui auf unseren Stil um (einmal beim Start).
pub fn stil_setzen(ctx: &egui::Context) {
    if matches!(crate::sprache::aktiv().code, "zh" | "ja") {
        ASIEN.store(true, Ordering::Relaxed);
    }
    schriften_laden(ctx);
    let mut stil = (*ctx.global_style()).clone();
    let v = &mut stil.visuals;
    *v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = FENSTER;
    v.window_fill = FLAECHE; // z. B. der Farbwähler
    v.window_stroke = Stroke::new(1.0, LINIE);
    v.window_corner_radius = CornerRadius::same(R_GROSS);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = FELD; // Texteingabe
    v.faint_bg_color = FLAECHE;
    v.selection.bg_fill = deckkraft(AKZENT, 0.45);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.text_cursor.stroke = Stroke::new(1.5, AKZENT);
    v.hyperlink_color = AKZENT;
    v.slider_trailing_fill = true;

    let rund = CornerRadius::same(R_MITTEL);
    for (w, fuellung) in [
        (&mut v.widgets.inactive, STEUER),
        (&mut v.widgets.hovered, STEUER_HOVER),
        (&mut v.widgets.active, AKZENT),
        (&mut v.widgets.open, STEUER_HOVER),
    ] {
        w.bg_fill = fuellung;
        w.weak_bg_fill = fuellung;
        w.corner_radius = rund;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.5, TEXT);
    }
    v.widgets.noninteractive.corner_radius = rund;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINIE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_2);

    let s = &mut stil.spacing;
    s.item_spacing = Vec2::new(A2, A2);
    s.interact_size.y = KNOPF_HOEHE;
    s.button_padding = Vec2::new(A3, A1 + 2.0);
    s.slider_width = 200.0;
    s.scroll = egui::style::ScrollStyle::thin();
    s.scroll.bar_width = 6.0;
    s.scroll.floating = true;

    use egui::{FontFamily::Proportional, FontId, TextStyle};
    stil.text_styles = [
        (TextStyle::Heading, fett(S_TITEL)),
        (TextStyle::Body, FontId::new(S_ZEILE, Proportional)),
        (TextStyle::Button, FontId::new(S_ZEILE, Proportional)),
        (TextStyle::Small, FontId::new(S_KLEIN, Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace)),
    ]
    .into();
    stil.animation_time = 0.18;

    ctx.all_styles_mut(|s| *s = stil.clone()); // für helles UND dunkles Windows-Design
}
