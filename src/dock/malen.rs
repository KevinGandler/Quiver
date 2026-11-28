// dock/malen.rs — Ein Bild vom Dock malen: Icons anordnen, Animationen, Hintergrund, Trennlinien, Puffer.

use super::*;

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

/// Hüpf-Höhe beim Starten einer App (zweimal hüpfen, immer flacher)
pub(super) fn huepf_hoehe(start: Instant, g: f32) -> Option<f32> {
    let t = start.elapsed().as_secs_f32();
    if t >= HUEPF_DAUER {
        return None;
    }
    let huepfer = (std::f32::consts::PI * t / (HUEPF_DAUER / 2.0)).sin().abs();
    Some(g * HUEPF_HOEHE * huepfer * (1.0 - t / HUEPF_DAUER).powf(1.3))
}

/// Das Herzstück: alle Federn einen Schritt weiter, Layout berechnen, malen.
/// `andere`: Flächen der anderen Docks (für Ziehen von Dock zu Dock).
pub(super) fn bild_malen(dock: &mut Dock, andere: &[(usize, Rechteck)], umfeld: &lage::Umfeld) {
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
        let maus_dran = maus_haelt_dock(dock, mu, mw);
        let beschaeftigt = dock.ablage.is_some()
            || dock.ziehen.is_some()
            || dock.verschieben.is_some()
            || dock.gedrueckt.is_some()
            || dock.apps.iter().any(|a| a.huepfen.is_some());
        if maus_dran || beschaeftigt || !dock.zeigen {
            dock.weg_ab = None;
            0.0
        } else {
            let seit = *dock.weg_ab.get_or_insert(jetzt);
            if seit.elapsed().as_secs_f32() >= WEG_NACH || dock.versteckt.wert > 0.5 {
                1.0
            } else {
                // Noch warten, dann wegfahren. Dafür NICHT dauernd neu malen — der ¼-Sekunden-
                // Timer (siehe unten) weckt das Dock wieder, wenn die Maus weiterhin weg ist.
                0.0
            }
        }
    };
    bewegt |= dock.versteckt.schritt(versteckt_ziel, dt, anim::POSITION, 0.002);
    // Weggefahren: um den Abstand zum Rand + die Dicke des Docks in den Rand hinein
    let weg = dock.versteckt.wert.clamp(0.0, 1.05) * (dock.lage_w.wert + bg_dicke + 6.0 * dock.skalierung);
    let kante = dock.lage_w.wert - weg; // Abstand zur Bildschirmkante
    let ueber_icon = dock.apps.iter().filter_map(|a| a.rect).any(|r| r.enthaelt(mu, mw));
    // Auch beim Umsortieren bleibt die Vergrößerung an — sonst schrumpfen alle Icons, sobald man
    // eins anfasst. (Ist es aus dem Dock gezogen, ist die Maus ja ohnehin nicht mehr drin.)
    let maus_drin =
        dock.zeigen && dock.ablage.is_none() && dock.verschieben.is_none() && (dock.bg.enthaelt(mu, mw) || ueber_icon);

    // ── Federn der Icons ───────────────────────────────────
    let zoom_max = dock.e.hover_zoom;
    let punkte_an = dock.e.laeuft_punkt;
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

        bewegt |= app.zoom.schritt(1.0 + (zoom_max - 1.0) * anteil, dt, anim::ZOOM, 0.001);
        bewegt |= app.da.schritt(da_ziel, dt, if da_ziel > 0.5 { anim::POP } else { anim::SANFT }, 0.002);
        bewegt |= app.druck.schritt(if gedrueckt { 0.84 } else { 1.0 }, dt, anim::DRUCK, 0.002);
        bewegt |= app.kachel.schritt(if hover == Some(k) || ablage_ziel { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);
        bewegt |= app.versatz.schritt(0.0, dt, anim::POSITION, 0.1);
        let punkt_ziel = if app.laeuft && punkte_an { 1.0 } else { 0.0 };
        bewegt |= app.punkt.schritt(punkt_ziel, dt, anim::POP, 0.005);
        if app.huepfen.is_some() {
            bewegt = true;
        }
    }

    // Fertig ausgeblendete Icons rauswerfen
    if dock.apps.iter().any(|a| a.wird_entfernt && a.da.wert < 0.01) {
        dock.apps.retain(|a| !(a.wird_entfernt && a.da.wert < 0.01));
        dock.neu_ordnen = true;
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
    bewegt |= dock.luecke.schritt(luecke_ziel, dt, anim::POSITION, 0.002);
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
    for (k, app) in dock.apps.iter_mut().enumerate() {
        if app.eintrag.ist_trenner() {
            // Trennlinie: so breit wie ihr Platz, so hoch wie ein Icon
            let b = laengen[k];
            app.rect = Some(Rechteck { x: mitten[k] + app.versatz.wert - b / 2.0, y: kante + innen, b, h: g });
            continue;
        }
        let groesse = g * app.zoom.wert * app.da.wert.max(0.0) * app.druck.wert;
        let hoch = app.huepfen.and_then(|s| huepf_hoehe(s, g));
        if hoch.is_none() {
            app.huepfen = None;
        }
        let basis = kante + innen + g * (1.0 - app.druck.wert) / 2.0;
        app.rect = Some(Rechteck {
            x: mitten[k] + app.versatz.wert - groesse / 2.0,
            y: basis + hoch.unwrap_or(0.0),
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
        bewegt |= v.rest.schritt(0.0, dt, anim::SANFT, 0.01);
    }
    dock.verpuffen.retain(|v| v.rest.wert > 0.01);

    // ── Namensschild (Tooltip) ─────────────────────────────
    let tipp_fuer = hover
        .filter(|_| dock.e.namen_zeigen && dock.gedrueckt.is_none() && dock.verschieben.is_none() && !ziehen_aktiv);
    match (tipp_fuer, dock.hover_seit) {
        (Some(k), Some((alt, _))) if alt == k => {}
        (Some(k), _) => dock.hover_seit = Some((k, jetzt)),
        (None, _) => dock.hover_seit = None,
    }
    let schon_sichtbar = dock.tipp.as_ref().is_some_and(|t| t.ist_sichtbar());
    let zeigen =
        dock.hover_seit.filter(|(_, seit)| schon_sichtbar || seit.elapsed().as_secs_f32() >= TIPP_VERZOEGERUNG);
    match zeigen.and_then(|(k, _)| dock.apps.get(k).and_then(|app| app.rect.map(|r| (app.eintrag.name.clone(), r)))) {
        Some((name, r)) => {
            let anker = achse.zu_bildschirm(r);
            let stil = Stil::von(&dock.e);
            dock.tipp.get_or_insert_with(Tipp::neu).zeige(&name, anker, dock.kante, dock.skalierung, &stil);
        }
        None => {
            if let Some(t) = dock.tipp.as_mut() {
                t.verstecke();
            }
            // Noch am Warten auf die Verzögerung? Dann weiter Bilder malen.
            if dock.hover_seit.is_some() {
                bewegt = true;
            }
        }
    }
    if let Some(t) = dock.tipp.as_mut() {
        bewegt |= t.schritt(dt, dock.skalierung, &umfeld.bereich);
    }

    // ── Ganzes Dock ein-/ausblenden ────────────────────────
    bewegt |= dock.sicht.schritt(if dock.zeigen { 1.0 } else { 0.0 }, dt, anim::SANFT, 0.01);

    // ── Malen ──────────────────────────────────────────────
    zeichnen(dock, &achse, g, kante, ausloeser);

    // Fertig ausgeblendet → Fenster verstecken, Speicher frei, schlafen
    if !dock.zeigen && dock.sicht.wert <= 0.0 {
        unsafe {
            ShowWindow(dock.fenster, SW_HIDE);
        }
        puffer_freigeben(dock);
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
        puffer_freigeben(dock);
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
pub(super) fn zeichnen(dock: &mut Dock, achse: &Achse, g: f32, kante: f32, ausloeser: Rechteck) {
    let s = dock.skalierung;
    let platz = g * (dock.e.hover_zoom - 1.0) + g * HUEPF_HOEHE + 12.0 * s;

    // Fensterfläche in Dock-Koordinaten → Bildschirm
    let mut flaeche = Rechteck { x: dock.bg.x - 4.0, y: kante - 2.0, b: dock.bg.b + 8.0, h: dock.bg.h + platz + 2.0 };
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
    let puffer = dock.puffer.as_ref().unwrap();
    let pixel = unsafe { std::slice::from_raw_parts_mut(puffer.pixel, (puffer.breite * puffer.hoehe) as usize) };
    let mut l = Leinwand { pixel, breite: puffer.breite, hoehe: puffer.hoehe };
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
        RAND_BREITE * s,
        farbe(dock.e.hintergrund),
        farbe(dock.e.rand),
    );

    // Leeres Dock: ein "+" als Hinweis, dass man hier etwas ablegen kann
    if dock.apps.is_empty() {
        let mitte = lokal(dock.bg).mitte();
        let (lang, dick) = (g * 0.36, (2.0 * s).max(2.0));
        let weiss = Farbe { r: 255, g: 255, b: 255, a: 110 };
        l.kachel(
            Rechteck { x: mitte.0 - lang / 2.0, y: mitte.1 - dick / 2.0, b: lang, h: dick },
            dick / 2.0,
            weiss,
            1.0,
        );
        l.kachel(
            Rechteck { x: mitte.0 - dick / 2.0, y: mitte.1 - lang / 2.0, b: dick, h: lang },
            dick / 2.0,
            weiss,
            1.0,
        );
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
            male_trenner(&mut l, &dock.e, lokal(trenner_linie(r, s)), app.da.wert.clamp(0.0, 1.0));
            continue;
        }
        if app.kachel.wert > 0.01 {
            let kachel = r.vergroessert(4.0 * s * app.zoom.wert);
            l.kachel(lokal(kachel), kachel.b * 0.24, farbe(dock.e.hover_farbe), app.kachel.wert);
        }
        male_app(&mut l, app, lokal(r), g, app.da.wert.clamp(0.0, 1.0));

        // Balken für laufende Apps: sitzt an der Icon-Kante und ragt halb ins Icon hinein.
        // Unten/oben: immer optisch UNTER dem Icon. Links/rechts: zur Bildschirmkante hin.
        if app.punkt.wert > 0.01 {
            let p = app.punkt.wert.max(0.0);
            let dicke = (r.b * 0.085).max(4.5 * s);
            let laenge = (r.b * 0.32 * p).max(dicke * p.min(1.0));
            let einzug = r.h * 0.07; // Icons haben meist etwas leeren Rand → ein Stück nach innen
            let mitte_w = if dock.kante == Kante::Oben { r.y + r.h - einzug } else { r.y + einzug };
            let balken = Rechteck { x: r.x + r.b / 2.0 - laenge / 2.0, y: mitte_w - dicke / 2.0, b: laenge, h: dicke };
            let deck = app.da.wert.clamp(0.0, 1.0);
            // feiner Kontrast-Rand, dann der Balken selbst
            let aussen = balken.vergroessert(1.2 * s);
            l.kachel(lokal(aussen), aussen.h.min(aussen.b) / 2.0, stil.kontrast, deck);
            l.kachel(lokal(balken), dicke / 2.0, stil.akzent, deck);
        }
    }

    // 3) Gezogenes Icon: folgt der Maus, leicht angehoben, verblasst wenn es rausgezogen wird
    if let Some(z) = dock.ziehen.as_ref().filter(|z| z.aktiv) {
        if let Some(app) = dock.apps.get(z.index) {
            // So groß wie sein Platz gerade (mit Vergrößerung), ein kleines bisschen größer = "angehoben"
            let groesse = g * app.zoom.wert.max(1.0) * 1.04;
            let r =
                Rechteck { x: z.u.wert - groesse / 2.0, y: kante + dock.innen_px() + g * 0.12, b: groesse, h: groesse };
            // über einem anderen Dock nur halb verblassen (es wird ja verschoben, nicht gelöscht)
            let verblassen = if z.ziel_dock.is_some() { 0.45 } else { 0.7 };
            if app.eintrag.ist_trenner() {
                let platz = Rechteck { x: z.u.wert - g * TRENNER_BREITE / 2.0, y: r.y, b: g * TRENNER_BREITE, h: g };
                male_trenner(&mut l, &dock.e, lokal(trenner_linie(platz, s)), 1.0 - verblassen * z.raus.wert);
            } else {
                male_app(&mut l, app, lokal(r), g, 1.0 - verblassen * z.raus.wert);
            }
        }
    }

    // 4) Verpuffende Icons: werden größer und verschwinden
    for v in &dock.verpuffen {
        let t = v.rest.wert;
        let r = v.rect.vergroessert(v.rect.b * 0.25 * (1.0 - t));
        if let Some(icon) = &v.icon {
            l.icon(icon, lokal(r), t * 0.8);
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
        UpdateLayeredWindow(dock.fenster, bildschirm, &position, &groesse, puffer.dc, &quelle, 0, &mischung, ULW_ALPHA);
        ReleaseDC(null_mut(), bildschirm);
    }
    dock.fenster_pos = (fenster_x, fenster_y);
}

/// Die eigentliche Linie innerhalb des Platzes einer Trennlinie (Dock-Koordinaten)
pub(super) fn trenner_linie(platz: Rechteck, s: f32) -> Rechteck {
    let dicke = (1.6 * s).max(1.5);
    let (mu, mw) = platz.mitte();
    Rechteck { x: mu - dicke / 2.0, y: mw - platz.h * 0.31, b: dicke, h: platz.h * 0.62 }
}

/// Trennlinie in der Randfarbe des Docks (etwas kräftiger, damit man sie sieht)
pub(super) fn male_trenner(l: &mut Leinwand, e: &Einstellungen, r: Rechteck, deckkraft: f32) {
    let f = farbe(e.rand);
    let f = Farbe { a: ((f.a as u16 * 2).clamp(80, 200)) as u8, ..f };
    l.kachel(r, r.b.min(r.h) / 2.0, f, deckkraft);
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
    puffer_freigeben(dock);
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: breite,
            biHeight: -hoehe, // negativ = Zeile 0 ist oben
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let bildschirm = GetDC(null_mut());
        let dc = CreateCompatibleDC(bildschirm);
        ReleaseDC(null_mut(), bildschirm);
        let mut zeiger: *mut c_void = null_mut();
        let bild = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut zeiger, null_mut(), 0);
        if bild.is_null() || zeiger.is_null() {
            DeleteDC(dc);
            return false;
        }
        let altes = SelectObject(dc, bild);
        dock.puffer = Some(Puffer { dc, bild, altes, pixel: zeiger as *mut u32, breite, hoehe });
    }
    true
}

pub(super) fn puffer_freigeben(dock: &mut Dock) {
    if let Some(p) = dock.puffer.take() {
        unsafe {
            SelectObject(p.dc, p.altes);
            DeleteObject(p.bild);
            DeleteDC(p.dc);
        }
    }
}

// ═══════════════════════════════════════════════════════════════
//  Maus, Klicks, Drag & Drop
// ═══════════════════════════════════════════════════════════════
