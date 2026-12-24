//! Mengikat proses peramban ke aplikasi, supaya tidak tertinggal bila aplikasi berhenti mendadak.
use std::io::Result;
use std::process::{Child, Command};

#[cfg(target_os = "linux")]
pub fn spawn(c: &mut Command) -> Result<Child> {
    use std::os::unix::process::CommandExt;
    // Sinyal dikirim saat thread pemanggil berakhir. Thread itu juga yang memiliki `Browser`.
    // SAFETY: hanya memanggil prctl, yang aman dipakai di antara fork dan exec.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        })
    };
    c.spawn()
}

#[cfg(windows)]
pub fn spawn(c: &mut Command) -> Result<Child> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::AssignProcessToJobObject;
    let child = c.spawn()?;
    if let Some(job) = *JOB {
        // SAFETY: kedua handle masih terbuka. Job tidak pernah ditutup selama aplikasi berjalan.
        if let Err(e) = unsafe { AssignProcessToJobObject(HANDLE(job as _), HANDLE(child.as_raw_handle())) } {
            log::warn!("Peramban tidak terikat ke aplikasi: {e}");
        }
    }
    Ok(child)
}

/// Windows menutup job ini, beserta isinya, begitu aplikasi berakhir dengan cara apa pun.
#[cfg(windows)]
static JOB: std::sync::LazyLock<Option<usize>> = std::sync::LazyLock::new(|| {
    use windows::Win32::System::JobObjects::*;
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `info` hidup selama panggilan, dan ukurannya sesuai jenis yang diminta.
    let made = unsafe {
        CreateJobObjectW(None, None).and_then(|job| {
            let size = size_of_val(&info) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as _, size).map(|()| job.0 as usize)
        })
    };
    made.inspect_err(|e| log::warn!("Job Windows gagal dibuat: {e}")).ok()
});
