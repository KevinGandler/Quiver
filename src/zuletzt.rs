// zuletzt.rs — Zuletzt geöffnete Dateien einer App (fürs Rechtsklick-Menü).
//
// Windows legt für jede geöffnete Datei eine Verknüpfung in "%APPDATA%\Microsoft\Windows\Recent"
// ab ("Bericht.docx.lnk"). Wir nehmen die neuesten davon, deren Dateityp standardmäßig mit dieser
// App geöffnet wird.
// shortcut: nur Dateitypen, für die die App das Standardprogramm ist (Word zeigt .docx, Notepad++
// keine .txt, wenn .txt mit dem Editor verknüpft ist). Genauer ginge es über die Sprunglisten-
// Dateien (AutomaticDestinations), die aber ein eigenes Dateiformat haben.

use crate::laufend::{exe_passt, verknuepfung_aufloesen, Ziel};
use std::collections::HashMap;
use std::path::PathBuf;

/// Bis zu `max` zuletzt geöffnete Dateien der App, neueste zuerst
pub fn dateien(ziel: &Ziel, max: usize) -> Vec<PathBuf> {
    let Ziel::Exe(exe) = ziel else { return Vec::new() };
    let Some(ordner) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Recent")) else {
        return Vec::new();
    };
    let Ok(liste) = std::fs::read_dir(ordner) else { return Vec::new() };
    let mut lnks: Vec<(std::time::SystemTime, PathBuf)> =
        liste.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    lnks.sort_by(|a, b| b.0.cmp(&a.0));
    let namen: Vec<String> = lnks.iter().map(|(_, p)| p.to_string_lossy().into_owned()).collect();
    passende(&namen, exe, max, standardprogramm, |lnk| verknuepfung_aufloesen(lnk).map(PathBuf::from))
}

/// Kern ohne Windows: Dateityp steht schon im Namen der Verknüpfung, so lösen wir nur die passenden auf
fn passende(
    lnks: &[String],
    exe: &str,
    max: usize,
    programm_fuer: impl Fn(&str) -> Option<String>,
    aufloesen: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut programme: HashMap<String, bool> = HashMap::new();
    let mut ergebnis: Vec<PathBuf> = Vec::new();
    for lnk in lnks {
        let Some(endung) = endung(lnk) else { continue };
        let passt = *programme
            .entry(endung.clone())
            .or_insert_with(|| programm_fuer(&endung).is_some_and(|p| exe_passt(exe, &p.to_lowercase())));
        if !passt {
            continue;
        }
        if let Some(datei) = aufloesen(lnk).filter(|d| d.is_file() && !ergebnis.contains(d)) {
            ergebnis.push(datei);
            if ergebnis.len() >= max {
                break;
            }
        }
    }
    ergebnis
}

/// "C:\…\Recent\Bericht.final.docx.lnk" → ".docx"
fn endung(lnk: &str) -> Option<String> {
    let name = lnk.rsplit('\\').next()?.to_lowercase();
    let name = name.strip_suffix(".lnk")?;
    let (_, endung) = name.rsplit_once('.')?;
    (!endung.is_empty() && !endung.contains(' ')).then(|| format!(".{endung}"))
}

/// Mit welcher EXE öffnet Windows diesen Dateityp?
fn standardprogramm(endung: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_EXECUTABLE};
    let endung_w: Vec<u16> = endung.encode_utf16().chain(std::iter::once(0)).collect();
    let mut puffer = [0u16; 520];
    let mut laenge = puffer.len() as u32;
    let ok = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            ASSOCSTR_EXECUTABLE,
            endung_w.as_ptr(),
            std::ptr::null(),
            puffer.as_mut_ptr(),
            &mut laenge,
        )
    };
    let text = String::from_utf16_lossy(&puffer[..puffer.iter().position(|&z| z == 0).unwrap_or(0)]);
    (ok >= 0 && !text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_dateien_der_app() {
        let dir = std::env::temp_dir().join("quiver_zuletzt_test");
        std::fs::create_dir_all(&dir).unwrap();
        let datei = |n: &str| {
            let p = dir.join(n);
            std::fs::write(&p, "x").unwrap();
            p
        };
        let (a, b) = (datei("a.docx"), datei("b.txt"));
        let lnks = [r"r\a.docx.lnk", r"r\b.txt.lnk", r"r\ordner.lnk", r"r\weg.docx.lnk"].map(String::from);
        let word = r"c:\office\winword.exe";
        let gefunden = passende(
            &lnks,
            word,
            5,
            |e| (e == ".docx").then(|| word.to_uppercase()),
            |l| match l {
                r"r\a.docx.lnk" => Some(a.clone()),
                r"r\b.txt.lnk" => Some(b.clone()),
                _ => Some(dir.join("gibts-nicht.docx")),
            },
        );
        assert_eq!(gefunden, vec![a]);
        assert_eq!(endung(r"c:\x\Bericht.final.DOCX.lnk").as_deref(), Some(".docx"));
        assert_eq!(endung(r"c:\x\Downloads.lnk"), None);
    }
}
