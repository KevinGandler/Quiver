// sicherung.rs — Sicherungen, die wirklich alles enthalten.
//
// In der config.toml stehen nur die Pfade der Apps. Auf einem neuen PC (oder nach dem Aufräumen
// des Desktops) fehlen dann eigene Icons und Verknüpfungen. Darum hängt eine Sicherung beides mit
// an: als [[beilage]] ans Ende derselben Datei. Ältere Quiver-Versionen überlesen das einfach.
//
// Dazu die "früheren Stände": Bei jedem Start legt Quiver einen Stand in
// %APPDATA%\Quiver\sicherungen ab, falls sich seit dem letzten etwas geändert hat.

use crate::config::{self, Config};
use crate::{dock, icons};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// So viele frühere Stände bleiben liegen
pub const STAENDE_MAX: usize = 10;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Art {
    Verknuepfung,
    Icon,
}

#[derive(Serialize, Deserialize)]
struct Beilage {
    art: Art,
    /// Pfad der Verknüpfung bzw. des Icons, wie er in der Config steht
    pfad: String,
    /// Inhalt der Datei als Hex-Zahlen
    daten: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Beilagen {
    #[serde(default, rename = "beilage")]
    liste: Vec<Beilage>,
}

fn hex(daten: &[u8]) -> String {
    use std::fmt::Write;
    daten.iter().fold(String::with_capacity(daten.len() * 2), |mut t, b| {
        let _ = write!(t, "{b:02x}");
        t
    })
}

fn aus_hex(text: &str) -> Option<Vec<u8>> {
    let ziffern: Option<Vec<u8>> = text.chars().map(|z| z.to_digit(16).map(|d| d as u8)).collect();
    let ziffern = ziffern.filter(|z| z.len() % 2 == 0)?;
    Some(ziffern.chunks_exact(2).map(|z| z[0] << 4 | z[1]).collect())
}

/// Die Config samt eigenen Icons und Verknüpfungen
pub fn als_text(config: &Config) -> Option<String> {
    let mut beilagen = Beilagen::default();
    let mut dazu = |art: Art, pfad: &str, daten: Option<Vec<u8>>| {
        if let Some(daten) = daten.filter(|_| !beilagen.liste.iter().any(|b| b.art == art && b.pfad == pfad)) {
            beilagen.liste.push(Beilage { art, pfad: pfad.into(), daten: hex(&daten) });
        }
    };
    for app in config.docks.iter().flat_map(|d| &d.apps) {
        if dock::kopie_von(&app.pfad).is_some() {
            dazu(Art::Verknuepfung, &app.pfad, fs::read(dock::original_oder_kopie(&app.pfad)).ok());
        }
        if let Some(icon) = &app.icon {
            dazu(Art::Icon, icon, icons::als_datei(app));
        }
    }
    Some(config::als_text(config)? + "\n" + &toml::to_string(&beilagen).ok()?)
}

/// Sicherung einlesen und fehlende Icons/Verknüpfungen wieder hinlegen. None = keine Quiver-Sicherung.
pub fn aus_text(text: &str) -> Option<Config> {
    let mut config = config::aus_text(text)?;
    let beilagen: Beilagen = toml::from_str(text).unwrap_or_default();
    for b in beilagen.liste {
        // Das Original ist noch da → nichts zu tun
        if Path::new(&b.pfad).exists() {
            continue;
        }
        let Some(daten) = aus_hex(&b.daten) else { continue };
        match b.art {
            Art::Verknuepfung => {
                if let Some(kopie) = dock::kopie_von(&b.pfad) {
                    ablegen(&kopie, &daten);
                }
            }
            Art::Icon => {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                daten.hash(&mut h);
                let ziel =
                    config::config_pfad().with_file_name("eigene-icons").join(format!("{:016x}.icon", h.finish()));
                if ablegen(&ziel, &daten) {
                    let neu = ziel.to_string_lossy().into_owned();
                    for app in config.docks.iter_mut().flat_map(|d| &mut d.apps) {
                        if app.icon.as_ref() == Some(&b.pfad) {
                            app.icon = Some(neu.clone());
                        }
                    }
                }
            }
        }
    }
    Some(config)
}

fn ablegen(ziel: &Path, daten: &[u8]) -> bool {
    if let Some(ordner) = ziel.parent() {
        let _ = fs::create_dir_all(ordner);
    }
    fs::write(ziel, daten).is_ok()
}

// ── Frühere Stände ──────────────────────────────────────────

fn staende_ordner() -> PathBuf {
    config::config_pfad().with_file_name("sicherungen")
}

/// Alle früheren Stände, der neueste zuerst: (Datei, Sekunden seit 1970)
pub fn staende() -> Vec<(PathBuf, u64)> {
    let mut liste: Vec<(PathBuf, u64)> = fs::read_dir(staende_ordner())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .filter_map(|p| Some((p.clone(), p.file_stem()?.to_str()?.parse().ok()?)))
        .collect();
    liste.sort_by_key(|(_, zeit)| std::cmp::Reverse(*zeit));
    liste
}

/// Sekunden seit 1970
pub fn jetzt() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Den jetzigen Stand merken — aber nur, wenn er sich vom letzten unterscheidet
pub fn stand_merken(config: &Config) {
    // Läuft Quiver mit Ersatz-Docks (Config kaputt), ist das kein Stand, den man wiederhaben will
    if config::nur_lesen() {
        return;
    }
    let Some(text) = als_text(config) else { return };
    let alte = staende();
    if alte.first().and_then(|(p, _)| fs::read_to_string(p).ok()).is_some_and(|t| t == text) {
        return;
    }
    // Zwei Stände in derselben Sekunde (Wiederherstellen gleich nach dem Start) nicht überschreiben
    let zeit = alte.first().map_or(jetzt(), |(_, letzte)| jetzt().max(letzte + 1));
    if ablegen(&staende_ordner().join(format!("{zeit}.toml")), text.as_bytes()) {
        for (alt, _) in alte.iter().skip(STAENDE_MAX - 1) {
            let _ = fs::remove_file(alt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Neuer PC": Verknüpfung und eigenes Icon gibt es dort nicht — nach dem Einlesen sind sie wieder da
    #[test]
    fn sicherung_bringt_icons_und_verknuepfungen_mit() {
        let _sperre = config::APPDATA_SPERRE.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("quiver_sicherung_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        unsafe { std::env::set_var("APPDATA", tmp.join("alt")) };
        let link = tmp.join("Spiel.url");
        let bild = tmp.join("bild.icon");
        fs::write(&link, b"URL=steam://rungameid/1").unwrap();
        fs::write(&bild, icons::kodieren(&icons::Icon { breite: 2, hoehe: 1, pixel: vec![7, 0xFF00FF00] })).unwrap();
        let mut config = config::aus_text("[[dock]]\nid = 1\nname = \"A\"\n").unwrap();
        let app = |name: &str| config::AppEintrag {
            name: name.into(),
            pfad: link.to_string_lossy().into(),
            icon: Some(bild.to_string_lossy().into()),
        };
        config.docks[0].apps = vec![app("Eins")];
        let text = als_text(&config).unwrap();

        // Alles weg, anderer PC
        unsafe { std::env::set_var("APPDATA", tmp.join("neu")) };
        fs::remove_file(&link).unwrap();
        fs::remove_file(&bild).unwrap();
        let neu = aus_text(&text).unwrap();
        let app = &neu.docks[0].apps[0];
        let kopie = dock::original_oder_kopie(&app.pfad);
        assert_eq!(fs::read(kopie).unwrap(), b"URL=steam://rungameid/1");
        let icon = icons::lade_bild(app.icon.as_ref().unwrap()).unwrap();
        assert!(icon.breite > 0 && app.icon.as_ref().unwrap().contains("eigene-icons"));
        // Und nochmal sichern geht auch
        assert!(als_text(&neu).unwrap().matches("[[beilage]]").count() == 2);
        // Alte Sicherungen (ohne Beilagen) gehen weiter, Unsinn nicht
        assert!(aus_text("[[dock]]\nid = 1\nname = \"A\"\n").is_some());
        assert!(aus_text("hallo").is_none());

        // Stände: gleicher Inhalt nur einmal, höchstens STAENDE_MAX
        config.docks[0].apps.clear();
        stand_merken(&config);
        stand_merken(&config);
        assert_eq!(staende().len(), 1);
        for i in 0..STAENDE_MAX + 3 {
            config.docks[0].name = format!("Dock {i}");
            stand_merken(&config);
        }
        let liste = staende();
        assert_eq!(liste.len(), STAENDE_MAX);
        assert!(fs::read_to_string(&liste[0].0).unwrap().contains("Dock 12"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn hex_hin_und_zurueck() {
        assert_eq!(aus_hex(&hex(&[0, 9, 171, 255])), Some(vec![0, 9, 171, 255]));
        assert_eq!(aus_hex("abc"), None);
        assert_eq!(aus_hex("zz"), None);
    }
}
