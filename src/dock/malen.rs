// dock/malen.rs — Ein Bild vom Dock malen: Icons anordnen, Animationen, Hintergrund, Trennlinien, Puffer.

use super::*;
use crate::sprache::tr;

/// Grund-Layout ohne Zoom: Mitte jedes Eintrags entlang des Docks.
/// (Trennlinien sind schmaler als Icons.)
pub(super) fn grund_mitten(dock: &Dock, mitte_u: f32) -> Vec<f32> {
    let (g, a) = (dock.groesse.wert, dock.abstand_px());
    let breiten: Vec<f32> =
        dock.apps.iter().map(|app| if app.eintrag.ist_trenner() { g * TRENNER_BREITE } else { g }).collect();
    let laenge = breiten.iter().sum::<f32>() + breiten.len().saturating_sub(1) as f32 * a;
    let mut u = mitte_u - laenge / 2.0;
    breiten
        .into_iter()
        .map(|b| {
            let mitte = u + b / 2.0;
            u += b + a;
            mitte
        })
        .collect()
}

/// Beim Umsortieren: An welche Stelle gehört das gezogene Icon (Nummer `gezogen`), wenn die
/// Maus bei `u` ist? Für jede mögliche Stelle wird ausgerechnet, wo der Platz dann wäre — der
/// nächste gewinnt. Das hängt NICHT davon ab, wo das Icon gerade steht → kein Hin- und
/// Herspringen (z. B. neben schmaleren Trennlinien).
pub(super) fn ziel_platz(dock: &Dock, u: f32, mitte_u: f32, gezogen: usize) -> usize {
    let (g, a) = (dock.groesse.wert, dock.abstand_px());
    let breite = |app: &DockApp| if app.eintrag.ist_trenner() { g * TRENNER_BREITE } else { g };
    let Some(selbst) = dock.apps.get(gezogen) else { return gezogen };
    let w_selbst = breite(selbst);
    let andere: Vec<f32> =
        dock.apps.iter().enumerate().filter(|(k, _)| *k != gezogen).map(|(_, x)| breite(x)).collect();
    let laenge = andere.iter().sum::<f32>() + w_selbst + andere.len() as f32 * a;
    let mut davor = mitte_u - laenge / 2.0; // Anfang des Platzes, wenn das Icon an Stelle i steht
    let mut beste = (0, f32::MAX);
    for i in 0..=andere.len() {
        let abstand = (u - (davor + w_selbst / 2.0)).abs();
        if abstand < beste.1 {
            beste = (i, abstand);
        }
        if let Some(w) = andere.get(i) {
            davor += w + a;
        }
    }
    beste.0
}

/// Wie viele Einträge liegen VOR der Stelle `u`? (= wohin etwas Neues eingefügt wird)
pub(super) fn einfuege_stelle(dock: &Dock, u: f32, mitte_u: f32) -> usize {
    grund_mitten(dock, mitte_u).iter().filter(|m| **m < u).count()
}

/// Das Herzstück: alle Federn einen Schritt weiter, Layout berechnen, malen.
/// `andere`: Flächen der anderen Docks (für Ziehen von Dock zu Dock).
/// `an`: die eingestellten Animationen (gelten für alle Docks, siehe effekte.rs).
pub(super) fn bild_malen(dock: &mut Dock, andere: &[(usize, Rechteck)], umfeld: &lage::Umfeld, an: &Animationen) {
    let jetzt = Instant::now();
    let dt = (jetzt - dock.letztes_bild).as_secs_f32().clamp(0.001, 1.0 / 30.0);
    dock.letztes_bild = jetzt;
    let mut bewegt = false;

    // Anderer Bildschirm / andere Windows-Skalierung? → Icons in der neuen Größe holen
    if (umfeld.s - dock.skalierung).abs() > 0.01 {
        dock.skalierung = umfeld.s;
        dock.skaliert_fuer = 0.0;
        dock.tipp = None;
    }

    // ── Grundmaße (alles in Dock-Koordinaten u/w) ─────────
    // Icon-Größe: wie eingestellt — oder kleiner, falls sonst nicht alles auf den Bildschirm passt
    let anzahl = dock.apps.iter().filter(|a| !a.wird_entfernt).count();
    let ziel_g = lage::icon_px(dock.kante, &dock.e, anzahl, umfeld);
    let groesse_bewegt = dock.groesse.schritt(ziel_g, dt, anim::POSITION, 0.05);
    bewegt |= groesse_bewegt;
    // Neu verkleinern erst, wenn die Größe zur Ruhe gekommen ist (nicht bei jedem Regler-Schritt).
    // Ganz ohne Icons (neues Dock, neue App) aber sofort.
    let fehlen = dock.apps.iter().any(|a| a.normal.is_none() && a.gross.is_some());
    let regler_ruht = dock.geaendert_um.elapsed().as_secs_f32() > 0.15;
    if (ziel_g - dock.skaliert_fuer).abs() > 0.5 && ((!groesse_bewegt && regler_ruht) || fehlen) {
        icons_skalieren(dock, ziel_g);
    } else if (ziel_g - dock.skaliert_fuer).abs() > 0.5 {
        bewegt = true; // gleich nochmal schauen
    }
    let g = dock.groesse.wert;
    let (a, innen) = (dock.abstand_px(), dock.innen_px());
    let achse = Achse { kante: dock.kante, bereich: umfeld.bereich };
    let bg_dicke = 2.0 * innen + g;

    // Wo soll das Dock sitzen? (Position entlang der Kante + Abstand zum Rand)
    let (ziel_mitte, ziel_abstand) = lage::mitte_und_abstand(dock.kante, dock.position, &dock.e, anzahl, umfeld);
    // Sitzen Musik-Player oder Lautstärke zwischen Dock und Rand, rückt das Dock um deren Dicke nach innen
    let ziel_abstand = ziel_abstand + super::karten_platz(dock.id);
    if !dock.lage_bereit {
        dock.lage_u = Feder::neu(ziel_mitte);
        dock.lage_w = Feder::neu(ziel_abstand);
        dock.lage_bereit = true;
    }
    // Beim Ziehen mit der Maus straff folgen, sonst weich hingleiten
    let art = if dock.verschieben.is_some() { anim::DRUCK } else { anim::POSITION };
    bewegt |= dock.lage_u.schritt(ziel_mitte, dt, art, 0.05);
    bewegt |= dock.lage_w.schritt(ziel_abstand, dt, art, 0.05);
    // "Voll"-Wackeln: kurz hin und her
    let wackeln = dock.wackeln.map(|start| start.elapsed().as_secs_f32()).filter(|t| *t < 0.45);
    if wackeln.is_none() {
        dock.wackeln = None;
    }
    let wackel_u = wackeln.map_or(0.0, |t| (t * 45.0).sin() * 7.0 * dock.skalierung * (1.0 - t / 0.45));
    bewegt |= wackeln.is_some();
    let mitte_u = dock.lage_u.wert + wackel_u;

    // ── Maus ───────────────────────────────────────────────
    let (sx, sy) = maus_jetzt();
    let (mu, mw) = achse.zu_dock(sx, sy);
    let ziehen_aktiv = dock.ziehen.as_ref().is_some_and(|z| z.aktiv);

    // ── Automatisch ausblenden ─────────────────────────────
    // Das Dock fährt in den Bildschirmrand, wenn die Maus eine Weile nicht dran ist.
    // Zurück kommt es über einen unsichtbaren, 3 px dünnen Streifen direkt am Rand.
    let ausloeser = ausloeser_streifen(dock);
    let versteckt_ziel = if !dock.auto_ausblenden {
        dock.weg_ab = None;
        0.0
    } else {
        let mut maus_dran = maus_haelt_dock(dock, mu, mw)
            || crate::player::maus_drauf(dock.id)
            || crate::lautstaerke::maus_drauf(dock.id);
        // Einblende-Verzögerung: Maus muss eine Weile am Rand bleiben, bis das Dock herauskommt
        if maus_dran && dock.versteckt.wert > 0.5 {
            let seit = *dock.am_rand_seit.get_or_insert(jetzt);
            if seit.elapsed().as_millis() < dock.e.einblenden_ms as u128 {
                maus_dran = false;
                bewegt = true; // gleich nochmal nachsehen
            }
        } else {
            dock.am_rand_seit = None;
        }
        let beschaeftigt = dock.nummern.is_some()
            || dock.ablage.is_some()
            || dock.ziehen.is_some()
            || dock.verschieben.is_some()
            || dock.gedrueckt.is_some()
            || dock.apps.iter().any(|a| a.huepfen.is_some());
        if maus_dran || beschaeftigt || !dock.zeigen {
            dock.weg_ab = None;
            0.0
        } else {
            let seit = *dock.weg_ab.get_or_insert(jetzt);
            if seit.elapsed().as_millis() >= dock.e.ausblenden_ms as u128 || dock.versteckt.wert > 0.5 {
                1.0
            } else {
                // Noch warten, dann wegfahren. Dafür NICHT dauernd neu malen — der ¼-Sekunden-
                // Timer (siehe unten) weckt das Dock wieder, wenn die Maus weiterhin weg ist.
                0.0
            }
        }
    };
    bewegt |= dock.versteckt.schritt(versteckt_ziel, dt, effekte::ausblenden_feder(an), 0.002);
    // Dock erscheint mit "Hereingleiten": kommt aus dem Rand
    bewegt |= dock.einfahren.schritt(0.0, dt, effekte::einblenden_feder(&an.einblenden, true), 0.002);
    // Weggefahren: um den Abstand zum Rand + die Dicke des Docks in den Rand hinein
    let draussen = (dock.versteckt.wert.clamp(0.0, 1.05) + dock.einfahren.wert.clamp(0.0, 1.05)).min(1.05);
    let weg = draussen * (dock.lage_w.wert + bg_dicke + 6.0 * dock.skalierung);
    let kante = dock.lage_w.wert - weg; // Abstand zur Bildschirmkante
    let ueber_icon = dock.apps.iter().filter_map(|a| a.rect).any(|r| r.enthaelt(mu, mw));
    // Auch beim Umsortieren bleibt die Vergrößerung an — sonst schrumpfen alle Icons, sobald man
    // eins anfasst. (Ist es aus dem Dock gezogen, ist die Maus ja ohnehin nicht mehr drin.)
    let maus_drin =
        dock.zeigen && dock.ablage.is_none() && dock.verschieben.is_none() && (dock.bg.enthaelt(mu, mw) || ueber_icon);

    // Fertig ausgeblendete Icons rauswerfen — VOR dem Layout, damit alle Nummern (Maus über
    // Icon Nr. k, Namensschild) zur aktuellen Liste passen
    if dock.apps.iter().any(|a| a.wird_entfernt && a.da.wert < 0.01) {
        dock.apps.retain(|a| !(a.wird_entfernt && a.da.wert < 0.01));
        dock.neu_ordnen = true;
        dock.hover_seit = None;
    }

    // ── Federn der Icons ───────────────────────────────────
    let zoom_max = dock.e.hover_zoom;
    let punkte_an = dock.e.laeuft_punkt;
    let hz = effekte::hover(&an.hover);
    let hover_art = effekte::hover_feder(&an.hover);
    let schritt = g + a;
    let grund = grund_mitten(dock, mitte_u);
    let mut hover = None;
    for k in 0..dock.apps.len() {
        let trenner = dock.apps[k].eintrag.ist_trenner();
        let entfernung = (mu - grund[k]).abs() / schritt.max(1.0);
        if maus_drin && !trenner && (mu - grund[k]).abs() <= (g + a) / 2.0 {
            hover = Some(k);
        }
        // Welle: Nachbarn wachsen mit, je näher an der Maus desto mehr (Trennlinien nicht)
        let anteil = if !maus_drin || trenner {
            0.0
        } else if dock.e.welle {
            (-(entfernung * entfernung)).exp()
        } else if entfernung <= 0.5 {
            1.0
        } else {
            0.0
        };

        // Beim Drüberziehen einer Datei: die App, die sie öffnen würde, hervorheben
        let ablage_ziel = dock.ablage.as_ref().is_some_and(|a| a.oeffnen == Some(k));
        let anteil = if ablage_ziel { 0.55 } else { anteil };
        let gedrueckt = dock.gedrueckt == Some(k) && !ziehen_aktiv;
        let rausgezogen = dock.ziehen.as_ref().is_some_and(|z| z.aktiv && z.index == k && z.raus.wert > 0.5);
        let app = &mut dock.apps[k];
        let da_ziel = if app.wird_entfernt || rausgezogen { 0.0 } else { 1.0 };

        bewegt |= app.zoom.schritt(1.0 + (zoom_max - 1.0) * anteil * hz.zoom, dt, hover_art, 0.001);
        bewegt |= app.hoch.schritt(anteil * hz.hoch * g, dt, hover_art, 0.05);
        let glanz_ziel = if hover == Some(k) { hz.glanz } else { 0.0 };
        bewegt |= app.glanz.schritt(glanz_ziel, dt, hover_art, 0.005);
        // Rausgezogen = Platzhalter schließt sich (immer wie bisher, das Icon hängt ja an der Maus)
        let da_art = if rausgezogen { anim::SANFT } else { effekte::da_feder(an, da_ziel > 0.5) };
        bewegt |= app.da.schritt(da_ziel, dt, da_art, 0.002);
        let druck_ziel = if gedrueckt { effekte::klick_ziel(&an.klick) } else { 1.0 };
        bewegt |= app.druck.schritt(druck_ziel, dt, effekte::klick_feder(&an.klick), 0.002);
        bewegt |= app.kachel.schritt(if hover == Some(k) || ablage_ziel { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
        bewegt |= app.versatz.schritt(0.0, dt, effekte::sortieren_feder(an), 0.1);
        let punkt_ziel = if app.laeuft && punkte_an { 1.0 } else { 0.0 };
        bewegt |= app.punkt.schritt(punkt_ziel, dt, effekte::laufend_feder(&an.laufend), 0.005);
        if app.huepfen.is_some() || app.stups.is_some() {
            bewegt = true;
        }
    }
    // "Hüpfer" beim Drüberfahren: einmal, sobald die Maus auf ein neues Icon kommt
    if hover != dock.hover_zuletzt {
        if let Some(app) = hover.filter(|_| hz.huepfer).and_then(|k| dock.apps.get_mut(k)) {
            app.stups = Some(jetzt);
            bewegt = true;
        }
        dock.hover_zuletzt = hover;
    }

    // ── Layout: jedes Icon so lang wie sein Zoom, alles mittig ──
    let laengen: Vec<f32> = dock
        .apps
        .iter()
        .map(|app| {
            let grundbreite = if app.eintrag.ist_trenner() { g * TRENNER_BREITE } else { g * app.zoom.wert };
            grundbreite * app.da.wert.clamp(0.0, 1.2)
        })
        .collect();
    let luecken: Vec<f32> = dock.apps.iter().map(|app| a * app.da.wert.clamp(0.0, 1.0)).collect();
    // Lücke für etwas, das gerade von außen drübergezogen wird
    if let Some(stelle) = dock.ablage.as_ref().and_then(|a| a.stelle) {
        dock.luecke_stelle = stelle.min(dock.apps.len());
    }
    let luecke_ziel = if dock.ablage.as_ref().is_some_and(|a| a.stelle.is_some()) { 1.0 } else { 0.0 };
    bewegt |= dock.luecke.schritt(luecke_ziel, dt, effekte::sortieren_feder(an), 0.002);
    let extra = (g + a) * dock.luecke.wert.max(0.0);

    let gesamt: f32 = laengen.iter().sum::<f32>() + luecken.iter().skip(1).sum::<f32>() + extra;
    let mut u = mitte_u - gesamt / 2.0;
    let mut mitten = Vec::with_capacity(dock.apps.len());
    for k in 0..dock.apps.len() {
        if k == dock.luecke_stelle {
            u += extra;
        }
        if k > 0 {
            u += luecken[k];
        }
        mitten.push(u + laengen[k] / 2.0);
        u += laengen[k];
    }

    // Nach dem Umsortieren: Icons gleiten von ihrer alten Position zur neuen
    if dock.neu_ordnen {
        dock.neu_ordnen = false;
        for (k, app) in dock.apps.iter_mut().enumerate() {
            if let Some(r) = app.rect {
                app.versatz.wert = (r.x + r.b / 2.0) - mitten[k];
                bewegt = true;
            }
        }
    }

    // Icon-Rechtecke: an der Kante bündig, wachsen nach innen
    let dimmen = dock.e.minimiert_dimmen;
    for (k, app) in dock.apps.iter_mut().enumerate() {
        if app.eintrag.ist_trenner() {
            // Trennlinie: so breit wie ihr Platz, so hoch wie ein Icon
            let b = laengen[k];
            app.rect = Some(Rechteck { x: mitten[k] + app.versatz.wert - b / 2.0, y: kante + innen, b, h: g });
            continue;
        }
        // Alle Animationen zusammen: Kommen/Gehen, Klicken, Starten (siehe effekte.rs)
        let start = app.huepfen.and_then(|s| effekte::starten(&an.starten, s.elapsed().as_secs_f32()));
        if start.is_none() {
            // Aufmerksamkeit: noch einmal hüpfen
            app.huepfen = (app.nochmal > 0).then(Instant::now);
            app.nochmal = app.nochmal.saturating_sub(1);
        }
        let huepfer = app.stups.and_then(|s| effekte::hover_huepfer(&an.hover, s.elapsed().as_secs_f32()));
        if huepfer.is_none() {
            app.stups = None;
        }
        let mut v = effekte::erscheinen(an, app.da.wert, app.wird_entfernt && !app.eintrag.ist_trenner())
            .mit(effekte::klick(&an.klick, app.druck.wert))
            .mit(start.unwrap_or_default());
        if dimmen && app.minimiert {
            v.deck *= 0.5; // alle Fenster minimiert → blasser
        }
        app.aussehen = v;
        let groesse = g * app.zoom.wert * v.skala;
        app.rect = Some(Rechteck {
            x: mitten[k] + app.versatz.wert - groesse / 2.0 + v.du * g,
            y: kante + innen + v.dw * g + app.hoch.wert + huepfer.unwrap_or(0.0) * g,
            b: groesse,
            h: groesse,
        });
    }

    // Hintergrund umschließt alle Icons (wächst also mit der Welle mit)
    let (anfang, ende) = dock
        .apps
        .iter()
        .zip(&laengen)
        .zip(&mitten)
        .map(|((app, l), m)| (m + app.versatz.wert - l / 2.0, m + app.versatz.wert + l / 2.0))
        .fold((f32::MAX, f32::MIN), |(x, y), (p, q)| (x.min(p), y.max(q)));
    let (anfang, ende) = if dock.luecke_stelle >= dock.apps.len() && extra > 0.0 && anfang <= ende {
        (anfang, ende + extra)
    } else if dock.luecke_stelle == 0 && extra > 0.0 && anfang <= ende {
        (anfang - extra, ende)
    } else {
        (anfang, ende)
    };
    dock.bg = if dock.apps.is_empty() || anfang > ende {
        Rechteck { x: mitte_u - (g / 2.0 + innen), y: kante, b: g + 2.0 * innen, h: bg_dicke }
    } else {
        Rechteck { x: anfang - innen, y: kante, b: ende - anfang + 2.0 * innen, h: bg_dicke }
    };
    dock.bg_schirm = achse.zu_bildschirm(dock.bg);

    // ── Gezogenes Icon ─────────────────────────────────────
    let rausziehen = RAUSZIEH_ABSTAND * dock.skalierung;
    if let Some(z) = dock.ziehen.as_mut().filter(|z| z.aktiv) {
        // Läuft schon das Windows-Ziehen, bleibt das Icon "draußen", bis losgelassen wird
        let draussen = z.windows || !dock.bg.vergroessert(rausziehen).enthaelt(mu, mw);
        // Über einem anderen Dock?
        z.ziel_dock = andere.iter().find(|(_, r)| r.vergroessert(20.0).enthaelt(sx, sy)).map(|(i, _)| *i);
        // Im Dock halten. (Ist das Dock gerade schmaler als ein Icon, kann "links" größer als
        // "rechts" sein — dann einfach die Mitte nehmen, statt abzustürzen.)
        let links = dock.bg.x + innen + g / 2.0;
        let rechts = dock.bg.x + dock.bg.b - innen - g / 2.0;
        let ziel_u = if links < rechts { mu.clamp(links, rechts) } else { (links + rechts) / 2.0 };
        bewegt |= z.u.schritt(ziel_u, dt, anim::DRUCK, 0.1);
        bewegt |= z.raus.schritt(if draussen { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
    }

    // ── Verpuffende Icons ──────────────────────────────────
    for v in dock.verpuffen.iter_mut() {
        bewegt |= v.rest.schritt(0.0, dt, effekte::verpuffen_feder(an), 0.01);
    }
    dock.verpuffen.retain(|v| v.rest.wert > 0.01);

    // ── Namensschild (Tooltip) und Fenster-Vorschau ────────
    let ruhig_auf = hover.filter(|_| {
        (dock.e.namen_zeigen || dock.e.fenster_vorschau || dock.vorschau_sofort)
            && dock.gedrueckt.is_none()
            && dock.verschieben.is_none()
            && !ziehen_aktiv
    });
    match (ruhig_auf, dock.hover_seit) {
        (Some(k), Some((alt, _))) if alt == k => {}
        (Some(k), _) => dock.hover_seit = Some((k, jetzt)),
        (None, _) => dock.hover_seit = None,
    }
    let gewartet = dock.hover_seit.map_or(0.0, |(_, seit)| seit.elapsed().as_secs_f32());
    if dock.vorschau_pause.is_some() && dock.vorschau_pause != dock.hover_seit.map(|(k, _)| k) {
        dock.vorschau_pause = None; // Maus war weg → Vorschau darf wieder
    }

    // Fenster-Vorschau: nach kurzem Verweilen auf einer laufenden App (geht von selbst wieder zu)
    let vorschau_app = dock
        .hover_seit
        .filter(|(k, _)| {
            dock.vorschau_sofort
                || (dock.e.fenster_vorschau
                    && gewartet >= dock.e.vorschau_ms as f32 / 1000.0
                    && dock.vorschau_pause != Some(*k))
        })
        .and_then(|(k, _)| dock.apps.get(k))
        .filter(|app| app.fenster > 0)
        .and_then(|app| app.rect.map(|r| (app, achse.zu_bildschirm(r))));
    if let Some((app, anker)) = vorschau_app {
        if !crate::fensterbild::zeigt_fuer(&app.eintrag.pfad, anker) {
            let quellen = laufend::fenster_von(&app.ziel);
            crate::fensterbild::zeigen(&app.eintrag.pfad, &quellen, anker, dock.kante, dock.skalierung);
        }
    }
    // Vorschau steht noch aus? Dann rechtzeitig wecken — bei stillstehender Maus tut das sonst niemand
    if let Some((k, _)) = dock.hover_seit {
        let rest = dock.e.vorschau_ms as f32 / 1000.0 - gewartet;
        let steht_an = dock.e.fenster_vorschau
            && dock.vorschau_pause != Some(k)
            && dock.apps.get(k).is_some_and(|a| a.fenster > 0);
        if steht_an && rest > 0.0 {
            unsafe {
                SetTimer(dock.fenster, TIMER_VORSCHAU, (rest * 1000.0).ceil() as u32, None);
            }
        }
    }
    if dock.gedrueckt.is_some() || ziehen_aktiv {
        crate::fensterbild::schliessen(); // Klick oder Ziehen auf dem Icon → Vorschau stört nur
    }
    let vorschau_offen = crate::fensterbild::offen();

    let schon_sichtbar = dock.tipp.as_ref().is_some_and(|t| t.ist_sichtbar());
    let zeigen = dock
        .hover_seit
        .filter(|_| dock.e.namen_zeigen && !vorschau_offen && (schon_sichtbar || gewartet >= TIPP_VERZOEGERUNG));
    // HDR-Schalter: im Namensschild steht dazu, ob HDR gerade an oder aus ist
    let name_von = |app: &DockApp| match app.hdr_an {
        Some(an) => format!("{} · {}", app.eintrag.name, if an { tr("an") } else { tr("aus") }),
        None if app.geloescht => format!("{} · {}", app.eintrag.name, tr("nicht gefunden")),
        None => app.eintrag.name.clone(),
    };
    match zeigen.and_then(|(k, _)| dock.apps.get(k).and_then(|app| app.rect.map(|r| (name_von(app), r)))) {
        Some((name, r)) => {
            let anker = achse.zu_bildschirm(r);
            let stil = Stil::von(&dock.e);
            dock.tipp.get_or_insert_with(Tipp::neu).zeige(&name, anker, dock.kante, dock.skalierung, &stil);
        }
        None => {
            if let Some(t) = dock.tipp.as_mut() {
                t.verstecke();
            }
            // Noch am Warten auf eine Verzögerung? Dann weiter Bilder malen (danach nicht mehr).
            if dock.hover_seit.is_some()
                && gewartet < (dock.e.vorschau_ms as f32 / 1000.0).max(TIPP_VERZOEGERUNG) + 0.05
            {
                bewegt = true;
            }
        }
    }
    if let Some(t) = dock.tipp.as_mut() {
        bewegt |= t.schritt(dt, dock.skalierung, &umfeld.bereich, &an.namensschild);
    }

    // ── Ganzes Dock ein-/ausblenden ────────────────────────
    let sicht_art = effekte::einblenden_feder(&an.einblenden, false);
    bewegt |= dock.sicht.schritt(if dock.zeigen { 1.0 } else { 0.0 }, dt, sicht_art, 0.01);

    // ── Malen ──────────────────────────────────────────────
    zeichnen(dock, &achse, g, kante, ausloeser, an);

    // Musik-Player oder Lautstärke hängen an diesem Dock? Dann ihnen sagen, wo das Dock gerade ist
    if crate::player::gehoert(dock.id) || crate::lautstaerke::gehoert(dock.id) {
        let lage = crate::player::Lage {
            dock: dock.id,
            fenster: dock.fenster,
            rect: dock.bg_schirm,
            kante: dock.kante,
            s: dock.skalierung,
            deck: if dock.zeigen { dock.sicht.wert * (1.0 - draussen.min(1.0)) } else { 0.0 },
            oben: !dock.nur_desktop,
            bereich: achse.bereich,
            e: dock.e.clone(),
        };
        // Reihenfolge wichtig: Der Player richtet sich nach der Lautstärke
        crate::lautstaerke::dock_lage(lage.clone());
        crate::player::dock_lage(lage);
    }

    // Fertig ausgeblendet → Fenster verstecken, Speicher frei, schlafen
    if !dock.zeigen && dock.sicht.wert <= 0.0 {
        unsafe {
            ShowWindow(dock.fenster, SW_HIDE);
        }
        dock.puffer = None;
        dock.tipp = None;
        dock.laeuft = false;
        return;
    }

    // Weiterlaufen, solange sich was bewegt, gezogen wird — oder die Maus über einem
    // vergrößerten Icon steht, das über den Rand ragt (dort meldet Windows keine Bewegungen).
    dock.laeuft = bewegt || ziehen_aktiv || dock.verschieben.is_some() || (maus_drin && !dock.maus_verfolgt);

    // Alles steht still → Mal-Puffer freigeben. Windows hat das fertige Bild schon,
    // das Dock bleibt also sichtbar. Beim nächsten Bewegen wird ein neuer Puffer angelegt.
    if !dock.laeuft {
        dock.puffer = None;
    }

    // Automatisch ausblenden: Solange das Dock draußen ist, alle ¼ Sekunde kurz nachsehen, ob
    // die Maus noch da ist. (Windows meldet nicht jedes Weggehen — z. B. nach einem Menü.)
    // Ist es weggefahren, braucht es das nicht: Dann weckt der Rand-Streifen das Dock.
    unsafe {
        if !dock.laeuft && dock.auto_ausblenden && dock.zeigen && versteckt_ziel < 0.5 {
            SetTimer(dock.fenster, TIMER_AUSBLENDEN, 250, None);
        } else if dock.auto_ausblenden {
            KillTimer(dock.fenster, TIMER_AUSBLENDEN);
        }
    }
}

/// Automatisch ausblenden: der unsichtbare Streifen direkt am Rand (Dock-Koordinaten)
pub(super) fn ausloeser_streifen(dock: &Dock) -> Rechteck {
    Rechteck { x: dock.bg.x, y: -1.0, b: dock.bg.b, h: AUSLOESER * dock.skalierung + 1.0 }
}

/// Automatisch ausblenden: Ist die Maus (u, w) am Rand-Streifen oder am Dock — samt Platz für
/// vergrößerte Icons? Dann bleibt es draußen.
pub(super) fn maus_haelt_dock(dock: &Dock, u: f32, w: f32) -> bool {
    let g = dock.groesse.wert;
    let zoom_platz = g * (dock.e.hover_zoom - 1.0).max(0.0) + 8.0 * dock.skalierung;
    let halte = dock.bg.vergroessert(4.0 * dock.skalierung);
    let halte = Rechteck { h: halte.h + zoom_platz, ..halte };
    ausloeser_streifen(dock).enthaelt(u, w) || (dock.versteckt.wert < 0.9 && halte.enthaelt(u, w))
}

/// Malt alles ins Fenster. Das Fenster ist etwas größer als das Dock, damit vergrößerte
/// und hüpfende Icons nach innen hin Platz haben (der Rest ist durchsichtig).
pub(super) fn zeichnen(dock: &mut Dock, achse: &Achse, g: f32, kante: f32, ausloeser: Rechteck, an: &Animationen) {
    let s = dock.skalierung;
    let platz = g * (dock.e.hover_zoom - 1.0) + 12.0 * s;

    // Fensterfläche in Dock-Koordinaten: das Dock + Platz für die Vergrößerung — und groß genug
    // für alles, was gerade hüpft, fällt, leuchtet oder verpufft (je nach Animation verschieden)
    let (mut von_u, mut bis_u) = (dock.bg.x - 4.0, dock.bg.x + dock.bg.b + 4.0);
    let mut bis_w = dock.bg.y + dock.bg.h + platz + 2.0;
    let mut dazu = |r: Rechteck| {
        let r = r.vergroessert((r.b * 0.22).max(6.0 * s)); // Rand für Leuchten & Hover-Kachel
        von_u = von_u.min(r.x);
        bis_u = bis_u.max(r.x + r.b);
        bis_w = bis_w.max(r.y + r.h);
    };
    dock.apps.iter().filter_map(|a| a.rect).for_each(&mut dazu);
    dock.verpuffen.iter().for_each(|v| dazu(v.rect.vergroessert(v.rect.b * 0.6)));
    let mut flaeche = Rechteck { x: von_u, y: kante - 2.0, b: bis_u - von_u, h: bis_w - (kante - 2.0) };
    if dock.auto_ausblenden {
        // Fenster reicht immer bis an den Rand (für den Auslöse-Streifen) — aber nie darüber
        // hinaus: Was in den Rand gefahren ist, wird einfach abgeschnitten.
        let ende = (flaeche.y + flaeche.h).max(ausloeser.y + ausloeser.h);
        flaeche.y = 0.0;
        flaeche.h = ende;
    }
    let schirm = achse.zu_bildschirm(flaeche);
    let fenster_x = schirm.x.floor() as i32;
    let fenster_y = schirm.y.floor() as i32;
    let breite = ((schirm.x + schirm.b).ceil() as i32 - fenster_x).max(1);
    let hoehe = ((schirm.y + schirm.h).ceil() as i32 - fenster_y).max(1);

    if !puffer_bereit(dock, breite, hoehe) {
        return;
    }
    let innen = dock.innen_px(); // vorher, solange `dock` noch nicht teilweise ausgeliehen ist
    let puffer = dock.puffer.as_mut().unwrap();
    let (pb, ph) = (puffer.breite, puffer.hoehe);
    let mut l = Leinwand { pixel: puffer.pixel_mut(), breite: pb, hoehe: ph };
    l.leeren_bis(breite, hoehe); // nur den Teil leeren, den wir gleich benutzen

    // Dock-Koordinaten → Fenster-Pixel
    let (ox, oy) = (fenster_x as f32, fenster_y as f32);
    let lokal = |r: Rechteck| {
        let r = achse.zu_bildschirm(r);
        Rechteck { x: r.x - ox, y: r.y - oy, ..r }
    };

    // 0) Automatisch ausblenden: fast unsichtbarer Streifen am Rand. Ganz durchsichtige Pixel
    //    "sieht" Windows nicht — die Maus würde durchfallen. Deckkraft 2 von 255 reicht.
    if dock.auto_ausblenden {
        let streifen = Rechteck { y: 0.0, h: AUSLOESER * s, ..ausloeser };
        l.kachel(lokal(streifen), 0.0, Farbe { r: 0, g: 0, b: 0, a: 2 }, 1.0);
    }

    // 1) Hintergrund
    l.abgerundet(
        lokal(dock.bg),
        dock.e.ecken_radius * s,
        dock.e.rand_breite.max(0.0) * s,
        farbe(dock.e.hintergrund),
        farbe(dock.e.rand),
    );

    // Leeres Dock: ein "+" als Hinweis, dass man hier etwas ablegen kann
    if dock.apps.is_empty() {
        male_leer_plus(&mut l, lokal(dock.bg).mitte(), g, s);
    }

    // 2) Hover-Kacheln + Icons
    let stil = Stil::von(&dock.e);
    let gezogen = dock.ziehen.as_ref().filter(|z| z.aktiv).map(|z| z.index);
    for (k, app) in dock.apps.iter().enumerate() {
        let Some(r) = app.rect else { continue };
        if gezogen == Some(k) {
            continue; // kommt zum Schluss obendrauf
        }
        if app.eintrag.ist_trenner() {
            male_trenner(&mut l, &lokal, r, an.trennlinie, s, &dock.e, app.da.wert.clamp(0.0, 1.0));
            continue;
        }
        let mut v = app.aussehen;
        if !nummer_passt(dock.nummern.as_deref(), app) {
            v.deck *= 0.35; // andere Nummer getippt → blasser
        }
        let glanz = app.glanz.wert + v.glanz;
        if glanz > 0.01 {
            male_glanz(&mut l, lokal(r), stil.akzent, glanz * v.deck);
        }
        let kachel_deck = (app.kachel.wert + v.hell).min(1.0);
        if kachel_deck > 0.01 {
            let kachel = r.vergroessert(4.0 * s * app.zoom.wert);
            l.kachel(lokal(kachel), kachel.b * 0.24, farbe(dock.e.hover_farbe), kachel_deck * v.deck);
            if v.hell > 1.0 {
                // Klick "Aufhellen": noch eine helle Schicht drüber
                let weiss = Farbe { r: 255, g: 255, b: 255, a: 40 };
                l.kachel(lokal(kachel), kachel.b * 0.24, weiss, (v.hell - 1.0).min(1.0));
            }
        }
        male_app(&mut l, app, lokal(r), g, v.deck);

        // Anzeige für laufende Apps
        if app.punkt.wert > 0.01 {
            let deck = v.deck.min(app.da.wert.clamp(0.0, 1.0));
            let fenster = if dock.e.fenster_zahl { app.fenster } else { 1 };
            male_laeuft(&mut l, &lokal, r, dock.kante, an.punkt, &an.laufend, app.punkt.wert, deck, s, &stil, fenster);
        }
    }

    // 3) Gezogenes Icon: folgt der Maus, leicht angehoben, verblasst wenn es rausgezogen wird
    if let Some(z) = dock.ziehen.as_ref().filter(|z| z.aktiv) {
        if let Some(app) = dock.apps.get(z.index) {
            // So groß wie sein Platz gerade (mit Vergrößerung), ein kleines bisschen größer = "angehoben"
            let groesse = g * app.zoom.wert.max(1.0) * 1.04;
            let r = Rechteck { x: z.u.wert - groesse / 2.0, y: kante + innen + g * 0.12, b: groesse, h: groesse };
            // über einem anderen Dock nur halb verblassen (es wird ja verschoben, nicht gelöscht)
            let verblassen = if z.ziel_dock.is_some() { 0.45 } else { 0.7 };
            if app.eintrag.ist_trenner() {
                let platz = Rechteck { x: z.u.wert - g * TRENNER_BREITE / 2.0, y: r.y, b: g * TRENNER_BREITE, h: g };
                male_trenner(&mut l, &lokal, platz, an.trennlinie, s, &dock.e, 1.0 - verblassen * z.raus.wert);
            } else {
                male_app(&mut l, app, lokal(r), g, 1.0 - verblassen * z.raus.wert);
            }
        }
    }

    // 4) Ins Leere gezogene Icons verschwinden (wie: Einstellung "Icon entfernen")
    for v in &dock.verpuffen {
        let f = effekte::verpuffen(an, v.rest.wert.clamp(0.0, 1.0));
        let r = v.rect.vergroessert(v.rect.b * (f.skala - 1.0) / 2.0);
        let r = Rechteck { y: r.y + f.dw * v.rect.b, ..r };
        if let Some(icon) = &v.icon {
            l.icon(icon, lokal(r), f.deck);
        }
    }

    // 5) "App per Nummer starten" ist offen: Nummern über die Icons
    if let Some(eingabe) = dock.nummern.as_deref() {
        for app in &dock.apps {
            let (Some(r), Some((n, text))) = (app.rect, &app.nummer) else { continue };
            let deck = app.da.wert.clamp(0.0, 1.0) * if nummer_passt(Some(eingabe), app) { 1.0 } else { 0.35 };
            let gewaehlt = eingabe.parse() == Ok(*n);
            male_nummer(&mut l, lokal(r), text, &stil, gewaehlt, deck, s);
        }
    }

    // An Windows übergeben (nur der benötigte Ausschnitt des Puffers)
    unsafe {
        let bildschirm = GetDC(null_mut());
        let position = POINT { x: fenster_x, y: fenster_y };
        let groesse = SIZE { cx: breite, cy: hoehe };
        let quelle = POINT { x: 0, y: 0 };
        let mischung = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (dock.sicht.wert.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            dock.fenster,
            bildschirm,
            &position,
            &groesse,
            puffer.dc(),
            &quelle,
            0,
            &mischung,
            ULW_ALPHA,
        );
        ReleaseDC(null_mut(), bildschirm);
    }
    dock.fenster_pos = (fenster_x, fenster_y);
}

/// Kann die App mit der bisher getippten Zahl noch gemeint sein? (Fenster zu → immer ja)
fn nummer_passt(eingabe: Option<&str>, app: &DockApp) -> bool {
    match (eingabe, &app.nummer) {
        (Some(e), Some((n, _))) => n.to_string().starts_with(e.trim_start_matches('0')),
        _ => true,
    }
}

/// Schild mit der Nummer, mittig auf der oberen Kante des Icons `r` (Fenster-Pixel).
/// Es sitzt halb auf dem Icon: Bei Docks links/rechts wäre dazwischen sonst kein Platz.
fn male_nummer(l: &mut Leinwand, r: Rechteck, text: &TextMaske, stil: &Stil, gewaehlt: bool, deck: f32, s: f32) {
    let h = text.hoehe as f32 + 2.0 * s;
    let b = (text.breite as f32 + 10.0 * s).max(h);
    let schild = Rechteck { x: (r.x + (r.b - b) / 2.0).round(), y: (r.y - h * 0.45).round().max(0.0), b, h };
    let (grund, schrift) = if gewaehlt { (stil.akzent, stil.schild) } else { (stil.schild, stil.schrift) };
    let blass = |f: Farbe| Farbe { a: (f.a as f32 * deck) as u8, ..f };
    l.abgerundet(schild, h / 2.0, 1.2 * s, blass(Farbe { a: 255, ..grund }), blass(stil.akzent));
    let (x, y) = (schild.x + (b - text.breite as f32) / 2.0, schild.y + (h - text.hoehe as f32) / 2.0);
    let schrift = [schrift.r as u32, schrift.g as u32, schrift.b as u32];
    text.malen(l.pixel, l.breite, l.hoehe, x.round() as i32, y.round() as i32, schrift, deck);
}

/// Leeres Dock: ein "+" in der Mitte (`mitte` schon in Fenster-Pixeln)
pub(crate) fn male_leer_plus(l: &mut Leinwand, mitte: (f32, f32), g: f32, s: f32) {
    let (lang, dick) = (g * 0.36, (2.0 * s).max(2.0));
    let weiss = Farbe { r: 255, g: 255, b: 255, a: 110 };
    l.kachel(Rechteck { x: mitte.0 - lang / 2.0, y: mitte.1 - dick / 2.0, b: lang, h: dick }, dick / 2.0, weiss, 1.0);
    l.kachel(Rechteck { x: mitte.0 - dick / 2.0, y: mitte.1 - lang / 2.0, b: dick, h: lang }, dick / 2.0, weiss, 1.0);
}

/// Eine "Pille" (ganz rund an den Enden) — Rechteck in Dock-Koordinaten, Rundung passend zur
/// Pixelgröße (die Vorschau rechnet in Punkten und malt in Pixeln)
fn pille(l: &mut Leinwand, lokal: &dyn Fn(Rechteck) -> Rechteck, r: Rechteck, farbe: Farbe, deck: f32) {
    let p = lokal(r);
    l.kachel(p, p.b.min(p.h) / 2.0, farbe, deck);
}

/// Runder Punkt mit Mitte (u, w) und Durchmesser `d` (Dock-Koordinaten)
fn kreis(u: f32, w: f32, d: f32) -> Rechteck {
    Rechteck { x: u - d / 2.0, y: w - d / 2.0, b: d, h: d }
}

/// Anzeige für laufende Apps in einer der 6 Formen (effekte::PUNKTE), in der Akzentfarbe des
/// Docks mit feinem Kontrast-Rand. Unten/oben: optisch UNTER dem Icon, links/rechts: zur
/// Bildschirmkante hin. `r`: Icon (Dock-Koordinaten), `lokal`: → Pixel, `p`: Feder 0..1.
#[allow(clippy::too_many_arguments)]
pub(crate) fn male_laeuft(
    l: &mut Leinwand,
    lokal: &dyn Fn(Rechteck) -> Rechteck,
    r: Rechteck,
    kante: Kante,
    form: u8,
    e: &effekte::Effekt,
    p: f32,
    deck: f32,
    s: f32,
    stil: &Stil,
    fenster: u8,
) {
    let (f, d2, versatz) = effekte::laufend(e, p);
    let deck = deck * d2;
    if f <= 0.001 || deck <= 0.001 {
        return;
    }
    // Wo sitzt die Anzeige? Icons haben meist etwas leeren Rand → ein Stück ins Icon hinein
    let oben = kante == Kante::Oben;
    let richtung = if oben { 1.0 } else { -1.0 }; // weg vom Icon
    let einzug = r.h * 0.07;
    let mitte_w = if oben { r.y + r.h - einzug } else { r.y + einzug } + richtung * versatz * r.h;
    let mu = r.x + r.b / 2.0;
    let mit_rand = |l: &mut Leinwand, form: Rechteck| {
        pille(l, lokal, form.vergroessert(1.2 * s), stil.kontrast, deck);
        pille(l, lokal, form, stil.akzent, deck);
    };
    // Mehrere Fenster: Balken/Strich teilen sich in n Stücke (gleiche Gesamtlänge), Punkte reihen sich
    let n = fenster.clamp(1, 3) as f32;
    let reihe = |l: &mut Leinwand, laenge: f32, dicke: f32| {
        let luecke = dicke * 1.2;
        let stueck = ((laenge - luecke * (n - 1.0)) / n).max(dicke);
        let start = mu - (stueck * n + luecke * (n - 1.0)) / 2.0;
        for k in 0..n as usize {
            let x = start + k as f32 * (stueck + luecke);
            mit_rand(l, Rechteck { x, y: mitte_w - dicke / 2.0, b: stueck, h: dicke });
        }
    };
    match form {
        1 => {
            // Punkt
            let d = (r.b * 0.13).max(6.0 * s) * f.min(1.3);
            for k in 0..n as usize {
                mit_rand(l, kreis(mu + (k as f32 - (n - 1.0) / 2.0) * d * 1.7, mitte_w, d));
            }
        }
        2 => {
            // Langer, dünner Strich
            let dicke = (r.b * 0.05).max(3.0 * s);
            let laenge = (r.b * 0.62 * f).max(dicke * f.min(1.0));
            reihe(l, laenge, dicke);
        }
        3 => {
            // Leuchten: weicher Schein am Fuß des Icons
            for i in 0..4 {
                let k = i as f32;
                let b = r.b * (0.45 + 0.12 * k) * f.min(1.3);
                let h = (r.b * 0.06 + 2.0 * s) * (1.0 + 0.7 * k);
                let farbe = Farbe { a: (150.0 / (1.0 + k * 1.4)) as u8, ..stil.akzent };
                pille(l, lokal, Rechteck { x: mu - b / 2.0, y: mitte_w - h / 2.0, b, h }, farbe, deck);
            }
        }
        4 => {
            // Rahmen ums Icon
            let p = lokal(r.vergroessert(1.5 * s));
            let farbe = Farbe { a: 220, ..stil.akzent };
            let durchsichtig = Farbe { a: 0, ..farbe };
            let rand = (p.b.min(p.h) * 0.035).max(1.5);
            let farbe = Farbe { a: (farbe.a as f32 * deck * f.min(1.0)) as u8, ..farbe };
            l.abgerundet(p, p.b.min(p.h) * 0.24, rand, durchsichtig, farbe);
        }
        5 => {
            // Punkt oben in der Ecke (wie ein Abzeichen) — bei mehreren Fenstern größer, mit Zahl
            let mehrere = fenster > 1;
            let d = (r.b * 0.16).max(6.0 * s) * f.min(1.3) * if mehrere { 1.9 } else { 1.0 };
            let w = if oben { r.y + d * 0.55 } else { r.y + r.h - d * 0.55 };
            let punkt = kreis(r.x + r.b - d * 0.55, w, d);
            mit_rand(l, punkt);
            if mehrere {
                ziffer(l, lokal(punkt), fenster.min(3), stil.kontrast, deck);
            }
        }
        _ => {
            // Balken (so war es schon immer)
            let dicke = (r.b * 0.085).max(4.5 * s);
            // Bei mehreren Fenstern etwas länger, damit die Stücke nicht zu Punkten schrumpfen
            let laenge = (r.b * (0.32 + 0.1 * (n - 1.0)) * f).max(dicke * f.min(1.0));
            reihe(l, laenge, dicke);
        }
    }
}

/// Leuchten hinter einem Icon (`r` schon in Pixeln) — mehrere weiche Schichten in der Akzentfarbe
pub(crate) fn male_glanz(l: &mut Leinwand, r: Rechteck, farbe: Farbe, staerke: f32) {
    let staerke = staerke.clamp(0.0, 1.5);
    for i in (1..=4).rev() {
        let k = i as f32;
        let rr = r.vergroessert(r.b * 0.045 * k);
        let a = (70.0 * staerke / k).min(255.0) as u8;
        l.kachel(rr, rr.b * 0.3, Farbe { a, ..farbe }, 1.0);
    }
}

/// Trennlinie in einer der 6 Formen (effekte::TRENNLINIEN), in der Randfarbe des Docks (etwas
/// kräftiger, damit man sie sieht). `platz`: ihr Platz im Dock (Dock-Koordinaten).
pub(crate) fn male_trenner(
    l: &mut Leinwand,
    lokal: &dyn Fn(Rechteck) -> Rechteck,
    platz: Rechteck,
    form: u8,
    s: f32,
    e: &Einstellungen,
    deck: f32,
) {
    let f = farbe(e.rand);
    let f = Farbe { a: ((f.a as u16 * 2).clamp(80, 200)) as u8, ..f };
    let d = (1.6 * s).max(1.5);
    let (mu, mw) = platz.mitte();
    let lang = platz.h * 0.62;
    let linie = |u: f32, von: f32, bis: f32| Rechteck { x: u - d / 2.0, y: von, b: d, h: bis - von };
    match form {
        1 => {
            // Gestrichelt: 4 kurze Stücke
            let stueck = lang / 4.0;
            for i in 0..4 {
                let von = mw - lang / 2.0 + i as f32 * stueck + stueck * 0.2;
                pille(l, lokal, linie(mu, von, von + stueck * 0.6), f, deck);
            }
        }
        2 => pille(l, lokal, kreis(mu, mw, d * 3.4), f, deck),
        3 => {
            for k in [-0.32, 0.0, 0.32] {
                pille(l, lokal, kreis(mu, mw + k * lang, d * 2.6), f, deck);
            }
        }
        4 => {
            for k in [-1.3, 1.3] {
                pille(l, lokal, linie(mu + k * d, mw - lang / 2.0, mw + lang / 2.0), f, deck);
            }
        }
        5 => {} // unsichtbar: nur die Lücke
        _ => pille(l, lokal, linie(mu, mw - lang / 2.0, mw + lang / 2.0), f, deck),
    }
}

/// Malt eine App: das passende Icon (normal oder groß), sonst einen Platzhalter.
pub(super) fn male_app(l: &mut Leinwand, app: &DockApp, r: Rechteck, g: f32, deckkraft: f32) {
    let icon = if r.b <= g * 1.04 { app.normal.as_ref() } else { app.gross.as_ref().or(app.normal.as_ref()) };
    match icon {
        Some(icon) => l.icon(icon, r, deckkraft),
        None => l.kachel(r, r.b * 0.22, PLATZHALTER_FARBE, deckkraft),
    }
}

/// Sorgt dafür, dass ein Mal-Puffer existiert, der mindestens so groß ist wie nötig.
/// Er wird großzügig angelegt, damit das Dock beim Wachsen nicht ständig einen neuen braucht.
pub(super) fn puffer_bereit(dock: &mut Dock, breite: i32, hoehe: i32) -> bool {
    if let Some(p) = &dock.puffer {
        if p.breite >= breite && p.hoehe >= hoehe {
            return true;
        }
    }
    // etwas Reserve, damit kleine Größenänderungen (Welle) keinen neuen Puffer brauchen
    let breite = (breite + 96) / 32 * 32;
    let hoehe = (hoehe + 16) / 16 * 16;
    dock.puffer = None; // erst den alten freigeben
    dock.puffer = Bild::neu(breite, hoehe);
    dock.puffer.is_some()
}

// ═══════════════════════════════════════════════════════════════
//  Maus, Klicks, Drag & Drop
// ═══════════════════════════════════════════════════════════════

/// Eine "2" oder "3" aus Strichen (wie eine Digitalanzeige), mittig in `p` (Pixel). Bewusst ohne
/// Schrift: kostet fast nichts pro Bild und steht bei Docks links/rechts nicht auf der Seite.
fn ziffer(l: &mut Leinwand, p: Rechteck, zahl: u8, farbe: Farbe, deck: f32) {
    let (cx, cy) = p.mitte();
    let h = p.h * 0.5;
    let b = h * 0.62;
    let t = (h * 0.17).max(1.2);
    let (x0, x1, y0, y1) = (cx - b / 2.0, cx + b / 2.0, cy - h / 2.0, cy + h / 2.0);
    let waag = |y: f32| Rechteck { x: x0 - t / 2.0, y: y - t / 2.0, b: b + t, h: t };
    let senk = |x: f32, von: f32, bis: f32| Rechteck { x: x - t / 2.0, y: von, b: t, h: bis - von };
    let unten = if zahl == 2 { senk(x0, cy, y1) } else { senk(x1, cy, y1) };
    for strich in [waag(y0), waag(cy), waag(y1), senk(x1, y0, cy), unten] {
        l.kachel(strich, t / 2.0, farbe, deck);
    }
}
