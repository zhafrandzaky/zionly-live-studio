//! Pintasan global, tetap bekerja saat pemain sedang di dalam game.
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Scene(usize),
    MuteMics,
    Record,
    Replay,
    Effect(Trick),
}

/// Efek dinamis menurut namanya. Sumbernya ditentukan saat dijalankan.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trick {
    Focus,
    Spotlight,
    Punch,
    Shake,
}

pub const HELP: &[(&str, &str)] = &[
    ("Ctrl+Alt+1 sampai 9", "Pindah ke adegan"),
    ("Ctrl+Alt+M", "Bisukan semua mikrofon"),
    ("Ctrl+Alt+R", "Mulai atau hentikan rekaman"),
    ("Ctrl+Alt+P", "Simpan putar ulang"),
    ("Ctrl+Alt+F", "Fokus ke sumber, atau kembali"),
    ("Ctrl+Alt+S", "Sorot sumber, atau kembali"),
    ("Ctrl+Alt+Z", "Zoom sekejap"),
    ("Ctrl+Alt+G", "Getar"),
];

const DIGITS: [Code; 9] =
    [Code::Digit1, Code::Digit2, Code::Digit3, Code::Digit4, Code::Digit5, Code::Digit6, Code::Digit7, Code::Digit8, Code::Digit9];

pub struct Hotkeys {
    _manager: GlobalHotKeyManager,
    actions: Vec<(u32, Action)>,
}

impl Hotkeys {
    /// Harus dipanggil dari thread antarmuka.
    pub fn register() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let scenes = DIGITS.into_iter().enumerate().map(|(n, c)| (c, Action::Scene(n)));
        let mut actions = vec![];
        let others = [
            (Code::KeyM, Action::MuteMics),
            (Code::KeyR, Action::Record),
            (Code::KeyP, Action::Replay),
            (Code::KeyF, Action::Effect(Trick::Focus)),
            (Code::KeyS, Action::Effect(Trick::Spotlight)),
            (Code::KeyZ, Action::Effect(Trick::Punch)),
            (Code::KeyG, Action::Effect(Trick::Shake)),
        ];
        for (code, action) in scenes.chain(others) {
            let key = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), code);
            match manager.register(key) {
                Ok(()) => actions.push((key.id(), action)),
                Err(e) => log::warn!("pintasan {action:?}: {e}"),
            }
        }
        if actions.is_empty() { Err("semua pintasan sudah dipakai aplikasi lain".into()) } else { Ok(Self { _manager: manager, actions }) }
    }

    pub fn poll(&self) -> Vec<Action> {
        GlobalHotKeyEvent::receiver()
            .try_iter()
            .filter(|e| e.state == HotKeyState::Pressed)
            .filter_map(|e| self.actions.iter().find(|(id, _)| *id == e.id).map(|(_, a)| *a))
            .collect()
    }
}
