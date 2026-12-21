// ton.rs — Die Lautstärke von Windows lesen und einstellen (für die Karte in lautstaerke.rs).
//
// Windows bietet das nur als COM-Schnittstelle an ("Core Audio"). Wie in medien.rs rufen wir die
// paar Funktionen direkt über ihre Tabellen auf.
//
// Kein Nachfragen im Takt: Windows sagt selbst Bescheid, wenn sich die Lautstärke ändert (Tasten,
// Taskleiste, andere Programme) oder ein anderes Gerät Standard wird (Kopfhörer an). Dafür geben
// wir ihm zwei winzige COM-Objekte, die nur eine Nachricht an unser Fenster schicken.

use crate::medien::{freigeben, funktion};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

type Zeiger = *mut c_void;

/// Nachricht ans Fenster. wparam: 0 = Lautstärke geändert, 1 = anderes Gerät
pub const WM_TON: u32 = WM_APP + 22;

const ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
const IID_LAUTSTAERKE: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);
const IID_UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
const IID_LAUTSTAERKE_MELDER: GUID = GUID::from_u128(0x657804FA_D6AD_4496_8A60_352752AF4F89);
const IID_GERAETE_MELDER: GUID = GUID::from_u128(0x7991EEC9_7E89_4D85_8390_6C703CEC60C0);

// Plätze in den Tabellen (IUnknown belegt 0–2)
mod platz {
    pub const STANDARD_GERAET: usize = 4; // IMMDeviceEnumerator.GetDefaultAudioEndpoint
    pub const GERAETE_MELDEN: usize = 6; // IMMDeviceEnumerator.RegisterEndpointNotificationCallback
    pub const GERAETE_ABMELDEN: usize = 7;
    pub const AKTIVIEREN: usize = 3; // IMMDevice.Activate
    pub const MELDEN: usize = 3; // IAudioEndpointVolume.RegisterControlChangeNotify
    pub const ABMELDEN: usize = 4;
    pub const SETZEN: usize = 7; // SetMasterVolumeLevelScalar
    pub const LESEN: usize = 9; // GetMasterVolumeLevelScalar
    pub const STUMM_SETZEN: usize = 14; // SetMute
    pub const STUMM_LESEN: usize = 15; // GetMute
}

/// Zugriff auf das Standard-Wiedergabegerät
pub struct Ton {
    geraete: Zeiger, // IMMDeviceEnumerator
    regler: Zeiger,  // IAudioEndpointVolume des Standard-Geräts (null = kein Gerät)
}

impl Ton {
    /// `melden`: Fenster, das bei Änderungen WM_TON bekommt
    pub fn neu(melden: HWND) -> Option<Ton> {
        FENSTER.store(melden as isize, Ordering::Relaxed);
        unsafe {
            let mut geraete: Zeiger = null_mut();
            CoCreateInstance(&ENUMERATOR, null_mut(), CLSCTX_ALL, &IID_ENUMERATOR, &mut geraete);
            if geraete.is_null() {
                return None;
            }
            type Melden = unsafe extern "system" fn(Zeiger, *const Melder) -> i32;
            funktion::<Melden>(geraete, platz::GERAETE_MELDEN)(geraete, &GERAETE_MELDER);
            let mut ton = Ton { geraete, regler: null_mut() };
            ton.geraet_holen();
            Some(ton)
        }
    }

    /// Standard-Gerät (neu) holen — nach WM_TON mit wparam 1
    pub fn geraet_holen(&mut self) {
        self.regler_weg();
        unsafe {
            let mut geraet: Zeiger = null_mut();
            type Holen = unsafe extern "system" fn(Zeiger, i32, i32, *mut Zeiger) -> i32;
            // eRender (0) = Wiedergabe, eMultimedia (1)
            funktion::<Holen>(self.geraete, platz::STANDARD_GERAET)(self.geraete, 0, 1, &mut geraet);
            if geraet.is_null() {
                return; // kein Lautsprecher angeschlossen
            }
            type Aktivieren = unsafe extern "system" fn(Zeiger, *const GUID, u32, *const c_void, *mut Zeiger) -> i32;
            funktion::<Aktivieren>(geraet, platz::AKTIVIEREN)(
                geraet,
                &IID_LAUTSTAERKE,
                CLSCTX_ALL,
                null(),
                &mut self.regler,
            );
            freigeben(geraet);
            if !self.regler.is_null() {
                type Melden = unsafe extern "system" fn(Zeiger, *const Melder) -> i32;
                funktion::<Melden>(self.regler, platz::MELDEN)(self.regler, &LAUTSTAERKE_MELDER);
            }
        }
    }

    fn regler_weg(&mut self) {
        if !self.regler.is_null() {
            unsafe {
                type Melden = unsafe extern "system" fn(Zeiger, *const Melder) -> i32;
                funktion::<Melden>(self.regler, platz::ABMELDEN)(self.regler, &LAUTSTAERKE_MELDER);
                freigeben(self.regler);
            }
            self.regler = null_mut();
        }
    }

    /// Abmelden und freigeben. Absichtlich kein `Drop`: Beim Programmende räumt Windows selbst auf —
    /// dort noch Audio-Funktionen aufzurufen, kann das Beenden blockieren.
    pub fn schliessen(mut self) {
        self.regler_weg();
        unsafe {
            type Melden = unsafe extern "system" fn(Zeiger, *const Melder) -> i32;
            funktion::<Melden>(self.geraete, platz::GERAETE_ABMELDEN)(self.geraete, &GERAETE_MELDER);
            freigeben(self.geraete);
        }
    }

    /// (Lautstärke 0..1, stumm?) — None ohne Wiedergabegerät
    pub fn lesen(&self) -> Option<(f32, bool)> {
        if self.regler.is_null() {
            return None;
        }
        let (mut wert, mut stumm) = (0.0f32, 0i32);
        unsafe {
            type Lesen = unsafe extern "system" fn(Zeiger, *mut f32) -> i32;
            type Stumm = unsafe extern "system" fn(Zeiger, *mut i32) -> i32;
            if funktion::<Lesen>(self.regler, platz::LESEN)(self.regler, &mut wert) < 0 {
                return None;
            }
            funktion::<Stumm>(self.regler, platz::STUMM_LESEN)(self.regler, &mut stumm);
        }
        Some((wert.clamp(0.0, 1.0), stumm != 0))
    }

    pub fn setzen(&self, wert: f32) {
        if !self.regler.is_null() {
            type Setzen = unsafe extern "system" fn(Zeiger, f32, *const GUID) -> i32;
            unsafe {
                funktion::<Setzen>(self.regler, platz::SETZEN)(self.regler, wert.clamp(0.0, 1.0), null());
            }
        }
    }

    pub fn stumm_setzen(&self, stumm: bool) {
        if !self.regler.is_null() {
            type Setzen = unsafe extern "system" fn(Zeiger, i32, *const GUID) -> i32;
            unsafe {
                funktion::<Setzen>(self.regler, platz::STUMM_SETZEN)(self.regler, stumm as i32, null());
            }
        }
    }
}

// ── Die zwei Melder ─────────────────────────────────────────
//
// Sie leben so lange wie das Programm (static) → Zählen von Verweisen ist nicht nötig.
// Windows ruft sie aus eigenen Threads auf, darum tun sie nichts, außer eine Nachricht zu schicken.

static FENSTER: AtomicIsize = AtomicIsize::new(0);

#[repr(C)]
struct Melder {
    tabelle: &'static [Eintrag; 8],
}

/// Ein Platz in der Tabelle: irgendeine Funktion
#[derive(Clone, Copy)]
#[repr(transparent)]
struct Eintrag(*const c_void);
unsafe impl Sync for Eintrag {}

const LEER: Eintrag = Eintrag(null());

static LAUTSTAERKE_MELDER: Melder = Melder {
    tabelle: &[
        Eintrag(lautstaerke_frage as *const c_void),
        Eintrag(verweis as *const c_void),
        Eintrag(verweis as *const c_void),
        Eintrag(lautstaerke_neu as *const c_void), // OnNotify
        LEER,
        LEER,
        LEER,
        LEER,
    ],
};

static GERAETE_MELDER: Melder = Melder {
    tabelle: &[
        Eintrag(geraete_frage as *const c_void),
        Eintrag(verweis as *const c_void),
        Eintrag(verweis as *const c_void),
        Eintrag(zustand_neu as *const c_void),  // OnDeviceStateChanged
        Eintrag(egal as *const c_void),         // OnDeviceAdded
        Eintrag(egal as *const c_void),         // OnDeviceRemoved
        Eintrag(standard_neu as *const c_void), // OnDefaultDeviceChanged
        Eintrag(eigenschaft as *const c_void),  // OnPropertyValueChanged
    ],
};

unsafe fn frage(ich: Zeiger, iid: *const GUID, ergebnis: *mut Zeiger, meine: &GUID) -> i32 {
    let gleich = |a: &GUID, b: &GUID| (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4);
    if gleich(&*iid, meine) || gleich(&*iid, &IID_UNKNOWN) {
        *ergebnis = ich;
        0
    } else {
        *ergebnis = null_mut();
        0x8000_4002u32 as i32 // E_NOINTERFACE
    }
}

unsafe extern "system" fn lautstaerke_frage(ich: Zeiger, iid: *const GUID, ergebnis: *mut Zeiger) -> i32 {
    frage(ich, iid, ergebnis, &IID_LAUTSTAERKE_MELDER)
}

unsafe extern "system" fn geraete_frage(ich: Zeiger, iid: *const GUID, ergebnis: *mut Zeiger) -> i32 {
    frage(ich, iid, ergebnis, &IID_GERAETE_MELDER)
}

/// AddRef / Release
unsafe extern "system" fn verweis(_ich: Zeiger) -> u32 {
    1
}

fn melden(was: usize) {
    unsafe {
        PostMessageW(FENSTER.load(Ordering::Relaxed) as HWND, WM_TON, was, 0);
    }
}

unsafe extern "system" fn lautstaerke_neu(_ich: Zeiger, _daten: *const c_void) -> i32 {
    melden(0);
    0
}

unsafe extern "system" fn zustand_neu(_ich: Zeiger, _geraet: *const u16, _zustand: u32) -> i32 {
    0
}

unsafe extern "system" fn egal(_ich: Zeiger, _geraet: *const u16) -> i32 {
    0
}

unsafe extern "system" fn standard_neu(_ich: Zeiger, fluss: i32, rolle: i32, _geraet: *const u16) -> i32 {
    if fluss == 0 && rolle == 1 {
        melden(1);
    }
    0
}

/// Der zweite Wert ist eigentlich eine 20 Byte große Struktur — die übergibt Windows (64 Bit) als Zeiger
unsafe extern "system" fn eigenschaft(_ich: Zeiger, _geraet: *const u16, _was: *const c_void) -> i32 {
    0
}
