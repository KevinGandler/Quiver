// einstellungen/seite_allgemein.rs — Seite "Allgemein": Start & Bedienung, Sicherung, Erweitert.

use super::bausteine::{self as b, Art};
use super::thema::{self as t, A1, A2, A5};
use super::{system, EinstellungsApp};
use crate::sprache::{tr, trf, SPRACHEN};
use crate::{autostart, config};
use eframe::egui;

impl EinstellungsApp {
    pub(super) fn seite_allgemein(&mut self, ui: &mut egui::Ui) {
        b::seiten_titel(ui, tr("Allgemein"), tr("Gilt für alle Docks"));
        ui.add_space(A5 - A1);
        b::rollbereich(ui, "allgemein", |ui| self.allgemein_inhalt(ui));
    }

    fn allgemein_inhalt(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);

        // ── Sprache ─────────────────────────────────────────
        t::asien_schriften(ui.ctx()); // damit 简体中文 / 日本語 in der Liste lesbar sind
        let mut sprache = self.config.allgemein.sprache.clone();
        b::gruppe(ui, tr("Sprache"), |g| {
            g.frei(|ui| {
                b::hinweis(ui, tr("Automatisch = die Sprache von Windows"), t::TEXT_2);
                if let Some(neu) = sprach_chips(ui, &sprache) {
                    sprache = neu;
                }
            });
        });
        if sprache != self.config.allgemein.sprache {
            crate::sprache::setzen(&sprache);
            self.config.allgemein.sprache = sprache;
            ui.ctx().request_repaint();
        }

        let mut autostart = self.autostart;
        let allgemein = &mut self.config.allgemein;
        b::gruppe(ui, tr("Start & Bedienung"), |g| {
            g.schalter(
                tr("Mit Windows starten"),
                tr("Quiver startet automatisch, wenn du dich anmeldest"),
                &mut autostart,
            );
            g.schalter(
                tr("Strg + Alt + D"),
                tr("Alle Docks mit einem Tastendruck ein- und ausblenden"),
                &mut allgemein.tastenkuerzel,
            );
            g.schalter(
                tr("Klick auf laufende App wechselt zu ihr"),
                tr("Holt ihr Fenster nach vorne, nochmal klicken minimiert — wie die Taskleiste. Aus = startet immer neu"),
                &mut allgemein.fenster_wechseln,
            );
            g.schalter(
                tr("Im Vollbild ausblenden"),
                tr("Docks verschwinden, solange ein Spiel oder Video im Vollbild läuft"),
                &mut allgemein.vollbild_ausblenden,
            );
        });
        if autostart != self.autostart {
            // Direkt in die Registry schreiben (gehört nicht in die config.toml)
            if autostart::setzen(autostart) {
                self.autostart = autostart;
                self.gespeichert_melden(jetzt);
            } else {
                self.warnen(jetzt, tr("Autostart konnte nicht geändert werden"));
            }
        }

        let mut import = false;
        let mut export = false;
        let meldung = self.sicherung.clone();
        b::gruppe(ui, tr("Sicherung"), |g| {
            g.zeile(
                tr("Einstellungen sichern"),
                tr("Alle Docks mit Apps, Looks und Positionen — z. B. für einen neuen PC"),
                250.0,
                |ui| {
                    export = b::knopf(ui, tr("Exportieren …"), Art::Normal).clicked();
                    import = b::knopf(ui, tr("Importieren …"), Art::Normal).clicked();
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
        let anzahl = neu.docks.len();
        config::speichere(&neu);
        self.config = neu.clone();
        self.gespeichert = neu;
        self.auswahl = 0;
        system::dock_benachrichtigen();
        self.gespeichert_melden(jetzt);
        self.sicherung = Some((trf("Wiederhergestellt: {anzahl} Dock(s)", &[("anzahl", &anzahl)]), true));
    }
}

/// Alle Sprachen als Chips (brechen bei schmalem Fenster um). `""` = Automatisch.
/// Gibt das Kürzel der neu gewählten Sprache zurück.
fn sprach_chips(ui: &mut egui::Ui, aktuell: &str) -> Option<String> {
    use eframe::egui::{CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
    let windows = SPRACHEN[crate::sprache::windows_sprache()].name;
    let automatisch = trf("Automatisch ({sprache})", &[("sprache", &windows)]);
    let mut wahl: Vec<(String, &str)> = vec![(automatisch, "")];
    wahl.extend(SPRACHEN.iter().map(|s| (s.name.to_string(), s.code)));

    let schrift = t::normal(13.0);
    let breite = ui.available_width();
    let mut plaetze = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    for (name, _) in &wahl {
        let b = ui.painter().layout_no_wrap(name.clone(), schrift.clone(), t::TEXT).size().x + 26.0;
        if x > 0.0 && x + b > breite {
            x = 0.0;
            y += 30.0 + A2;
        }
        plaetze.push(Rect::from_min_size(Pos2::new(x, y), Vec2::new(b, 30.0)));
        x += b + A2;
    }
    let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, y + 30.0), Sense::hover());
    let mut neu = None;
    for (k, (platz, (name, code))) in plaetze.iter().zip(&wahl).enumerate() {
        let r = platz.translate(rahmen.min.to_vec2());
        let a = ui.interact(r, egui::Id::unique(("sprache", k)), Sense::click());
        let an = *code == aktuell;
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered() && !an);
        let p = ui.painter();
        let grund = if an { t::deckkraft(t::AKZENT, 0.22) } else { t::mische(t::FELD, t::STEUER, 0.5 + 0.5 * h) };
        p.rect_filled(r, CornerRadius::same(t::R_MITTEL), grund);
        let rand = if an { t::AKZENT } else { t::mische(t::LINIE, t::TEXT_3, h) };
        p.rect_stroke(r, CornerRadius::same(t::R_MITTEL), Stroke::new(1.0, rand), StrokeKind::Inside);
        let farbe = if an { t::TEXT } else { t::mische(t::TEXT_2, t::TEXT, h) };
        p.text(r.center(), egui::Align2::CENTER_CENTER, name, schrift.clone(), farbe);
        if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !an {
            neu = Some(code.to_string());
        }
    }
    neu
}
