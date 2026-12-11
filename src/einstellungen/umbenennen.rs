// einstellungen/umbenennen.rs — kleiner Dialog: App umbenennen ("quiver.exe --umbenennen <dock> <pfad>")

use super::bausteine::{self as b, Weich};
use super::thema::{self as t, A2, A3, A5};
use super::{system, TITEL_UMBENENNEN};
use crate::config;
use crate::sprache::tr;
use eframe::egui::{self, CornerRadius, Sense, Stroke, StrokeKind, Vec2};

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
            .with_inner_size([420.0, 214.0])
            .with_resizable(false)
            .with_icon(b::fenster_icon())
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITEL_UMBENENNEN,
        optionen,
        Box::new(move |cc| {
            t::stil_setzen(&cc.egui_ctx);
            let mut einblenden = Weich::default();
            einblenden.setze(0.0);
            Ok(Box::new(UmbenennenApp {
                dock_id,
                pfad,
                name: alt,
                fokus: false,
                einblenden,
                datei: false,
                fehler: None,
            }))
        }),
    );
}

/// Dialog zum Umbenennen einer Datei (Rechtsklick im Ordner-Stapel)
pub fn datei_umbenennen(pfad: String) {
    let Some(alt) = std::path::Path::new(&pfad).file_name().map(|n| n.to_string_lossy().into_owned()) else { return };
    let optionen = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITEL_UMBENENNEN)
            .with_inner_size([420.0, 234.0])
            .with_resizable(false)
            .with_icon(b::fenster_icon())
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITEL_UMBENENNEN,
        optionen,
        Box::new(move |cc| {
            t::stil_setzen(&cc.egui_ctx);
            let mut einblenden = Weich::default();
            einblenden.setze(0.0);
            Ok(Box::new(UmbenennenApp {
                dock_id: 0,
                pfad,
                name: alt,
                fokus: false,
                einblenden,
                datei: true,
                fehler: None,
            }))
        }),
    );
}

struct UmbenennenApp {
    dock_id: u32,
    pfad: String,
    name: String,
    fokus: bool,
    einblenden: Weich,
    datei: bool,                  // eine Datei umbenennen statt eine App im Dock
    fehler: Option<&'static str>, // Umbenennen der Datei ging nicht
}

impl UmbenennenApp {
    /// Datei umbenennen. `false` = ging nicht (Fehler steht in `self.fehler`)
    fn datei_speichern(&mut self) -> bool {
        let alt = std::path::Path::new(&self.pfad);
        let name = self.name.trim();
        if name.contains(['\\', '/', ':']) {
            self.fehler = Some(tr("Diese Zeichen gehen im Namen nicht: / :"));
            return false;
        }
        let neu = alt.with_file_name(name);
        if neu == alt {
            return true;
        }
        // std::fs::rename würde eine vorhandene Datei überschreiben — das nie
        if neu.exists() {
            self.fehler = Some(tr("Diesen Namen gibt es in dem Ordner schon"));
            return false;
        }
        if std::fs::rename(alt, &neu).is_err() {
            self.fehler = Some(tr("Umbenennen hat nicht geklappt"));
            return false;
        }
        true
    }

    fn speichern(&self) {
        let Some(mut config) = config::lade_vorhanden() else { return };
        if let Some(app) = config
            .docks
            .iter_mut()
            .find(|d| d.id == self.dock_id)
            .and_then(|d| d.apps.iter_mut().find(|a| a.pfad == self.pfad))
        {
            app.name = self.name.trim().to_string();
            config::speichere(&config);
            system::dock_benachrichtigen();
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

        let rund = CornerRadius::same(t::R_FENSTER);
        ui.painter().rect_filled(fenster, rund, t::FENSTER);
        ui.painter().rect_stroke(fenster, rund, Stroke::new(1.0, t::LINIE), StrokeKind::Inside);

        // Ganzes Fenster zum Verschieben anfassbar (außer Eingabefeld/Knöpfe)
        let griff = ui.interact(fenster, egui::Id::unique("umbenennen_griff"), Sense::drag());
        if griff.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let inhalt = fenster.shrink2(Vec2::new(A5, 20.0));
        let mut speichern = false;
        let mut abbrechen = ui.input(|i| i.key_pressed(egui::Key::Escape));

        ui.scope_builder(egui::UiBuilder::new().max_rect(inhalt), |ui| {
            let erklaerung =
                if self.datei { tr("Neuer Name der Datei.") } else { tr("So heißt die App im Namensschild.") };
            b::seiten_titel(ui, tr("Umbenennen"), erklaerung);
            ui.add_space(A3 + 2.0);
            let feld = b::textfeld(ui, &mut self.name, 40, ui.available_width());
            if !self.fokus {
                feld.request_focus();
                self.fokus = true;
            }
            if feld.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                speichern = true;
            }
            if let Some(fehler) = self.fehler {
                ui.add_space(A2);
                ui.label(egui::RichText::new(fehler).color(t::ROT));
            }
            ui.add_space(A5 - A2);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let leer = self.name.trim().is_empty();
                ui.add_enabled_ui(!leer, |ui| {
                    if b::knopf(ui, tr("Speichern"), b::Art::Primaer).clicked() {
                        speichern = true;
                    }
                });
                if b::knopf(ui, tr("Abbrechen"), b::Art::Normal).clicked() {
                    abbrechen = true;
                }
            });
        });

        if speichern && !self.name.trim().is_empty() {
            let fertig = if self.datei {
                self.datei_speichern()
            } else {
                self.speichern();
                true
            };
            if fertig {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if abbrechen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
