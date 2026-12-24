//! Bagian yang berbeda antara Linux dan Windows.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// Perangkat, monitor, atau jendela yang bisa dipilih.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

pub fn choice(id: impl Into<String>, name: impl Into<String>) -> Choice {
    Choice { id: id.into(), name: name.into() }
}

pub(crate) fn args<const N: usize>(a: [&str; N]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}
