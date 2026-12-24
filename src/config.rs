// config.rs — lädt und speichert alle Docks mit ihren Apps und Einstellungen.
//
// Die Datei liegt unter:  %APPDATA%\Quiver\config.toml
// (Explorer-Adresszeile: %APPDATA%\Quiver eingeben → Ordner öffnet sich)
// Du kannst sie mit jedem Texteditor bearbeiten.
//
// Aufbau:
//   [[dock]]                  ← ein Dock
//   id = 1
//   name = "Hauptdock"
//   kante = "unten"
//   [dock.einstellungen]      ← sein Aussehen
//   ...
//   [[dock.app]]              ← seine Apps
//   name = "Explorer"
//   pfad = 'C:\Windows\explorer.exe'

use crate::sprache::tr;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Eine App im Dock: Anzeigename + Pfad zur EXE (oder Verknüpfung, Ordner ...)
/// Eine Trennlinie ist ein Eintrag mit dem Pfad "---".
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct AppEintrag {
    pub name: String,
    pub pfad: String,
    /// Eigenes Icon (Bild, .ico, .exe ...) statt des normalen
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// So steht eine Trennlinie in der Config
pub const TRENNER: &str = "---";
/// So steht der Papierkorb in der Config (Windows öffnet diesen Pfad als Papierkorb-Ordner)
pub const PAPIERKORB: &str = "shell:RecycleBinFolder";
/// "Desktop anzeigen" (wie Win+D): Windows schaltet beim Öffnen dieser Adresse den Desktop um
pub const DESKTOP: &str = "shell:::{3080F90D-D7AD-11D9-BD98-0000947B0257}";
/// HDR-Schalter: "quiver:hdr" = alle Monitore, "quiver:hdr:<Geräte-Pfad>" = ein Monitor
pub const HDR: &str = "quiver:hdr";

/// Ist `pfad` ein HDR-Schalter? `Some(None)` = für alle Monitore, `Some(Some(kennung))` = für einen
pub fn hdr_ziel(pfad: &str) -> Option<Option<&str>> {
    let rest = pfad.strip_prefix(HDR)?;
    if rest.is_empty() {
        return Some(None);
    }
    rest.strip_prefix(':').map(Some)
}

impl AppEintrag {
    pub fn trenner() -> Self {
        AppEintrag { name: tr("Trennlinie").into(), pfad: TRENNER.into(), icon: None }
    }
    pub fn ist_trenner(&self) -> bool {
        self.pfad == TRENNER
    }
    pub fn papierkorb() -> Self {
        AppEintrag { name: tr("Papierkorb").into(), pfad: PAPIERKORB.into(), icon: None }
    }
    pub fn ist_papierkorb(&self) -> bool {
        self.pfad.eq_ignore_ascii_case(PAPIERKORB)
    }
    pub fn desktop() -> Self {
        AppEintrag { name: tr("Desktop anzeigen").into(), pfad: DESKTOP.into(), icon: None }
    }
    pub fn hdr(kennung: Option<&str>, monitor: &str) -> Self {
        let (pfad, name) = match kennung {
            Some(k) => (format!("{HDR}:{k}"), format!("HDR – {monitor}")),
            None => (HDR.to_string(), "HDR".to_string()),
        };
        AppEintrag { name, pfad, icon: None }
    }
    pub fn ist_desktop(&self) -> bool {
        self.pfad.eq_ignore_ascii_case(DESKTOP)
    }
}

/// An welcher Bildschirmkante sitzt ein Dock?
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kante {
    #[default]
    Unten,
    Oben,
    Links,
    Rechts,
}

impl Kante {
    pub const ALLE: [Kante; 4] = [Kante::Unten, Kante::Oben, Kante::Links, Kante::Rechts];

    /// Läuft das Dock waagrecht (unten/oben) oder senkrecht (links/rechts)?
    pub fn waagrecht(self) -> bool {
        matches!(self, Kante::Unten | Kante::Oben)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kante::Unten => tr("Unten"),
            Kante::Oben => tr("Oben"),
            Kante::Links => tr("Links"),
            Kante::Rechts => tr("Rechts"),
        }
    }
}

/// Alles, was man im Einstellungsfenster pro Dock verstellen kann.
/// Größen in Pixel bei 100 % Windows-Skalierung. Farben: [Rot, Grün, Blau, Deckkraft].
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)] // fehlt ein Wert in der Datei → Standardwert nehmen
pub struct Einstellungen {
    pub icon_groesse: i32,
    pub icon_abstand: i32,
    pub innenabstand: i32,
    pub abstand_unten: i32, // Abstand zur Bildschirmkante (bzw. Taskleiste)
    pub ecken_radius: f32,
    pub rand_breite: f32, // Dicke des Rands ums Dock (0 = kein Rand; die Trennlinien bleiben)
    pub hover_zoom: f32,
    pub welle: bool,            // Nachbar-Icons wachsen beim Drüberfahren mit (wie beim Mac)
    pub laeuft_punkt: bool,     // Punkt unter Apps, die gerade laufen
    pub fenster_zahl: bool,     // pro offenem Fenster eine Anzeige (bis 3)
    pub namen_zeigen: bool,     // Namensschild beim Drüberfahren
    pub fenster_vorschau: bool, // Vorschau der offenen Fenster beim Drüberfahren
    pub zuletzt_dateien: bool,  // zuletzt geöffnete Dateien im Rechtsklick-Menü
    pub aufmerksam: bool,       // Icon hüpft, wenn die App Aufmerksamkeit will (Taskleiste blinkt)
    pub maus_extras: bool,      // Mittelklick = neues Fenster, Mausrad = Fenster durchblättern, Umschalt+Klick = Admin
    pub vorschau_ms: u32,       // so lange auf einer laufenden App, bis die Fenster-Vorschau kommt
    pub minimiert_dimmen: bool, // Apps, deren Fenster alle minimiert sind, blasser zeigen
    pub gesperrt: bool,         // Icons lassen sich nicht verschieben, entfernen oder hinzufügen
    pub einblenden_ms: u32,     // Automatisch ausblenden: so lange muss die Maus am Rand sein
    pub ausblenden_ms: u32,     // ... und so lange weg sein, bis das Dock wegfährt
    pub hintergrund: [u8; 4],
    pub rand: [u8; 4],
    pub hover_farbe: [u8; 4],
}

impl Einstellungen {
    /// Nur das übernehmen, was im Reiter "Aussehen" steht (Position, Verhalten, Sperre bleiben)
    pub fn aussehen_von(&mut self, e: &Einstellungen) {
        self.icon_groesse = e.icon_groesse;
        self.icon_abstand = e.icon_abstand;
        self.innenabstand = e.innenabstand;
        self.ecken_radius = e.ecken_radius;
        self.rand_breite = e.rand_breite;
        self.hintergrund = e.hintergrund;
        self.rand = e.rand;
        self.hover_farbe = e.hover_farbe;
    }

    /// Sieht dieses Dock genauso aus wie `e`?
    pub fn gleiches_aussehen(&self, e: &Einstellungen) -> bool {
        let mut mit = self.clone();
        mit.aussehen_von(e);
        mit == *self
    }
}

impl Default for Einstellungen {
    fn default() -> Self {
        Einstellungen {
            icon_groesse: 48,
            icon_abstand: 10,
            innenabstand: 10,
            abstand_unten: 12,
            ecken_radius: 18.0,
            rand_breite: 1.0,
            hover_zoom: 1.45,
            welle: true,
            laeuft_punkt: true,
            fenster_zahl: true,
            namen_zeigen: true,
            fenster_vorschau: true,
            zuletzt_dateien: true,
            aufmerksam: true,
            maus_extras: true,
            vorschau_ms: 600,
            minimiert_dimmen: true,
            gesperrt: false,
            einblenden_ms: 0,
            ausblenden_ms: 500,
            hintergrund: [25, 25, 30, 190],
            rand: [255, 255, 255, 40],
            hover_farbe: [255, 255, 255, 35],
        }
    }
}

fn eins() -> u8 {
    1
}

fn wahr() -> bool {
    true
}

fn mitte() -> f32 {
    0.5
}

/// Ein Dock in der Config
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct DockConfig {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub kante: Kante,
    #[serde(default = "wahr")]
    pub aktiv: bool,
    /// Wo entlang der Kante: 0.0 = ganz links/oben, 0.5 = Mitte, 1.0 = ganz rechts/unten
    #[serde(default = "mitte")]
    pub position: f32,
    /// Fixiert = kann nicht mit der Maus verschoben werden
    #[serde(default = "wahr")]
    pub fixiert: bool,
    /// Nur Desktop = liegt hinter allen Fenstern (überdeckt nie ein Programm)
    #[serde(default = "wahr")]
    pub nur_desktop: bool,
    /// Automatisch ausblenden = fährt an den Rand weg, sobald die Maus woanders ist
    #[serde(default)]
    pub auto_ausblenden: bool,
    /// Auf welchem Bildschirm (Gerätename wie \\.\DISPLAY2). Leer = Hauptbildschirm.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bildschirm: String,
    #[serde(default)]
    pub einstellungen: Einstellungen,
    #[serde(rename = "app", default)]
    pub apps: Vec<AppEintrag>,
}

/// Einstellungen, die für ganz Quiver gelten (nicht pro Dock)
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Allgemein {
    /// Docks ausblenden, solange ein Spiel/Video im Vollbild läuft
    pub vollbild_ausblenden: bool,
    /// Tastenkürzel zum Ein-/Ausblenden aller Docks (an/aus + welches, siehe kuerzel.rs)
    pub tastenkuerzel: bool,
    pub kuerzel_docks: String,
    /// Tastenkürzel "App per Nummer starten" (nummer.rs)
    pub nummer_start: bool,
    pub kuerzel_nummer: String,
    /// Einmal am Tag auf GitHub nach einer neuen Version schauen
    pub update_pruefen: bool,
    /// Klick auf eine App, die schon läuft: ihr Fenster nach vorne holen (nochmal = minimieren)
    /// statt sie ein zweites Mal zu starten — wie bei der Taskleiste
    pub fenster_wechseln: bool,
    /// Musik-Player — an höchstens einem Dock (None = aus)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<Player>,
    /// Lautstärke-Regler — an höchstens einem Dock (None = aus)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lautstaerke: Option<Lautstaerke>,
    /// HDR automatisch an, solange eines dieser Programme läuft (danach wieder aus)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hdr_programme: Vec<HdrProgramm>,
    /// Selbst gespeicherte Looks (erscheinen neben Dunkel, Glas & Co.)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<EigenerLook>,
    /// Animationen + Formen (Trennlinie, Lauf-Anzeige) — gelten für alle Docks.
    /// Steht nur in der Datei, wenn etwas vom Standard abweicht.
    #[serde(skip_serializing_if = "crate::effekte::Animationen::ist_standard")]
    pub animationen: crate::effekte::Animationen,
    /// Farben des Einstellungsfensters (die Docks haben ihre eigenen Looks)
    #[serde(skip_serializing_if = "Design::ist_standard")]
    pub design: Design,
    /// Sprache ("en", "fr" …). Leer = wie Windows.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sprache: String,
}

impl Default for Allgemein {
    fn default() -> Self {
        Allgemein {
            vollbild_ausblenden: true,
            tastenkuerzel: true,
            kuerzel_docks: crate::kuerzel::STANDARD_DOCKS.into(),
            nummer_start: true,
            kuerzel_nummer: crate::kuerzel::STANDARD_NUMMER.into(),
            update_pruefen: true,
            fenster_wechseln: true,
            looks: Vec::new(),
            hdr_programme: Vec::new(),
            player: None,
            lautstaerke: None,
            animationen: crate::effekte::Animationen::default(),
            design: Design::default(),
            sprache: String::new(),
        }
    }
}

/// Design des Einstellungsfensters: eine Vorlage (thema.rs) oder eigene Farben
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Design {
    /// Name der Vorlage ("Aurora" …). Leer oder unbekannt = Quiver (Standard)
    pub vorlage: String,
    /// true = `eigenes` statt der Vorlage benutzen
    pub eigenes_an: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eigenes: Option<Farbsatz>,
}

impl Design {
    fn ist_standard(&self) -> bool {
        *self == Design::default()
    }
}

/// Die 5 Grundfarben eines Designs — alle anderen werden daraus berechnet
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Farbsatz {
    pub hintergrund: [u8; 3],
    pub flaeche: [u8; 3],
    pub text: [u8; 3],
    /// Akzent-Verlauf: von `akzent` nach `akzent_2`
    pub akzent: [u8; 3],
    pub akzent_2: [u8; 3],
}

/// Der Musik-Player hängt an einem Dock — auf welcher Seite, und wann er zu sehen ist
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Player {
    pub dock: u32,
    #[serde(default)]
    pub seite: Kante,
    /// true = immer zeigen, false = nur solange Musik oder ein Video läuft
    #[serde(default)]
    pub immer: bool,
    /// Fortschrittsleiste: 0 Gerade, 1 Welle, 2 Glanzlicht, 3 Spektrum, 4 Perlen, 5 Doppelhelix, 6 Herzschlag
    #[serde(default = "eins")]
    pub fortschritt: u8,
}

/// Der Lautstärke-Regler hängt an einem Dock
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Lautstaerke {
    pub dock: u32,
    #[serde(default)]
    pub seite: Kante,
    /// Zahl neben dem Regler zeigen
    #[serde(default = "wahr")]
    pub prozent: bool,
}

/// Automatisch-HDR: solange `pfad` (EXE) läuft, ist HDR an — auf `monitor` (Geräte-Pfad) oder allen
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct HdrProgramm {
    pub pfad: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
}

/// Ein selbst gespeicherter Look: Name + die drei Farben (wie die fertigen Looks)
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct EigenerLook {
    pub name: String,
    pub hintergrund: [u8; 4],
    pub rand: [u8; 4],
    pub hover_farbe: [u8; 4],
}

/// Die ganze Config-Datei
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Config {
    #[serde(default)]
    pub allgemein: Allgemein,
    #[serde(rename = "dock", default)]
    pub docks: Vec<DockConfig>,
}

impl Config {
    /// Eine noch unbenutzte Dock-Nummer
    pub fn neue_id(&self) -> u32 {
        self.docks.iter().map(|d| d.id).max().unwrap_or(0) + 1
    }

    /// Erster freier Platz für ein neues Dock: (Bildschirm, Kante).
    /// Pro Bildschirm darf an jeder Kante ein Dock sitzen. Hauptbildschirm zuerst.
    pub fn freier_platz(&self) -> Option<(String, Kante)> {
        let liste = crate::lage::bildschirme();
        for b in liste.iter() {
            for k in [Kante::Links, Kante::Rechts, Kante::Oben, Kante::Unten] {
                let belegt = self
                    .docks
                    .iter()
                    .any(|d| d.kante == k && crate::lage::aufloesen(&liste, &d.bildschirm).name == b.name);
                if !belegt {
                    // Hauptbildschirm als "" speichern (übersteht Umnummerieren durch Windows)
                    return Some((if b.haupt { String::new() } else { b.name.clone() }, k));
                }
            }
        }
        None
    }
}

/// So liest das Programm die Datei: neues Format ([[dock]]) ODER altes (nur [[app]]).
#[derive(Deserialize)]
struct Rohdaten {
    #[serde(default)]
    allgemein: Allgemein,
    #[serde(rename = "dock", default)]
    docks: Vec<DockConfig>,
    // altes Format (bis Version 0.5)
    einstellungen: Option<Einstellungen>,
    #[serde(rename = "app", default)]
    apps: Vec<AppEintrag>,
}

/// Wo liegt die Config-Datei?
pub fn config_pfad() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(appdata).join("Quiver").join("config.toml")
}

/// Umzug von alten Namen: Das Programm hieß früher "KevDock" und kurz "Hafen" und speicherte
/// unter %APPDATA%\KevDock bzw. %APPDATA%\Hafen. Gibt's dort eine Config und bei uns noch
/// keine, wird sie übernommen (die neueste zuerst). Die alten Ordner bleiben liegen — die
/// kannst du danach selbst löschen.
pub fn alte_daten_uebernehmen() {
    let neu = config_pfad();
    if neu.exists() {
        return;
    }
    let appdata = PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into()));
    for alter_name in ["Hafen", "KevDock"] {
        let alt = appdata.join(alter_name).join("config.toml");
        if alt.exists() {
            if let Some(ordner) = neu.parent() {
                let _ = fs::create_dir_all(ordner);
            }
            let _ = fs::copy(alt, &neu);
            return;
        }
    }
}

/// Config laden — aber nur, wenn die Datei da ist und sich lesen lässt (sonst `None`).
/// Für das Neu-Laden im laufenden Betrieb: Lieber den alten Stand behalten, als im Zweifel
/// die Beispiel-Docks zu übernehmen.
pub fn lade_vorhanden() -> Option<Config> {
    let text = fs::read_to_string(config_pfad()).ok()?;
    toml::from_str::<Rohdaten>(&text).ok().filter(|r| !r.docks.is_empty())?;
    Some(lade())
}

/// Ließ sich die Config nicht lesen (und auch keine Sicherung), läuft Quiver mit den
/// Beispiel-Docks, speichert aber NICHTS — sonst wären deine echten Docks überschrieben.
static NUR_LESEN: AtomicBool = AtomicBool::new(false);

pub fn nur_lesen() -> bool {
    NUR_LESEN.load(Ordering::Relaxed)
}

/// Die letzte Config, die sich lesen ließ
fn sicherung_pfad() -> PathBuf {
    config_pfad().with_file_name("config.bak.toml")
}

/// Datei lesen. Ist sie gerade gesperrt (Virenscanner oder Indexer beim Hochfahren), bis zu
/// 3 Sekunden lang nochmal versuchen. Fehlt sie ganz, sofort aufgeben.
fn lesen_mit_geduld(pfad: &Path) -> std::io::Result<String> {
    let mut versuche = 0;
    loop {
        match fs::read_to_string(pfad) {
            Err(e) if e.kind() != ErrorKind::NotFound && versuche < 10 => {
                versuche += 1;
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            ergebnis => return ergebnis,
        }
    }
}

fn lesbar(pfad: &Path) -> Option<(String, Rohdaten)> {
    let text = lesen_mit_geduld(pfad).ok()?;
    let roh: Rohdaten = toml::from_str(&text).ok()?;
    // Leere oder abgeschnittene Datei wäre "gültiges" TOML ohne Inhalt → zählt als kaputt,
    // sonst überschriebe sie die Sicherung und die Docks wären weg
    let leer = roh.docks.is_empty() && roh.einstellungen.is_none() && roh.apps.is_empty();
    (!leer).then_some((text, roh))
}

/// Config laden. Gibt's noch keine, wird eine mit Beispiel-Apps angelegt.
/// Ist sie kaputt oder gesperrt, kommt die letzte gute Fassung (config.bak.toml).
pub fn lade() -> Config {
    let pfad = config_pfad();
    let (text, roh) = match lesbar(&pfad) {
        Some(gelesen) => {
            let _ = fs::copy(&pfad, sicherung_pfad());
            gelesen
        }
        None => {
            let fehlt = matches!(fs::metadata(&pfad), Err(e) if e.kind() == ErrorKind::NotFound);
            if !fehlt {
                // Kaputte Datei aufheben, damit deine Docks gerettet werden können
                let _ = fs::copy(&pfad, pfad.with_file_name("config.kaputt.toml"));
            }
            // Erst die letzte gute Fassung, dann die früheren Stände (neueste zuerst)
            let mut ersatz =
                std::iter::once(sicherung_pfad()).chain(crate::sicherung::staende().into_iter().map(|s| s.0));
            match ersatz.find_map(|p| lesbar(&p)) {
                Some(gelesen) => {
                    eprintln!("Config nicht lesbar, nehme die Sicherung");
                    gelesen
                }
                None if fehlt => {
                    let config = standard();
                    speichere(&config);
                    return config;
                }
                None => {
                    eprintln!("Config nicht lesbar und keine Sicherung: nehme Standard, speichere nichts");
                    NUR_LESEN.store(true, Ordering::Relaxed);
                    return standard();
                }
            }
        }
    };

    let mut geaendert = false;
    let mut config = Config { allgemein: roh.allgemein, docks: roh.docks };
    // Sprache gleich hier einstellen — alles, was danach Texte braucht, ist dann schon übersetzt
    crate::sprache::setzen(&config.allgemein.sprache);

    // Altes Format → in ein Dock umwandeln
    if config.docks.is_empty() {
        let mut einstellungen = roh.einstellungen.unwrap_or_default();
        // Uralte Config ohne Welle: kleinen Standard-Zoom anheben
        if !text.contains("welle") && (einstellungen.hover_zoom - 1.12).abs() < 0.001 {
            einstellungen.hover_zoom = Einstellungen::default().hover_zoom;
        }
        let apps = if roh.apps.is_empty() { standard().docks.remove(0).apps } else { roh.apps };
        config.docks.push(DockConfig {
            id: 1,
            name: tr("Hauptdock").into(),
            kante: Kante::Unten,
            aktiv: true,
            position: 0.5,
            fixiert: true,
            nur_desktop: true,
            auto_ausblenden: false,
            bildschirm: String::new(),
            einstellungen,
            apps,
        });
        geaendert = true;
    }

    geaendert |= aufraeumen(&mut config);
    if geaendert {
        speichere(&config);
    }
    config
}

/// Repariert Kleinigkeiten (doppelte Nummern, bekannte Starter-EXEs ...).
/// Gibt `true` zurück, wenn sich etwas geändert hat.
fn aufraeumen(config: &mut Config) -> bool {
    let mut geaendert = false;
    let mut gesehen = Vec::new();
    for i in 0..config.docks.len() {
        if gesehen.contains(&config.docks[i].id) || config.docks[i].id == 0 {
            config.docks[i].id = config.neue_id();
            geaendert = true;
        }
        gesehen.push(config.docks[i].id);
        for app in config.docks[i].apps.iter_mut() {
            if app.pfad.to_lowercase().ends_with(r"\system32\calc.exe") {
                app.pfad = RECHNER.to_string();
                geaendert = true;
            }
        }
    }
    geaendert
}

/// Sicherung einlesen (Text einer exportierten Datei). None = keine gültige Quiver-Sicherung.
pub fn aus_text(text: &str) -> Option<Config> {
    let roh: Rohdaten = toml::from_str(text).ok()?;
    if roh.docks.is_empty() {
        return None;
    }
    let mut config = Config { allgemein: roh.allgemein, docks: roh.docks };
    aufraeumen(&mut config);
    Some(config)
}

/// Config als Text (für die Sicherung)
pub fn als_text(config: &Config) -> Option<String> {
    toml::to_string(config).ok()
}

/// Config als Datei speichern
pub fn speichere(config: &Config) {
    if nur_lesen() {
        eprintln!("Config wird nicht gespeichert (Original war nicht lesbar)");
        return;
    }
    let pfad = config_pfad();
    if let Some(ordner) = pfad.parent() {
        let _ = fs::create_dir_all(ordner);
    }
    match toml::to_string(config) {
        Ok(text) => {
            // Erst in eine Nebendatei schreiben, dann in einem Rutsch umbenennen. So liest
            // niemand (Dock oder Einstellungsfenster) je eine halb geschriebene Datei — und ein
            // Absturz/Stromausfall mittendrin lässt die alte Config heil.
            let neu = pfad.with_extension("toml.neu");
            // sync_all: erst wirklich auf der Platte, dann umbenennen (sonst kann nach einem
            // Stromausfall eine leere Datei übrig bleiben)
            let ergebnis = fs::File::create(&neu)
                .and_then(|mut datei| {
                    use std::io::Write;
                    datei.write_all(text.as_bytes())?;
                    datei.sync_all()
                })
                .and_then(|_| fs::rename(&neu, &pfad));
            if let Err(fehler) = ergebnis {
                eprintln!("Config konnte nicht gespeichert werden: {fehler}");
                let _ = fs::remove_file(&neu);
            }
        }
        Err(fehler) => eprintln!("Config konnte nicht umgewandelt werden: {fehler}"),
    }
}

/// Der Windows-Rechner ist eine Store-App. `calc.exe` startet sie nur, hat aber ein altes
/// Ersatz-Icon. Über diesen Pfad bekommen wir das echte Icon (und starten trotzdem richtig).
const RECHNER: &str = r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";

/// Die Beispiel-Apps beim allerersten Start
fn standard() -> Config {
    let app = |name: &str, pfad: &str| AppEintrag { name: name.into(), pfad: pfad.into(), icon: None };
    Config {
        allgemein: Allgemein::default(),
        docks: vec![DockConfig {
            id: 1,
            name: tr("Hauptdock").into(),
            kante: Kante::Unten,
            aktiv: true,
            position: 0.5,
            fixiert: true,
            nur_desktop: false, // sonst liegt das erste Dock hinter den Fenstern und wirkt wie kaputt
            auto_ausblenden: false,
            bildschirm: String::new(),
            einstellungen: Einstellungen::default(),
            apps: vec![
                app("Explorer", r"C:\Windows\explorer.exe"),
                app(tr("Editor"), r"C:\Windows\System32\notepad.exe"),
                app(tr("Rechner"), RECHNER),
                app("Task-Manager", r"C:\Windows\System32\Taskmgr.exe"),
            ],
        }],
    }
}

/// Tests, die %APPDATA% umbiegen, dürfen nicht gleichzeitig laufen
#[cfg(test)]
pub static APPDATA_SPERRE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aussehen_laesst_verhalten_in_ruhe() {
        let mut dock =
            Einstellungen { icon_groesse: 90, gesperrt: true, welle: false, abstand_unten: 77, ..Default::default() };
        let standard = Einstellungen::default();
        assert!(!dock.gleiches_aussehen(&standard));
        dock.aussehen_von(&standard);
        assert!(dock.gleiches_aussehen(&standard));
        assert!(dock.icon_groesse == 48 && dock.gesperrt && !dock.welle && dock.abstand_unten == 77);
    }

    #[test]
    fn leere_config_zaehlt_als_kaputt() {
        let pfad = std::env::temp_dir().join("quiver_test_lesbar.toml");
        for (text, gut) in [
            ("", false),
            ("   \n", false),
            ("[allgemein]\nsprache = \"de\"\n", false),
            ("[[dock]]\nid = 1\nname = \"Hauptdock\"\n", true),
            ("[[app]]\nname = \"A\"\npfad = \"C:/a.exe\"\n", true),
        ] {
            fs::write(&pfad, text).unwrap();
            assert_eq!(lesbar(&pfad).is_some(), gut, "{text:?}");
        }
        let _ = fs::remove_file(&pfad);
    }

    #[test]
    fn hdr_schalter_erkennen() {
        assert_eq!(hdr_ziel("quiver:hdr"), Some(None));
        let einer = AppEintrag::hdr(Some(r"\\?\DISPLAY#MSI3CB0#5&1"), "MAG 341CQ X28");
        assert_eq!(hdr_ziel(&einer.pfad), Some(Some(r"\\?\DISPLAY#MSI3CB0#5&1")));
        assert_eq!(einer.name, "HDR – MAG 341CQ X28");
        assert_eq!(hdr_ziel(r"C:\quiver:hdr.exe"), None);
        assert_eq!(hdr_ziel("quiver:hdrx"), None);
    }

    /// Kaputte oder fehlende Config: erst die Sicherung, sonst Standard — und dann nie überschreiben
    #[test]
    fn kaputte_config_wird_nicht_ueberschrieben() {
        let _sperre = APPDATA_SPERRE.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("quiver_cfg_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        unsafe { std::env::set_var("APPDATA", &tmp) };

        let mut meine = standard();
        meine.docks[0].name = "Meins".into();
        speichere(&meine);
        assert_eq!(lade().docks[0].name, "Meins");
        assert!(sicherung_pfad().exists(), "Sicherung angelegt");

        // Kaputt → Sicherung
        fs::write(config_pfad(), "kaputt [[[").unwrap();
        assert_eq!(lade().docks[0].name, "Meins");
        assert!(config_pfad().with_file_name("config.kaputt.toml").exists());
        assert!(!nur_lesen());

        // Kaputt und keine Sicherung → Standard, aber nichts speichern
        fs::remove_file(sicherung_pfad()).unwrap();
        let ersatz = lade();
        assert!(nur_lesen());
        speichere(&ersatz);
        assert_eq!(fs::read_to_string(config_pfad()).unwrap(), "kaputt [[[");

        NUR_LESEN.store(false, Ordering::Relaxed);
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Eine Config von 0.19 (ohne die neuen Felder) lädt mit sinnvollen Standardwerten
    #[test]
    fn alte_config_bleibt_lesbar() {
        let text = "[allgemein]\nvollbild_ausblenden = false\n\n[[dock]]\nid = 1\nname = \"A\"\n\n[[dock.app]]\nname = \"X\"\npfad = 'C:\\x.exe'\n";
        let c = aus_text(text).expect("lesbar");
        assert!(!c.allgemein.vollbild_ausblenden);
        assert!(c.allgemein.fenster_wechseln);
        assert!(c.allgemein.looks.is_empty());
        assert!(c.allgemein.animationen.ist_standard());
        assert_eq!(c.docks[0].einstellungen.rand_breite, 1.0); // Rand wie bisher
        assert_eq!(c.docks[0].apps.len(), 1);
    }

    /// Eigene Looks und der Papierkorb überstehen Speichern + Laden
    #[test]
    fn looks_und_papierkorb_hin_und_zurueck() {
        let mut c = standard();
        c.allgemein.looks.push(EigenerLook {
            name: "Mein Look".into(),
            hintergrund: [1, 2, 3, 4],
            rand: [5, 6, 7, 8],
            hover_farbe: [9, 10, 11, 12],
        });
        c.docks[0].apps.push(AppEintrag::papierkorb());
        c.allgemein.animationen.starten = crate::effekte::Effekt { stil: 3, tempo: 1.5, staerke: 0.75 };
        c.allgemein.animationen.trennlinie = 4;
        let zurueck = aus_text(&als_text(&c).unwrap()).unwrap();
        assert!(zurueck.allgemein.animationen == c.allgemein.animationen);
        assert!(zurueck.allgemein.looks == c.allgemein.looks);
        assert!(zurueck.docks[0].apps.last().unwrap().ist_papierkorb());
        // Ohne eigene Looks / Animationen steht auch nichts davon in der Datei
        assert!(!als_text(&standard()).unwrap().contains("looks"));
        assert!(!als_text(&standard()).unwrap().contains("animationen"));
    }
}
