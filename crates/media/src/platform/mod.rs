//! Bagian yang berbeda antara Linux dan Windows.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod v4l2_camera;
#[cfg(target_os = "linux")]
pub use {linux::*, v4l2_camera::*};
#[cfg(windows)]
mod shared_camera;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use {shared_camera::*, windows::*};

/// Tangkapan portal desktop yang sedang berjalan. Keluarannya RGBA mentah berukuran tetap.
pub struct Portal {
    pub child: std::process::Child,
    pub size: (usize, usize),
    /// Sesi berbagi layar berakhir begitu nilai ini dibuang.
    pub session: Box<dyn std::any::Any + Send>,
}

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
