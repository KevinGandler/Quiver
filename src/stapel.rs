// stapel.rs — Ordner-Stapel: Klick auf einen Ordner im Dock zeigt seinen Inhalt als Raster.
//
// Funktioniert wie das Menü (menue.rs): ein eigenes, durchsichtiges Fenster im Look des Docks.
// `zeigen()` wartet, bis etwas angeklickt oder der Stapel geschlossen wurde, und gibt den
// Pfad zurück, der geöffnet werden soll (None = nichts).
//
// Aufbau:   [ Ordnername                ]
//           [ Icon  Icon  Icon  Icon     ]   ← Raster, höchstens 5 Spalten
//           [ Icon  Icon  ...            ]
//           [ Im Explorer öffnen         ]

use crate::config::Kante;
use crate::dock::Stil;
use crate::icons::{self, Icon};
use crate::lage;
use crate::render::{Farbe, Leinwand, Rechteck};
use crate::schrift::{self, TextMaske};
use crate::sprache::{tr, trf};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Höchstens so viele Einträge zeigen (der Rest: "Im Explorer öffnen")
const MAX_EINTRAEGE: usize = 25;
const TIMER_EINBLENDEN: usize = 1;

/// Was im Stapel gewählt wurde
pub enum Wahl {
    Oeffnen(PathBuf), // Linksklick (oder "Im Explorer öffnen")
    Menue(PathBuf),   // Rechtsklick auf eine Datei → Kontextmenü
}

/// Ein Eintrag im Raster
struct Zelle {
    pfad: PathBuf,
    icon: Option<Icon>,
    text: TextMaske,
    rect: Rechteck, // Lage im Fenster
}

struct Stapel {
    fenster: HWND,
    zellen: Vec<Zelle>,
    titel: TextMaske,
    fuss_text: TextMaske,
    fuss: Rechteck, // Zeile "Im Explorer öffnen"
    ordner: PathBuf,
    breite: i32,
    hoehe: i32,
    ziel: (i32, i32),     // Endposition
    richtung: (f32, f32), // von wo es reingleitet
    s: f32,
    schild: Farbe,
    akzent: Farbe,
    schrift: Farbe,
    hover: Option<usize>, // Zelle; usize::MAX = Fußzeile
    deck: f32,
    ergebnis: Option<Option<Wahl>>,
    menue_offen: bool, // Datei-Menü ist gerade offen
    dc: HDC,
    bild: HBITMAP,
    altes: HGDIOBJ,
    pixel: *mut u32,
}

thread_local! {
    static STAPEL: RefCell<Option<Stapel>> = const { RefCell::new(None) };
    /// Icons des zuletzt geöffneten Ordners (Pfad, Größe, Icons). Icons laden ist der langsamste
    /// Teil — so geht derselbe Ordner beim zweiten Mal sofort auf. Nur EIN Ordner wird gemerkt,
    /// damit der Speicher klein bleibt.
    static ICON_SPEICHER: RefCell<Option<(PathBuf, i32, Vec<(PathBuf, Option<Icon>)>)>> = const { RefCell::new(None) };
}

/// Icon für einen Eintrag: aus dem Speicher (falls derselbe Ordner schon mal offen war) oder neu laden
fn icon_fuer(alte: &[(PathBuf, Option<Icon>)], pfad: &std::path::Path, groesse: i32) -> Option<Icon> {
    if let Some((_, icon)) = alte.iter().find(|(p, _)| p == pfad) {
        return icon.clone();
    }
    icons::lade_icon(&pfad.to_string_lossy()).map(|g| icons::verkleinern(&g, groesse))
}

fn mit_stapel<T>(f: impl FnOnce(&mut Stapel) -> T) -> Option<T> {
    STAPEL.with(|m| m.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Ordnerinhalt lesen: versteckte Dateien weg, Ordner zuerst, dann nach Name.
fn inhalt(ordner: &std::path::Path) -> (Vec<PathBuf>, usize) {
    use windows_sys::Win32::Storage::FileSystem::GetFileAttributesW;
    let attribute = |p: &std::path::Path| {
        let breit: Vec<u16> = p.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { GetFileAttributesW(breit.as_ptr()) }
    };
    let mut liste: Vec<(bool, String, PathBuf)> = std::fs::read_dir(ordner)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| {
                    // 0x2 = versteckt, 0x4 = Systemdatei (z. B. desktop.ini)
                    let a = attribute(&e.path());
                    a != u32::MAX && a & 0x6 == 0
                })
                .map(|e| {
                    let pfad = e.path();
                    (!pfad.is_dir(), e.file_name().to_string_lossy().to_lowercase(), pfad)
                })
                .collect()
        })
        .unwrap_or_default();
    liste.sort();
    let gesamt = liste.len();
    (liste.into_iter().take(MAX_EINTRAEGE).map(|(_, _, p)| p).collect(), gesamt)
}

/// Anzeigename: Verknüpfungen ohne ".lnk"/".url" (wie im Explorer)
fn anzeigename(pfad: &std::path::Path) -> String {
    let name = pfad.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let klein = name.to_lowercase();
    if klein.ends_with(".lnk") || klein.ends_with(".url") {
        name[..name.len() - 4].to_string()
    } else {
        name
    }
}

/// Text als Maske, notfalls mit "…" gekürzt, damit er in `max_breite` passt
fn kurzer_text(text: &str, groesse: f32, gewicht: i32, max_breite: i32) -> TextMaske {
    let mut m = schrift::maske(text, groesse, gewicht);
    let mut zeichen: Vec<char> = text.chars().collect();
    while m.breite > max_breite && zeichen.len() > 1 {
        // grob kürzen (nicht Zeichen für Zeichen — das wäre bei langen Namen langsam)
        let neu = ((zeichen.len() as f32 * max_breite as f32 / m.breite as f32) as usize).min(zeichen.len() - 1).max(1);
        zeichen.truncate(neu);
        let gekuerzt: String = zeichen.iter().collect::<String>().trim_end().to_string() + "…";
        m = schrift::maske(&gekuerzt, groesse, gewicht);
    }
    m
}

/// Stapel neben dem Icon `anker` (Bildschirm-Koordinaten) zeigen und auf einen Klick warten.
/// `menue`: Rechtsklick auf eine Datei — zeigt das Datei-Menü, während der Stapel offen bleibt.
/// Gibt `true` zurück, wenn abgebrochen wurde (Stapel bleibt dann offen).
pub fn zeigen(
    stil: &Stil,
    anker: Rechteck,
    kante: Kante,
    ordner: &str,
    menue: &mut dyn FnMut(&str) -> bool,
) -> Option<Wahl> {
    let ordner = PathBuf::from(ordner);
    let s = lage::skalierung();
    let (eintraege, gesamt) = inhalt(&ordner);

    // ── Maße ──
    let n = eintraege.len();
    let spalten = if n <= 5 { n.max(1) } else { ((n as f32).sqrt().ceil() as usize).clamp(3, 5) };
    let reihen = n.div_ceil(spalten).max(if n == 0 { 0 } else { 1 });
    let (zelle_b, zelle_h, icon_px) = (92.0 * s, 92.0 * s, (48.0 * s).round());
    let rand = 10.0 * s;
    let titel_h = 34.0 * s;
    let fuss_h = 34.0 * s;
    let leer_h = if n == 0 { 40.0 * s } else { 0.0 };
    let breite = (2.0 * rand + spalten as f32 * zelle_b).max(240.0 * s).ceil() as i32;
    let hoehe = (2.0 * rand + titel_h + reihen as f32 * zelle_h + leer_h + fuss_h + 4.0 * s).ceil() as i32;
    let raster_x = (breite as f32 - spalten as f32 * zelle_b) / 2.0;

    // ── Inhalt vorbereiten (Icons laden, Texte rendern) ──
    let alte: Vec<(PathBuf, Option<Icon>)> = ICON_SPEICHER
        .with(|sp| sp.borrow_mut().take())
        .filter(|(o, g, _)| *o == ordner && *g == icon_px as i32)
        .map(|(_, _, liste)| liste)
        .unwrap_or_default();
    let zellen: Vec<Zelle> = eintraege
        .into_iter()
        .enumerate()
        .map(|(i, pfad)| {
            let (sp, re) = ((i % spalten) as f32, (i / spalten) as f32);
            let rect =
                Rechteck { x: raster_x + sp * zelle_b, y: rand + titel_h + re * zelle_h, b: zelle_b, h: zelle_h };
            let icon = icon_fuer(&alte, &pfad, icon_px as i32);
            let text = kurzer_text(&anzeigename(&pfad), 12.0 * s, 400, (zelle_b - 10.0 * s) as i32);
            Zelle { pfad, icon, text, rect }
        })
        .collect();
    drop(alte);
    ICON_SPEICHER.with(|sp| {
        *sp.borrow_mut() =
            Some((ordner.clone(), icon_px as i32, zellen.iter().map(|z| (z.pfad.clone(), z.icon.clone())).collect()));
    });
    let ordner_name = ordner
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| ordner.to_string_lossy().to_string());
    let titel = kurzer_text(&ordner_name, 14.0 * s, 600, breite - (2.0 * rand + 12.0 * s) as i32);
    let fuss_wort = if gesamt > n {
        trf("Alle {anzahl} im Explorer öffnen", &[("anzahl", &gesamt)])
    } else {
        tr("Im Explorer öffnen").to_string()
    };
    let fuss_text = schrift::maske(&fuss_wort, 13.0 * s, 400);
    let fuss = Rechteck { x: rand, y: hoehe as f32 - rand - fuss_h, b: breite as f32 - 2.0 * rand, h: fuss_h };

    // ── Position: auf der Innenseite des Docks, über/neben dem Icon ──
    let abstand = 10.0 * s;
    let (mx, my) = (anker.x + anker.b / 2.0, anker.y + anker.h / 2.0);
    let (bf, hf) = (breite as f32, hoehe as f32);
    let (x, y, richtung) = match kante {
        Kante::Unten => (mx - bf / 2.0, anker.y - abstand - hf, (0.0, 1.0)),
        Kante::Oben => (mx - bf / 2.0, anker.y + anker.h + abstand, (0.0, -1.0)),
        Kante::Links => (anker.x + anker.b + abstand, my - hf / 2.0, (-1.0, 0.0)),
        Kante::Rechts => (anker.x - abstand - bf, my - hf / 2.0, (1.0, 0.0)),
    };
    let b = lage::bildschirm_bei_maus().arbeit;
    let x = (x as i32).clamp(b.left + 4, (b.right - breite - 4).max(b.left));
    let y = (y as i32).clamp(b.top + 4, (b.bottom - hoehe - 4).max(b.top));

    unsafe {
        let mut klasse: WNDCLASSW = std::mem::zeroed();
        klasse.lpfnWndProc = Some(stapel_ereignis);
        klasse.hInstance = GetModuleHandleW(null());
        klasse.lpszClassName = w!("QuiverStapel");
        klasse.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&klasse);

        let fenster = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("QuiverStapel"),
            w!("Quiver Stapel"),
            WS_POPUP,
            x,
            y,
            breite,
            hoehe,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if fenster.is_null() {
            return None;
        }

        // Mal-Puffer
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: breite,
            biHeight: -hoehe,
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
            DestroyWindow(fenster);
            return None;
        }
        let altes = SelectObject(dc, bild);

        STAPEL.with(|m| {
            *m.borrow_mut() = Some(Stapel {
                fenster,
                zellen,
                titel,
                fuss_text,
                fuss,
                ordner,
                breite,
                hoehe,
                ziel: (x, y),
                richtung,
                s,
                schild: Farbe { a: stil.schild.a.max(242), ..stil.schild },
                akzent: stil.akzent,
                schrift: stil.schrift,
                hover: None,
                deck: 0.0,
                ergebnis: None,
                menue_offen: false,
                dc,
                bild,
                altes,
                pixel: zeiger as *mut u32,
            })
        });
        mit_stapel(malen);

        ShowWindow(fenster, SW_SHOWNOACTIVATE);
        SetForegroundWindow(fenster);
        SetCapture(fenster);
        SetTimer(fenster, TIMER_EINBLENDEN, 10, None);

        // Warten, bis etwas gewählt wurde
        let mut nachricht: MSG = std::mem::zeroed();
        loop {
            // Rechtsklick auf eine Datei: Menü zeigen, der Stapel bleibt dahinter sichtbar
            if let Some(Some(Some(Some(Wahl::Menue(pfad))))) =
                mit_stapel(|m| matches!(m.ergebnis, Some(Some(Wahl::Menue(_)))).then(|| m.ergebnis.take()))
            {
                mit_stapel(|m| m.menue_offen = true);
                let abgebrochen = menue(&pfad.to_string_lossy());
                mit_stapel(|m| {
                    m.menue_offen = false;
                    if !abgebrochen {
                        m.ergebnis = Some(None); // Aktion gewählt → Stapel zu
                    }
                });
                if abgebrochen {
                    SetForegroundWindow(fenster);
                    SetCapture(fenster);
                }
                continue;
            }
            if mit_stapel(|m| m.ergebnis.is_some()).unwrap_or(true) {
                break;
            }
            if GetMessageW(&mut nachricht, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0);
                break;
            }
            TranslateMessage(&nachricht);
            DispatchMessageW(&nachricht);
        }

        STAPEL.with(|m| m.borrow_mut().take()).and_then(|m| {
            ReleaseCapture();
            KillTimer(m.fenster, TIMER_EINBLENDEN);
            DestroyWindow(m.fenster);
            SelectObject(m.dc, m.altes);
            DeleteObject(m.bild);
            DeleteDC(m.dc);
            m.ergebnis.flatten()
        })
    }
}

/// Malt den Stapel und zeigt ihn an
fn malen(m: &mut Stapel) {
    let s = m.s;
    let pixel = unsafe { std::slice::from_raw_parts_mut(m.pixel, (m.breite * m.hoehe) as usize) };
    {
        let mut l = Leinwand { pixel: &mut *pixel, breite: m.breite, hoehe: m.hoehe };
        l.leeren_bis(m.breite, m.hoehe);
        let ganz = Rechteck { x: 0.0, y: 0.0, b: m.breite as f32, h: m.hoehe as f32 };
        l.abgerundet(ganz, 14.0 * s, 1.0 * s, m.schild, Farbe { a: 90, ..m.akzent });

        // Trennlinien unter dem Titel und über der Fußzeile
        let linie = |y: f32| Rechteck { x: 16.0 * s, y, b: m.breite as f32 - 32.0 * s, h: (1.0 * s).max(1.0) };
        l.kachel(linie(10.0 * s + 34.0 * s - 2.0 * s), 0.0, Farbe { a: 45, ..m.schrift }, 1.0);
        l.kachel(linie(m.fuss.y - 2.0 * s), 0.0, Farbe { a: 45, ..m.schrift }, 1.0);

        // Hover
        let hover_farbe = Farbe { a: 55, ..m.akzent };
        match m.hover {
            Some(usize::MAX) => l.kachel(m.fuss.vergroessert(-2.0 * s), 8.0 * s, hover_farbe, 1.0),
            Some(i) => {
                if let Some(z) = m.zellen.get(i) {
                    l.kachel(z.rect.vergroessert(-4.0 * s), 10.0 * s, hover_farbe, 1.0);
                }
            }
            None => {}
        }

        // Icons
        for z in &m.zellen {
            if let Some(icon) = &z.icon {
                let g = (48.0 * s).round();
                let r = Rechteck {
                    x: (z.rect.x + (z.rect.b - g) / 2.0).round(),
                    y: (z.rect.y + 10.0 * s).round(),
                    b: g,
                    h: g,
                };
                l.icon(icon, r, 1.0);
            }
        }
    }

    // Texte
    let farbe = [m.schrift.r as u32, m.schrift.g as u32, m.schrift.b as u32];
    let rand = 10.0 * s;
    m.titel.malen(
        pixel,
        m.breite,
        m.hoehe,
        (rand + 8.0 * s) as i32,
        (rand + (30.0 * s - m.titel.hoehe as f32) / 2.0) as i32,
        farbe,
        1.0,
    );
    for z in &m.zellen {
        let x = (z.rect.x + (z.rect.b - z.text.breite as f32) / 2.0).round() as i32;
        let y = (z.rect.y + 64.0 * s).round() as i32;
        z.text.malen(pixel, m.breite, m.hoehe, x, y, farbe, 0.9);
    }
    if m.zellen.is_empty() {
        let leer = schrift::maske(tr("Der Ordner ist leer"), 13.0 * s, 400);
        let x = ((m.breite - leer.breite) / 2) as i32;
        leer.malen(pixel, m.breite, m.hoehe, x, (rand + 34.0 * s + 10.0 * s) as i32, farbe, 0.6);
    }
    let fy = (m.fuss.y + (m.fuss.h - m.fuss_text.hoehe as f32) / 2.0).round() as i32;
    m.fuss_text.malen(pixel, m.breite, m.hoehe, (m.fuss.x + 8.0 * s) as i32, fy, farbe, 1.0);

    anzeigen(m);
}

/// Bild ans Fenster übergeben (Einblenden: Deckkraft + kurzes Hereingleiten)
fn anzeigen(m: &Stapel) {
    let t = m.deck.clamp(0.0, 1.0);
    let weich = 1.0 - (1.0 - t).powi(3); // "ease out": schnell los, sanft ankommen
    let weg = (1.0 - weich) * 14.0 * m.s;
    unsafe {
        let bildschirm = GetDC(null_mut());
        let position = POINT { x: m.ziel.0 + (m.richtung.0 * weg) as i32, y: m.ziel.1 + (m.richtung.1 * weg) as i32 };
        let groesse = SIZE { cx: m.breite, cy: m.hoehe };
        let quelle = POINT { x: 0, y: 0 };
        let mischung = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (weich * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(m.fenster, bildschirm, &position, &groesse, m.dc, &quelle, 0, &mischung, ULW_ALPHA);
        ReleaseDC(null_mut(), bildschirm);
    }
}

/// Was liegt unter (x, y)? Zelle-Nummer, usize::MAX = Fußzeile
fn treffer(m: &Stapel, x: i32, y: i32) -> Option<usize> {
    let (x, y) = (x as f32, y as f32);
    if m.fuss.enthaelt(x, y) {
        return Some(usize::MAX);
    }
    m.zellen.iter().position(|z| z.rect.enthaelt(x, y))
}

unsafe extern "system" fn stapel_ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Mausposition relativ zum Fenster — beim Einblenden ist das Fenster noch leicht verschoben,
    // darum rechnen wir mit der Endposition.
    let maus = || {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        mit_stapel(|m| (p.x - m.ziel.0, p.y - m.ziel.1)).unwrap_or((-1, -1))
    };
    // Während das Datei-Menü offen ist, verliert der Stapel Fokus und Maus — das schließt ihn nicht
    let schliessen = |ergebnis: Option<Wahl>| {
        mit_stapel(|m| {
            if !m.menue_offen {
                m.ergebnis = Some(ergebnis);
            }
        });
    };

    match nachricht {
        WM_MOUSEMOVE => {
            let (x, y) = maus();
            mit_stapel(|m| {
                let neu = treffer(m, x, y);
                if neu != m.hover {
                    m.hover = neu;
                    malen(m);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = maus();
            let gewaehlt = mit_stapel(|m| {
                treffer(m, x, y).map(|i| if i == usize::MAX { m.ordner.clone() } else { m.zellen[i].pfad.clone() })
            })
            .flatten();
            if let Some(pfad) = gewaehlt {
                schliessen(Some(Wahl::Oeffnen(pfad)));
            }
            0
        }
        // Rechtsklick auf eine Datei → Kontextmenü (Löschen, Umbenennen, Eigenschaften …)
        WM_RBUTTONUP => {
            let (x, y) = maus();
            let gewaehlt =
                mit_stapel(|m| treffer(m, x, y).filter(|&i| i != usize::MAX).map(|i| m.zellen[i].pfad.clone()))
                    .flatten();
            if let Some(pfad) = gewaehlt {
                schliessen(Some(Wahl::Menue(pfad)));
            }
            0
        }
        // Klick außerhalb → schließen
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = maus();
            if mit_stapel(|m| x < 0 || y < 0 || x >= m.breite || y >= m.hoehe).unwrap_or(true) {
                schliessen(None);
            }
            0
        }
        WM_KEYDOWN if w as u16 == VK_ESCAPE => {
            schliessen(None);
            0
        }
        WM_ACTIVATE if (w & 0xFFFF) as u32 == WA_INACTIVE => {
            schliessen(None);
            0
        }
        WM_CAPTURECHANGED if l as HWND != fenster => {
            schliessen(None);
            0
        }
        // Einblenden (~120 ms)
        WM_TIMER if w == TIMER_EINBLENDEN => {
            mit_stapel(|m| {
                m.deck = (m.deck + 0.09).min(1.0);
                anzeigen(m);
                if m.deck >= 1.0 {
                    KillTimer(fenster, TIMER_EINBLENDEN);
                }
            });
            0
        }
        _ => DefWindowProcW(fenster, nachricht, w, l),
    }
}
