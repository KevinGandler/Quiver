// einstellungen/rahmen.rs — Titelleiste, Seitenleiste (Dock-Liste), Größe-ändern-Griffe und kleine Symbole.

use super::*;

impl EinstellungsApp {
    /// Titelleiste: zum Verschieben ziehen, rechts Minimieren + Schließen
    pub(super) fn titelleiste(&mut self, ui: &mut egui::Ui, fenster: Rect) {
        let leiste = Rect::from_min_size(fenster.min, Vec2::new(fenster.width() - 140.0, TITELLEISTE_HOEHE));
        let antwort = ui.interact(leiste, egui::Id::unique("titelleiste"), Sense::click_and_drag());
        if antwort.double_clicked() {
            // Doppelklick auf die Titelleiste = maximieren / wiederherstellen (wie bei Windows)
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!self.maximiert));
        } else if antwort.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        // Drei Knöpfe oben rechts: Minimieren, Maximieren, Schließen
        let knopf_groesse = Vec2::new(40.0, 30.0);
        let schliessen = Rect::from_min_size(Pos2::new(fenster.right() - 52.0, fenster.top() + 10.0), knopf_groesse);
        let maximieren = schliessen.translate(Vec2::new(-44.0, 0.0));
        let minimieren = maximieren.translate(Vec2::new(-44.0, 0.0));

        // Update gefunden? → kleines Schild links neben "Minimieren". Klick = automatisch installieren.
        self.titel_links = minimieren.left();
        let neu = match self.update_stand() {
            Some(update::Stand::Neu(v)) => Some(v),
            _ => None,
        };
        let da = ui.ctx().animate_bool_with_time(egui::Id::unique("update_schild"), neu.is_some(), 0.35);
        if let (Some(v), true) = (&neu, da > 0.0) {
            let installation = self.installation_stand();
            let (text, farbe, tipp) = match &installation {
                Some(Installation::Laeuft(p)) if *p > 0.0 => (
                    format!("Wird installiert … {:.0} %", p * 100.0),
                    o::AKZENT,
                    "Bitte kurz warten — Quiver startet gleich neu".to_string(),
                ),
                Some(Installation::Laeuft(_)) => (
                    "Wird installiert …".to_string(),
                    o::AKZENT,
                    "Bitte kurz warten — Quiver startet gleich neu".to_string(),
                ),
                Some(Installation::Fehler(f)) => {
                    ("Update fehlgeschlagen".to_string(), o::ROT, format!("{f} — Klick öffnet die Download-Seite"))
                }
                None => (
                    format!("Update {} installieren", v.version),
                    o::AKZENT,
                    "Lädt die neue Version und startet Quiver neu".to_string(),
                ),
            };
            let schrift = egui::FontId::proportional(13.0);
            let breite = ui.painter().layout_no_wrap(text.clone(), schrift.clone(), o::TEXT).size().x + 34.0;
            let rect = Rect::from_min_size(
                Pos2::new(minimieren.left() - 10.0 - breite + (1.0 - da) * 12.0, minimieren.top()),
                Vec2::new(breite, knopf_groesse.y),
            );
            self.titel_links = rect.left();
            let a = ui.interact(rect, egui::Id::unique("update_schild_klick"), Sense::click());
            let t = o::hover_anim(ui.ctx(), a.id, a.hovered());
            let p = ui.painter();
            p.rect_filled(
                rect,
                CornerRadius::same(15),
                o::deckkraft(o::mische(farbe, o::AKZENT_2, t * 0.6), (0.85 + 0.15 * t) * da),
            );
            // Fortschrittsbalken im Schild
            if let Some(Installation::Laeuft(fortschritt)) = installation {
                let balken = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fortschritt, rect.height()));
                p.rect_filled(balken, CornerRadius::same(15), o::deckkraft(Color32::WHITE, 0.18 * da));
            }
            // Pfeil nach unten (= herunterladen)
            let m = Pos2::new(rect.left() + 16.0, rect.center().y);
            let strich = Stroke::new(1.7, o::deckkraft(Color32::WHITE, da));
            p.line_segment([m + Vec2::new(0.0, -5.5), m + Vec2::new(0.0, 4.5)], strich);
            p.line_segment([m + Vec2::new(-4.0, 1.0), m + Vec2::new(0.0, 5.0)], strich);
            p.line_segment([m + Vec2::new(4.0, 1.0), m + Vec2::new(0.0, 5.0)], strich);
            p.text(
                Pos2::new(rect.left() + 27.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                schrift,
                o::deckkraft(Color32::WHITE, da),
            );
            if a.on_hover_text(tipp).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                match installation {
                    Some(Installation::Fehler(_)) => update::seite_oeffnen(v),
                    Some(Installation::Laeuft(_)) => {}
                    None => self.update_installieren(ui.ctx(), v.clone()),
                }
            }
        }

        for (nummer, rect) in [minimieren, maximieren, schliessen].into_iter().enumerate() {
            let ist_schliessen = nummer == 2;
            let a = ui.interact(rect, egui::Id::unique(("fensterknopf", nummer)), Sense::click());
            let t = o::hover_anim(ui.ctx(), a.id, a.hovered());
            let farbe = if ist_schliessen { o::ROT } else { Color32::from_rgb(50, 54, 72) };
            ui.painter().rect_filled(rect, CornerRadius::same(8), o::deckkraft(farbe, t));

            let mitte = rect.center();
            let strich = Stroke::new(1.6, o::mische(o::TEXT_LEISE, Color32::WHITE, t));
            let p = ui.painter();
            match nummer {
                0 => {
                    p.line_segment([mitte + Vec2::new(-6.0, 0.0), mitte + Vec2::new(6.0, 0.0)], strich);
                }
                1 if self.maximiert => {
                    // Wiederherstellen: zwei versetzte Rechtecke
                    let hinten = Rect::from_center_size(mitte + Vec2::new(1.5, -1.5), Vec2::splat(8.5));
                    let vorne = Rect::from_center_size(mitte + Vec2::new(-1.5, 1.5), Vec2::splat(8.5));
                    p.rect_stroke(hinten, CornerRadius::same(2), strich, StrokeKind::Middle);
                    p.rect_filled(
                        vorne,
                        CornerRadius::same(2),
                        o::mische(o::HINTERGRUND, Color32::from_rgb(50, 54, 72), t),
                    );
                    p.rect_stroke(vorne, CornerRadius::same(2), strich, StrokeKind::Middle);
                }
                1 => {
                    p.rect_stroke(
                        Rect::from_center_size(mitte, Vec2::splat(10.0)),
                        CornerRadius::same(2),
                        strich,
                        StrokeKind::Middle,
                    );
                }
                _ => {
                    let d = 5.0;
                    p.line_segment([mitte + Vec2::new(-d, -d), mitte + Vec2::new(d, d)], strich);
                    p.line_segment([mitte + Vec2::new(-d, d), mitte + Vec2::new(d, -d)], strich);
                }
            }

            if a.clicked() {
                let befehl = match nummer {
                    0 => egui::ViewportCommand::Minimized(true),
                    1 => egui::ViewportCommand::Maximized(!self.maximiert),
                    _ => egui::ViewportCommand::Close,
                };
                ui.ctx().send_viewport_cmd(befehl);
            }
        }
    }

    /// Linke Leiste: Logo, alle Docks, "Neues Dock", Allgemein
    pub(super) fn seitenleiste(&mut self, ui: &mut egui::Ui, leiste: Rect) {
        let painter = ui.painter().clone();
        let ctx = ui.ctx().clone();

        // Hintergrund (nur links abgerundet) + feine Trennlinie
        let r = if self.maximiert { 0 } else { 16 };
        painter.rect_filled(leiste, CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, o::SEITENLEISTE);
        painter
            .line_segment([leiste.right_top(), leiste.right_bottom()], Stroke::new(1.0, Color32::from_rgb(30, 32, 42)));

        // Logo + Name
        let logo = Rect::from_min_size(leiste.min + Vec2::new(22.0, 18.0), Vec2::splat(30.0));
        o::logo(&painter, logo);
        painter.text(
            Pos2::new(logo.right() + 12.0, logo.center().y - 7.0),
            egui::Align2::LEFT_CENTER,
            "Quiver",
            o::fett(18.0),
            o::TEXT,
        );
        painter.text(
            Pos2::new(logo.right() + 12.0, logo.center().y + 10.0),
            egui::Align2::LEFT_CENTER,
            "Einstellungen",
            egui::FontId::proportional(12.0),
            o::TEXT_LEISE,
        );

        // ── Einträge berechnen ──
        let x0 = leiste.left() + 12.0;
        let breite = leiste.width() - 24.0;
        let abschnitt = |y: f32, text: &str| {
            painter.text(
                Pos2::new(x0 + 8.0, y),
                egui::Align2::LEFT_CENTER,
                text,
                o::fett(10.5),
                o::deckkraft(o::TEXT_LEISE, 0.8),
            );
        };
        let mut liste: Vec<(Eintrag, Rect)> = Vec::new();
        let mut y = leiste.top() + 74.0;
        abschnitt(y + 8.0, "DOCKS");
        y += 22.0;
        for i in 0..self.config.docks.len() {
            liste.push((Eintrag::Dock(i), Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, 50.0))));
            y += 53.0;
        }
        if self.config.freier_platz().is_some() {
            liste.push((Eintrag::Neu, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, 38.0))));
            y += 41.0;
        }
        y += 12.0;
        abschnitt(y + 8.0, "PROGRAMM");
        y += 22.0;
        liste.push((Eintrag::Allgemein, Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, 42.0))));

        // ── Markierung ("Pille") gleitet zum gewählten Eintrag ──
        let gewaehlt = match self.seite {
            Seite::Dock => Eintrag::Dock(self.auswahl.min(self.config.docks.len().saturating_sub(1))),
            Seite::Allgemein => Eintrag::Allgemein,
        };
        if let Some((_, ziel)) = liste.iter().find(|(e, _)| *e == gewaehlt) {
            let y = self.markierung_y.zu(&ctx, ziel.top(), 16.0);
            let h = self.markierung_h.zu(&ctx, ziel.height(), 16.0);
            let pille = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(breite, h));
            painter.rect_filled(pille, CornerRadius::same(11), o::deckkraft(o::AKZENT, 0.16));
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(pille.left(), pille.top() + 12.0), Vec2::new(3.0, (h - 24.0).max(4.0))),
                CornerRadius::same(2),
                o::AKZENT,
            );
        }

        // ── Einträge malen + Klicks ──
        let schirme = lage::bildschirme();
        let mut geklickt = None;
        for (eintrag, rect) in &liste {
            let a = ui.interact(
                *rect,
                egui::Id::unique(("eintrag", format!("{:?}", eintrag_schluessel(*eintrag)))),
                Sense::click(),
            );
            let ist_gewaehlt = *eintrag == gewaehlt;
            let t = o::hover_anim(&ctx, a.id, a.hovered() && !ist_gewaehlt);
            painter.rect_filled(*rect, CornerRadius::same(11), o::deckkraft(Color32::WHITE, 0.04 * t));
            let aktiv = ctx.animate_bool_with_time(a.id.with("aktiv"), ist_gewaehlt, 0.2);
            let farbe = o::mische(o::mische(o::TEXT_LEISE, o::TEXT, t), Color32::WHITE, aktiv);
            let x = rect.left() + 16.0 + 3.0 * t; // rutscht beim Hover ein Stück nach rechts
            let p = painter.with_clip_rect(*rect);

            match *eintrag {
                Eintrag::Dock(i) => {
                    let d = &self.config.docks[i];
                    let farbe = if d.aktiv { farbe } else { o::deckkraft(farbe, 0.55) };
                    kante_symbol(&p, d.kante, Pos2::new(x + 10.0, rect.center().y), farbe);
                    let name = if d.name.trim().is_empty() { "Dock" } else { d.name.as_str() };
                    p.text(
                        Pos2::new(x + 32.0, rect.center().y - 8.0),
                        egui::Align2::LEFT_CENTER,
                        name,
                        egui::FontId::proportional(14.5),
                        farbe,
                    );
                    let info = if !d.aktiv { "Ausgeschaltet".to_string() } else { ort_text(d, &schirme) };
                    p.text(
                        Pos2::new(x + 32.0, rect.center().y + 10.0),
                        egui::Align2::LEFT_CENTER,
                        info,
                        egui::FontId::proportional(12.0),
                        o::deckkraft(o::TEXT_LEISE, 0.9),
                    );
                }
                Eintrag::Neu => {
                    let farbe = o::mische(o::deckkraft(o::TEXT_LEISE, 0.8), o::AKZENT, t);
                    plus_symbol(&p, Pos2::new(x + 10.0, rect.center().y), farbe);
                    p.text(
                        Pos2::new(x + 32.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        "Neues Dock",
                        egui::FontId::proportional(14.0),
                        farbe,
                    );
                }
                Eintrag::Allgemein => {
                    zahnrad_symbol(&p, Pos2::new(x + 10.0, rect.center().y), farbe);
                    p.text(
                        Pos2::new(x + 32.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        "Allgemein",
                        egui::FontId::proportional(14.5),
                        farbe,
                    );
                }
            }
            if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !ist_gewaehlt {
                geklickt = Some(*eintrag);
            }
        }

        match geklickt {
            Some(Eintrag::Dock(i)) => {
                self.auswahl = i;
                self.seite = Seite::Dock;
                self.loeschen = None;
                self.seitenwechsel.setze(0.0);
            }
            Some(Eintrag::Neu) => self.neues_dock(),
            Some(Eintrag::Allgemein) => {
                self.seite = Seite::Allgemein;
                self.seitenwechsel.setze(0.0);
            }
            None => {}
        }

        // Ganz unten: Version
        painter.text(
            Pos2::new(leiste.left() + 22.0, leiste.bottom() - 22.0),
            egui::Align2::LEFT_CENTER,
            format!("Version {}", env!("CARGO_PKG_VERSION")),
            egui::FontId::proportional(11.5),
            o::deckkraft(o::TEXT_LEISE, 0.6),
        );
    }

    /// Neues Dock am nächsten freien Platz anlegen (übernimmt den Look des gewählten Docks)
    pub(super) fn neues_dock(&mut self) {
        let Some((bildschirm, kante)) = self.config.freier_platz() else { return };
        let einstellungen = self.dock().einstellungen.clone();
        let mut neu = DockConfig {
            id: self.config.neue_id(),
            name: format!("Dock {}", self.config.docks.len() + 1),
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
        self.auswahl = self.config.docks.len() - 1;
        self.seite = Seite::Dock;
        self.reiter = Reiter::Platz;
        self.seitenwechsel.setze(0.0);
    }

    // ── Live-Vorschau ───────────────────────────────────────
}

/// Unsichtbare Griffe an den Rändern und Ecken: dort lässt sich die Fenstergröße ziehen
/// (wir haben keinen normalen Windows-Rahmen, darum machen wir das selbst)
pub(super) fn groesse_aendern_griffe(ui: &mut egui::Ui, f: Rect) {
    use egui::{CursorIcon as C, ResizeDirection as R};
    let d = 6.0; // so breit ist der Griff
    let e = 14.0; // Ecken etwas größer, damit man sie leicht trifft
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

/// Kurzbeschreibung, wo ein Dock sitzt: "Unten" bzw. "Unten · Bildschirm 2"
pub(super) fn ort_text(d: &DockConfig, schirme: &[lage::Bildschirm]) -> String {
    if schirme.len() > 1 {
        let schirm = lage::aufloesen(schirme, &d.bildschirm);
        let nummer = schirme.iter().position(|b| b.name == schirm.name).unwrap_or(0) + 1;
        format!("{} · Bildschirm {nummer}", d.kante.name())
    } else {
        d.kante.name().to_string()
    }
}

/// Für die Klick-Kennung eines Leisten-Eintrags
pub(super) fn eintrag_schluessel(e: Eintrag) -> (u8, usize) {
    match e {
        Eintrag::Dock(i) => (0, i),
        Eintrag::Neu => (1, 0),
        Eintrag::Allgemein => (2, 0),
    }
}

/// Mini-Bildschirm mit einem Balken an der Kante, an der das Dock sitzt
pub(super) fn kante_symbol(p: &egui::Painter, kante: Kante, mitte: Pos2, farbe: Color32) {
    let schirm = Rect::from_center_size(mitte, Vec2::new(20.0, 15.0));
    p.rect_stroke(schirm, CornerRadius::same(3), Stroke::new(1.4, o::deckkraft(farbe, 0.7)), StrokeKind::Middle);
    let balken = match kante {
        Kante::Unten => Rect::from_center_size(Pos2::new(mitte.x, schirm.bottom() - 3.0), Vec2::new(11.0, 3.0)),
        Kante::Oben => Rect::from_center_size(Pos2::new(mitte.x, schirm.top() + 3.0), Vec2::new(11.0, 3.0)),
        Kante::Links => Rect::from_center_size(Pos2::new(schirm.left() + 3.0, mitte.y), Vec2::new(3.0, 8.0)),
        Kante::Rechts => Rect::from_center_size(Pos2::new(schirm.right() - 3.0, mitte.y), Vec2::new(3.0, 8.0)),
    };
    p.rect_filled(balken, CornerRadius::same(1), farbe);
}

pub(super) fn plus_symbol(p: &egui::Painter, mitte: Pos2, farbe: Color32) {
    let strich = Stroke::new(1.6, farbe);
    p.circle_stroke(mitte, 8.5, Stroke::new(1.2, o::deckkraft(farbe, 0.6)));
    p.line_segment([mitte + Vec2::new(-4.0, 0.0), mitte + Vec2::new(4.0, 0.0)], strich);
    p.line_segment([mitte + Vec2::new(0.0, -4.0), mitte + Vec2::new(0.0, 4.0)], strich);
}

pub(super) fn zahnrad_symbol(p: &egui::Painter, mitte: Pos2, farbe: Color32) {
    p.circle_stroke(mitte, 4.2, Stroke::new(1.6, farbe));
    for i in 0..8 {
        let winkel = i as f32 * std::f32::consts::TAU / 8.0;
        let richtung = Vec2::new(winkel.cos(), winkel.sin());
        p.line_segment([mitte + richtung * 5.8, mitte + richtung * 8.4], Stroke::new(2.2, farbe));
    }
}
