// einstellungen/seite_dock.rs — die Seite eines Docks:
// Kopf (Name, Ein/Aus, Löschen), Live-Vorschau, Reiter Apps / Platzierung / Aussehen / Verhalten.
// (Der Reiter "Apps" steht in seite_apps.rs.)

use super::bausteine::{self as b, Art};
use super::symbole;
use super::thema::{self as t, A1, A2, A3, A4};
use super::{EinstellungsApp, Reiter, Seite};
use crate::config::{EigenerLook, Einstellungen, Kante};
use crate::lage;
use crate::sprache::{tr, trf, trk};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

/// Ein fertiger Look: Name, Hintergrund, Rand, Hover-Kachel
type Look = (&'static str, [u8; 4], [u8; 4], [u8; 4]);

const LOOKS: [Look; 5] = [
    (trk("Dunkel"), [25, 25, 30, 190], [255, 255, 255, 40], [255, 255, 255, 35]),
    (trk("Glas"), [255, 255, 255, 45], [255, 255, 255, 90], [255, 255, 255, 60]),
    (trk("Mitternacht"), [15, 23, 42, 220], [99, 102, 241, 120], [99, 102, 241, 70]),
    (trk("Neon"), [10, 10, 18, 215], [0, 255, 200, 170], [0, 255, 200, 60]),
    (trk("Hell"), [240, 240, 245, 215], [0, 0, 0, 30], [0, 0, 0, 25]),
];

impl EinstellungsApp {
    pub(super) fn seite_dock(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let i = self.index();
        self.dock_kopf(ui);
        ui.add_space(A4);

        let hoehe = self.vorschau_hoehe(ui);
        self.vorschau.zeigen(ui, &self.config, i, hoehe);

        let namen: Vec<&str> = Reiter::ALLE.iter().map(|r| r.name()).collect();
        let jetzt = Reiter::ALLE.iter().position(|r| *r == self.reiter).unwrap_or(0);
        if let Some(neu) = b::reiter(ui, egui::Id::unique("dock_reiter"), &namen, jetzt) {
            self.reiter = Reiter::ALLE[neu];
            self.reiterwechsel.setze(0.0);
        }

        let r = self.reiterwechsel.zu(&ctx, 1.0, 14.0);
        let reiter = self.reiter;
        b::rollbereich(ui, ("dock_inhalt", reiter as u8), |ui| {
            ui.multiply_opacity(r);
            ui.add_space(A4 + A1);
            match reiter {
                Reiter::Apps => self.reiter_apps(ui),
                Reiter::Platzierung => self.reiter_platzierung(ui),
                Reiter::Aussehen => self.reiter_aussehen(ui),
                Reiter::Verhalten => self.reiter_verhalten(ui),
            }
        });
    }

    /// Höhe der Vorschau: wächst mit dem Fenster, lässt aber immer genug Platz für die Einstellungen.
    /// Senkrechte Docks brauchen mehr Höhe. (Hängt NICHT von den Reglern ab → nichts springt.)
    pub(super) fn vorschau_hoehe(&self, ui: &egui::Ui) -> f32 {
        let waagrecht = self.config.docks[self.index()].kante.waagrecht();
        let (anteil, max) = if waagrecht { (0.23, 170.0) } else { (0.36, 290.0) };
        (ui.available_height() * anteil).clamp(110.0, max)
    }

    /// Kopf: Name (zum Umbenennen anklicken), wo es sitzt, rechts Ein/Aus + Löschen
    fn dock_kopf(&mut self, ui: &mut egui::Ui) {
        let schirme = lage::bildschirme();
        let darf_loeschen = self.config.docks.len() > 1;
        let i = self.index();
        let id = self.config.docks[i].id;
        let breite = ui.available_width();
        let (kopf, _) = ui.allocate_exact_size(Vec2::new(breite, b::KOPF_HOEHE), Sense::hover());
        let zeile = Rect::from_min_size(kopf.min, Vec2::new(breite, 38.0));

        // Rechts: Ein/Aus + Löschen (feste Breite → der Name bekommt den Rest)
        let rechts_b = if breite > 420.0 { 170.0 } else { 90.0 };
        let rechts = Rect::from_min_max(Pos2::new(zeile.right() - rechts_b, zeile.top()), zeile.max);
        let mut loeschen = false;
        let mut r = ui.new_child(
            egui::UiBuilder::new().max_rect(rechts).layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        r.spacing_mut().item_spacing.x = A2;
        if darf_loeschen {
            let scharf = self.loeschen == Some(id);
            let a = b::symbol_knopf(&mut r, egui::Id::unique(("kopf_muell", id)), 32.0, scharf, symbole::muell);
            if scharf && !a.hovered() {
                self.loeschen = None; // Maus weg → wieder entschärft
            }
            let tipp = if scharf {
                tr("Nochmal klicken zum Löschen — die Apps darin sind dann auch weg")
            } else {
                tr("Dock löschen")
            };
            if a.on_hover_text(tipp).clicked() {
                if scharf {
                    loeschen = true;
                } else {
                    self.loeschen = Some(id);
                }
            }
            r.add_space(A1);
        }
        let dock = &mut self.config.docks[i];
        b::kippschalter(&mut r, &mut dock.aktiv).on_hover_text(tr("Ausgeschaltete Docks behalten ihre Apps"));
        if breite > 420.0 {
            let text = if dock.aktiv { tr("Eingeschaltet") } else { tr("Ausgeschaltet") };
            r.label(egui::RichText::new(text).size(t::S_HINWEIS).color(t::text_2()));
        }

        // Links: Name — sieht aus wie ein Titel, ist aber ein Eingabefeld
        let schrift = t::fett(t::S_TITEL);
        let anzeige = if dock.name.is_empty() { tr("Dock").to_string() } else { dock.name.clone() };
        let text_b = ui.painter().layout_no_wrap(anzeige, schrift.clone(), t::text()).size().x;
        let feld_b = (text_b + 30.0).clamp(80.0, (breite - rechts_b - A3).max(80.0));
        let links = Rect::from_min_max(zeile.min, Pos2::new(zeile.left() + feld_b, zeile.bottom()));
        let mut l = ui
            .new_child(egui::UiBuilder::new().max_rect(links).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let grund = l.painter().add(egui::Shape::Noop);
        let antwort = l.add(
            egui::TextEdit::singleline(&mut dock.name)
                .font(schrift)
                .frame(egui::Frame::NONE)
                .desired_width(feld_b)
                .char_limit(24)
                .hint_text(tr("Dock"))
                .id(egui::Id::unique(("dock_name", id))),
        );
        let h = b::hover_anim(ui.ctx(), antwort.id.with("h"), antwort.hovered() || antwort.has_focus());
        let farbe = if antwort.has_focus() { t::feld() } else { t::deckkraft(t::flaeche_hover(), h) };
        let feld = antwort.rect.expand2(Vec2::new(6.0, 3.0)); // Hintergrund etwas größer als der Text
        l.painter().set(grund, egui::Shape::rect_filled(feld, CornerRadius::same(t::R_MITTEL), farbe));
        if antwort.has_focus() {
            l.painter().rect_stroke(
                feld,
                CornerRadius::same(t::R_MITTEL),
                Stroke::new(1.0, t::akzent()),
                StrokeKind::Inside,
            );
        }
        antwort.on_hover_text(tr("Klicken zum Umbenennen"));

        // Untertitel: wo + wie viele Apps
        let dock = &self.config.docks[i];
        let anzahl = dock.apps.iter().filter(|a| !a.ist_trenner()).count();
        let apps = if anzahl == 1 { tr("1 App").to_string() } else { trf("{anzahl} Apps", &[("anzahl", &anzahl)]) };
        let info = format!("{} · {apps}", ort_text(dock, &schirme));
        ui.painter().text(
            Pos2::new(kopf.left(), kopf.top() + 46.0),
            egui::Align2::LEFT_CENTER,
            info,
            t::normal(t::S_HINWEIS + 0.5),
            t::text_2(),
        );
        if loeschen {
            self.dock_loeschen(i);
        }
    }

    // ── Reiter "Platzierung" ────────────────────────────────

    pub(super) fn reiter_platzierung(&mut self, ui: &mut egui::Ui) {
        let d = self.index();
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
        let umfeld = lage::umfeld_aus_config(&self.config, d);

        let dock = &mut self.config.docks[d];
        b::gruppe(ui, tr("Ort"), |g| {
            let namen: Vec<&str> = Kante::ALLE.iter().map(|k| k.name()).collect();
            let jetzt = Kante::ALLE.iter().position(|k| *k == dock.kante).unwrap_or(0);
            let tipp = tr("Hier sitzt schon ein anderes Dock");
            if let Some(neu) = g.auswahl(
                tr("Bildschirmkante"),
                tr("Links & rechts = senkrecht"),
                egui::Id::unique(("kante", id)),
                &namen,
                jetzt,
                &belegt,
                tipp,
            ) {
                dock.kante = Kante::ALLE[neu];
            }
            if schirme.len() > 1 {
                let info = schirme
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let haupt = if b.haupt { tr(" (Hauptbildschirm)") } else { "" };
                        format!("{} = {}{haupt}", i + 1, b.aufloesung())
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                let namen: Vec<String> = (1..=schirme.len()).map(|i| i.to_string()).collect();
                let namen: Vec<&str> = namen.iter().map(String::as_str).collect();
                let jetzt = schirme.iter().position(|b| b.name == mein_schirm.name).unwrap_or(0);
                let hinweis = info;
                if let Some(neu) = g.auswahl(
                    tr("Bildschirm"),
                    &hinweis,
                    egui::Id::unique(("schirm", id)),
                    &namen,
                    jetzt,
                    &schirm_belegt,
                    tipp,
                ) {
                    dock.bildschirm = speichername(&schirme[neu]);
                }
            }
        });

        let max_abstand = lage::max_abstand_einstellung(dock.kante, &dock.einstellungen, &umfeld).max(0);
        let entlang = if dock.kante.waagrecht() { tr("Links / rechts") } else { tr("Oben / unten") };
        let quer = match dock.kante {
            Kante::Unten => tr("Abstand nach oben"),
            Kante::Oben => tr("Abstand nach unten"),
            Kante::Links => tr("Abstand nach rechts"),
            Kante::Rechts => tr("Abstand nach links"),
        };
        b::gruppe(ui, tr("Position"), |g| {
            g.regler(entlang, "", &mut dock.position, 0.0..=1.0, |v| {
                if (v - 0.5).abs() < 0.005 {
                    tr("Mitte").into()
                } else {
                    format!("{:.0} %", v * 100.0)
                }
            });
            g.regler(quer, "", &mut dock.einstellungen.abstand_unten, 0..=max_abstand, |v| format!("{v:.0} px"));
            g.zeile(tr("Ausrichten"), "", 230.0, |ui| {
                if b::knopf(ui, tr("An den Rand"), Art::Normal).clicked() {
                    dock.einstellungen.abstand_unten = Einstellungen::default().abstand_unten;
                }
                if b::knopf(ui, tr("Zentrieren"), Art::Normal).clicked() {
                    dock.position = 0.5;
                }
            });
            g.schalter(tr("Dock-Position sperren"), tr("Aus = mit der Maus verschieben"), &mut dock.fixiert);
        });
        b::gruppe(ui, tr("Sichtbarkeit"), |g| {
            if let Some(neu) = g.auswahl(
                tr("Ebene"),
                tr("Nur Desktop = liegt hinter allen Fenstern"),
                egui::Id::unique(("ebene", id)),
                &[tr("Immer oben"), tr("Nur Desktop")],
                dock.nur_desktop as usize,
                &[],
                "",
            ) {
                dock.nur_desktop = neu == 1;
            }
            g.schalter(tr("Automatisch ausblenden"), tr("Maus an den Rand holt es zurück"), &mut dock.auto_ausblenden);
            if dock.auto_ausblenden {
                let e = &mut dock.einstellungen;
                g.regler(
                    tr("Einblenden nach"),
                    tr("So lange muss die Maus am Rand bleiben"),
                    &mut e.einblenden_ms,
                    0..=1500,
                    |v| format!("{v:.0} ms"),
                );
                g.regler(
                    tr("Ausblenden nach"),
                    tr("So lange muss die Maus weg sein"),
                    &mut e.ausblenden_ms,
                    100..=5000,
                    |v| format!("{v:.0} ms"),
                );
            }
        });
    }

    // ── Reiter "Aussehen" ───────────────────────────────────

    pub(super) fn reiter_aussehen(&mut self, ui: &mut egui::Ui) {
        // Wie viel Platz hat dieses Dock auf seinem Bildschirm?
        let i = self.index();
        let umfeld = lage::umfeld_aus_config(&self.config, i);
        let max = self.max_icons(i);
        let d = &self.config.docks[i];
        let echt = lage::icon_px(d.kante, &d.einstellungen, d.apps.len(), &umfeld) / umfeld.s;
        let anzahl = d.apps.len();
        let verkleinert = echt + 0.5 < d.einstellungen.icon_groesse as f32;
        let id = d.id;

        let config = &mut self.config;
        let eigene = &mut config.allgemein.looks;
        let e = &mut config.docks[i].einstellungen;
        b::gruppe(ui, tr("Stil"), |g| {
            g.frei(|ui| look_kacheln(ui, e, eigene, true));
        });
        b::gruppe(ui, tr("Größe"), |g| {
            g.regler(tr("Icon-Größe"), tr("Bei 100 % Windows-Skalierung"), &mut e.icon_groesse, 24..=128, |v| {
                format!("{v:.0} px")
            });
            g.regler(tr("Abstand zwischen Icons"), "", &mut e.icon_abstand, 0..=40, |v| format!("{v:.0} px"));
            g.frei(|ui| {
                b::hinweis(
                    ui,
                    &trf(
                        "Belegt: {anzahl} von höchstens {max} Icons auf diesem Bildschirm",
                        &[("anzahl", &anzahl), ("max", &max)],
                    ),
                    t::text_2(),
                );
                if verkleinert {
                    b::hinweis(
                        ui,
                        &trf(
                            "Damit alle Platz haben, werden die Icons gerade auf {groesse} px verkleinert.",
                            &[("groesse", &format!("{echt:.0}"))],
                        ),
                        t::gelb(),
                    );
                }
            });
        });
        b::gruppe(ui, tr("Form"), |g| {
            g.regler(tr("Ecken-Radius"), "", &mut e.ecken_radius, 0.0..=60.0, |v| format!("{v:.0} px"));
            g.regler(tr("Innenabstand"), tr("Platz zwischen Icons und Rand"), &mut e.innenabstand, 0..=40, |v| {
                format!("{v:.0} px")
            });
            g.regler(tr("Rand"), tr("Ganz links = kein Rand"), &mut e.rand_breite, 0.0..=6.0, |v| {
                if v < 0.05 {
                    tr("Aus").into()
                } else {
                    format!("{:.1} px", v).replace(".0 px", " px")
                }
            });
        });
        b::aufklappbar(
            ui,
            egui::Id::unique(("farben", id)),
            tr("Eigene Farben"),
            tr("Hintergrund, Rand & Trennlinien, Hover-Kachel"),
            |g| {
                g.farbe(tr("Hintergrund"), "", &mut e.hintergrund);
                // Gilt auch bei "Kein Rand" — die Trennlinien haben dieselbe Farbe
                g.farbe(tr("Rand & Trennlinien"), "", &mut e.rand);
                g.farbe(tr("Hover-Kachel"), "", &mut e.hover_farbe);
            },
        );
        let muster = e.clone();
        let andere = || config.docks.iter().filter(|d| d.id != id);
        let mehrere = andere().next().is_some();
        let alle_gleich = andere().all(|d| d.einstellungen.gleiches_aussehen(&muster));
        // Wie die anderen Docks vorher aussahen — "Rückgängig" gibt es, solange alle noch gleich sind
        let merk_id = egui::Id::unique(("aussehen_vorher", id));
        let vorher: Option<Vec<(u32, Einstellungen)>> = ui.data(|d| d.get_temp(merk_id)).filter(|_| alle_gleich);
        let (mut uebertragen, mut zurueck) = (false, false);
        b::gruppe(ui, "", |g| {
            if mehrere {
                g.zeile(tr("Aussehen auf alle Docks übertragen"), tr("Größe, Form und Farben"), 130.0, |ui| {
                    if vorher.is_some() {
                        zurueck = b::knopf(ui, tr("Rückgängig"), Art::Normal).clicked();
                    } else {
                        ui.add_enabled_ui(!alle_gleich, |ui| {
                            uebertragen = b::knopf(ui, tr("Übertragen"), Art::Normal).clicked();
                        });
                    }
                });
            }
            g.zeile(tr("Aussehen zurücksetzen"), tr("Position und Verhalten bleiben"), 130.0, |ui| {
                if b::knopf(ui, tr("Zurücksetzen"), Art::Gefahr).clicked() {
                    config.docks[i].einstellungen.aussehen_von(&Einstellungen::default());
                }
            });
        });
        if uebertragen {
            let alt: Vec<_> = config.docks.iter().map(|d| (d.id, d.einstellungen.clone())).collect();
            ui.data_mut(|d| d.insert_temp(merk_id, alt));
            config.docks.iter_mut().for_each(|d| d.einstellungen.aussehen_von(&muster));
        }
        if let Some(alt) = vorher.filter(|_| zurueck) {
            for d in &mut config.docks {
                if let Some((_, e)) = alt.iter().find(|(id, _)| *id == d.id) {
                    d.einstellungen.aussehen_von(e);
                }
            }
        }
    }

    // ── Reiter "Verhalten" ──────────────────────────────────

    pub(super) fn reiter_verhalten(&mut self, ui: &mut egui::Ui) {
        let dock = self.dock();
        b::gruppe(ui, tr("Maus"), |g| {
            let e = &mut dock.einstellungen;
            g.regler("Zoom", tr("Probier's oben in der Vorschau aus"), &mut e.hover_zoom, 1.0..=1.8, |v| {
                format!("{:.0} %", v * 100.0)
            });
            g.schalter(tr("Welle"), tr("Nachbar-Icons wachsen mit — wie beim Mac"), &mut e.welle);
            g.schalter(tr("Namen anzeigen"), tr("Beim Drüberfahren"), &mut e.namen_zeigen);
            g.schalter(
                tr("Fenster-Vorschau"),
                tr("Fenster als kleine Bilder beim Drüberfahren"),
                &mut e.fenster_vorschau,
            );
            if e.fenster_vorschau {
                g.regler(
                    tr("Vorschau nach"),
                    tr("So lange muss die Maus auf der App bleiben"),
                    &mut e.vorschau_ms,
                    0..=2000,
                    |v| format!("{v:.0} ms"),
                );
            }
        });
        b::gruppe(ui, tr("Klicks"), |g| {
            let e = &mut dock.einstellungen;
            g.schalter(tr("Zuletzt geöffnete Dateien"), tr("Im Rechtsklick-Menü einer App"), &mut e.zuletzt_dateien);
            g.schalter(
                tr("Mittelklick und Mausrad"),
                tr("Mittelklick: neues Fenster · Mausrad: Fenster wechseln · Umschalt+Klick: als Admin"),
                &mut e.maus_extras,
            );
        });
        b::gruppe(ui, tr("Anzeige"), |g| {
            g.schalter(tr("Laufende Apps markieren"), "", &mut dock.einstellungen.laeuft_punkt);
            if dock.einstellungen.laeuft_punkt {
                g.schalter(
                    tr("Mehrere Fenster zeigen"),
                    tr("Eine Markierung pro Fenster"),
                    &mut dock.einstellungen.fenster_zahl,
                );
            }
            g.schalter(tr("Minimierte Apps abdunkeln"), "", &mut dock.einstellungen.minimiert_dimmen);
            g.schalter(
                tr("Hüpfen bei Benachrichtigung"),
                tr("Wenn die App in der Taskleiste blinkt"),
                &mut dock.einstellungen.aufmerksam,
            );
        });
        // Zwei Klick-/Anzeige-Einstellungen gelten für alle Docks → Wegweiser, weil man sie hier sucht
        if !super::suche::aktiv() {
            let mut hin = false;
            b::gruppe(ui, "", |g| {
                g.zeile(
                    tr("Zu laufender App wechseln, im Vollbild ausblenden"),
                    tr("Gilt für alle Docks — steht unter „Allgemein“"),
                    100.0,
                    |ui| hin = b::knopf(ui, tr("Öffnen"), Art::Normal).clicked(),
                );
            });
            if hin {
                self.gehe_zu(Seite::Allgemein, self.auswahl);
            }
        }
    }
}

/// Name + Hintergrund + Rand + Hover-Kachel eines Looks (fertig oder eigen)
type LookFarben = (String, [u8; 4], [u8; 4], [u8; 4]);

/// Höchstens so viele eigene Looks
const EIGENE_MAX: usize = 10;

/// Was eine Kachel zeigt
#[derive(Clone, Copy, PartialEq)]
enum Kachel {
    Fertig(usize), // einer der fertigen Looks (LOOKS)
    Eigen(usize),  // ein selbst gespeicherter (allgemein.looks)
    Neu,           // "+ Speichern"
}

/// Die Looks als Kacheln (passen sich der Breite an: 2 bis 5 nebeneinander):
/// erst die fertigen, dann die eigenen, am Ende "+ Speichern" für die aktuellen Farben (`mit_neu`).
/// Eigene Looks: Doppelklick auf den Namen = umbenennen, × oben rechts = löschen.
pub(super) fn look_kacheln(ui: &mut egui::Ui, e: &mut Einstellungen, eigene: &mut Vec<EigenerLook>, mit_neu: bool) {
    let farben = |k: Kachel, eigene: &[EigenerLook]| -> Option<LookFarben> {
        match k {
            Kachel::Fertig(i) => LOOKS.get(i).map(|(n, hg, r, h)| (tr(n).to_string(), *hg, *r, *h)),
            Kachel::Eigen(i) => eigene.get(i).map(|l| (l.name.clone(), l.hintergrund, l.rand, l.hover_farbe)),
            Kachel::Neu => None,
        }
    };
    // Sind die aktuellen Farben schon als Look gespeichert?
    let schon_da = LOOKS.iter().any(|(_, hg, r, h)| e.hintergrund == *hg && e.rand == *r && e.hover_farbe == *h)
        || eigene.iter().any(|l| e.hintergrund == l.hintergrund && e.rand == l.rand && e.hover_farbe == l.hover_farbe);
    let mut kacheln: Vec<Kachel> = (0..LOOKS.len()).map(Kachel::Fertig).collect();
    kacheln.extend((0..eigene.len()).map(Kachel::Eigen));
    if mit_neu && eigene.len() < EIGENE_MAX {
        kacheln.push(Kachel::Neu);
    }

    // Welcher eigene Look wird gerade umbenannt? (im egui-Speicher, gehört zu keinem Dock)
    let umbenennen_id = egui::Id::unique("look_umbenennen");
    let mut umbenennen: Option<(usize, bool)> = ui.data(|d| d.get_temp(umbenennen_id)); // (Look, Fokus schon gesetzt?)

    let abstand = A3;
    let breite = ui.available_width();
    let spalten = (((breite + abstand) / (96.0 + abstand)).floor() as usize).clamp(2, 6);
    let kachel_b = (breite - abstand * (spalten - 1) as f32) / spalten as f32;
    let zeilen = kacheln.len().div_ceil(spalten);
    let hoehe = 78.0;
    let (rahmen, _) = ui
        .allocate_exact_size(Vec2::new(breite, zeilen as f32 * hoehe + (zeilen - 1) as f32 * abstand), Sense::hover());
    let mut loeschen: Option<usize> = None;
    let mut neu_speichern = false;
    for (n, kachel) in kacheln.iter().enumerate() {
        let (zeile, spalte) = (n / spalten, n % spalten);
        let rect = Rect::from_min_size(
            rahmen.min + Vec2::new(spalte as f32 * (kachel_b + abstand), zeile as f32 * (hoehe + abstand)),
            Vec2::new(kachel_b, hoehe),
        );
        let bild = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 52.0));
        let gesperrt = *kachel == Kachel::Neu && schon_da;
        let a = ui.interact(
            rect,
            egui::Id::unique(("look", n, eigene.len())),
            if gesperrt { Sense::hover() } else { Sense::click() },
        );
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered() && !gesperrt);
        let p = ui.painter().clone();

        // "+ Speichern"-Kachel
        let Some((name, hg, rand, hover)) = farben(*kachel, eigene) else {
            let deck = if gesperrt { 0.45 } else { 1.0 };
            p.rect_filled(bild, CornerRadius::same(t::R_MITTEL), t::deckkraft(t::flaeche_hover(), 0.5 + 0.5 * h));
            p.rect_stroke(
                bild,
                CornerRadius::same(t::R_MITTEL),
                Stroke::new(1.0, t::mische(t::linie(), t::text_3(), h)),
                StrokeKind::Inside,
            );
            symbole::plus(&p, bild.center(), t::deckkraft(t::mische(t::text_2(), t::text(), h), deck));
            p.text(
                Pos2::new(rect.center().x, bild.bottom() + 14.0),
                egui::Align2::CENTER_CENTER,
                tr("Speichern"),
                t::normal(13.0),
                t::deckkraft(t::mische(t::text_2(), t::text(), h), deck),
            );
            let tipp = if gesperrt {
                tr("Diese Farben sind schon als Look gespeichert")
            } else {
                tr("Aktuelle Farben als eigenen Look speichern")
            };
            if a.on_hover_text(tipp).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !gesperrt {
                neu_speichern = true;
            }
            continue;
        };
        let aktiv = e.hintergrund == hg && e.rand == rand && e.hover_farbe == hover;

        // Mini-Tapete mit Mini-Dock (helle Looks auf hellerer Tapete)
        let helligkeit = (hg[0] as f32 * 0.3 + hg[1] as f32 * 0.59 + hg[2] as f32 * 0.11) * (hg[3] as f32 / 255.0)
            + 30.0 * (1.0 - hg[3] as f32 / 255.0);
        // Gleiches Schiefergrau wie die große Vorschau (helle Looks auf hellem Grund)
        let tapete = if helligkeit > 140.0 { Color32::from_rgb(150, 158, 176) } else { t::KACHEL_GRUND };
        p.rect_filled(bild, CornerRadius::same(t::R_MITTEL), t::mische(tapete, Color32::WHITE, 0.04 * h));
        let mini = Rect::from_center_size(
            bild.center() + Vec2::new(0.0, 7.0),
            Vec2::new((bild.width() * 0.66).min(84.0), 18.0),
        );
        p.rect_filled(mini, CornerRadius::same(6), t::aus_config(hg));
        p.rect_stroke(mini, CornerRadius::same(6), Stroke::new(1.0, t::aus_config(rand)), StrokeKind::Inside);
        for (k, farbe) in
            [t::akzent(), Color32::from_rgb(255, 150, 60), Color32::from_rgb(60, 200, 130)].into_iter().enumerate()
        {
            let punkt =
                Rect::from_center_size(mini.center() + Vec2::new((k as f32 - 1.0) * 15.0, 0.0), Vec2::splat(10.0));
            p.rect_filled(punkt, CornerRadius::same(3), farbe);
        }
        let rand_farbe = if aktiv { t::akzent() } else { t::mische(t::linie(), t::text_3(), h) };
        p.rect_stroke(
            bild,
            CornerRadius::same(t::R_MITTEL),
            Stroke::new(if aktiv { 2.0 } else { 1.0 }, rand_farbe),
            StrokeKind::Inside,
        );

        // Name — bei eigenen Looks per Doppelklick umbenennbar
        let name_r =
            Rect::from_center_size(Pos2::new(rect.center().x, bild.bottom() + 14.0), Vec2::new(rect.width(), 20.0));
        let wird_umbenannt = matches!((kachel, umbenennen), (Kachel::Eigen(i), Some((u, _))) if *i == u);
        if let (Kachel::Eigen(i), true) = (kachel, wird_umbenannt) {
            let mut kind = ui.new_child(egui::UiBuilder::new().max_rect(name_r));
            let feld = kind.add(
                egui::TextEdit::singleline(&mut eigene[*i].name)
                    .font(t::normal(13.0))
                    .align(egui::Align2::CENTER_CENTER)
                    .desired_width(name_r.width())
                    .char_limit(20)
                    .id(egui::Id::unique(("look_name", *i))),
            );
            if let Some((u, false)) = umbenennen {
                // Fokus + ganzen Namen markieren → sofort lostippen ersetzt ihn
                feld.request_focus();
                let mut zustand = egui::text_edit::TextEditState::load(ui.ctx(), feld.id).unwrap_or_default();
                zustand
                    .cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::select_all_str(&eigene[*i].name)));
                zustand.store(ui.ctx(), feld.id);
                umbenennen = Some((u, true));
            } else if feld.lost_focus() || !feld.has_focus() {
                if eigene[*i].name.trim().is_empty() {
                    eigene[*i].name = tr("Mein Look").into();
                }
                umbenennen = None;
            }
        } else {
            let text_farbe = if aktiv { t::text() } else { t::mische(t::text_2(), t::text(), h) };
            let g = p.layout_job({
                let mut job = egui::text::LayoutJob::simple_singleline(name, t::normal(13.0), text_farbe);
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
                job
            });
            p.galley(name_r.center() - g.size() / 2.0, g, text_farbe);
        }
        if aktiv && !(matches!(kachel, Kachel::Eigen(_)) && a.hovered()) {
            symbole::haken(&p, Pos2::new(bild.right() - 12.0, bild.top() + 12.0), t::akzent(), 2.0);
        }

        // Eigene Looks: × zum Löschen (nur unter der Maus)
        let mut x_getroffen = false;
        if let Kachel::Eigen(i) = kachel {
            if a.hovered() || ui.rect_contains_pointer(rect) {
                let x_r = Rect::from_center_size(Pos2::new(bild.right() - 12.0, bild.top() + 12.0), Vec2::splat(20.0));
                let x_a = ui.interact(x_r, egui::Id::unique(("look_weg", *i, eigene.len())), Sense::click());
                let xh = b::hover_anim(ui.ctx(), x_a.id, x_a.hovered());
                p.circle_filled(x_r.center(), 9.0, t::mische(Color32::from_black_alpha(150), t::rot(), xh));
                let f = Color32::WHITE;
                let d = 3.2;
                p.line_segment([x_r.center() + Vec2::new(-d, -d), x_r.center() + Vec2::new(d, d)], Stroke::new(1.5, f));
                p.line_segment([x_r.center() + Vec2::new(-d, d), x_r.center() + Vec2::new(d, -d)], Stroke::new(1.5, f));
                if x_a.on_hover_text(tr("Look löschen")).clicked() {
                    loeschen = Some(*i);
                    x_getroffen = true;
                }
            }
        }

        let tipp = if matches!(kachel, Kachel::Eigen(_)) { tr("Doppelklick = umbenennen") } else { "" };
        let a = if tipp.is_empty() { a } else { a.on_hover_text(tipp) };
        if let (Kachel::Eigen(i), true) = (kachel, a.double_clicked()) {
            umbenennen = Some((*i, false));
        } else if a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !x_getroffen {
            e.hintergrund = hg;
            e.rand = rand;
            e.hover_farbe = hover;
        }
    }

    if neu_speichern {
        // Freier Name: "Mein Look", "Mein Look 2", ...
        let name = (1..)
            .map(|n| if n == 1 { tr("Mein Look").to_string() } else { trf("Mein Look {nummer}", &[("nummer", &n)]) })
            .find(|n| !eigene.iter().any(|l| &l.name == n))
            .unwrap_or_default();
        eigene.push(EigenerLook { name, hintergrund: e.hintergrund, rand: e.rand, hover_farbe: e.hover_farbe });
        umbenennen = Some((eigene.len() - 1, false)); // gleich Namen eintippen lassen
    }
    if let Some(i) = loeschen.filter(|&i| i < eigene.len()) {
        eigene.remove(i);
        umbenennen = None;
    }
    ui.data_mut(|d| match umbenennen {
        Some(u) => {
            d.insert_temp(umbenennen_id, u);
        }
        None => d.remove::<(usize, bool)>(umbenennen_id),
    });
}

/// Kurzbeschreibung, wo ein Dock sitzt: "Unten" bzw. "Unten · Bildschirm 2"
fn ort_text(d: &crate::config::DockConfig, schirme: &[lage::Bildschirm]) -> String {
    let mut text = d.kante.name().to_string();
    if schirme.len() > 1 {
        let schirm = lage::aufloesen(schirme, &d.bildschirm);
        let nummer = schirme.iter().position(|b| b.name == schirm.name).unwrap_or(0) + 1;
        text.push_str(" · ");
        text.push_str(&trf("Bildschirm {nummer}", &[("nummer", &nummer)]));
    }
    if !d.aktiv {
        text.push_str(" · ");
        text.push_str(tr("ausgeschaltet"));
    }
    text
}
