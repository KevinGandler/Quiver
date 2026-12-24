// dock/sichtbar.rs — Sichtbarkeit: ein-/ausblenden, Fensterebene (Desktop/oben), Vollbild, AppBar.

use super::*;

/// Alle Docks ein- oder ausblenden (Tray)
pub(super) fn alle_umschalten(z: &mut Zustand) {
    z.alle_sichtbar = !z.alle_sichtbar;
    sichtbarkeit_anwenden(z, true);
}

/// Entscheidet für jedes Dock, ob es zu sehen sein soll (eingeschaltet, nicht per Tray
/// versteckt, kein Vollbild) — und blendet es weich ein oder aus.
/// `ploppen`: Icons beim Einblenden aufploppen lassen (nicht nach einem Spiel, das wäre zu viel).
pub(super) fn sichtbarkeit_anwenden(z: &mut Zustand, ploppen: bool) {
    let schirme = lage::bildschirme();
    // Bildschirm abgesteckt? Dann rutscht das Dock auf den Hauptbildschirm — außer dort sitzt an
    // derselben Kante schon ein Dock. Dann wartet es versteckt, bis sein Bildschirm wieder da ist.
    let fehlt = |d: &Dock| !d.bildschirm.is_empty() && !schirme.iter().any(|b| b.name == d.bildschirm);
    let wartet: Vec<bool> = z
        .docks
        .iter()
        .map(|d| {
            fehlt(d)
                && z.docks.iter().any(|o| {
                    o.id != d.id
                        && o.aktiv
                        && o.kante == d.kante
                        && !fehlt(o)
                        && lage::aufloesen(&schirme, &o.bildschirm).name == schirme[0].name
                })
        })
        .collect();
    let einblenden = z.allgemein.animationen.einblenden;
    for (i, dock) in z.docks.iter_mut().enumerate() {
        // Vollbild nur auf DEM Bildschirm, auf dem das Dock sitzt
        let vollbild_hier = z.vollbild.as_ref().is_some_and(|n| lage::aufloesen(&schirme, &dock.bildschirm).name == *n);
        // Für "App per Nummer starten" müssen auch versteckte Docks kurz her
        let soll = dock.aktiv && !wartet[i] && (dock.nummern.is_some() || (z.alle_sichtbar && !vollbild_hier));
        if soll && !dock.zeigen {
            unsafe {
                ShowWindow(dock.fenster, SW_SHOWNOACTIVATE);
            }
            if ploppen {
                aufploppen(dock, &einblenden);
            }
        }
        if !soll && dock.zeigen {
            // Ausblenden: sofort, ohne Animation
            unsafe {
                ShowWindow(dock.fenster, SW_HIDE);
            }
            dock.puffer = None;
            dock.tipp = None;
            dock.sicht = Feder::neu(0.0);
            dock.zeigen = false;
            dock.laeuft = false;
            // Ohne weiteres Dock-Bild merken die Karten sonst nicht, dass es weg ist
            crate::player::nachruecken();
            crate::lautstaerke::wecken();
            continue;
        }
        dock.zeigen = soll;
        if soll {
            dock.wecken();
        }
    }
}

/// Ebene des Dock-Fensters:
///   - Immer oben: über allen Fenstern ("topmost").
///   - Nur Desktop: Das Dock "gehört" zum Desktop (der Desktop ist sein Besitzer). Dadurch liegt
///     es immer direkt über dem Hintergrund, unter allen Programmen — und kommt bei Win+D
///     automatisch mit nach vorne. (So machen es auch Nexus und Rainmeter.)
pub(super) fn ebene_setzen(dock: &Dock) {
    unsafe {
        if dock.nur_desktop && dock.nummern.is_none() {
            SetWindowPos(dock.fenster, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetWindowLongPtrW(dock.fenster, GWLP_HWNDPARENT, desktop_fenster() as isize);
        } else {
            SetWindowLongPtrW(dock.fenster, GWLP_HWNDPARENT, 0);
            SetWindowPos(dock.fenster, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Dock war kurz ganz oben (Nummern) → wieder direkt über den Desktop, also hinter alle Programme.
/// `ebene_setzen` allein reicht dafür nicht: Es bliebe vor den offenen Fenstern liegen.
fn hinter_alle_fenster(dock: &Dock) {
    unsafe {
        let davor = GetWindow(desktop_fenster(), GW_HWNDPREV);
        let ganz_oben = GetWindowLongPtrW(davor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        if !davor.is_null() && davor != dock.fenster && !ganz_oben {
            let nur_ebene = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            SetWindowPos(dock.fenster, davor, 0, 0, 0, 0, nur_ebene);
        }
    }
}

/// "App per Nummer starten": Nummern über den Icons zeigen (`eingabe` = bisher getippt) oder
/// wieder wegnehmen (None). Solange sie da sind, liegen alle Docks vorne — auch versteckte.
pub fn nummern_zeigen(eingabe: Option<&str>) {
    mit_zustand(|z| {
        let umschalten = z.docks.iter().any(|d| d.nummern.is_some()) != eingabe.is_some();
        for dock in z.docks.iter_mut().filter(|d| d.aktiv || d.nummern.is_some()) {
            dock.nummern = eingabe.map(String::from);
            if umschalten && dock.nur_desktop {
                ebene_setzen(dock);
                if eingabe.is_none() {
                    hinter_alle_fenster(dock);
                }
            }
            if dock.zeigen {
                dock.wecken();
            }
        }
        if umschalten {
            sichtbarkeit_anwenden(z, false);
        }
    });
}

/// Das Fenster, das die Desktop-Symbole trägt. Meist "Progman" — manchmal hängen die Symbole
/// aber in einem "WorkerW"-Fenster (z. B. bei Hintergrund-Diashow). Dann nehmen wir das.
pub(super) fn desktop_fenster() -> HWND {
    unsafe {
        let progman = FindWindowW(w!("Progman"), null());
        if !progman.is_null() && !FindWindowExW(progman, null_mut(), w!("SHELLDLL_DefView"), null()).is_null() {
            return progman;
        }
        let mut gefunden: HWND = null_mut();
        let mut worker = FindWindowExW(null_mut(), null_mut(), w!("WorkerW"), null());
        while !worker.is_null() {
            if !FindWindowExW(worker, null_mut(), w!("SHELLDLL_DefView"), null()).is_null() {
                gefunden = worker;
                break;
            }
            worker = FindWindowExW(null_mut(), worker, w!("WorkerW"), null());
        }
        if gefunden.is_null() {
            progman
        } else {
            gefunden
        }
    }
}

/// Nach einem Explorer-Neustart: Der alte Desktop ist weg — und mit ihm alle Fenster, die
/// zu ihm gehörten. Fehlende Dock-Fenster neu anlegen und alle wieder richtig einhängen.
pub(super) fn nach_explorer_neustart(z: &mut Zustand) {
    for dock in z.docks.iter_mut() {
        if dock.fenster.is_null() {
            dock.fenster = unsafe { dock_fenster() };
            dock.puffer = None;
            dock.tipp = None;
            dock.zeigen = false;
            dock.sicht = Feder::neu(0.0);
        }
        if !dock.fenster.is_null() {
            ebene_setzen(dock);
        }
    }
    sichtbarkeit_anwenden(z, true);
}

/// Liegt gerade ein Fenster im Vollbild vorne? Wenn ja: auf welchem Bildschirm (Gerätename)?
pub(super) fn vordergrund_vollbild() -> Option<String> {
    unsafe {
        let vorne = GetForegroundWindow();
        if vorne.is_null() {
            return None;
        }
        let mut klasse = [0u16; 64];
        let n = GetClassNameW(vorne, klasse.as_mut_ptr(), klasse.len() as i32);
        let klasse = String::from_utf16_lossy(&klasse[..n.max(0) as usize]);
        if matches!(klasse.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
            || klasse.starts_with("Quiver")
        {
            return None; // der Desktop / die Taskleiste / Quiver selbst sind kein Vollbild-Programm
        }
        let mut fenster: RECT = std::mem::zeroed();
        GetWindowRect(vorne, &mut fenster);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(
            MonitorFromWindow(vorne, MONITOR_DEFAULTTONEAREST),
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        ) == 0
        {
            return None;
        }
        let m = info.monitorInfo.rcMonitor;
        let voll =
            fenster.left <= m.left && fenster.top <= m.top && fenster.right >= m.right && fenster.bottom >= m.bottom;
        let laenge = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        voll.then(|| String::from_utf16_lossy(&info.szDevice[..laenge]))
    }
}

/// Vollbild neu prüfen und Docks auf dem betroffenen Bildschirm aus-/einblenden
pub(super) fn vollbild_pruefen(z: &mut Zustand) {
    let neu = if z.allgemein.vollbild_ausblenden { vordergrund_vollbild() } else { None };
    if neu != z.vollbild {
        z.vollbild = neu;
        sichtbarkeit_anwenden(z, false);
    }
}

/// Beim Windows-"Taskleisten-Dienst" anmelden, damit wir Vollbild-Meldungen bekommen.
/// (Wir reservieren dabei KEINEN Platz am Bildschirmrand.)
pub(super) fn appbar(steuer: HWND, anmelden: bool) {
    unsafe {
        let mut daten: APPBARDATA = std::mem::zeroed();
        daten.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        daten.hWnd = steuer;
        daten.uCallbackMessage = WM_APPBAR;
        SHAppBarMessage(if anmelden { ABM_NEW } else { ABM_REMOVE }, &mut daten);
    }
}
