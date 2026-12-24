// einstellungen/seite_info.rs — Seite "Updates & Info": Version, Update prüfen/installieren, Über.

use super::bausteine::{self as b, Art};
use super::hinweis::punkte_zeigen;
use super::thema::{self as t, A1, A2, A5};
use super::{system, EinstellungsApp, Installation};
use crate::sprache::{tr, trf};
use crate::update;
use eframe::egui::{self, CornerRadius, Rect, Sense, Vec2};

/// Hier liegt der Quellcode (und die Downloads)
const GITHUB: &str = "https://github.com/KevinGandler/quiver";

/// Hier kann man spenden (freiwillig)
const KOFI: &str = "https://ko-fi.com/kevingandler";

impl EinstellungsApp {
    pub(super) fn seite_info(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, tr("Updates & Info"), tr("Version, Updates und alles über Quiver"));
        ui.add_space(A5 - A1);
        b::rollbereich(ui, "info", |ui| self.info_inhalt(ui));
    }

    pub(super) fn info_inhalt(&mut self, ui: &mut egui::Ui) {
        let stand = self.update_stand();
        let installation = self.installation_stand();
        let mut pruefen = false;
        let mut installieren = None;

        // Status: Logo, Version, Stand der Prüfung, Knöpfe
        let (text, farbe) = match (&stand, &installation) {
            (_, Some(Installation::Laeuft(p))) => (
                trf("Update wird installiert … {prozent} %", &[("prozent", &format!("{:.0}", p * 100.0))]),
                t::akzent(),
            ),
            (_, Some(Installation::Fehler(f))) => (trf("Update fehlgeschlagen: {fehler}", &[("fehler", f)]), t::rot()),
            (None, _) => (tr("Noch nicht nach Updates gesucht").to_string(), t::text_2()),
            (Some(update::Stand::Pruefe), _) => (tr("Suche nach Updates …").to_string(), t::text_2()),
            (Some(update::Stand::Aktuell), _) => (tr("Du hast die neueste Version").to_string(), t::gruen()),
            (Some(update::Stand::Neu(v)), _) => {
                (trf("Version {version} ist verfügbar", &[("version", &v.version)]), t::akzent())
            }
            (Some(update::Stand::Fehler), _) => (tr("GitHub gerade nicht erreichbar").to_string(), t::text_2()),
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
                                    .color(t::text()),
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
                    ui.painter().rect_filled(rect, CornerRadius::same(2), t::steuer());
                    let voll =
                        Rect::from_min_size(rect.min, Vec2::new(rect.width() * p.clamp(0.0, 1.0), rect.height()));
                    t::verlauf(ui.painter(), voll, 2, 1.0);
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
                tr("Bei jedem Start"),
                &mut self.config.allgemein.update_pruefen,
            );
        });

        // ── Was ist neu: die neueste Version offen, ältere zum Aufklappen ──
        b::gruppe(ui, tr("Was ist neu"), |g| {
            for (i, v) in crate::neuigkeiten::alle().iter().enumerate() {
                let titel = format!("Quiver {}", v.nummer);
                if i == 0 {
                    g.frei_mit(&titel, |ui| {
                        ui.label(egui::RichText::new(&titel).font(t::fett(t::S_ZEILE)).color(t::text()));
                        punkte_zeigen(ui, v);
                    });
                } else {
                    let id = egui::Id::unique(("neues", &v.nummer));
                    g.klappzeile(id, &titel, "", |g| g.frei_mit(&titel, |ui| punkte_zeigen(ui, v)));
                }
            }
        });

        b::gruppe(ui, tr("Über Quiver"), |g| {
            g.frei(|ui| {
                b::hinweis(
                    ui,
                    tr("Ein schnelles, schlankes Dock für Windows — geschrieben in Rust. Im Leerlauf 0 % CPU; dieses Fenster belegt nur Speicher, solange es offen ist."),
                    t::text_2(),
                );
            });
            g.zeile(tr("Quellcode & Downloads"), "github.com/KevinGandler/quiver", 150.0, |ui| {
                if b::knopf(ui, tr("Auf GitHub öffnen"), Art::Normal).clicked() {
                    system::webseite_oeffnen(GITHUB);
                }
            });
            g.zeile(tr("Quiver unterstützen"), tr("Quiver ist gratis — eine Spende ist freiwillig"), 150.0, |ui| {
                if b::knopf(ui, tr("Auf Ko-fi öffnen"), Art::Normal).clicked() {
                    system::webseite_oeffnen(KOFI);
                }
            });
        });
    }
}
