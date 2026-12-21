// einstellungen/rahmen.rs — der Fensterrahmen: Hintergrund, Titelleiste (ziehen, Knöpfe,
// Update-Schild), Navigation links, Meldungen unten rechts, Griffe zum Größe-Ändern.
//
// Aufteilung:
//   ┌────────┬──────────────────────────────────┐
//   │ Logo   │  (Titelleiste: ziehen)   [⬇] _ □ ✕│
//   │ Docks  │      ┌────────────────────┐      │
//   │  …     │      │  Inhalt (max. 760) │      │
//   │Programm│      └────────────────────┘      │
//   └────────┴──────────────────────────────────┘
// Ist das Fenster schmal, wird die Navigation zur Symbolleiste (nur Symbole, Namen als Tooltip).

use super::bausteine::{self as b};
use super::symbole;
use super::thema::{self as t, A1, A2, A3, A4, A5, A6};
use super::{EinstellungsApp, Installation, Seite};
use crate::sprache::{tr, trf};
use crate::update;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

/// So lange ist "Gespeichert" ganz zu sehen, dann blendet es aus (Sekunden)
const GESPEICHERT_SICHTBAR: f64 = 1.3;
const WARNUNG_SICHTBAR: f64 = 2.4;
const AUSBLENDEN: f64 = 0.4;
/// Gesamtdauer einer "Gespeichert"-Meldung
pub(super) const MELDUNG_DAUER: f64 = GESPEICHERT_SICHTBAR + AUSBLENDEN;

/// Wo was im Fenster liegt (wird jedes Bild aus der Fenstergröße berechnet)
pub(super) struct Aufteilung {
    pub fenster: Rect,
    pub leiste: Rect,
    pub schmal: bool, // Navigation nur mit Symbolen?
    pub rechts: Rect, // alles rechts der Navigation
    pub inhalt: Rect, // die Inhalts-Spalte (unter der Titelleiste, höchstens INHALT_MAX breit)
}

impl Aufteilung {
    pub fn von(fenster: Rect) -> Self {
        let schmal = fenster.width() < t::UMBRUCH_LEISTE;
        let leiste_b = if schmal { t::LEISTE_SCHMAL } else { t::LEISTE_BREIT };
        let leiste = Rect::from_min_size(fenster.min, Vec2::new(leiste_b, fenster.height()));
        let rechts = Rect::from_min_max(Pos2::new(leiste.right(), fenster.top()), fenster.max);
        let rand = if rechts.width() < 640.0 { A5 } else { A6 };
        let spalte = (rechts.width() - 2.0 * rand).clamp(200.0, t::INHALT_MAX);
        let x = rechts.left() + (rechts.width() - spalte) / 2.0;
        let inhalt =
            Rect::from_min_max(Pos2::new(x, fenster.top() + t::TITELLEISTE), Pos2::new(x + spalte, fenster.bottom()));
        Aufteilung { fenster, leiste, schmal, rechts, inhalt }
    }
}

/// Ein Eintrag in der Navigation
#[derive(Clone, Copy, PartialEq)]
enum Ziel {
    Dock(usize),
    Neu,
    Allgemein,
    Musik,
    Design,
    Animationen,
    Info,
}

impl EinstellungsApp {
    /// Fensterhintergrund mit runden Ecken + Navigationsfläche
    pub(super) fn hintergrund(&self, ui: &egui::Ui, a: &Aufteilung) {
        let r = if self.maximiert { 0 } else { t::R_FENSTER };
        let p = ui.painter();
        t::hintergrund(p, a.fenster, r, &t::aktuell());
        p.rect_filled(a.leiste, CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, t::leiste_fuellung());
        p.line_segment([a.leiste.right_top(), a.leiste.right_bottom()], Stroke::new(1.0, t::linie_fein()));
        p.rect_stroke(a.fenster, CornerRadius::same(r), Stroke::new(1.0, t::linie()), StrokeKind::Inside);
    }

    // ── Titelleiste ─────────────────────────────────────────

    /// Oben: zum Verschieben ziehen (Doppelklick = maximieren), rechts Update-Schild + Fensterknöpfe
    pub(super) fn titelleiste(&mut self, ui: &mut egui::Ui, a: &Aufteilung) {
        let f = a.fenster;
        let knopf = Vec2::new(40.0, 30.0);
        let schliessen = Rect::from_min_size(Pos2::new(f.right() - 8.0 - knopf.x, f.top() + 7.0), knopf);
        let maximieren = schliessen.translate(Vec2::new(-(knopf.x + A1), 0.0));
        let minimieren = maximieren.translate(Vec2::new(-(knopf.x + A1), 0.0));

        // Update-Schild links neben den Knöpfen (eng → nur das Symbol)
        let schild = self.update_schild(ui, minimieren.left() - A2, f.top() + 7.0, a.rechts.width() < 520.0);
        let griff_ende = schild.map_or(minimieren.left(), |r| r.left()) - A1;
        self.titel_frei = griff_ende;

        // Ziehfläche: die ganze obere Zone (auch über der Navigation), außer den Knöpfen.
        // Wird zuerst angemeldet → alles, was danach kommt, hat Vorrang.
        let griff = Rect::from_min_max(f.min, Pos2::new(griff_ende, f.top() + t::TITELLEISTE));
        let antwort = ui.interact(griff, egui::Id::unique("titelleiste"), Sense::click_and_drag());
        if antwort.double_clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!self.maximiert));
        } else if antwort.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        for (nummer, rect) in [minimieren, maximieren, schliessen].into_iter().enumerate() {
            let a = ui.interact(rect, egui::Id::unique(("fensterknopf", nummer)), Sense::click());
            let h = b::hover_anim(ui.ctx(), a.id, a.hovered());
            let grund = if nummer == 2 { t::rot() } else { t::steuer() };
            ui.painter().rect_filled(rect, CornerRadius::same(t::R_MITTEL), t::deckkraft(grund, h));
            let farbe = t::mische(t::text_2(), if nummer == 2 { Color32::WHITE } else { t::text() }, h);
            let p = ui.painter();
            match nummer {
                0 => symbole::minimieren(p, rect.center(), farbe),
                1 if self.maximiert => {
                    symbole::wiederherstellen(p, rect.center(), farbe, t::mische(t::fenster(), t::steuer(), h))
                }
                1 => symbole::maximieren(p, rect.center(), farbe),
                _ => symbole::schliessen(p, rect.center(), farbe),
            }
            let tipp =
                [tr("Minimieren"), if self.maximiert { tr("Verkleinern") } else { tr("Maximieren") }, tr("Schließen")]
                    [nummer];
            if a.on_hover_text(tipp).clicked() {
                let befehl = match nummer {
                    0 => egui::ViewportCommand::Minimized(true),
                    1 => egui::ViewportCommand::Maximized(!self.maximiert),
                    _ => egui::ViewportCommand::Close,
                };
                ui.ctx().send_viewport_cmd(befehl);
            }
        }
    }

    /// Update gefunden? → Schild in der Titelleiste. Klick = automatisch installieren.
    /// Gibt zurück, wo es sitzt (damit die Ziehfläche davor endet).
    fn update_schild(&mut self, ui: &mut egui::Ui, rechts: f32, oben: f32, kompakt: bool) -> Option<Rect> {
        let neu = match self.update_stand() {
            Some(update::Stand::Neu(v)) => Some(v),
            _ => None,
        };
        let da = ui.ctx().animate_bool_with_time(egui::Id::unique("update_schild"), neu.is_some(), 0.3);
        let v = neu?;
        if da <= 0.0 {
            return None;
        }
        let installation = self.installation_stand();
        let (text, farbe, tipp) = match &installation {
            Some(Installation::Laeuft(p)) if *p > 0.0 => (
                trf("Wird installiert … {prozent} %", &[("prozent", &format!("{:.0}", p * 100.0))]),
                t::akzent(),
                tr("Bitte kurz warten — Quiver startet gleich neu").to_string(),
            ),
            Some(Installation::Laeuft(_)) => (
                tr("Wird installiert …").to_string(),
                t::akzent(),
                tr("Bitte kurz warten — Quiver startet gleich neu").to_string(),
            ),
            Some(Installation::Fehler(f)) => (
                tr("Update fehlgeschlagen").to_string(),
                t::rot(),
                trf("{fehler} — Klick öffnet die Download-Seite", &[("fehler", f)]),
            ),
            None => (
                trf("Update {version} installieren", &[("version", &v.version)]),
                t::akzent(),
                trf("Version {version} — lädt sie und startet Quiver neu", &[("version", &v.version)]),
            ),
        };
        let schrift = t::normal(13.0);
        let text_b =
            if kompakt { 0.0 } else { ui.painter().layout_no_wrap(text.clone(), schrift.clone(), t::text()).size().x };
        let breite = if kompakt { 30.0 } else { text_b + 40.0 };
        let rect = Rect::from_min_size(Pos2::new(rechts - breite + (1.0 - da) * 10.0, oben), Vec2::new(breite, 30.0));
        let a = ui.interact(rect, egui::Id::unique("update_schild_klick"), Sense::click());
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(15), t::deckkraft(farbe, (0.16 + 0.1 * h) * da));
        p.rect_stroke(
            rect,
            CornerRadius::same(15),
            Stroke::new(1.0, t::deckkraft(farbe, 0.55 * da)),
            StrokeKind::Inside,
        );
        if let Some(Installation::Laeuft(fortschritt)) = installation {
            let balken = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fortschritt, rect.height()));
            p.rect_filled(balken, CornerRadius::same(15), t::deckkraft(farbe, 0.3 * da));
        }
        let schrift_farbe = t::deckkraft(t::mische(farbe, t::text(), 0.55), da);
        symbole::herunterladen(p, Pos2::new(rect.left() + 15.0, rect.center().y), schrift_farbe);
        if !kompakt {
            p.text(
                Pos2::new(rect.left() + 28.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                &text,
                schrift,
                schrift_farbe,
            );
        }
        let tipp = if kompakt { format!("{text}\n{tipp}") } else { tipp };
        if a.on_hover_text(tipp).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            match installation {
                Some(Installation::Fehler(_)) => update::seite_oeffnen(&v),
                Some(Installation::Laeuft(_)) => {}
                None => self.update_installieren(ui.ctx(), v.clone()),
            }
        }
        Some(rect)
    }

    // ── Navigation ──────────────────────────────────────────

    /// Suchfeld oben in der Navigation (Strg+F). Gibt die y-Position unter dem Feld zurück.
    fn suchfeld(&mut self, ui: &mut egui::Ui, x: f32, y: f32, breite: f32) -> f32 {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(breite, 32.0));
        let id = egui::Id::unique("einstellungen_suche");
        let strg_f = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F));
        let mut feld = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let fokus = feld.memory(|m| m.has_focus(id));
        feld.painter().rect_filled(rect, CornerRadius::same(t::R_MITTEL), t::feld());
        feld.painter().rect_stroke(
            rect,
            CornerRadius::same(t::R_MITTEL),
            Stroke::new(1.0, if fokus { t::akzent() } else { t::linie() }),
            StrokeKind::Inside,
        );
        super::symbole::lupe(feld.painter(), Pos2::new(rect.left() + 16.0, rect.center().y), t::text_3());
        let innen =
            Rect::from_min_max(Pos2::new(rect.left() + 30.0, rect.top()), Pos2::new(rect.right() - 8.0, rect.bottom()));
        let a = feld.put(
            innen,
            egui::TextEdit::singleline(&mut self.suche)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(tr("Suchen")).color(t::text_3()))
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(innen.width()),
        );
        if strg_f {
            a.request_focus();
        }
        rect.bottom()
    }

    /// Linke Leiste: Logo, alle Docks, "Neues Dock", Allgemein, Updates & Info
    pub(super) fn navigation(&mut self, ui: &mut egui::Ui, a: &Aufteilung) {
        let ctx = ui.ctx().clone();
        let leiste = a.leiste;
        let schmal = a.schmal;
        let p = ui.painter().clone();

        // Logo
        if schmal {
            b::logo(&p, Rect::from_center_size(Pos2::new(leiste.center().x, leiste.top() + 22.0), Vec2::splat(24.0)));
        } else {
            let logo = Rect::from_min_size(leiste.min + Vec2::new(A4 + 2.0, 11.0), Vec2::splat(22.0));
            b::logo(&p, logo);
            p.text(
                Pos2::new(logo.right() + A2 + 2.0, logo.center().y),
                egui::Align2::LEFT_CENTER,
                "Quiver",
                t::fett(15.0),
                t::text(),
            );
        }

        // Einträge berechnen
        let x0 = leiste.left() + if schmal { 10.0 } else { A2 + 2.0 };
        let breite = leiste.width() - 2.0 * (x0 - leiste.left());
        let mut y = leiste.top() + t::TITELLEISTE + A2;
        if !schmal {
            y = self.suchfeld(ui, x0, y, breite) + A3;
        }
        let mut liste: Vec<(Ziel, Rect)> = Vec::new();
        let ueberschrift = |y: &mut f32, text: &str| {
            if schmal {
                *y += A2;
            } else {
                p.text(
                    Pos2::new(x0 + A2 + 2.0, *y + 9.0),
                    egui::Align2::LEFT_CENTER,
                    text,
                    t::fett(t::S_KLEIN),
                    t::text_3(),
                );
                *y += 24.0;
            }
        };
        ueberschrift(&mut y, tr("Docks"));
        let eintrag = |liste: &mut Vec<(Ziel, Rect)>, y: &mut f32, ziel: Ziel| {
            liste.push((ziel, Rect::from_min_size(Pos2::new(x0, *y), Vec2::new(breite, t::NAV_HOEHE))));
            *y += t::NAV_HOEHE + 2.0;
        };
        for i in 0..self.config.docks.len() {
            eintrag(&mut liste, &mut y, Ziel::Dock(i));
        }
        if self.config.freier_platz().is_some() {
            eintrag(&mut liste, &mut y, Ziel::Neu);
        }
        y += A4;
        if schmal {
            p.line_segment(
                [Pos2::new(x0 + 8.0, y - A2), Pos2::new(x0 + breite - 8.0, y - A2)],
                Stroke::new(1.0, t::linie_fein()),
            );
        }
        ueberschrift(&mut y, tr("Programm"));
        eintrag(&mut liste, &mut y, Ziel::Allgemein);
        eintrag(&mut liste, &mut y, Ziel::Musik);
        eintrag(&mut liste, &mut y, Ziel::Design);
        eintrag(&mut liste, &mut y, Ziel::Animationen);
        eintrag(&mut liste, &mut y, Ziel::Info);

        // Markierung gleitet zum gewählten Eintrag
        let gewaehlt = match self.seite {
            Seite::Dock => Ziel::Dock(self.index()),
            Seite::Allgemein => Ziel::Allgemein,
            Seite::Musik => Ziel::Musik,
            Seite::Design => Ziel::Design,
            Seite::Animationen => Ziel::Animationen,
            Seite::Info => Ziel::Info,
        };
        // (Während der Suche ist keine Seite gewählt)
        if let Some((_, ziel)) = liste.iter().find(|(z, _)| *z == gewaehlt).filter(|_| self.suche.trim().is_empty()) {
            let y = self.markierung.zu(&ctx, ziel.top(), 18.0);
            let pille = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, t::NAV_HOEHE));
            p.rect_filled(pille, CornerRadius::same(t::R_MITTEL), t::flaeche_aktiv());
        }

        // Einträge malen + Klicks
        let update_da = matches!(self.update_stand(), Some(update::Stand::Neu(_)));
        let mut geklickt = None;
        let mut weg = None;
        let mut dock_zeilen: Vec<egui::Response> = Vec::new();
        let darf_loeschen = self.config.docks.len() > 1;
        for (ziel, rect) in &liste {
            let id = egui::Id::unique(("nav", nav_schluessel(*ziel)));
            let ist_dock = matches!(ziel, Ziel::Dock(_));
            let antwort = ui.interact(*rect, id, if ist_dock { Sense::click_and_drag() } else { Sense::click() });
            if ist_dock {
                dock_zeilen.push(antwort.clone());
            }
            let ist_gewaehlt = *ziel == gewaehlt;
            let h = b::hover_anim(&ctx, id, (antwort.hovered() || antwort.dragged()) && !ist_gewaehlt);
            p.rect_filled(*rect, CornerRadius::same(t::R_MITTEL), t::deckkraft(t::flaeche_hover(), h));
            let farbe = if ist_gewaehlt { t::text() } else { t::mische(t::text_2(), t::text(), h) };
            let symbol_mitte = if schmal { rect.center() } else { Pos2::new(rect.left() + 20.0, rect.center().y) };
            let text_x = rect.left() + 40.0;
            let mut text_ende = rect.right() - A2;

            let (name, tipp): (String, String) = match *ziel {
                Ziel::Dock(i) => {
                    let d = &self.config.docks[i];
                    let farbe = if d.aktiv { farbe } else { t::deckkraft(farbe, 0.5) };
                    symbole::kante(&p, d.kante, symbol_mitte, farbe);
                    let name = if d.name.trim().is_empty() { "Dock".to_string() } else { d.name.clone() };
                    // Mülleimer erscheint beim Drüberfahren (1. Klick: rot, 2. Klick: weg)
                    if !schmal && darf_loeschen {
                        let zeile_hover = ui.rect_contains_pointer(*rect);
                        let scharf = self.muell == Some(d.id);
                        let zeigen = ctx.animate_bool_with_time(id.with("muell"), zeile_hover || scharf, 0.12);
                        if zeigen > 0.01 {
                            let m_rect = Rect::from_center_size(
                                Pos2::new(rect.right() - 17.0, rect.center().y),
                                Vec2::splat(26.0),
                            );
                            let m = ui.interact(m_rect, id.with("muell_klick"), Sense::click());
                            if scharf && !m.hovered() && !zeile_hover {
                                self.muell = None;
                            }
                            let mh = b::hover_anim(&ctx, m.id, m.hovered());
                            let rot = ctx.animate_bool_with_time(m.id.with("rot"), scharf, 0.15);
                            p.rect_filled(
                                m_rect,
                                CornerRadius::same(t::R_KLEIN),
                                t::deckkraft(
                                    t::mische(t::steuer_hover(), t::rot(), rot),
                                    zeigen * (0.6 * mh + 0.3 * rot),
                                ),
                            );
                            let mf = t::mische(t::mische(t::text_3(), t::text(), mh), t::rot(), rot);
                            symbole::muell(&p, m_rect.center(), t::deckkraft(mf, zeigen));
                            text_ende = m_rect.left() - A1;
                            let m_tipp = if scharf { tr("Nochmal klicken zum Löschen") } else { tr("Dock löschen") };
                            if m.on_hover_text(m_tipp).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                if scharf {
                                    weg = Some(i);
                                } else {
                                    self.muell = Some(d.id);
                                }
                            }
                        }
                    }
                    if !schmal && !d.aktiv && text_ende > rect.right() - A3 {
                        p.text(
                            Pos2::new(rect.right() - A3, rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            tr("Aus"),
                            t::normal(t::S_KLEIN),
                            t::text_3(),
                        );
                        text_ende -= 30.0;
                    }
                    let tipp = if d.aktiv { name.clone() } else { format!("{name} ({})", tr("ausgeschaltet")) };
                    (name, tipp)
                }
                Ziel::Neu => {
                    symbole::plus(&p, symbol_mitte, t::mische(t::text_2(), t::akzent(), h));
                    (tr("Neues Dock").into(), tr("Neues Dock").into())
                }
                Ziel::Allgemein => {
                    symbole::zahnrad(&p, symbol_mitte, farbe);
                    (tr("Allgemein").into(), tr("Allgemein").into())
                }
                Ziel::Musik => {
                    symbole::widgets(&p, symbol_mitte, farbe);
                    (tr("Widgets").into(), tr("Widgets").into())
                }
                Ziel::Design => {
                    symbole::design(&p, symbol_mitte, farbe);
                    (tr("Design").into(), tr("Design").into())
                }
                Ziel::Animationen => {
                    symbole::animation(&p, symbol_mitte, farbe);
                    (tr("Animationen").into(), tr("Animationen").into())
                }
                Ziel::Info => {
                    symbole::info(&p, symbol_mitte, farbe);
                    if update_da {
                        let punkt = if schmal {
                            symbol_mitte + Vec2::new(8.0, -8.0)
                        } else {
                            Pos2::new(rect.right() - A3 - 3.0, rect.center().y)
                        };
                        p.circle_filled(punkt, 4.0, t::akzent());
                    }
                    (
                        tr("Updates & Info").into(),
                        if update_da {
                            tr("Updates & Info — Update verfügbar").into()
                        } else {
                            tr("Updates & Info").into()
                        },
                    )
                }
            };
            if !schmal {
                let clip = Rect::from_min_max(rect.min, Pos2::new(text_ende.max(text_x), rect.max.y));
                let farbe_text = match *ziel {
                    Ziel::Dock(i) if !self.config.docks[i].aktiv => t::deckkraft(farbe, 0.55),
                    Ziel::Neu => t::mische(t::text_2(), t::text(), h),
                    _ => farbe,
                };
                p.with_clip_rect(clip).text(
                    Pos2::new(text_x, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    name,
                    t::normal(t::S_NAV),
                    farbe_text,
                );
            }
            let antwort = if schmal { antwort.on_hover_text(tipp) } else { antwort };
            if antwort.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !ist_gewaehlt {
                geklickt = Some(*ziel);
            }
        }

        // Docks per Ziehen umsortieren — ausgewählt bleibt dasselbe Dock
        if let Some((von, luecke)) = b::umsortieren(ui, &dock_zeilen) {
            let id = self.dock().id;
            b::verschieben(&mut self.config.docks, von, luecke);
            self.auswahl = self.config.docks.iter().position(|d| d.id == id).unwrap_or(0);
        }
        if let Some(i) = weg {
            self.dock_loeschen(i);
        }
        match geklickt {
            Some(Ziel::Dock(i)) if weg.is_none() => self.gehe_zu(Seite::Dock, i),
            Some(Ziel::Neu) => self.neues_dock(),
            Some(Ziel::Allgemein) => self.gehe_zu(Seite::Allgemein, self.auswahl),
            Some(Ziel::Musik) => self.gehe_zu(Seite::Musik, self.auswahl),
            Some(Ziel::Design) => self.gehe_zu(Seite::Design, self.auswahl),
            Some(Ziel::Animationen) => self.gehe_zu(Seite::Animationen, self.auswahl),
            Some(Ziel::Info) => self.gehe_zu(Seite::Info, self.auswahl),
            _ => {}
        }

        // Ganz unten: Version
        if !schmal {
            p.text(
                Pos2::new(x0 + A2 + 2.0, leiste.bottom() - A5),
                egui::Align2::LEFT_CENTER,
                trf("Version {version}", &[("version", &env!("CARGO_PKG_VERSION"))]),
                t::normal(t::S_KLEIN),
                t::text_3(),
            );
        }
    }

    // ── Meldungen ───────────────────────────────────────────

    /// "✓ Gespeichert" bzw. rote Warnung unten rechts — blendet ein und wieder aus
    pub(super) fn meldungen_zeigen(&mut self, ui: &mut egui::Ui, a: &Aufteilung) {
        let jetzt = ui.input(|i| i.time);
        // Wartende "Gespeichert"-Meldung: erst zeigen, wenn die Maus losgelassen ist und kurz Ruhe ist
        const RUHE: f64 = 0.6;
        if let Some(seit) = self.meldungen.zuletzt_geaendert {
            if ui.input(|i| i.pointer.any_down()) {
                self.meldungen.zuletzt_geaendert = Some(jetzt); // Regler wird noch gezogen → weiter warten
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(RUHE));
            } else if jetzt - seit >= RUHE {
                self.meldungen.zuletzt_geaendert = None;
                self.meldungen.gespeichert_um = Some(jetzt);
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(RUHE - (jetzt - seit)));
            }
        }
        // Meldungen erscheinen oben in der Titelleiste (links neben Update-Schild/Fensterknöpfen) —
        // dort überdecken sie nie eine Einstellung
        let ecke = Pos2::new(self.titel_frei - A2, a.fenster.top() + 7.0 + 30.0);
        if let Some((seit, text)) = self.meldungen.warnung.clone() {
            if meldung(ui, ecke, jetzt - seit, WARNUNG_SICHTBAR, &text, true) {
                return;
            }
            self.meldungen.warnung = None;
        }
        if let Some(seit) = self.meldungen.gespeichert_um {
            if !meldung(ui, ecke, jetzt - seit, GESPEICHERT_SICHTBAR, tr("Gespeichert"), false) {
                self.meldungen.gespeichert_um = None;
            }
        }
    }
}

/// Malt eine Meldung (rechts unten an `ecke`). Gibt `false` zurück, wenn sie fertig ausgeblendet ist.
fn meldung(ui: &egui::Ui, ecke: Pos2, alter: f64, sichtbar: f64, text: &str, warnung: bool) -> bool {
    let deck = if alter < 0.15 {
        alter / 0.15
    } else if alter < sichtbar {
        1.0
    } else {
        1.0 - (alter - sichtbar) / AUSBLENDEN
    } as f32;
    if alter >= sichtbar + AUSBLENDEN {
        return false; // fertig ausgeblendet
    }
    let deck = deck.max(0.0);
    // Voll sichtbar steht sie still → erst zum Ausblenden wieder malen
    if (0.15..sichtbar).contains(&alter) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(sichtbar - alter));
    } else {
        ui.ctx().request_repaint();
    }
    let e = egui::emath::easing::cubic_out(deck.clamp(0.0, 1.0));
    let schrift = t::normal(t::S_HINWEIS + 0.5);
    let text_b = ui.painter().layout_no_wrap(text.to_string(), schrift.clone(), t::text()).size().x;
    let groesse = Vec2::new(text_b + 44.0, 30.0);
    let rect = Rect::from_min_size(ecke - groesse + Vec2::new((1.0 - e) * 8.0, 0.0), groesse);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(15), t::deckkraft(t::flaeche(), e));
    let farbe = if warnung { t::rot() } else { t::gruen() };
    p.rect_stroke(
        rect,
        CornerRadius::same(15),
        Stroke::new(1.0, t::deckkraft(t::mische(t::linie(), farbe, 0.35), e)),
        StrokeKind::Inside,
    );
    let symbol = Pos2::new(rect.left() + 19.0, rect.center().y);
    if warnung {
        symbole::warnung(p, symbol, t::deckkraft(farbe, e));
    } else {
        symbole::haken(p, symbol, t::deckkraft(farbe, e), 1.8);
    }
    p.text(
        Pos2::new(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        schrift,
        t::deckkraft(t::text(), e),
    );
    true
}

/// Für die Klick-Kennung eines Navigationseintrags
fn nav_schluessel(z: Ziel) -> (u8, usize) {
    match z {
        Ziel::Dock(i) => (0, i),
        Ziel::Neu => (1, 0),
        Ziel::Allgemein => (2, 0),
        Ziel::Info => (3, 0),
        Ziel::Animationen => (4, 0),
        Ziel::Design => (5, 0),
        Ziel::Musik => (6, 0),
    }
}

/// Griffe an den Rändern zum Größe-Ändern
/// (wir haben keinen normalen Windows-Rahmen, darum machen wir das selbst)
pub(super) fn groesse_aendern_griffe(ui: &mut egui::Ui, f: Rect) {
    use egui::{CursorIcon as C, ResizeDirection as R};
    let d = 5.0; // so breit ist der Griff
    let e = A3 + 2.0; // Ecken etwas größer, damit man sie leicht trifft
    let griffe = [
        (
            Rect::from_min_max(Pos2::new(f.left() + e, f.top()), Pos2::new(f.right() - e, f.top() + d)),
            R::North,
            C::ResizeVertical,
        ),
        (
            Rect::from_min_max(Pos2::new(f.left() + e, f.bottom() - d), Pos2::new(f.right() - e, f.bottom())),
            R::South,
            C::ResizeVertical,
        ),
        (
            Rect::from_min_max(Pos2::new(f.left(), f.top() + e), Pos2::new(f.left() + d, f.bottom() - e)),
            R::West,
            C::ResizeHorizontal,
        ),
        (
            Rect::from_min_max(Pos2::new(f.right() - d, f.top() + e), Pos2::new(f.right(), f.bottom() - e)),
            R::East,
            C::ResizeHorizontal,
        ),
        (Rect::from_min_size(f.left_top(), Vec2::splat(e)), R::NorthWest, C::ResizeNwSe),
        (Rect::from_min_size(Pos2::new(f.right() - e, f.top()), Vec2::splat(e)), R::NorthEast, C::ResizeNeSw),
        (Rect::from_min_size(Pos2::new(f.left(), f.bottom() - e), Vec2::splat(e)), R::SouthWest, C::ResizeNeSw),
        (Rect::from_min_size(f.right_bottom() - Vec2::splat(e), Vec2::splat(e)), R::SouthEast, C::ResizeNwSe),
    ];
    for (i, (rect, richtung, zeiger)) in griffe.into_iter().enumerate() {
        let a = ui.interact(rect, egui::Id::unique(("groesse", i)), Sense::drag()).on_hover_cursor(zeiger);
        if a.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(richtung));
        }
    }
}
