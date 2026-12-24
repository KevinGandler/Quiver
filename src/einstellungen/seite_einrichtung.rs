// einstellungen/seite_einrichtung.rs — Ersteinrichtung in vier Schritten:
//   1. Wo sollen Docks sein? (alle Bildschirme, vier Kanten)   2. Look der Docks
//   3. Farben dieses Fensters                                  4. Autostart und ein paar Tipps
//
// Alles wirkt sofort: Die echten Docks erscheinen, während du klickst. Kommt beim allerersten
// Start von selbst, später über "Allgemein".

use super::bausteine::{self as b, Art};
use super::rahmen::Aufteilung;
use super::seite_dock::look_kacheln;
use super::symbole;
use super::thema::{self as t, A2, A3, A4, A5, A6};
use super::EinstellungsApp;
use crate::config::Kante;
use crate::kuerzel::Kuerzel;
use crate::lage::{self, Bildschirm};
use crate::sprache::{tr, trf};
use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

pub(super) struct Einrichtung {
    schritt: usize,
    /// Allererster Start: Es gibt noch nichts zu verlieren → abgewählte Docks ganz entfernen.
    /// Später werden sie nur ausgeschaltet (ihre Apps bleiben).
    erststart: bool,
}

const SCHRITTE: usize = 4;

impl EinstellungsApp {
    pub(super) fn einrichtung_starten(&mut self, erststart: bool) {
        self.einrichtung = Some(Einrichtung { schritt: 0, erststart });
        self.design.vorlagen_zeigen();
        self.suche.clear();
        self.seitenwechsel.setze(0.0);
    }

    /// Fenster ohne Navigation: oben Titel und Schritt, unten Zurück/Weiter
    pub(super) fn seite_einrichtung(&mut self, ui: &mut egui::Ui) {
        let Some(e) = &self.einrichtung else { return };
        let schritt = e.schritt;
        let f = ui.max_rect();
        let spalte = (f.width() - 2.0 * A6).min(720.0);
        let inhalt = Rect::from_min_max(
            Pos2::new(f.center().x - spalte / 2.0, f.top() + t::TITELLEISTE + A3),
            Pos2::new(f.center().x + spalte / 2.0, f.bottom() - A5),
        );
        let ohne_leiste =
            Aufteilung { fenster: f, leiste: Rect::from_min_size(f.min, Vec2::ZERO), schmal: false, rechts: f, inhalt };
        self.hintergrund(ui, &ohne_leiste);
        self.titelleiste(ui, &ohne_leiste);
        b::logo(ui.painter(), Rect::from_min_size(f.min + Vec2::new(16.0, 11.0), Vec2::splat(22.0)));

        let s = self.seitenwechsel.zu(&ui.ctx().clone(), 1.0, 12.0);
        let fuss = Rect::from_min_max(Pos2::new(inhalt.left(), inhalt.bottom() - t::KNOPF_HOEHE), inhalt.max);
        let oben = Rect::from_min_max(inhalt.min, Pos2::new(inhalt.right(), fuss.top() - A4));
        ui.scope_builder(egui::UiBuilder::new().max_rect(oben.translate(Vec2::new((1.0 - s) * 14.0, 0.0))), |ui| {
            ui.multiply_opacity(s);
            let (titel, text) = match schritt {
                0 => (tr("Wo möchtest du Docks haben?"), tr("Klick auf die Kanten — die Docks erscheinen sofort")),
                1 => (tr("Wie sollen deine Docks aussehen?"), tr("Gilt für alle Docks. Später geht es auch einzeln")),
                2 => (
                    tr("Welche Farben soll dieses Fenster haben?"),
                    tr("Nur für die Einstellungen, nicht für die Docks"),
                ),
                _ => (tr("Fertig!"), tr("Noch ein paar Tipps zum Loslegen")),
            };
            b::seiten_titel(ui, titel, text);
            ui.add_space(A4);
            b::rollbereich(ui, ("einrichtung", schritt), |ui| match schritt {
                0 => self.einrichtung_docks(ui),
                1 => self.einrichtung_look(ui),
                2 => self.design_inhalt(ui),
                _ => self.einrichtung_fertig(ui),
            });
        });

        // Punkte: wo sind wir?
        for i in 0..SCHRITTE {
            let x = fuss.center().x + (i as f32 - (SCHRITTE - 1) as f32 / 2.0) * 16.0;
            let farbe = if i == schritt { t::akzent() } else { t::linie() };
            ui.painter().circle_filled(Pos2::new(x, fuss.center().y), if i == schritt { 4.5 } else { 3.5 }, farbe);
        }
        let (mut zurueck, mut weiter, mut raus) = (false, false, false);
        let mut links = ui.new_child(egui::UiBuilder::new().max_rect(fuss));
        if schritt == 0 {
            raus = b::knopf(&mut links, tr("Überspringen"), Art::Normal).clicked();
        } else {
            zurueck = b::knopf(&mut links, tr("Zurück"), Art::Normal).clicked();
        }
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let mut rechts = ui.new_child(egui::UiBuilder::new().max_rect(fuss).layout(layout));
        let letzter = schritt + 1 == SCHRITTE;
        weiter |= b::knopf(&mut rechts, if letzter { tr("Los geht's") } else { tr("Weiter") }, Art::Primaer).clicked();

        if raus || (weiter && letzter) {
            self.einrichtung = None;
            self.seitenwechsel.setze(0.0);
        } else if let Some(e) = self.einrichtung.as_mut().filter(|_| zurueck || weiter) {
            e.schritt = if weiter { schritt + 1 } else { schritt - 1 };
            self.seitenwechsel.setze(0.0);
        }
    }

    // ── 1. Docks ────────────────────────────────────────────

    fn einrichtung_docks(&mut self, ui: &mut egui::Ui) {
        let schirme = lage::bildschirme();
        let breite = ui.available_width();
        let spalten = if schirme.len() == 1 { 1 } else { 2 };
        let platz = ((breite - (spalten - 1) as f32 * A5) / spalten as f32).min(360.0);
        // Alle im selben Maßstab, damit man sie wiedererkennt
        let groesse =
            |s: &Bildschirm| Vec2::new((s.ganz.right - s.ganz.left) as f32, (s.ganz.bottom - s.ganz.top) as f32);
        let massstab =
            schirme.iter().map(|s| (platz / groesse(s).x).min(210.0 / groesse(s).y)).fold(f32::MAX, f32::min);
        let mut geklickt = None;
        for (z, reihe) in schirme.chunks(spalten).enumerate() {
            let hoehe = reihe.iter().map(|s| groesse(s).y * massstab).fold(0.0, f32::max);
            let gesamt = reihe.iter().map(|s| groesse(s).x * massstab).sum::<f32>() + (reihe.len() - 1) as f32 * A5;
            let (r, _) = ui.allocate_exact_size(Vec2::new(breite, hoehe + 26.0), Sense::hover());
            let mut x = r.center().x - gesamt / 2.0;
            for (k, schirm) in reihe.iter().enumerate() {
                let bild = Rect::from_min_size(Pos2::new(x, r.top()), groesse(schirm) * massstab);
                x = bild.right() + A5;
                let nummer = z * spalten + k;
                if let Some(kante) = self.schirm_malen(ui, bild, nummer, schirm) {
                    geklickt = Some((nummer, kante));
                }
            }
            ui.add_space(A3);
        }
        if let Some((nummer, kante)) = geklickt {
            self.dock_umschalten(&schirme, nummer, kante);
        }
        ui.add_space(A2);
        b::gruppe(ui, "", |g| {
            let jetzt = self.config.docks.iter().find(|d| d.aktiv).is_some_and(|d| d.nur_desktop);
            let namen = [tr("Immer oben"), tr("Nur Desktop")];
            let id = egui::Id::unique("einrichtung_ebene");
            let hinweis = tr("Nur Desktop = liegt hinter allen Fenstern");
            if let Some(neu) = g.auswahl(tr("Ebene"), hinweis, id, &namen, jetzt as usize, &[], "") {
                self.config.docks.iter_mut().for_each(|d| d.nur_desktop = neu == 1);
            }
        });
    }

    /// Das eingeschaltete Dock an dieser Stelle
    fn dock_bei(&self, schirm: &Bildschirm, kante: Kante) -> Option<usize> {
        let liste = lage::bildschirme();
        self.config
            .docks
            .iter()
            .position(|d| d.kante == kante && lage::aufloesen(&liste, &d.bildschirm).name == schirm.name)
    }

    /// Ein Bildschirm als kleines Bild — jede Kante ist ein Knopf. Gibt die angeklickte zurück.
    fn schirm_malen(&self, ui: &mut egui::Ui, bild: Rect, nummer: usize, schirm: &Bildschirm) -> Option<Kante> {
        let p = ui.painter().clone();
        let rund = CornerRadius::same(t::R_MITTEL + 2);
        p.rect_filled(bild, rund, t::KACHEL_GRUND);
        p.rect_stroke(bild, rund, Stroke::new(1.0, t::linie()), StrokeKind::Inside);
        let name = trf("Bildschirm {nummer}", &[("nummer", &(nummer + 1))]);
        p.text(
            Pos2::new(bild.center().x, bild.bottom() + 14.0),
            egui::Align2::CENTER_CENTER,
            format!("{name} · {}", schirm.aufloesung()),
            t::normal(t::S_HINWEIS),
            t::text_2(),
        );
        let mut geklickt = None;
        for kante in Kante::ALLE {
            let (dick, rand) = (22.0, 8.0);
            let lang = if kante.waagrecht() { bild.width() * 0.5 } else { bild.height() * 0.5 };
            let r = match kante {
                Kante::Unten => Rect::from_center_size(
                    Pos2::new(bild.center().x, bild.bottom() - rand - dick / 2.0),
                    Vec2::new(lang, dick),
                ),
                Kante::Oben => Rect::from_center_size(
                    Pos2::new(bild.center().x, bild.top() + rand + dick / 2.0),
                    Vec2::new(lang, dick),
                ),
                Kante::Links => Rect::from_center_size(
                    Pos2::new(bild.left() + rand + dick / 2.0, bild.center().y),
                    Vec2::new(dick, lang),
                ),
                Kante::Rechts => Rect::from_center_size(
                    Pos2::new(bild.right() - rand - dick / 2.0, bild.center().y),
                    Vec2::new(dick, lang),
                ),
            };
            let an = self.dock_bei(schirm, kante).is_some_and(|i| self.config.docks[i].aktiv);
            let a = ui.interact(r.expand(5.0), egui::Id::unique(("einrichtung", nummer, kante as u8)), Sense::click());
            let h = b::hover_anim(ui.ctx(), a.id, a.hovered() || a.has_focus());
            let weiss = |deck: u8| egui::Color32::from_white_alpha(deck);
            if an {
                t::verlauf(&p, r, 7, 1.0);
                // Kleine Icons darin
                let (richtung, n) = if kante.waagrecht() { (Vec2::X, 5) } else { (Vec2::Y, 3) };
                for i in 0..n {
                    let m = r.center() + richtung * (i as f32 - (n - 1) as f32 / 2.0) * 16.0;
                    p.rect_filled(Rect::from_center_size(m, Vec2::splat(10.0)), 3, weiss(210));
                }
            } else {
                p.rect_filled(r, 7, weiss(10 + (22.0 * h) as u8));
                symbole::plus(&p, r.center(), weiss(110 + (110.0 * h) as u8));
            }
            let kontur = if an { weiss(60 + (120.0 * h) as u8) } else { weiss(50 + (90.0 * h) as u8) };
            p.rect_stroke(r, 7, Stroke::new(1.0, kontur), StrokeKind::Inside);
            if a.on_hover_text(kante.name()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                geklickt = Some(kante);
            }
        }
        geklickt
    }

    /// Dock an dieser Kante ein- oder ausschalten. Eines bleibt immer an.
    fn dock_umschalten(&mut self, schirme: &[Bildschirm], nummer: usize, kante: Kante) {
        let schirm = &schirme[nummer];
        let Some(i) = self.dock_bei(schirm, kante) else {
            let nur_desktop = self.config.docks.iter().find(|d| d.aktiv).is_some_and(|d| d.nur_desktop);
            let ort = if schirm.haupt { String::new() } else { schirm.name.clone() };
            let neu = self.dock_anlegen(ort, kante);
            let dock = &mut self.config.docks[neu];
            dock.nur_desktop = nur_desktop;
            dock.name = if nummer == 0 { kante.name().into() } else { format!("{} {}", kante.name(), nummer + 1) };
            return;
        };
        if !self.config.docks[i].aktiv {
            self.config.docks[i].aktiv = true;
        } else if self.config.docks.iter().filter(|d| d.aktiv).count() > 1 {
            if !self.einrichtung.as_ref().is_some_and(|e| e.erststart) {
                self.config.docks[i].aktiv = false;
                return;
            }
            // Die Beispiel-Apps wandern mit, damit nie nur leere Docks übrig bleiben
            let apps = std::mem::take(&mut self.config.docks[i].apps);
            self.dock_loeschen(i);
            if let Some(d) = self.config.docks.first_mut().filter(|_| !apps.is_empty()) {
                d.apps.extend(apps);
            }
        }
    }

    // ── 2. Look ─────────────────────────────────────────────

    fn einrichtung_look(&mut self, ui: &mut egui::Ui) {
        let i = self.config.docks.iter().position(|d| d.aktiv).unwrap_or(0);
        let hoehe = if self.config.docks[i].kante.waagrecht() { 150.0 } else { 230.0 };
        self.vorschau.zeigen(ui, &self.config, i, hoehe);
        ui.add_space(A4);
        let mut e = self.config.docks[i].einstellungen.clone();
        let vorher = e.clone();
        b::gruppe(ui, "", |g| {
            g.frei(|ui| look_kacheln(ui, &mut e, &mut self.config.allgemein.looks, false));
        });
        if e != vorher {
            for d in &mut self.config.docks {
                let ziel = &mut d.einstellungen;
                (ziel.hintergrund, ziel.rand, ziel.hover_farbe) = (e.hintergrund, e.rand, e.hover_farbe);
            }
        }
    }

    // ── 4. Fertig ───────────────────────────────────────────

    fn einrichtung_fertig(&mut self, ui: &mut egui::Ui) {
        let jetzt = ui.input(|i| i.time);
        let mut autostart = self.autostart;
        b::gruppe(ui, "", |g| {
            g.schalter(tr("Mit Windows starten"), tr("Dann sind deine Docks immer da"), &mut autostart);
        });
        self.autostart_setzen(autostart, jetzt);
        let a = &self.config.allgemein;
        let taste = |text: &str| Kuerzel::lesen(text).map(|k| k.anzeige()).unwrap_or_default();
        let (docks, nummer) = (taste(&a.kuerzel_docks), taste(&a.kuerzel_nummer));
        b::gruppe(ui, tr("Gut zu wissen"), |g| {
            g.zeile(tr("Apps hinzufügen"), tr("Programm oder Ordner einfach aufs Dock ziehen"), 0.0, |_| {});
            g.zeile(&nummer, tr("App per Nummer starten"), 0.0, |_| {});
            g.zeile(&docks, tr("Alle Docks ein- und ausblenden"), 0.0, |_| {});
            g.zeile(
                tr("Mehr Docks, Widgets und Animationen"),
                tr("In den Einstellungen — Rechtsklick auf das Symbol neben der Uhr"),
                0.0,
                |_| {},
            );
        });
    }
}
