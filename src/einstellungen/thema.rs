// einstellungen/thema.rs — das Aussehen des Einstellungsfensters an EINER Stelle:
// Farben, Abstände, Rundungen, Schriftgrößen und Fenster-Maße.
//
// Alle anderen Dateien nehmen ihre Werte von hier — keine "Zauberzahlen" verstreut im Code.
// Ein neues Design? Einfach eine Zeile in VORLAGEN dazu.

use crate::config::{Design, Farbsatz};
use eframe::egui::{self, epaint::RectShape, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ── Farben ──────────────────────────────────────────────────
//
// Die Farben hängen vom gewählten Design ab (Seite "Design"), darum sind es Funktionen:
// t::text(), t::akzent() … liefern immer die gerade gültige Farbe.

macro_rules! farben {
    ($($(#[$doku:meta])* $name:ident),* $(,)?) => {
        /// Alle Farben eines Designs
        #[derive(Clone, Copy, PartialEq, Hash, Debug)]
        pub struct Farben { $($(#[$doku])* pub $name: Color32),* }

        impl Farben {
            /// Zwischen zwei Designs überblenden (0 = a, 1 = b)
            fn mischen(a: &Farben, b: &Farben, t: f32) -> Farben {
                Farben { $($name: mische(a.$name, b.$name, t)),* }
            }
        }
        $($(#[$doku])* #[allow(dead_code)] pub fn $name() -> Color32 { AKTIV.get().$name })*
    };
}

farben! {
    /// Fensterhintergrund
    fenster,
    /// Navigation links
    leiste,
    /// Gruppen (Kästen mit Einstellungen)
    flaeche,
    /// Navigationseintrag unter der Maus
    flaeche_hover,
    /// gewählter Navigationseintrag
    flaeche_aktiv,
    /// Eingabefelder, Segment-Hintergrund
    feld,
    /// Rahmen um Gruppen
    linie,
    /// Trennlinien zwischen Zeilen
    linie_fein,
    /// Schalter aus, Regler-Schiene, Knöpfe
    steuer,
    steuer_hover,
    /// Haupttext
    text,
    /// Erklärungen
    text_2,
    /// ganz leise (Überschriften, Version)
    text_3,
    /// Akzent für Schrift und Linien (immer gut lesbar). Flächen malt `verlauf`.
    akzent,
    verlauf_a,
    verlauf_b,
    /// Schrift auf dem Akzent-Verlauf
    auf_akzent,
    gruen,
    gelb,
    rot,
    /// Leuchten im Fensterhintergrund oben links / unten rechts (durchsichtig = aus)
    glanz_a,
    glanz_b,
}

const fn rgb(f: [u8; 3]) -> Color32 {
    Color32::from_rgb(f[0], f[1], f[2])
}

/// Das Standard-Design "Quiver" — von Hand abgestimmt, ohne Verlauf und Leuchten
const QUIVER: Farben = Farben {
    fenster: Color32::from_rgb(14, 15, 19),
    leiste: Color32::from_rgb(18, 19, 24),
    flaeche: Color32::from_rgb(23, 24, 30),
    flaeche_hover: Color32::from_rgb(31, 32, 40),
    flaeche_aktiv: Color32::from_rgb(36, 38, 48),
    feld: Color32::from_rgb(12, 13, 16),
    linie: Color32::from_rgb(37, 39, 48),
    linie_fein: Color32::from_rgb(31, 33, 41),
    steuer: Color32::from_rgb(44, 46, 57),
    steuer_hover: Color32::from_rgb(56, 59, 72),
    text: Color32::from_rgb(236, 237, 241),
    text_2: Color32::from_rgb(162, 166, 180),
    text_3: Color32::from_rgb(124, 128, 143),
    akzent: Color32::from_rgb(94, 129, 255),
    verlauf_a: Color32::from_rgb(94, 129, 255),
    verlauf_b: Color32::from_rgb(94, 129, 255),
    auf_akzent: Color32::WHITE,
    gruen: Color32::from_rgb(70, 196, 132),
    gelb: Color32::from_rgb(240, 182, 84),
    rot: Color32::from_rgb(236, 92, 92),
    glanz_a: Color32::TRANSPARENT,
    glanz_b: Color32::TRANSPARENT,
};

thread_local! {
    static AKTIV: Cell<Farben> = const { Cell::new(QUIVER) };
    /// Laufender Design-Wechsel: von, nach, Beginn
    static WECHSEL: Cell<(Farben, Farben, f64)> = const { Cell::new((QUIVER, QUIVER, 0.0)) };
    static TEXTUREN: RefCell<HashMap<egui::Id, egui::TextureHandle>> = RefCell::new(HashMap::new());
}

// ── Designs ─────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum Gruppe {
    Dunkel,
    Schwarz,
    Hell,
}

/// Eine Vorlage. Die Namen sind Eigennamen und werden nicht übersetzt.
pub struct Vorlage {
    pub name: &'static str,
    pub gruppe: Gruppe,
    pub farben: Farbsatz,
}

const fn v(name: &'static str, gruppe: Gruppe, grund: [u32; 3], akzent: u32, akzent_2: u32) -> Vorlage {
    const fn f(hex: u32) -> [u8; 3] {
        [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
    }
    let farben = Farbsatz {
        hintergrund: f(grund[0]),
        flaeche: f(grund[1]),
        text: f(grund[2]),
        akzent: f(akzent),
        akzent_2: f(akzent_2),
    };
    Vorlage { name, gruppe, farben }
}

/// Alle Vorlagen: [Hintergrund, Flächen, Text], Verlauf von → bis. Die erste ist der Standard.
pub const VORLAGEN: &[Vorlage] = &[
    v("Quiver", Gruppe::Dunkel, [0x0E0F13, 0x17181E, 0xECEDF1], 0x5E81FF, 0x5E81FF),
    v("Aurora", Gruppe::Dunkel, [0x0A1017, 0x111A24, 0xE6EEF5], 0x2DD4BF, 0x8B5CF6),
    v("Sunset", Gruppe::Dunkel, [0x140E12, 0x1F161B, 0xF5EAEC], 0xFB923C, 0xEC4899),
    v("Synthwave", Gruppe::Dunkel, [0x0F0B1A, 0x181228, 0xEDE9F7], 0xF472B6, 0x22D3EE),
    v("Ocean", Gruppe::Dunkel, [0x0A111C, 0x111B2A, 0xE4ECF6], 0x22D3EE, 0x3B82F6),
    v("Violet", Gruppe::Dunkel, [0x110F1A, 0x1A1726, 0xECE8F5], 0x818CF8, 0xC084FC),
    v("Sakura", Gruppe::Dunkel, [0x160F14, 0x21171E, 0xF4E8EF], 0xF9A8D4, 0xA78BFA),
    v("Ruby", Gruppe::Dunkel, [0x160E10, 0x211618, 0xF4E9EA], 0xF43F5E, 0xFB923C),
    v("Gold", Gruppe::Dunkel, [0x14120C, 0x1E1B13, 0xF2EEE2], 0xFDE047, 0xF59E0B),
    v("Emerald", Gruppe::Dunkel, [0x0B1411, 0x13201B, 0xE4F0EA], 0xA3E635, 0x10B981),
    v("Ice", Gruppe::Dunkel, [0x0F1419, 0x182028, 0xE8F1F7], 0xBAE6FD, 0x60A5FA),
    v("Graphite", Gruppe::Dunkel, [0x121212, 0x1C1C1E, 0xEDEDED], 0xE4E4E7, 0x8E8E96),
    v("Neon", Gruppe::Schwarz, [0x000000, 0x0D0D0D, 0xEDEDED], 0x22D3EE, 0xA855F7),
    v("Lava", Gruppe::Schwarz, [0x000000, 0x0D0D0D, 0xEDEDED], 0xF87171, 0xF59E0B),
    v("Galaxy", Gruppe::Schwarz, [0x000000, 0x0D0D0D, 0xEDEDED], 0x8B5CF6, 0xEC4899),
    v("Matrix", Gruppe::Schwarz, [0x000000, 0x0D0D0D, 0xEDEDED], 0x4ADE80, 0x14B8A6),
    v("Daylight", Gruppe::Hell, [0xEEF2F9, 0xFFFFFF, 0x1B2430], 0x2563EB, 0x7C3AED),
    v("Blossom", Gruppe::Hell, [0xFAF1F5, 0xFFFFFF, 0x33202A], 0xDB2777, 0xEA580C),
    v("Mint", Gruppe::Hell, [0xEEF6F3, 0xFFFFFF, 0x17251F], 0x047857, 0x0E7490),
    v("Sand", Gruppe::Hell, [0xF4EFE6, 0xFFFCF6, 0x2B2620], 0xC2410C, 0xA16207),
];

/// Die gewählte Vorlage (auch wenn gerade eigene Farben an sind)
pub fn vorlage(d: &Design) -> &'static Vorlage {
    VORLAGEN.iter().find(|v| v.name == d.vorlage).unwrap_or(&VORLAGEN[0])
}

/// Alle Farben einer Vorlage
pub fn farben_von(v: &Vorlage) -> Farben {
    if v.name == VORLAGEN[0].name {
        QUIVER
    } else {
        ableiten(&v.farben)
    }
}

fn farben_fuer(d: &Design) -> Farben {
    match &d.eigenes {
        Some(e) if d.eigenes_an => ableiten(e),
        _ => farben_von(vorlage(d)),
    }
}

/// Aus 5 Grundfarben alle anderen berechnen. Lesbarkeit geht vor: Schrift wird notfalls
/// heller/dunkler gemacht, bis der Kontrast reicht (4,5 : 1, Erklärungen etwas mehr).
fn ableiten(s: &Farbsatz) -> Farben {
    let (fenster, flaeche) = (rgb(s.hintergrund), rgb(s.flaeche));
    let (verlauf_a, verlauf_b) = (rgb(s.akzent), rgb(s.akzent_2));
    let hell = helligkeit(flaeche) > 0.18;
    let text = lesbar(lesbar(rgb(s.text), flaeche, 4.5), fenster, 4.5);
    let stufe = |dunkel: f32, in_hell: f32| mische(flaeche, text, if hell { in_hell } else { dunkel });
    // Schrift auf dem Verlauf: weiß, wenn das an beiden Enden lesbar ist — sonst das Bessere von
    // weiß und fast schwarz
    let dunkle_schrift = mische(verlauf_a, Color32::BLACK, 0.88);
    let schlechtestes = |f| kontrast(f, verlauf_a).min(kontrast(f, verlauf_b));
    let weiss = schlechtestes(Color32::WHITE);
    let auf_akzent =
        if weiss >= 3.0 || weiss >= schlechtestes(dunkle_schrift) { Color32::WHITE } else { dunkle_schrift };
    // Auf reinem Schwarz leuchtet es dezenter
    let (ga, gb) = match (hell, helligkeit(fenster) < 0.002) {
        (true, _) => (0.20, 0.15),
        (_, true) => (0.17, 0.12),
        _ => (0.23, 0.18),
    };
    let signal = |f| lesbar(f, flaeche, 4.5);
    Farben {
        fenster,
        leiste: mische(fenster, flaeche, 0.45),
        flaeche,
        flaeche_hover: stufe(0.05, 0.05),
        flaeche_aktiv: mische(flaeche, verlauf_a, 0.2),
        feld: if hell { stufe(0.0, 0.05) } else { mische(fenster, Color32::BLACK, 0.2) },
        linie: stufe(0.10, 0.15),
        linie_fein: stufe(0.06, 0.09),
        steuer: stufe(0.12, 0.13),
        steuer_hover: stufe(0.18, 0.21),
        text,
        text_2: lesbar(mische(text, flaeche, 0.33), flaeche, 5.5),
        text_3: lesbar(lesbar(mische(text, flaeche, 0.6), flaeche, 4.5), fenster, 4.5),
        akzent: lesbar(verlauf_a, flaeche, 4.5),
        verlauf_a,
        verlauf_b,
        auf_akzent,
        gruen: signal(QUIVER.gruen),
        gelb: signal(QUIVER.gelb),
        rot: signal(QUIVER.rot),
        glanz_a: deckkraft(verlauf_a, ga),
        glanz_b: deckkraft(verlauf_b, gb),
    }
}

/// Design übernehmen (jedes Bild aufrufen). Ein Vorlagen-Wechsel blendet kurz über,
/// eigene Farben gelten sofort (sonst hinkt das Fenster dem Farbwähler hinterher).
pub fn design_anwenden(ctx: &egui::Context, d: &Design) {
    let ziel = farben_fuer(d);
    let ist = AKTIV.get();
    if ist == ziel {
        return;
    }
    let jetzt = ctx.input(|i| i.time);
    let (mut von, nach, mut beginn) = WECHSEL.get();
    if nach != ziel {
        (von, beginn) = (ist, jetzt);
        WECHSEL.set((von, ziel, beginn));
    }
    let t = if d.eigenes_an { 1.0 } else { ((jetzt - beginn) / 0.3) as f32 };
    AKTIV.set(if t >= 1.0 { ziel } else { Farben::mischen(&von, &ziel, egui::emath::easing::cubic_out(t)) });
    stil_farben(ctx);
    ctx.request_repaint();
}

/// Helles Design?
pub fn hell() -> bool {
    helligkeit(flaeche()) > 0.18
}

/// Fläche einer Gruppe — lässt das Leuchten im Hintergrund leicht durch
pub fn karte() -> Color32 {
    mit_glanz(flaeche(), if hell() { 0.9 } else { 0.82 })
}

/// Knopf eines eingeschalteten Schalters: weiß wie beim Regler — außer auf sehr hellen
/// Verläufen (Gold, Ice …), da wäre er kaum zu sehen
pub fn schalter_knopf(f: &Farben) -> Color32 {
    let weiss = kontrast(Color32::WHITE, f.verlauf_a).min(kontrast(Color32::WHITE, f.verlauf_b));
    if weiss >= 2.5 {
        Color32::WHITE
    } else {
        f.auf_akzent
    }
}

/// Navigation links — lässt das Leuchten stärker durch
pub fn leiste_fuellung() -> Color32 {
    mit_glanz(leiste(), 0.45)
}

fn mit_glanz(farbe: Color32, deck: f32) -> Color32 {
    if glanz_a() == Color32::TRANSPARENT {
        farbe
    } else {
        deckkraft(farbe, deck)
    }
}

/// Fläche im Akzent-Verlauf des aktuellen Designs
pub fn verlauf(p: &egui::Painter, rect: Rect, rund: impl Into<CornerRadius>, deck: f32) {
    verlauf_mit(p, rect, rund, verlauf_a(), verlauf_b(), deck);
}

/// Fläche mit Farbverlauf von links oben nach rechts unten
pub fn verlauf_mit(
    p: &egui::Painter,
    rect: Rect,
    rund: impl Into<CornerRadius>,
    von: Color32,
    bis: Color32,
    deck: f32,
) {
    if deck <= 0.0 {
        return;
    }
    let rund = rund.into();
    if von == bis {
        p.rect_filled(rect, rund, deckkraft(von, deck));
        return;
    }
    // Sehr dünne Flächen malt egui als Linie, dabei ginge die Textur verloren → selbst malen
    if rect.height() < 6.0 {
        let mut m = egui::Mesh::default();
        for (x, farbe) in [(rect.left(), von), (rect.right(), bis)] {
            m.colored_vertex(Pos2::new(x, rect.top()), deckkraft(farbe, deck));
            m.colored_vertex(Pos2::new(x, rect.bottom()), deckkraft(farbe, deck));
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(m);
        return;
    }
    let mitte = mische(von, bis, 0.5);
    ecken_verlauf(p, rect, rund, [von, mitte, mitte, bis], deck);
}

/// Fläche, die weich zwischen 4 Eckfarben verläuft (links oben, rechts oben, links unten, rechts unten)
pub fn ecken_verlauf(p: &egui::Painter, rect: Rect, rund: impl Into<CornerRadius>, ecken: [Color32; 4], deck: f32) {
    // 2 × 2 Pixel reichen: Die Grafikkarte mischt dazwischen. Von Pixelmitte zu Pixelmitte → 0,25–0,75
    let tex = textur(p.ctx(), egui::Id::unique(("ecken", ecken)), [2, 2], || ecken.to_vec());
    let uv = Rect::from_min_max(Pos2::new(0.25, 0.25), Pos2::new(0.75, 0.75));
    p.add(RectShape::filled(rect, rund, Color32::WHITE.gamma_multiply(deck)).with_texture(tex, uv));
}

/// Regenbogen-Leiste für den Farbton (0–360°)
pub fn farbton_leiste(p: &egui::Painter, rect: Rect, rund: impl Into<CornerRadius>) {
    let farben = [0xFF0000, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF, 0xFF0000]
        .map(|h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8));
    let tex = textur(p.ctx(), egui::Id::unique("farbton"), [7, 1], || farben.to_vec());
    let uv = Rect::from_min_max(Pos2::new(0.5 / 7.0, 0.5), Pos2::new(6.5 / 7.0, 0.5));
    p.add(RectShape::filled(rect, rund, Color32::WHITE).with_texture(tex, uv));
}

/// Fensterhintergrund mit dem Leuchten in zwei Ecken
pub fn hintergrund(p: &egui::Painter, rect: Rect, rund: impl Into<CornerRadius>, f: &Farben) {
    let rund = rund.into();
    if f.glanz_a == Color32::TRANSPARENT {
        p.rect_filled(rect, rund, f.fenster);
        return;
    }
    p.rect_filled(rect, rund, f.fenster);
    // Der Schein ist ein weißer Verlauf über den vollen Bereich 0–255 und wird erst von der
    // Grafikkarte eingefärbt → keine sichtbaren Stufen, und ein Bild reicht für alle Designs
    const N: usize = 64;
    let schein = |name: &str, mitte: [f32; 2], weite: [f32; 2], farbe: Color32| {
        let tex = textur(p.ctx(), egui::Id::unique(("schein", name)), [N, N], || {
            (0..N * N)
                .map(|i| {
                    let (x, y) = ((i % N) as f32 / (N - 1) as f32, (i / N) as f32 / (N - 1) as f32);
                    let weg = ((x - mitte[0]) / weite[0]).hypot((y - mitte[1]) / weite[1]);
                    let s = (255.0 * (1.0 - weg).clamp(0.0, 1.0).powf(1.4)).round() as u8;
                    Color32::from_rgba_premultiplied(s, s, s, s)
                })
                .collect()
        });
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        p.add(RectShape::filled(rect, rund, farbe).with_texture(tex, uv));
    };
    schein("a", [0.0, 0.0], [0.62, 0.75], f.glanz_a);
    schein("b", [1.0, 1.0], [0.65, 0.8], f.glanz_b);
}

/// Die gerade gültigen Farben
pub fn aktuell() -> Farben {
    AKTIV.get()
}

/// Kleine Textur: einmal gerechnet, dann gemerkt
fn textur(
    ctx: &egui::Context,
    id: egui::Id,
    groesse: [usize; 2],
    pixel: impl FnOnce() -> Vec<Color32>,
) -> egui::TextureId {
    TEXTUREN.with_borrow_mut(|alle| {
        // Beim Farbwählen und Überblenden kommen laufend neue dazu → ab und zu leeren
        if alle.len() > 200 && !alle.contains_key(&id) {
            alle.clear();
        }
        alle.entry(id)
            .or_insert_with(|| {
                ctx.load_texture("design", egui::ColorImage::new(groesse, pixel()), egui::TextureOptions::LINEAR)
            })
            .id()
    })
}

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
/// Hinter den kleinen Bildern in Kacheln (Looks, Formen, Animationen): Schiefergrau wie die Vorschau
pub const KACHEL_GRUND: Color32 = Color32::from_rgb(46, 52, 68);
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

/// Empfundene Helligkeit 0–1 (nach WCAG)
fn helligkeit(f: Color32) -> f32 {
    let l = |x: u8| {
        let x = x as f32 / 255.0;
        if x <= 0.03928 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * l(f.r()) + 0.7152 * l(f.g()) + 0.0722 * l(f.b())
}

/// Kontrast zweier Farben: 1 (gleich) bis 21 (schwarz auf weiß)
pub fn kontrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (helligkeit(a), helligkeit(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Farbe so weit Richtung Schwarz bzw. Weiß schieben, bis sie auf `grund` lesbar ist
fn lesbar(farbe: Color32, grund: Color32, mindestens: f32) -> Color32 {
    let ziel = if helligkeit(grund) > 0.18 { Color32::BLACK } else { Color32::WHITE };
    (0..=20).map(|i| mische(farbe, ziel, i as f32 / 20.0)).find(|f| kontrast(*f, grund) >= mindestens).unwrap_or(ziel)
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
pub fn stil_setzen(ctx: &egui::Context, design: &Design) {
    AKTIV.set(farben_fuer(design));
    if matches!(crate::sprache::aktiv().code, "zh" | "ja") {
        ASIEN.store(true, Ordering::Relaxed);
    }
    schriften_laden(ctx);
    let mut stil = (*ctx.global_style()).clone();
    let s = &mut stil.spacing;
    s.item_spacing = Vec2::new(A2, A2);
    s.interact_size.y = KNOPF_HOEHE;
    s.button_padding = Vec2::new(A3, A1 + 2.0);
    s.slider_width = 200.0;
    s.scroll = egui::style::ScrollStyle::thin();
    s.scroll.bar_width = 6.0;
    s.scroll.floating = true;
    s.scroll.floating_allocated_width = 0.0; // sonst wird der Inhalt beim Rollen schmaler
                                             // Keine Rille hinter dem Rollbalken (sie wäre auf dem Leuchten als Strich zu sehen)
    s.scroll.dormant_background_opacity = 0.0;
    s.scroll.active_background_opacity = 0.0;
    s.scroll.interact_background_opacity = 0.0;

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
    stil_farben(ctx);
}

/// Die Farben von egui selbst (Listen, Farbwähler, Textauswahl …) ans Design anpassen
fn stil_farben(ctx: &egui::Context) {
    let mut visuals = if hell() { egui::Visuals::light() } else { egui::Visuals::dark() };
    let v = &mut visuals;
    v.override_text_color = Some(text());
    v.panel_fill = fenster();
    v.window_fill = flaeche(); // z. B. der Farbwähler
    v.window_stroke = Stroke::new(1.0, linie());
    v.window_corner_radius = CornerRadius::same(R_GROSS);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(110) };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = feld(); // Texteingabe
    v.faint_bg_color = flaeche();
    v.selection.bg_fill = deckkraft(akzent(), 0.45);
    v.selection.stroke = Stroke::new(1.0, text());
    v.text_cursor.stroke = Stroke::new(1.5, akzent());
    v.hyperlink_color = akzent();
    v.slider_trailing_fill = true;

    let rund = CornerRadius::same(R_MITTEL);
    for (w, fuellung) in [
        (&mut v.widgets.inactive, steuer()),
        (&mut v.widgets.hovered, steuer_hover()),
        (&mut v.widgets.active, akzent()),
        (&mut v.widgets.open, steuer_hover()),
    ] {
        w.bg_fill = fuellung;
        w.weak_bg_fill = fuellung;
        w.corner_radius = rund;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.5, text());
    }
    v.widgets.noninteractive.corner_radius = rund;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, linie());
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, text_2());
    ctx.all_styles_mut(|s| s.visuals = visuals.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jede_vorlage_ist_lesbar() {
        for v in VORLAGEN {
            let f = farben_von(v);
            let k = |a, b| kontrast(a, b);
            assert!(k(f.text, f.flaeche) >= 4.5 && k(f.text, f.fenster) >= 4.5, "{}: Text", v.name);
            assert!(k(f.text_2, f.flaeche) >= 4.5, "{}: Erklärungen", v.name);
            assert!(k(f.text_3, f.flaeche) >= 4.5 && k(f.text_3, f.fenster) >= 4.5, "{}: leise", v.name);
            assert!(k(f.akzent, f.flaeche) >= 4.5, "{}: Akzent", v.name);
            // Schrift auf Knöpfen, an beiden Enden des Verlaufs
            let knopf = k(f.auf_akzent, f.verlauf_a).min(k(f.auf_akzent, f.verlauf_b));
            assert!(knopf >= 3.0, "{}: Knopf {knopf}", v.name);
        }
        // Auch unlesbare eigene Farben werden gerettet
        let grau = [120; 3];
        let f = ableiten(&Farbsatz { hintergrund: grau, flaeche: grau, text: grau, akzent: grau, akzent_2: grau });
        assert!(kontrast(f.text, f.flaeche) >= 4.5);
    }

    #[test]
    fn standard_und_unbekannt() {
        assert!(farben_fuer(&Design::default()) == QUIVER);
        assert!(farben_fuer(&Design { vorlage: "gibt es nicht".into(), ..Default::default() }) == QUIVER);
        // Die Grundfarben von "Quiver" (Start für eigene Farben) passen zum Standard
        let q = &VORLAGEN[0].farben;
        assert!(rgb(q.hintergrund) == QUIVER.fenster && rgb(q.flaeche) == QUIVER.flaeche);
        assert!(rgb(q.text) == QUIVER.text && rgb(q.akzent) == QUIVER.verlauf_a);
    }
}
