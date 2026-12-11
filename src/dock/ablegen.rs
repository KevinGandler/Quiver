// dock/ablegen.rs — Drag & Drop von außen: Dateien/Programme aus dem Explorer (oder anderen Docks) ablegen.

use super::*;

/// Etwas wird aufs Dock gezogen. `true` = können wir annehmen.
pub fn ablage_betreten(fenster: HWND, gezogen: Vec<Gezogen>) -> bool {
    // Kommt aus einem unserer Docks? Dann nur aufnehmen, nie "damit öffnen"
    let von_uns = WINDOWS_ZIEHEN.with(|w| w.borrow().is_some());
    let nur_programme =
        von_uns || gezogen.iter().all(|g| ist_programm(&g.pfad) || g.pfad.to_lowercase().starts_with("shell:"));
    // Ein Icon aus einem unserer Docks darf NIE im Papierkorb landen (das wäre die echte EXE!)
    let loeschbar = !von_uns && papierkorb::loeschbar(&gezogen);
    mit_dock(fenster, |dock| {
        dock.ablage = Some(Ablage { gezogen, nur_programme, loeschbar, stelle: None, oeffnen: None });
        dock.wecken();
    })
    .is_some()
}

/// Wird drübergezogen: Lücke aufmachen oder Ziel-App hervorheben. Gibt den Effekt zurück.
pub fn ablage_ueber(fenster: HWND, x: i32, y: i32, erlaubt: u32) -> u32 {
    let effekt = mit_zustand(|z| {
        let i = z.docks.iter().position(|d| d.fenster == fenster)?;
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        let (u, w) = dock.achse().zu_dock(x as f32, y as f32);
        let voll = dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz;
        let mitte_u = dock.lage_u.wert;

        // Unter dem Zeiger liegt eine App? (Lücke rausrechnen, sonst trifft man daneben)
        let loeschbar = dock.ablage.as_ref().is_some_and(|a| a.loeschbar);
        let gesperrt = dock.e.gesperrt;
        let ziel = icon_unter(dock, u, w).filter(|&k| {
            let app = &dock.apps[k];
            if app.eintrag.ist_papierkorb() {
                return loeschbar;
            }
            // Ordner-Icon: echte Dateien hineinlegen (verschieben/kopieren)
            if Path::new(&app.eintrag.pfad).is_dir() {
                return loeschbar;
            }
            !app.eintrag.ist_trenner() && kann_dateien_oeffnen(&app.eintrag.pfad)
        });
        let in_ordner =
            ziel.filter(|&k| Path::new(&dock.apps[k].eintrag.pfad).is_dir()).map(|k| dock.apps[k].eintrag.pfad.clone());
        let auf_papierkorb = ziel.is_some_and(|k| dock.apps[k].eintrag.ist_papierkorb());
        let ist_quelle = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().is_some_and(|w| w.quelle == fenster));
        let ablage = dock.ablage.as_mut()?;
        if ist_quelle {
            // Zurück ins eigene Dock gezogen → Lücke an der neuen Stelle (= umsortieren).
            // Das gezogene Icon selbst zählt dabei nicht mit.
            let weg = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.index)).unwrap_or(usize::MAX);
            let ohne = dock
                .apps
                .iter()
                .enumerate()
                .filter(|(k, a)| *k != weg && a.rect.is_some_and(|r| r.x + r.b / 2.0 < u))
                .count();
            let stelle = if ohne >= weg { ohne + 1 } else { ohne }; // Stelle in der ganzen Liste
            let ablage = dock.ablage.as_mut()?;
            ablage.oeffnen = None;
            if ablage.stelle != Some(stelle) {
                ablage.stelle = Some(stelle);
                dock.wecken();
            }
            return Some(erlaubt & (ablage::EFFEKT_VERKNUEPFEN | ablage::EFFEKT_KOPIEREN));
        }
        let (stelle, oeffnen) = match ziel {
            // Auf den Papierkorb → löschen (auch Programme/Verknüpfungen: wer sie draufzieht, will das)
            Some(k) if auf_papierkorb => (None, Some(k)),
            // Auf ein Ordner-Icon → hineinlegen, auch Verknüpfungen/Programme (zum Hinzufügen zwischen die Icons ziehen)
            Some(k) if in_ordner.is_some() => (None, Some(k)),
            Some(k) if !ablage.nur_programme => (None, Some(k)),
            _ if voll || gesperrt => (None, None),
            _ => (Some(einfuege_stelle(dock, u, mitte_u)), None),
        };
        let ablage = dock.ablage.as_mut()?;
        if ablage.stelle != stelle || ablage.oeffnen != oeffnen {
            ablage.stelle = stelle;
            ablage.oeffnen = oeffnen;
            dock.wecken();
        }
        Some(if let Some(ordner) = in_ordner.filter(|_| oeffnen.is_some()) {
            // Wie im Explorer: gleiches Laufwerk = verschieben, anderes = kopieren
            let quelle =
                dock.ablage.as_ref().and_then(|a| a.gezogen.first()).map(|g| g.pfad.clone()).unwrap_or_default();
            if gleiches_laufwerk(&quelle, &ordner) && erlaubt & ablage::EFFEKT_VERSCHIEBEN != 0 {
                ablage::EFFEKT_VERSCHIEBEN
            } else {
                erlaubt & ablage::EFFEKT_KOPIEREN
            }
        } else if auf_papierkorb {
            // Mauszeiger "Verschieben" — wie beim echten Papierkorb
            if erlaubt & ablage::EFFEKT_VERSCHIEBEN != 0 {
                ablage::EFFEKT_VERSCHIEBEN
            } else {
                erlaubt & ablage::EFFEKT_KOPIEREN
            }
        } else if oeffnen.is_some() {
            if erlaubt & ablage::EFFEKT_KOPIEREN != 0 {
                ablage::EFFEKT_KOPIEREN
            } else {
                erlaubt & ablage::EFFEKT_VERKNUEPFEN
            }
        } else if stelle.is_some() {
            if erlaubt & ablage::EFFEKT_VERKNUEPFEN != 0 {
                ablage::EFFEKT_VERKNUEPFEN
            } else {
                erlaubt & ablage::EFFEKT_KOPIEREN
            }
        } else {
            ablage::EFFEKT_KEINER
        })
    })
    .flatten();
    effekt.unwrap_or(ablage::EFFEKT_KEINER)
}

/// Maus hat das Dock (beim Ziehen) wieder verlassen → Lücke schließen
pub fn ablage_verlassen(fenster: HWND) {
    mit_dock(fenster, |dock| {
        dock.ablage = None;
        dock.wecken();
    });
}

/// Losgelassen: aufnehmen oder mit der App öffnen
pub fn ablage_fallen(fenster: HWND, x: i32, y: i32, erlaubt: u32) -> u32 {
    let effekt = ablage_ueber(fenster, x, y, erlaubt);
    // Eigenes Icon zurück ins eigene Dock, oder Ziel-Dock voll → Icon bleibt im alten Dock
    let von_uns = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.quelle == fenster));
    if von_uns.is_some() {
        let voll = effekt == ablage::EFFEKT_KEINER;
        if von_uns == Some(true) || voll {
            WINDOWS_ZIEHEN.with(|w| {
                if let Some(w) = w.borrow_mut().as_mut() {
                    w.zurueck = true;
                }
            });
        }
        if von_uns == Some(true) {
            // Im eigenen Dock losgelassen → an die neue Stelle verschieben
            let weg = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.index)).unwrap_or(usize::MAX);
            mit_zustand(|z| {
                if let Some(d) = z.docks.iter_mut().find(|d| d.fenster == fenster) {
                    let stelle = d.ablage.take().and_then(|a| a.stelle);
                    d.luecke = Feder::neu(0.0);
                    if let Some(stelle) = stelle.filter(|_| weg < d.apps.len()) {
                        let ziel = if stelle > weg { stelle - 1 } else { stelle };
                        let app = d.apps.remove(weg);
                        d.apps.insert(ziel.min(d.apps.len()), app);
                        d.neu_ordnen = true;
                        // Das Ziehen merkt sich die neue Stelle (sonst würde es die falsche App zurückholen)
                        if let Some(zieh) = d.ziehen.as_mut() {
                            zieh.index = ziel.min(d.apps.len() - 1);
                        }
                    }
                    d.wecken();
                }
                speichern(z);
            });
            return effekt;
        }
    }
    // Kommt aus einem anderen Dock? Dann mit Name + eigenem Icon übernehmen
    let quell_eintrag = WINDOWS_ZIEHEN.with(|w| w.borrow().as_ref().map(|w| w.eintrag.clone()));
    let ergebnis = mit_zustand(|z| {
        let i = z.docks.iter().position(|d| d.fenster == fenster)?;
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        let ablage = dock.ablage.take()?;
        dock.wecken();

        if let Some(k) = ablage.oeffnen {
            let app = dock.apps.get_mut(k)?;
            let dateien = ablage.gezogen.iter().map(|g| g.pfad.clone()).collect();
            if app.eintrag.ist_papierkorb() {
                return Some(Ablage2::Loeschen(dateien));
            }
            if Path::new(&app.eintrag.pfad).is_dir() {
                return Some(Ablage2::InOrdner { ordner: app.eintrag.pfad.clone(), dateien });
            }
            app.huepfen = Some(Instant::now());
            return Some(Ablage2::Oeffnen { app: app.eintrag.pfad.clone(), dateien });
        }
        let Some(mut stelle) = ablage.stelle else {
            dock.wackeln = Some(Instant::now()); // voll
            return None;
        };
        // Die Lücke sofort schließen — das neue Icon ploppt genau dort auf
        dock.luecke = Feder::neu(0.0);
        for g in ablage.gezogen {
            if dock.apps.iter().any(|a| a.eintrag.pfad.eq_ignore_ascii_case(&g.pfad)) {
                continue; // doppelt
            }
            if dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz {
                dock.wackeln = Some(Instant::now());
                break;
            }
            let eintrag = match quell_eintrag.clone().filter(|e| e.pfad.eq_ignore_ascii_case(&g.pfad)) {
                Some(e) => e,
                None => {
                    let name = g.name.unwrap_or_else(|| {
                        Path::new(&g.pfad)
                            .file_stem()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| g.pfad.clone())
                    });
                    AppEintrag { name, pfad: g.pfad, icon: None }
                }
            };
            let vorlage = icons::lade_fuer(&eintrag);
            stelle = stelle.min(dock.apps.len());
            dock.apps.insert(stelle, DockApp::neu(eintrag, vorlage, false));
            stelle += 1;
        }
        dock.skaliert_fuer = 0.0;
        dock.neu_ordnen = true;
        speichern(z);
        None
    })
    .flatten();

    match ergebnis {
        Some(Ablage2::Oeffnen { app, dateien }) => {
            let argumente = dateien.iter().map(|d| format!("\"{d}\"")).collect::<Vec<_>>().join(" ");
            starte_mit(&app, Some(&argumente), false);
        }
        Some(Ablage2::Loeschen(dateien)) => {
            papierkorb::loeschen(dateien);
            // Wichtig: "nichts passiert" zurückmelden. Würden wir "verschoben" sagen, könnte der
            // Explorer die Dateien danach selbst (endgültig!) löschen — das machen wir ja schon.
            return ablage::EFFEKT_KEINER;
        }
        Some(Ablage2::InOrdner { ordner, dateien }) => {
            let verschieben = dateien.first().is_some_and(|d| gleiches_laufwerk(d, &ordner));
            papierkorb::in_ordner(dateien, ordner, verschieben);
            return ablage::EFFEKT_KEINER; // wir erledigen es selbst (wie beim Papierkorb)
        }
        None => {}
    }
    effekt
}

/// Liegen beide Pfade auf demselben Laufwerk? ("C:\a" und "c:\b" → ja)
fn gleiches_laufwerk(a: &str, b: &str) -> bool {
    let laufwerk = |p: &str| p.get(..2).map(|l| l.to_ascii_lowercase()).filter(|l| l.ends_with(':'));
    laufwerk(a).is_some() && laufwerk(a) == laufwerk(b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn laufwerk_vergleich() {
        assert!(super::gleiches_laufwerk(r"C:\Users\a.txt", r"c:\Ziel"));
        assert!(!super::gleiches_laufwerk(r"C:\a.txt", r"D:\Ziel"));
        assert!(!super::gleiches_laufwerk(r"\\server\a.txt", r"\\server\b"));
    }
}

/// Ergebnis beim Fallenlassen (wird erst nach dem Zustand ausgeführt)
pub(super) enum Ablage2 {
    Oeffnen { app: String, dateien: Vec<String> },
    Loeschen(Vec<String>),                             // auf den Papierkorb gezogen
    InOrdner { ordner: String, dateien: Vec<String> }, // auf ein Ordner-Icon gezogen
}

/// Was mit abgelegten Dateien passieren soll (alte Methode, falls Drag & Drop nicht angemeldet werden konnte)
pub(super) enum AblageAlt {
    /// Dateien mit einer App öffnen (z. B. Bild auf PhotoCraft gezogen)
    Oeffnen { app: String, dateien: Vec<String> },
    /// Ins Dock aufnehmen (schon erledigt)
    Aufgenommen,
    /// Auf den Papierkorb gezogen
    Loeschen(Vec<String>),
}

/// Kann man Dateien an diese App übergeben? (EXE oder Verknüpfung)
pub(super) fn kann_dateien_oeffnen(pfad: &str) -> bool {
    let klein = pfad.to_lowercase();
    klein.ends_with(".exe") || klein.ends_with(".lnk")
}

/// Ist das ein Programm (das man ins Dock aufnehmen will, statt es zu öffnen)?
pub(super) fn ist_programm(pfad: &str) -> bool {
    let klein = pfad.to_lowercase();
    klein.ends_with(".exe") || klein.ends_with(".lnk") || klein.ends_with(".url") || Path::new(pfad).is_dir()
}

/// Dateien wurden aufs Dock gezogen:
///   - Dokumente/Bilder direkt AUF ein App-Icon → mit dieser App öffnen
///   - sonst (oder Programme/Verknüpfungen) → ins Dock aufnehmen
pub(super) unsafe fn dateien_abgelegt(fenster: HWND, ablage: HDROP) {
    let mut punkt = POINT { x: 0, y: 0 };
    DragQueryPoint(ablage, &mut punkt);

    let anzahl = DragQueryFileW(ablage, u32::MAX, null_mut(), 0);
    let mut pfade = Vec::new();
    for i in 0..anzahl {
        let laenge = DragQueryFileW(ablage, i, null_mut(), 0) as usize;
        let mut puffer = vec![0u16; laenge + 1];
        DragQueryFileW(ablage, i, puffer.as_mut_ptr(), puffer.len() as u32);
        pfade.push(String::from_utf16_lossy(&puffer[..laenge]));
    }
    DragFinish(ablage);

    let ergebnis = mit_zustand(|z| {
        let i = z.docks.iter().position(|d| d.fenster == fenster)?;
        let platz = lage::max_icons(z.docks[i].kante, &z.docks[i].e, &umfeld_fuer(z, i));
        let dock = &mut z.docks[i];
        let sx = (punkt.x + dock.fenster_pos.0) as f32;
        let sy = (punkt.y + dock.fenster_pos.1) as f32;
        let (u, w) = dock.achse().zu_dock(sx, sy);

        // Auf ein App-Icon fallen gelassen — und es sind keine Programme? → damit öffnen
        if let Some(k) = icon_unter(dock, u, w) {
            let app = &mut dock.apps[k];
            if app.eintrag.ist_papierkorb() {
                let gezogen: Vec<Gezogen> = pfade.iter().map(|p| Gezogen { pfad: p.clone(), name: None }).collect();
                if papierkorb::loeschbar(&gezogen) {
                    return Some(AblageAlt::Loeschen(pfade.clone()));
                }
                return None;
            }
            if !app.eintrag.ist_trenner()
                && kann_dateien_oeffnen(&app.eintrag.pfad)
                && !pfade.iter().all(|p| ist_programm(p))
            {
                app.huepfen = Some(Instant::now());
                let ziel = app.eintrag.pfad.clone();
                dock.wecken();
                return Some(AblageAlt::Oeffnen { app: ziel, dateien: pfade.clone() });
            }
        }

        let mitte_u = dock.bg.x + dock.bg.b / 2.0;
        let mut stelle = einfuege_stelle(dock, u, mitte_u);
        for pfad in pfade.iter() {
            if dock.apps.iter().any(|a| a.eintrag.pfad.eq_ignore_ascii_case(pfad)) {
                continue; // doppelt
            }
            // Dock voll? Dann wackeln statt über den Bildschirmrand hinauszuwachsen
            if dock.apps.iter().filter(|a| !a.wird_entfernt).count() >= platz {
                dock.wackeln = Some(Instant::now());
                break;
            }
            let name =
                Path::new(pfad).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| pfad.clone());
            let eintrag = AppEintrag { name, pfad: pfad.clone(), icon: None };
            let vorlage = icons::lade_fuer(&eintrag);
            dock.apps.insert(stelle, DockApp::neu(eintrag, vorlage, false));
            stelle += 1;
        }
        dock.skaliert_fuer = 0.0;
        dock.neu_ordnen = true;
        dock.wecken();
        speichern(z);
        Some(AblageAlt::Aufgenommen)
    })
    .flatten();

    match ergebnis {
        Some(AblageAlt::Oeffnen { app, dateien }) => {
            // Jede Datei in Anführungszeichen, durch Leerzeichen getrennt
            let argumente = dateien.iter().map(|d| format!("\"{d}\"")).collect::<Vec<_>>().join(" ");
            starte_mit(&app, Some(&argumente), false);
        }
        Some(AblageAlt::Loeschen(dateien)) => papierkorb::loeschen(dateien),
        _ => {}
    }
}

// ═══════════════════════════════════════════════════════════════
//  Menüs
// ═══════════════════════════════════════════════════════════════
