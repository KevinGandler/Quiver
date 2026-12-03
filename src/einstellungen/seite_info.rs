// einstellungen/seite_info.rs — Seite "Updates & Info": Version, Update prüfen/installieren, Über.

use super::bausteine::{self as b, Art};
use super::thema::{self as t, A1, A2, A5};
use super::{system, EinstellungsApp, Installation};
use crate::sprache::{tr, trf};
use crate::update;
use eframe::egui::{self, CornerRadius, Rect, Sense, Vec2};

/// Hier liegt der Quellcode (und die Downloads)
const GITHUB: &str = "https://github.com/KevinGandler/quiver";

impl EinstellungsApp {
    pub(super) fn seite_info(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, tr("Updates & Info"), tr("Version, Updates und alles über Quiver"));
        ui.add_space(A5 - A1);
        b::rollbereich(ui, "info", |ui| self.info_inhalt(ui));
    }

    fn info_inhalt(&mut self, ui: &mut egui::Ui) {
        let stand = self.update_stand();
        let installation = self.installation_stand();
        let mut pruefen = false;
        let mut installieren = None;

        // Status: Logo, Version, Stand der Prüfung, Knöpfe
        let (text, farbe) = match (&stand, &installation) {
            (_, Some(Installation::Laeuft(p))) => {
                (trf("Update wird installiert … {prozent} %", &[("prozent", &format!("{:.0}", p * 100.0))]), t::AKZENT)
            }
            (_, Some(Installation::Fehler(f))) => (trf("Update fehlgeschlagen: {fehler}", &[("fehler", f)]), t::ROT),
            (None, _) => (tr("Noch nicht nach Updates gesucht").to_string(), t::TEXT_2),
            (Some(update::Stand::Pruefe), _) => (tr("Suche nach Updates …").to_string(), t::TEXT_2),
            (Some(update::Stand::Aktuell), _) => (tr("Du hast die neueste Version").to_string(), t::GRUEN),
            (Some(update::Stand::Neu(v)), _) => {
                (trf("Version {version} ist verfügbar", &[("version", &v.version)]), t::AKZENT)
            }
            (Some(update::Stand::Fehler), _) => (tr("GitHub gerade nicht erreichbar").to_string(), t::TEXT_2),
        };
        b::gruppe(ui, "", |g| {
            g.frei(|ui| {
                let schmal = ui.available_width() < 470.0;
                let kopf = |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                        b::logo(ui.painter(), rect);
                        ui.add_space(A2);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add_space(1.0);
                            ui.label(
                                egui::RichText::new(format!("Quiver {}", env!("CARGO_PKG_VERSION")))
                                    .font(t::fett(17.0))
                                    .color(t::TEXT),
                            );
                            ui.add(egui::Label::new(egui::RichText::new(&text).size(t::S_HINWEIS).color(farbe)).wrap());
                        });
                    });
                };
                let knoepfe =
                    |ui: &mut egui::Ui, pruefen: &mut bool, installieren: &mut Option<update::NeueVersion>| {
                        if let Some(update::Stand::Neu(v)) = &stand {
                            if !matches!(installation, Some(Installation::Laeuft(_)))
                                && b::knopf(ui, tr("Jetzt installieren"), Art::Primaer).clicked()
                            {
                                *installieren = Some(v.clone());
                            }
                        }
                        let laeuft = matches!(stand, Some(update::Stand::Pruefe));
                        ui.add_enabled_ui(!laeuft, |ui| {
                            if b::knopf(ui, tr("Jetzt prüfen"), Art::Normal).clicked() {
                                *pruefen = true;
                            }
                        });
                    };
                if schmal {
                    kopf(ui);
                    ui.horizontal(|ui| knoepfe(ui, &mut pruefen, &mut installieren));
                } else {
                    ui.horizontal(|ui| {
                        kopf(ui);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            knoepfe(ui, &mut pruefen, &mut installieren);
                        });
                    });
                }
                // Fortschrittsbalken beim Installieren
                if let Some(Installation::Laeuft(p)) = installation {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(2), t::STEUER);
                    let voll =
                        Rect::from_min_size(rect.min, Vec2::new(rect.width() * p.clamp(0.0, 1.0), rect.height()));
                    ui.painter().rect_filled(voll, CornerRadius::same(2), t::AKZENT);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
            });
        });
        if pruefen {
            self.update_pruefen(ui.ctx());
        }
        if let Some(neu) = installieren {
            self.update_installieren(ui.ctx(), neu);
        }

        b::gruppe(ui, tr("Updates"), |g| {
            g.schalter(
                tr("Automatisch nach Updates suchen"),
                tr("Bei jedem Start von Quiver — ein Update erscheint dann oben rechts"),
                &mut self.config.allgemein.update_pruefen,
            );
        });

        b::gruppe(ui, tr("Über Quiver"), |g| {
            g.frei(|ui| {
                b::hinweis(
                    ui,
                    "Ein schnelles, schlankes Dock für Windows — geschrieben in Rust. Im Leerlauf 0 % CPU; \
                     dieses Fenster belegt nur Speicher, solange es offen ist.",
                    t::TEXT_2,
                );
            });
            g.zeile(tr("Quellcode & Downloads"), "github.com/KevinGandler/quiver", 150.0, |ui| {
                if b::knopf(ui, tr("Auf GitHub öffnen"), Art::Normal).clicked() {
                    system::webseite_oeffnen(GITHUB);
                }
            });
        });
    }
}
