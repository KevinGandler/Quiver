// einstellungen/hinweis.rs — kleines Fenster, das beim Start aufgeht ("quiver.exe --hinweis"):
//   - "Was ist neu" nach einem Update
//   - "Quiver ist abgestürzt" mit Knopf zum Melden

use super::bausteine::{self as b, Weich};
use super::thema::{self as t, A2, A3, A5};
use super::{system, TITEL_HINWEIS};
use crate::neuigkeiten::{self, Art, Version};
use crate::sprache::{tr, trf};
use crate::{config, dock};
use eframe::egui::{self, CornerRadius, Sense, Stroke, StrokeKind, Vec2};

enum Inhalt {
    Neues(&'static [Version]),
    Absturz(String),
}

/// Fenster öffnen und warten, bis es zu ist
pub fn hinweis() {
    let config = config::lade(); // stellt auch die Sprache ein
    let absturz = crate::absturz_datei();
    let inhalt = if let Ok(text) = std::fs::read_to_string(&absturz) {
        let _ = std::fs::remove_file(&absturz); // nur einmal fragen
        Inhalt::Absturz(text)
    } else {
        let neues = neuigkeiten::ungesehen();
        neuigkeiten::gesehen_merken();
        Inhalt::Neues(neues)
    };
    let groesse = match inhalt {
        Inhalt::Neues(_) => [560.0, 560.0],
        Inhalt::Absturz(_) => [500.0, 270.0],
    };
    let optionen = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITEL_HINWEIS)
            .with_inner_size(groesse)
            .with_resizable(false)
            .with_icon(b::fenster_icon())
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top(),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITEL_HINWEIS,
        optionen,
        Box::new(move |cc| {
            t::stil_setzen(&cc.egui_ctx, &config.allgemein.design);
            let mut einblenden = Weich::default();
            einblenden.setze(0.0);
            Ok(Box::new(HinweisApp { inhalt, einblenden }))
        }),
    );
}

struct HinweisApp {
    inhalt: Inhalt,
    einblenden: Weich,
}

impl eframe::App for HinweisApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let fenster = ui.max_rect();
        let ein = self.einblenden.zu(&ctx, 1.0, 10.0);
        ui.multiply_opacity(ein);
        let rund = CornerRadius::same(t::R_FENSTER);
        t::hintergrund(ui.painter(), fenster, rund, &t::aktuell());
        ui.painter().rect_stroke(fenster, rund, Stroke::new(1.0, t::linie()), StrokeKind::Inside);
        // Überall anfassen und verschieben (außer Knöpfe)
        if ui.interact(fenster, egui::Id::unique("hinweis_griff"), Sense::drag()).drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let mut zu = ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter));
        let innen = fenster.shrink2(Vec2::new(A5, 22.0));
        let knopf_zeile =
            egui::Rect::from_min_max(egui::pos2(innen.left(), innen.bottom() - t::KNOPF_HOEHE), innen.max);
        let oben = egui::Rect::from_min_max(innen.min, egui::pos2(innen.right(), knopf_zeile.top() - A3));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let mut knoepfe = ui.new_child(egui::UiBuilder::new().max_rect(knopf_zeile).layout(layout));
        knoepfe.spacing_mut().item_spacing.x = A2;

        ui.scope_builder(egui::UiBuilder::new().max_rect(oben), |ui| match &self.inhalt {
            Inhalt::Neues(versionen) => {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    b::logo(ui.painter(), r);
                    ui.add_space(A2);
                    ui.vertical(|ui| {
                        let nummer = versionen.first().map_or("", |v| v.nummer.as_str());
                        b::seiten_titel(
                            ui,
                            &trf("Neu in Quiver {version}", &[("version", &nummer)]),
                            tr("Steht auch in den Einstellungen unter „Updates & Info“"),
                        );
                    });
                });
                ui.add_space(A3);
                b::rollbereich(ui, "neues", |ui| {
                    for v in versionen.iter() {
                        let titel = if versionen.len() > 1 { v.nummer.as_str() } else { "" };
                        b::gruppe(ui, titel, |g| g.frei(|ui| punkte_zeigen(ui, v)));
                    }
                });
                if b::knopf(&mut knoepfe, tr("Alles klar"), b::Art::Primaer).clicked() {
                    zu = true;
                }
                if b::knopf(&mut knoepfe, tr("Einstellungen öffnen"), b::Art::Normal).clicked() {
                    dock::oeffne_einstellungen();
                    zu = true;
                }
            }
            Inhalt::Absturz(text) => {
                b::seiten_titel(ui, tr("Quiver ist abgestürzt"), tr("Das tut mir leid. Jetzt läuft es wieder."));
                ui.add_space(A3);
                b::hinweis(
                    ui,
                    tr("Magst du den Fehler melden? Dann öffnet sich GitHub mit dem fertigen Text — abschicken musst du ihn selbst. Nichts wird automatisch gesendet."),
                    t::text_2(),
                );
                ui.add_space(A2);
                ui.add(egui::Label::new(egui::RichText::new(text.trim()).size(t::S_KLEIN).color(t::text_3())).truncate());
                if b::knopf(&mut knoepfe, tr("Fehler melden"), b::Art::Primaer).clicked() {
                    system::webseite_oeffnen(&melde_adresse(text));
                    zu = true;
                }
                if b::knopf(&mut knoepfe, tr("Protokoll öffnen"), b::Art::Normal).clicked() {
                    system::webseite_oeffnen(&config::config_pfad().with_file_name("absturz.log").to_string_lossy());
                }
                if b::knopf(&mut knoepfe, tr("Schließen"), b::Art::Normal).clicked() {
                    zu = true;
                }
            }
        });
        if zu {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Die Punkte einer Version: "Neu", "Besser" oder "Behoben" + Text
pub(super) fn punkte_zeigen(ui: &mut egui::Ui, v: &Version) {
    let name = |art: Art| match art {
        Art::Neu => (tr("Neu"), t::akzent()),
        Art::Besser => (tr("Besser"), t::text()),
        Art::Behoben => (tr("Behoben"), t::gruen()),
    };
    let breite =
        |ui: &egui::Ui, text: &str| ui.painter().layout_no_wrap(text.into(), t::fett(12.0), t::text()).size().x;
    let spalte = [Art::Neu, Art::Besser, Art::Behoben].map(|a| breite(ui, name(a).0)).into_iter().fold(0.0, f32::max);
    for p in &v.punkte {
        let (art, farbe) = name(p.art);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = A3;
            let (r, _) = ui.allocate_exact_size(Vec2::new(spalte, 18.0), Sense::hover());
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, art, t::fett(12.0), farbe);
            ui.add(egui::Label::new(egui::RichText::new(p.text()).size(13.5).color(t::text())).wrap());
        });
    }
}

/// Neues Issue auf GitHub mit ausgefüllten Feldern (.github/ISSUE_TEMPLATE/bug_report.yml)
fn melde_adresse(absturz: &str) -> String {
    let kodiert = |text: &str| -> String {
        text.bytes()
            .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect()
    };
    let text: String = absturz.trim().chars().take(1500).collect();
    format!(
        "https://github.com/{}/issues/new?template=bug_report.yml&version={}&was={}",
        crate::update::REPO,
        kodiert(env!("CARGO_PKG_VERSION")),
        kodiert(&text)
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn melden_nur_harmlose_zeichen() {
        let a = super::melde_adresse("panicked at src\\a.rs:3 & \"ü\"\n");
        assert!(a.ends_with("&was=panicked%20at%20src%5Ca%2Ers%3A3%20%26%20%22%C3%BC%22"), "{a}");
    }
}
