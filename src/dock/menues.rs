// dock/menues.rs — Rechtsklick-Menüs: Dock-Menü und Tray-Menü.

use super::*;
use crate::sprache::{tr, trf};

/// Zeigt unser eigenes Menü (im Look des Docks) und gibt die gewählte Nummer zurück (0 = nichts).
pub(super) fn menue_zeigen(stil: &Stil, eintraege: &[(usize, String)]) -> usize {
    // Trennstriche aufräumen: keiner ganz oben/unten, nie zwei hintereinander
    // (sonst bleibt z. B. bei Store-Apps oben ein einsamer Strich übrig)
    let mut sauber: Vec<(usize, String)> = Vec::new();
    for (id, text) in eintraege {
        let ist_strich = *id == 0;
        if ist_strich && sauber.last().is_none_or(|(letzte, _)| *letzte == 0) {
            continue;
        }
        sauber.push((*id, text.clone()));
    }
    if sauber.last().is_some_and(|(id, _)| *id == 0) {
        sauber.pop();
    }
    crate::menue::zeigen(stil, &sauber)
}

/// Look für Menüs: vom angegebenen Dock — oder vom ersten Dock (Tray)
pub(super) fn stil_fuer(fenster: Option<HWND>) -> Stil {
    mit_zustand(|z| {
        let dock = match fenster {
            Some(f) => z.docks.iter().find(|d| d.fenster == f),
            None => z.docks.iter().find(|d| d.aktiv).or(z.docks.first()),
        };
        dock.map(|d| Stil::von(&d.e))
    })
    .flatten()
    .unwrap_or_else(|| Stil::von(&Einstellungen::default()))
}

/// Rechtsklick aufs Dock: Menü für das Icon unter der Maus (oder fürs ganze Dock)
pub(super) unsafe fn dock_menue(fenster: HWND, l: LPARAM) {
    // Weggefahrenes Dock (Automatisch ausblenden): Rechtsklick auf den Rand-Streifen ignorieren
    if mit_dock(fenster, |d| d.versteckt.wert > 0.5).unwrap_or(false) {
        return;
    }
    const ADMIN: usize = 1;
    const SPEICHERORT: usize = 2;
    const UMBENENNEN: usize = 3;
    const ICON_WAEHLEN: usize = 4;
    const ICON_ZURUECK: usize = 5;
    const TRENNER_EINFUEGEN: usize = 6;
    const ENTFERNEN: usize = 7;
    const EINSTELLUNGEN: usize = 8;
    const IM_EXPLORER: usize = 9;
    const NEUES_FENSTER: usize = 10;
    const PAPIERKORB_OEFFNEN: usize = 11;
    const PAPIERKORB_LEEREN: usize = 12;
    const PAPIERKORB_DAZU: usize = 13;
    const ALLE_SCHLIESSEN: usize = 14;
    const ERZWINGEN: usize = 15;
    const DESKTOP_DAZU: usize = 16;
    const SPERREN: usize = 17;
    const HDR_DAZU: usize = 300; // öffnet das Monitor-Menü (darin 301, 302 …)
    const ZULETZT: usize = 100; // 100, 101 … = zuletzt geöffnete Dateien

    // Was liegt unter der Maus? (und läuft die App gerade?)
    let treffer = mit_dock(fenster, |dock| {
        let (u, w) = maus_dock(dock, l);
        icon_unter(dock, u, w).map(|i| (i, dock.apps[i].eintrag.clone(), dock.id))
    })
    .flatten();
    let laeuft = treffer
        .as_ref()
        .is_some_and(|(i, _, _)| mit_dock(fenster, |d| d.apps.get(*i).is_some_and(|a| a.laeuft)).unwrap_or(false));
    let (hat_fenster, ziel) = treffer
        .as_ref()
        .and_then(|(i, _, _)| mit_dock(fenster, |d| d.apps.get(*i).map(|a| (a.fenster > 0, a.ziel.clone()))).flatten())
        .unwrap_or((false, Ziel::Unbekannt));
    // Den Explorer erzwungen zu beenden, nähme Taskleiste und Desktop mit — das bieten wir nicht an
    let erzwingbar = matches!(&ziel, Ziel::Exe(p) if !p.ends_with("\\explorer.exe")) || matches!(ziel, Ziel::Aumid(_));
    // Zuletzt geöffnete Dateien der App (nur bei echten Apps, nicht bei Ordnern/Papierkorb)
    let zuletzt: Vec<std::path::PathBuf> = treffer
        .as_ref()
        .filter(|_| mit_dock(fenster, |d| d.e.zuletzt_dateien).unwrap_or(false))
        .and_then(|(i, _, _)| mit_dock(fenster, |d| d.apps.get(*i).map(|a| a.ziel.clone())).flatten())
        .map(|ziel| crate::zuletzt::dateien(&ziel, 6))
        .unwrap_or_default();
    let hat_papierkorb =
        mit_dock(fenster, |d| d.apps.iter().any(|a| a.eintrag.ist_papierkorb() && !a.wird_entfernt)).unwrap_or(true);
    let hat_desktop =
        mit_dock(fenster, |d| d.apps.iter().any(|a| a.eintrag.ist_desktop() && !a.wird_entfernt)).unwrap_or(true);
    let gesperrt = mit_dock(fenster, |d| d.e.gesperrt).unwrap_or(false);
    // HDR-Schalter, die noch nicht im Dock sind: für alle Monitore (ab 2) und für jeden einzeln
    let hdr_optionen: Vec<(String, AppEintrag)> = if treffer.is_none() {
        let monitore = crate::hdr::monitore();
        let vorhanden: Vec<String> =
            mit_dock(fenster, |d| d.apps.iter().map(|a| a.eintrag.pfad.clone()).collect()).unwrap_or_default();
        let alle = (monitore.len() > 1).then(|| (tr("Alle Monitore").to_string(), AppEintrag::hdr(None, "")));
        alle.into_iter()
            .chain(monitore.iter().map(|m| (m.name.clone(), AppEintrag::hdr(Some(&m.kennung), &m.name))))
            .filter(|(_, e)| !vorhanden.contains(&e.pfad))
            .collect()
    } else {
        Vec::new()
    };

    let mut eintraege: Vec<(usize, String)> = Vec::new();
    match &treffer {
        Some((_, e, _)) if e.ist_trenner() => {
            eintraege.push((ENTFERNEN, tr("Trennlinie entfernen").into()));
        }
        Some((_, e, _)) if e.ist_papierkorb() => {
            eintraege.push((PAPIERKORB_OEFFNEN, tr("Papierkorb öffnen").into()));
            if icons::papierkorb_voll() {
                eintraege.push((PAPIERKORB_LEEREN, tr("Papierkorb leeren …").into()));
            }
            eintraege.push((0, String::new()));
            eintraege.push((UMBENENNEN, tr("Umbenennen …").into()));
            eintraege.push((TRENNER_EINFUEGEN, tr("Trennlinie dahinter einfügen").into()));
            eintraege.push((0, String::new()));
            eintraege.push((ENTFERNEN, tr("Papierkorb aus dem Dock entfernen").into()));
        }
        Some((_, e, _)) => {
            let echte_datei = !e.pfad.to_lowercase().starts_with("shell:");
            for (n, datei) in zuletzt.iter().enumerate() {
                let name = datei.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                eintraege.push((ZULETZT + n, name));
            }
            eintraege.push((0, String::new()));
            if laeuft {
                eintraege.push((NEUES_FENSTER, tr("Neues Fenster öffnen").into()));
            }
            if laeuft && hat_fenster {
                eintraege.push((ALLE_SCHLIESSEN, tr("Alle Fenster schließen").into()));
            }
            if laeuft && erzwingbar {
                eintraege.push((ERZWINGEN, tr("Beenden erzwingen …").into()));
            }
            if Path::new(&e.pfad).is_dir() {
                eintraege.push((IM_EXPLORER, tr("Im Explorer öffnen").into()));
            }
            if echte_datei && kann_dateien_oeffnen(&e.pfad) {
                eintraege.push((ADMIN, tr("Als Administrator starten").into()));
            }
            if echte_datei {
                eintraege.push((SPEICHERORT, tr("Dateispeicherort öffnen").into()));
            }
            eintraege.push((0, String::new()));
            eintraege.push((UMBENENNEN, tr("Umbenennen …").into()));
            eintraege.push((ICON_WAEHLEN, tr("Eigenes Icon wählen …").into()));
            if e.icon.is_some() {
                eintraege.push((ICON_ZURUECK, tr("Standard-Icon wiederherstellen").into()));
            }
            eintraege.push((TRENNER_EINFUEGEN, tr("Trennlinie dahinter einfügen").into()));
            eintraege.push((0, String::new()));
            eintraege.push((ENTFERNEN, format!("\u{201E}{}\u{201C} entfernen", e.name)));
        }
        None => {
            eintraege.push((TRENNER_EINFUEGEN, tr("Trennlinie hinzufügen").into()));
            if !hat_papierkorb {
                eintraege.push((PAPIERKORB_DAZU, tr("Papierkorb hinzufügen").into()));
            }
            if !hat_desktop {
                eintraege.push((DESKTOP_DAZU, tr("„Desktop anzeigen“ hinzufügen").into()));
            }
            if !hdr_optionen.is_empty() {
                eintraege.push((HDR_DAZU, tr("HDR-Schalter hinzufügen …").into()));
            }
        }
    }
    // Gesperrt: nichts anbieten, was Icons hinzufügt oder entfernt
    if gesperrt {
        eintraege.retain(|(id, _)| {
            ![ENTFERNEN, TRENNER_EINFUEGEN, PAPIERKORB_DAZU, DESKTOP_DAZU].contains(id) && *id < HDR_DAZU
        });
    }
    eintraege.push((0, String::new()));
    eintraege.push((SPERREN, if gesperrt { tr("Dock entsperren") } else { tr("Dock sperren") }.into()));
    eintraege.push((0, String::new()));
    eintraege.push((EINSTELLUNGEN, tr("Einstellungen …").into()));

    let auswahl = menue_zeigen(&stil_fuer(Some(fenster)), &eintraege);

    // Hilfsfunktion: Eintrag ändern, Icon neu laden, speichern
    let aendern = |index: usize, aenderung: &dyn Fn(&mut AppEintrag)| {
        mit_zustand(|z| {
            if let Some(dock) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                if let Some(app) = dock.apps.get_mut(index) {
                    aenderung(&mut app.eintrag);
                    app.gross = icons::lade_fuer(&app.eintrag);
                    app.normal = None;
                    dock.skaliert_fuer = 0.0;
                    dock.wecken();
                }
            }
            speichern(z);
        });
    };

    match (auswahl, treffer) {
        (n, Some((i, _, _))) if (ZULETZT..ZULETZT + zuletzt.len()).contains(&n) => {
            mit_dock(fenster, |d| {
                if let Some(app) = d.apps.get_mut(i) {
                    app.huepfen = Some(Instant::now());
                }
                d.wecken();
            });
            starte_mit(&zuletzt[n - ZULETZT].to_string_lossy(), None, false);
        }
        (ALLE_SCHLIESSEN, Some(_)) => laufend::alle_schliessen(&ziel),
        (ERZWINGEN, Some((_, e, _))) => {
            let frage: Vec<u16> = crate::sprache::trf(
                "„{name}“ sofort beenden? Nicht gespeicherte Änderungen gehen verloren.",
                &[("name", &e.name)],
            )
            .encode_utf16()
            .chain([0])
            .collect();
            if MessageBoxW(fenster, frage.as_ptr(), w!("Quiver"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES {
                laufend::beenden_erzwingen(&ziel);
                bald_pruefen();
            }
        }
        (ADMIN, Some((_, e, _))) => {
            starte_mit(&e.pfad, None, true);
        }
        (NEUES_FENSTER, Some((i, e, _))) => {
            mit_dock(fenster, |d| {
                if let Some(app) = d.apps.get_mut(i) {
                    app.huepfen = Some(Instant::now());
                }
                d.wecken();
            });
            starte_app(&e.pfad);
        }
        (PAPIERKORB_OEFFNEN, _) => {
            starte_app(config::PAPIERKORB);
        }
        (PAPIERKORB_LEEREN, _) => papierkorb::leeren(fenster),
        (SPERREN, _) => mit_zustand(|z| {
            if let Some(d) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                d.e.gesperrt = !d.e.gesperrt;
            }
            speichern(z);
        })
        .unwrap_or(()),
        // Zweites Menü: für welchen Monitor?
        (HDR_DAZU, None) => {
            let liste: Vec<(usize, String)> =
                hdr_optionen.iter().enumerate().map(|(n, (name, _))| (HDR_DAZU + 1 + n, name.clone())).collect();
            let wahl = menue_zeigen(&stil_fuer(Some(fenster)), &liste);
            if let Some((_, eintrag)) = hdr_optionen.into_iter().nth(wahl.wrapping_sub(HDR_DAZU + 1)) {
                neues_spezial_icon(fenster, eintrag);
            }
        }
        (PAPIERKORB_DAZU | DESKTOP_DAZU, _) => {
            neues_spezial_icon(
                fenster,
                if auswahl == DESKTOP_DAZU { AppEintrag::desktop() } else { AppEintrag::papierkorb() },
            );
            papierkorb::bald_pruefen();
        }
        (IM_EXPLORER, Some((_, e, _))) => {
            starte_app(&e.pfad);
        }
        (SPEICHERORT, Some((_, e, _))) => speicherort_oeffnen(&e.pfad),
        (UMBENENNEN, Some((_, e, dock_id))) => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["--umbenennen", &dock_id.to_string(), &e.pfad]).spawn();
            }
        }
        (ICON_WAEHLEN, Some((i, _, _))) => {
            if let Some(datei) = icon_datei_waehlen(fenster) {
                aendern(i, &|e| e.icon = Some(datei.clone()));
            }
        }
        (ICON_ZURUECK, Some((i, _, _))) => aendern(i, &|e| e.icon = None),
        (TRENNER_EINFUEGEN, treffer) => {
            mit_zustand(|z| {
                if let Some(dock) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                    let stelle = treffer.map_or(dock.apps.len(), |(i, _, _)| i + 1);
                    dock.apps.insert(stelle, DockApp::neu(AppEintrag::trenner(), None, false));
                    dock.neu_ordnen = true;
                    dock.wecken();
                }
                speichern(z);
            });
        }
        (ENTFERNEN, Some((i, _, _))) => {
            mit_dock(fenster, |dock| {
                if let Some(app) = dock.apps.get_mut(i) {
                    app.wird_entfernt = true; // schrumpft weg, die anderen rücken nach
                    dock.wecken();
                }
            });
            mit_zustand(|z| speichern(z));
        }
        (EINSTELLUNGEN, _) => oeffne_einstellungen(),
        _ => {}
    }
}

/// Download-Seite der neuen Version im Browser öffnen
pub(super) fn update_oeffnen() {
    if let Some(neu) = crate::update::gefunden() {
        // Nur Links zu GitHub öffnen — niemals irgendetwas anderes aus der Antwort
        if neu.link.starts_with("https://github.com/") {
            starte_app(&neu.link);
        }
    }
}

/// Rechtsklick aufs Tray-Icon: Einstellungen / Ein-Ausblenden / Beenden
pub(super) unsafe fn tray_menue(steuer: HWND) {
    const EINSTELLUNGEN: usize = 1;
    const UMSCHALTEN: usize = 2;
    const BEENDEN: usize = 3;

    const UPDATE: usize = 4;

    let sichtbar = mit_zustand(|z| z.alle_sichtbar).unwrap_or(true);
    let mut eintraege = Vec::new();
    if let Some(neu) = crate::update::gefunden() {
        eintraege.push((
            UPDATE,
            format!("\u{2B07}  {}", trf("Update {version} installieren …", &[("version", &neu.version)])),
        ));
        eintraege.push((0, String::new()));
    }
    eintraege.extend([
        (EINSTELLUNGEN, tr("Einstellungen …").to_string()),
        (UMSCHALTEN, if sichtbar { tr("Docks ausblenden") } else { tr("Docks einblenden") }.to_string()),
        (0, String::new()),
        (BEENDEN, tr("Quiver beenden").to_string()),
    ]);

    match menue_zeigen(&stil_fuer(None), &eintraege) {
        UPDATE => oeffne_einstellungen(), // dort oben rechts: Klick installiert
        EINSTELLUNGEN => oeffne_einstellungen(),
        UMSCHALTEN => {
            mit_zustand(alle_umschalten);
        }
        BEENDEN => {
            DestroyWindow(steuer);
        }
        _ => {}
    }
}

// ═══════════════════════════════════════════════════════════════
//  Nachrichten von Windows
// ═══════════════════════════════════════════════════════════════

/// Papierkorb, "Desktop anzeigen" oder HDR-Schalter ans Ende des Docks (wackelt, wenn es voll ist)
fn neues_spezial_icon(fenster: HWND, eintrag: AppEintrag) {
    mit_zustand(|z| {
        let Some(i) = z.docks.iter().position(|d| d.fenster == fenster) else { return };
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        if dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz {
            dock.wackeln = Some(Instant::now()); // voll
            dock.wecken();
            return;
        }
        let vorlage = icons::lade_fuer(&eintrag);
        dock.apps.push(DockApp::neu(eintrag, vorlage, false));
        dock.skaliert_fuer = 0.0;
        dock.neu_ordnen = true;
        dock.wecken();
        speichern(z);
    });
}
