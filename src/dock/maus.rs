// dock/maus.rs — Maus im Dock: Drüberfahren, Klicken, Icons umsortieren, Docks verschieben, Loslassen.

use super::*;

pub(super) fn maus_jetzt() -> (f32, f32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut p);
    }
    (p.x as f32, p.y as f32)
}

/// Mausposition aus `l` (Fenster-Pixel) → Bildschirm
pub(super) fn maus_schirm(dock: &Dock, l: LPARAM) -> (f32, f32) {
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    ((x + dock.fenster_pos.0) as f32, (y + dock.fenster_pos.1) as f32)
}

/// Mausposition aus `l` → Dock-Koordinaten (u, w)
pub(super) fn maus_dock(dock: &Dock, l: LPARAM) -> (f32, f32) {
    let (x, y) = maus_schirm(dock, l);
    dock.achse().zu_dock(x, y)
}

/// Welches Icon liegt unter dem Punkt? (Dock-Koordinaten)
pub(super) fn icon_unter(dock: &Dock, u: f32, w: f32) -> Option<usize> {
    dock.apps.iter().position(|app| {
        app.rect.is_some_and(|r| !app.wird_entfernt && u >= r.x && u < r.x + r.b && w >= dock.bg.y && w < r.y + r.h)
    })
}

pub(super) unsafe fn maus_bewegt(fenster: HWND, l: LPARAM) {
    if dock_verschieben(fenster, l) {
        return;
    }
    if mit_dock(fenster, |d| !d.maus_verfolgt).unwrap_or(false) {
        geloescht::nachsehen(); // Maus kommt aufs Dock
    }
    maus_bewegt_im_dock(fenster, l);
    pfeile_pruefen(fenster);

    // Icon aus ALLEN Docks rausgezogen? Dann übernimmt das Windows-Drag & Drop
    // (→ Desktop, Explorer-Ordner, ...). Trennlinien sind keine Dateien → die nicht.
    let starten = mit_dock(fenster, |dock| {
        // Sobald es das eigene Dock verlässt — auch auf dem Weg zu einem anderen Dock. So
        // verhält sich das Ziehen überall gleich: andere Docks machen eine Lücke auf, genau wie
        // beim Reinziehen aus dem Explorer.
        let z = dock.ziehen.as_mut().filter(|z| z.aktiv && !z.windows && z.raus.wert > 0.5)?;
        let app = dock.apps.get(z.index).filter(|a| !a.eintrag.ist_trenner())?;
        z.windows = true;
        Some((z.index, app.eintrag.clone(), app.normal.clone()))
    })
    .flatten();
    if let Some((index, eintrag, bild)) = starten {
        windows_ziehen(fenster, index, eintrag, bild);
    }
}

/// Das Windows-Drag & Drop für ein rausgezogenes Icon. Wartet, bis losgelassen wurde.
pub(super) unsafe fn windows_ziehen(fenster: HWND, index: usize, eintrag: AppEintrag, bild: Option<Icon>) {
    ReleaseCapture();
    let pfad = eintrag.pfad.clone();
    let pfad = pfad.as_str();
    WINDOWS_ZIEHEN.with(|w| *w.borrow_mut() = Some(WindowsZiehen { quelle: fenster, index, eintrag, zurueck: false }));
    // Während Windows das Ziehen steuert, läuft unsere normale Schleife nicht → per Timer malen
    let steuer = STEUER.with(|s| s.get());
    SetTimer(steuer, TIMER_ZIEH_BILD, 15, None);

    // Original gelöscht? Dann die Sicherheitskopie übergeben (landet mit dem alten Namen auf dem Desktop)
    let uebergeben = zum_ziehen(pfad);
    let ergebnis = ablage::ziehen_starten(fenster, &uebergeben, bild.as_ref());

    KillTimer(steuer, TIMER_ZIEH_BILD);
    // Alte Methode: WM_DROPFILES kommt evtl. erst, wenn WINDOWS_ZIEHEN schon leer ist → vormerken
    let mut wartend: MSG = std::mem::zeroed();
    EIGENES_FALLEN.set(PeekMessageW(&mut wartend, null_mut(), WM_DROPFILES, WM_DROPFILES, PM_NOREMOVE) != 0);
    let zurueck = WINDOWS_ZIEHEN.with(|w| w.borrow_mut().take()).is_some_and(|w| w.zurueck);

    mit_zustand(|z| {
        let Some(dock) = z.docks.iter_mut().find(|d| d.fenster == fenster) else { return };
        let Some(zieh) = dock.ziehen.take() else { return };
        dock.gedrueckt = None;
        dock.maus_verfolgt = false;
        dock.neu_ordnen = true;
        dock.wecken();
        let passt = dock.apps.get(zieh.index).is_some_and(|a| a.eintrag.pfad == pfad);
        match ergebnis {
            // Auf dem Desktop / in einem Ordner / in einem anderen Dock gelandet → hier weg
            ablage::ZiehErgebnis::Abgelegt if !zurueck && passt => {
                dock.apps.remove(zieh.index);
            }
            // Losgelassen, wo es niemand nimmt (z. B. Taskleiste) → verpufft wie früher
            ablage::ZiehErgebnis::Abgelehnt if !zurueck && passt => {
                let app = dock.apps.remove(zieh.index);
                let g = dock.groesse.wert;
                let rect = Rechteck { x: zieh.u.wert - g / 2.0, y: dock.bg.y + dock.innen_px() + g * 0.12, b: g, h: g };
                dock.verpuffen.push(Verpuffen { icon: app.normal, rect, rest: Feder::neu(1.0) });
            }
            // Esc gedrückt, zurück ins Dock oder Ziehen ging gar nicht los → Icon gleitet wieder
            // an seinen Platz (nie einfach löschen, wenn nichts passiert ist)
            _ => {}
        }
        speichern(z);
    });
}

/// Mausbewegung über einem Dock (Hover, Umsortieren beim Ziehen)
pub(super) unsafe fn maus_bewegt_im_dock(fenster: HWND, l: LPARAM) {
    mit_dock(fenster, |dock| {
        if !dock.maus_verfolgt {
            maus_verlassen_melden(dock.fenster);
            dock.maus_verfolgt = true;
            // Maus kommt aufs Dock → bei der Gelegenheit schauen, ob der Papierkorb noch stimmt
            papierkorb::bald_pruefen();
        }

        let (x, y) = maus_schirm(dock, l);
        let (u, _) = dock.achse().zu_dock(x, y);
        let platz = dock.ziehen.as_ref().map(|z| ziel_platz(dock, u, dock.lage_u.wert, z.index));

        if let Some(z) = dock.ziehen.as_mut() {
            // Gesperrt: Icons bleiben, wo sie sind (Klicken geht weiter)
            if !z.aktiv && !dock.e.gesperrt && ((x - z.start.0).abs() > 6.0 || (y - z.start.1).abs() > 6.0) {
                z.aktiv = true;
                dock.gedrueckt = None;
            }
            // Umsortieren: Icon an den Platz unter der Maus schieben → die anderen gleiten zur Seite
            if z.aktiv && z.raus.wert < 0.5 && z.index < dock.apps.len() {
                if let Some(neu) = platz.filter(|&p| p != z.index && p < dock.apps.len()) {
                    let alt = z.index;
                    z.index = neu;
                    let app = dock.apps.remove(alt);
                    dock.apps.insert(neu, app);
                    dock.neu_ordnen = true;
                }
            }
        }
        dock.wecken();
    });
}

pub(super) unsafe fn maus_gedrueckt(fenster: HWND, l: LPARAM) {
    mit_dock(fenster, |dock| {
        let (u, w) = maus_dock(dock, l);
        if let Some(index) = icon_unter(dock, u, w) {
            let start_u = dock.apps[index].rect.map_or(u, |r| r.x + r.b / 2.0);
            dock.gedrueckt = Some(index);
            dock.ziehen = Some(Ziehen {
                index,
                start: maus_schirm(dock, l),
                aktiv: false,
                u: Feder::neu(start_u),
                raus: Feder::neu(0.0),
                ziel_dock: None,
                windows: false,
            });
            // "Capture": Maus-Ereignisse kommen weiter zu uns, auch außerhalb des Docks
            SetCapture(fenster);
            dock.wecken();
        } else if !dock.fixiert && dock.bg.enthaelt(u, w) {
            // Am Hintergrund gepackt → ganzes Dock verschieben
            dock.verschieben = Some(Verschieben {
                start: maus_schirm(dock, l),
                start_mitte: dock.lage_u.wert,
                start_abstand: dock.lage_w.wert,
            });
            SetCapture(fenster);
            dock.wecken();
        }
    });
}

/// Ganzes Dock mit der Maus verschieben. Überdeckt es dabei ein anderes Dock, bleibt es stehen.
pub(super) fn dock_verschieben(fenster: HWND, l: LPARAM) -> bool {
    mit_zustand(|z| {
        let Some(i) = z.docks.iter().position(|d| d.fenster == fenster) else { return false };
        if z.docks[i].verschieben.is_none() {
            return false;
        }
        let umfelder: Vec<lage::Umfeld> = (0..z.docks.len()).map(|j| umfeld_fuer(z, j)).collect();
        let d = &z.docks[i];
        let Some(v) = &d.verschieben else { return false };
        let u = &umfelder[i];
        let (b, s) = (u.bereich, d.skalierung);
        let (sx, sy) = maus_schirm(d, l);
        let (u0, w0) = lage::zu_dock(d.kante, &b, v.start.0, v.start.1);
        let (u1, w1) = lage::zu_dock(d.kante, &b, sx, sy);
        let n = d.apps.len();

        // Neue Position entlang der Kante (nahe der Mitte rastet es ein)
        let mut position = lage::position_aus_mitte(d.kante, v.start_mitte + (u1 - u0), &d.e, n, u);
        if (position - 0.5).abs() < 0.015 {
            position = 0.5;
        }
        // Neuer Abstand zum Rand
        let max = lage::max_abstand_einstellung(d.kante, &d.e, u);
        let abstand = (((v.start_abstand + (w1 - w0)) / s).round() as i32).clamp(0, max.max(0));

        // Passt das, ohne ein anderes Dock, den Musik-Player oder die Lautstärke zu überdecken?
        // (Ein Dock mit Player außen am Rand sitzt um dessen Platz weiter innen — das zählt mit.)
        let mit_platz = |e: &crate::config::Einstellungen, id: u32, skal: f32| {
            let mut e = e.clone();
            e.abstand_unten += (super::karten_platz(id) / skal).round() as i32;
            e
        };
        let mut andere: Vec<Rechteck> = z
            .docks
            .iter()
            .enumerate()
            .filter(|(j, o)| *j != i && o.aktiv)
            .map(|(j, o)| {
                lage::rechteck(o.kante, o.position, &mit_platz(&o.e, o.id, o.skalierung), o.apps.len(), &umfelder[j])
            })
            .collect();
        // Player und Lautstärke: fremde sind Hindernisse, die eigenen wandern mit dem Dock mit
        let karten = [crate::player::karten_lage(), crate::lautstaerke::karten_lage()];
        andere.extend(karten.iter().flatten().filter(|(dock, _)| *dock != d.id).map(|(_, k)| *k));
        let eigene: Vec<Rechteck> =
            karten.iter().flatten().filter(|(dock, _)| *dock == d.id).map(|(_, k)| *k).collect();
        let jetzt = lage::rechteck(d.kante, d.position, &mit_platz(&d.e, d.id, s), n, u);
        let passt = |pos: f32, abst: i32| {
            let mut e = d.e.clone();
            e.abstand_unten = abst;
            let r = lage::rechteck(d.kante, pos, &mit_platz(&e, d.id, s), n, u);
            let ((rx, ry), (jx, jy)) = (r.mitte(), jetzt.mitte());
            let mit = eigene.iter().map(|k| Rechteck { x: k.x + rx - jx, y: k.y + ry - jy, ..*k });
            let alle: Vec<Rechteck> = mit.chain([r]).collect();
            !andere.iter().any(|o| alle.iter().any(|k| lage::zu_nah(k, o, s)))
        };
        let (alt_pos, alt_abst) = (d.position, d.e.abstand_unten);
        let neu =
            [(position, abstand), (position, alt_abst), (alt_pos, abstand)].into_iter().find(|(p, a)| passt(*p, *a));

        let d = &mut z.docks[i];
        if let Some((p, a)) = neu {
            d.position = p;
            d.e.abstand_unten = a;
        }
        d.wecken();
        true
    })
    .unwrap_or(false)
}

/// Was beim Loslassen passieren soll (wird erst nach dem Loslassen des Zustands ausgeführt)
pub(super) enum NachLoslassen {
    Nichts,
    Starten(String),
    Geloescht(String),               // Programm gibt es nicht mehr → nachfragen
    Admin(String),                   // Umschalt+Klick
    Umschalten(Ziel, String),        // läuft schon → Fenster nach vorne holen / minimieren (sonst starten)
    Stapel(String, Rechteck, Kante), // Ordner: Inhalt neben dem Icon (Bildschirm-Rechteck) zeigen
    Speichern,
}

/// Was ein Klick auf App `i` auslöst (Maus oder Nummer)
fn angeklickt(dock: &mut Dock, i: usize, wechseln: bool, als_admin: bool) -> NachLoslassen {
    let anfang = dock.bg;
    let (achse, kante) = (dock.achse(), dock.kante);
    let Some(app) = dock.apps.get_mut(i) else { return NachLoslassen::Nichts };
    let pfad = app.eintrag.pfad.clone();
    // Ordner → als Stapel aufklappen (statt im Explorer öffnen)
    if Path::new(&pfad).is_dir() {
        let icon = app.rect.unwrap_or(anfang);
        let anker = Rechteck { x: icon.x, y: anfang.y, b: icon.b, h: anfang.h };
        return NachLoslassen::Stapel(pfad, achse.zu_bildschirm(anker), kante);
    }
    if app.geloescht {
        return NachLoslassen::Geloescht(pfad);
    }
    // Umschalt+Klick: als Administrator starten
    if als_admin {
        app.huepfen = Some(Instant::now());
        return NachLoslassen::Admin(pfad);
    }
    // Läuft schon? Dann (wie die Taskleiste) zum Fenster wechseln statt neu zu starten
    if wechseln && app.laeuft {
        return NachLoslassen::Umschalten(app.ziel.clone(), pfad);
    }
    app.huepfen = Some(Instant::now());
    NachLoslassen::Starten(pfad)
}

/// Tastenkürzel "App per Nummer starten": Nummern über die Icons, dazu das kleine Zahlenfenster.
/// Gezählt wird durch alle eingeschalteten Docks, in der Reihenfolge der Einstellungen.
pub(super) fn app_per_nummer() {
    if crate::nummer::schliessen() {
        return; // war schon offen
    }
    nummern_zeigen(Some("")); // zuerst — holt auch versteckte Docks her
    let anzahl = mit_zustand(|z| {
        let mut n = 0;
        for dock in z.docks.iter_mut() {
            let schrift = (dock.groesse.wert * 0.28).clamp(11.0 * dock.skalierung, 26.0 * dock.skalierung);
            for app in dock.apps.iter_mut() {
                let zaehlt = dock.zeigen && !app.eintrag.ist_trenner() && !app.wird_entfernt;
                app.nummer = zaehlt.then(|| {
                    n += 1;
                    (n, crate::schrift::maske(&n.to_string(), schrift, 700))
                });
            }
        }
        n
    });
    if anzahl.unwrap_or(0) == 0 || !crate::nummer::oeffnen(&stil_fuer(None), STEUER.with(|s| s.get())) {
        nummern_zeigen(None);
    }
}

/// Wie heißt App Nummer `n`? (None = so viele gibt es nicht)
pub fn nummer_name(n: usize) -> Option<String> {
    mit_zustand(|z| z.docks.iter().find_map(|d| d.apps.get(nummer_stelle(d, n)?).map(|a| a.eintrag.name.clone())))
        .flatten()
}

fn nummer_stelle(dock: &Dock, n: usize) -> Option<usize> {
    dock.apps.iter().position(|a| a.nummer.as_ref().is_some_and(|(k, _)| *k == n))
}

/// Zahlenfenster ist zu: Nummern weg und App `n` starten — genau wie ein Klick (0 = abgebrochen)
pub(super) unsafe fn nummer_fertig(n: usize) {
    nummern_zeigen(None);
    let gewaehlt = mit_zustand(|z| {
        let wechseln = z.allgemein.fenster_wechseln;
        z.docks.iter_mut().find_map(|dock| {
            let k = nummer_stelle(dock, n)?;
            dock.wecken();
            Some((dock.fenster, angeklickt(dock, k, wechseln, false)))
        })
    });
    if let Some((fenster, aktion)) = gewaehlt.flatten() {
        ausfuehren(fenster, Some(aktion));
    }
}

pub(super) unsafe fn maus_losgelassen(fenster: HWND, l: LPARAM) {
    ReleaseCapture();
    let aktion = mit_zustand(|z| {
        let Some(quelle) = z.docks.iter().position(|d| d.fenster == fenster) else {
            return NachLoslassen::Nichts;
        };
        let wechseln = z.allgemein.fenster_wechseln;
        let (sx, sy) = maus_schirm(&z.docks[quelle], l);
        let dock = &mut z.docks[quelle];
        if dock.verschieben.take().is_some() {
            dock.wecken();
            return NachLoslassen::Speichern; // neue Lage merken
        }
        let (u, w) = dock.achse().zu_dock(sx, sy);
        dock.gedrueckt = None;
        dock.wecken();
        let Some(zieh) = dock.ziehen.take() else { return NachLoslassen::Nichts };

        if !zieh.aktiv {
            // Kein Ziehen → Klick → hüpfen + starten.
            // (Etwas großzügig prüfen: das Icon war ja eingedrückt, also kleiner.)
            let g = dock.groesse.wert;
            let bg_anfang = dock.bg.y;
            let als_admin = dock.e.maus_extras && umschalt_gedrueckt();
            let Some(app) = dock.apps.get(zieh.index) else { return NachLoslassen::Nichts };
            let Some(r) = app.rect.map(|r| r.vergroessert(g * 0.2)) else { return NachLoslassen::Nichts };
            if !app.eintrag.ist_trenner() && u >= r.x && u < r.x + r.b && w >= bg_anfang && w < r.y + r.h {
                return angeklickt(dock, zieh.index, wechseln, als_admin);
            }
            return NachLoslassen::Nichts;
        }

        // Über einem vollen Dock losgelassen? Dann wackelt es, und das Icon bleibt, wo es war.
        if let Some(ziel) = zieh.ziel_dock.filter(|&i| i < z.docks.len() && zieh.raus.wert > 0.5) {
            let platz = lage::max_icons(z.docks[ziel].kante, &z.docks[ziel].e, &umfeld_fuer(z, ziel));
            let belegt = z.docks[ziel].apps.iter().filter(|a| !a.wird_entfernt).count();
            if belegt >= platz {
                z.docks[ziel].wackeln = Some(Instant::now());
                z.docks[ziel].wecken();
                let dock = &mut z.docks[quelle];
                dock.neu_ordnen = true;
                return NachLoslassen::Nichts;
            }
        }
        let dock = &mut z.docks[quelle];

        if zieh.index >= dock.apps.len() {
            return NachLoslassen::Nichts; // Liste hat sich inzwischen geändert (z. B. neu geladen)
        }
        if zieh.raus.wert > 0.5 {
            let app = dock.apps.remove(zieh.index);
            dock.neu_ordnen = true;

            // Über einem anderen Dock losgelassen → dorthin verschieben
            if let Some(ziel) = zieh.ziel_dock.filter(|&i| i < z.docks.len()) {
                let ziel_dock = &mut z.docks[ziel];
                let (zu, _) = ziel_dock.achse().zu_dock(sx, sy);
                let mitte_u = ziel_dock.bg.x + ziel_dock.bg.b / 2.0;
                let stelle = einfuege_stelle(ziel_dock, zu, mitte_u);
                // Doppelte Apps nicht nochmal aufnehmen — Trennlinien darf es aber mehrfach geben
                // (sonst wäre eine Trennlinie, die man in ein Dock mit Trennlinie zieht, einfach weg)
                let doppelt = !app.eintrag.ist_trenner()
                    && ziel_dock.apps.iter().any(|a| a.eintrag.pfad.eq_ignore_ascii_case(&app.eintrag.pfad));
                if !doppelt {
                    let mut neu = DockApp::neu(app.eintrag, app.gross, false);
                    neu.geloescht = app.geloescht;
                    neu.da = Feder::neu(0.0);
                    ziel_dock.apps.insert(stelle, neu);
                    ziel_dock.skaliert_fuer = 0.0;
                    ziel_dock.neu_ordnen = true;
                    ziel_dock.wecken();
                }
            } else {
                // Ins Leere → verpuffen lassen
                let dock = &mut z.docks[quelle];
                let g = dock.groesse.wert;
                let rect = Rechteck { x: zieh.u.wert - g / 2.0, y: dock.bg.y + dock.innen_px() + g * 0.12, b: g, h: g };
                dock.verpuffen.push(Verpuffen { icon: app.normal, rect, rest: Feder::neu(1.0) });
            }
        } else if let Some(app) = dock.apps.get_mut(zieh.index) {
            // Abgelegt → gleitet von der Maus an seinen Platz
            let g = dock.groesse.wert;
            app.rect = Some(Rechteck { x: zieh.u.wert - g / 2.0, y: 0.0, b: g, h: g });
            dock.neu_ordnen = true;
        }
        NachLoslassen::Speichern
    });
    crate::nummer::schliessen(); // Icon angeklickt statt Zahl getippt
    ausfuehren(fenster, aktion);
}

/// Führt aus, was ein Klick ausgelöst hat. Erst hier, weil Starten & Menüs warten können —
/// solange darf der Zustand nicht ausgeliehen sein.
unsafe fn ausfuehren(fenster: HWND, aktion: Option<NachLoslassen>) {
    // Ließ sich nicht starten (z. B. Datei gelöscht)? Dann nicht hüpfen, sondern das Dock
    // kurz wackeln lassen — so merkt man, dass etwas nicht stimmt.
    let fehlgeschlagen = |pfad: &str| {
        mit_dock(fenster, |d| {
            if let Some(app) = d.apps.iter_mut().find(|a| a.eintrag.pfad == pfad) {
                app.huepfen = None;
            }
            d.wackeln = Some(Instant::now());
            d.wecken();
        });
    };
    match aktion {
        Some(NachLoslassen::Starten(pfad)) if crate::config::hdr_ziel(&pfad).is_some() => {
            crate::hdr::umschalten(crate::config::hdr_ziel(&pfad).flatten());
            hdr_icons_neu();
            // Windows braucht einen Moment zum Umschalten → gleich nochmal nachsehen
            SetTimer(STEUER.with(|s| s.get()), TIMER_HDR, 1500, None);
        }
        Some(NachLoslassen::Starten(pfad)) => {
            if !starte_app(&pfad) {
                fehlgeschlagen(&pfad);
            }
        }
        Some(NachLoslassen::Geloescht(pfad)) => {
            if !geloescht::angeklickt(fenster, &pfad) && !starte_app(&pfad) {
                fehlgeschlagen(&pfad);
            }
        }
        Some(NachLoslassen::Admin(pfad)) => {
            if !starte_mit(&pfad, None, true) {
                fehlgeschlagen(&pfad);
            }
        }
        Some(NachLoslassen::Umschalten(ziel, pfad)) => {
            // Kein Fenster gefunden (z. B. nur im Infobereich)? Dann ganz normal starten.
            if !laufend::umschalten(&ziel) {
                mit_dock(fenster, |d| d.huepfen(d.apps.iter().position(|a| a.eintrag.pfad == pfad)));
                if !starte_app(&pfad) {
                    fehlgeschlagen(&pfad);
                }
            }
        }
        Some(NachLoslassen::Stapel(ordner, anker, kante)) => {
            let stil = stil_fuer(Some(fenster));
            if let Some(crate::stapel::Wahl::Oeffnen(pfad)) =
                crate::stapel::zeigen(&stil, anker, kante, &ordner, &mut |pfad| datei_menue(&stil, pfad))
            {
                let _ = starte_app(&pfad.to_string_lossy());
            }
            // Maus ist jetzt woanders → Dock aufwecken (Zoom zurück, ggf. ausblenden)
            mit_dock(fenster, |d| {
                d.maus_verfolgt = false;
                d.wecken();
            });
        }
        Some(NachLoslassen::Speichern) => {
            mit_zustand(|z| speichern(z));
        }
        _ => {}
    }
}

// ── Modernes Drag & Drop: wird von ablage.rs aufgerufen ──────────

/// Ist Umschalt gedrückt?
fn umschalt_gedrueckt() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    unsafe { GetKeyState(VK_SHIFT as i32) < 0 }
}

/// App unter der Maus, falls die Maus-Extras an sind: (Pfad, Ziel, läuft sie?)
fn app_fuer_extras(fenster: HWND) -> Option<(String, Ziel, bool)> {
    mit_dock(fenster, |dock| {
        if !dock.e.maus_extras || dock.versteckt.wert > 0.5 {
            return None;
        }
        let (x, y) = maus_jetzt();
        let (u, w) = dock.achse().zu_dock(x, y);
        let i = icon_unter(dock, u, w)?;
        let app = &dock.apps[i];
        if app.eintrag.ist_trenner() || app.ist_ordner {
            return None;
        }
        Some((app.eintrag.pfad.clone(), app.ziel.clone(), app.laeuft))
    })
    .flatten()
}

/// Mittelklick auf ein Icon: neues Fenster bzw. noch eine Instanz starten
pub(super) unsafe fn mittelklick(fenster: HWND, _l: LPARAM) {
    let Some((pfad, _, _)) = app_fuer_extras(fenster) else { return };
    mit_dock(fenster, |d| d.huepfen(d.apps.iter().position(|a| a.eintrag.pfad == pfad)));
    starte_app(&pfad);
}

thread_local! {
    static RAD_REST: Cell<i32> = const { Cell::new(0) }; // angesammelte Rad-Bewegung (Feinscroll-Mäuse)
    // Wo wir beim Blättern gerade sind: (welches Fenster, wann zuletzt)
    static RAD_STAND: Cell<Option<(HWND, Instant)>> = const { Cell::new(None) };
}

/// Mausrad über einer laufenden App: durch ihre Fenster blättern (eine Rast = ein Fenster weiter)
pub(super) unsafe fn mausrad(fenster: HWND, delta: i16) {
    let Some((pfad, ziel, true)) = app_fuer_extras(fenster) else {
        RAD_REST.with(|r| r.set(0));
        return;
    };
    // Mäuse mit Feinscroll schicken viele kleine Schritte — erst ab einer ganzen Rast (120) blättern
    let summe = RAD_REST.with(|r| r.get()) + delta as i32;
    RAD_REST.with(|r| r.set(summe % 120));
    let schritte = summe / 120;
    if schritte != 0 {
        waehlen(fenster, &pfad, &ziel, schritte);
    }
}

/// Fenster-Wahl mit Pfeiltasten/Mausrad: welche App, ihre Fenster (Reihenfolge der Vorschau), welches
struct Wahl {
    pfad: String,
    liste: Vec<HWND>,
    index: usize,
}

thread_local! {
    static WAHL: RefCell<Option<Wahl>> = const { RefCell::new(None) };
}

/// Ein Schritt der Fenster-Wahl: Rahmen in der Vorschau weiterschieben (der erste Schritt setzt ihn
/// aufs aktive Fenster). 0,65 s ohne weiteren Schritt → das gewählte Fenster kommt nach vorne.
/// `schritte` > 0 = zurück, < 0 = weiter
unsafe fn waehlen(fenster: HWND, pfad: &str, ziel: &Ziel, schritte: i32) {
    let index = WAHL.with(|w| {
        let mut w = w.borrow_mut();
        match w.as_mut().filter(|w| w.pfad == pfad) {
            Some(w) => {
                w.index = (w.index as i32 - schritte).rem_euclid(w.liste.len() as i32) as usize;
                Some(w.liste[w.index])
            }
            None => {
                // Gleiche Reihenfolge wie die Bilder in der Vorschau
                let liste = crate::fensterbild::quellen_fuer(pfad).unwrap_or_else(|| {
                    let mut l = laufend::fenster_von(ziel);
                    l.truncate(5);
                    l
                });
                let index = liste.iter().position(|&f| f == GetForegroundWindow()).unwrap_or(0);
                let gewaehlt = liste.get(index).copied();
                *w = gewaehlt.map(|_| Wahl { pfad: pfad.to_string(), liste, index });
                gewaehlt
            }
        }
    });
    let Some(gewaehlt) = index else { return };
    let akzent = mit_dock(fenster, |d| {
        d.vorschau_sofort = true;
        d.wecken();
        let a = Stil::von(&d.e).akzent;
        (a.r, a.g, a.b)
    })
    .unwrap_or((120, 140, 255));
    crate::fensterbild::markieren(gewaehlt, akzent);
    SetTimer(fenster, TIMER_WAHL, 650, None); // jeder Schritt startet die Wartezeit neu
}

/// Wartezeit vorbei → gewähltes Fenster nach vorne, Vorschau zu
pub(super) unsafe fn wahl_fertig(fenster: HWND) {
    let wahl = wahl_beenden(fenster);
    if let Some(w) = wahl {
        laufend::nach_vorne(w.liste[w.index]);
        crate::fensterbild::schliessen();
        mit_dock(fenster, |d| d.vorschau_pause = d.hover_seit.map(|(k, _)| k));
    }
}

/// Wahl beenden ohne etwas zu öffnen (Maus ist weg)
unsafe fn wahl_beenden(fenster: HWND) -> Option<Wahl> {
    let wahl = WAHL.with(|w| w.borrow_mut().take())?;
    KillTimer(fenster, TIMER_WAHL);
    crate::fensterbild::markieren(null_mut(), (0, 0, 0));
    mit_dock(fenster, |d| d.vorschau_sofort = false);
    Some(wahl)
}

/// Kontextmenü für eine Datei im Ordner-Stapel. `true` = abgebrochen (Stapel wieder öffnen).
fn datei_menue(stil: &Stil, pfad: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{SHObjectProperties, SHOP_FILEPATH};
    const OEFFNEN: usize = 1;
    const ADMIN: usize = 2;
    const ORT: usize = 3;
    const UMBENENNEN: usize = 4;
    const LOESCHEN: usize = 5;
    const EIGENSCHAFTEN: usize = 6;
    let mut eintraege = vec![(OEFFNEN, crate::sprache::tr("Öffnen").to_string())];
    let klein = pfad.to_lowercase();
    if [".exe", ".lnk", ".bat", ".cmd", ".msi"].iter().any(|e| klein.ends_with(e)) {
        eintraege.push((ADMIN, crate::sprache::tr("Als Administrator starten").into()));
    }
    eintraege.push((ORT, crate::sprache::tr("Dateispeicherort öffnen").into()));
    eintraege.push((0, String::new()));
    eintraege.push((UMBENENNEN, crate::sprache::tr("Umbenennen …").into()));
    eintraege.push((LOESCHEN, crate::sprache::tr("In den Papierkorb").into()));
    eintraege.push((0, String::new()));
    eintraege.push((EIGENSCHAFTEN, crate::sprache::tr("Eigenschaften").into()));
    match crate::menue::zeigen(stil, &eintraege) {
        OEFFNEN => {
            let _ = starte_app(pfad);
        }
        ADMIN => {
            starte_mit(pfad, None, true);
        }
        ORT => speicherort_oeffnen(pfad),
        UMBENENNEN => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["--datei-umbenennen", pfad]).spawn();
            }
        }
        LOESCHEN => papierkorb::loeschen(vec![pfad.to_string()]),
        EIGENSCHAFTEN => unsafe {
            let breit = crate::icons::breit(pfad);
            SHObjectProperties(null_mut(), SHOP_FILEPATH as u32, breit.as_ptr(), null());
        },
        _ => return true,
    }
    false
}

/// Pfeiltasten (←↑ zurück, →↓ weiter) blättern durch die Fenster — nur solange die Maus auf einer
/// laufenden App liegt. Nur dann fangen wir die Tasten ab, sonst gehören sie wieder allen.
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP};
const PFEILE: [(i32, u16); 4] = [(0x7101, VK_LEFT), (0x7102, VK_UP), (0x7103, VK_RIGHT), (0x7104, VK_DOWN)];

pub(super) unsafe fn pfeile_pruefen(fenster: HWND) {
    let an = app_fuer_extras(fenster).is_some_and(|(_, _, laeuft)| laeuft);
    let war = mit_dock(fenster, |d| std::mem::replace(&mut d.pfeile_an, an)).unwrap_or(false);
    if !an {
        wahl_beenden(fenster); // Maus weg → Fenster-Wahl abbrechen
    }
    if an != war {
        for (id, taste) in PFEILE {
            if an {
                RegisterHotKey(fenster, id, 0, taste as u32);
            } else {
                UnregisterHotKey(fenster, id);
            }
        }
    }
}

/// Eine abgefangene Pfeiltaste. `true` = war eine von uns.
pub(super) unsafe fn pfeil(fenster: HWND, id: i32) -> bool {
    let Some(&(_, taste)) = PFEILE.iter().find(|(i, _)| *i == id) else { return false };
    match app_fuer_extras(fenster) {
        Some((pfad, ziel, true)) => {
            waehlen(fenster, &pfad, &ziel, if taste == VK_LEFT || taste == VK_UP { 1 } else { -1 })
        }
        // Maus ist doch nicht mehr drauf (Verlassen verpasst) → freigeben und die Taste normal weitergeben
        _ => {
            pfeile_pruefen(fenster);
            taste_senden(taste);
        }
    }
    true
}

unsafe fn taste_senden(taste: u16) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_KEYBOARD, KEYEVENTF_KEYUP};
    let mut eingaben: [INPUT; 2] = std::mem::zeroed();
    for (k, e) in eingaben.iter_mut().enumerate() {
        e.r#type = INPUT_KEYBOARD;
        e.Anonymous.ki.wVk = taste;
        e.Anonymous.ki.dwFlags = if k == 1 { KEYEVENTF_KEYUP } else { 0 };
    }
    SendInput(2, eingaben.as_ptr(), std::mem::size_of::<INPUT>() as i32);
}

/// HDR-Schalter im Dock zeigen den aktuellen Stand (nach Klick, alle paar Sekunden und wenn Windows
/// die Anzeige geändert hat) — neu gemalt wird nur, wenn sich etwas geändert hat
pub(super) fn hdr_icons_neu() {
    mit_zustand(|z| {
        let monitore =
            if z.docks.iter().any(|d| d.apps.iter().any(|a| crate::config::hdr_ziel(&a.eintrag.pfad).is_some())) {
                crate::hdr::monitore()
            } else {
                return;
            };
        for dock in z.docks.iter_mut() {
            let mut geaendert = false;
            for app in dock.apps.iter_mut() {
                let Some(kennung) = crate::config::hdr_ziel(&app.eintrag.pfad) else { continue };
                let an = monitore.iter().any(|m| m.an && kennung.is_none_or(|k| m.kennung == k));
                if app.hdr_an == Some(an) {
                    continue;
                }
                app.hdr_an = Some(an);
                app.gross = Some(crate::hdr::icon(an));
                app.normal = None;
                geaendert = true;
            }
            if geaendert {
                dock.skaliert_fuer = 0.0;
                dock.wecken();
            }
        }
    });
}
