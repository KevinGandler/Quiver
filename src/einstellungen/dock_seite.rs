// einstellungen/dock_seite.rs — Seite eines Docks: Live-Vorschau und die Reiter Platz / Größe / Look / Verhalten.

use super::*;

impl EinstellungsApp {
    /// Zeigt eine verkleinerte "Tapete" mit dem gewählten Dock an seiner Kante —
    /// reagiert live auf alle Regler und auf die Maus (Welle, Hover).
    pub(super) fn vorschau(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let dock = self.dock().clone();
        let e = &dock.einstellungen;
        let kante = dock.kante;
        let waagrecht = kante.waagrecht();

        let breite = ui.available_width();
        // Größeres Fenster → größere Vorschau
        let hoehe = (self.fenster_hoehe * 0.24).clamp(150.0, 260.0);
        let (rahmen, _) = ui.allocate_exact_size(Vec2::new(breite, hoehe), Sense::hover());
        let painter = ui.painter_at(rahmen.expand(2.0));

        // Tapete mit Farbverlauf (+ Taskleiste, wenn das Dock unten sitzt)
        o::verlauf(&painter, rahmen, Color32::from_rgb(30, 58, 120), Color32::from_rgb(92, 42, 120));
        let mut bereich = rahmen;
        if kante == Kante::Unten {
            let taskleiste = Rect::from_min_max(Pos2::new(rahmen.left(), rahmen.bottom() - 14.0), rahmen.max);
            painter.rect_filled(taskleiste, 0.0, Color32::from_rgba_unmultiplied(10, 10, 16, 200));
            bereich.max.y -= 14.0;
        }

        // Werte weich nachführen
        let v = &mut self.vorschau;
        let groesse = v.groesse.zu(&ctx, e.icon_groesse as f32, 14.0);
        let abstand = v.abstand.zu(&ctx, e.icon_abstand as f32, 14.0);
        let innen = v.innen.zu(&ctx, e.innenabstand as f32, 14.0);
        let radius = v.radius.zu(&ctx, e.ecken_radius, 14.0);
        let unten = v.unten.zu(&ctx, e.abstand_unten as f32, 14.0).min(60.0);

        // Wie stark verkleinern, damit alles reinpasst?
        let anzahl = if self.icons.is_empty() { 4 } else { self.icons.len() };
        let laenge = 2.0 * innen + anzahl as f32 * groesse + (anzahl - 1) as f32 * abstand;
        let dicke = 2.0 * innen + groesse;
        let extra = groesse * (e.hover_zoom - 1.0);
        let (platz_lang, platz_quer) = if waagrecht {
            (bereich.width() - 30.0, bereich.height() - 30.0)
        } else {
            (bereich.height() - 24.0, bereich.width() - 30.0)
        };
        let m = (platz_lang / (laenge + 2.0 * extra)).min(platz_quer / (dicke + extra + unten)).min(1.0);
        let (g, a, i, k) = (groesse * m, abstand * m, innen * m, unten * m);

        // Dock-Koordinaten (u = entlang, w = von der Kante weg) → Vorschau-Rechteck
        let abbilden = |u: f32, w: f32, lang: f32, quer: f32| -> Rect {
            match kante {
                Kante::Unten => Rect::from_min_size(Pos2::new(u, bereich.bottom() - w - quer), Vec2::new(lang, quer)),
                Kante::Oben => Rect::from_min_size(Pos2::new(u, bereich.top() + w), Vec2::new(lang, quer)),
                Kante::Links => Rect::from_min_size(Pos2::new(bereich.left() + w, u), Vec2::new(quer, lang)),
                Kante::Rechts => Rect::from_min_size(Pos2::new(bereich.right() - w - quer, u), Vec2::new(quer, lang)),
            }
        };
        // Position entlang der Kante (0 = Anfang, 0.5 = Mitte, 1 = Ende) — wie auf dem echten Bildschirm
        let (anfang, ende) = if waagrecht {
            (bereich.left() + 8.0, bereich.right() - 8.0)
        } else {
            (bereich.top() + 8.0, bereich.bottom() - 8.0)
        };
        let pos = self.lage_anim.zu(&ctx, dock.position, 14.0);
        let mitte_u = anfang + laenge * m / 2.0 + pos * ((ende - anfang) - laenge * m).max(0.0);
        let maus_u = ui.ctx().pointer_hover_pos().and_then(|p| {
            let basis = abbilden(mitte_u - laenge * m / 2.0, k, laenge * m, dicke * m);
            basis.expand(4.0).contains(p).then_some(if waagrecht { p.x } else { p.y })
        });

        // 1) Zoom je Icon (Welle: Nachbarn wachsen mit)
        let erster = mitte_u - laenge * m / 2.0 + i + g / 2.0;
        let mut zooms = Vec::with_capacity(anzahl);
        let mut unter_maus = None;
        for n in 0..anzahl {
            let entfernung = maus_u.map(|mu| (mu - (erster + n as f32 * (g + a))).abs() / (g + a).max(1.0));
            if entfernung.is_some_and(|d| d <= 0.5) {
                unter_maus = Some(n);
            }
            let ziel = match entfernung {
                Some(d) if e.welle => (-(d * d)).exp(),
                Some(d) if d <= 0.5 => 1.0,
                _ => 0.0,
            };
            let t = self.vorschau.zoom.entry(n).or_default().zu(&ctx, ziel, 18.0);
            zooms.push(1.0 + (e.hover_zoom - 1.0) * t);
        }

        // 2) Dock-Hintergrund (wächst mit der Welle)
        let laengen: Vec<f32> = zooms.iter().map(|z| g * z).collect();
        let gesamt = laengen.iter().sum::<f32>() + (anzahl - 1) as f32 * a;
        let hg = abbilden(mitte_u - gesamt / 2.0 - i, k, gesamt + 2.0 * i, dicke * m);
        let ecken = CornerRadius::same((radius * m).min(hg.width().min(hg.height()) / 2.0) as u8);
        painter.rect_filled(hg, ecken, o::farbe(e.hintergrund));
        painter.rect_stroke(hg, ecken, Stroke::new(1.0, o::farbe(e.rand)), StrokeKind::Inside);

        // 3) Icons (an der Kante bündig, wachsen nach innen)
        let platzhalter = [o::AKZENT, Color32::from_rgb(255, 150, 60), Color32::from_rgb(60, 200, 130), o::AKZENT_2];
        let mut u = mitte_u - gesamt / 2.0;
        for n in 0..anzahl {
            let l = laengen[n];
            let rect = abbilden(u, k + i, l, l);
            u += l + a;

            let kachel = self.vorschau.kachel.entry(n).or_default().zu(
                &ctx,
                if unter_maus == Some(n) { 1.0 } else { 0.0 },
                14.0,
            );
            if kachel > 0.01 {
                painter.rect_filled(
                    rect.expand(4.0 * m),
                    CornerRadius::same((l * 0.25) as u8),
                    o::deckkraft(o::farbe(e.hover_farbe), kachel),
                );
            }
            match self.icons.get(n) {
                Some(tex) => {
                    painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    painter.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), platzhalter[n % 4]);
                }
            }
        }

        // Runde Ecken: Rand in Hintergrundfarbe drüber malen
        painter.rect_stroke(rahmen, CornerRadius::same(14), Stroke::new(8.0, o::HINTERGRUND), StrokeKind::Outside);
        painter.rect_stroke(rahmen, CornerRadius::same(14), Stroke::new(1.0, o::KARTE_RAND), StrokeKind::Inside);
        let hinweis = if self.config.docks.len() > 1 {
            format!("LIVE-VORSCHAU · {}", dock.name.to_uppercase())
        } else {
            "LIVE-VORSCHAU".into()
        };
        let ecke = if kante == Kante::Oben {
            rahmen.left_bottom() + Vec2::new(14.0, -22.0)
        } else if kante == Kante::Links {
            rahmen.right_top() + Vec2::new(-200.0, 12.0)
        } else {
            rahmen.left_top() + Vec2::new(14.0, 12.0)
        };
        painter.text(
            ecke,
            egui::Align2::LEFT_TOP,
            hinweis,
            egui::FontId::proportional(10.5),
            o::deckkraft(Color32::WHITE, 0.55),
        );
        ui.add_space(12.0);
    }

    // ── Seite eines Docks ───────────────────────────────────

    /// Kopf: Name + wo es sitzt, rechts der Ein/Aus-Schalter
    pub(super) fn dock_kopf(&mut self, ui: &mut egui::Ui) {
        let schirme = lage::bildschirme();
        let dock = self.dock();
        let name = if dock.name.trim().is_empty() { "Dock".to_string() } else { dock.name.clone() };
        let anzahl = dock.apps.iter().filter(|a| !a.ist_trenner()).count();
        let info = format!("{} · {} {}", ort_text(dock, &schirme), anzahl, if anzahl == 1 { "App" } else { "Apps" });
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new(name).heading().strong());
                ui.label(egui::RichText::new(info).color(o::TEXT_LEISE));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dock = self.dock();
                o::kippschalter(ui, &mut dock.aktiv).on_hover_text("Ausgeschaltete Docks behalten ihre Apps");
                ui.add_space(4.0);
                let text = if dock.aktiv { "Eingeschaltet" } else { "Ausgeschaltet" };
                ui.label(egui::RichText::new(text).color(o::TEXT_LEISE));
            });
        });
        ui.add_space(12.0);
    }

    /// Reiter "Platzierung": Kante, Bildschirm, Position, Name, Löschen
    pub(super) fn reiter_platz(&mut self, ui: &mut egui::Ui) {
        let d = self.auswahl.min(self.config.docks.len() - 1);
        let schirme = lage::bildschirme();
        // Gespeicherter Name eines Bildschirms: Hauptbildschirm = "" (siehe lage.rs)
        let speichername = |b: &lage::Bildschirm| if b.haupt { String::new() } else { b.name.clone() };
        // Sitzt an Kante k auf Bildschirm b schon ein anderes Dock?
        let besetzt = |k: Kante, b: &lage::Bildschirm| {
            self.config
                .docks
                .iter()
                .enumerate()
                .any(|(j, x)| j != d && x.kante == k && lage::aufloesen(&schirme, &x.bildschirm).name == b.name)
        };
        let mein_schirm = lage::aufloesen(&schirme, &self.config.docks[d].bildschirm).clone();
        let meine_kante = self.config.docks[d].kante;
        let belegt: Vec<bool> = Kante::ALLE.iter().map(|k| besetzt(*k, &mein_schirm)).collect();
        let schirm_belegt: Vec<bool> = schirme.iter().map(|b| besetzt(meine_kante, b)).collect();
        let id = self.config.docks[d].id;

        o::karte(ui, "Ort", |ui| {
            let dock = &mut self.config.docks[d];
            o::zeile(ui, "Bildschirmkante", "Links & rechts = senkrecht", |ui| {
                let namen: Vec<String> = Kante::ALLE.iter().map(|k| k.name().to_string()).collect();
                let jetzt = Kante::ALLE.iter().position(|k| *k == dock.kante).unwrap_or(0);
                if let Some(neu) = o::segmente(ui, egui::Id::unique(("kante", id)), &namen, jetzt, &belegt) {
                    dock.kante = Kante::ALLE[neu];
                }
            });
            if schirme.len() > 1 {
                o::trenner(ui);
                let info = schirme
                    .iter()
                    .enumerate()
                    .map(|(i, b)| format!("{} = {}", i + 1, b.aufloesung()))
                    .collect::<Vec<_>>()
                    .join(", ");
                o::zeile(ui, "Bildschirm", &format!("1 = Hauptbildschirm · {info}"), |ui| {
                    let namen: Vec<String> = (1..=schirme.len()).map(|i| i.to_string()).collect();
                    let jetzt = schirme.iter().position(|b| b.name == mein_schirm.name).unwrap_or(0);
                    if let Some(neu) = o::segmente(ui, egui::Id::unique(("schirm", id)), &namen, jetzt, &schirm_belegt)
                    {
                        dock.bildschirm = speichername(&schirme[neu]);
                    }
                });
            }
        });

        let umfeld = lage::umfeld_aus_config(&self.config, d);
        let dock = &mut self.config.docks[d];
        let max_abstand = lage::max_abstand_einstellung(dock.kante, &dock.einstellungen, &umfeld).max(0);
        let entlang = if dock.kante.waagrecht() { "Links / rechts" } else { "Oben / unten" };
        let quer = match dock.kante {
            Kante::Unten => "Abstand nach oben",
            Kante::Oben => "Abstand nach unten",
            Kante::Links => "Abstand nach rechts",
            Kante::Rechts => "Abstand nach links",
        };
        o::karte(ui, "Position", |ui| {
            o::regler(ui, entlang, "Wo das Dock entlang der Kante sitzt", &mut dock.position, 0.0..=1.0, |v| {
                if (v - 0.5).abs() < 0.005 {
                    "Mitte".into()
                } else {
                    format!("{:.0} %", v * 100.0)
                }
            });
            o::trenner(ui);
            o::regler(
                ui,
                quer,
                "Wie weit das Dock vom Bildschirmrand weg ist",
                &mut dock.einstellungen.abstand_unten,
                0..=max_abstand,
                |v| format!("{v:.0} px"),
            );
            o::trenner(ui);
            o::schalter(ui, "Fixiert", "Aus = Dock am Hintergrund mit der Maus verschieben", &mut dock.fixiert);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if o::knopf(ui, "Zentrieren", o::AKZENT).clicked() {
                    dock.position = 0.5;
                }
                if o::knopf(ui, "An den Rand", o::AKZENT).clicked() {
                    dock.einstellungen.abstand_unten = Einstellungen::default().abstand_unten;
                }
            });
            ui.add_space(2.0);
        });

        let anzahl = self.config.docks.len();
        let mut loeschen = false;
        o::karte(ui, "Dock", |ui| {
            let dock = &mut self.config.docks[d];
            o::text_zeile(ui, "Name", "Steht links in der Leiste", &mut dock.name);
            if anzahl > 1 {
                o::trenner(ui);
                let bestaetigen = self.loeschen == Some(id);
                o::zeile(ui, "Dock löschen", "Die Apps darin sind dann auch weg", |ui| {
                    let text = if bestaetigen { "Wirklich löschen?" } else { "Löschen" };
                    if o::knopf(ui, text, o::ROT).clicked() {
                        if bestaetigen {
                            loeschen = true;
                        } else {
                            self.loeschen = Some(id);
                        }
                    }
                });
            }
        });
        if loeschen {
            self.config.docks.remove(d);
            self.loeschen = None;
            self.auswahl = self.auswahl.min(self.config.docks.len() - 1);
            self.seitenwechsel.setze(0.0);
        }
    }

    /// Reiter "Größe & Form": Icons, Abstände, Rundung
    pub(super) fn reiter_groesse(&mut self, ui: &mut egui::Ui) {
        // Wie viel Platz hat dieses Dock auf seinem Bildschirm?
        let i = self.auswahl.min(self.config.docks.len() - 1);
        let umfeld = lage::umfeld_aus_config(&self.config, i);
        let d = &self.config.docks[i];
        let max = lage::max_icons(d.kante, &d.einstellungen, &umfeld);
        let echt = lage::icon_px(d.kante, &d.einstellungen, d.apps.len(), &umfeld) / umfeld.s;
        let anzahl = d.apps.len();
        let verkleinert = echt + 0.5 < d.einstellungen.icon_groesse as f32;

        let e = &mut self.dock().einstellungen;
        o::karte(ui, "Icons", |ui| {
            o::regler(ui, "Icon-Größe", "Bei 100 % Windows-Skalierung", &mut e.icon_groesse, 24..=128, |v| {
                format!("{v:.0} px")
            });
            o::trenner(ui);
            o::regler(ui, "Abstand", "Platz zwischen zwei Icons", &mut e.icon_abstand, 0..=40, |v| {
                format!("{v:.0} px")
            });
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!("Belegt: {anzahl} von höchstens {max} Icons auf diesem Bildschirm"))
                    .size(12.5)
                    .color(o::TEXT_LEISE),
            );
            if verkleinert {
                ui.label(
                    egui::RichText::new(format!(
                        "Damit alle Platz haben, werden die Icons gerade auf {echt:.0} px verkleinert."
                    ))
                    .size(12.5)
                    .color(Color32::from_rgb(255, 190, 90)),
                );
            }
            ui.add_space(2.0);
        });
        o::karte(ui, "Form", |ui| {
            o::regler(ui, "Ecken-Radius", "Wie rund das Dock ist", &mut e.ecken_radius, 0.0..=60.0, |v| {
                format!("{v:.0} px")
            });
            o::trenner(ui);
            o::regler(ui, "Innenabstand", "Platz zwischen Icons und Rand", &mut e.innenabstand, 0..=40, |v| {
                format!("{v:.0} px")
            });
        });
    }

    /// Reiter "Look": fertige Looks, eigene Farben, zurücksetzen
    pub(super) fn reiter_look(&mut self, ui: &mut egui::Ui) {
        let e = &mut self.dock().einstellungen;

        // Fertige Looks als Kärtchen
        o::karte(ui, "Fertige Looks", |ui| {
            let looks: [(&str, [u8; 4], [u8; 4], [u8; 4]); 5] = [
                ("Dunkel", [25, 25, 30, 190], [255, 255, 255, 40], [255, 255, 255, 35]),
                ("Glas", [255, 255, 255, 45], [255, 255, 255, 90], [255, 255, 255, 60]),
                ("Mitternacht", [15, 23, 42, 220], [99, 102, 241, 120], [99, 102, 241, 70]),
                ("Neon", [10, 10, 18, 215], [0, 255, 200, 170], [0, 255, 200, 60]),
                ("Hell", [240, 240, 245, 215], [0, 0, 0, 30], [0, 0, 0, 25]),
            ];
            let breite = (ui.available_width() - 4.0 * 10.0) / 5.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (i, (name, hg, rand, hover)) in looks.iter().enumerate() {
                    let (rect, a) = ui.allocate_exact_size(Vec2::new(breite, 78.0), Sense::click());
                    let t = o::hover_anim(ui.ctx(), a.id, a.hovered());
                    let aktiv = e.hintergrund == *hg && e.rand == *rand;
                    let rect = rect.translate(Vec2::new(0.0, -3.0 * t)); // hebt sich beim Hover an

                    // Mini-Tapete + Mini-Dock
                    let p = ui.painter();
                    let bild = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 52.0));
                    p.rect_filled(
                        bild,
                        CornerRadius::same(10),
                        if i == 4 { Color32::from_rgb(120, 140, 190) } else { Color32::from_rgb(45, 60, 110) },
                    );
                    let mini = Rect::from_center_size(
                        bild.center() + Vec2::new(0.0, 8.0),
                        Vec2::new(bild.width() * 0.7, 18.0),
                    );
                    p.rect_filled(mini, CornerRadius::same(6), o::farbe(*hg));
                    p.rect_stroke(mini, CornerRadius::same(6), Stroke::new(1.0, o::farbe(*rand)), StrokeKind::Inside);
                    for k in 0..3 {
                        let punkt = Rect::from_center_size(
                            mini.center() + Vec2::new((k as f32 - 1.0) * 16.0, 0.0),
                            Vec2::splat(10.0),
                        );
                        p.rect_filled(
                            punkt,
                            CornerRadius::same(3),
                            [o::AKZENT, Color32::from_rgb(255, 150, 60), Color32::from_rgb(60, 200, 130)][k],
                        );
                    }
                    let rand_farbe = if aktiv { o::AKZENT } else { o::mische(o::KARTE_RAND, o::TEXT_LEISE, t) };
                    p.rect_stroke(
                        bild,
                        CornerRadius::same(10),
                        Stroke::new(if aktiv { 2.0 } else { 1.0 }, rand_farbe),
                        StrokeKind::Inside,
                    );
                    p.text(
                        Pos2::new(rect.center().x, bild.bottom() + 14.0),
                        egui::Align2::CENTER_CENTER,
                        *name,
                        egui::FontId::proportional(13.0),
                        if aktiv { o::TEXT } else { o::mische(o::TEXT_LEISE, o::TEXT, t) },
                    );

                    if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        e.hintergrund = *hg;
                        e.rand = *rand;
                        e.hover_farbe = *hover;
                    }
                }
            });
        });

        o::karte(ui, "Eigene Farben", |ui| {
            o::farb_zeile(ui, "Hintergrund", "Farbe + Durchsichtigkeit", &mut e.hintergrund);
            o::trenner(ui);
            o::farb_zeile(ui, "Rand", "Feine Linie ums Dock", &mut e.rand);
            o::trenner(ui);
            o::farb_zeile(ui, "Hover-Kachel", "Hinter dem Icon unter der Maus", &mut e.hover_farbe);
        });

        o::karte(ui, "Zurücksetzen", |ui| {
            o::zeile(ui, "Standard-Aussehen", "Größe, Form, Farben und Verhalten — die Position bleibt", |ui| {
                if o::knopf(ui, "Zurücksetzen", o::ROT).clicked() {
                    let abstand = e.abstand_unten;
                    *e = Einstellungen::default();
                    e.abstand_unten = abstand;
                }
            });
        });
    }

    /// Reiter "Verhalten": Hover, Namen, Punkte, Ebene, Ausblenden
    pub(super) fn reiter_verhalten(&mut self, ui: &mut egui::Ui) {
        let id = self.dock().id;
        let dock = self.dock();
        o::karte(ui, "Maus", |ui| {
            let e = &mut dock.einstellungen;
            o::regler(ui, "Zoom", "Probier's oben in der Vorschau aus", &mut e.hover_zoom, 1.0..=1.8, |v| {
                format!("{:.0} %", v * 100.0)
            });
            o::trenner(ui);
            o::schalter(ui, "Welle", "Nachbar-Icons wachsen mit — wie beim Mac", &mut e.welle);
            o::trenner(ui);
            o::schalter(
                ui,
                "Namen anzeigen",
                "Kleines Schild mit dem App-Namen beim Drüberfahren",
                &mut e.namen_zeigen,
            );
        });
        o::karte(ui, "Anzeige", |ui| {
            o::schalter(
                ui,
                "Laufende Apps markieren",
                "Punkt unter Apps, die gerade geöffnet sind",
                &mut dock.einstellungen.laeuft_punkt,
            );
            o::trenner(ui);
            o::zeile(ui, "Ebene", "Nur Desktop = liegt hinter allen Fenstern", |ui| {
                let namen = ["Immer oben".to_string(), "Nur Desktop".to_string()];
                if let Some(neu) =
                    o::segmente(ui, egui::Id::unique(("ebene", id)), &namen, dock.nur_desktop as usize, &[])
                {
                    dock.nur_desktop = neu == 1;
                }
            });
            o::trenner(ui);
            o::schalter(
                ui,
                "Automatisch ausblenden",
                "Fährt in den Rand, wenn die Maus weg ist — Maus an den Rand holt es zurück",
                &mut dock.auto_ausblenden,
            );
        });
    }

    // ── Seite "Allgemein" ───────────────────────────────────
}
