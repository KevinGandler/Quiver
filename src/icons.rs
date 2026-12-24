// icons.rs — holt das Icon einer Datei (EXE, Verknüpfung, Ordner ...) als Pixel.
//
// Weg 1 (Standard): Genau das Icon nehmen, das auch der Explorer zeigt — in groß (256 px).
//   Funktioniert für alles: EXE, Verknüpfungen, Steam-Links, Ordner, Dokumente ...
// Weg 2/3 (Notlösung): Icon direkt aus der Datei bzw. das kleine 32-px-Explorer-Icon.
// Danach werden die Pixel ausgelesen, damit wir sie selbst ins Dock malen können.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::HBITMAP;
use windows_sys::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    ILFree, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetImageList, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON,
    SHGFI_ICONLOCATION, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_SYSICONINDEX, SHIL_JUMBO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};

/// Ein fertig ausgelesenes Icon. Pixel im BGRA-Format, Farben schon "vormultipliziert".
#[derive(Clone)]
pub struct Icon {
    pub breite: i32,
    pub hoehe: i32,
    pub pixel: Vec<u32>,
}

/// Text für Windows umwandeln (Windows will UTF-16 mit einer 0 am Ende)
pub fn breit(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lädt das Icon für einen Dock-Eintrag — zuerst aus dem Icon-Zwischenspeicher auf der
/// Festplatte (schnell), sonst frisch von Windows (langsam, wird dann gespeichert).
/// Trennlinien haben kein Icon.
pub fn lade_fuer(eintrag: &crate::config::AppEintrag) -> Option<Icon> {
    if eintrag.ist_trenner() {
        return None;
    }
    if eintrag.ist_papierkorb() {
        return papierkorb_icon(); // leer oder voll → nie aus dem Zwischenspeicher
    }
    if let Some(kennung) = crate::config::hdr_ziel(&eintrag.pfad) {
        return Some(crate::hdr::icon(crate::hdr::ist_an(kennung))); // an oder aus → immer frisch
    }
    cache_lesen(eintrag).or_else(|| lade_fuer_frisch(eintrag))
}

/// Holt das Icon frisch von Windows (eigenes Icon, falls gewählt — sonst das normale)
/// und legt es im Zwischenspeicher ab.
pub fn lade_fuer_frisch(eintrag: &crate::config::AppEintrag) -> Option<Icon> {
    if eintrag.ist_trenner() {
        return None;
    }
    if eintrag.ist_papierkorb() || crate::config::hdr_ziel(&eintrag.pfad).is_some() {
        return lade_fuer(eintrag);
    }
    let icon = eintrag
        .icon
        .as_ref()
        .and_then(|eigenes| lade_bild(eigenes))
        .or_else(|| lade_icon(&eintrag.pfad))
        .map(|i| verkleinern(&i, CACHE_GROESSE));
    if let Some(i) = &icon {
        cache_schreiben(eintrag, i);
    }
    icon
}

// ── Icon-Zwischenspeicher ───────────────────────────────────
//
// Icons von Windows zu holen ist langsam — besonders direkt nach dem Hochfahren, wenn noch
// nichts im Speicher ist. Darum legen wir jedes Icon (192 px reicht auch für Zoom bei 200 %
// Skalierung) als kleine Datei unter %APPDATA%\Quiver\icons ab. Beim nächsten Start sind die
// Icons dann sofort da. Ein paar Sekunden nach dem Start frischt das Dock alte Icons auf
// (falls eine App ein neues Icon bekommen hat).

/// So groß werden Icons im Zwischenspeicher abgelegt
const CACHE_GROESSE: i32 = 192;
/// Ab diesem Alter wird ein Icon im Hintergrund frisch geholt
const CACHE_ALTER: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Datei im Zwischenspeicher für einen Eintrag (Name = Prüfsumme aus Pfad + eigenem Icon)
fn cache_datei(eintrag: &crate::config::AppEintrag) -> std::path::PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    eintrag.pfad.to_lowercase().hash(&mut h);
    eintrag.icon.hash(&mut h);
    crate::config::config_pfad().with_file_name("icons").join(format!("{:016x}.icon", h.finish()))
}

fn cache_lesen(eintrag: &crate::config::AppEintrag) -> Option<Icon> {
    dekodieren(&std::fs::read(cache_datei(eintrag)).ok()?)
}

/// Unser eigenes kleines Bildformat (Zwischenspeicher und eigene Icons aus einer Sicherung)
fn dekodieren(daten: &[u8]) -> Option<Icon> {
    if daten.len() < 12 || &daten[..4] != b"QIC1" {
        return None;
    }
    let zahl = |i: usize| u32::from_le_bytes([daten[i], daten[i + 1], daten[i + 2], daten[i + 3]]) as i32;
    let (breite, hoehe) = (zahl(4), zahl(8));
    if breite <= 0 || hoehe <= 0 || breite > 512 || hoehe > 512 || daten.len() != 12 + (breite * hoehe * 4) as usize {
        return None;
    }
    let pixel = daten[12..].chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    Some(Icon { breite, hoehe, pixel })
}

pub fn kodieren(icon: &Icon) -> Vec<u8> {
    let mut daten = Vec::with_capacity(12 + icon.pixel.len() * 4);
    daten.extend_from_slice(b"QIC1");
    daten.extend_from_slice(&(icon.breite as u32).to_le_bytes());
    daten.extend_from_slice(&(icon.hoehe as u32).to_le_bytes());
    for p in &icon.pixel {
        daten.extend_from_slice(&p.to_le_bytes());
    }
    daten
}

/// Das Icon eines Eintrags als Datei (für die Sicherung)
pub fn als_datei(eintrag: &crate::config::AppEintrag) -> Option<Vec<u8>> {
    lade_fuer(eintrag).map(|i| kodieren(&verkleinern(&i, CACHE_GROESSE)))
}

fn cache_schreiben(eintrag: &crate::config::AppEintrag, icon: &Icon) {
    let datei = cache_datei(eintrag);
    if let Some(ordner) = datei.parent() {
        let _ = std::fs::create_dir_all(ordner);
    }
    let _ = std::fs::write(datei, kodieren(icon));
}

/// Alte Icon-Dateien wegräumen, die zu keiner App mehr gehören (App entfernt, eigenes Icon
/// geändert ...). Nur Dateien, die älter als eine Woche sind — sonst wird nichts angefasst.
pub fn cache_aufraeumen(behalten: &[&crate::config::AppEintrag]) {
    let ordner = crate::config::config_pfad().with_file_name("icons");
    let gebraucht: Vec<std::path::PathBuf> = behalten.iter().map(|e| cache_datei(e)).collect();
    let Ok(liste) = std::fs::read_dir(&ordner) else { return };
    let woche = std::time::Duration::from_secs(7 * 24 * 60 * 60);
    for datei in liste.filter_map(|e| e.ok()).map(|e| e.path()) {
        let ist_icon = datei.extension().is_some_and(|e| e == "icon");
        let alt = std::fs::metadata(&datei)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|z| z.elapsed().ok())
            .is_some_and(|a| a > woche);
        if ist_icon && alt && !gebraucht.contains(&datei) {
            let _ = std::fs::remove_file(&datei);
        }
    }
}

/// Ist das gespeicherte Icon alt (oder fehlt es)? Dann sollte es aufgefrischt werden.
pub fn cache_veraltet(eintrag: &crate::config::AppEintrag) -> bool {
    if eintrag.ist_trenner() || eintrag.ist_papierkorb() || crate::config::hdr_ziel(&eintrag.pfad).is_some() {
        return false;
    }
    std::fs::metadata(cache_datei(eintrag))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|zeit| zeit.elapsed().ok())
        .is_none_or(|alter| alter > CACHE_ALTER)
}

// ── Kaputte Pfade nach App-Updates reparieren ──────────────
//
// Manche Programme (z. B. Discord und andere "Squirrel"-Apps) installieren jede Version in
// einen eigenen Ordner: ...\app-1.0.9\Discord.exe → nach dem Update ...\app-1.0.10\Discord.exe.
// Der alte Pfad gibt's dann nicht mehr. Wir suchen den neuesten passenden Ordner daneben.

/// Ist ein Ordnername eine Versionsnummer? ("app-1.2.3", "1.2.3", "v2.0")
fn versions_teile(name: &str) -> Option<(String, Vec<u32>)> {
    let start = name.find(|c: char| c.is_ascii_digit())?;
    let (vorne, rest) = name.split_at(start);
    if !(vorne.is_empty() || vorne.eq_ignore_ascii_case("app-") || vorne.eq_ignore_ascii_case("v")) {
        return None;
    }
    let zahlen: Vec<u32> = rest.split('.').map(|t| t.parse().ok()).collect::<Option<_>>()?;
    (zahlen.len() >= 2).then(|| (vorne.to_lowercase(), zahlen))
}

/// Liegt der Pfad in einem Versions-Ordner? (Dann kann er nach einem Update ungültig werden.)
pub fn ist_versioniert(pfad: &str) -> bool {
    std::path::Path::new(pfad).components().any(|k| versions_teile(&k.as_os_str().to_string_lossy()).is_some())
}

/// Findet für einen nicht mehr vorhandenen Pfad die neueste Version im Ordner daneben
pub fn pfad_reparieren(pfad: &str) -> Option<String> {
    use std::path::{Path, PathBuf};
    let alt = Path::new(pfad);
    let teile: Vec<_> = alt.components().collect();
    // Den (letzten) Versions-Ordner im Pfad suchen
    let stelle = teile.iter().rposition(|k| versions_teile(&k.as_os_str().to_string_lossy()).is_some())?;
    let (art, _) = versions_teile(&teile[stelle].as_os_str().to_string_lossy())?;
    let eltern: PathBuf = teile[..stelle].iter().collect();
    let rest: PathBuf = teile[stelle + 1..].iter().collect();
    // Alle Geschwister-Ordner derselben Art, neueste Version zuerst
    let mut kandidaten: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(&eltern)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let (a, zahlen) = versions_teile(&name)?;
            (a == art).then(|| (zahlen, e.path().join(&rest)))
        })
        .filter(|(_, p)| p.exists())
        .collect();
    kandidaten.sort_by(|a, b| b.0.cmp(&a.0));
    kandidaten.into_iter().next().map(|(_, p)| p.to_string_lossy().to_string())
}

/// Lädt ein beliebiges Bild als Icon (PNG, JPG, ICO, EXE ...) — über die Vorschaubild-Funktion
/// des Explorers. Nicht-quadratische Bilder werden mittig in ein Quadrat gesetzt.
pub fn lade_bild(pfad: &str) -> Option<Icon> {
    const IID_BILD_FABRIK: GUID = GUID::from_u128(0xBCC18B79_BA16_442F_80C4_8A59C30C463B);
    type GetImage = unsafe extern "system" fn(*mut c_void, SIZE, i32, *mut HBITMAP) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    if pfad.ends_with(".icon") {
        return dekodieren(&std::fs::read(pfad).ok()?); // aus einer Sicherung (sicherung.rs)
    }

    unsafe {
        let pfad_w = breit(pfad);
        let mut fabrik: *mut c_void = null_mut();
        if SHCreateItemFromParsingName(pfad_w.as_ptr(), null_mut(), &IID_BILD_FABRIK, &mut fabrik) < 0
            || fabrik.is_null()
        {
            return None;
        }
        let tabelle = *(fabrik as *const *const usize);
        let get_image: GetImage = std::mem::transmute(*tabelle.add(3));
        let release: Release = std::mem::transmute(*tabelle.add(2));

        let mut bitmap: HBITMAP = null_mut();
        let ok = get_image(fabrik, SIZE { cx: 256, cy: 256 }, 0, &mut bitmap);
        release(fabrik);
        if ok < 0 || bitmap.is_null() {
            return None;
        }

        let mut info: BITMAP = std::mem::zeroed();
        GetObjectW(bitmap, std::mem::size_of::<BITMAP>() as i32, &mut info as *mut _ as *mut _);
        let (b, h) = (info.bmWidth, info.bmHeight.abs());
        let pixel = if b > 0 && h > 0 { lies_bitmap(bitmap, b, h) } else { None };
        DeleteObject(bitmap);
        let mut pixel = pixel?;

        // Fotos (JPG) haben keine Transparenz → komplett sichtbar machen
        if pixel.iter().all(|p| p >> 24 == 0) {
            for p in pixel.iter_mut() {
                *p |= 0xFF00_0000;
            }
        }

        // Mittig in ein Quadrat setzen
        let seite = b.max(h);
        let mut quadrat = vec![0u32; (seite * seite) as usize];
        let (dx, dy) = ((seite - b) / 2, (seite - h) / 2);
        for y in 0..h {
            for x in 0..b {
                quadrat[((y + dy) * seite + x + dx) as usize] = pixel[(y * b + x) as usize];
            }
        }
        Some(Icon { breite: seite, hoehe: seite, pixel: quadrat })
    }
}

/// Lädt das Icon zu einem Pfad in voller Größe (bis 256 px).
/// Zum Anzeigen danach mit `verkleinern` auf die Dock-Größe bringen.
/// Wurde seit dem letzten Aufräumen ein Icon von Windows geholt? (siehe dock/mod.rs: Speicher aufräumen)
pub static NEU_GELADEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn lade_icon(pfad: &str) -> Option<Icon> {
    NEU_GELADEN.store(true, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let handle =
            hole_explorer_icon(pfad).or_else(|| hole_grosses_icon(pfad, 256)).or_else(|| hole_standard_icon(pfad))?;
        let icon = icon_zu_pixel(handle);
        DestroyIcon(handle); // Windows-Ressource zurückgeben
        icon.map(zuschneiden)
    }
}

/// Weg 1: Das große Explorer-Icon (256 px) aus der "Jumbo"-Icon-Liste von Windows.
unsafe fn hole_explorer_icon(pfad: &str) -> Option<HICON> {
    let pfad_w = breit(pfad);

    // a) Welche Nummer hat das Icon dieser Datei in der Icon-Liste von Windows?
    let mut info: SHFILEINFOW = std::mem::zeroed();
    let ok = if pfad.to_lowercase().starts_with("shell:") {
        // Store-Apps ("shell:AppsFolder\...") sind keine echten Dateien. Windows kann sie aber
        // in eine "Shell-Adresse" (PIDL) übersetzen, und für die gibt's dann das Icon.
        let mut adresse: *mut ITEMIDLIST = null_mut();
        if SHParseDisplayName(pfad_w.as_ptr(), null_mut(), &mut adresse, 0, null_mut()) < 0 || adresse.is_null() {
            return None;
        }
        let ok = SHGetFileInfoW(
            adresse as *const u16,
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        ILFree(adresse);
        ok
    } else {
        SHGetFileInfoW(pfad_w.as_ptr(), 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX)
    };
    if ok == 0 {
        return None;
    }

    // b) Das Icon mit dieser Nummer in groß
    jumbo_icon(info.iIcon)
}

/// Icon Nummer `nummer` aus der "Jumbo"-Icon-Liste von Windows (256 px).
unsafe fn jumbo_icon(nummer: i32) -> Option<HICON> {
    // Die Jumbo-Liste ist ein "COM-Objekt": ein Windows-Baustein mit einer Tabelle von
    // Funktionen. Wir rufen die Funktionen direkt über ihre Nummer auf.
    const IID_IIMAGELIST: GUID = GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950);
    let mut liste: *mut c_void = null_mut();
    if SHGetImageList(SHIL_JUMBO as i32, &IID_IIMAGELIST, &mut liste) < 0 || liste.is_null() {
        return None;
    }
    let tabelle = *(liste as *const *const usize);

    // Funktion Nr. 10 = GetIcon(Nummer, Flags, Ergebnis)
    type GetIcon = unsafe extern "system" fn(*mut c_void, i32, u32, *mut HICON) -> i32;
    let get_icon: GetIcon = std::mem::transmute(*tabelle.add(10));
    let mut handle: HICON = null_mut();
    let ergebnis = get_icon(liste, nummer, 0x1 /* ILD_TRANSPARENT */, &mut handle);

    // Funktion Nr. 2 = Release (Objekt wieder freigeben)
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    let release: Release = std::mem::transmute(*tabelle.add(2));
    release(liste);

    if ergebnis >= 0 && !handle.is_null() {
        Some(handle)
    } else {
        None
    }
}

/// Verkleinert ein Icon sauber auf `ziel` × `ziel` Pixel ("Flächen-Mittelung").
/// Jeder neue Pixel mischt genau die Fläche der alten Pixel, die er abdeckt — auch anteilig.
/// So bleibt das Bild bei JEDEM Verhältnis sauber (auch bei 70 → 67 px).
pub fn verkleinern(icon: &Icon, ziel: i32) -> Icon {
    if ziel <= 0 || (icon.breite <= ziel && icon.hoehe <= ziel) {
        return icon.clone(); // schon klein genug
    }
    let (qb, qh) = (icon.breite as usize, icon.hoehe as usize);
    let z = ziel as usize;
    let spalten = anteile(qb, z);
    let zeilen = anteile(qh, z);

    // 1) waagrecht verkleinern: qh Zeilen × z Spalten (Kommazahlen, 4 Kanäle)
    let mut zwischen = vec![[0f32; 4]; qh * z];
    for y in 0..qh {
        for (x, anteil) in spalten.iter().enumerate() {
            let mut summe = [0f32; 4];
            for &(qx, gewicht) in anteil {
                let p = icon.pixel[y * qb + qx];
                for (k, v) in [24, 16, 8, 0].iter().enumerate() {
                    summe[k] += ((p >> v) & 255) as f32 * gewicht;
                }
            }
            zwischen[y * z + x] = summe;
        }
    }

    // 2) senkrecht verkleinern: z × z
    let mut pixel = vec![0u32; z * z];
    for (y, anteil) in zeilen.iter().enumerate() {
        for x in 0..z {
            let mut summe = [0f32; 4];
            for &(qy, gewicht) in anteil {
                let w = zwischen[qy * z + x];
                for k in 0..4 {
                    summe[k] += w[k] * gewicht;
                }
            }
            let k = |v: f32| v.round().clamp(0.0, 255.0) as u32;
            pixel[y * z + x] = k(summe[0]) << 24 | k(summe[1]) << 16 | k(summe[2]) << 8 | k(summe[3]);
        }
    }
    Icon { breite: ziel, hoehe: ziel, pixel }
}

/// Graue Kachel für gelöschte Programme, von denen es kein Icon mehr gibt
pub fn platzhalter() -> Icon {
    Icon { breite: 64, hoehe: 64, pixel: vec![0xFF78_7882; 64 * 64] }
}

/// Lässt ein Icon nach rechts oben in Pixel zerfallen und setzt ein Warndreieck in die Ecke — so
/// sieht man: Das Programm ist gelöscht.
/// Immer dasselbe Muster, damit das Icon nicht bei jedem Neuladen anders aussieht.
pub fn zerfallen(icon: &Icon) -> Icon {
    const N: usize = 8; // Kästchen pro Seite
    let (b, h) = (icon.breite as usize, icon.hoehe as usize);
    let mut pixel = vec![0u32; b * h];
    let mut fliegen = Vec::new();
    for y in 0..N {
        for x in 0..N {
            let zufall = ((x * 37 + y * 59 + x * y * 13) % 17) as f32 / 17.0;
            let t = (x + N - 1 - y) as f32 / (2 * N - 2) as f32; // 0 = links unten, 1 = rechts oben
            let (x0, x1, y0, y1) = (x * b / N, (x + 1) * b / N, y * h / N, (y + 1) * h / N);
            if zufall > t * 1.75 - 0.5 {
                for zeile in y0..y1 {
                    pixel[zeile * b + x0..zeile * b + x1].copy_from_slice(&icon.pixel[zeile * b + x0..zeile * b + x1]);
                }
            } else if zufall > t * 1.2 - 0.62 && x1 > x0 && y1 > y0 {
                fliegen.push((t, x0, x1, y0, y1));
            }
        }
    }
    // Lose Stückchen: kleiner, blasser und ein Stück weggeflogen, in der Durchschnittsfarbe des Kästchens
    for (t, x0, x1, y0, y1) in fliegen {
        let mut summe = [0u32; 4];
        for zeile in y0..y1 {
            for p in &icon.pixel[zeile * b + x0..zeile * b + x1] {
                for (k, s) in summe.iter_mut().enumerate() {
                    *s += (p >> (24 - 8 * k)) & 255;
                }
            }
        }
        let anzahl = ((x1 - x0) * (y1 - y0)) as f32;
        let farbe = summe.map(|s| s as f32 / anzahl * (1.05 - t * 0.65).min(1.0));
        let (dx, dy) = ((t * 0.14 * b as f32) as usize, (t * 0.14 * h as f32) as usize);
        let (seite_x, seite_y) = (((x1 - x0) * 5 / 8).max(1), ((y1 - y0) * 5 / 8).max(1));
        for zeile in y0..y0 + seite_y {
            let Some(zeile) = zeile.checked_sub(dy) else { continue };
            for spalte in (x0 + dx..x0 + dx + seite_x).filter(|&s| s < b) {
                let unten = pixel[zeile * b + spalte];
                let rest = 1.0 - farbe[0] / 255.0;
                pixel[zeile * b + spalte] = (0..4).fold(0, |p, k| {
                    let alt = ((unten >> (24 - 8 * k)) & 255) as f32;
                    p << 8 | (farbe[k] + alt * rest).round().min(255.0) as u32
                });
            }
        }
    }
    warndreieck(&mut pixel, b, h);
    Icon { breite: icon.breite, hoehe: icon.hoehe, pixel }
}

/// Gelbes Warndreieck mit dunklem Rand unten rechts ins Bild malen (Maße für ein 64er-Icon)
fn warndreieck(pixel: &mut [u32], b: usize, h: usize) {
    const GELB: u32 = 0xFFC02E;
    const DUNKEL: u32 = 0x1C2130;
    let s = b.min(h) as f32 / 64.0;
    for (i, p) in pixel.iter_mut().enumerate() {
        let x = ((i % b) as f32 + 0.5 - b as f32) / s + 64.0;
        let y = ((i / b) as f32 + 0.5 - h as f32) / s + 64.0;
        let form = crate::player::abstand_dreieck((x, y), (48.5, 40.5), (59.0, 59.0), (38.0, 59.0));
        let strich = (x - 48.5).hypot(y - y.clamp(47.0, 52.0)) - 1.6;
        let punkt = (x - 48.5).hypot(y - 57.0) - 1.8;
        for (abstand, farbe) in [(form - 4.6, DUNKEL), (form - 2.2, GELB), (strich.min(punkt), DUNKEL)] {
            let deckung = (0.5 - abstand * s).clamp(0.0, 1.0); // weiche Kante
            if deckung > 0.0 {
                *p = (0..4).fold(0, |neu, k| {
                    let v = |c: u32| ((c >> (24 - 8 * k)) & 255) as f32;
                    neu << 8 | (v(farbe | 0xFF00_0000) * deckung + v(*p) * (1.0 - deckung)).round() as u32
                });
            }
        }
    }
}

/// Für jeden Ziel-Pixel: welche Quell-Pixel gehören dazu und mit welchem Anteil?
/// (Die Anteile eines Ziel-Pixels ergeben zusammen genau 1.)
fn anteile(quelle: usize, ziel: usize) -> Vec<Vec<(usize, f32)>> {
    let faktor = quelle as f32 / ziel as f32;
    (0..ziel)
        .map(|d| {
            let anfang = d as f32 * faktor;
            let ende = ((d + 1) as f32 * faktor).min(quelle as f32);
            let mut liste = Vec::new();
            let mut q = anfang.floor() as usize;
            while (q as f32) < ende && q < quelle {
                let ueberlappung = (ende.min(q as f32 + 1.0) - anfang.max(q as f32)).max(0.0);
                if ueberlappung > 0.0 {
                    liste.push((q, ueberlappung / faktor.max(1.0)));
                }
                q += 1;
            }
            liste
        })
        .collect()
}

/// Manche Programme haben nur ein kleines Icon (z. B. 32 px). In der 256-px-Liste sitzt das
/// dann winzig in der Ecke. Hier schneiden wir den leeren Rand weg.
fn zuschneiden(icon: Icon) -> Icon {
    // Bereich finden, in dem überhaupt etwas sichtbar ist
    let (mut links, mut oben, mut rechts, mut unten) = (icon.breite, icon.hoehe, -1, -1);
    for y in 0..icon.hoehe {
        for x in 0..icon.breite {
            if icon.pixel[(y * icon.breite + x) as usize] >> 24 > 8 {
                links = links.min(x);
                oben = oben.min(y);
                rechts = rechts.max(x);
                unten = unten.max(y);
            }
        }
    }
    if rechts < 0 {
        return icon; // komplett durchsichtig → so lassen
    }

    // Nur zuschneiden, wenn der Inhalt höchstens halb so groß ist wie das Bild
    let inhalt = (rechts - links + 1).max(unten - oben + 1);
    if inhalt * 2 > icon.breite {
        return icon;
    }

    // Quadratischen Ausschnitt um den Inhalt nehmen
    let start_x = (links + rechts + 1 - inhalt) / 2;
    let start_y = (oben + unten + 1 - inhalt) / 2;
    let mut pixel = vec![0u32; (inhalt * inhalt) as usize];
    for y in 0..inhalt {
        for x in 0..inhalt {
            let (qx, qy) = (start_x + x, start_y + y);
            if qx >= 0 && qy >= 0 && qx < icon.breite && qy < icon.hoehe {
                pixel[(y * inhalt + x) as usize] = icon.pixel[(qy * icon.breite + qx) as usize];
            }
        }
    }
    Icon { breite: inhalt, hoehe: inhalt, pixel }
}

/// Weg 2: Icon in Wunschgröße direkt aus der Datei holen (scharf, auch bei 48/64 px)
unsafe fn hole_grosses_icon(pfad: &str, groesse: i32) -> Option<HICON> {
    let pfad_w = breit(pfad);

    // Windows fragen, in welcher Datei und an welcher Stelle das Icon liegt
    let mut info: SHFILEINFOW = std::mem::zeroed();
    let ok =
        SHGetFileInfoW(pfad_w.as_ptr(), 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICONLOCATION);

    // Icon-Datei auslesen (leer = die Datei selbst)
    let (icon_datei, nummer) = if ok != 0 && info.szDisplayName[0] != 0 {
        (info.szDisplayName.to_vec(), info.iIcon)
    } else {
        (pfad_w.clone(), 0)
    };

    let mut handle: HICON = null_mut();
    let anzahl = PrivateExtractIconsW(icon_datei.as_ptr(), nummer, groesse, groesse, &mut handle, null_mut(), 1, 0);
    if anzahl >= 1 && anzahl != u32::MAX && !handle.is_null() {
        Some(handle)
    } else {
        None
    }
}

/// Weg 3 (Notlösung): das normale Explorer-Icon (32 px)
unsafe fn hole_standard_icon(pfad: &str) -> Option<HICON> {
    let pfad_w = breit(pfad);
    let mut info: SHFILEINFOW = std::mem::zeroed();
    let ok = SHGetFileInfoW(
        pfad_w.as_ptr(),
        0,
        &mut info,
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if ok != 0 && !info.hIcon.is_null() {
        Some(info.hIcon)
    } else {
        None
    }
}

/// Liest die Pixel eines Windows-Icons aus.
unsafe fn icon_zu_pixel(handle: HICON) -> Option<Icon> {
    let mut info: ICONINFO = std::mem::zeroed();
    if GetIconInfo(handle, &mut info) == 0 {
        return None;
    }

    let ergebnis = (|| {
        if info.hbmColor.is_null() {
            return None; // uraltes Schwarz-Weiß-Icon → ignorieren
        }

        // Größe des Icon-Bilds herausfinden
        let mut bild: BITMAP = std::mem::zeroed();
        GetObjectW(info.hbmColor, std::mem::size_of::<BITMAP>() as i32, &mut bild as *mut _ as *mut _);
        let (b, h) = (bild.bmWidth, bild.bmHeight);
        if b <= 0 || h <= 0 {
            return None;
        }

        let mut pixel = lies_bitmap(info.hbmColor, b, h)?;

        // Hat das Icon eigene Transparenz? Moderne Icons ja, alte nicht.
        let hat_alpha = pixel.iter().any(|p| p >> 24 != 0);
        if !hat_alpha {
            // Alte Icons: Transparenz steckt in einer separaten "Maske" (weiß = durchsichtig)
            let maske = lies_bitmap(info.hbmMask, b, h)?;
            for (p, m) in pixel.iter_mut().zip(maske.iter()) {
                if m & 0x00FF_FFFF == 0 {
                    *p |= 0xFF00_0000; // sichtbar
                } else {
                    *p = 0; // durchsichtig
                }
            }
        }

        // Farben mit Deckkraft multiplizieren (so will es unser Zeichnen)
        for p in pixel.iter_mut() {
            let a = (*p >> 24) & 255;
            let r = ((*p >> 16) & 255) * a / 255;
            let g = ((*p >> 8) & 255) * a / 255;
            let bl = (*p & 255) * a / 255;
            *p = (a << 24) | (r << 16) | (g << 8) | bl;
        }

        Some(Icon { breite: b, hoehe: h, pixel })
    })();

    // Aufräumen
    if !info.hbmColor.is_null() {
        DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.is_null() {
        DeleteObject(info.hbmMask);
    }
    ergebnis
}

/// Kopiert die Pixel eines Windows-Bilds als 32-Bit-Werte heraus.
pub(crate) unsafe fn lies_bitmap(
    bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    breite: i32,
    hoehe: i32,
) -> Option<Vec<u32>> {
    let mut bild_info: BITMAPINFO = std::mem::zeroed();
    bild_info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: breite,
        biHeight: -hoehe, // Zeile 0 oben
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    let mut pixel = vec![0u32; (breite * hoehe) as usize];
    let dc = GetDC(null_mut());
    let zeilen = GetDIBits(dc, bitmap, 0, hoehe as u32, pixel.as_mut_ptr() as *mut _, &mut bild_info, DIB_RGB_COLORS);
    ReleaseDC(null_mut(), dc);

    if zeilen == 0 {
        None
    } else {
        Some(pixel)
    }
}

// ── Papierkorb ──────────────────────────────────────────────

/// Zuletzt gesehener Stand des Papierkorbs: 0 = noch nie nachgesehen, 1 = leer, 2 = voll.
/// Nachsehen kann bei vollem Papierkorb dauern — darum fragt das Icon nur diesen Stand ab
/// (wichtig, weil Icons z. B. beim Ziehen eines Reglers oft neu skaliert werden).
static PAPIERKORB_STAND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Liegt etwas im Papierkorb? (alle Laufwerke zusammen) — fragt Windows jedes Mal frisch.
pub fn papierkorb_voll() -> bool {
    use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let voll = unsafe {
        let mut info: SHQUERYRBINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        SHQueryRecycleBinW(std::ptr::null(), &mut info) >= 0 && info.i64NumItems > 0
    };
    PAPIERKORB_STAND.store(if voll { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
    voll
}

/// Das Papierkorb-Icon von Windows — leer oder voll, je nachdem, was gerade drin ist
fn papierkorb_icon() -> Option<Icon> {
    use windows_sys::Win32::UI::Shell::{
        SHGetStockIconInfo, SHGSI_ICON, SHGSI_LARGEICON, SHGSI_SYSICONINDEX, SHSTOCKICONINFO, SIID_RECYCLER,
        SIID_RECYCLERFULL,
    };
    let voll = match PAPIERKORB_STAND.load(std::sync::atomic::Ordering::Relaxed) {
        0 => papierkorb_voll(),
        stand => stand == 2,
    };
    let art = if voll { SIID_RECYCLERFULL } else { SIID_RECYCLER };
    NEU_GELADEN.store(true, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let mut info: SHSTOCKICONINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHSTOCKICONINFO>() as u32;
        // Am liebsten groß (256 px) über die Nummer in der Icon-Liste, sonst das 32-px-Icon
        let handle = if SHGetStockIconInfo(art, SHGSI_SYSICONINDEX, &mut info) >= 0 {
            jumbo_icon(info.iSysImageIndex)
        } else {
            None
        }
        .or_else(|| {
            let mut info: SHSTOCKICONINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHSTOCKICONINFO>() as u32;
            (SHGetStockIconInfo(art, SHGSI_ICON | SHGSI_LARGEICON, &mut info) >= 0 && !info.hIcon.is_null())
                .then_some(info.hIcon)
        })?;
        let icon = icon_zu_pixel(handle);
        DestroyIcon(handle);
        icon.map(zuschneiden).map(|i| verkleinern(&i, CACHE_GROESSE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zerfallenes_icon() {
        for (breite, hoehe) in [(192, 192), (32, 32), (100, 60), (5, 5), (1, 1)] {
            let ganz = Icon { breite, hoehe, pixel: vec![0xFF20_80E0; (breite * hoehe) as usize] };
            let z = zerfallen(&ganz);
            assert_eq!((z.breite, z.hoehe, z.pixel.len()), (breite, hoehe, ganz.pixel.len()));
            // vormultipliziert: keine Farbe über der Deckkraft (sonst leuchten Ränder)
            assert!(z.pixel.iter().all(|p| (0..3).all(|k| (p >> (8 * k)) & 255 <= p >> 24)));
        }
        let z = zerfallen(&platzhalter());
        let sichtbar = z.pixel.iter().filter(|p| **p != 0).count() as f32 / z.pixel.len() as f32;
        assert!((0.5..0.95).contains(&sichtbar), "{sichtbar}");
        assert_eq!(z.pixel[63 * 64], 0xFF78_7882, "links unten bleibt heil");
        assert_eq!(z.pixel[56 * 64 + 42], 0xFFFF_C02E, "Warndreieck rechts unten");
    }

    /// Vorschau: ICONS=<Ordner mit .icon-Dateien> AUS=<Datei>.ppm
    #[test]
    #[ignore]
    fn zerfallen_vorschau() {
        let mut alle: Vec<_> = std::fs::read_dir(std::env::var("ICONS").unwrap()).unwrap().flatten().collect();
        alle.sort_by_key(|e| e.path());
        let (g, zeile) = (96usize, 12usize);
        let hoehe = alle.len().div_ceil(zeile) * (g + 60);
        let mut bild = vec![[0x36u8, 0x45, 0x6B]; zeile * (g + 8) * hoehe];
        for (n, e) in alle.iter().enumerate() {
            let d = std::fs::read(e.path()).unwrap();
            let zahl = |i: usize| i32::from_le_bytes(d[i..i + 4].try_into().unwrap());
            let pixel = d[12..].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            let z = zerfallen(&Icon { breite: zahl(4), hoehe: zahl(8), pixel });
            for (px, dy) in [(g, 0), (40, g + 6)] {
                let k = verkleinern(&z, px as i32);
                for (i, p) in k.pixel.iter().enumerate() {
                    let (x, y) = (i % k.breite as usize, i / k.breite as usize);
                    let ort = &mut bild[(n / zeile * (g + 60) + dy + y) * zeile * (g + 8) + n % zeile * (g + 8) + x];
                    for (k, o) in ort.iter_mut().enumerate() {
                        *o = (((p >> (16 - 8 * k)) & 255) + *o as u32 * (255 - (p >> 24)) / 255).min(255) as u8;
                    }
                }
            }
        }
        let mut aus = format!("P6\n{} {hoehe}\n255\n", zeile * (g + 8)).into_bytes();
        aus.extend(bild.concat());
        std::fs::write(std::env::var("AUS").unwrap(), aus).unwrap();
    }
}
