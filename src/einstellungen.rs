// einstellungen.rs — das Einstellungsfenster (mit egui).
//
// Läuft als EIGENER Prozess ("quiver.exe --einstellungen"):
//   - Solange es zu ist, kostet es 0 MB RAM.
//   - Beim Schließen ist es komplett weg.
//   - Offen, aber ohne Mausbewegung: 0 % CPU (es wird nur gemalt, wenn sich was tut
//     oder gerade eine Animation läuft).
// Jede Änderung wird sofort in die config.toml geschrieben, danach bekommt das Dock
// eine Nachricht (WM_CONFIG_NEU) und lädt sie neu → wirkt live.
//
// Aussehen-Bausteine (Farben, Regler, Animationen) stehen in oberflaeche.rs.

use crate::config::{self, Config, DockConfig, Einstellungen, Kante};
use crate::dock::{STEUER_KLASSE, WM_CONFIG_NEU};
use crate::icons;
use crate::autostart;
use crate::lage;
use crate::update;
use std::sync::{Arc, Mutex};
use crate::oberflaeche::{self as o, Weich};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::ptr::null;
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

/// Fenstertitel — darüber findet das Dock ein schon offenes Einstellungsfenster
pub const TITEL: &str = "Quiver – Einstellungen";
/// Titel des kleinen Umbenennen-Fensters (auch darüber schließt das Dock es beim Beenden)
pub const TITEL_UMBENENNEN: &str = "Quiver – Umbenennen";

const SEITENLEISTE_BREITE: f32 = 214.0;
const TITELLEISTE_HOEHE: f32 = 46.0;

/// Startet das Fenster und wartet, bis es geschlossen wird.
pub fn starte() {
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32); // für die Icon-Vorschau
    }
    let optionen = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITEL)
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([760.0, 560.0])
            .with_resizable(true) // Größe frei ziehbar + Vollbild (Maximieren)
            .with_icon(o::fenster_icon())
            .with_decorations(false) // eigene Titelleiste statt der Windows-Standardleiste
            .with_transparent(true), // damit die runden Fensterecken durchsichtig sind
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITEL,
        optionen,
        Box::new(|cc| {
            o::stil_setzen(&cc.egui_ctx);
            Ok(Box::new(EinstellungsApp::neu(&cc.egui_ctx)))
        }),
    );
}

/// Was rechts angezeigt wird: ein Dock (welches, steht in `auswahl`) oder "Allgemein"
#[derive(Clone, Copy, PartialEq)]
enum Seite {
    Dock,
    Allgemein,
}

/// Stand eines automatischen Updates
#[derive(Clone)]
enum Installation {
    Laeuft(f32), // Fortschritt beim Herunterladen 0..1
    Fehler(String),
}

/// Die Reiter auf der Seite eines Docks
#[derive(Clone, Copy, PartialEq)]
enum Reiter {
    Platz,
    Groesse,
    Look,
    Verhalten,
}

impl Reiter {
    const ALLE: [Reiter; 4] = [Reiter::Platz, Reiter::Groesse, Reiter::Look, Reiter::Verhalten];

    fn name(self) -> &'static str {
        match self {
            Reiter::Platz => "Platzierung",
            Reiter::Groesse => "Größe & Form",
            Reiter::Look => "Look",
            Reiter::Verhalten => "Verhalten",
        }
    }
}

/// Ein Eintrag in der linken Leiste
#[derive(Clone, Copy, PartialEq)]
enum Eintrag {
    Dock(usize),
    Neu,
    Allgemein,
}

/// Weiche Werte für die Live-Vorschau (damit sie beim Verstellen sanft mitgleitet)
#[derive(Default)]
struct VorschauAnim {
    groesse: Weich,
    abstand: Weich,
    innen: Weich,
    radius: Weich,
    unten: Weich,
    zoom: std::collections::HashMap<usize, Weich>,   // Vergrößerung je Icon
    kachel: std::collections::HashMap<usize, Weich>, // Hover-Kachel je Icon
}

struct EinstellungsApp {
    config: Config,      // was gerade im Fenster eingestellt ist (alle Docks)
    gespeichert: Config, // was zuletzt gespeichert wurde
    auswahl: usize,      // welches Dock gerade bearbeitet wird
    seite: Seite,
    reiter: Reiter,
    icons: Vec<egui::TextureHandle>, // echte Icons aus dem gewählten Dock für die Vorschau
    icons_fuer: Option<u32>,         // ... von welchem Dock (Nummer)
    loeschen: Option<u32>,           // Dock, bei dem "Löschen" einmal geklickt wurde
    autostart: bool,                 // steht Quiver im Windows-Autostart?

    // Animationen
    einblenden: Weich,     // ganzes Fenster beim Öffnen
    markierung_y: Weich,   // die "Pille" in der Seitenleiste ...
    markierung_h: Weich,   // ... und ihre Höhe (Dock-Einträge sind höher)
    reiterwechsel: Weich,  // Inhalt blendet beim Reiterwechsel weich ein
    seitenwechsel: Weich,  // Inhalt gleitet beim Seitenwechsel rein
    vorschau: VorschauAnim,
    gespeichert_um: Option<f64>, // seit wann die "Gespeichert"-Meldung zu sehen ist
    zuletzt_geaendert: Option<f64>, // letzte Änderung, für die noch keine Meldung kam
    sicherung_meldung: Option<(String, bool)>, // Ergebnis von Export/Import (Text, ok?)
    warnung_um: Option<f64>,     // für die "Würde ein anderes Dock überdecken"-Meldung
    hatte_fokus: bool,
    maximiert: bool,   // Fenster gerade maximiert? (dann ohne runde Ecken)
    fenster_hoehe: f32, // für die Höhe der Vorschau
    update: Arc<Mutex<Option<update::Stand>>>, // Ergebnis der Update-Prüfung (None = nie geprüft)
    installation: Arc<Mutex<Option<Installation>>>, // läuft gerade ein automatisches Update?
    titel_links: f32, // linker Rand von Schild + Fensterknöpfen (dort darf der Seitenkopf nicht hin)
    lage_anim: Weich,            // Position entlang der Kante in der Vorschau (weich)
}

impl EinstellungsApp {
    fn neu(ctx: &egui::Context) -> Self {
        let config = config::lade();
        let mut app = EinstellungsApp {
            gespeichert: config.clone(),
            config,
            auswahl: 0,
            seite: Seite::Dock,
            reiter: Reiter::Platz,
            icons: Vec::new(),
            icons_fuer: None,
            loeschen: None,
            autostart: autostart::ist_an(),
            einblenden: Weich::default(),
            markierung_y: Weich::default(),
            markierung_h: Weich::default(),
            reiterwechsel: Weich::default(),
            seitenwechsel: Weich::default(),
            vorschau: VorschauAnim::default(),
            gespeichert_um: None,
            zuletzt_geaendert: None,
            sicherung_meldung: None,
            warnung_um: None,
            hatte_fokus: true,
            maximiert: false,
            fenster_hoehe: 700.0,
            update: Arc::new(Mutex::new(None)),
            installation: Arc::new(Mutex::new(None)),
            titel_links: 0.0,
            lage_anim: Weich::default(),
        };
        app.einblenden.setze(0.0);
        app.seitenwechsel.setze(0.0);
        // Beim Öffnen gleich nach Updates schauen (im Hintergrund, das Fenster wartet nicht darauf)
        if app.config.allgemein.update_pruefen {
            app.update_pruefen(ctx);
        }
        app.lade_icons(ctx);
        app
    }

    /// Update-Prüfung im Hintergrund starten — das Ergebnis erscheint oben rechts
    fn update_pruefen(&self, ctx: &egui::Context) {
        let ziel = self.update.clone();
        let ctx = ctx.clone();
        if let Ok(mut s) = ziel.lock() {
            *s = Some(update::Stand::Pruefe);
        }
        std::thread::spawn(move || {
            let stand = update::jetzt_pruefen();
            if let Ok(mut s) = ziel.lock() {
                *s = Some(stand);
            }
            ctx.request_repaint(); // Fenster neu malen, damit das Ergebnis erscheint
        });
    }

    fn update_stand(&self) -> Option<update::Stand> {
        self.update.lock().ok().and_then(|s| s.clone())
    }

    fn installation_stand(&self) -> Option<Installation> {
        self.installation.lock().ok().and_then(|s| s.clone())
    }

    /// Update automatisch installieren: herunterladen, EXE austauschen, Quiver neu starten.
    /// Klappt das nicht (z. B. keine Schreibrechte), wird stattdessen die Download-Seite geöffnet.
    fn update_installieren(&self, ctx: &egui::Context, neu: update::NeueVersion) {
        if matches!(self.installation_stand(), Some(Installation::Laeuft(_))) {
            return; // läuft schon
        }
        if neu.datei.is_none() {
            update::seite_oeffnen(&neu);
            return;
        }
        let stand = self.installation.clone();
        let ctx = ctx.clone();
        if let Ok(mut s) = stand.lock() {
            *s = Some(Installation::Laeuft(0.0));
        }
        std::thread::spawn(move || {
            let fortschritt = {
                let stand = stand.clone();
                let ctx = ctx.clone();
                move |p: f32| {
                    if let Ok(mut s) = stand.lock() {
                        *s = Some(Installation::Laeuft(p));
                    }
                    ctx.request_repaint();
                }
            };
            match update::installieren(&neu, fortschritt) {
                // Die neue Version übernimmt jetzt: Sie beendet das alte Quiver (samt diesem
                // Fenster) und öffnet die Einstellungen danach wieder
                Ok(()) => {}
                Err(fehler) => {
                    if let Ok(mut s) = stand.lock() {
                        *s = Some(Installation::Fehler(fehler));
                    }
                    update::seite_oeffnen(&neu);
                }
            }
            ctx.request_repaint();
        });
    }

    /// Das gerade gewählte Dock
    fn dock(&mut self) -> &mut DockConfig {
        let i = self.auswahl.min(self.config.docks.len().saturating_sub(1));
        &mut self.config.docks[i]
    }

    /// Lädt die ersten 6 Icons des gewählten Docks für die Vorschau
    fn lade_icons(&mut self, ctx: &egui::Context) {
        let dock = self.dock().clone();
        self.icons_fuer = Some(dock.id);
        self.vorschau.zoom.clear();
        self.vorschau.kachel.clear();
        self.icons = dock
            .apps
            .iter()
            .take(6)
            .filter_map(icons::lade_fuer)
            .enumerate()
            .map(|(i, icon)| {
                let klein = icons::verkleinern(&icon, 128);
                // Unsere Pixel (BGRA als Zahl) → egui-Bild (RGBA als Bytes)
                let bytes: Vec<u8> = klein
                    .pixel
                    .iter()
                    .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
                    .collect();
                let bild = egui::ColorImage::from_rgba_premultiplied([klein.breite as usize, klein.hoehe as usize], &bytes);
                ctx.load_texture(format!("icon{}_{i}", dock.id), bild, egui::TextureOptions::LINEAR)
            })
            .collect();
    }

    /// Speichert die Docks. Die App-Listen kommen frisch aus der Datei — die verwaltet das Dock
    /// (du ziehst ja dort Apps rein und raus), damit hier nichts Altes drübergeschrieben wird.
    fn speichern(&mut self, ctx: &egui::Context) {
        let platte = config::lade();
        for dock in self.config.docks.iter_mut() {
            if let Some(d) = platte.docks.iter().find(|d| d.id == dock.id) {
                dock.apps = d.apps.clone();
            }
        }
        config::speichere(&self.config);
        self.gespeichert = self.config.clone();
        self.gespeichert_melden(ctx.input(|i| i.time));

        dock_benachrichtigen();
    }

    // ── Fensterrahmen ───────────────────────────────────────

    /// Titelleiste: zum Verschieben ziehen, rechts Minimieren + Schließen
    fn titelleiste(&mut self, ui: &mut egui::Ui, fenster: Rect) {
        let leiste = Rect::from_min_size(fenster.min, Vec2::new(fenster.width() - 140.0, TITELLEISTE_HOEHE));
        let antwort = ui.interact(leiste, egui::Id::unique("titelleiste"), Sense::click_and_drag());
        if antwort.double_clicked() {
            // Doppelklick auf die Titelleiste = maximieren / wiederherstellen (wie bei Windows)
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!self.maximiert));
        } else if antwort.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        // Drei Knöpfe oben rechts: Minimieren, Maximieren, Schließen
        let knopf_groesse = Vec2::new(40.0, 30.0);
        let schliessen = Rect::from_min_size(Pos2::new(fenster.right() - 52.0, fenster.top() + 10.0), knopf_groesse);
        let maximieren = schliessen.translate(Vec2::new(-44.0, 0.0));
        let minimieren = maximieren.translate(Vec2::new(-44.0, 0.0));

        // Update gefunden? → kleines Schild links neben "Minimieren". Klick = automatisch installieren.
        self.titel_links = minimieren.left();
        let neu = match self.update_stand() {
            Some(update::Stand::Neu(v)) => Some(v),
            _ => None,
        };
        let da = ui.ctx().animate_bool_with_time(egui::Id::unique("update_schild"), neu.is_some(), 0.35);
        if let (Some(v), true) = (&neu, da > 0.0) {
            let installation = self.installation_stand();
            let (text, farbe, tipp) = match &installation {
                Some(Installation::Laeuft(p)) if *p > 0.0 => {
                    (format!("Wird installiert … {:.0} %", p * 100.0), o::AKZENT, "Bitte kurz warten — Quiver startet gleich neu".to_string())
                }
                Some(Installation::Laeuft(_)) => ("Wird installiert …".to_string(), o::AKZENT, "Bitte kurz warten — Quiver startet gleich neu".to_string()),
                Some(Installation::Fehler(f)) => ("Update fehlgeschlagen".to_string(), o::ROT, format!("{f} — Klick öffnet die Download-Seite")),
                None => (format!("Update {} installieren", v.version), o::AKZENT, "Lädt die neue Version und startet Quiver neu".to_string()),
            };
            let schrift = egui::FontId::proportional(13.0);
            let breite = ui.painter().layout_no_wrap(text.clone(), schrift.clone(), o::TEXT).size().x + 34.0;
            let rect = Rect::from_min_size(
                Pos2::new(minimieren.left() - 10.0 - breite + (1.0 - da) * 12.0, minimieren.top()),
                Vec2::new(breite, knopf_groesse.y),
            );
            self.titel_links = rect.left();
            let a = ui.interact(rect, egui::Id::unique("update_schild_klick"), Sense::click());
            let t = o::hover_anim(ui.ctx(), a.id, a.hovered());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(15), o::deckkraft(o::mische(farbe, o::AKZENT_2, t * 0.6), (0.85 + 0.15 * t) * da));
            // Fortschrittsbalken im Schild
            if let Some(Installation::Laeuft(fortschritt)) = installation {
                let balken = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fortschritt, rect.height()));
                p.rect_filled(balken, CornerRadius::same(15), o::deckkraft(Color32::WHITE, 0.18 * da));
            }
            // Pfeil nach unten (= herunterladen)
            let m = Pos2::new(rect.left() + 16.0, rect.center().y);
            let strich = Stroke::new(1.7, o::deckkraft(Color32::WHITE, da));
            p.line_segment([m + Vec2::new(0.0, -5.5), m + Vec2::new(0.0, 4.5)], strich);
            p.line_segment([m + Vec2::new(-4.0, 1.0), m + Vec2::new(0.0, 5.0)], strich);
            p.line_segment([m + Vec2::new(4.0, 1.0), m + Vec2::new(0.0, 5.0)], strich);
            p.text(Pos2::new(rect.left() + 27.0, rect.center().y), egui::Align2::LEFT_CENTER, text, schrift, o::deckkraft(Color32::WHITE, da));
            if a.on_hover_text(tipp).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                match installation {
                    Some(Installation::Fehler(_)) => update::seite_oeffnen(v),
                    Some(Installation::Laeuft(_)) => {}
                    None => self.update_installieren(ui.ctx(), v.clone()),
                }
            }
        }

        for (nummer, rect) in [minimieren, maximieren, schliessen].into_iter().enumerate() {
            let ist_schliessen = nummer == 2;
            let a = ui.interact(rect, egui::Id::unique(("fensterknopf", nummer)), Sense::click());
            let t = o::hover_anim(ui.ctx(), a.id, a.hovered());
            let farbe = if ist_schliessen { o::ROT } else { Color32::from_rgb(50, 54, 72) };
            ui.painter().rect_filled(rect, CornerRadius::same(8), o::deckkraft(farbe, t));

            let mitte = rect.center();
            let strich = Stroke::new(1.6, o::mische(o::TEXT_LEISE, Color32::WHITE, t));
            let p = ui.painter();
            match nummer {
                0 => {
                    p.line_segment([mitte + Vec2::new(-6.0, 0.0), mitte + Vec2::new(6.0, 0.0)], strich);
                }
                1 if self.maximiert => {
                    // Wiederherstellen: zwei versetzte Rechtecke
                    let hinten = Rect::from_center_size(mitte + Vec2::new(1.5, -1.5), Vec2::splat(8.5));
                    let vorne = Rect::from_center_size(mitte + Vec2::new(-1.5, 1.5), Vec2::splat(8.5));
                    p.rect_stroke(hinten, CornerRadius::same(2), strich, StrokeKind::Middle);
                    p.rect_filled(vorne, CornerRadius::same(2), o::mische(o::HINTERGRUND, Color32::from_rgb(50, 54, 72), t));
                    p.rect_stroke(vorne, CornerRadius::same(2), strich, StrokeKind::Middle);
                }
                1 => {
                    p.rect_stroke(Rect::from_center_size(mitte, Vec2::splat(10.0)), CornerRadius::same(2), strich, StrokeKind::Middle);
                }
                _ => {
                    let d = 5.0;
                    p.line_segment([mitte + Vec2::new(-d, -d), mitte + Vec2::new(d, d)], strich);
                    p.line_segment([mitte + Vec2::new(-d, d), mitte + Vec2::new(d, -d)], strich);
                }
            }

            if a.clicked() {
                let befehl = match nummer {
                    0 => egui::ViewportCommand::Minimized(true),
                    1 => egui::ViewportCommand::Maximized(!self.maximiert),
                    _ => egui::ViewportCommand::Close,
                };
                ui.ctx().send_viewport_cmd(befehl);
            }
        }
    }

    /// Linke Leiste: Logo, alle Docks, "Neues Dock", Allgemein
    fn seitenleiste(&mut self, ui: &mut egui::Ui, leiste: Rect) {
        let painter = ui.painter().clone();
        let ctx = ui.ctx().clone();

        // Hintergrund (nur links abgerundet) + feine Trennlinie
        let r = if self.maximiert { 0 } else { 16 };
        painter.rect_filled(leiste, CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, o::SEITENLEISTE);
        painter.line_segment(
            [leiste.right_top(), leiste.right_bottom()],
            Stroke::new(1.0, Color32::from_rgb(30, 32, 42)),
        );

        // Logo + Name
        let logo = Rect::from_min_size(leiste.min + Vec2::new(22.0, 18.0), Vec2::splat(30.0));
        o::logo(&painter, logo);
        painter.text(Pos2::new(logo.right() + 12.0, logo.center().y - 7.0), egui::Align2::LEFT_CENTER, "Quiver", o::fett(18.0), o::TEXT);
        painter.text(
            Pos2::new(logo.right() + 12.0, logo.center().y + 10.0),
            egui::Align2::LEFT_CENTER,
            "Einstellungen",
            egui::FontId::proportional(12.0),
            o::TEXT_LEISE,
        );

        // ── Einträge berechnen ──
        let x0 = leiste.left() + 12.0;
        let breite = leiste.width() - 24.0;
        let abschnitt = |y: f32, text: &str| {
            painter.text(Pos2::new(x0 + 8.0, y), egui::Align2::LEFT_CENTER, text, o::fett(10.5), o::deckkraft(o::TEXT_LEISE, 0.8));
        };
        let mut liste: Vec<(Eintrag, Rect)> = Vec::new();
        let mut y = leiste.top() + 74.0;
        abschnitt(y + 8.0, "DOCKS");
        y += 22.0;
        for i in 0..self.config.docks.len() {
            liste.push((Eintrag::Dock(i), Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, 50.0))));
            y += 53.0;
        }
        if self.config.freier_platz().is_some() {
            liste.push((Eintrag::Neu, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, 38.0))));
            y += 41.0;
        }
        y += 12.0;
        abschnitt(y + 8.0, "PROGRAMM");
        y += 22.0;
        liste.push((Eintrag::Allgemein, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, 42.0))));

        // ── Markierung ("Pille") gleitet zum gewählten Eintrag ──
        let gewaehlt = match self.seite {
            Seite::Dock => Eintrag::Dock(self.auswahl.min(self.config.docks.len().saturating_sub(1))),
            Seite::Allgemein => Eintrag::Allgemein,
        };
        if let Some((_, ziel)) = liste.iter().find(|(e, _)| *e == gewaehlt) {
            let y = self.markierung_y.zu(&ctx, ziel.top(), 16.0);
            let h = self.markierung_h.zu(&ctx, ziel.height(), 16.0);
            let pille = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, h));
            painter.rect_filled(pille, CornerRadius::same(11), o::deckkraft(o::AKZENT, 0.16));
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(pille.left(), pille.top() + 12.0), Vec2::new(3.0, (h - 24.0).max(4.0))),
                CornerRadius::same(2),
                o::AKZENT,
            );
        }

        // ── Einträge malen + Klicks ──
        let schirme = lage::bildschirme();
        let mut geklickt = None;
        for (eintrag, rect) in &liste {
            let a = ui.interact(*rect, egui::Id::unique(("eintrag", format!("{:?}", eintrag_schluessel(*eintrag)))), Sense::click());
            let ist_gewaehlt = *eintrag == gewaehlt;
            let t = o::hover_anim(&ctx, a.id, a.hovered() && !ist_gewaehlt);
            painter.rect_filled(*rect, CornerRadius::same(11), o::deckkraft(Color32::WHITE, 0.04 * t));
            let aktiv = ctx.animate_bool_with_time(a.id.with("aktiv"), ist_gewaehlt, 0.2);
            let farbe = o::mische(o::mische(o::TEXT_LEISE, o::TEXT, t), Color32::WHITE, aktiv);
            let x = rect.left() + 16.0 + 3.0 * t; // rutscht beim Hover ein Stück nach rechts
            let p = painter.with_clip_rect(*rect);

            match *eintrag {
                Eintrag::Dock(i) => {
                    let d = &self.config.docks[i];
                    let farbe = if d.aktiv { farbe } else { o::deckkraft(farbe, 0.55) };
                    kante_symbol(&p, d.kante, Pos2::new(x + 10.0, rect.center().y), farbe);
                    let name = if d.name.trim().is_empty() { "Dock" } else { d.name.as_str() };
                    p.text(Pos2::new(x + 32.0, rect.center().y - 8.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(14.5), farbe);
                    let info = if !d.aktiv { "Ausgeschaltet".to_string() } else { ort_text(d, &schirme) };
                    p.text(
                        Pos2::new(x + 32.0, rect.center().y + 10.0),
                        egui::Align2::LEFT_CENTER,
                        info,
                        egui::FontId::proportional(12.0),
                        o::deckkraft(o::TEXT_LEISE, 0.9),
                    );
                }
                Eintrag::Neu => {
                    let farbe = o::mische(o::deckkraft(o::TEXT_LEISE, 0.8), o::AKZENT, t);
                    plus_symbol(&p, Pos2::new(x + 10.0, rect.center().y), farbe);
                    p.text(Pos2::new(x + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, "Neues Dock", egui::FontId::proportional(14.0), farbe);
                }
                Eintrag::Allgemein => {
                    zahnrad_symbol(&p, Pos2::new(x + 10.0, rect.center().y), farbe);
                    p.text(Pos2::new(x + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, "Allgemein", egui::FontId::proportional(14.5), farbe);
                }
            }
            if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !ist_gewaehlt {
                geklickt = Some(*eintrag);
            }
        }

        match geklickt {
            Some(Eintrag::Dock(i)) => {
                self.auswahl = i;
                self.seite = Seite::Dock;
                self.loeschen = None;
                self.seitenwechsel.setze(0.0);
            }
            Some(Eintrag::Neu) => self.neues_dock(),
            Some(Eintrag::Allgemein) => {
                self.seite = Seite::Allgemein;
                self.seitenwechsel.setze(0.0);
            }
            None => {}
        }

        // Ganz unten: Version
        painter.text(
            Pos2::new(leiste.left() + 22.0, leiste.bottom() - 22.0),
            egui::Align2::LEFT_CENTER,
            format!("Version {}", env!("CARGO_PKG_VERSION")),
            egui::FontId::proportional(11.5),
            o::deckkraft(o::TEXT_LEISE, 0.6),
        );
    }

    /// Neues Dock am nächsten freien Platz anlegen (übernimmt den Look des gewählten Docks)
    fn neues_dock(&mut self) {
        let Some((bildschirm, kante)) = self.config.freier_platz() else { return };
        let einstellungen = self.dock().einstellungen.clone();
        let mut neu = DockConfig {
            id: self.config.neue_id(),
            name: format!("Dock {}", self.config.docks.len() + 1),
            kante,
            aktiv: true,
            position: 0.5,
            fixiert: false,
            nur_desktop: false,
            auto_ausblenden: false,
            bildschirm,
            einstellungen,
            apps: Vec::new(),
        };
        // Einen Platz suchen, an dem es kein anderes Dock überdeckt
        for versuch in [0.5, 0.25, 0.75, 0.05, 0.95] {
            neu.position = versuch;
            let mut test = self.config.clone();
            test.docks.push(neu.clone());
            if !lage::config_ueberlappt(&test) {
                break;
            }
        }
        self.config.docks.push(neu);
        self.auswahl = self.config.docks.len() - 1;
        self.seite = Seite::Dock;
        self.reiter = Reiter::Platz;
        self.seitenwechsel.setze(0.0);
    }

    // ── Live-Vorschau ───────────────────────────────────────

    /// Zeigt eine verkleinerte "Tapete" mit dem gewählten Dock an seiner Kante —
    /// reagiert live auf alle Regler und auf die Maus (Welle, Hover).
    fn vorschau(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let dock = self.dock().clone();
        let e = &dock.einstellungen;
        let kante = dock.kante;
        let waagrecht = kante.waagrecht();

        let breite = ui.available_width();
        // Größeres Fenster → größere Vorschau
        let hoehe = (self.fenster_hoehe * 0.24).clamp(150.0, 260.0);
        let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, hoehe), Sense::hover());
        let painter = ui.painter_at(rahmen.expand(2.0));

        // Tapete mit Farbverlauf (+ Taskleiste, wenn das Dock unten sitzt)
        o::verlauf(&painter, rahmen, Color32::from_rgb(30, 58, 120), Color32::from_rgb(92, 42, 120));
        let mut bereich = rahmen;
        if kante == Kante::Unten {
            let taskleiste = Rect::from_min_max(Pos2::new(rahmen.left(), rahmen.bottom() - 14.0), rahmen.max);
            painter.rect_filled(taskleiste, 0.0, Color32::from_rgba_unmultiplied(10, 10, 16, 200));
            bereich.max.y -= 14.0;
        }

        // Werte weich nachführen
        let v = &mut self.vorschau;
        let groesse = v.groesse.zu(&ctx, e.icon_groesse as f32, 14.0);
        let abstand = v.abstand.zu(&ctx, e.icon_abstand as f32, 14.0);
        let innen = v.innen.zu(&ctx, e.innenabstand as f32, 14.0);
        let radius = v.radius.zu(&ctx, e.ecken_radius, 14.0);
        let unten = v.unten.zu(&ctx, e.abstand_unten as f32, 14.0).min(60.0);

        // Wie stark verkleinern, damit alles reinpasst?
        let anzahl = if self.icons.is_empty() { 4 } else { self.icons.len() };
        let laenge = 2.0 * innen + anzahl as f32 * groesse + (anzahl - 1) as f32 * abstand;
        let dicke = 2.0 * innen + groesse;
        let extra = groesse * (e.hover_zoom - 1.0);
        let (platz_lang, platz_quer) = if waagrecht {
            (bereich.width() - 30.0, bereich.height() - 30.0)
        } else {
            (bereich.height() - 24.0, bereich.width() - 30.0)
        };
        let m = (platz_lang / (laenge + 2.0 * extra)).min(platz_quer / (dicke + extra + unten)).min(1.0);
        let (g, a, i, k) = (groesse * m, abstand * m, innen * m, unten * m);

        // Dock-Koordinaten (u = entlang, w = von der Kante weg) → Vorschau-Rechteck
        let abbilden = |u: f32, w: f32, lang: f32, quer: f32| -> Rect {
            match kante {
                Kante::Unten => Rect::from_min_size(Pos2::new(u, bereich.bottom() - w - quer), Vec2::new(lang, quer)),
                Kante::Oben => Rect::from_min_size(Pos2::new(u, bereich.top() + w), Vec2::new(lang, quer)),
                Kante::Links => Rect::from_min_size(Pos2::new(bereich.left() + w, u), Vec2::new(quer, lang)),
                Kante::Rechts => Rect::from_min_size(Pos2::new(bereich.right() - w - quer, u), Vec2::new(quer, lang)),
            }
        };
        // Position entlang der Kante (0 = Anfang, 0.5 = Mitte, 1 = Ende) — wie auf dem echten Bildschirm
        let (anfang, ende) = if waagrecht { (bereich.left() + 8.0, bereich.right() - 8.0) } else { (bereich.top() + 8.0, bereich.bottom() - 8.0) };
        let pos = self.lage_anim.zu(&ctx, dock.position, 14.0);
        let mitte_u = anfang + laenge * m / 2.0 + pos * ((ende - anfang) - laenge * m).max(0.0);
        let maus_u = ui.ctx().pointer_hover_pos().and_then(|p| {
            let basis = abbilden(mitte_u - laenge * m / 2.0, k, laenge * m, dicke * m);
            basis.expand(4.0).contains(p).then_some(if waagrecht { p.x } else { p.y })
        });

        // 1) Zoom je Icon (Welle: Nachbarn wachsen mit)
        let erster = mitte_u - laenge * m / 2.0 + i + g / 2.0;
        let mut zooms = Vec::with_capacity(anzahl);
        let mut unter_maus = None;
        for n in 0..anzahl {
            let entfernung = maus_u.map(|mu| (mu - (erster + n as f32 * (g + a))).abs() / (g + a).max(1.0));
            if entfernung.is_some_and(|d| d <= 0.5) {
                unter_maus = Some(n);
            }
            let ziel = match entfernung {
                Some(d) if e.welle => (-(d * d)).exp(),
                Some(d) if d <= 0.5 => 1.0,
                _ => 0.0,
            };
            let t = self.vorschau.zoom.entry(n).or_default().zu(&ctx, ziel, 18.0);
            zooms.push(1.0 + (e.hover_zoom - 1.0) * t);
        }

        // 2) Dock-Hintergrund (wächst mit der Welle)
        let laengen: Vec<f32> = zooms.iter().map(|z| g * z).collect();
        let gesamt = laengen.iter().sum::<f32>() + (anzahl - 1) as f32 * a;
        let hg = abbilden(mitte_u - gesamt / 2.0 - i, k, gesamt + 2.0 * i, dicke * m);
        let ecken = CornerRadius::same((radius * m).min(hg.width().min(hg.height()) / 2.0) as u8);
        painter.rect_filled(hg, ecken, o::farbe(e.hintergrund));
        painter.rect_stroke(hg, ecken, Stroke::new(1.0, o::farbe(e.rand)), StrokeKind::Inside);

        // 3) Icons (an der Kante bündig, wachsen nach innen)
        let platzhalter = [o::AKZENT, Color32::from_rgb(255, 150, 60), Color32::from_rgb(60, 200, 130), o::AKZENT_2];
        let mut u = mitte_u - gesamt / 2.0;
        for n in 0..anzahl {
            let l = laengen[n];
            let rect = abbilden(u, k + i, l, l);
            u += l + a;

            let kachel = self.vorschau.kachel.entry(n).or_default().zu(&ctx, if unter_maus == Some(n) { 1.0 } else { 0.0 }, 14.0);
            if kachel > 0.01 {
                painter.rect_filled(rect.expand(4.0 * m), CornerRadius::same((l * 0.25) as u8), o::deckkraft(o::farbe(e.hover_farbe), kachel));
            }
            match self.icons.get(n) {
                Some(tex) => {
                    painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    painter.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), platzhalter[n % 4]);
                }
            }
        }

        // Runde Ecken: Rand in Hintergrundfarbe drüber malen
        painter.rect_stroke(rahmen, CornerRadius::same(14), Stroke::new(8.0, o::HINTERGRUND), StrokeKind::Outside);
        painter.rect_stroke(rahmen, CornerRadius::same(14), Stroke::new(1.0, o::KARTE_RAND), StrokeKind::Inside);
        let hinweis = if self.config.docks.len() > 1 { format!("LIVE-VORSCHAU · {}", dock.name.to_uppercase()) } else { "LIVE-VORSCHAU".into() };
        let ecke = if kante == Kante::Oben { rahmen.left_bottom() + Vec2::new(14.0, -22.0) } else if kante == Kante::Links { rahmen.right_top() + Vec2::new(-200.0, 12.0) } else { rahmen.left_top() + Vec2::new(14.0, 12.0) };
        painter.text(ecke, egui::Align2::LEFT_TOP, hinweis, egui::FontId::proportional(10.5), o::deckkraft(Color32::WHITE, 0.55));
        ui.add_space(12.0);
    }

    // ── Seite eines Docks ───────────────────────────────────

    /// Kopf: Name + wo es sitzt, rechts der Ein/Aus-Schalter
    fn dock_kopf(&mut self, ui: &mut egui::Ui) {
        let schirme = lage::bildschirme();
        let dock = self.dock();
        let name = if dock.name.trim().is_empty() { "Dock".to_string() } else { dock.name.clone() };
        let anzahl = dock.apps.iter().filter(|a| !a.ist_trenner()).count();
        let info = format!("{} · {} {}", ort_text(dock, &schirme), anzahl, if anzahl == 1 { "App" } else { "Apps" });
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new(name).heading().strong());
                ui.label(egui::RichText::new(info).color(o::TEXT_LEISE));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dock = self.dock();
                o::kippschalter(ui, &mut dock.aktiv).on_hover_text("Ausgeschaltete Docks behalten ihre Apps");
                ui.add_space(4.0);
                let text = if dock.aktiv { "Eingeschaltet" } else { "Ausgeschaltet" };
                ui.label(egui::RichText::new(text).color(o::TEXT_LEISE));
            });
        });
        ui.add_space(12.0);
    }

    /// Reiter "Platzierung": Kante, Bildschirm, Position, Name, Löschen
    fn reiter_platz(&mut self, ui: &mut egui::Ui) {
        let d = self.auswahl.min(self.config.docks.len() - 1);
        let schirme = lage::bildschirme();
        // Gespeicherter Name eines Bildschirms: Hauptbildschirm = "" (siehe lage.rs)
        let speichername = |b: &lage::Bildschirm| if b.haupt { String::new() } else { b.name.clone() };
        // Sitzt an Kante k auf Bildschirm b schon ein anderes Dock?
        let besetzt = |k: Kante, b: &lage::Bildschirm| {
            self.config.docks.iter().enumerate().any(|(j, x)| j != d && x.kante == k && lage::aufloesen(&schirme, &x.bildschirm).name == b.name)
        };
        let mein_schirm = lage::aufloesen(&schirme, &self.config.docks[d].bildschirm).clone();
        let meine_kante = self.config.docks[d].kante;
        let belegt: Vec<bool> = Kante::ALLE.iter().map(|k| besetzt(*k, &mein_schirm)).collect();
        let schirm_belegt: Vec<bool> = schirme.iter().map(|b| besetzt(meine_kante, b)).collect();
        let id = self.config.docks[d].id;

        o::karte(ui, "Ort", |ui| {
            let dock = &mut self.config.docks[d];
            o::zeile(ui, "Bildschirmkante", "Links & rechts = senkrecht", |ui| {
                let namen: Vec<String> = Kante::ALLE.iter().map(|k| k.name().to_string()).collect();
                let jetzt = Kante::ALLE.iter().position(|k| *k == dock.kante).unwrap_or(0);
                if let Some(neu) = o::segmente(ui, egui::Id::unique(("kante", id)), &namen, jetzt, &belegt) {
                    dock.kante = Kante::ALLE[neu];
                }
            });
            if schirme.len() > 1 {
                o::trenner(ui);
                let info = schirme.iter().enumerate().map(|(i, b)| format!("{} = {}", i + 1, b.aufloesung())).collect::<Vec<_>>().join(", ");
                o::zeile(ui, "Bildschirm", &format!("1 = Hauptbildschirm · {info}"), |ui| {
                    let namen: Vec<String> = (1..=schirme.len()).map(|i| i.to_string()).collect();
                    let jetzt = schirme.iter().position(|b| b.name == mein_schirm.name).unwrap_or(0);
                    if let Some(neu) = o::segmente(ui, egui::Id::unique(("schirm", id)), &namen, jetzt, &schirm_belegt) {
                        dock.bildschirm = speichername(&schirme[neu]);
                    }
                });
            }
        });

        let umfeld = lage::umfeld_aus_config(&self.config, d);
        let dock = &mut self.config.docks[d];
        let max_abstand = lage::max_abstand_einstellung(dock.kante, &dock.einstellungen, &umfeld).max(0);
        let entlang = if dock.kante.waagrecht() { "Links / rechts" } else { "Oben / unten" };
        let quer = match dock.kante {
            Kante::Unten => "Abstand nach oben",
            Kante::Oben => "Abstand nach unten",
            Kante::Links => "Abstand nach rechts",
            Kante::Rechts => "Abstand nach links",
        };
        o::karte(ui, "Position", |ui| {
            o::regler(ui, entlang, "Wo das Dock entlang der Kante sitzt", &mut dock.position, 0.0..=1.0, |v| {
                if (v - 0.5).abs() < 0.005 { "Mitte".into() } else { format!("{:.0} %", v * 100.0) }
            });
            o::trenner(ui);
            o::regler(ui, quer, "Wie weit das Dock vom Bildschirmrand weg ist", &mut dock.einstellungen.abstand_unten, 0..=max_abstand, |v| {
                format!("{v:.0} px")
            });
            o::trenner(ui);
            o::schalter(ui, "Fixiert", "Aus = Dock am Hintergrund mit der Maus verschieben", &mut dock.fixiert);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if o::knopf(ui, "Zentrieren", o::AKZENT).clicked() {
                    dock.position = 0.5;
                }
                if o::knopf(ui, "An den Rand", o::AKZENT).clicked() {
                    dock.einstellungen.abstand_unten = Einstellungen::default().abstand_unten;
                }
            });
            ui.add_space(2.0);
        });

        let anzahl = self.config.docks.len();
        let mut loeschen = false;
        o::karte(ui, "Dock", |ui| {
            let dock = &mut self.config.docks[d];
            o::text_zeile(ui, "Name", "Steht links in der Leiste", &mut dock.name);
            if anzahl > 1 {
                o::trenner(ui);
                let bestaetigen = self.loeschen == Some(id);
                o::zeile(ui, "Dock löschen", "Die Apps darin sind dann auch weg", |ui| {
                    let text = if bestaetigen { "Wirklich löschen?" } else { "Löschen" };
                    if o::knopf(ui, text, o::ROT).clicked() {
                        if bestaetigen {
                            loeschen = true;
                        } else {
                            self.loeschen = Some(id);
                        }
                    }
                });
            }
        });
        if loeschen {
            self.config.docks.remove(d);
            self.loeschen = None;
            self.auswahl = self.auswahl.min(self.config.docks.len() - 1);
            self.seitenwechsel.setze(0.0);
        }
    }

    /// Reiter "Größe & Form": Icons, Abstände, Rundung
    fn reiter_groesse(&mut self, ui: &mut egui::Ui) {
        // Wie viel Platz hat dieses Dock auf seinem Bildschirm?
        let i = self.auswahl.min(self.config.docks.len() - 1);
        let umfeld = lage::umfeld_aus_config(&self.config, i);
        let d = &self.config.docks[i];
        let max = lage::max_icons(d.kante, &d.einstellungen, &umfeld);
        let echt = lage::icon_px(d.kante, &d.einstellungen, d.apps.len(), &umfeld) / umfeld.s;
        let anzahl = d.apps.len();
        let verkleinert = echt + 0.5 < d.einstellungen.icon_groesse as f32;

        let e = &mut self.dock().einstellungen;
        o::karte(ui, "Icons", |ui| {
            o::regler(ui, "Icon-Größe", "Bei 100 % Windows-Skalierung", &mut e.icon_groesse, 24..=128, |v| format!("{v:.0} px"));
            o::trenner(ui);
            o::regler(ui, "Abstand", "Platz zwischen zwei Icons", &mut e.icon_abstand, 0..=40, |v| format!("{v:.0} px"));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(format!("Belegt: {anzahl} von höchstens {max} Icons auf diesem Bildschirm")).size(12.5).color(o::TEXT_LEISE));
            if verkleinert {
                ui.label(
                    egui::RichText::new(format!("Damit alle Platz haben, werden die Icons gerade auf {echt:.0} px verkleinert."))
                        .size(12.5)
                        .color(Color32::from_rgb(255, 190, 90)),
                );
            }
            ui.add_space(2.0);
        });
        o::karte(ui, "Form", |ui| {
            o::regler(ui, "Ecken-Radius", "Wie rund das Dock ist", &mut e.ecken_radius, 0.0..=60.0, |v| format!("{v:.0} px"));
            o::trenner(ui);
            o::regler(ui, "Innenabstand", "Platz zwischen Icons und Rand", &mut e.innenabstand, 0..=40, |v| format!("{v:.0} px"));
        });
    }

    /// Reiter "Look": fertige Looks, eigene Farben, zurücksetzen
    fn reiter_look(&mut self, ui: &mut egui::Ui) {
        let e = &mut self.dock().einstellungen;

        // Fertige Looks als Kärtchen
        o::karte(ui, "Fertige Looks", |ui| {
            let looks: [(&str, [u8; 4], [u8; 4], [u8; 4]); 5] = [
                ("Dunkel", [25, 25, 30, 190], [255, 255, 255, 40], [255, 255, 255, 35]),
                ("Glas", [255, 255, 255, 45], [255, 255, 255, 90], [255, 255, 255, 60]),
                ("Mitternacht", [15, 23, 42, 220], [99, 102, 241, 120], [99, 102, 241, 70]),
                ("Neon", [10, 10, 18, 215], [0, 255, 200, 170], [0, 255, 200, 60]),
                ("Hell", [240, 240, 245, 215], [0, 0, 0, 30], [0, 0, 0, 25]),
            ];
            let breite = (ui.available_width() - 4.0 * 10.0) / 5.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (i, (name, hg, rand, hover)) in looks.iter().enumerate() {
                    let (rect, a) = ui.allocate_exact_size(Vec2::new(breite, 78.0), Sense::click());
                    let t = o::hover_anim(ui.ctx(), a.id, a.hovered());
                    let aktiv = e.hintergrund == *hg && e.rand == *rand;
                    let rect = rect.translate(Vec2::new(0.0, -3.0 * t)); // hebt sich beim Hover an

                    // Mini-Tapete + Mini-Dock
                    let p = ui.painter();
                    let bild = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 52.0));
                    p.rect_filled(bild, CornerRadius::same(10), if i == 4 { Color32::from_rgb(120, 140, 190) } else { Color32::from_rgb(45, 60, 110) });
                    let mini = Rect::from_center_size(bild.center() + Vec2::new(0.0, 8.0), Vec2::new(bild.width() * 0.7, 18.0));
                    p.rect_filled(mini, CornerRadius::same(6), o::farbe(*hg));
                    p.rect_stroke(mini, CornerRadius::same(6), Stroke::new(1.0, o::farbe(*rand)), StrokeKind::Inside);
                    for k in 0..3 {
                        let punkt = Rect::from_center_size(mini.center() + Vec2::new((k as f32 - 1.0) * 16.0, 0.0), Vec2::splat(10.0));
                        p.rect_filled(punkt, CornerRadius::same(3), [o::AKZENT, Color32::from_rgb(255, 150, 60), Color32::from_rgb(60, 200, 130)][k]);
                    }
                    let rand_farbe = if aktiv { o::AKZENT } else { o::mische(o::KARTE_RAND, o::TEXT_LEISE, t) };
                    p.rect_stroke(bild, CornerRadius::same(10), Stroke::new(if aktiv { 2.0 } else { 1.0 }, rand_farbe), StrokeKind::Inside);
                    p.text(
                        Pos2::new(rect.center().x, bild.bottom() + 14.0),
                        egui::Align2::CENTER_CENTER,
                        *name,
                        egui::FontId::proportional(13.0),
                        if aktiv { o::TEXT } else { o::mische(o::TEXT_LEISE, o::TEXT, t) },
                    );

                    if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        e.hintergrund = *hg;
                        e.rand = *rand;
                        e.hover_farbe = *hover;
                    }
                }
            });
        });

        o::karte(ui, "Eigene Farben", |ui| {
            o::farb_zeile(ui, "Hintergrund", "Farbe + Durchsichtigkeit", &mut e.hintergrund);
            o::trenner(ui);
            o::farb_zeile(ui, "Rand", "Feine Linie ums Dock", &mut e.rand);
            o::trenner(ui);
            o::farb_zeile(ui, "Hover-Kachel", "Hinter dem Icon unter der Maus", &mut e.hover_farbe);
        });

        o::karte(ui, "Zurücksetzen", |ui| {
            o::zeile(ui, "Standard-Aussehen", "Größe, Form, Farben und Verhalten — die Position bleibt", |ui| {
                if o::knopf(ui, "Zurücksetzen", o::ROT).clicked() {
                    let abstand = e.abstand_unten;
                    *e = Einstellungen::default();
                    e.abstand_unten = abstand;
                }
            });
        });
    }

    /// Reiter "Verhalten": Hover, Namen, Punkte, Ebene, Ausblenden
    fn reiter_verhalten(&mut self, ui: &mut egui::Ui) {
        let id = self.dock().id;
        let dock = self.dock();
        o::karte(ui, "Maus", |ui| {
            let e = &mut dock.einstellungen;
            o::regler(ui, "Zoom", "Probier's oben in der Vorschau aus", &mut e.hover_zoom, 1.0..=1.8, |v| format!("{:.0} %", v * 100.0));
            o::trenner(ui);
            o::schalter(ui, "Welle", "Nachbar-Icons wachsen mit — wie beim Mac", &mut e.welle);
            o::trenner(ui);
            o::schalter(ui, "Namen anzeigen", "Kleines Schild mit dem App-Namen beim Drüberfahren", &mut e.namen_zeigen);
        });
        o::karte(ui, "Anzeige", |ui| {
            o::schalter(ui, "Laufende Apps markieren", "Punkt unter Apps, die gerade geöffnet sind", &mut dock.einstellungen.laeuft_punkt);
            o::trenner(ui);
            o::zeile(ui, "Ebene", "Nur Desktop = liegt hinter allen Fenstern", |ui| {
                let namen = ["Immer oben".to_string(), "Nur Desktop".to_string()];
                if let Some(neu) = o::segmente(ui, egui::Id::unique(("ebene", id)), &namen, dock.nur_desktop as usize, &[]) {
                    dock.nur_desktop = neu == 1;
                }
            });
            o::trenner(ui);
            o::schalter(
                ui,
                "Automatisch ausblenden",
                "Fährt in den Rand, wenn die Maus weg ist — Maus an den Rand holt es zurück",
                &mut dock.auto_ausblenden,
            );
        });
    }

    // ── Seite "Allgemein" ───────────────────────────────────

    fn seite_allgemein(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);
        let mut autostart = self.autostart;
        o::karte(ui, "Start & Bedienung", |ui| {
            o::schalter(ui, "Mit Windows starten", "Quiver startet automatisch, wenn du dich anmeldest", &mut autostart);
            o::trenner(ui);
            o::schalter(ui, "Strg + Alt + D", "Alle Docks mit einem Tastendruck ein- und ausblenden", &mut self.config.allgemein.tastenkuerzel);
            o::trenner(ui);
            o::schalter(
                ui,
                "Im Vollbild ausblenden",
                "Docks verschwinden, solange ein Spiel oder Video im Vollbild läuft",
                &mut self.config.allgemein.vollbild_ausblenden,
            );
        });
        let stand = self.update_stand();
        let mut jetzt_pruefen = false;
        let mut installieren = None;
        o::karte(ui, "Updates", |ui| {
            o::schalter(
                ui,
                "Automatisch nach Updates suchen",
                "Bei jedem Start von Quiver — ein Update erscheint dann oben rechts",
                &mut self.config.allgemein.update_pruefen,
            );
            o::trenner(ui);
            let (text, farbe) = match &stand {
                None => ("Noch nicht geprüft".to_string(), o::TEXT_LEISE),
                Some(update::Stand::Pruefe) => ("Wird geprüft …".to_string(), o::TEXT_LEISE),
                Some(update::Stand::Aktuell) => ("Du hast die neueste Version".to_string(), Color32::from_rgb(90, 200, 140)),
                Some(update::Stand::Neu(v)) => (format!("Version {} ist verfügbar", v.version), o::AKZENT),
                Some(update::Stand::Fehler) => ("GitHub gerade nicht erreichbar".to_string(), o::ROT),
            };
            ui.horizontal(|ui| {
                ui.set_min_height(40.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).size(14.5));
                    ui.label(egui::RichText::new(text).size(12.0).color(farbe));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(update::Stand::Neu(v)) = &stand {
                        if o::knopf(ui, "Jetzt installieren", o::AKZENT).clicked() {
                            installieren = Some(v.clone());
                        }
                    }
                    let laeuft = matches!(stand, Some(update::Stand::Pruefe));
                    ui.add_enabled_ui(!laeuft, |ui| {
                        if o::knopf(ui, "Jetzt prüfen", o::AKZENT).clicked() {
                            jetzt_pruefen = true;
                        }
                    });
                });
            });
        });
        if jetzt_pruefen {
            self.update_pruefen(ui.ctx());
        }
        if let Some(neu) = installieren {
            self.update_installieren(ui.ctx(), neu);
        }
        if autostart != self.autostart {
            // Direkt in die Registry schreiben (gehört nicht in die config.toml)
            if autostart::setzen(autostart) {
                self.autostart = autostart;
                self.gespeichert_melden(jetzt);
            } else {
                self.warnung_um = Some(jetzt);
            }
        }
        o::karte(ui, "Sichern & Wiederherstellen", |ui| {
            o::zeile(ui, "Sicherung", "Alle Docks mit Apps, Looks und Positionen — z. B. für einen neuen PC", |ui| {
                if o::knopf(ui, "Importieren …", o::AKZENT).clicked() {
                    self.importieren(jetzt);
                }
                if o::knopf(ui, "Exportieren …", o::AKZENT).clicked() {
                    self.exportieren();
                }
            });
            if let Some((text, gut)) = &self.sicherung_meldung {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(text).size(12.5).color(if *gut { Color32::from_rgb(90, 200, 140) } else { o::ROT }));
            }
        });
        o::karte(ui, "Über Quiver", |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                o::logo(ui.painter(), rect);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(egui::RichText::new("Quiver").font(o::fett(20.0)));
                    ui.label(egui::RichText::new(format!("Version {} · geschrieben in Rust", env!("CARGO_PKG_VERSION"))).color(o::TEXT_LEISE));
                    ui.label(egui::RichText::new("Im Leerlauf 0 % CPU — dieses Fenster belegt nur Speicher, solange es offen ist.").size(12.0).color(o::TEXT_LEISE));
                });
            });
            ui.add_space(8.0);
            o::trenner(ui);
            o::zeile(ui, "Einstellungsdatei", &config::config_pfad().display().to_string(), |ui| {
                if o::knopf(ui, "Ordner öffnen", o::AKZENT).clicked() {
                    if let Some(ordner) = config::config_pfad().parent() {
                        let _ = std::process::Command::new("explorer").arg(ordner).spawn();
                    }
                }
            });
            o::trenner(ui);
            o::zeile(ui, "Quiver deinstallieren", "Geht auch über Windows-Einstellungen → Apps", |ui| {
                if o::knopf(ui, "Deinstallieren …", o::ROT).clicked() {
                    // Eigener Prozess: fragt nach, beendet Quiver (samt diesem Fenster) und räumt auf
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--deinstallieren").spawn();
                    }
                }
            });
        });
    }

    /// Alles (frisch von der Platte, mit Apps) in eine Datei schreiben
    fn exportieren(&mut self) {
        let Some(ziel) = datei_dialog(true) else { return };
        let ergebnis = config::als_text(&config::lade()).map(|text| std::fs::write(&ziel, text));
        self.sicherung_meldung = Some(match ergebnis {
            Some(Ok(())) => (format!("Gesichert: {ziel}"), true),
            _ => ("Konnte nicht gespeichert werden.".into(), false),
        });
    }

    /// Sicherung einlesen, alles ersetzen und dem Dock Bescheid sagen
    fn importieren(&mut self, jetzt: f64) {
        let Some(quelle) = datei_dialog(false) else { return };
        let neu = std::fs::read_to_string(&quelle).ok().and_then(|t| config::aus_text(&t));
        let Some(neu) = neu else {
            self.sicherung_meldung = Some(("Das ist keine gültige Quiver-Sicherung.".into(), false));
            self.warnung_um = None;
            return;
        };
        let anzahl = neu.docks.len();
        config::speichere(&neu);
        self.config = neu.clone();
        self.gespeichert = neu;
        self.auswahl = 0;
        self.icons_fuer = None; // Vorschau-Icons neu laden
        dock_benachrichtigen();
        self.gespeichert_melden(jetzt);
        self.sicherung_meldung = Some((format!("Wiederhergestellt: {anzahl} Dock(s)"), true));
    }

    /// Gespeichert wird sofort (das Dock zeigt Änderungen ja live) — die Meldung dazu kommt aber
    /// erst, wenn du kurz Ruhe gibst. Sonst würde sie beim Schieben eines Reglers bei jedem
    /// Millimeter neu aufploppen.
    fn gespeichert_melden(&mut self, jetzt: f64) {
        let dauer = 1.3 + 0.4; // so lange ist die Meldung insgesamt zu sehen (siehe unten)
        match self.gespeichert_um {
            // Meldung ist noch zu sehen → einfach stehen lassen und verlängern (kein neues Einblenden)
            Some(t) if jetzt - t < dauer as f64 => self.gespeichert_um = Some(jetzt - 0.15),
            // sonst: merken und später melden
            _ => self.zuletzt_geaendert = Some(jetzt),
        }
    }

    /// "✓ Gespeichert" unten rechts — blendet ein und wieder aus
    fn speicher_meldung(&mut self, ui: &mut egui::Ui, inhalt: Rect) {
        // Wartende Meldung: erst zeigen, wenn die Maus losgelassen ist und 0,6 s nichts passiert
        const RUHE: f64 = 0.6;
        if let Some(t) = self.zuletzt_geaendert {
            let jetzt = ui.input(|i| i.time);
            let maus_unten = ui.input(|i| i.pointer.any_down());
            if maus_unten {
                self.zuletzt_geaendert = Some(jetzt); // Regler wird noch gezogen → weiter warten
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(RUHE));
            } else if jetzt - t >= RUHE {
                self.zuletzt_geaendert = None;
                self.gespeichert_um = Some(jetzt);
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(RUHE - (jetzt - t)));
            }
        }
        // Warnung hat Vorrang (rot), sonst "Gespeichert" (grün)
        let warnung_aktiv = self.warnung_um.is_some_and(|t| ui.input(|i| i.time) - t < 2.2);
        if warnung_aktiv {
            self.meldung(ui, inhalt, self.warnung_um.unwrap(), "Würde ein anderes Dock überdecken", o::ROT, 2.2, false);
        } else if let Some(zeit) = self.gespeichert_um {
            self.meldung(ui, inhalt, zeit, "Gespeichert", Color32::from_rgb(34, 160, 100), 1.3, true);
        }
    }

    /// Kleine Meldung unten rechts, die ein- und wieder ausblendet
    #[allow(clippy::too_many_arguments)]
    fn meldung(&self, ui: &mut egui::Ui, inhalt: Rect, zeit: f64, text: &str, farbe: Color32, dauer: f32, haken: bool) {
        let dauer_voll = dauer;
        let alter = (ui.input(|i| i.time) - zeit) as f32;
        let sichtbar = if alter < 0.15 {
            alter / 0.15
        } else if alter < dauer_voll {
            1.0
        } else {
            1.0 - ((alter - dauer_voll) / 0.4)
        };
        if sichtbar <= 0.0 {
            return;
        }
        ui.ctx().request_repaint(); // weiter malen, bis die Meldung weg ist

        let t = egui::emath::easing::cubic_out(sichtbar.clamp(0.0, 1.0));
        let schrift = egui::FontId::proportional(13.5);
        let text_breite = ui.painter().layout_no_wrap(text.to_string(), schrift.clone(), Color32::WHITE).size().x;
        let breite = text_breite + if haken { 58.0 } else { 36.0 };
        let rect = Rect::from_min_size(
            Pos2::new(inhalt.right() - breite, inhalt.bottom() - 40.0 + (1.0 - t) * 10.0),
            Vec2::new(breite, 32.0),
        );
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(16), o::deckkraft(farbe, 0.95 * t));
        let weiss = o::deckkraft(Color32::WHITE, t);
        if haken {
            let h = rect.left_center() + Vec2::new(22.0, 0.0);
            let strich = Stroke::new(2.0, weiss);
            p.line_segment([h + Vec2::new(-5.0, 0.0), h + Vec2::new(-1.5, 3.5)], strich);
            p.line_segment([h + Vec2::new(-1.5, 3.5), h + Vec2::new(5.0, -4.0)], strich);
        }
        let mitte = rect.center() + Vec2::new(if haken { 11.0 } else { 0.0 }, 0.0);
        p.text(mitte, egui::Align2::CENTER_CENTER, text, schrift, weiss);
    }
}

impl eframe::App for EinstellungsApp {
    // Fensterhintergrund komplett durchsichtig — wir malen unseren eigenen (mit runden Ecken)
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    // Wird nur aufgerufen, wenn sich etwas tut (Maus, Tastatur, Animation) — sonst 0 % CPU.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let fenster = ui.max_rect();
        self.maximiert = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        self.fenster_hoehe = fenster.height();
        let ecke = if self.maximiert { 0 } else { 16 };

        // Wieder ins Fenster geklickt? Dann Lage + Apps frisch laden — vielleicht hast du
        // inzwischen ein Dock mit der Maus verschoben oder Apps reingezogen.
        let fokus = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if fokus && !self.hatte_fokus {
            let platte = config::lade();
            let mut apps_anders = false;
            for (dock, alt) in self.config.docks.iter_mut().zip(self.gespeichert.docks.iter_mut()) {
                if let Some(d) = platte.docks.iter().find(|d| d.id == dock.id) {
                    apps_anders |= dock.apps != d.apps;
                    for ziel in [&mut *dock, &mut *alt] {
                        ziel.position = d.position;
                        ziel.einstellungen.abstand_unten = d.einstellungen.abstand_unten;
                        ziel.apps = d.apps.clone();
                    }
                }
            }
            if apps_anders {
                self.icons_fuer = None; // Vorschau-Icons nur neu laden, wenn sich Apps geändert haben
            }
        }
        self.hatte_fokus = fokus;
        let vorher = self.config.clone();

        // Beim Öffnen sanft einblenden
        let ein = self.einblenden.zu(&ctx, 1.0, 9.0);
        ui.multiply_opacity(ein);

        // Fensterhintergrund mit runden Ecken
        ui.painter().rect_filled(fenster, CornerRadius::same(ecke), o::HINTERGRUND);
        ui.painter().rect_stroke(fenster, CornerRadius::same(ecke), Stroke::new(1.0, Color32::from_rgb(40, 43, 56)), StrokeKind::Inside);

        let leiste = Rect::from_min_size(fenster.min, Vec2::new(SEITENLEISTE_BREITE, fenster.height()));
        self.seitenleiste(ui, leiste);
        self.titelleiste(ui, fenster);

        // Inhalt rechts — gleitet beim Seitenwechsel von rechts rein
        let t = self.seitenwechsel.zu(&ctx, 1.0, 12.0);
        // Auf breiten Bildschirmen nicht endlos breit werden: höchstens 1000 px, mittig
        let links = leiste.right() + 30.0;
        let rechts = fenster.right() - 16.0;
        let ueber = ((rechts - links) - 1000.0).max(0.0) / 2.0;
        let inhalt = Rect::from_min_max(
            Pos2::new(links + ueber + (1.0 - t) * 18.0, fenster.top() + 22.0),
            Pos2::new(rechts - ueber + (1.0 - t) * 18.0, fenster.bottom() - 16.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(inhalt), |ui| {
            ui.multiply_opacity(t);
            // rechts etwas Platz lassen (Fensterknöpfe oben, Scrollbalken unten)
            let rand_rechts = egui::Margin { right: 14, ..Default::default() };

            match self.seite {
                Seite::Dock => {
                    // Fester Teil: Kopf, Vorschau, Reiter — darunter scrollt nur der Inhalt
                    // Rechts Platz lassen für Update-Schild + Fensterknöpfe (die liegen auf gleicher Höhe)
                    let frei = (ui.max_rect().right() - self.titel_links + 12.0).clamp(0.0, 500.0);
                    let breite = (ui.available_width() - frei).max(220.0);
                    ui.allocate_ui(Vec2::new(breite, 0.0), |ui| self.dock_kopf(ui));
                    egui::Frame::new().inner_margin(rand_rechts).show(ui, |ui| {
                        self.vorschau(ui);
                        let namen: Vec<&str> = Reiter::ALLE.iter().map(|r| r.name()).collect();
                        let jetzt = Reiter::ALLE.iter().position(|r| *r == self.reiter).unwrap_or(0);
                        if let Some(neu) = o::reiter(ui, egui::Id::unique("reiter"), &namen, jetzt) {
                            self.reiter = Reiter::ALLE[neu];
                            self.reiterwechsel.setze(0.0);
                        }
                    });
                    ui.add_space(14.0);
                    let r = self.reiterwechsel.zu(&ctx, 1.0, 14.0);
                    egui::ScrollArea::vertical().auto_shrink(false).id_salt(("inhalt", self.reiter as u8)).show(ui, |ui| {
                        ui.multiply_opacity(r);
                        egui::Frame::new().inner_margin(rand_rechts).show(ui, |ui| match self.reiter {
                            Reiter::Platz => self.reiter_platz(ui),
                            Reiter::Groesse => self.reiter_groesse(ui),
                            Reiter::Look => self.reiter_look(ui),
                            Reiter::Verhalten => self.reiter_verhalten(ui),
                        });
                    });
                }
                Seite::Allgemein => {
                    ui.label(egui::RichText::new("Allgemein").heading().strong());
                    ui.label(egui::RichText::new("Gilt für alle Docks").color(o::TEXT_LEISE));
                    ui.add_space(14.0);
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        egui::Frame::new().inner_margin(rand_rechts).show(ui, |ui| self.seite_allgemein(ui));
                    });
                }
            }
        });

        // Hat sich etwas geändert? Dann speichern + Dock benachrichtigen.
        // Anderes Dock gewählt? Dann dessen Icons für die Vorschau laden.
        let gewaehlt_id = self.dock().id;
        if self.icons_fuer != Some(gewaehlt_id) {
            self.lade_icons(&ctx);
        }
        // Würde die Änderung ein Dock über ein anderes schieben? Dann rückgängig machen.
        if self.config != vorher && lage::config_ueberlappt(&self.config) && !lage::config_ueberlappt(&vorher) {
            self.config = vorher;
            self.warnung_um = Some(ctx.input(|i| i.time));
        }
        if self.config != self.gespeichert {
            self.speichern(&ctx);
        }
        let inhalt_ganz = Rect::from_min_max(Pos2::new(leiste.right() + 30.0, fenster.top()), fenster.max - Vec2::new(30.0, 16.0));
        self.speicher_meldung(ui, inhalt_ganz);
        if !self.maximiert {
            groesse_aendern_griffe(ui, fenster);
        }
    }
}

/// Unsichtbare Griffe an den Rändern und Ecken: dort lässt sich die Fenstergröße ziehen
/// (wir haben keinen normalen Windows-Rahmen, darum machen wir das selbst)
fn groesse_aendern_griffe(ui: &mut egui::Ui, f: Rect) {
    use egui::{CursorIcon as C, ResizeDirection as R};
    let d = 6.0; // so breit ist der Griff
    let e = 14.0; // Ecken etwas größer, damit man sie leicht trifft
    let griffe = [
        (Rect::from_min_max(Pos2::new(f.left() + e, f.top()), Pos2::new(f.right() - e, f.top() + d)), R::North, C::ResizeVertical),
        (Rect::from_min_max(Pos2::new(f.left() + e, f.bottom() - d), Pos2::new(f.right() - e, f.bottom())), R::South, C::ResizeVertical),
        (Rect::from_min_max(Pos2::new(f.left(), f.top() + e), Pos2::new(f.left() + d, f.bottom() - e)), R::West, C::ResizeHorizontal),
        (Rect::from_min_max(Pos2::new(f.right() - d, f.top() + e), Pos2::new(f.right(), f.bottom() - e)), R::East, C::ResizeHorizontal),
        (Rect::from_min_size(f.left_top(), Vec2::splat(e)), R::NorthWest, C::ResizeNwSe),
        (Rect::from_min_size(Pos2::new(f.right() - e, f.top()), Vec2::splat(e)), R::NorthEast, C::ResizeNeSw),
        (Rect::from_min_size(Pos2::new(f.left(), f.bottom() - e), Vec2::splat(e)), R::SouthWest, C::ResizeNeSw),
        (Rect::from_min_size(f.right_bottom() - Vec2::splat(e), Vec2::splat(e)), R::SouthEast, C::ResizeNwSe),
    ];
    for (i, (rect, richtung, zeiger)) in griffe.into_iter().enumerate() {
        let a = ui.interact(rect, egui::Id::unique(("groesse", i)), Sense::drag()).on_hover_cursor(zeiger);
        if a.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(richtung));
        }
    }
}

/// Kurzbeschreibung, wo ein Dock sitzt: "Unten" bzw. "Unten · Bildschirm 2"
fn ort_text(d: &DockConfig, schirme: &[lage::Bildschirm]) -> String {
    if schirme.len() > 1 {
        let schirm = lage::aufloesen(schirme, &d.bildschirm);
        let nummer = schirme.iter().position(|b| b.name == schirm.name).unwrap_or(0) + 1;
        format!("{} · Bildschirm {nummer}", d.kante.name())
    } else {
        d.kante.name().to_string()
    }
}

/// Für die Klick-Kennung eines Leisten-Eintrags
fn eintrag_schluessel(e: Eintrag) -> (u8, usize) {
    match e {
        Eintrag::Dock(i) => (0, i),
        Eintrag::Neu => (1, 0),
        Eintrag::Allgemein => (2, 0),
    }
}

/// Mini-Bildschirm mit einem Balken an der Kante, an der das Dock sitzt
fn kante_symbol(p: &egui::Painter, kante: Kante, mitte: Pos2, farbe: Color32) {
    let schirm = Rect::from_center_size(mitte, Vec2::new(20.0, 15.0));
    p.rect_stroke(schirm, CornerRadius::same(3), Stroke::new(1.4, o::deckkraft(farbe, 0.7)), StrokeKind::Middle);
    let balken = match kante {
        Kante::Unten => Rect::from_center_size(Pos2::new(mitte.x, schirm.bottom() - 3.0), Vec2::new(11.0, 3.0)),
        Kante::Oben => Rect::from_center_size(Pos2::new(mitte.x, schirm.top() + 3.0), Vec2::new(11.0, 3.0)),
        Kante::Links => Rect::from_center_size(Pos2::new(schirm.left() + 3.0, mitte.y), Vec2::new(3.0, 8.0)),
        Kante::Rechts => Rect::from_center_size(Pos2::new(schirm.right() - 3.0, mitte.y), Vec2::new(3.0, 8.0)),
    };
    p.rect_filled(balken, CornerRadius::same(1), farbe);
}

fn plus_symbol(p: &egui::Painter, mitte: Pos2, farbe: Color32) {
    let strich = Stroke::new(1.6, farbe);
    p.circle_stroke(mitte, 8.5, Stroke::new(1.2, o::deckkraft(farbe, 0.6)));
    p.line_segment([mitte + Vec2::new(-4.0, 0.0), mitte + Vec2::new(4.0, 0.0)], strich);
    p.line_segment([mitte + Vec2::new(0.0, -4.0), mitte + Vec2::new(0.0, 4.0)], strich);
}

fn zahnrad_symbol(p: &egui::Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte, 4.2, Stroke::new(1.6, farbe));
    for i in 0..8 {
        let winkel = i as f32 * std::f32::consts::TAU / 8.0;
        let richtung = Vec2::new(winkel.cos(), winkel.sin());
        p.line_segment([mitte + richtung * 5.8, mitte + richtung * 8.4], Stroke::new(2.2, farbe));
    }
}

// ═══════════════════════════════════════════════════════════════
//  Kleiner Dialog: App umbenennen  ("quiver.exe --umbenennen <dock> <pfad>")
// ═══════════════════════════════════════════════════════════════

/// Öffnet ein kleines Fenster zum Umbenennen einer App im Dock.
pub fn umbenennen(dock_id: u32, pfad: String) {
    let config = config::lade();
    let Some(alt) = config
        .docks
        .iter()
        .find(|d| d.id == dock_id)
        .and_then(|d| d.apps.iter().find(|a| a.pfad == pfad))
        .map(|a| a.name.clone())
    else {
        return;
    };

    let optionen = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITEL_UMBENENNEN)
            .with_inner_size([440.0, 232.0])
            .with_resizable(false)
            .with_icon(o::fenster_icon())
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITEL_UMBENENNEN,
        optionen,
        Box::new(move |cc| {
            o::stil_setzen(&cc.egui_ctx);
            let mut einblenden = Weich::default();
            einblenden.setze(0.0);
            Ok(Box::new(UmbenennenApp { dock_id, pfad, name: alt, fokus: false, einblenden }))
        }),
    );
}

struct UmbenennenApp {
    dock_id: u32,
    pfad: String,
    name: String,
    fokus: bool,
    einblenden: Weich,
}

impl UmbenennenApp {
    fn speichern(&self) {
        let mut config = config::lade();
        if let Some(app) = config
            .docks
            .iter_mut()
            .find(|d| d.id == self.dock_id)
            .and_then(|d| d.apps.iter_mut().find(|a| a.pfad == self.pfad))
        {
            app.name = self.name.trim().to_string();
            config::speichere(&config);
            unsafe {
                let klasse: Vec<u16> = STEUER_KLASSE.encode_utf16().chain(std::iter::once(0)).collect();
                let steuer = FindWindowW(klasse.as_ptr(), null());
                if !steuer.is_null() {
                    PostMessageW(steuer, WM_CONFIG_NEU, 0, 0);
                }
            }
        }
    }
}

impl eframe::App for UmbenennenApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let fenster = ui.max_rect();
        let ein = self.einblenden.zu(&ctx, 1.0, 10.0);
        ui.multiply_opacity(ein);

        ui.painter().rect_filled(fenster, CornerRadius::same(16), o::HINTERGRUND);
        ui.painter().rect_stroke(fenster, CornerRadius::same(16), Stroke::new(1.0, Color32::from_rgb(40, 43, 56)), StrokeKind::Inside);

        // Ganzes Fenster zum Verschieben anfassbar (außer Eingabefeld/Knöpfe)
        let griff = ui.interact(fenster, egui::Id::unique("umbenennen_griff"), Sense::drag());
        if griff.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let inhalt = fenster.shrink2(Vec2::new(24.0, 20.0));
        let mut speichern = false;
        let mut abbrechen = ui.input(|i| i.key_pressed(egui::Key::Escape));

        ui.scope_builder(egui::UiBuilder::new().max_rect(inhalt), |ui| {
            ui.label(egui::RichText::new("Umbenennen").font(o::fett(20.0)));
            ui.label(egui::RichText::new("So heißt die App im Namensschild.").color(o::TEXT_LEISE));
            ui.add_space(12.0);

            let feld = egui::Frame::new()
                .fill(Color32::from_rgb(20, 21, 28))
                .stroke(Stroke::new(1.0, o::AKZENT))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .char_limit(40)
                            .font(egui::FontId::proportional(15.0)),
                    )
                })
                .inner;
            if !self.fokus {
                feld.request_focus();
                self.fokus = true;
            }
            if feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                speichern = true;
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if o::knopf(ui, "Speichern", o::AKZENT).clicked() {
                        speichern = true;
                    }
                    if o::knopf(ui, "Abbrechen", o::TEXT_LEISE).clicked() {
                        abbrechen = true;
                    }
                });
            });
        });

        if speichern && !self.name.trim().is_empty() {
            self.speichern();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if abbrechen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Quiver Bescheid sagen: "Config hat sich geändert, neu laden"
fn dock_benachrichtigen() {
    unsafe {
        let klasse: Vec<u16> = STEUER_KLASSE.encode_utf16().chain(std::iter::once(0)).collect();
        let steuer = FindWindowW(klasse.as_ptr(), null());
        if !steuer.is_null() {
            PostMessageW(steuer, WM_CONFIG_NEU, 0, 0);
        }
    }
}

/// Windows-Dialog "Speichern unter" (speichern = true) bzw. "Öffnen" für Sicherungsdateien
fn datei_dialog(speichern: bool) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let breit = |t: &str| t.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let mut puffer = [0u16; 1024];
    if speichern {
        for (z, c) in puffer.iter_mut().zip("Quiver-Sicherung.toml".encode_utf16()) {
            *z = c;
        }
    }
    let filter: Vec<u16> = "Quiver-Sicherung (*.toml)\0*.toml\0Alle Dateien\0*.*\0\0".encode_utf16().collect();
    let titel = breit(if speichern { "Einstellungen exportieren" } else { "Einstellungen importieren" });
    let endung = breit("toml");
    unsafe {
        let mut d: OPENFILENAMEW = std::mem::zeroed();
        d.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        d.lpstrFilter = filter.as_ptr();
        d.lpstrFile = puffer.as_mut_ptr();
        d.nMaxFile = puffer.len() as u32;
        d.lpstrTitle = titel.as_ptr();
        d.lpstrDefExt = endung.as_ptr();
        d.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | if speichern { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
        let ok = if speichern { GetSaveFileNameW(&mut d) } else { GetOpenFileNameW(&mut d) };
        if ok == 0 {
            return None;
        }
    }
    let laenge = puffer.iter().position(|&z| z == 0).unwrap_or(0);
    (laenge > 0).then(|| String::from_utf16_lossy(&puffer[..laenge]))
}
