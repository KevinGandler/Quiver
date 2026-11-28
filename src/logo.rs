// logo.rs — das Quiver-Logo, in jeder Größe selbst gemalt.
//
// Ein Köcher (englisch "quiver") mit drei Pfeilen auf einer Kachel mit Farbverlauf.
// Der Köcher sieht dabei auch aus wie ein Dock, aus dem die Apps "herausragen".
//
// Wir malen es selbst (statt eine Bilddatei mitzuliefern), damit es in jeder Größe scharf ist:
// 16 px im Tray, 32–48 px in der Taskleiste, groß im Einstellungsfenster.
// Für weiche Kanten wird jeder Pixel 4 × 4 = 16-mal abgetastet ("Supersampling").

/// Logo als Pixel, `groesse` × `groesse`, Zeile für Zeile, je Pixel [R, G, B, A] (0–255,
/// NICHT vormultipliziert).
pub fn rgba(groesse: u32) -> Vec<[u8; 4]> {
    let n = groesse.max(1) as usize;
    let s = n as f32;
    // Linien nie dünner als ~1,2 Pixel, sonst verschwinden sie im Tray
    let schaft = (0.028 * s).max(0.6) / s;

    let mut bild = vec![[0u8; 4]; n * n];
    const PROBEN: usize = 4;
    for py in 0..n {
        for px in 0..n {
            // Farbe (vormultipliziert) über alle Abtastpunkte aufsummieren
            let mut summe = [0.0f32; 4];
            for sy in 0..PROBEN {
                for sx in 0..PROBEN {
                    let x = (px as f32 + (sx as f32 + 0.5) / PROBEN as f32) / s;
                    let y = (py as f32 + (sy as f32 + 0.5) / PROBEN as f32) / s;
                    if let Some(f) = farbe_an(x, y, schaft) {
                        summe[0] += f[0] * f[3];
                        summe[1] += f[1] * f[3];
                        summe[2] += f[2] * f[3];
                        summe[3] += f[3];
                    }
                }
            }
            let anzahl = (PROBEN * PROBEN) as f32;
            let a = summe[3] / anzahl;
            if a > 0.0 {
                let k = |v: f32| (v / summe[3]).round().clamp(0.0, 255.0) as u8;
                bild[py * n + px] = [k(summe[0]), k(summe[1]), k(summe[2]), (a * 255.0).round() as u8];
            }
        }
    }
    bild
}

/// Farbe an einer Stelle (x, y in 0..1). None = durchsichtig. Ergebnis: [r, g, b, deckkraft 0..1]
fn farbe_an(x: f32, y: f32, schaft: f32) -> Option<[f32; 4]> {
    // 1) Kachel: abgerundetes Quadrat mit Farbverlauf (Blau oben links → Violett unten rechts)
    if abgerundet(x - 0.5, y - 0.5, 0.5, 0.5, 0.235) > 0.0 {
        return None;
    }
    let t = ((x + y) / 2.0).clamp(0.0, 1.0);
    let mut farbe = mische([70.0, 125.0, 255.0], [170.0, 85.0, 245.0], t);
    let glanz = ((0.45 - y) / 0.45).clamp(0.0, 1.0) * 0.16; // leichter Glanz oben
    farbe = mische(farbe, [255.0, 255.0, 255.0], glanz);
    let weiss = [255.0f32, 255.0, 255.0];
    let weiss_f = Some([weiss[0], weiss[1], weiss[2], 1.0]);

    // Alles Weitere in "Köcher-Koordinaten": der Köcher steht schräg (oben nach rechts gekippt).
    // u = entlang des Köchers (nach oben positiv), v = quer dazu.
    let winkel = 28.0f32.to_radians();
    let (mx, my) = (0.45, 0.585); // Mitte des Köchers
    let groesser = 1.08; // alles etwas größer, damit das Motiv die Kachel gut füllt
    let (dx, dy) = ((x - mx) / groesser, (y - my) / groesser);
    let u = dx * winkel.sin() - dy * winkel.cos();
    let v = dx * winkel.cos() + dy * winkel.sin();

    // 2) Köcher: oben breiter, unten schmaler, abgerundet. Mit Rand an der Öffnung + Riemen.
    let (unten, oben) = (-0.37, 0.10);
    if u > unten - 0.01 && u < oben + 0.01 {
        let t = ((oben - u) / (oben - unten)).clamp(0.0, 1.0);
        let halb = 0.14 + (0.105 - 0.14) * t;
        let v_gedehnt = v * 0.14 / halb;
        if abgerundet(v_gedehnt, u - (oben + unten) / 2.0, 0.14, (oben - unten) / 2.0, 0.065) <= 0.0 {
            let rand = (u - (oben - 0.035)).abs() < 0.014;
            let riemen = (u - (unten + 0.13)).abs() < 0.012;
            let f = if rand || riemen { mische(weiss, farbe, 0.45) } else { weiss };
            return Some([f[0], f[1], f[2], 1.0]);
        }
    }

    // 3) Drei Pfeile ragen oben heraus, leicht aufgefächert: Schaft + dreieckige Spitze
    for (versatz, neigung, laenge) in [(-0.078f32, -12.0f32, 0.39f32), (0.0, 0.0, 0.46), (0.078, 12.0, 0.39)] {
        let (sn, cs) = (neigung.to_radians().sin(), neigung.to_radians().cos());
        let basis = (versatz, 0.0); // (v, u) — im Köcher
        let spitze = (versatz + sn * laenge, cs * laenge);
        let kopf_l = 0.12;
        let kopf_b = 0.125;
        let ende = (spitze.0 - sn * kopf_l * 0.6, spitze.1 - cs * kopf_l * 0.6);
        if strecke_abstand(v, u, basis, ende) <= schaft {
            return weiss_f;
        }
        let k = (spitze.0 - sn * kopf_l, spitze.1 - cs * kopf_l);
        let quer = (cs, -sn);
        let links = (k.0 + quer.0 * kopf_b / 2.0, k.1 + quer.1 * kopf_b / 2.0);
        let rechts = (k.0 - quer.0 * kopf_b / 2.0, k.1 - quer.1 * kopf_b / 2.0);
        if im_dreieck((v, u), spitze, links, rechts) {
            return weiss_f;
        }
    }

    Some([farbe[0], farbe[1], farbe[2], 1.0])
}

fn mische(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Abstand zum Rand eines abgerundeten Rechtecks (< 0 = innen)
fn abgerundet(x: f32, y: f32, halb_b: f32, halb_h: f32, radius: f32) -> f32 {
    let qx = x.abs() - (halb_b - radius);
    let qy = y.abs() - (halb_h - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

/// Abstand eines Punkts zu einer Strecke a–b
fn strecke_abstand(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let (px, py) = (x - a.0, y - a.1);
    let t = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    ((px - bx * t).powi(2) + (py - by * t).powi(2)).sqrt()
}

/// Liegt p im Dreieck a–b–c?
fn im_dreieck(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let seite = |u: (f32, f32), v: (f32, f32)| (v.0 - u.0) * (p.1 - u.1) - (v.1 - u.1) * (p.0 - u.0);
    let (d1, d2, d3) = (seite(a, b), seite(b, c), seite(c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}
