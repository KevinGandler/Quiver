// einstellungen/seite_allgemein.rs — Seite "Allgemein": Start & Bedienung, Sicherung, Erweitert.

use super::bausteine::{self as b, Art};
use super::thema::{self as t, A1, A5};
use super::{system, EinstellungsApp};
use crate::{autostart, config};
use eframe::egui;

impl EinstellungsApp {
    pub(super) fn seite_allgemein(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, "Allgemein", "Gilt für alle Docks");
        ui.add_space(A5 - A1);
        b::rollbereich(ui, "allgemein", |ui| self.allgemein_inhalt(ui));
    }

    fn allgemein_inhalt(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);
        let mut autostart = self.autostart;
        let allgemein = &mut self.config.allgemein;
        b::gruppe(ui, "Start & Bedienung", |g| {
            g.schalter("Mit Windows starten", "Quiver startet automatisch, wenn du dich anmeldest", &mut autostart);
            g.schalter(
                "Strg + Alt + D",
                "Alle Docks mit einem Tastendruck ein- und ausblenden",
                &mut allgemein.tastenkuerzel,
            );
            g.schalter(
                "Klick auf laufende App wechselt zu ihr",
                "Holt ihr Fenster nach vorne, nochmal klicken minimiert — wie die Taskleiste. Aus = startet immer neu",
                &mut allgemein.fenster_wechseln,
            );
            g.schalter(
                "Im Vollbild ausblenden",
                "Docks verschwinden, solange ein Spiel oder Video im Vollbild läuft",
                &mut allgemein.vollbild_ausblenden,
            );
        });
        if autostart != self.autostart {
            // Direkt in die Registry schreiben (gehört nicht in die config.toml)
            if autostart::setzen(autostart) {
                self.autostart = autostart;
                self.gespeichert_melden(jetzt);
            } else {
                self.warnen(jetzt, "Autostart konnte nicht geändert werden");
            }
        }

        let mut import = false;
        let mut export = false;
        let meldung = self.sicherung.clone();
        b::gruppe(ui, "Sicherung", |g| {
            g.zeile(
                "Einstellungen sichern",
                "Alle Docks mit Apps, Looks und Positionen — z. B. für einen neuen PC",
                250.0,
                |ui| {
                    export = b::knopf(ui, "Exportieren …", Art::Normal).clicked();
                    import = b::knopf(ui, "Importieren …", Art::Normal).clicked();
                },
            );
            if let Some((text, gut)) = &meldung {
                g.frei(|ui| b::hinweis(ui, text, if *gut { t::GRUEN } else { t::ROT }));
            }
        });
        if export {
            self.exportieren();
        }
        if import {
            self.importieren(jetzt);
        }

        b::aufklappbar(
            ui,
            egui::Id::unique("allgemein_erweitert"),
            "Erweitert",
            "Einstellungsdatei und Deinstallation",
            |g| {
                let pfad = config::config_pfad();
                g.zeile("Einstellungsdatei", &pfad.display().to_string(), 140.0, |ui| {
                    if b::knopf(ui, "Ordner öffnen", Art::Normal).clicked() {
                        if let Some(ordner) = pfad.parent() {
                            system::ordner_oeffnen(ordner);
                        }
                    }
                });
                g.zeile("Quiver deinstallieren", "Geht auch über Windows-Einstellungen → Apps", 150.0, |ui| {
                    if b::knopf(ui, "Deinstallieren …", Art::Gefahr).clicked() {
                        system::deinstallieren_starten();
                    }
                });
            },
        );
    }

    /// Alles (frisch von der Platte, mit Apps) in eine Datei schreiben
    fn exportieren(&mut self) {
        let Some(ziel) = system::datei_dialog(true) else { return };
        let ergebnis =
            config::lade_vorhanden().and_then(|c| config::als_text(&c)).map(|text| std::fs::write(&ziel, text));
        self.sicherung = Some(match ergebnis {
            Some(Ok(())) => (format!("Gesichert: {ziel}"), true),
            _ => ("Konnte nicht gespeichert werden.".into(), false),
        });
    }

    /// Sicherung einlesen, alles ersetzen und dem Dock Bescheid sagen
    fn importieren(&mut self, jetzt: f64) {
        let Some(quelle) = system::datei_dialog(false) else { return };
        let neu = std::fs::read_to_string(&quelle).ok().and_then(|t| config::aus_text(&t));
        let Some(neu) = neu else {
            self.sicherung = Some(("Das ist keine gültige Quiver-Sicherung.".into(), false));
            return;
        };
        let anzahl = neu.docks.len();
        config::speichere(&neu);
        self.config = neu.clone();
        self.gespeichert = neu;
        self.auswahl = 0;
        system::dock_benachrichtigen();
        self.gespeichert_melden(jetzt);
        self.sicherung = Some((format!("Wiederhergestellt: {anzahl} Dock(s)"), true));
    }
}
