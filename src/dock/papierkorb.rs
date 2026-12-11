// dock/papierkorb.rs — der Papierkorb im Dock: Icon leer/voll, Dateien draufziehen = löschen,
// Rechtsklick = leeren.
//
// Der Papierkorb ist ein ganz normaler Dock-Eintrag mit dem Pfad "shell:RecycleBinFolder"
// (config::PAPIERKORB) — Klicken öffnet ihn also wie jede andere App. Besonders ist nur:
//   - sein Icon hängt davon ab, ob etwas drin ist (icons.rs holt es nie aus dem Zwischenspeicher)
//   - Dateien, die man draufzieht, landen im Papierkorb (statt "damit öffnen")
//
// Damit das Icon von selbst umspringt, ohne ständig nachzusehen (0 % CPU), lassen wir uns von
// Windows benachrichtigen, wenn sich im Papierkorb etwas tut. Zusätzlich schauen wir nach, wenn
// die Maus aufs Dock kommt und nach jedem Löschen/Leeren über das Dock.

use super::*;
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHCNRF_ShellLevel, SHChangeNotifyEntry, SHChangeNotifyRegister, SHEmptyRecycleBinW, SHFileOperationW,
    SHGetSpecialFolderLocation, CSIDL_BITBUCKET, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FO_DELETE,
    SHCNE_CREATE, SHCNE_DELETE, SHCNE_MKDIR, SHCNE_RENAMEFOLDER, SHCNE_RENAMEITEM, SHCNE_RMDIR, SHCNE_UPDATEDIR,
    SHCNE_UPDATEIMAGE, SHCNE_UPDATEITEM, SHFILEOPSTRUCTW,
};

/// Eigene Nachricht ans Steuerfenster: "Im Papierkorb hat sich vielleicht etwas getan"
/// (+1..+3 nutzt das Dock, +4 die Update-Prüfung)
pub(super) const WM_PAPIERKORB: u32 = WM_APP + 5;

/// Beim Start: Windows soll uns Bescheid sagen, wenn sich im Papierkorb etwas ändert.
pub(super) fn beobachten(steuer: HWND) {
    unsafe {
        let mut adresse: *mut ITEMIDLIST = null_mut();
        if SHGetSpecialFolderLocation(null_mut(), CSIDL_BITBUCKET as i32, &mut adresse) < 0 || adresse.is_null() {
            return;
        }
        let eintrag = SHChangeNotifyEntry { pidl: adresse, fRecursive: 1 };
        let ereignisse = SHCNE_CREATE
            | SHCNE_DELETE
            | SHCNE_MKDIR
            | SHCNE_RMDIR
            | SHCNE_RENAMEITEM
            | SHCNE_RENAMEFOLDER
            | SHCNE_UPDATEDIR
            | SHCNE_UPDATEITEM
            | SHCNE_UPDATEIMAGE;
        // Die Adresse bleibt absichtlich reserviert: Windows braucht sie, solange Quiver läuft
        SHChangeNotifyRegister(steuer, SHCNRF_ShellLevel, ereignisse as i32, WM_PAPIERKORB, 1, &eintrag);
    }
}

/// Gibt's in irgendeinem Dock einen Papierkorb?
pub(super) fn im_dock(z: &Zustand) -> bool {
    z.docks.iter().any(|d| d.apps.iter().any(|a| a.eintrag.ist_papierkorb()))
}

/// Gleich nachsehen (Windows meldet oft mehrere Änderungen hintereinander → kurz sammeln)
pub(super) fn bald_pruefen() {
    let steuer = STEUER.with(|s| s.get());
    if !steuer.is_null() {
        unsafe {
            SetTimer(steuer, TIMER_PAPIERKORB, 400, None);
        }
    }
}

/// Voll oder leer? Hat sich das geändert, bekommen alle Papierkörbe im Dock das passende Icon.
pub(super) fn pruefen(z: &mut Zustand) {
    if !im_dock(z) {
        z.papierkorb_voll = None;
        return;
    }
    let voll = icons::papierkorb_voll();
    if z.papierkorb_voll == Some(voll) {
        return;
    }
    z.papierkorb_voll = Some(voll);
    for dock in z.docks.iter_mut() {
        let mut geaendert = false;
        for app in dock.apps.iter_mut().filter(|a| a.eintrag.ist_papierkorb()) {
            app.gross = icons::lade_fuer(&app.eintrag);
            app.normal = None;
            geaendert = true;
        }
        if geaendert {
            dock.skaliert_fuer = 0.0;
            dock.wecken();
        }
    }
}

/// Dateien in den Papierkorb legen. Läuft im Hintergrund — so kann Windows in Ruhe seinen
/// Fortschritt (oder bei sehr großen Dateien die Frage "Endgültig löschen?") zeigen, ohne
/// dass das Dock oder der Explorer, aus dem gezogen wurde, so lange hängen.
pub(super) fn loeschen(dateien: Vec<String>) {
    let steuer = STEUER.with(|s| s.get()) as isize;
    std::thread::spawn(move || unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        // Windows will alle Pfade hintereinander, jeweils mit 0 getrennt, am Ende eine doppelte 0
        let mut liste: Vec<u16> = Vec::new();
        for datei in &dateien {
            liste.extend(datei.encode_utf16());
            liste.push(0);
        }
        liste.push(0);
        let mut auftrag: SHFILEOPSTRUCTW = std::mem::zeroed();
        auftrag.wFunc = FO_DELETE;
        auftrag.pFrom = liste.as_ptr();
        // In den Papierkorb (rückgängig machbar), ohne Nachfrage — aber MIT Warnung, falls etwas
        // zu groß für den Papierkorb ist und sonst sofort weg wäre
        auftrag.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as u16;
        SHFileOperationW(&mut auftrag);
        CoUninitialize();
        PostMessageW(steuer as HWND, WM_PAPIERKORB, 0, 0);
    });
}

/// Dateien in einen Ordner verschieben oder kopieren (Ordner-Icon im Dock als Ablage). Windows
/// zeigt dabei seinen Fortschritt und fragt selbst bei gleichnamigen Dateien; rückgängig machbar.
pub(super) fn in_ordner(dateien: Vec<String>, ordner: String, verschieben: bool) {
    use windows_sys::Win32::UI::Shell::{FO_COPY, FO_MOVE};
    std::thread::spawn(move || unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut von: Vec<u16> = Vec::new();
        for datei in &dateien {
            von.extend(datei.encode_utf16());
            von.push(0);
        }
        von.push(0);
        let nach: Vec<u16> = ordner.encode_utf16().chain([0, 0]).collect();
        let mut auftrag: SHFILEOPSTRUCTW = std::mem::zeroed();
        auftrag.wFunc = if verschieben { FO_MOVE } else { FO_COPY };
        auftrag.pFrom = von.as_ptr();
        auftrag.pTo = nach.as_ptr();
        auftrag.fFlags = FOF_ALLOWUNDO as u16;
        SHFileOperationW(&mut auftrag);
        CoUninitialize();
    });
}

/// Papierkorb leeren. Windows fragt vorher selbst nach ("Möchten Sie alle Elemente endgültig
/// löschen?") — das ist gewollt, denn das lässt sich nicht rückgängig machen.
pub(super) fn leeren(besitzer: HWND) {
    let steuer = STEUER.with(|s| s.get()) as isize;
    let besitzer = besitzer as isize;
    std::thread::spawn(move || unsafe {
        SHEmptyRecycleBinW(besitzer as HWND, null(), 0);
        PostMessageW(steuer as HWND, WM_PAPIERKORB, 0, 0);
    });
}

/// Lassen sich diese gezogenen Dinge in den Papierkorb legen? (nur echte Dateien und Ordner —
/// keine Startmenü-Einträge oder Store-Apps)
pub(super) fn loeschbar(gezogen: &[Gezogen]) -> bool {
    !gezogen.is_empty() && gezogen.iter().all(|g| g.pfad.contains(":\\") && Path::new(&g.pfad).exists())
}
