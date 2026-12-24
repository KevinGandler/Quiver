// dock/ereignisse.rs — Die Fenster-Prozeduren: hier kommen alle Windows-Nachrichten an.

use super::*;

/// Nachrichten ans Steuerfenster (Tray, Einstellungen, Beenden)
pub(super) unsafe extern "system" fn steuer_ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match nachricht {
        // Klick aufs Tray-Icon (welcher Klick, steht in `l`)
        WM_TRAY => {
            match l as u32 {
                WM_LBUTTONUP => {
                    mit_zustand(alle_umschalten);
                }
                WM_RBUTTONUP => tray_menue(fenster),
                // Klick auf die Update-Benachrichtigung (NIN_BALLOONUSERCLICK)
                0x405 => update_oeffnen(),
                _ => {}
            }
            0
        }
        // Einstellungsfenster meldet: Config geändert → neu laden
        WM_CONFIG_NEU => {
            config_neu_laden(false);
            0
        }
        // Tastenkürzel gedrückt (kuerzel.rs)
        WM_HOTKEY => {
            if w == crate::kuerzel::NUMMER {
                app_per_nummer();
            } else {
                mit_zustand(alle_umschalten);
            }
            0
        }
        // Zahlenfenster ist zu
        WM_NUMMER => {
            nummer_fertig(w);
            0
        }
        // Windows meldet: Vollbild-App gestartet oder beendet
        WM_APPBAR => {
            if w as u32 == ABN_FULLSCREENAPP {
                mit_zustand(vollbild_pruefen);
            }
            0
        }
        // Kurz nach Fenster-Ereignissen: laufende Apps neu prüfen
        WM_TIMER if w == TIMER_LAUFEND => {
            KillTimer(fenster, TIMER_LAUFEND);
            let mut prozesse = None;
            laufend_aktualisieren(&mut prozesse);
            // Programm gestartet/beendet → evtl. HDR schalten
            hdr_automatik(&mut prozesse);
            // Alle 4 s nochmal nachsehen: Steam trägt "läuft" erst spät ein, und Programme im
            // Infobereich (Steam, Epic …) starten und enden ohne Fenster-Ereignis
            SetTimer(fenster, TIMER_STEAM, 4000, None);
            0
        }
        WM_TIMER if w == TIMER_UPDATE => {
            SetTimer(fenster, TIMER_UPDATE, 24 * 60 * 60 * 1000, None); // nächstes Mal morgen
            if mit_zustand(|z| z.allgemein.update_pruefen).unwrap_or(false) {
                crate::update::pruefen(fenster);
            }
            0
        }
        // Hintergrund-Prüfung hat eine neue Version gefunden → Benachrichtigung
        crate::update::WM_UPDATE => {
            // Keine aufdringliche Benachrichtigung — nur ein Hinweis im Tray-Text und -Menü.
            // Groß angezeigt wird das Update oben rechts im Einstellungsfenster.
            if let Some(neu) = crate::update::gefunden() {
                tray::text_setzen(
                    fenster,
                    &crate::sprache::trf("Quiver – Update {version} verfügbar", &[("version", &neu.version)]),
                );
            }
            0
        }
        // Speicher aufräumen: Windows legt beim Icon-Laden für jedes Icon große Zwischenspeicher
        // in UNSEREM Prozess an (alle Größen bis 256 px) — die brauchen wir danach nicht mehr.
        // Wir sagen Windows: "Was gerade nicht benutzt wird, darf aus dem RAM raus."
        WM_TIMER if w == TIMER_SPEICHER => {
            KillTimer(fenster, TIMER_SPEICHER);
            if mit_zustand(|z| z.docks.iter().all(|d| !d.laeuft)).unwrap_or(false) {
                icons::NEU_GELADEN.store(false, std::sync::atomic::Ordering::Relaxed);
                use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
                SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            }
            0
        }
        // Ein veraltetes Icon frisch von Windows holen (eins pro Tick, damit nichts ruckelt)
        WM_TIMER if w == TIMER_ICONS => {
            thread_local! {
                // Schon versucht (in dieser Runde) — damit ein Icon, das es nicht gibt, nicht alle blockiert
                static VERSUCHT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
            }
            let noch_mehr = mit_zustand(|z| {
                for dock in z.docks.iter_mut() {
                    let offen = dock.apps.iter().position(|a| {
                        // Gelöschte Programme: das letzte gute Icon behalten
                        !a.geloescht
                            && icons::cache_veraltet(&a.eintrag)
                            && !VERSUCHT.with(|v| v.borrow().contains(&a.eintrag.pfad))
                    });
                    if let Some(k) = offen {
                        let app = &mut dock.apps[k];
                        VERSUCHT.with(|v| v.borrow_mut().push(app.eintrag.pfad.clone()));
                        if let Some(neu) = icons::lade_fuer_frisch(&app.eintrag) {
                            app.gross = Some(neu);
                            app.normal = None;
                            dock.skaliert_fuer = 0.0;
                            dock.wecken();
                        }
                        return true;
                    }
                }
                VERSUCHT.with(|v| v.borrow_mut().clear()); // Runde fertig
                                                           // ... und Icon-Dateien von Apps, die es nicht mehr im Dock gibt, wegräumen
                let alle: Vec<&AppEintrag> = z.docks.iter().flat_map(|d| d.apps.iter().map(|a| &a.eintrag)).collect();
                icons::cache_aufraeumen(&alle);
                false
            })
            .unwrap_or(false);
            SetTimer(fenster, TIMER_ICONS, if noch_mehr { 300 } else { 60 * 60 * 1000 }, None);
            0
        }
        WM_TIMER if w == TIMER_ZIEH_BILD => {
            naechstes_bild();
            0
        }
        WM_TIMER if w == TIMER_VOLLBILD => {
            KillTimer(fenster, TIMER_VOLLBILD);
            mit_zustand(vollbild_pruefen);
            0
        }
        // Papierkorb hat sich (vielleicht) geändert → kurz danach nachsehen
        papierkorb::WM_PAPIERKORB => {
            papierkorb::bald_pruefen();
            0
        }
        WM_TIMER if w == TIMER_PAPIERKORB => {
            KillTimer(fenster, TIMER_PAPIERKORB);
            mit_zustand(papierkorb::pruefen);
            0
        }
        geloescht::WM_GELOESCHT => {
            mit_zustand(geloescht::uebernehmen);
            0
        }
        WM_TIMER if w == TIMER_HDR => {
            KillTimer(fenster, TIMER_HDR);
            hdr_icons_neu();
            0
        }
        WM_TIMER if w == TIMER_STEAM => {
            let mut prozesse = None;
            laufend_aktualisieren(&mut prozesse); // Timer läuft weiter (alle 4 s)
            hdr_automatik(&mut prozesse);
            hdr_icons_neu(); // HDR von außen umgeschaltet? (Windows-Einstellungen, Win+Alt+B)
            0
        }
        // Bildschirm-Auflösung oder Taskleiste geändert → alle Docks neu ausrichten
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            lage::bildschirme_vergessen();
            mit_zustand(|z| {
                // Bildschirm an-/abgesteckt? → Docks auf fehlenden Bildschirmen prüfen
                if nachricht == WM_DISPLAYCHANGE {
                    sichtbarkeit_anwenden(z, false);
                }
                z.docks.iter_mut().for_each(|d| d.wecken());
            });
            hdr_icons_neu(); // HDR evtl. von außen umgeschaltet (Einstellungen, Win+Alt+B)
            DefWindowProcW(fenster, nachricht, w, l)
        }
        // Abmelden/Herunterfahren: Windows beendet uns ohne WM_DESTROY
        WM_ENDSESSION if w != 0 => {
            mit_zustand(|z| z.hdr_automatik.pruefen(&[], |_| false));
            0
        }
        WM_DESTROY => {
            tray::entfernen(fenster);
            appbar(fenster, false);
            // Einstellungs- und Umbenennen-Fenster laufen als eigene Prozesse → mitschließen
            for titel in [einstellungen::TITEL, einstellungen::TITEL_UMBENENNEN, einstellungen::TITEL_HINWEIS] {
                let offen = FindWindowW(null(), breit(titel).as_ptr());
                if !offen.is_null() {
                    PostMessageW(offen, WM_CLOSE, 0, 0);
                }
            }
            mit_zustand(|z| {
                z.hdr_automatik.pruefen(&[], |_| false); // von uns eingeschaltetes HDR wieder aus
                for dock in z.docks.iter_mut() {
                    dock.puffer = None;
                    ablage::abmelden(dock.fenster);
                    DestroyWindow(dock.fenster);
                }
            });
            PostQuitMessage(0);
            0
        }
        // Explorer wurde neu gestartet → Tray-Icon ist weg, neu hinzufügen
        _ if nachricht == tray::taskleiste_neu() => {
            tray::hinzufuegen(fenster);
            appbar(fenster, false);
            appbar(fenster, true);
            mit_zustand(nach_explorer_neustart);
            0
        }
        // Shell-Meldung: ein Taskleisten-Knopf blinkt (HSHELL_FLASH) → App will Aufmerksamkeit
        n if n != 0 && n == SHELLHOOK.with(|s| s.get()) => {
            if w as u32 == 0x8006 {
                aufmerksamkeit(l as HWND);
            }
            0
        }
        _ => DefWindowProcW(fenster, nachricht, w, l),
    }
}

/// Nachrichten an ein Dock-Fenster (Maus, Klicks, Drag & Drop)
pub(super) unsafe extern "system" fn dock_ereignis(fenster: HWND, nachricht: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match nachricht {
        WM_MOUSEMOVE => {
            maus_bewegt(fenster, l);
            0
        }
        WM_PLATZ => {
            mit_dock(fenster, |dock| dock.wecken());
            0
        }
        // Maus hat das Dock verlassen → aufwecken, damit die Icons zurückschrumpfen
        WM_MOUSELEAVE => {
            mit_dock(fenster, |dock| {
                dock.maus_verfolgt = false;
                dock.wecken();
            });
            pfeile_pruefen(fenster); // Pfeiltasten wieder freigeben
            0
        }
        WM_HOTKEY if pfeil(fenster, w as i32) => 0,
        WM_TIMER if w == TIMER_WAHL => {
            wahl_fertig(fenster);
            0
        }
        WM_LBUTTONDOWN => {
            maus_gedrueckt(fenster, l);
            0
        }
        // Windows-Skalierung geändert / Fenster auf anderen Bildschirm → neu messen
        WM_DPICHANGED => {
            lage::bildschirme_vergessen();
            mit_dock(fenster, |dock| {
                dock.skaliert_fuer = 0.0;
                dock.wecken();
            });
            0
        }
        WM_TIMER if w == TIMER_AUSBLENDEN => {
            mit_dock(fenster, |dock| {
                if dock.auto_ausblenden && dock.zeigen {
                    // Nur aufwecken (= neu malen), wenn die Maus wirklich weg ist — sonst nichts
                    // tun. So kostet das Nachsehen fast nichts.
                    let (x, y) = maus_jetzt();
                    let (u, w) = dock.achse().zu_dock(x, y);
                    if !maus_haelt_dock(dock, u, w) {
                        dock.wecken();
                    }
                } else {
                    KillTimer(fenster, TIMER_AUSBLENDEN);
                }
            });
            0
        }
        WM_TIMER if w == TIMER_VORSCHAU => {
            KillTimer(fenster, TIMER_VORSCHAU);
            mit_dock(fenster, |dock| dock.wecken());
            0
        }
        WM_LBUTTONUP => {
            maus_losgelassen(fenster, l);
            0
        }
        WM_RBUTTONUP => {
            dock_menue(fenster, l);
            0
        }
        WM_DROPFILES => {
            dateien_abgelegt(fenster, w as HDROP);
            0
        }
        // Fenster wird zerstört, ohne dass WIR das wollten (z. B. Explorer-Neustart bei
        // "Nur Desktop"-Docks) → merken, damit es neu angelegt wird
        WM_DESTROY => {
            ablage::abmelden(fenster); // sonst bleibt das Drop-Ziel im Speicher
            mit_dock(fenster, |dock| {
                dock.fenster = null_mut();
                dock.laeuft = false;
            });
            0
        }
        // Mauszeiger: Hand über Icons, Verschiebe-Kreuz über dem Hintergrund (falls nicht fixiert)
        WM_SETCURSOR => {
            let zeiger = mit_dock(fenster, |d| {
                let (sx, sy) = maus_jetzt();
                let (u, w) = d.achse().zu_dock(sx, sy);
                if d.versteckt.wert > 0.5 {
                    IDC_ARROW // nur der Rand-Streifen eines weggefahrenen Docks
                } else if d.verschieben.is_some()
                    || (icon_unter(d, u, w).is_none() && !d.fixiert && d.bg.enthaelt(u, w))
                {
                    IDC_SIZEALL
                } else {
                    IDC_HAND
                }
            })
            .unwrap_or(IDC_HAND);
            SetCursor(LoadCursorW(null_mut(), zeiger));
            1
        }
        // Schon beim Drücken: manche Maus-Treiber schicken das Loslassen nicht zuverlässig
        WM_MBUTTONDOWN => {
            mittelklick(fenster, l);
            0
        }
        WM_MOUSEWHEEL => {
            mausrad(fenster, ((w >> 16) & 0xFFFF) as u16 as i16);
            0
        }
        _ => DefWindowProcW(fenster, nachricht, w, l),
    }
}
