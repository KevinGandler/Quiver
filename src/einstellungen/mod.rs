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
// Aufbau:
//   thema.rs        Farben, Abstände, Schriftgrößen (alles Aussehen an einer Stelle)
//   bausteine.rs    eigene Bedienelemente (Gruppen, Zeilen, Schalter, Regler ...)
//   symbole.rs      kleine selbst gemalte Symbole
//   rahmen.rs       Fensterrahmen: Titelleiste, Navigation, Meldungen, Größe ändern
//   seite_dock.rs   Seite eines Docks (Kopf, Vorschau, Reiter Platzierung/Aussehen/Verhalten)
//   seite_apps.rs   Reiter "Apps" (Liste der Icons) + "App hinzufügen" aus dem Startmenü
//   seite_allgemein.rs  Start & Bedienung, Sicherung, Erweitert
//   seite_musik.rs  Widgets: Musik-Player, Lautstärke …
//   seite_design.rs Farben des Fensters: Vorlagen + eigene
//   seite_animationen.rs  Animationen + Formen (für alle Docks)
//   seite_info.rs   Updates & Info
//   vorschau.rs     die Live-Vorschau
//   system.rs       alle Windows-Aufrufe
//   umbenennen.rs   kleiner Dialog "App umbenennen"

mod bausteine;
mod rahmen;
mod seite_allgemein;
mod seite_animationen;
mod seite_apps;
mod seite_design;
mod seite_dock;
mod seite_info;
mod seite_musik;
mod suche;
mod symbole;
mod system;
mod thema;
mod umbenennen;
mod vorschau;

pub use umbenennen::{datei_umbenennen, umbenennen};

use crate::config::{self, Config, DockConfig};
use crate::sprache::{tr, trf};
use crate::{autostart, lage, update};
use bausteine::Weich;
use eframe::egui;
use std::sync::{Arc, Mutex};
use thema as t;

/// Fenstertitel — darüber findet das Dock ein schon offenes Einstellungsfenster
pub const TITEL: &str = "Quiver – Einstellungen"; // nicht übersetzt: Quiver findet das Fenster an diesem Titel
/// Titel des kleinen Umbenennen-Fensters (auch darüber schließt das Dock es beim Beenden)
pub const TITEL_UMBENENNEN: &str = "Quiver – Umbenennen"; // nicht übersetzt (siehe oben)

/// Startet das Fenster und wartet, bis es geschlossen wird.
pub fn starte() {
    system::com_starten(); // für die Icons in der Vorschau
    let optionen = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITEL)
            .with_inner_size(t::FENSTER_START)
            .with_min_inner_size(t::FENSTER_MIN)
            .with_resizable(true) // Größe frei ziehbar + Vollbild (Maximieren)
            .with_icon(bausteine::fenster_icon())
            .with_decorations(false) // eigene Titelleiste statt der Windows-Standardleiste
            .with_transparent(true), // damit die runden Fensterecken durchsichtig sind
        ..Default::default()
    };
    let _ = eframe::run_native(
        TITEL,
        optionen,
        Box::new(|cc| {
            // Erst die Config (stellt auch die Sprache ein), dann die Schriften passend dazu
            let app = EinstellungsApp::neu(&cc.egui_ctx);
            t::stil_setzen(&cc.egui_ctx, &app.config.allgemein.design);
            Ok(Box::new(app))
        }),
    );
}

/// Dateiname ohne Endung (geht das nicht, der ganze Pfad)
fn datei_stamm(pfad: &str) -> String {
    std::path::Path::new(pfad).file_stem().map_or_else(|| pfad.to_string(), |n| n.to_string_lossy().into_owned())
}

/// Was rechts angezeigt wird
#[derive(Clone, Copy, PartialEq)]
enum Seite {
    Dock, // welches: `auswahl`
    Allgemein,
    Musik,
    Design,
    Animationen,
    Info,
}

/// Die Reiter auf der Seite eines Docks
#[derive(Clone, Copy, PartialEq)]
enum Reiter {
    Apps,
    Platzierung,
    Aussehen,
    Verhalten,
}

impl Reiter {
    const ALLE: [Reiter; 4] = [Reiter::Apps, Reiter::Platzierung, Reiter::Aussehen, Reiter::Verhalten];

    fn name(self) -> &'static str {
        match self {
            Reiter::Apps => tr("Apps"),
            Reiter::Platzierung => tr("Platzierung"),
            Reiter::Aussehen => tr("Aussehen"),
            Reiter::Verhalten => tr("Verhalten"),
        }
    }
}

/// Stand eines automatischen Updates
#[derive(Clone)]
enum Installation {
    Laeuft(f32), // Fortschritt beim Herunterladen 0..1
    Fehler(String),
}

/// Kleine Meldungen unten rechts ("Gespeichert", Warnungen)
#[derive(Default)]
struct Meldungen {
    gespeichert_um: Option<f64>,    // seit wann "Gespeichert" zu sehen ist
    zuletzt_geaendert: Option<f64>, // letzte Änderung, für die noch keine Meldung kam
    warnung: Option<(f64, String)>, // rote Meldung (seit, Text)
}

struct EinstellungsApp {
    config: Config,      // was gerade im Fenster eingestellt ist (alle Docks)
    gespeichert: Config, // was zuletzt gespeichert wurde
    auswahl: usize,      // welches Dock gerade bearbeitet wird
    seite: Seite,
    reiter: Reiter,
    suche: String,         // Suchfeld oben in der Navigation (leer = keine Suche)
    loeschen: Option<u32>, // Dock, bei dem "Löschen" im Seitenkopf einmal geklickt wurde (zweiter Klick löscht)
    muell: Option<u32>,    // ... dasselbe für den Mülleimer in der Navigation
    autostart: bool,       // steht Quiver im Windows-Autostart?
    vorschau: vorschau::Vorschau,
    apps: seite_apps::Apps,        // Reiter "Apps": Icons, Rückgängig, Startmenü-Auswahl
    design: seite_design::Zustand, // Seite "Design": offener Reiter, Farbwähler
    meldungen: Meldungen,
    sicherung: Option<(String, bool)>,         // Ergebnis von Export/Import (Text, ok?)
    hdr: (f64, Vec<crate::hdr::Monitor>),      // HDR-Monitore (wann zuletzt gelesen, Liste)
    update: Arc<Mutex<Option<update::Stand>>>, // Ergebnis der Update-Prüfung (None = nie geprüft)
    installation: Arc<Mutex<Option<Installation>>>, // läuft gerade ein automatisches Update?

    // Fenster
    hatte_fokus: bool,
    lage_gesetzt: bool, // gemerkte Fensterlage schon angewendet?
    maximiert: bool,
    titel_frei: f32, // bis hierhin ist die Titelleiste frei (rechts davon: Update-Schild, Fensterknöpfe)

    // Animationen
    einblenden: Weich,    // ganzes Fenster beim Öffnen
    seitenwechsel: Weich, // Inhalt gleitet beim Seitenwechsel rein
    reiterwechsel: Weich, // Inhalt blendet beim Reiterwechsel weich ein
    markierung: Weich,    // gewählter Eintrag in der Navigation (gleitet)
}

impl EinstellungsApp {
    fn neu(ctx: &egui::Context) -> Self {
        let config = config::lade();
        let mut app = EinstellungsApp {
            design: seite_design::Zustand::neu(&config.allgemein.design),
            gespeichert: config.clone(),
            config,
            auswahl: 0,
            seite: Seite::Dock,
            reiter: Reiter::Apps,
            suche: String::new(),
            loeschen: None,
            muell: None,
            autostart: autostart::ist_an(),
            vorschau: vorschau::Vorschau::default(),
            apps: seite_apps::Apps::default(),
            meldungen: Meldungen::default(),
            sicherung: None,
            hdr: (f64::NEG_INFINITY, Vec::new()),
            update: Arc::new(Mutex::new(None)),
            installation: Arc::new(Mutex::new(None)),
            hatte_fokus: true,
            lage_gesetzt: false,
            maximiert: false,
            titel_frei: 0.0,
            einblenden: Weich::default(),
            seitenwechsel: Weich::default(),
            reiterwechsel: Weich::default(),
            markierung: Weich::default(),
        };
        app.einblenden.setze(0.0);
        app.seitenwechsel.setze(0.0);
        // Beim Öffnen gleich nach Updates schauen (im Hintergrund, das Fenster wartet nicht darauf)
        if app.config.allgemein.update_pruefen {
            app.update_pruefen(ctx);
        }
        app
    }

    /// Nummer des gewählten Docks (immer gültig, solange es mindestens ein Dock gibt)
    fn index(&self) -> usize {
        self.auswahl.min(self.config.docks.len().saturating_sub(1))
    }

    /// Das gerade gewählte Dock
    fn dock(&mut self) -> &mut DockConfig {
        let i = self.index();
        &mut self.config.docks[i]
    }

    /// Zu einer Seite wechseln (mit kurzer Einblende-Animation)
    fn gehe_zu(&mut self, seite: Seite, auswahl: usize) {
        if self.seite == seite && (seite != Seite::Dock || self.auswahl == auswahl) {
            return;
        }
        self.seite = seite;
        self.auswahl = auswahl;
        self.loeschen = None;
        self.seitenwechsel.setze(0.0);
    }

    /// Dock Nummer `i` löschen (das letzte bleibt immer stehen) und die Auswahl nachziehen
    fn dock_loeschen(&mut self, i: usize) {
        if self.config.docks.len() <= 1 || i >= self.config.docks.len() {
            return;
        }
        let war_gewaehlt = self.auswahl == i && self.seite == Seite::Dock;
        let id = self.config.docks.remove(i).id;
        // neue_id() vergibt die Nummer wieder — ein neues Dock darf nichts davon erben
        let allgemein = &mut self.config.allgemein;
        allgemein.lautstaerke = allgemein.lautstaerke.take().filter(|l| l.dock != id);
        allgemein.player = allgemein.player.take().filter(|p| p.dock != id);
        self.apps.entfernt = self.apps.entfernt.take().filter(|e| e.0 != id);
        self.loeschen = None;
        self.muell = None;
        if self.auswahl > i {
            self.auswahl -= 1; // gewähltes Dock rutscht in der Liste eins nach oben
        }
        self.auswahl = self.index();
        if war_gewaehlt {
            self.seitenwechsel.setze(0.0);
        }
    }

    /// Neues Dock am nächsten freien Platz anlegen (übernimmt den Look des gewählten Docks)
    fn neues_dock(&mut self) {
        let Some((bildschirm, kante)) = self.config.freier_platz() else { return };
        let einstellungen = self.dock().einstellungen.clone();
        let mut neu = DockConfig {
            id: self.config.neue_id(),
            name: trf("Dock {nummer}", &[("nummer", &(self.config.docks.len() + 1))]),
            kante,
            aktiv: true,
            position: 0.5,
            fixiert: true,
            nur_desktop: true,
            auto_ausblenden: false,
            bildschirm,
            einstellungen,
            apps: Vec::new(),
        };
        // Einen Platz suchen, an dem es kein anderes Dock überdeckt
        for versuch in [0.5, 0.25, 0.75, 0.05, 0.95] {
            neu.position = versuch;
            let mut test = self.config.clone();
            test.docks.push(neu.clone());
            if !lage::config_ueberlappt(&test) {
                break;
            }
        }
        self.config.docks.push(neu);
        let neu_index = self.config.docks.len() - 1;
        self.gehe_zu(Seite::Dock, neu_index);
        self.reiter = Reiter::Platzierung;
    }

    // ── Updates ─────────────────────────────────────────────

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

    /// Update automatisch installieren: herunterladen, installieren, Quiver neu starten.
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

    // ── Speichern ───────────────────────────────────────────

    /// Speichert die Docks. Die App-Listen kommen frisch aus der Datei — die verwaltet das Dock
    /// (du ziehst ja dort Apps rein und raus), damit hier nichts Altes drübergeschrieben wird.
    /// Ausnahme: Docks, deren Apps du gerade HIER geändert hast (Reiter "Apps") — die gelten.
    fn speichern(&mut self, ctx: &egui::Context) {
        // (Lässt sich die Datei gerade nicht lesen, behalten wir unsere App-Listen.)
        if let Some(platte) = config::lade_vorhanden() {
            for dock in self.config.docks.iter_mut() {
                let hier_geaendert =
                    self.gespeichert.docks.iter().find(|d| d.id == dock.id).is_some_and(|alt| alt.apps != dock.apps);
                if hier_geaendert {
                    continue;
                }
                if let Some(d) = platte.docks.iter().find(|d| d.id == dock.id) {
                    dock.apps = d.apps.clone();
                }
            }
        }
        config::speichere(&self.config);
        self.gespeichert = self.config.clone();
        self.gespeichert_melden(ctx.input(|i| i.time));
        system::dock_benachrichtigen();
    }

    /// Gespeichert wird sofort (das Dock zeigt Änderungen ja live) — die Meldung dazu kommt aber
    /// erst, wenn du kurz Ruhe gibst. Sonst würde sie beim Schieben eines Reglers dauernd aufploppen.
    fn gespeichert_melden(&mut self, jetzt: f64) {
        let m = &mut self.meldungen;
        match m.gespeichert_um {
            // Meldung ist noch zu sehen → stehen lassen und verlängern (kein neues Einblenden)
            Some(t) if jetzt - t < rahmen::MELDUNG_DAUER => m.gespeichert_um = Some(jetzt - 0.15),
            _ => m.zuletzt_geaendert = Some(jetzt),
        }
    }

    /// Rote Meldung unten rechts
    fn warnen(&mut self, jetzt: f64, text: &str) {
        self.meldungen.warnung = Some((jetzt, text.to_string()));
    }

    /// Wieder ins Fenster geklickt? Dann Lage + Apps frisch von der Platte holen — vielleicht
    /// wurde inzwischen ein Dock mit der Maus verschoben oder es wurden Apps reingezogen.
    fn frisch_von_platte(&mut self) {
        let Some(platte) = config::lade_vorhanden() else { return };
        for (dock, alt) in self.config.docks.iter_mut().zip(self.gespeichert.docks.iter_mut()) {
            if let Some(d) = platte.docks.iter().find(|d| d.id == dock.id) {
                for ziel in [&mut *dock, &mut *alt] {
                    ziel.position = d.position;
                    ziel.einstellungen.abstand_unten = d.einstellungen.abstand_unten;
                    ziel.apps = d.apps.clone();
                }
            }
        }
    }
}

impl EinstellungsApp {
    /// Suchergebnisse: alle Seiten, aber nur die passenden Zeilen (siehe suche.rs)
    fn seite_suche(&mut self, ui: &mut egui::Ui) {
        bausteine::seiten_titel(ui, tr("Suche"), tr("Klick auf eine Überschrift springt dorthin"));
        ui.add_space(thema::A4);
        let gewaehlt = self.auswahl;
        bausteine::rollbereich(ui, "suche", |ui| {
            suche::ort(tr("Allgemein").into(), suche::Sprung::Allgemein);
            ui.push_id("s_allgemein", |ui| self.allgemein_inhalt(ui));
            for i in 0..self.config.docks.len() {
                self.auswahl = i;
                let (id, name) = (self.config.docks[i].id, self.config.docks[i].name.clone());
                for (k, reiter) in Reiter::ALLE.iter().enumerate() {
                    suche::ort(format!("{name} › {}", reiter.name()), suche::Sprung::Dock(i, k as u8));
                    ui.push_id(("s_dock", id, k), |ui| match reiter {
                        Reiter::Apps => self.reiter_apps(ui),
                        Reiter::Platzierung => self.reiter_platzierung(ui),
                        Reiter::Aussehen => self.reiter_aussehen(ui),
                        Reiter::Verhalten => self.reiter_verhalten(ui),
                    });
                }
            }
            self.auswahl = gewaehlt;
            suche::ort(tr("Widgets").into(), suche::Sprung::Musik);
            ui.push_id("s_musik", |ui| self.musik_inhalt(ui));
            suche::ort(tr("Design").into(), suche::Sprung::Design);
            ui.push_id("s_design", |ui| self.design_inhalt(ui));
            suche::ort(tr("Animationen").into(), suche::Sprung::Animationen);
            ui.push_id("s_animationen", |ui| self.animationen_inhalt(ui));
            suche::ort(tr("Updates & Info").into(), suche::Sprung::Info);
            ui.push_id("s_info", |ui| self.info_inhalt(ui));
            if suche::treffer() == 0 {
                bausteine::hinweis(ui, tr("Nichts gefunden"), thema::text_2());
            }
        });
    }
}

impl eframe::App for EinstellungsApp {
    // Beim Schließen (egal wie: X, Esc, Dock beendet) merken, wo das Fenster war
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        system::lage_merken();
    }

    // Fensterhintergrund komplett durchsichtig — wir malen unseren eigenen (mit runden Ecken)
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    // Wird nur aufgerufen, wenn sich etwas tut (Maus, Tastatur, Animation) — sonst 0 % CPU.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Die Sprache gehört diesem Fenster: Beim Speichern wird die Datei neu gelesen (und mit ihr
        // kurz die Sprache von dort) — darum hier jedes Bild die gewählte festhalten.
        crate::sprache::setzen(&self.config.allgemein.sprache);
        let ctx = ui.ctx().clone();
        t::design_anwenden(&ctx, &self.config.allgemein.design);
        // Beim ersten Bild: dorthin, wo das Fenster zuletzt war (das Fenster ist da noch
        // komplett durchsichtig, weil es erst eingeblendet wird → kein sichtbarer Sprung)
        if !self.lage_gesetzt {
            self.lage_gesetzt = true;
            system::lage_wiederherstellen();
        }
        self.maximiert = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let fokus = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if fokus && !self.hatte_fokus {
            self.frisch_von_platte();
        }
        self.hatte_fokus = fokus;
        // Strg+F = Suche, Esc = Suche weg
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !self.suche.is_empty() {
            self.suche.clear();
        }
        suche::setzen(&self.suche);

        // Beim Öffnen sanft einblenden
        let ein = self.einblenden.zu(&ctx, 1.0, 9.0);
        ui.multiply_opacity(ein);

        let aufteilung = rahmen::Aufteilung::von(ui.max_rect());
        self.hintergrund(ui, &aufteilung);
        self.navigation(ui, &aufteilung);
        self.titelleiste(ui, &aufteilung);

        // Inhalt — gleitet beim Seitenwechsel ein Stück von rechts herein
        let s = self.seitenwechsel.zu(&ctx, 1.0, 12.0);
        let inhalt = aufteilung.inhalt.translate(egui::Vec2::new((1.0 - s) * 14.0, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inhalt), |ui| {
            ui.multiply_opacity(s);
            match self.seite {
                _ if suche::aktiv() => self.seite_suche(ui),
                Seite::Dock => self.seite_dock(ui),
                Seite::Allgemein => self.seite_allgemein(ui),
                Seite::Musik => self.seite_musik(ui),
                Seite::Design => self.seite_design(ui),
                Seite::Animationen => self.seite_animationen(ui),
                Seite::Info => self.seite_info(ui),
            }
        });

        // Auf einen Treffer geklickt → dorthin, Suche weg
        if let Some(sprung) = suche::sprung_nehmen() {
            self.suche.clear();
            match sprung {
                suche::Sprung::Dock(i, r) => {
                    self.gehe_zu(Seite::Dock, i);
                    self.reiter = Reiter::ALLE[r as usize];
                }
                suche::Sprung::Allgemein => self.gehe_zu(Seite::Allgemein, self.auswahl),
                suche::Sprung::Musik => self.gehe_zu(Seite::Musik, self.auswahl),
                suche::Sprung::Design => self.gehe_zu(Seite::Design, self.auswahl),
                suche::Sprung::Animationen => self.gehe_zu(Seite::Animationen, self.auswahl),
                suche::Sprung::Info => self.gehe_zu(Seite::Info, self.auswahl),
            }
            self.seitenwechsel.setze(0.0);
        }

        // Startmenü-Auswahl (falls offen) — liegt über allem
        self.auswahl_zeigen(ui, aufteilung.fenster);

        // Würde die Änderung ein Dock über ein anderes schieben? Dann rückgängig machen.
        let jetzt = ctx.input(|i| i.time);
        // (`gespeichert` ist der Stand vom Anfang dieses Bildes — spart eine Kopie pro Bild)
        if self.config != self.gespeichert
            && lage::config_ueberlappt(&self.config)
            && !lage::config_ueberlappt(&self.gespeichert)
        {
            self.config = self.gespeichert.clone();
            self.warnen(jetzt, tr("Würde ein anderes Dock überdecken"));
        }
        if self.config != self.gespeichert {
            self.speichern(&ctx);
        }
        self.meldungen_zeigen(ui, &aufteilung);
        if !self.maximiert {
            rahmen::groesse_aendern_griffe(ui, aufteilung.fenster);
        }
    }
}
