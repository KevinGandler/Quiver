// einstellungen/seite_apps.rs — Reiter "Apps": alle Icons eines Docks als Liste.
// Sortieren (Zeile ziehen oder ↑ ↓), Umbenennen (Name anklicken), eigenes Icon (Icon anklicken), Entfernen
// (mit Rückgängig), Papierkorb an/aus — und "App hinzufügen …" mit allen Apps aus dem Startmenü.
//
// Die Startmenü-Liste wird erst beim ersten Öffnen geladen, im Hintergrund (dauert ~1 s).
// Die Icons dazu kommen danach nach und nach — die Liste ist sofort bedienbar.

use super::bausteine::{self as b, Art, Weich};
use super::symbole;
use super::thema::{self as t, A1, A2, A3, A4, A5};
use super::{datei_stamm, system, EinstellungsApp};
use crate::ablage::{self, Gezogen};
use crate::config::AppEintrag;
use crate::icons::{self, Icon};
use crate::lage;
use crate::sprache::{tr, trf};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Icons in der Liste: so viele Pixel (reicht für 32 Punkte bei 200 % Skalierung)
const ICON_PX: i32 = 64;
/// Höhe einer App-Zeile
const ZEILE: f32 = 46.0;
/// Höhe einer Zeile in der Startmenü-Auswahl
const AUSWAHL_ZEILE: f32 = 40.0;

/// Alles, was der Reiter sich merkt
#[derive(Default)]
pub(super) struct Apps {
    bilder: HashMap<(String, Option<String>), Option<egui::TextureHandle>>, // Icons der Dock-Apps
    pub(super) entfernt: Option<(u32, usize, AppEintrag)>, // zuletzt entfernt (Dock, Stelle, Eintrag) → "Rückgängig"
    auswahl: Option<Auswahl>,                              // Startmenü-Auswahl offen?
    startmenue: Arc<Mutex<Startmenue>>,                    // wird im Hintergrund gefüllt
    geladen: bool,                                         // Laden schon angestoßen?
}

/// Ergebnis des Hintergrund-Ladens
#[derive(Default)]
struct Startmenue {
    apps: Vec<Gezogen>,
    bilder: Vec<Option<egui::ColorImage>>, // passend zu `apps` (kommen nach und nach)
    fertig: bool,                          // Liste da (die Icons evtl. noch nicht)
}

/// Die offene Startmenü-Auswahl
struct Auswahl {
    suche: String,
    ziele: Vec<String>, // wohin die Verknüpfungen im Dock zeigen (→ "Im Dock" auch bei anderem Pfad)
    apps: Option<Vec<Gezogen>>, // Kopie der Liste, sobald sie geladen ist
    texturen: HashMap<usize, egui::TextureHandle>,
    erstes_bild: bool, // → Suchfeld bekommt den Fokus
    einblenden: Weich,
}

/// Was in einer Zeile angeklickt wurde (ausgeführt wird erst nach dem Malen)
enum Tun {
    Hoch(usize),
    Runter(usize),
    Ziehen(usize, usize), // Zeile → Lücke (0 = ganz oben)
    Weg(usize),
    Icon(usize),
    IconZurueck(usize),
}

/// Icon (BGRA, vormultipliziert) → Bild für egui (RGBA, vormultipliziert)
fn bild_aus(icon: &Icon) -> egui::ColorImage {
    let klein = icons::verkleinern(icon, ICON_PX);
    let bytes: Vec<u8> =
        klein.pixel.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
    egui::ColorImage::from_rgba_premultiplied([klein.breite as usize, klein.hoehe as usize], &bytes)
}

impl Apps {
    /// Icon einer Dock-App als Textur (einmal geladen, dann gemerkt)
    fn textur(&mut self, ctx: &egui::Context, e: &AppEintrag) -> Option<egui::TextureHandle> {
        if e.ist_trenner() {
            return None;
        }
        self.bilder
            .entry((e.pfad.clone(), e.icon.clone()))
            .or_insert_with(|| {
                icons::lade_fuer(e).map(|i| ctx.load_texture("app_icon", bild_aus(&i), egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

/// Was unter dem Namen steht: woher die App kommt
fn herkunft(e: &AppEintrag) -> String {
    let klein = e.pfad.to_lowercase();
    if e.ist_papierkorb() {
        tr("Papierkorb von Windows").into()
    } else if klein.starts_with(r"shell:appsfolder\") {
        tr("App aus dem Startmenü").into()
    } else if klein.starts_with("shell:") {
        tr("Windows-Ordner").into()
    } else if Path::new(&e.pfad).is_dir() {
        trf("Ordner · {pfad}", &[("pfad", &e.pfad)])
    } else {
        e.pfad.clone()
    }
}

/// Text, der bei Bedarf mit "…" abgeschnitten wird
fn gekuerzt(p: &egui::Painter, text: &str, schrift: egui::FontId, farbe: Color32, breite: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), schrift, farbe);
    job.wrap = egui::text::TextWrapping::truncate_at_width(breite.max(10.0));
    p.layout_job(job)
}

/// Kleines Bild (Icon oder grauer Platzhalter)
fn icon_malen(p: &egui::Painter, rect: Rect, textur: Option<&egui::TextureHandle>) {
    match textur {
        Some(tex) => {
            p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(rect.shrink(2.0), CornerRadius::same(t::R_KLEIN), t::steuer());
        }
    }
}

impl EinstellungsApp {
    // ── Reiter "Apps" ───────────────────────────────────────

    pub(super) fn reiter_apps(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let jetzt = ui.input(|i| i.time);
        let i = self.index();
        let id = self.config.docks[i].id;
        let max = self.max_icons(i);

        // Icons vorab holen (geht schnell — kommen aus dem Icon-Zwischenspeicher)
        let liste: Vec<AppEintrag> = self.config.docks[i].apps.clone();
        let texturen: Vec<Option<egui::TextureHandle>> = liste.iter().map(|e| self.apps.textur(&ctx, e)).collect();

        // Hinzufügen (nicht in der Suche)
        let suche = super::suche::aktiv();
        let mut aus_startmenue = false;
        let mut datei = false;
        let mut trenner = false;
        if !suche {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = A2;
                aus_startmenue = b::knopf(ui, tr("App hinzufügen …"), Art::Primaer).clicked();
                datei = b::knopf(ui, tr("Programm oder Datei …"), Art::Normal).clicked();
                trenner = b::knopf(ui, tr("Trennlinie"), Art::Normal).clicked();
            });
            ui.add_space(A3);
        }

        let mut tun: Option<Tun> = None;
        let anzahl = liste.len();
        let mut zeilen: Vec<egui::Response> = Vec::with_capacity(anzahl);
        let apps = &mut self.config.docks[i].apps;
        b::gruppe(ui, tr("Apps in diesem Dock"), |g| {
            if anzahl == 0 {
                g.frei(|ui| {
                    b::hinweis(
                        ui,
                        tr("Noch leer. Füge oben Apps hinzu — oder zieh sie einfach aufs Dock."),
                        t::text_2(),
                    );
                });
            }
            for (k, eintrag) in apps.iter_mut().enumerate() {
                let textur = texturen.get(k).cloned().flatten();
                g.eigene(|ui| {
                    if let Some(neu) = app_zeile(ui, eintrag, k, anzahl, textur.as_ref(), id, &mut zeilen) {
                        tun = Some(neu);
                    }
                });
            }
        });

        if let Some((von, luecke)) = b::umsortieren(ui, &zeilen) {
            tun = Some(Tun::Ziehen(von, luecke));
        }
        // Beim Ziehen am Rand scrollt die Seite mit
        if zeilen.iter().any(|z| z.dragged()) && ui.input(|i| i.pointer.is_decidedly_dragging()) {
            if let Some(maus) = ctx.pointer_interact_pos() {
                ui.scroll_to_rect(Rect::from_center_size(maus, Vec2::splat(ZEILE)), None);
            }
        }

        // Ausführen, was angeklickt wurde
        let apps = &mut self.config.docks[i].apps;
        match tun {
            Some(Tun::Hoch(k)) if k > 0 => apps.swap(k, k - 1),
            Some(Tun::Runter(k)) if k + 1 < apps.len() => apps.swap(k, k + 1),
            Some(Tun::Ziehen(von, luecke)) => b::verschieben(apps, von, luecke),
            Some(Tun::Weg(k)) if k < apps.len() => {
                let e = apps.remove(k);
                self.apps.entfernt = Some((id, k, e));
            }
            Some(Tun::Icon(k)) => {
                if let Some(datei) = system::waehlen(true) {
                    if let Some(e) = apps.get_mut(k) {
                        e.icon = Some(datei);
                    }
                }
            }
            Some(Tun::IconZurueck(k)) => {
                if let Some(e) = apps.get_mut(k) {
                    e.icon = None;
                }
            }
            _ => {}
        }

        // Rückgängig (nur für dieses Dock, nicht in der Suche)
        if let Some((dock_id, _, e)) = self.apps.entfernt.as_ref().filter(|_| !suche) {
            if *dock_id == id {
                let text = if e.ist_trenner() {
                    tr("Trennlinie entfernt").to_string()
                } else {
                    trf("„{name}“ entfernt", &[("name", &e.name)])
                };
                let mut zurueck = false;
                b::zeile(ui, &text, "", 120.0, |ui| {
                    zurueck = b::knopf(ui, tr("Rückgängig"), Art::Normal).clicked();
                });
                if zurueck {
                    if let Some((_, stelle, e)) = self.apps.entfernt.take() {
                        let apps = &mut self.config.docks[i].apps;
                        apps.insert(stelle.min(apps.len()), e);
                    }
                }
                ui.add_space(A2);
            }
        }

        if !suche {
            b::hinweis(
                ui,
                &trf(
                    "Belegt: {anzahl} von höchstens {max} Icons auf diesem Bildschirm",
                    &[("anzahl", &self.config.docks[i].apps.len()), ("max", &max)],
                ),
                t::text_2(),
            );
            ui.add_space(A5);
        }
        if aus_startmenue {
            self.auswahl_oeffnen(&ctx);
        }
        if datei {
            if let Some(pfad) = system::waehlen(false) {
                let name = datei_stamm(&pfad);
                self.app_hinzufuegen(jetzt, AppEintrag { name, pfad, icon: None });
            }
        }
        if trenner {
            self.app_hinzufuegen(jetzt, AppEintrag::trenner());
        }

        // Papierkorb, Sperre
        let vorher = self.config.docks[i].apps.iter().any(|a| a.ist_papierkorb());
        let mut an = vorher;
        let gesperrt = &mut self.config.docks[i].einstellungen.gesperrt;
        b::gruppe(ui, "", |g| {
            g.schalter(tr("Papierkorb im Dock"), tr("Rechtsklick auf das Icon leert ihn"), &mut an);
            g.schalter(tr("Apps sperren"), tr("Apps nicht verschieben, entfernen oder hinzufügen"), gesperrt);
        });
        if an && !vorher {
            self.app_hinzufuegen(jetzt, AppEintrag::papierkorb());
        } else if !an && vorher {
            self.config.docks[i].apps.retain(|a| !a.ist_papierkorb());
        }
    }

    /// So viele Icons passen in Dock `i` auf seinem Bildschirm
    pub(super) fn max_icons(&self, i: usize) -> usize {
        let umfeld = lage::umfeld_aus_config(&self.config, i);
        let d = &self.config.docks[i];
        lage::max_icons(d.kante, &d.einstellungen, &umfeld)
    }

    /// Eine App ans Ende des gewählten Docks hängen — wenn sie nicht schon drin ist und Platz ist
    pub(super) fn app_hinzufuegen(&mut self, jetzt: f64, eintrag: AppEintrag) -> bool {
        let i = self.index();
        let max = self.max_icons(i);
        let d = &self.config.docks[i];
        if !eintrag.ist_trenner() && d.apps.iter().any(|a| a.pfad.eq_ignore_ascii_case(&eintrag.pfad)) {
            self.warnen(jetzt, &trf("„{name}“ ist schon in diesem Dock", &[("name", &eintrag.name)]));
            return false;
        }
        if d.apps.len() >= max {
            self.warnen(jetzt, tr("Dock ist voll — kein Platz mehr auf diesem Bildschirm"));
            return false;
        }
        self.config.docks[i].apps.push(eintrag);
        self.apps.entfernt = None; // "Rückgängig" gilt nur direkt nach dem Entfernen
        true
    }

    // ── Startmenü-Auswahl ───────────────────────────────────

    fn auswahl_oeffnen(&mut self, ctx: &egui::Context) {
        let mut einblenden = Weich::default();
        einblenden.setze(0.0);
        // Verknüpfungen im Dock auflösen: zeigt eine auf firefox.exe, gilt Firefox als "Im Dock"
        let ziele = self.config.docks[self.index()]
            .apps
            .iter()
            .filter(|a| a.pfad.to_lowercase().ends_with(".lnk"))
            .filter_map(|a| match crate::laufend::ziel_von(&a.pfad) {
                crate::laufend::Ziel::Exe(exe) => Some(exe),
                _ => None,
            })
            .collect();
        self.apps.auswahl = Some(Auswahl {
            suche: String::new(),
            ziele,
            apps: None,
            texturen: HashMap::new(),
            erstes_bild: true,
            einblenden,
        });
        if self.apps.geladen {
            return;
        }
        self.apps.geladen = true;
        let ziel = self.apps.startmenue.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            system::com_starten();
            let liste = ablage::startmenue_apps();
            if let Ok(mut s) = ziel.lock() {
                s.bilder = vec![None; liste.len()];
                s.apps = liste.clone();
                s.fertig = true;
            }
            ctx.request_repaint();
            // Icons nach und nach (das Fenster bleibt dabei voll bedienbar)
            for (k, app) in liste.iter().enumerate() {
                let bild = icons::lade_icon(&app.pfad).map(|i| bild_aus(&i));
                if let Ok(mut s) = ziel.lock() {
                    s.bilder[k] = bild;
                }
                if k % 6 == 5 {
                    ctx.request_repaint();
                }
            }
            ctx.request_repaint();
        });
    }

    /// Die Auswahl als Fenster über allem (wird am Ende jedes Bildes gemalt)
    pub(super) fn auswahl_zeigen(&mut self, ui: &mut egui::Ui, fenster: Rect) {
        if self.apps.auswahl.is_none() {
            return; // zu → nichts vorbereiten
        }
        let ctx = ui.ctx().clone();
        let jetzt = ui.input(|i| i.time);
        let i = self.index();
        let dock_name = self.config.docks[i].name.clone();
        let im_dock: Vec<String> = self.config.docks[i].apps.iter().map(|a| a.pfad.to_lowercase()).collect();
        // Kein Platz mehr? (Meldungen würden unter dem abgedunkelten Hintergrund verschwinden → hier zeigen)
        let voll = self.config.docks[i].apps.len() >= self.max_icons(i);
        let startmenue = self.apps.startmenue.clone();
        let Some(auswahl) = self.apps.auswahl.as_mut() else { return };
        let mut im_dock = im_dock;
        im_dock.extend(auswahl.ziele.iter().cloned());

        // Liste übernehmen, sobald sie fertig ist; neue Icons zu Texturen machen
        if auswahl.apps.is_none() {
            if let Ok(s) = startmenue.lock() {
                if s.fertig {
                    auswahl.apps = Some(s.apps.clone());
                }
            }
        }

        let mut schliessen = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut gewaehlt: Option<Gezogen> = None;
        let ein = auswahl.einblenden.zu(&ctx, 1.0, 16.0);

        egui::Area::new(egui::Id::unique("app_auswahl")).order(egui::Order::Foreground).fixed_pos(fenster.min).show(
            &ctx,
            |ui| {
                ui.multiply_opacity(ein);
                // Abgedunkelter Hintergrund — Klick darauf schließt
                let (grund, grund_a) = ui.allocate_exact_size(fenster.size(), Sense::click());
                ui.painter().rect_filled(grund, CornerRadius::same(t::R_FENSTER), Color32::from_black_alpha(150));
                if grund_a.clicked() {
                    schliessen = true;
                }

                let breite = (fenster.width() - 2.0 * t::A6).min(540.0);
                let hoehe = (fenster.height() - t::TITELLEISTE - 2.0 * t::A6).min(600.0);
                let mitte = fenster.center() + Vec2::new(0.0, t::TITELLEISTE / 2.0 + (1.0 - ein) * 10.0);
                let kasten = Rect::from_center_size(mitte, Vec2::new(breite, hoehe));
                let _ = ui.interact(kasten, egui::Id::unique("app_auswahl_kasten"), Sense::click()); // fängt Klicks ab
                let p = ui.painter();
                let schatten = egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(120),
                };
                p.add(schatten.as_shape(kasten, CornerRadius::same(t::R_GROSS)));
                p.rect_filled(kasten, CornerRadius::same(t::R_GROSS), t::flaeche());
                p.rect_stroke(kasten, CornerRadius::same(t::R_GROSS), Stroke::new(1.0, t::linie()), StrokeKind::Inside);

                let innen = kasten.shrink(A4 + A1);
                let mut ui = ui
                    .new_child(egui::UiBuilder::new().max_rect(innen).layout(egui::Layout::top_down(egui::Align::Min)));
                ui.spacing_mut().item_spacing.y = A2;

                // Kopf: Titel + Schließen
                let (kopf, _) = ui.allocate_exact_size(Vec2::new(innen.width(), 30.0), Sense::hover());
                ui.painter().text(
                    Pos2::new(kopf.left(), kopf.center().y),
                    egui::Align2::LEFT_CENTER,
                    tr("App hinzufügen"),
                    t::fett(17.0),
                    t::text(),
                );
                let zu = Rect::from_center_size(Pos2::new(kopf.right() - 14.0, kopf.center().y), Vec2::splat(28.0));
                let mut knopf_ui = ui.new_child(egui::UiBuilder::new().max_rect(zu));
                if b::symbol_knopf(&mut knopf_ui, egui::Id::unique("auswahl_zu"), 28.0, false, symbole::schliessen)
                    .on_hover_text(tr("Schließen (Esc)"))
                    .clicked()
                {
                    schliessen = true;
                }
                let ziel = if dock_name.is_empty() { tr("Dock").to_string() } else { dock_name.clone() };
                b::hinweis(
                    &mut ui,
                    &trf("Alle Apps aus dem Startmenü — ein Klick legt sie ins Dock „{ziel}“", &[("ziel", &ziel)]),
                    t::text_2(),
                );
                ui.add_space(A1);

                // Suchfeld
                let (feld, _) = ui.allocate_exact_size(Vec2::new(innen.width(), 32.0), Sense::hover());
                let suche = b::suchfeld(&mut ui, feld, egui::Id::unique("auswahl_suche"), &mut auswahl.suche);
                if auswahl.erstes_bild {
                    auswahl.erstes_bild = false;
                    suche.request_focus();
                }
                ui.add_space(A1);

                // Liste
                let unten = 34.0; // Platz für die Fußzeile
                let liste_h = (ui.available_height() - unten - A2).max(80.0);
                let Some(apps) = auswahl.apps.as_ref() else {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(16.0).color(t::text_2()));
                        ui.label(egui::RichText::new(tr("Lade Apps aus dem Startmenü …")).color(t::text_2()));
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                };
                let suchwort = auswahl.suche.trim().to_lowercase();
                let treffer: Vec<usize> = (0..apps.len())
                    .filter(|&k| {
                        suchwort.is_empty()
                            || apps[k].name.as_deref().unwrap_or("").to_lowercase().contains(&suchwort)
                            || apps[k].pfad.to_lowercase().contains(&suchwort)
                    })
                    .collect();
                // Enter = ersten Treffer nehmen
                if suche.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(&k) = treffer.first() {
                        if !voll && !im_dock.contains(&apps[k].pfad.to_lowercase()) {
                            gewaehlt = Some(apps[k].clone());
                        }
                    }
                    suche.request_focus();
                }

                let texturen = &mut auswahl.texturen;
                let (liste_r, _) = ui.allocate_exact_size(Vec2::new(innen.width(), liste_h), Sense::hover());
                let mut liste_ui = ui.new_child(egui::UiBuilder::new().max_rect(liste_r));
                liste_ui.spacing_mut().item_spacing.y = 0.0;
                if treffer.is_empty() {
                    b::hinweis(&mut liste_ui, tr("Nichts gefunden."), t::text_2());
                }
                egui::ScrollArea::vertical().auto_shrink(false).id_salt("auswahl_liste").show_rows(
                    &mut liste_ui,
                    AUSWAHL_ZEILE,
                    treffer.len(),
                    |ui, bereich| {
                        let breite = ui.available_width();
                        for &k in &treffer[bereich] {
                            let app = &apps[k];
                            let schon = im_dock.contains(&app.pfad.to_lowercase());
                            let geht = !schon && !voll;
                            // Icon zur Textur machen, sobald es geladen ist
                            if let std::collections::hash_map::Entry::Vacant(platz) = texturen.entry(k) {
                                if let Some(bild) =
                                    startmenue.lock().ok().and_then(|s| s.bilder.get(k).cloned().flatten())
                                {
                                    platz.insert(ctx.load_texture("start_icon", bild, egui::TextureOptions::LINEAR));
                                }
                            }
                            let (rect, a) = ui.allocate_exact_size(
                                Vec2::new(breite, AUSWAHL_ZEILE),
                                if geht { Sense::click() } else { Sense::hover() },
                            );
                            let h = b::hover_anim(ui.ctx(), a.id, a.hovered() && geht);
                            let p = ui.painter();
                            p.rect_filled(
                                rect.shrink2(Vec2::new(0.0, 1.0)),
                                CornerRadius::same(t::R_MITTEL),
                                t::deckkraft(t::flaeche_hover(), h),
                            );
                            let icon = Rect::from_center_size(
                                Pos2::new(rect.left() + 20.0, rect.center().y),
                                Vec2::splat(26.0),
                            );
                            icon_malen(p, icon, texturen.get(&k));
                            let rechts_b = 110.0;
                            let name = app.name.clone().unwrap_or_else(|| app.pfad.clone());
                            let g = gekuerzt(
                                p,
                                &name,
                                t::normal(14.0),
                                if schon { t::text_2() } else { t::text() },
                                breite - 44.0 - rechts_b,
                            );
                            p.galley(Pos2::new(rect.left() + 44.0, rect.center().y - g.size().y / 2.0), g, t::text());
                            let rechts = Pos2::new(rect.right() - A3, rect.center().y);
                            if schon {
                                p.text(rechts, egui::Align2::RIGHT_CENTER, tr("Im Dock"), t::normal(12.5), t::text_3());
                                symbole::haken(p, rechts - Vec2::new(58.0, 0.0), t::gruen(), 1.6);
                            } else if h > 0.01 {
                                p.text(
                                    rechts,
                                    egui::Align2::RIGHT_CENTER,
                                    tr("+ Hinzufügen"),
                                    t::normal(12.5),
                                    t::deckkraft(t::akzent(), h),
                                );
                            }
                            if geht && a.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                gewaehlt = Some(app.clone());
                            }
                        }
                    },
                );

                // Fußzeile
                ui.add_space(A2);
                let (fuss, _) = ui.allocate_exact_size(Vec2::new(innen.width(), unten), Sense::hover());
                let (zahl, farbe) = if voll {
                    (tr("Dock ist voll — kein Platz mehr auf diesem Bildschirm").to_string(), t::gelb())
                } else if suchwort.is_empty() {
                    (trf("{anzahl} Apps", &[("anzahl", &apps.len())]), t::text_3())
                } else {
                    (
                        trf("{treffer} von {anzahl} Apps", &[("treffer", &treffer.len()), ("anzahl", &apps.len())]),
                        t::text_3(),
                    )
                };
                ui.painter().text(fuss.left_center(), egui::Align2::LEFT_CENTER, zahl, t::normal(12.5), farbe);
                let mut r = ui.new_child(
                    egui::UiBuilder::new().max_rect(fuss).layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                if b::knopf(&mut r, tr("Fertig"), Art::Primaer).clicked() {
                    schliessen = true;
                }
            },
        );

        if let Some(app) = gewaehlt {
            let name = app.name.unwrap_or_else(|| datei_stamm(&app.pfad));
            self.app_hinzufuegen(jetzt, AppEintrag { name, pfad: app.pfad, icon: None });
        }
        if schliessen {
            self.apps.auswahl = None;
        }
    }
}

/// Eine Zeile der App-Liste. Gibt zurück, was angeklickt wurde.
fn app_zeile(
    ui: &mut egui::Ui,
    e: &mut AppEintrag,
    k: usize,
    anzahl: usize,
    textur: Option<&egui::TextureHandle>,
    dock_id: u32,
    zeilen: &mut Vec<egui::Response>,
) -> Option<Tun> {
    let breite = ui.available_width();
    let (rect, zeile) = ui.allocate_exact_size(Vec2::new(breite, ZEILE), Sense::DRAG); // (ohne Tab-Stopp)
    if zeile.dragged() {
        ui.painter().rect_filled(rect, CornerRadius::same(t::R_MITTEL), t::flaeche_hover());
    }
    zeilen.push(zeile.on_hover_cursor(egui::CursorIcon::Grab));
    let eindeutig = (dock_id, k, e.pfad.clone());
    let id = |was: &str| egui::Id::unique((was, eindeutig.clone()));
    // Pfad und Knöpfe stehen nur da, wo die Maus (oder der Tab-Fokus) gerade ist — sonst wird's unruhig
    let knopf_ids = [id("icon_zurueck"), id("app_weg"), id("app_runter"), id("app_hoch")];
    let hier = ui.rect_contains_pointer(rect) || ui.memory(|m| m.focused()).is_some_and(|f| knopf_ids.contains(&f));
    let sichtbar = b::hover_anim(ui.ctx(), id("app_sichtbar"), hier);
    let mut tun = None;
    // Schmale Fenster: Knöpfe rücken zusammen
    let knopf = 28.0;
    let knoepfe_b = 3.0 * knopf + 2.0 * A1;
    let text_x = rect.left() + 46.0;
    let text_b = (rect.right() - knoepfe_b - A3 - text_x).max(60.0);

    // Icon (bzw. Strich für eine Trennlinie). Anklicken = eigenes Icon wählen.
    let icon = Rect::from_center_size(Pos2::new(rect.left() + 18.0, rect.center().y), Vec2::splat(32.0));
    if e.ist_trenner() {
        ui.painter().line_segment(
            [icon.center_top() + Vec2::new(0.0, 4.0), icon.center_bottom() - Vec2::new(0.0, 4.0)],
            Stroke::new(2.0, t::text_3()),
        );
        ui.painter().text(
            Pos2::new(text_x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            tr("Trennlinie"),
            t::normal(t::S_ZEILE),
            t::text_2(),
        );
    } else {
        let mit_icon = !e.ist_papierkorb();
        let a = ui.interact(icon.expand(3.0), id("app_icon"), if mit_icon { Sense::click() } else { Sense::hover() });
        let h = b::hover_anim(ui.ctx(), a.id, a.hovered() && mit_icon);
        ui.painter().rect_filled(
            icon.expand(3.0),
            CornerRadius::same(t::R_MITTEL),
            t::deckkraft(t::flaeche_hover(), h),
        );
        icon_malen(ui.painter(), icon, textur);
        if mit_icon
            && a.on_hover_text(tr("Eigenes Icon wählen …")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        {
            tun = Some(Tun::Icon(k));
        }

        // Name — sieht aus wie Text, ist aber ein Eingabefeld (wie der Dock-Name oben)
        // Beim Tippen über die ganze Breite, sonst so breit wie der Name — dahinter steht der Pfad
        let name_id = id("app_name");
        let fokus = ui.memory(|m| m.has_focus(name_id));
        let name_b = ui.painter().layout_no_wrap(e.name.clone(), t::normal(t::S_ZEILE), t::text()).size().x + 12.0;
        let feld_b = if fokus { text_b } else { name_b.clamp(60.0, text_b) };
        let feld = Rect::from_min_size(Pos2::new(text_x, rect.center().y - 11.0), Vec2::new(feld_b, 22.0));
        let mut n = ui
            .new_child(egui::UiBuilder::new().max_rect(feld).layout(egui::Layout::left_to_right(egui::Align::Center)));
        n.spacing_mut().interact_size.y = feld.height(); // sonst verdeckt es die Zeile darunter (zum Ziehen)
        let grund = n.painter().add(egui::Shape::Noop);
        let antwort = n.add(
            egui::TextEdit::singleline(&mut e.name)
                .font(t::normal(t::S_ZEILE))
                .frame(egui::Frame::NONE)
                .desired_width(feld_b - 8.0)
                .char_limit(40)
                .hint_text(tr("Name"))
                .id(name_id),
        );
        let h = b::hover_anim(ui.ctx(), antwort.id.with("h"), antwort.hovered() || antwort.has_focus());
        let farbe = if antwort.has_focus() { t::feld() } else { t::deckkraft(t::flaeche_hover(), h) };
        // Hintergrund genau eine Textzeile hoch (das Feld selbst ist höher und würde sonst die
        // Zeile darunter verdecken)
        let zeile_h = ui.painter().layout_no_wrap("Ag".into(), t::normal(t::S_ZEILE), t::text()).size().y;
        let hinter = Rect::from_min_size(
            antwort.rect.min + Vec2::new(-5.0, -1.0),
            Vec2::new(antwort.rect.width() + 10.0, zeile_h + 4.0),
        );
        n.painter().set(grund, egui::Shape::rect_filled(hinter, CornerRadius::same(t::R_KLEIN), farbe));
        if antwort.has_focus() {
            n.painter().rect_stroke(
                hinter,
                CornerRadius::same(t::R_KLEIN),
                Stroke::new(1.0, t::akzent()),
                StrokeKind::Inside,
            );
        }
        antwort.on_hover_text(tr("Klicken zum Umbenennen"));

        // Dahinter: woher die App kommt (+ "Standard-Icon", falls ein eigenes gewählt ist)
        if sichtbar > 0.0 && !fokus {
            let y = rect.center().y;
            let mut ende = text_x + text_b;
            if e.icon.is_some() {
                let zurueck = tr("Standard-Icon");
                let b_zurueck = ui.painter().layout_no_wrap(zurueck.into(), t::normal(12.0), t::akzent()).size().x;
                let r = Rect::from_min_max(Pos2::new(ende - b_zurueck, y - 10.0), Pos2::new(ende, y + 10.0));
                ende -= b_zurueck + A3;
                let a = ui.interact(r, id("icon_zurueck"), Sense::click());
                let farbe = if a.hovered() { t::mische(t::akzent(), t::text(), 0.3) } else { t::akzent() };
                ui.painter().text(
                    r.left_center(),
                    egui::Align2::LEFT_CENTER,
                    zurueck,
                    t::normal(12.0),
                    t::deckkraft(farbe, sichtbar),
                );
                if a.on_hover_text(tr("Eigenes Icon entfernen"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    tun = Some(Tun::IconZurueck(k));
                }
            }
            let x = text_x + feld_b + A3;
            if ende - x > 40.0 {
                let farbe = t::deckkraft(t::text_3(), sichtbar);
                let g = gekuerzt(ui.painter(), &herkunft(e), t::normal(12.0), farbe, ende - x);
                ui.painter().galley(Pos2::new(x, y - g.size().y / 2.0), g, farbe);
            }
        }
    }

    // Rechts: ↑ ↓ entfernen
    let knoepfe = Rect::from_min_max(Pos2::new(rect.right() - knoepfe_b, rect.top()), rect.max);
    let mut r = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(knoepfe)
            .layout(egui::Layout::right_to_left(egui::Align::Center))
            .id_salt(("app_knoepfe", eindeutig.clone())),
    );
    r.spacing_mut().item_spacing.x = A1;
    r.multiply_opacity(sichtbar);
    if b::symbol_knopf(&mut r, id("app_weg"), knopf, false, symbole::muell)
        .on_hover_text(tr("Aus dem Dock entfernen"))
        .clicked()
    {
        tun = Some(Tun::Weg(k));
    }
    let runter = k + 1 < anzahl;
    r.add_enabled_ui(runter, |ui| {
        if !runter {
            ui.multiply_opacity(0.3);
        }
        let pfeil = |p: &egui::Painter, m: Pos2, f: Color32| symbole::pfeil(p, m, f, 1.0);
        if b::symbol_knopf(ui, id("app_runter"), knopf, false, pfeil).on_hover_text(tr("Nach hinten")).clicked() {
            tun = Some(Tun::Runter(k));
        }
    });
    let hoch = k > 0;
    r.add_enabled_ui(hoch, |ui| {
        if !hoch {
            ui.multiply_opacity(0.3);
        }
        let pfeil = |p: &egui::Painter, m: Pos2, f: Color32| symbole::pfeil(p, m, f, -1.0);
        if b::symbol_knopf(ui, id("app_hoch"), knopf, false, pfeil).on_hover_text(tr("Nach vorne")).clicked() {
            tun = Some(Tun::Hoch(k));
        }
    });
    tun
}
