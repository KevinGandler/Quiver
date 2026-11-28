// anim.rs — Federn: die Physik hinter allen Dock-Animationen.
//
// Statt "in 0,3 Sekunden von A nach B" hängt jeder Wert an einer unsichtbaren Feder,
// die ihn zum Ziel zieht. Vorteile:
//   - Ändert sich das Ziel mitten in der Bewegung, gibt's keinen Ruck — die Feder zieht
//     einfach in die neue Richtung weiter.
//   - Mit wenig "Dämpfung" schwingt der Wert leicht über → wirkt lebendig ("Pop").

/// Wie sich eine Feder anfühlt
#[derive(Clone, Copy)]
pub struct Art {
    pub steifheit: f32, // höher = schneller
    pub daempfung: f32, // 1.0 = kein Überschwingen, < 1.0 = federt nach
}

/// Schnell und knackig, ganz leicht federnd — für die Vergrößerung
pub const ZOOM: Art = Art { steifheit: 520.0, daempfung: 0.78 };
/// Für Positionen (Umsortieren, Platz machen)
pub const POSITION: Art = Art { steifheit: 480.0, daempfung: 0.86 };
/// Federnd — für neue Icons, die "aufploppen"
pub const POP: Art = Art { steifheit: 340.0, daempfung: 0.55 };
/// Für das Eindrücken beim Klicken
pub const DRUCK: Art = Art { steifheit: 900.0, daempfung: 0.6 };
/// Sanft, ohne Überschwingen — für Ein-/Ausblenden
pub const SANFT: Art = Art { steifheit: 220.0, daempfung: 1.0 };

#[derive(Clone, Copy, Default)]
pub struct Feder {
    pub wert: f32,
    geschw: f32,
}

impl Feder {
    pub fn neu(wert: f32) -> Self {
        Feder { wert, geschw: 0.0 }
    }

    /// Einen Zeitschritt rechnen. Gibt `true` zurück, solange die Feder noch in Bewegung ist.
    /// `genau`: ab welchem Abstand zum Ziel sie als "angekommen" gilt.
    pub fn schritt(&mut self, ziel: f32, dt: f32, art: Art, genau: f32) -> bool {
        let k = art.steifheit;
        let c = 2.0 * k.sqrt() * art.daempfung;

        // In kleine Schritte (max. 4 ms) aufteilen, damit die Rechnung stabil bleibt
        let teile = (dt / 0.004).ceil().max(1.0);
        let h = dt / teile;
        for _ in 0..teile as i32 {
            let beschleunigung = k * (ziel - self.wert) - c * self.geschw;
            self.geschw += beschleunigung * h;
            self.wert += self.geschw * h;
        }

        // Angekommen? Dann genau aufs Ziel setzen und stillhalten.
        if (ziel - self.wert).abs() < genau && self.geschw.abs() < genau * 10.0 {
            self.wert = ziel;
            self.geschw = 0.0;
            false
        } else {
            true
        }
    }
}
