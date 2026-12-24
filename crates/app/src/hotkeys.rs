//! Pintasan global, tetap bekerja saat pemain sedang di dalam game.
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Scene(usize),
    MuteMics,
    Record,
    Replay,
}

pub const HELP: &[(&str, &str)] = &[
    ("Ctrl+Alt+1 sampai 9", "Pindah ke adegan"),
    ("Ctrl+Alt+M", "Bisukan semua mikrofon"),
    ("Ctrl+Alt+R", "Mulai atau hentikan rekaman"),
    ("Ctrl+Alt+P", "Simpan putar ulang"),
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
        for (code, action) in scenes.chain([(Code::KeyM, Action::MuteMics), (Code::KeyR, Action::Record), (Code::KeyP, Action::Replay)]) {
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
