// einstellungen/seite_allgemein.rs — Seite "Allgemein": Start & Bedienung, Sicherung, Erweitert.

use super::bausteine::{self as b, Art};
use super::thema::{self as t, A1, A2, A5};
use super::{datei_stamm, system, EinstellungsApp};
use crate::sprache::{tr, trf, SPRACHEN};
use crate::{autostart, config, lage};
use eframe::egui;

impl EinstellungsApp {
    pub(super) fn seite_allgemein(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, tr("Allgemein"), tr("Gilt für alle Docks"));
        ui.add_space(A5 - A1);
        b::rollbereich(ui, "allgemein", |ui| self.allgemein_inhalt(ui));
    }

    /// HDR: pro Monitor ein Schalter + Programme, bei denen HDR automatisch angeht
    fn hdr_gruppe(&mut self, ui: &mut egui::Ui, jetzt: f64) {
        // Monitore höchstens jede Sekunde neu lesen (HDR kann auch woanders umgeschaltet werden)
        if jetzt - self.hdr.0 > 1.0 {
            self.hdr = (jetzt, crate::hdr::monitore());
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        let monitore = &self.hdr.1;
        if monitore.is_empty() {
            return; // kein HDR-fähiger Monitor → Gruppe gar nicht zeigen
        }
        let mut umschalten = None;
        let mut hinzufuegen = false;
        let mut weg = None;
        let mut monitor_neu = None;
        let regeln = &self.config.allgemein.hdr_programme;
        // Auswahl pro Regel: "Alle Monitore" + jeder Monitor
        let namen: Vec<&str> =
            std::iter::once(tr("Alle Monitore")).chain(monitore.iter().map(|m| m.name.as_str())).collect();
        b::gruppe(ui, "HDR", |g| {
            for (i, m) in monitore.iter().enumerate() {
                let mut an = m.an;
                if g.schalter(&m.name, "", &mut an) {
                    umschalten = Some((i, an));
                }
            }
        });
        // Programme, bei denen HDR von selbst angeht — zugeklappt, der Kopf zeigt wie viele
        let status = match regeln.len() {
            0 => tr("Startest du eines, geht HDR an — beim Schließen wieder aus").to_string(),
            1 => tr("1 Programm").to_string(),
            n => trf("{anzahl} Programme", &[("anzahl", &n)]),
        };
        b::aufklappbar(ui, egui::Id::unique("hdr_programme"), tr("HDR automatisch für Programme"), &status, |g| {
            for (i, regel) in regeln.iter().enumerate() {
                let name = datei_stamm(&regel.pfad);
                let aktuell = regel
                    .monitor
                    .as_ref()
                    .and_then(|k| monitore.iter().position(|m| &m.kennung == k))
                    .map_or(0, |p| p + 1);
                let breite = if monitore.len() > 1 { b::segmente_breite(g.ui, &namen) + A2 } else { 0.0 };
                g.zeile(&name, "", breite + 110.0, |ui| {
                    // von rechts nach links: Knopf ganz rechts, Monitor-Auswahl davor
                    if b::knopf(ui, tr("Entfernen"), Art::Gefahr).clicked() {
                        weg = Some(i);
                    }
                    if monitore.len() > 1 {
                        ui.add_space(A2);
                        let id = egui::Id::unique(("hdr_regel", i));
                        if let Some(n) = b::segmente(ui, id, &namen, aktuell, &[], "") {
                            monitor_neu = Some((i, n));
                        }
                    }
                });
            }
            g.zeile("", "", 170.0, |ui| hinzufuegen = b::knopf(ui, tr("Programm hinzufügen …"), Art::Normal).clicked());
        });

        if let Some((i, an)) = umschalten {
            if crate::hdr::setzen(&self.hdr.1[i], an) {
                self.hdr.1[i].an = an;
                self.hdr.0 = jetzt + 1.0; // Windows braucht kurz → erst in 2 s wieder lesen
            } else {
                self.warnen(jetzt, tr("HDR konnte nicht umgeschaltet werden"));
            }
        }
        let regeln = &mut self.config.allgemein.hdr_programme;
        if let Some((i, n)) = monitor_neu {
            regeln[i].monitor = n.checked_sub(1).map(|p| self.hdr.1[p].kennung.clone());
        }
        if let Some(i) = weg {
            regeln.remove(i);
        }
        if hinzufuegen {
            if let Some(pfad) = system::waehlen(false) {
                // Verknüpfung → das Programm dahinter (gesucht wird nach der laufenden EXE)
                let pfad = if pfad.to_lowercase().ends_with(".lnk") {
                    crate::laufend::verknuepfung_aufloesen(&pfad).unwrap_or(pfad)
                } else {
                    pfad
                };
                if !regeln.iter().any(|r| r.pfad.eq_ignore_ascii_case(&pfad)) {
                    regeln.push(config::HdrProgramm { pfad, monitor: None });
                }
            }
        }
    }

    pub(super) fn allgemein_inhalt(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);

        t::asien_schriften(ui.ctx()); // damit 简体中文 / 日本語 in der Liste lesbar sind
        let mut sprache = self.config.allgemein.sprache.clone();
        let mut autostart = self.autostart;
        let allgemein = &mut self.config.allgemein;
        // ── Start: Sprache, Autostart, Tastenkürzel ─────────
        b::gruppe(ui, tr("Start"), |g| {
            g.zeile(tr("Sprache"), "", 220.0, |ui| {
                if let Some(neu) = sprach_auswahl(ui, &sprache) {
                    sprache = neu;
                }
            });
            g.schalter(tr("Mit Windows starten"), "", &mut autostart);
            g.schalter(tr("Strg + Alt + D"), tr("Alle Docks ein- und ausblenden"), &mut allgemein.tastenkuerzel);
        });
        // ── Gilt für alle Docks ─────────────────────────────
        b::gruppe(ui, tr("Docks"), |g| {
            g.schalter(
                tr("Klick auf laufende App wechselt zu ihr"),
                tr("Wie die Taskleiste — sonst startet sie immer neu"),
                &mut allgemein.fenster_wechseln,
            );
            g.schalter(tr("Im Vollbild ausblenden"), tr("Bei Spielen und Videos"), &mut allgemein.vollbild_ausblenden);
        });
        if sprache != self.config.allgemein.sprache {
            crate::sprache::setzen(&sprache);
            self.config.allgemein.sprache = sprache;
            ui.ctx().request_repaint();
        }
        if autostart != self.autostart {
            // Direkt in die Registry schreiben (gehört nicht in die config.toml)
            if autostart::setzen(autostart) {
                self.autostart = autostart;
                self.gespeichert_melden(jetzt);
            } else {
                self.warnen(jetzt, tr("Autostart konnte nicht geändert werden"));
            }
        }

        self.hdr_gruppe(ui, jetzt);

        let mut import = false;
        let mut export = false;
        let meldung = self.sicherung.clone();
        b::gruppe(ui, tr("Sicherung"), |g| {
            g.zeile(tr("Einstellungen sichern"), tr("Alle Docks mit Apps und Looks"), 250.0, |ui| {
                export = b::knopf(ui, tr("Exportieren …"), Art::Normal).clicked();
                import = b::knopf(ui, tr("Importieren …"), Art::Normal).clicked();
            });
            if let Some((text, gut)) = &meldung {
                g.frei(|ui| b::hinweis(ui, text, if *gut { t::gruen() } else { t::rot() }));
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
            tr("Erweitert"),
            tr("Einstellungsdatei und Deinstallation"),
            |g| {
                let pfad = config::config_pfad();
                g.zeile(tr("Einstellungsdatei"), &pfad.display().to_string(), 140.0, |ui| {
                    if b::knopf(ui, tr("Ordner öffnen"), Art::Normal).clicked() {
                        if let Some(ordner) = pfad.parent() {
                            system::ordner_oeffnen(ordner);
                        }
                    }
                });
                g.zeile(
                    tr("Quiver deinstallieren"),
                    tr("Geht auch über Windows-Einstellungen → Apps"),
                    150.0,
                    |ui| {
                        if b::knopf(ui, tr("Deinstallieren …"), Art::Gefahr).clicked() {
                            system::deinstallieren_starten();
                        }
                    },
                );
            },
        );
    }

    /// Alles (frisch von der Platte, mit Apps) in eine Datei schreiben
    fn exportieren(&mut self) {
        let Some(ziel) = system::datei_dialog(true) else { return };
        let ergebnis =
            config::lade_vorhanden().and_then(|c| config::als_text(&c)).map(|text| std::fs::write(&ziel, text));
        self.sicherung = Some(match ergebnis {
            Some(Ok(())) => (trf("Gesichert: {ziel}", &[("ziel", &ziel)]), true),
            _ => (tr("Konnte nicht gespeichert werden.").into(), false),
        });
    }

    /// Sicherung einlesen, alles ersetzen und dem Dock Bescheid sagen
    fn importieren(&mut self, jetzt: f64) {
        let Some(quelle) = system::datei_dialog(false) else { return };
        let neu = std::fs::read_to_string(&quelle).ok().and_then(|t| config::aus_text(&t));
        let Some(neu) = neu else {
            self.sicherung = Some((tr("Das ist keine gültige Quiver-Sicherung.").into(), false));
            return;
        };
        if lage::config_ueberlappt(&neu) && !lage::config_ueberlappt(&self.config) {
            self.warnen(jetzt, tr("Würde ein anderes Dock überdecken"));
            return;
        }
        let anzahl = neu.docks.len();
        config::speichere(&neu);
        self.config = neu.clone();
        self.gespeichert = neu;
        self.auswahl = 0;
        self.apps.entfernt = None; // "Rückgängig" würde sonst eine alte App einfügen
        system::dock_benachrichtigen();
        self.gespeichert_melden(jetzt);
        self.sicherung = Some((trf("Wiederhergestellt: {anzahl} Dock(s)", &[("anzahl", &anzahl)]), true));
    }
}

/// Sprache als aufklappbare Liste (statt vieler Knöpfe). `""` = Automatisch.
/// Gibt das Kürzel der neu gewählten Sprache zurück.
fn sprach_auswahl(ui: &mut egui::Ui, aktuell: &str) -> Option<String> {
    let windows = SPRACHEN[crate::sprache::windows_sprache()].name;
    let automatisch = trf("Automatisch ({sprache})", &[("sprache", &windows)]);
    let mut wahl: Vec<(String, &str)> = vec![(automatisch, "")];
    wahl.extend(SPRACHEN.iter().map(|s| (s.name.to_string(), s.code)));
    let gewaehlt = wahl.iter().find(|(_, c)| *c == aktuell).map_or(String::new(), |(n, _)| n.clone());
    let mut neu = None;
    egui::ComboBox::from_id_salt("sprache").selected_text(gewaehlt).width(200.0).height(400.0).show_ui(ui, |ui| {
        for (name, code) in &wahl {
            if ui.selectable_label(*code == aktuell, name.as_str()).clicked() && *code != aktuell {
                neu = Some(code.to_string());
            }
        }
    });
    neu
}
