# Quiver – Roadmap

(Früher hieß das Projekt „KevDock“, kurz auch „Hafen“.)

## Erledigt
- [x] 0.1 Dock-Fenster (durchsichtig, immer oben)
- [x] 0.2 Icons + Apps starten
- [x] 0.3 Drag & Drop, Umsortieren, Rausziehen, Rechtsklick-Menü
- [x] 0.3 Tray-Icon + Einstellungsfenster (eigener Prozess)
- [x] 0.4 Neues Einstellungsfenster-Design mit Animationen
- [x] 0.5 Federnde Dock-Animationen (Welle, Hüpfen, Pop), Store-App-Icons (Rechner)
- [x] 0.6 Mehrere Docks (unten/oben/links/rechts), eigener Look pro Dock, Icons zwischen Docks ziehen
- [x] 0.7 Docks verschiebbar (Maus + Einstellungen), Zentrieren, Fixieren, kein Überlappen
- [x] 0.8 Volle Docks: Icons verkleinern sich automatisch, Limit je Bildschirm, Wackeln wenn voll
- [x] 0.9 Punkt unter laufenden Apps, Namensschild (Tooltip) beim Drüberfahren
- [x] 0.10 Autostart mit Windows, Docks im Vollbild ausblenden, Ebene "Nur Desktop", Segoe UI, dunkle Menüs
- [x] 0.11 App-Menü (Admin, Speicherort, Umbenennen, eigenes Icon), Dateien aufs Icon ziehen, Trennlinien, Strg+Alt+D, Absturz-Protokoll
- [x] 0.12 Eigenes Menü im Dock-Look, Drag & Drop aus dem Startmenü, Lücke beim Drüberziehen
- [x] 0.13 Automatisch ausblenden (pro Dock), mehrere Bildschirme (Dock pro Bildschirm, Vollbild pro Bildschirm)
- [x] 0.14 Ordner-Stapel, Update-Prüfung (GitHub), Steam-Spiele als laufend, Einstellungen exportieren/importieren
- [x] 0.15 Neuer Name: **Quiver** (alte Einstellungen + Autostart werden automatisch übernommen)
- [x] 0.16 Einstellungen neu aufgebaut (Docks links, Reiter pro Dock), Bugfixes, weniger CPU (Bildschirm-Zwischenspeicher, Autohide ohne Dauer-Neuzeichnen)

- [x] 0.17 Neues Logo (Köcher mit Pfeilen) im Tray, in der Taskleiste und in den Einstellungen
- [x] 0.18 Icons aus dem Dock auf den Desktop / in Ordner ziehen (Windows-Drag & Drop)
- [x] 0.19 Update-Prüfung bei jedem Start + Hinweis oben rechts, Icon + Name in der EXE (Task-Manager, Autostart), Eintrag in Windows „Installierte Apps“ zum Deinstallieren
- [x] 0.19.1 Einstellungsfenster: Größe frei ziehbar, Maximieren (auch per Doppelklick), responsive
- [x] 0.19.2 Updates mit einem Klick automatisch installieren (Download, EXE tauschen, Neustart)
- [x] 0.19.3 Ziehen: keine schrumpfenden Icons, kein Flackern beim Umsortieren; Reiter beim Größenändern; Absturz-Schutz
- [x] 0.20 Richtiger Installer (Inno Setup): Programme-Ordner oder nur für mich, eigener Pfad, Startmenü, Uninstaller; Updates über den Installer; Umstieg von der reinen EXE.
      Einstellungen komplett neu (Theme-Modul, Navigation, responsive, Symbolleiste bei schmalem Fenster),
      neue Live-Vorschau mit dem echten Dock-Maler, Fensterlage merken, Mülleimer in der Dock-Liste,
      neue Docks fixiert + nur Desktop; Docks schrumpfen nicht mehr, wenn man sie aneinander schiebt,
      Klick auf laufende App holt ihr Fenster (nochmal = minimieren), Reiter "Apps" mit
      "App hinzufügen" aus dem Startmenü, Papierkorb im Dock, eigene Looks speichern,
      Randdicke einstellbar, Seite "Animationen" (10 Animationen × 6 Varianten + Tempo/Stärke,
      6 Trennlinien, 6 Lauf-Anzeigen — für alle Docks, mit Vorführen in der Vorschau)

## Als Nächstes
- [ ] Mittelklick = neue Instanz, Strg+Klick = als Administrator
- [ ] Strg+Alt+1…9 startet App 1–9 im Hauptdock
- [ ] Verzögerung für "Automatisch ausblenden" einstellbar
- [ ] Fenstertitel im Namensschild (z. B. "Firefox – YouTube")
- [x] Apps in der Liste per Ziehen sortieren (zusätzlich zu ↑ ↓)
- [x] Docks in der Liste links per Ziehen sortieren
- [x] Designs fürs Einstellungsfenster: 20 Vorlagen mit Farbverlauf + eigenes Design mit Farbwähler
- [x] Lautstärke-Regler als kleine Karte am Dock; Player + Lautstärke auf eigener Seite "Widgets"

## Für Version 1.0.0
- [ ] **Hinweis beim ersten Start:** Kurze Info, dass man in den Einstellungen mehrere Docks
      aktivieren kann (erst zu v1.0.0 einbauen, damit es beim Entwickeln nicht nervt)
- [ ] Release-Build, GitHub-Release, Spenden-Knopf (Ko-fi / PayPal)
      (GitHub-Projekt muss `KevinGandler/quiver` heißen — sonst `REPO` in update.rs anpassen)
