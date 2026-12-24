// neuigkeiten.rs — "Was ist neu": die Texte (neuigkeiten.toml) und welche davon schon gesehen wurden.

use crate::{config, sprache, update};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub struct Version {
    pub nummer: String,
    pub punkte: Vec<Punkt>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Art {
    Neu,
    Besser,
    Behoben,
}

#[derive(Deserialize)]
pub struct Punkt {
    pub art: Art,
    de: String,
    en: String,
}

impl Punkt {
    /// Deutsch oder (für alle anderen Sprachen) Englisch
    pub fn text(&self) -> &str {
        if sprache::aktiv().code == "de" {
            &self.de
        } else {
            &self.en
        }
    }
}

#[derive(Deserialize)]
struct Datei {
    version: Vec<Version>,
}

/// Alle Versionen, die neueste zuerst
pub fn alle() -> &'static [Version] {
    static ALLE: OnceLock<Vec<Version>> = OnceLock::new();
    ALLE.get_or_init(|| {
        toml::from_str::<Datei>(include_str!("neuigkeiten.toml")).map(|d| d.version).unwrap_or_default()
    })
}

fn gesehen_datei() -> std::path::PathBuf {
    config::config_pfad().with_file_name("gesehen.txt")
}

/// Was du noch nicht gesehen hast
pub fn ungesehen() -> &'static [Version] {
    let gesehen = std::fs::read_to_string(gesehen_datei()).unwrap_or_default();
    // Noch nie etwas gezeigt (Update von 0.21.1 oder älter): nur das Neueste, nicht die ganze Geschichte
    let bis = match gesehen.trim() {
        "" => 1,
        g => alle().iter().take_while(|v| update::ist_neuer(&v.nummer, g)).count(),
    };
    &alle()[..bis.min(alle().len())]
}

pub fn gesehen_merken() {
    if let Some(v) = alle().first() {
        let _ = std::fs::write(gesehen_datei(), &v.nummer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texte_passen_zur_version() {
        let alle = alle();
        assert!(!alle.is_empty(), "neuigkeiten.toml lässt sich nicht lesen");
        let version = env!("CARGO_PKG_VERSION");
        assert!(!update::ist_neuer(version, &alle[0].nummer), "Für {version} fehlt ein Eintrag in neuigkeiten.toml");
        assert!(alle.windows(2).all(|v| update::ist_neuer(&v[0].nummer, &v[1].nummer)), "neueste zuerst");
        assert!(alle.iter().flat_map(|v| &v.punkte).all(|p| !p.de.is_empty() && !p.en.is_empty()));
    }
}
