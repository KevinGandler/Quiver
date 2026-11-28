// einstellungen/umbenennen.rs — kleiner Dialog: App umbenennen ("quiver.exe --umbenennen <dock> <pfad>")

use super::*;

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
        ui.painter().rect_stroke(
            fenster,
            CornerRadius::same(16),
            Stroke::new(1.0, Color32::from_rgb(40, 43, 56)),
            StrokeKind::Inside,
        );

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
