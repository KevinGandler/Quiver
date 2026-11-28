// einstellungen/allgemein.rs — Seite "Allgemein": Start & Betrieb, Updates, Sicherung (Export/Import), Über.

use super::*;

impl EinstellungsApp {
    pub(super) fn seite_allgemein(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);
        let mut autostart = self.autostart;
        o::karte(ui, "Start & Bedienung", |ui| {
            o::schalter(
                ui,
                "Mit Windows starten",
                "Quiver startet automatisch, wenn du dich anmeldest",
                &mut autostart,
            );
            o::trenner(ui);
            o::schalter(
                ui,
                "Strg + Alt + D",
                "Alle Docks mit einem Tastendruck ein- und ausblenden",
                &mut self.config.allgemein.tastenkuerzel,
            );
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
                Some(update::Stand::Aktuell) => {
                    ("Du hast die neueste Version".to_string(), Color32::from_rgb(90, 200, 140))
                }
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
                ui.label(egui::RichText::new(text).size(12.5).color(if *gut {
                    Color32::from_rgb(90, 200, 140)
                } else {
                    o::ROT
                }));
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
                    ui.label(
                        egui::RichText::new(format!("Version {} · geschrieben in Rust", env!("CARGO_PKG_VERSION")))
                            .color(o::TEXT_LEISE),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Im Leerlauf 0 % CPU — dieses Fenster belegt nur Speicher, solange es offen ist.",
                        )
                        .size(12.0)
                        .color(o::TEXT_LEISE),
                    );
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
                    // Eigener Prozess: fragt nach, beendet Quiver (samt diesem Fenster) und räumt auf.
                    // Installiert → der Uninstaller vom Installer, sonst unser eigener.
                    if let Ok(exe) = std::env::current_exe() {
                        let uninstaller = exe.with_file_name("unins000.exe");
                        if uninstaller.exists() {
                            let _ = std::process::Command::new(uninstaller).spawn();
                        } else {
                            let _ = std::process::Command::new(exe).arg("--deinstallieren").spawn();
                        }
                    }
                }
            });
        });
    }

    /// Alles (frisch von der Platte, mit Apps) in eine Datei schreiben
    pub(super) fn exportieren(&mut self) {
        let Some(ziel) = datei_dialog(true) else { return };
        let ergebnis = config::als_text(&config::lade()).map(|text| std::fs::write(&ziel, text));
        self.sicherung_meldung = Some(match ergebnis {
            Some(Ok(())) => (format!("Gesichert: {ziel}"), true),
            _ => ("Konnte nicht gespeichert werden.".into(), false),
        });
    }

    /// Sicherung einlesen, alles ersetzen und dem Dock Bescheid sagen
    pub(super) fn importieren(&mut self, jetzt: f64) {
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
}
