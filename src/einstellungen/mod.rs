// einstellungen/mod.rs — das Einstellungsfenster (mit egui).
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

// Die Teile des Fensters (je eine Datei im Ordner einstellungen/)
mod allgemein; // Seite "Allgemein": Start, Updates, Sicherung, Über
mod dock_seite; // Seite eines Docks: Vorschau + Reiter Platz / Größe / Look / Verhalten
mod rahmen; // Titelleiste, Seitenleiste, Größe ändern, kleine Symbole
mod umbenennen; // kleiner Dialog "App umbenennen"

use rahmen::*;
pub use umbenennen::umbenennen;

use crate::autostart;
use crate::config::{self, Config, DockConfig, Einstellungen, Kante};
use crate::dock::{STEUER_KLASSE, WM_CONFIG_NEU};
use crate::icons;
use crate::lage;
use crate::oberflaeche::{self as o, Weich};
use crate::update;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::ptr::null;
use std::sync::{Arc, Mutex};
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
    einblenden: Weich,    // ganzes Fenster beim Öffnen
    markierung_y: Weich,  // die "Pille" in der Seitenleiste ...
    markierung_h: Weich,  // ... und ihre Höhe (Dock-Einträge sind höher)
    reiterwechsel: Weich, // Inhalt blendet beim Reiterwechsel weich ein
    seitenwechsel: Weich, // Inhalt gleitet beim Seitenwechsel rein
    vorschau: VorschauAnim,
    gespeichert_um: Option<f64>,    // seit wann die "Gespeichert"-Meldung zu sehen ist
    zuletzt_geaendert: Option<f64>, // letzte Änderung, für die noch keine Meldung kam
    sicherung_meldung: Option<(String, bool)>, // Ergebnis von Export/Import (Text, ok?)
    warnung_um: Option<f64>,        // für die "Würde ein anderes Dock überdecken"-Meldung
    hatte_fokus: bool,
    maximiert: bool,                                // Fenster gerade maximiert? (dann ohne runde Ecken)
    fenster_hoehe: f32,                             // für die Höhe der Vorschau
    update: Arc<Mutex<Option<update::Stand>>>,      // Ergebnis der Update-Prüfung (None = nie geprüft)
    installation: Arc<Mutex<Option<Installation>>>, // läuft gerade ein automatisches Update?
    titel_links: f32, // linker Rand von Schild + Fensterknöpfen (dort darf der Seitenkopf nicht hin)
    lage_anim: Weich, // Position entlang der Kante in der Vorschau (weich)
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
        if neu.datei.is_none() && neu.setup.is_none() {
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
                let bild =
                    egui::ColorImage::from_rgba_premultiplied([klein.breite as usize, klein.hoehe as usize], &bytes);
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
        let warnung = self.warnung_um.filter(|t| ui.input(|i| i.time) - t < 2.2);
        if let Some(zeit) = warnung {
            self.meldung(ui, inhalt, zeit, "Würde ein anderes Dock überdecken", o::ROT, 2.2, false);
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
        ui.painter().rect_stroke(
            fenster,
            CornerRadius::same(ecke),
            Stroke::new(1.0, Color32::from_rgb(40, 43, 56)),
            StrokeKind::Inside,
        );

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
                    egui::ScrollArea::vertical().auto_shrink(false).id_salt(("inhalt", self.reiter as u8)).show(
                        ui,
                        |ui| {
                            ui.multiply_opacity(r);
                            egui::Frame::new().inner_margin(rand_rechts).show(ui, |ui| match self.reiter {
                                Reiter::Platz => self.reiter_platz(ui),
                                Reiter::Groesse => self.reiter_groesse(ui),
                                Reiter::Look => self.reiter_look(ui),
                                Reiter::Verhalten => self.reiter_verhalten(ui),
                            });
                        },
                    );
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
        let inhalt_ganz =
            Rect::from_min_max(Pos2::new(leiste.right() + 30.0, fenster.top()), fenster.max - Vec2::new(30.0, 16.0));
        self.speicher_meldung(ui, inhalt_ganz);
        if !self.maximiert {
            groesse_aendern_griffe(ui, fenster);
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
        GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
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
