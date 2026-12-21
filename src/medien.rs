// medien.rs — Was spielt Windows gerade ab? (für den Musik-Player)
//
// Windows sammelt alle Programme, die Musik oder Videos abspielen (Spotify, Browser, VLC …) in der
// "Mediensteuerung" — dieselbe, die beim Drücken der Lautstärketasten oben links erscheint.
// Die gibt's nur als WinRT-Schnittstelle. Statt dafür eine große Bibliothek einzubinden, rufen wir
// die paar Funktionen direkt über ihre Tabellen auf (Reihenfolge wie in den Windows-Metadaten).
//
// Alles läuft in einem eigenen Thread: Er fragt alle ½ Sekunde nach und meldet Änderungen per
// Nachricht ans Player-Fenster. Befehle (Pause, Weiter …) kommen über einen Kanal herein.

use crate::icons::Icon;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::core::GUID;

type Zeiger = *mut c_void;

/// Was gerade läuft
#[derive(Clone, Default)]
pub struct Stand {
    pub titel: String,
    pub kuenstler: String,
    pub spielt: bool,
    pub pausiert: bool,
    pub position: f64,     // Sekunden, zum Zeitpunkt `aktualisiert`
    pub aktualisiert: i64, // Windows-Zeit (100-ns seit 1601), 0 = unbekannt
    pub dauer: f64,        // Sekunden (0 = unbekannt, z. B. Livestream)
    pub kann_zurueck: bool,
    pub kann_weiter: bool,
    pub kann_springen: bool,
    pub cover: Option<Arc<Icon>>, // quadratisch zugeschnitten
}

impl Stand {
    /// Position jetzt — läuft es, ist seit der letzten Meldung ja Zeit vergangen
    pub fn position_jetzt(&self) -> f64 {
        let mut p = self.position;
        if self.spielt && self.aktualisiert > 0 {
            p += (jetzt_windows() - self.aktualisiert).max(0) as f64 / 1e7;
        }
        if self.dauer > 0.0 {
            p.min(self.dauer)
        } else {
            p
        }
    }

    /// Anderer Titel? (Cover und Position zählen nicht)
    pub fn gleiches_lied(&self, o: &Stand) -> bool {
        self.titel == o.titel && self.kuenstler == o.kuenstler
    }

    fn gleich(&self, o: &Stand) -> bool {
        self.gleiches_lied(o)
            && self.spielt == o.spielt
            && self.pausiert == o.pausiert
            && self.position == o.position
            && self.aktualisiert == o.aktualisiert
            && self.dauer == o.dauer
            && (self.kann_zurueck, self.kann_weiter, self.kann_springen)
                == (o.kann_zurueck, o.kann_weiter, o.kann_springen)
            && self.cover.is_some() == o.cover.is_some()
    }
}

pub enum Befehl {
    An(bool), // Nachfragen ein/aus (Player an oder aus)
    PlayPause,
    Weiter,
    Zurueck,
    Springen(f64), // Sekunden
}

/// Aktueller Stand (None = nichts spielt / keine Mediensteuerung)
pub static STAND: Mutex<Option<Stand>> = Mutex::new(None);
/// Fenster, das Änderungen gemeldet bekommt
static EMPFAENGER: AtomicIsize = AtomicIsize::new(0);
static KANAL: OnceLock<Mutex<Sender<Befehl>>> = OnceLock::new();

/// Befehl schicken. Startet den Thread beim ersten Mal. `melden`: Fenster, das bei Änderungen
/// die Nachricht `nachricht` bekommt.
pub fn senden(befehl: Befehl, melden: isize, nachricht: u32) {
    EMPFAENGER.store(melden, Ordering::Relaxed);
    let kanal = KANAL.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::spawn(move || unsafe { schleife(rx, nachricht) });
        Mutex::new(tx)
    });
    if let Ok(k) = kanal.lock() {
        let _ = k.send(befehl);
    }
}

/// Jetzt als Windows-Zeit (100-ns-Schritte seit 1.1.1601)
pub fn jetzt_windows() -> i64 {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (unix.as_secs() as i64 + 11_644_473_600) * 10_000_000 + unix.subsec_nanos() as i64 / 100
}

// ── WinRT von Hand ───────────────────────────────────────────

#[cfg_attr(windows, link(name = "combase", kind = "raw-dylib"))]
extern "system" {
    fn RoInitialize(art: i32) -> i32;
    fn RoGetActivationFactory(klasse: Zeiger, iid: *const GUID, fabrik: *mut Zeiger) -> i32;
    fn WindowsCreateString(text: *const u16, laenge: u32, ergebnis: *mut Zeiger) -> i32;
    fn WindowsDeleteString(text: Zeiger) -> i32;
    fn WindowsGetStringRawBuffer(text: Zeiger, laenge: *mut u32) -> *const u16;
}
#[cfg_attr(windows, link(name = "shcore", kind = "raw-dylib"))]
extern "system" {
    fn CreateStreamOverRandomAccessStream(quelle: Zeiger, iid: *const GUID, stream: *mut Zeiger) -> i32;
}

const IID_MANAGER_STATICS: GUID = GUID::from_u128(0x2050c4ee_11a0_57de_aed7_c97c70338245);
const IID_ASYNC_INFO: GUID = GUID::from_u128(0x00000036_0000_0000_c000_000000000046);
const IID_ISTREAM: GUID = GUID::from_u128(0x0000000c_0000_0000_c000_000000000046);

// Plätze in den Tabellen (IInspectable belegt 0–5)
mod platz {
    pub const QUERY: usize = 0;
    pub const RELEASE: usize = 2;
    pub const MANAGER_ANFORDERN: usize = 6; // Statics.RequestAsync
    pub const AKTUELLE_SITZUNG: usize = 6; // Manager.GetCurrentSession
    pub const EIGENSCHAFTEN: usize = 7; // Session.TryGetMediaPropertiesAsync
    pub const ZEITLEISTE: usize = 8; // Session.GetTimelineProperties
    pub const WIEDERGABE: usize = 9; // Session.GetPlaybackInfo
    pub const WEITER: usize = 16; // Session.TrySkipNextAsync
    pub const ZURUECK: usize = 17; // Session.TrySkipPreviousAsync
    pub const PLAY_PAUSE: usize = 20; // Session.TryTogglePlayPauseAsync
    pub const SPRINGEN: usize = 24; // Session.TryChangePlaybackPositionAsync
    pub const TITEL: usize = 6; // MediaProperties.Title
    pub const KUENSTLER: usize = 9; // MediaProperties.Artist
    pub const ALBUM_KUENSTLER: usize = 8; // MediaProperties.AlbumArtist
    pub const COVER: usize = 15; // MediaProperties.Thumbnail
    pub const STEUERUNG: usize = 6; // PlaybackInfo.Controls
    pub const STATUS: usize = 7; // PlaybackInfo.PlaybackStatus
    pub const KANN_WEITER: usize = 12; // Controls.IsNextEnabled
    pub const KANN_ZURUECK: usize = 13; // Controls.IsPreviousEnabled
    pub const KANN_SPRINGEN: usize = 20; // Controls.IsPlaybackPositionEnabled
    pub const START: usize = 6; // Timeline.StartTime
    pub const ENDE: usize = 7; // Timeline.EndTime
    pub const POSITION: usize = 10; // Timeline.Position
    pub const AKTUALISIERT: usize = 11; // Timeline.LastUpdatedTime
    pub const OEFFNEN: usize = 6; // RandomAccessStreamReference.OpenReadAsync
    pub const ASYNC_STATUS: usize = 7; // IAsyncInfo.Status
    pub const ERGEBNIS: usize = 8; // IAsyncOperation.GetResults
}

/// Methode Nummer `nr` eines COM-Objekts (auch von ton.rs benutzt)
pub(crate) unsafe fn funktion<F: Copy>(obj: Zeiger, nr: usize) -> F {
    let tabelle = *(obj as *const *const usize);
    std::mem::transmute_copy(&*tabelle.add(nr))
}

pub(crate) unsafe fn freigeben(obj: Zeiger) {
    if !obj.is_null() {
        funktion::<unsafe extern "system" fn(Zeiger) -> u32>(obj, platz::RELEASE)(obj);
    }
}

/// Methode ohne Argument, die ein Objekt liefert
unsafe fn hole(obj: Zeiger, nr: usize) -> Option<Zeiger> {
    let mut aus: Zeiger = null_mut();
    let ok = funktion::<unsafe extern "system" fn(Zeiger, *mut Zeiger) -> i32>(obj, nr)(obj, &mut aus);
    (ok >= 0 && !aus.is_null()).then_some(aus)
}

/// Methode, die einen einfachen Wert liefert (bool, i32, i64 …)
unsafe fn wert<T: Default>(obj: Zeiger, nr: usize) -> T {
    let mut aus = T::default();
    funktion::<unsafe extern "system" fn(Zeiger, *mut T) -> i32>(obj, nr)(obj, &mut aus);
    aus
}

/// Methode, die einen Text (HSTRING) liefert
unsafe fn text(obj: Zeiger, nr: usize) -> String {
    let Some(h) = hole(obj, nr) else { return String::new() };
    let mut laenge = 0u32;
    let p = WindowsGetStringRawBuffer(h, &mut laenge);
    let s = if p.is_null() {
        String::new()
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(p, laenge as usize))
    };
    WindowsDeleteString(h);
    s.trim().to_string()
}

/// Auf eine Async-Operation warten (höchstens 3 s) und ihr Ergebnis holen. Gibt `op` frei.
unsafe fn warten(op: Zeiger) -> Option<Zeiger> {
    let mut info: Zeiger = null_mut();
    funktion::<unsafe extern "system" fn(Zeiger, *const GUID, *mut Zeiger) -> i32>(op, platz::QUERY)(
        op,
        &IID_ASYNC_INFO,
        &mut info,
    );
    let mut fertig = false;
    if !info.is_null() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            match wert::<i32>(info, platz::ASYNC_STATUS) {
                0 => std::thread::sleep(Duration::from_millis(3)), // läuft noch
                1 => {
                    fertig = true;
                    break;
                }
                _ => break, // abgebrochen / Fehler
            }
        }
        freigeben(info);
    }
    let ergebnis = if fertig { hole(op, platz::ERGEBNIS) } else { None };
    freigeben(op);
    ergebnis
}

/// Befehl ohne Antwort abschicken (TryXxxAsync): Ergebnis interessiert uns nicht
unsafe fn ausloesen(sitzung: Zeiger, nr: usize) {
    if let Some(op) = hole(sitzung, nr) {
        freigeben(op);
    }
}

unsafe fn manager_holen() -> Option<Zeiger> {
    let name: Vec<u16> =
        "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager".encode_utf16().collect();
    let mut h: Zeiger = null_mut();
    WindowsCreateString(name.as_ptr(), name.len() as u32, &mut h);
    let mut statics: Zeiger = null_mut();
    let ok = RoGetActivationFactory(h, &IID_MANAGER_STATICS, &mut statics);
    WindowsDeleteString(h);
    if ok < 0 || statics.is_null() {
        return None;
    }
    let op = hole(statics, platz::MANAGER_ANFORDERN);
    freigeben(statics);
    warten(op?)
}

/// Einmal alles abfragen. `alt`: der Stand vom letzten Mal — beim selben Lied wird sein Cover
/// behalten. Fehlt es noch und `cover_nochmal`, wird es neu versucht (Spotify liefert es oft später).
unsafe fn abfragen(manager: Zeiger, alt: Option<&Stand>, cover_nochmal: bool) -> Option<Stand> {
    let sitzung = hole(manager, platz::AKTUELLE_SITZUNG)?;
    let mut s = Stand::default();
    let mut cover_quelle = None;
    if let Some(p) = hole(sitzung, platz::EIGENSCHAFTEN).and_then(|op| warten(op)) {
        s.titel = text(p, platz::TITEL);
        s.kuenstler = text(p, platz::KUENSTLER);
        if s.kuenstler.is_empty() {
            s.kuenstler = text(p, platz::ALBUM_KUENSTLER);
        }
        cover_quelle = hole(p, platz::COVER);
        freigeben(p);
    }
    if let Some(info) = hole(sitzung, platz::WIEDERGABE) {
        let status: i32 = wert(info, platz::STATUS); // 4 = spielt, 5 = pausiert
        s.spielt = status == 4;
        s.pausiert = status == 5;
        if let Some(st) = hole(info, platz::STEUERUNG) {
            s.kann_weiter = wert(st, platz::KANN_WEITER);
            s.kann_zurueck = wert(st, platz::KANN_ZURUECK);
            s.kann_springen = wert(st, platz::KANN_SPRINGEN);
            freigeben(st);
        }
        freigeben(info);
    }
    if let Some(z) = hole(sitzung, platz::ZEITLEISTE) {
        let start: i64 = wert(z, platz::START);
        let ende: i64 = wert(z, platz::ENDE);
        s.dauer = (ende - start).max(0) as f64 / 1e7;
        s.position = (wert::<i64>(z, platz::POSITION) - start).max(0) as f64 / 1e7;
        s.aktualisiert = wert(z, platz::AKTUALISIERT);
        freigeben(z);
    }
    freigeben(sitzung);

    match alt.filter(|a| a.gleiches_lied(&s) && (a.cover.is_some() || !cover_nochmal)) {
        Some(a) => {
            s.cover = a.cover.clone();
            if let Some(q) = cover_quelle {
                freigeben(q);
            }
        }
        None => s.cover = cover_quelle.and_then(|q| cover_laden(q)).map(Arc::new),
    }
    if s.titel.is_empty() && s.kuenstler.is_empty() && !s.spielt && !s.pausiert {
        return None;
    }
    Some(s)
}

/// Cover laden (gibt `quelle` frei): Stream → GDI+ → Pixel, mittig quadratisch zugeschnitten
unsafe fn cover_laden(quelle: Zeiger) -> Option<Icon> {
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let stream = hole(quelle, platz::OEFFNEN).and_then(|op| warten(op));
    freigeben(quelle);
    let stream = stream?;
    let mut istream: Zeiger = null_mut();
    CreateStreamOverRandomAccessStream(stream, &IID_ISTREAM, &mut istream);
    freigeben(stream);
    if istream.is_null() {
        return None;
    }
    let mut bild: *mut GpBitmap = null_mut();
    GdipCreateBitmapFromStream(istream, &mut bild);
    freigeben(istream);
    if bild.is_null() {
        return None;
    }
    let (mut b, mut h) = (0u32, 0u32);
    GdipGetImageWidth(bild as *mut GpImage, &mut b);
    GdipGetImageHeight(bild as *mut GpImage, &mut h);
    let mut hbm: HBITMAP = null_mut();
    GdipCreateHBITMAPFromBitmap(bild, &mut hbm, 0xFF00_0000);
    GdipDisposeImage(bild as *mut GpImage);
    if hbm.is_null() {
        return None;
    }
    if b == 0 || h == 0 {
        DeleteObject(hbm);
        return None;
    }
    let pixel = crate::icons::lies_bitmap(hbm, b as i32, h as i32);
    DeleteObject(hbm);
    let pixel = pixel?;
    Some(quadrat(&pixel, b as i32, h as i32))
}

/// Mittig quadratisch zuschneiden (Video-Vorschauen sind 16:9), voll deckend, höchstens 300 px
fn quadrat(pixel: &[u32], b: i32, h: i32) -> Icon {
    let seite = b.min(h);
    let (dx, dy) = ((b - seite) / 2, (h - seite) / 2);
    let mut neu = Vec::with_capacity((seite * seite) as usize);
    for y in 0..seite {
        let start = ((y + dy) * b + dx) as usize;
        neu.extend(pixel[start..start + seite as usize].iter().map(|p| p | 0xFF00_0000));
    }
    crate::icons::verkleinern(&Icon { breite: seite, hoehe: seite, pixel: neu }, 300)
}

unsafe fn schleife(rx: Receiver<Befehl>, nachricht: u32) {
    use windows_sys::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
    use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
    RoInitialize(1); // Multithreaded
    let mut token = 0usize;
    let eingabe = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    GdiplusStartup(&mut token, &eingabe, null_mut());

    let mut manager: Option<Zeiger> = None;
    let mut an = false;
    let mut letzter: Option<Stand> = None;
    let mut cover_versuche = 0;
    loop {
        // Aus: nur auf Befehle warten. An: alle ½ s nachsehen (oder sofort nach einem Befehl)
        let befehl = if an {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(b) => Some(b),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(b) => Some(b),
                Err(_) => return,
            }
        };
        if let Some(Befehl::An(neu)) = befehl {
            an = neu;
            if !an {
                letzter = None;
                *STAND.lock().unwrap_or_else(|e| e.into_inner()) = None;
                continue;
            }
        }
        if manager.is_none() {
            manager = manager_holen();
        }
        let Some(m) = manager else {
            std::thread::sleep(Duration::from_secs(2)); // Mediensteuerung (noch) nicht da
            continue;
        };
        if let Some(b) = befehl {
            if let Some(sitzung) = hole(m, platz::AKTUELLE_SITZUNG) {
                match b {
                    Befehl::PlayPause => ausloesen(sitzung, platz::PLAY_PAUSE),
                    Befehl::Weiter => ausloesen(sitzung, platz::WEITER),
                    Befehl::Zurueck => ausloesen(sitzung, platz::ZURUECK),
                    Befehl::Springen(sek) => {
                        let mut op: Zeiger = null_mut();
                        funktion::<unsafe extern "system" fn(Zeiger, i64, *mut Zeiger) -> i32>(
                            sitzung,
                            platz::SPRINGEN,
                        )(sitzung, (sek.max(0.0) * 1e7) as i64, &mut op);
                        freigeben(op);
                    }
                    Befehl::An(_) => {}
                }
                freigeben(sitzung);
                std::thread::sleep(Duration::from_millis(120)); // dem Programm kurz Zeit geben
            }
        }
        // Fehlt das Cover noch, ein paar Mal neu versuchen (danach ohne leben)
        let neu = abfragen(m, letzter.as_ref(), cover_versuche < 4);
        match (&neu, &letzter) {
            (Some(n), Some(l)) if n.gleiches_lied(l) && n.cover.is_none() => cover_versuche += 1,
            _ => cover_versuche = 0,
        }
        let geaendert = match (&neu, &letzter) {
            (Some(n), Some(l)) => !n.gleich(l),
            (None, None) => false,
            _ => true,
        };
        if geaendert {
            *STAND.lock().unwrap_or_else(|e| e.into_inner()) = neu.clone();
            PostMessageW(EMPFAENGER.load(Ordering::Relaxed) as _, nachricht, 0, 0);
        }
        letzter = neu;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_vorschau_wird_quadratisch() {
        // 4×2-Bild: die mittleren 2×2 bleiben übrig
        let pixel = [1, 2, 3, 4, 5, 6, 7, 8];
        let q = quadrat(&pixel, 4, 2);
        assert_eq!((q.breite, q.hoehe), (2, 2));
        assert_eq!(q.pixel, vec![2 | 0xFF00_0000, 3 | 0xFF00_0000, 6 | 0xFF00_0000, 7 | 0xFF00_0000]);
    }

    #[test]
    fn position_laeuft_weiter() {
        let s = Stand {
            position: 10.0,
            aktualisiert: jetzt_windows() - 20_000_000,
            spielt: true,
            dauer: 100.0,
            ..Default::default()
        };
        assert!((s.position_jetzt() - 12.0).abs() < 0.2);
        let s = Stand { spielt: false, ..s };
        assert_eq!(s.position_jetzt(), 10.0);
        let s = Stand { spielt: true, position: 99.5, ..s };
        assert_eq!(s.position_jetzt(), 100.0);
    }
}
