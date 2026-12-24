// einstellungen/suche.rs — Suche über alle Einstellungen.
//
// Ist ein Suchbegriff eingegeben, zeigt das Fenster eine Trefferliste: Alle Seiten werden ganz
// normal "gemalt", aber die Gruppen (bausteine.rs) lassen nur passende Zeilen durch. So findet
// die Suche automatisch jede Einstellung, auch neue — ohne eigene Liste, die man pflegen müsste.

use std::cell::{Cell, RefCell};

/// Wohin ein Klick auf einen Treffer springt
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sprung {
    Dock(usize, u8), // Dock-Nummer, Reiter
    Allgemein,
    Musik,
    Design,
    Animationen,
    Info,
}

thread_local! {
    static WOERTER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static ORT: RefCell<(String, Option<Sprung>)> = const { RefCell::new((String::new(), None)) };
    static TREFFER: Cell<usize> = const { Cell::new(0) };
    static SPRUNG: Cell<Option<Sprung>> = const { Cell::new(None) };
}

/// Suchbegriff setzen (leer = Suche aus)
pub fn setzen(text: &str) {
    let woerter = text.split_whitespace().map(|w| w.to_lowercase()).collect();
    WOERTER.with(|w| *w.borrow_mut() = woerter);
    TREFFER.with(|t| t.set(0));
}

pub fn aktiv() -> bool {
    WOERTER.with(|w| !w.borrow().is_empty())
}

/// Wo wir gerade sind (für die Überschrift der Treffer, z. B. "Hauptdock › Verhalten")
pub fn ort(text: String, sprung: Sprung) {
    ORT.with(|o| *o.borrow_mut() = (text, Some(sprung)));
}

pub fn ort_text() -> String {
    ORT.with(|o| o.borrow().0.clone())
}

/// Passen diese Texte (+ der aktuelle Ort) zur Suche? Jedes Wort muss irgendwo vorkommen.
pub fn passt(texte: &[&str]) -> bool {
    WOERTER.with(|w| {
        let w = w.borrow();
        if w.is_empty() {
            return true;
        }
        // In den Texten darf ein Wort irgendwo stecken ("verzög" findet "Verzögerung"), beim Ort
        // nur als ganzes Wort ("aussehen" findet den Reiter, "aus" aber nicht alles darin)
        let texte = texte.join(" ").to_lowercase();
        let ort = ort_text().to_lowercase();
        w.iter().all(|wort| {
            texte.contains(wort.as_str()) || ort.split(|c: char| !c.is_alphanumeric()).any(|o| o == wort.as_str())
        })
    })
}

/// Kommt eins der Suchwörter als ganzes Wort in diesem Namen vor?
pub fn nennt(name: &str) -> bool {
    let name = name.to_lowercase();
    WOERTER.with(|w| w.borrow().iter().any(|wort| name.split(|c: char| !c.is_alphanumeric()).any(|n| n == wort)))
}

pub fn treffer_zaehlen() {
    TREFFER.with(|t| t.set(t.get() + 1));
}

pub fn treffer() -> usize {
    TREFFER.with(|t| t.get())
}

/// Auf eine Treffer-Überschrift geklickt → dorthin springen
pub fn springen() {
    let ziel = ORT.with(|o| o.borrow().1);
    SPRUNG.with(|s| s.set(ziel));
}

pub fn sprung_nehmen() -> Option<Sprung> {
    SPRUNG.with(|s| s.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alle_woerter_muessen_vorkommen() {
        setzen("  Vorschau   VERZÖG ");
        ort("Hauptdock › Verhalten".into(), Sprung::Dock(0, 3));
        assert!(passt(&["Vorschau nach", "So lange muss die Maus — Verzögerung"]));
        assert!(!passt(&["Vorschau nach", "So lange muss die Maus"]));
        // Der Ort zählt nur als ganzes Wort: "hauptdock" findet alles in diesem Dock, "haupt" nicht
        setzen("hauptdock zoom");
        assert!(passt(&["Zoom"]));
        assert!(nennt("Mein Hauptdock") && !nennt("Links"));
        setzen("haupt zoom");
        assert!(!passt(&["Zoom"]) && !nennt("Hauptdock"));
        setzen("");
        assert!(!aktiv());
        assert!(passt(&["egal"]));
    }
}
