// hdr.rs — HDR der Monitore ein- und ausschalten (HDR-Schalter im Dock).
//
// Windows hat dafür eine offizielle Schnittstelle ("Display Configuration"): dieselbe, die auch die
// Windows-Einstellungen benutzen. Ab Windows 11 24H2 gibt es eine eigene Abfrage/Schaltung nur für
// HDR; ältere Windows-Versionen kennen nur "Advanced Color" (= HDR bei HDR-Monitoren).

use crate::icons::Icon;
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::LUID;

// Nummern der Abfragen (DISPLAYCONFIG_DEVICE_INFO_TYPE)
const ALT_LESEN: i32 = 9; // GET_ADVANCED_COLOR_INFO
const ALT_SETZEN: i32 = 10; // SET_ADVANCED_COLOR_STATE
const NEU_LESEN: i32 = 15; // GET_ADVANCED_COLOR_INFO_2 (Windows 11 24H2)
const NEU_SETZEN: i32 = 16; // SET_HDR_STATE (Windows 11 24H2)

/// Eine Abfrage: Kopf + Bitfeld (+ Platz für die übrigen Felder, die wir nicht brauchen)
#[repr(C)]
struct Paket {
    kopf: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    bits: u32,
    rest: [u32; 3],
}

/// Ein Monitor, der HDR kann
pub struct Monitor {
    pub name: String,    // z. B. "MAG 341CQ X28"
    pub kennung: String, // bleibt gleich, auch nach Neustart (Geräte-Pfad)
    pub an: bool,        // HDR gerade an?
    adapter: LUID,
    id: u32,
    neu: bool, // Windows 11 24H2: eigene HDR-Schaltung
}

fn paket(art: i32, groesse: usize, adapter: LUID, id: u32) -> Paket {
    Paket {
        kopf: DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: art, size: groesse as u32, adapterId: adapter, id },
        bits: 0,
        rest: [0; 3],
    }
}

/// Alle angeschlossenen Monitore, die HDR können
pub fn monitore() -> Vec<Monitor> {
    let mut liste = Vec::new();
    unsafe {
        let (mut n_wege, mut n_modi) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n_wege, &mut n_modi) != 0 {
            return liste;
        }
        let mut wege: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); n_wege as usize];
        let mut modi: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); n_modi as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n_wege,
            wege.as_mut_ptr(),
            &mut n_modi,
            modi.as_mut_ptr(),
            std::ptr::null_mut(),
        ) != 0
        {
            return liste;
        }
        wege.truncate(n_wege as usize);
        for weg in &wege {
            let (adapter, id) = (weg.targetInfo.adapterId, weg.targetInfo.id);
            // Neue Abfrage (24H2): Bit 4 = HDR möglich, Bit 5 = HDR an
            let mut p = paket(NEU_LESEN, std::mem::size_of::<Paket>(), adapter, id);
            let (moeglich, an, neu) = if DisplayConfigGetDeviceInfo(&mut p.kopf) == 0 {
                (p.bits & 1 << 4 != 0, p.bits & 1 << 5 != 0, true)
            } else {
                // Alte Abfrage: Bit 0 = Advanced Color möglich, Bit 1 = an, Bit 2 = nur Farbraum (kein HDR)
                // Windows prüft die Größe genau: Kopf + Bitfeld + 2 Felder = 32 Bytes
                let mut p = paket(ALT_LESEN, std::mem::size_of::<Paket>() - 4, adapter, id);
                if DisplayConfigGetDeviceInfo(&mut p.kopf) != 0 {
                    continue;
                }
                (p.bits & 1 != 0 && p.bits & 1 << 2 == 0, p.bits & 1 << 1 != 0, false)
            };
            if !moeglich {
                continue;
            }
            let mut name: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
            name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: adapter,
                id,
            };
            DisplayConfigGetDeviceInfo(&mut name.header);
            let text = |t: &[u16]| String::from_utf16_lossy(&t[..t.iter().position(|&c| c == 0).unwrap_or(t.len())]);
            let mut anzeige = text(&name.monitorFriendlyDeviceName);
            if anzeige.is_empty() {
                anzeige = format!("Monitor {}", liste.len() + 1);
            }
            liste.push(Monitor { name: anzeige, kennung: text(&name.monitorDevicePath), an, adapter, id, neu });
        }
    }
    liste
}

/// HDR für einen Monitor ein- oder ausschalten. `false` = Windows hat abgelehnt.
pub fn setzen(m: &Monitor, an: bool) -> bool {
    let art = if m.neu { NEU_SETZEN } else { ALT_SETZEN };
    // Kopf + ein Bitfeld (Bit 0 = an)
    let mut p = paket(art, std::mem::size_of::<DISPLAYCONFIG_DEVICE_INFO_HEADER>() + 4, m.adapter, m.id);
    p.bits = an as u32;
    unsafe { DisplayConfigSetDeviceInfo(&p.kopf) == 0 }
}

/// Die Monitore, für die ein Schalter zuständig ist (`None` = alle)
pub fn betroffene(kennung: Option<&str>) -> Vec<Monitor> {
    monitore().into_iter().filter(|m| kennung.is_none_or(|k| m.kennung == k)).collect()
}

/// Ist HDR an? (bei "alle": sobald einer an ist)
pub fn ist_an(kennung: Option<&str>) -> bool {
    betroffene(kennung).iter().any(|m| m.an)
}

/// Schalter gedrückt: ist irgendwo HDR an → überall aus, sonst überall an
pub fn umschalten(kennung: Option<&str>) {
    let monitore = betroffene(kennung);
    let an = !monitore.iter().any(|m| m.an);
    for m in &monitore {
        setzen(m, an);
    }
}

/// Icon für den Schalter: Kachel mit "HDR" — farbig wenn an, grau wenn aus
pub fn icon(an: bool) -> Icon {
    const N: i32 = 256;
    let (oben, unten) =
        if an { ([255.0, 200.0, 70.0], [245.0, 110.0, 50.0]) } else { ([96.0, 99.0, 110.0], [64.0, 66.0, 76.0]) };
    let mut pixel = vec![0u32; (N * N) as usize];
    let rund = 58.0;
    let rand = 14.0;
    for y in 0..N {
        for x in 0..N {
            // 4×4 Proben je Pixel für weiche Kanten der abgerundeten Kachel
            let mut deckung = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    let (a, b) = (rand, N as f32 - rand);
                    let dx = (a + rund - px).max(px - (b - rund)).max(0.0);
                    let dy = (a + rund - py).max(py - (b - rund)).max(0.0);
                    let innen = px >= a && px <= b && py >= a && py <= b && dx * dx + dy * dy <= rund * rund;
                    deckung += innen as u8 as f32 / 16.0;
                }
            }
            if deckung == 0.0 {
                continue;
            }
            let t = y as f32 / N as f32;
            let k = |i: usize| ((oben[i] + (unten[i] - oben[i]) * t) * deckung) as u32;
            pixel[(y * N + x) as usize] = ((deckung * 255.0) as u32) << 24 | k(0) << 16 | k(1) << 8 | k(2);
        }
    }
    let schrift = crate::schrift::maske("HDR", 92.0, 800);
    let farbe = if an { [255, 255, 255] } else { [200, 202, 210] };
    schrift.malen(&mut pixel, N, N, (N - schrift.breite) / 2, (N - schrift.hoehe) / 2, farbe, 1.0);
    Icon { breite: N, hoehe: N, pixel }
}

/// Automatisch-HDR: welche Programme laufen gerade — und für welche Monitore haben WIR HDR
/// eingeschaltet (nur die schalten wir später wieder aus; war HDR schon an, bleibt es an).
#[derive(Default)]
pub struct Automatik {
    aktiv: Vec<(String, Vec<String>)>, // (Programm, von uns eingeschaltete Monitore)
}

impl Automatik {
    /// Gerade nichts eingeschaltet/beobachtet?
    pub fn leer(&self) -> bool {
        self.aktiv.is_empty()
    }

    /// `laeuft(pfad)`: läuft dieses Programm? Schaltet HDR beim Start an und beim Beenden aus.
    pub fn pruefen(&mut self, regeln: &[crate::config::HdrProgramm], laeuft: impl Fn(&str) -> bool) {
        // Beendet (oder Regel gelöscht) → was wir eingeschaltet haben wieder aus,
        // außer ein anderes laufendes Programm braucht denselben Monitor noch
        let (weg, bleiben): (Vec<_>, Vec<_>) = std::mem::take(&mut self.aktiv)
            .into_iter()
            .partition(|(pfad, _)| !regeln.iter().any(|r| &r.pfad == pfad) || !laeuft(pfad));
        self.aktiv = bleiben;
        for (_, kennungen) in weg {
            for m in monitore().iter().filter(|m| m.an && kennungen.contains(&m.kennung)) {
                if !self.aktiv.iter().any(|(_, k)| k.contains(&m.kennung)) {
                    setzen(m, false);
                }
            }
        }
        // Neu gestartet → HDR an (merken, wo wir es eingeschaltet haben)
        for regel in regeln {
            if self.aktiv.iter().any(|(p, _)| *p == regel.pfad) || !laeuft(&regel.pfad) {
                continue;
            }
            let mut eingeschaltet = Vec::new();
            for m in betroffene(regel.monitor.as_deref()).iter().filter(|m| !m.an) {
                if setzen(m, true) {
                    eingeschaltet.push(m.kennung.clone());
                }
            }
            self.aktiv.push((regel.pfad.clone(), eingeschaltet));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HdrProgramm;

    #[test]
    fn automatik_merkt_sich_laufende_programme() {
        let regeln = vec![HdrProgramm { pfad: r"c:\spiel.exe".into(), monitor: None }];
        let mut a = Automatik::default();
        a.pruefen(&regeln, |_| false);
        assert!(a.leer());
        a.pruefen(&regeln, |_| true); // gestartet
        assert!(!a.leer());
        a.pruefen(&regeln, |_| true); // läuft weiter → nichts Neues
        assert_eq!(a.aktiv.len(), 1);
        a.pruefen(&regeln, |_| false); // beendet
        assert!(a.leer());
        a.pruefen(&regeln, |_| true);
        a.pruefen(&[], |_| true); // Regel gelöscht, während es läuft
        assert!(a.leer());
    }
}
