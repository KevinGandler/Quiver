// sprache.rs — Übersetzungen.
//
// Quiver wird auf Deutsch geschrieben: Jeder Text im Code ist der deutsche Text. `tr("Speichern")`
// schlägt ihn in der Tabelle der eingestellten Sprache nach (src/sprachen/<code>.toml) und gibt
// die Übersetzung zurück — fehlt sie, bleibt der deutsche Text. So kann nie etwas leer bleiben.
//
// Texte mit Platzhaltern: `trf("Bildschirm {nummer}", &[("nummer", &2)])` — in der Übersetzung
// steht der Platzhalter an der Stelle, wo er in der Sprache hingehört.
//
// Neue Sprache: Datei src/sprachen/<code>.toml anlegen (deutscher Text = Übersetzung) und unten
// in SPRACHEN eintragen. Der Test `alle_texte_uebersetzt` sagt, welche Texte noch fehlen.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

pub struct Sprache {
    /// Kürzel wie in der Config ("en", "fr" …)
    pub code: &'static str,
    /// Name in der Sprache selbst — so findet jeder seine Sprache in der Liste
    pub name: &'static str,
    /// Primäre Sprach-Kennung von Windows (LANGID & 0x3FF)
    windows: u16,
    datei: &'static str,
}

pub const SPRACHEN: &[Sprache] = &[
    Sprache { code: "de", name: "Deutsch", windows: 0x07, datei: "" },
    Sprache { code: "en", name: "English", windows: 0x09, datei: include_str!("sprachen/en.toml") },
    Sprache { code: "es", name: "Español", windows: 0x0A, datei: include_str!("sprachen/es.toml") },
    Sprache { code: "fr", name: "Français", windows: 0x0C, datei: include_str!("sprachen/fr.toml") },
    Sprache { code: "it", name: "Italiano", windows: 0x10, datei: include_str!("sprachen/it.toml") },
    Sprache { code: "pt", name: "Português", windows: 0x16, datei: include_str!("sprachen/pt.toml") },
    Sprache { code: "pl", name: "Polski", windows: 0x15, datei: include_str!("sprachen/pl.toml") },
    Sprache { code: "tr", name: "Türkçe", windows: 0x1F, datei: include_str!("sprachen/tr.toml") },
    Sprache { code: "ru", name: "Русский", windows: 0x19, datei: include_str!("sprachen/ru.toml") },
    Sprache { code: "zh", name: "简体中文", windows: 0x04, datei: include_str!("sprachen/zh.toml") },
    Sprache { code: "ja", name: "日本語", windows: 0x11, datei: include_str!("sprachen/ja.toml") },
];

/// Index der Sprache, wenn Windows eine Sprache hat, die Quiver nicht kennt
const ENGLISCH: usize = 1;

static AKTIV: AtomicUsize = AtomicUsize::new(usize::MAX); // MAX = noch nicht festgelegt
static TABELLEN: OnceLock<Vec<OnceLock<HashMap<&'static str, &'static str>>>> = OnceLock::new();

/// Sprache einstellen: Kürzel aus der Config, "" = wie Windows
pub fn setzen(code: &str) {
    let index = SPRACHEN.iter().position(|s| s.code == code).unwrap_or_else(windows_sprache);
    AKTIV.store(index, Ordering::Relaxed);
}

/// Die eingestellte Sprache (vor `setzen`: die von Windows)
pub fn aktiv() -> &'static Sprache {
    &SPRACHEN[index()]
}

fn index() -> usize {
    match AKTIV.load(Ordering::Relaxed) {
        usize::MAX => windows_sprache(),
        i => i,
    }
}

/// Welche Sprache Windows anzeigt — unbekannte Sprachen bekommen Englisch
pub fn windows_sprache() -> usize {
    #[cfg(windows)]
    let kennung = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF;
    #[cfg(not(windows))]
    let kennung = 0x09;
    SPRACHEN.iter().position(|s| s.windows == kennung).unwrap_or(ENGLISCH)
}

fn tabelle(index: usize) -> &'static HashMap<&'static str, &'static str> {
    let alle = TABELLEN.get_or_init(|| SPRACHEN.iter().map(|_| OnceLock::new()).collect());
    alle[index].get_or_init(|| lesen(SPRACHEN[index].datei))
}

/// Eine Sprachdatei einlesen. Die Texte leben so lange wie das Programm (einmal pro Sprache).
fn lesen(datei: &'static str) -> HashMap<&'static str, &'static str> {
    let roh: HashMap<String, String> = toml::from_str(datei).unwrap_or_default();
    roh.into_iter()
        .filter(|(_, wert)| !wert.is_empty())
        .map(|(k, w)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(w.into_boxed_str())))
        .collect()
}

/// Übersetzt einen (deutschen) Text in die eingestellte Sprache
pub fn tr(deutsch: &'static str) -> &'static str {
    match index() {
        0 => deutsch,
        i => tabelle(i).get(deutsch).copied().unwrap_or(deutsch),
    }
}

/// Markiert einen Text als übersetzbar, wo noch nicht übersetzt werden kann (in `const`).
/// Übersetzt wird er dort, wo er angezeigt wird: `tr(gruppe.titel)`.
pub const fn trk(deutsch: &'static str) -> &'static str {
    deutsch
}

/// Übersetzt einen Text mit Platzhaltern: `{name}` wird durch den Wert ersetzt
pub fn trf(deutsch: &'static str, werte: &[(&str, &dyn Display)]) -> String {
    let mut text = tr(deutsch).to_string();
    for (name, wert) in werte {
        text = text.replace(&format!("{{{name}}}"), &wert.to_string());
    }
    text
}

/// Text in einer bestimmten Sprache (für Tests)
#[cfg(test)]
fn in_sprache(index: usize, deutsch: &'static str) -> Option<&'static str> {
    tabelle(index).get(deutsch).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alle übersetzbaren Texte im Code: der Inhalt jedes tr("…") und trf("…")
    fn texte_im_code() -> Vec<String> {
        let mut texte = Vec::new();
        let ordner = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut stapel = vec![std::path::PathBuf::from(ordner)];
        while let Some(o) = stapel.pop() {
            for e in std::fs::read_dir(&o).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stapel.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("sprache.rs") {
                    let code = std::fs::read_to_string(&p).unwrap();
                    for start in ["tr(", "trf(", "trk("] {
                        let mut rest = code.as_str();
                        while let Some(i) = rest.find(start) {
                            // Nur echte Aufrufe (nicht z. B. "str(")
                            let davor = rest[..i].chars().last();
                            rest = &rest[i + start.len()..];
                            // cargo fmt bricht lange Aufrufe um: Leerraum vor dem Text überspringen
                            let ohne = rest.trim_start();
                            if davor.is_some_and(|c| c.is_alphanumeric() || c == '_') || !ohne.starts_with('"') {
                                continue;
                            }
                            let text = &ohne[1..];
                            // Ende = erstes " ohne \ davor
                            let mut ende = 0;
                            let b = text.as_bytes();
                            while b[ende] != b'"' || (ende > 0 && b[ende - 1] == b'\\') {
                                ende += 1;
                            }
                            texte.push(text[..ende].replace("\\\"", "\""));
                        }
                    }
                }
            }
        }
        texte.sort();
        texte.dedup();
        texte
    }

    #[test]
    fn alle_texte_uebersetzt() {
        let texte = texte_im_code();
        assert!(texte.len() > 100, "zu wenige Texte gefunden: {}", texte.len());
        let mut fehlt = Vec::new();
        for (i, s) in SPRACHEN.iter().enumerate().skip(1) {
            for text in &texte {
                // Rust-Escapes wie \u{201E} stehen im Code anders als in der Datei
                let schluessel = entschluesseln(text);
                match in_sprache(i, Box::leak(schluessel.clone().into_boxed_str())) {
                    None => fehlt.push(format!("{}: {schluessel}", s.code)),
                    Some(ueb) => {
                        // Platzhalter müssen in der Übersetzung genauso vorkommen
                        for teil in schluessel.split('{').skip(1) {
                            let name = teil.split('}').next().unwrap();
                            assert!(
                                ueb.contains(&format!("{{{name}}}")),
                                "{}: Platzhalter {{{name}}} fehlt in \"{ueb}\"",
                                s.code
                            );
                        }
                    }
                }
            }
        }
        assert!(fehlt.is_empty(), "{} Übersetzungen fehlen:\n{}", fehlt.len(), fehlt.join("\n"));
    }

    #[test]
    fn keine_alten_texte() {
        // Texte in den Dateien, die es im Code nicht (mehr) gibt
        let texte: Vec<String> = texte_im_code().iter().map(|t| entschluesseln(t)).collect();
        for (i, s) in SPRACHEN.iter().enumerate().skip(1) {
            let alt: Vec<_> = tabelle(i).keys().filter(|k| !texte.iter().any(|t| t == *k)).collect();
            assert!(alt.is_empty(), "{}: überflüssig: {alt:?}", s.code);
        }
    }

    #[test]
    fn platzhalter_einsetzen() {
        AKTIV.store(0, Ordering::Relaxed);
        assert_eq!(trf("Bildschirm {nummer}", &[("nummer", &2)]), "Bildschirm 2");
    }

    /// \u{201E} → „ usw.
    fn entschluesseln(text: &str) -> String {
        let mut aus = String::new();
        let mut rest = text;
        while let Some(i) = rest.find("\\u{") {
            aus.push_str(&rest[..i]);
            let ende = rest[i..].find('}').unwrap() + i;
            let zahl = u32::from_str_radix(&rest[i + 3..ende], 16).unwrap();
            aus.push(char::from_u32(zahl).unwrap());
            rest = &rest[ende + 1..];
        }
        aus.push_str(rest);
        aus.replace("\\n", "\n")
    }
}
