//! Penerima gambar layar dari PipeWire. Pustakanya dimuat saat berjalan, jadi aplikasi tetap terbuka di komputer tanpa PipeWire.
use super::gpu_frame::{Gpu, Image, Plane};
use super::pod::{self, Pod};
use crate::frame::Frame;
use anyhow::{Context, Result};
use crossbeam_channel::{RecvTimeoutError, Sender};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Sisi terpanjang gambar yang diteruskan, sama seperti sumber lain.
const LONGEST: usize = 1920;
/// Batas waktu untuk menyepakati format dan menerima gambar pertama.
const PATIENCE: Duration = Duration::from_secs(5);

macro_rules! library {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Lib { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* _file: libloading::Library }
        impl Lib {
            fn open() -> Result<Self> {
                const HELP: &str = "tangkapan layar di Wayland butuh PipeWire. Pasang paket pipewire lewat pengelola paket";
                // SAFETY: libpipewire tidak menjalankan apa pun saat dimuat, dan tipe setiap fungsi mengikuti pipewire/*.h.
                unsafe {
                    let file = libloading::Library::new("libpipewire-0.3.so.0").context(HELP)?;
                    Ok(Self { $($name: *file.get(concat!(stringify!($name), "\0").as_bytes()).context(HELP)?,)* _file: file })
                }
            }
        }
    };
}

library! {
    pw_init: fn(*mut c_int, *mut *mut *mut c_char);
    pw_get_library_version: fn() -> *const c_char;
    pw_thread_loop_new: fn(*const c_char, *const c_void) -> *mut c_void;
    pw_thread_loop_destroy: fn(*mut c_void);
    pw_thread_loop_start: fn(*mut c_void) -> c_int;
    pw_thread_loop_stop: fn(*mut c_void);
    pw_thread_loop_lock: fn(*mut c_void);
    pw_thread_loop_unlock: fn(*mut c_void);
    pw_thread_loop_get_loop: fn(*mut c_void) -> *mut c_void;
    pw_context_new: fn(*mut c_void, *mut c_void, usize) -> *mut c_void;
    pw_context_destroy: fn(*mut c_void);
    pw_context_connect_fd: fn(*mut c_void, c_int, *mut c_void, usize) -> *mut c_void;
    pw_core_disconnect: fn(*mut c_void) -> c_int;
    pw_properties_new_string: fn(*const c_char) -> *mut c_void;
    pw_stream_new: fn(*mut c_void, *const c_char, *mut c_void) -> *mut c_void;
    pw_stream_destroy: fn(*mut c_void);
    pw_stream_add_listener: fn(*mut c_void, *mut Hook, *const Events, *mut c_void);
    pw_stream_connect: fn(*mut c_void, c_int, u32, c_int, *const *const u64, u32) -> c_int;
    pw_stream_update_params: fn(*mut c_void, *const *const u64, u32) -> c_int;
    pw_stream_dequeue_buffer: fn(*mut c_void) -> *mut PwBuffer;
    pw_stream_queue_buffer: fn(*mut c_void, *mut PwBuffer) -> c_int;
}

/// `struct spa_hook`, diisi oleh PipeWire.
#[repr(C)]
struct Hook([*mut c_void; 6]);

#[repr(C)]
struct Events {
    version: u32,
    destroy: *const c_void,
    state_changed: unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char),
    control_info: *const c_void,
    io_changed: *const c_void,
    param_changed: unsafe extern "C" fn(*mut c_void, u32, *const u8),
    add_buffer: *const c_void,
    remove_buffer: *const c_void,
    process: unsafe extern "C" fn(*mut c_void),
    drained: *const c_void,
}

#[repr(C)]
struct PwBuffer {
    buffer: *const SpaBuffer,
}

#[repr(C)]
struct SpaBuffer {
    n_metas: u32,
    n_datas: u32,
    metas: *const Meta,
    datas: *const Data,
}

#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: *const c_void,
}

#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    map_offset: u32,
    max_size: u32,
    data: *const u8,
    chunk: *const Chunk,
}

#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

const STATE_ERROR: c_int = -1;
const STATE_UNCONNECTED: c_int = 0;
/// Sambungkan sendiri, petakan memori biasa, dan jangan pindah ke sumber lain saat layarnya hilang.
const FLAGS: c_int = 1 | 1 << 2 | 1 << 7;
const META_HEADER: u32 = 1;
const META_CROP: u32 = 2;
const DATA_DMABUF: u32 = 3;
const CORRUPTED: i32 = 1;

/// Jenis memori yang ditawarkan ke kompositor.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Offer {
    /// Memori biasa. Didukung GNOME, KDE, dan sway.
    Memory,
    /// Memori GPU dalam susunan apa pun yang bisa dibuka driver. `sure` menerima gambar pertama yang seluruhnya hitam.
    Gpu { sure: bool },
    /// Memori GPU yang tersusun baris demi baris, jadi bisa dibaca prosesor. niri 26.04 hanya memberi memori GPU.
    Linear,
}

enum Event {
    State(c_int, String),
    Agreed,
    First,
    Unreadable(String),
}

/// Hasil satu tawaran.
enum End {
    Stopped,
    /// Tidak ada gambar yang bisa dibaca, jadi tawaran berikutnya dicoba.
    Refused(String),
    /// Layar sempat tampil lalu berakhir.
    Over(String),
}

struct Receiver<'a> {
    lib: &'a Lib,
    stream: *mut c_void,
    offer: Offer,
    format: Option<pod::Format>,
    gpu: Option<Gpu>,
    publish: Arc<dyn Fn(Frame) + Send + Sync>,
    tx: Sender<Event>,
    started: bool,
}

/// Versi PipeWire dan jumlah GPU yang gambarnya bisa dibuka, untuk laporan perangkat.
pub fn check() -> Result<String> {
    let lib = Lib::open()?;
    // SAFETY: fungsi ini mengembalikan teks tetap milik pustakanya.
    let version = unsafe { CStr::from_ptr((lib.pw_get_library_version)()) }.to_string_lossy().into_owned();
    let gpu = Gpu::open().map_or_else(|e| format!("tidak terbaca ({e:#})"), |g| g.names());
    Ok(format!("siap, PipeWire {version}, GPU: {gpu}"))
}

struct Loop<'a>(&'a Lib, *mut c_void);
impl Loop<'_> {
    /// Menjalankan `f` selagi thread PipeWire menunggu, supaya datanya tidak dipakai bersamaan.
    fn locked<T>(&self, f: impl FnOnce() -> T) -> T {
        // SAFETY: loop hidup selama nilai ini ada, dan kunci selalu dilepas oleh thread yang sama.
        unsafe { (self.0.pw_thread_loop_lock)(self.1) };
        let r = f();
        // SAFETY: sama seperti di atas.
        unsafe { (self.0.pw_thread_loop_unlock)(self.1) };
        r
    }
}

/// Menerima gambar dari `node` sampai `stopped` atau layarnya berhenti dibagikan.
pub fn receive(fd: OwnedFd, node: u32, fps: u32, stopped: &dyn Fn() -> bool, publish: Arc<dyn Fn(Frame) + Send + Sync>) -> Result<()> {
    let lib = Lib::open()?;
    // SAFETY: urutan buat, pakai, lalu hancurkan mengikuti dokumentasi PipeWire. Setiap penunjuk diperiksa sebelum dipakai,
    // `connect_fd` mengambil alih fd, dan loop dihentikan sebelum isinya dihancurkan.
    unsafe {
        (lib.pw_init)(null_mut(), null_mut());
        let raw = (lib.pw_thread_loop_new)(c"layar".as_ptr(), null());
        anyhow::ensure!(!raw.is_null(), "PipeWire tidak bisa dijalankan");
        let context = (lib.pw_context_new)((lib.pw_thread_loop_get_loop)(raw), null_mut(), 0);
        if context.is_null() {
            (lib.pw_thread_loop_destroy)(raw);
            anyhow::bail!("PipeWire tidak bisa dijalankan");
        }
        let core = (lib.pw_context_connect_fd)(context, fd.into_raw_fd(), null_mut(), 0);
        let end = if core.is_null() {
            Err(anyhow::anyhow!("tidak bisa tersambung ke PipeWire: {}", std::io::Error::last_os_error()))
        } else if (lib.pw_thread_loop_start)(raw) < 0 {
            Err(anyhow::anyhow!("PipeWire tidak bisa dijalankan"))
        } else {
            offers(&Loop(&lib, raw), core, node, fps, stopped, &publish)
        };
        (lib.pw_thread_loop_stop)(raw);
        if !core.is_null() {
            (lib.pw_core_disconnect)(core);
        }
        (lib.pw_context_destroy)(context);
        (lib.pw_thread_loop_destroy)(raw);
        end
    }
}

fn offers(
    on: &Loop,
    core: *mut c_void,
    node: u32,
    fps: u32,
    stopped: &dyn Fn() -> bool,
    publish: &Arc<dyn Fn(Frame) + Send + Sync>,
) -> Result<()> {
    let mut reasons = vec![];
    for offer in [Offer::Memory, Offer::Gpu { sure: false }, Offer::Linear, Offer::Gpu { sure: true }] {
        match attempt(on, core, node, fps, offer, stopped, publish) {
            Ok(End::Stopped) => return Ok(()),
            Ok(End::Over(why)) => anyhow::bail!("berbagi layar berakhir: {why}"),
            Ok(End::Refused(why)) => reasons.push(format!("{offer:?}: {why}")),
            Err(e) => reasons.push(format!("{offer:?}: {e:#}")),
        }
        log::info!("tangkapan Wayland, {}", reasons.last().map_or("", |r| r));
    }
    anyhow::bail!("layar tidak bisa dibaca dari kompositor ini. {}", reasons.join("; "))
}

fn attempt(
    on: &Loop,
    core: *mut c_void,
    node: u32,
    fps: u32,
    offer: Offer,
    stopped: &dyn Fn() -> bool,
    publish: &Arc<dyn Fn(Frame) + Send + Sync>,
) -> Result<End> {
    let gpu = match offer {
        Offer::Gpu { .. } => Some(Gpu::open()?),
        _ => None,
    };
    let formats: Vec<Pod> = match (&gpu, offer) {
        (Some(g), _) => pod::VIDEO
            .iter()
            .map(|v| (v, g.modifiers(v.fourcc)))
            .filter(|m| !m.1.is_empty())
            .map(|(v, m)| pod::offer(&[v.id], &m, fps))
            .collect(),
        (_, Offer::Linear) => vec![pod::offer(&pod::VIDEO.map(|v| v.id), &[pod::LINEAR], fps)],
        _ => vec![pod::offer(&pod::VIDEO.map(|v| v.id), &[], fps)],
    };
    anyhow::ensure!(!formats.is_empty(), "driver GPU tidak menyebut susunan yang didukung");

    const EVENTS: Events = Events {
        version: 0,
        destroy: null(),
        state_changed,
        control_info: null(),
        io_changed: null(),
        param_changed,
        add_buffer: null(),
        remove_buffer: null(),
        process,
        drained: null(),
    };
    static LISTENER: Listener = Listener(EVENTS);
    let (tx, rx) = crossbeam_channel::unbounded();
    let me = Box::into_raw(Box::new(Receiver {
        lib: on.0,
        stream: null_mut(),
        offer,
        format: None,
        gpu,
        publish: publish.clone(),
        tx,
        started: false,
    }));
    let hook = Box::into_raw(Box::new(Hook([null_mut(); 6])));
    let list: Vec<*const u64> = formats.iter().map(|p| p.as_ptr()).collect();
    // SAFETY: `me` dan `hook` hidup sampai stream dihancurkan di bawah. Panggilan balik hanya berjalan di thread PipeWire,
    // dan thread ini hanya menyentuh keduanya selagi loop terkunci.
    let connected = on.locked(|| unsafe {
        let props = (on.0.pw_properties_new_string)(c"media.type=Video media.category=Capture media.role=Screen".as_ptr());
        let stream = (on.0.pw_stream_new)(core, c"Zionly Live Studio".as_ptr(), props);
        if stream.is_null() {
            return false;
        }
        (*me).stream = stream;
        (on.0.pw_stream_add_listener)(stream, hook, &LISTENER.0, me.cast());
        (on.0.pw_stream_connect)(stream, 0, node, FLAGS, list.as_ptr(), list.len() as u32) >= 0
    });

    let end = if connected { watch(&rx, stopped) } else { End::Refused("sambungan ditolak".into()) };
    // SAFETY: stream dihancurkan selagi loop terkunci, jadi sesudahnya tidak ada lagi panggilan balik yang memakai `me` dan `hook`.
    on.locked(|| unsafe {
        if !(*me).stream.is_null() {
            (on.0.pw_stream_destroy)((*me).stream);
        }
        drop(Box::from_raw(me));
        drop(Box::from_raw(hook));
    });
    Ok(end)
}

/// Daftar panggilan balik yang tidak pernah berubah.
struct Listener(Events);
// SAFETY: isinya hanya angka tetap, penunjuk kosong, dan alamat fungsi.
unsafe impl Sync for Listener {}

fn watch(rx: &crossbeam_channel::Receiver<Event>, stopped: &dyn Fn() -> bool) -> End {
    let (mut agreed, mut shown) = (false, false);
    let mut since = Instant::now();
    while !stopped() {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::Agreed) => {
                agreed = true;
                since = Instant::now();
            }
            Ok(Event::First) => shown = true,
            Ok(Event::Unreadable(why)) if !shown => return End::Refused(why),
            Ok(Event::Unreadable(why)) => log::warn!("gambar layar dilewati: {why}"),
            Ok(Event::State(STATE_ERROR | STATE_UNCONNECTED, why)) => {
                let why = if why.is_empty() { "dihentikan oleh sistem".into() } else { why };
                return if shown { End::Over(why) } else { End::Refused(why) };
            }
            Ok(Event::State(..)) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !shown && since.elapsed() > PATIENCE {
            return End::Refused(if agreed { "tidak ada gambar yang datang" } else { "tidak ada format yang cocok" }.into());
        }
    }
    End::Stopped
}

/// SAFETY: `me` adalah `Receiver` dari `attempt`, dan PipeWire hanya memanggil dari satu thread.
unsafe extern "C" fn state_changed(me: *mut c_void, _old: c_int, new: c_int, error: *const c_char) {
    // SAFETY: lihat di atas. `error` adalah teks C atau kosong.
    let (me, why) = unsafe {
        let why = if error.is_null() { String::new() } else { CStr::from_ptr(error).to_string_lossy().into_owned() };
        (&*me.cast::<Receiver>(), why)
    };
    let _ = me.tx.send(Event::State(new, why));
}

/// SAFETY: sama seperti `state_changed`. `param` adalah pod yang sah atau kosong.
unsafe extern "C" fn param_changed(me: *mut c_void, id: u32, param: *const u8) {
    if id != pod::PARAM_FORMAT || param.is_null() {
        return;
    }
    // SAFETY: empat bita pertama pod berisi panjang isinya, dan kepalanya delapan bita.
    let (me, bytes) = unsafe {
        let len = param.cast::<u32>().read_unaligned() as usize + 8;
        (&mut *me.cast::<Receiver>(), std::slice::from_raw_parts(param, len))
    };
    let Some(format) = pod::read_format(bytes) else { return };
    let gpu = format.modifier.is_some();
    log::info!("tangkapan Wayland: {}x{} {:?}, modifier {:x?}", format.size.0, format.size.1, me.offer, format.modifier);
    me.format = Some(format);
    let params = [pod::buffers(gpu), pod::meta(META_CROP, 16), pod::meta(META_HEADER, 32)];
    let list = params.each_ref().map(|p| p.as_ptr());
    // SAFETY: `params` hidup sampai panggilan selesai, dan PipeWire menyalin isinya.
    unsafe { (me.lib.pw_stream_update_params)(me.stream, list.as_ptr(), list.len() as u32) };
    let _ = me.tx.send(Event::Agreed);
}

/// SAFETY: sama seperti `state_changed`.
unsafe extern "C" fn process(me: *mut c_void) {
    // SAFETY: lihat di atas. Setiap buffer yang diambil selalu dikembalikan.
    unsafe {
        let me = &mut *me.cast::<Receiver>();
        let mut last: *mut PwBuffer = null_mut();
        loop {
            let next = (me.lib.pw_stream_dequeue_buffer)(me.stream);
            if next.is_null() {
                break;
            }
            // Hanya gambar terbaru yang dipakai.
            if !last.is_null() {
                (me.lib.pw_stream_queue_buffer)(me.stream, last);
            }
            last = next;
        }
        if last.is_null() {
            return;
        }
        let frame = me.read(&*(*last).buffer);
        (me.lib.pw_stream_queue_buffer)(me.stream, last);
        match frame {
            Ok(None) => {}
            Ok(Some(f)) if me.offer == (Offer::Gpu { sure: false }) && !me.started && black(&f) => {
                let _ = me.tx.send(Event::Unreadable("gambar dari GPU kosong".into()));
            }
            Ok(Some(f)) => {
                (me.publish)(f);
                if !me.started {
                    me.started = true;
                    let _ = me.tx.send(Event::First);
                }
            }
            Err(e) => {
                let _ = me.tx.send(Event::Unreadable(format!("{e:#}")));
            }
        }
    }
}

fn black(f: &Frame) -> bool {
    f.data.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3])
}

impl Receiver<'_> {
    /// `None` untuk buffer tanpa gambar baru, misalnya yang hanya mengabarkan gerakan kursor.
    ///
    /// # Safety
    /// `b` harus berasal dari `pw_stream_dequeue_buffer` dan belum dikembalikan.
    unsafe fn read(&mut self, b: &SpaBuffer) -> Result<Option<Frame>> {
        let format = self.format.context("gambar datang sebelum formatnya")?;
        if b.n_datas == 0 || b.datas.is_null() {
            return Ok(None);
        }
        // SAFETY: jumlah isi kedua daftar disebutkan oleh buffer-nya sendiri.
        let (metas, datas) = unsafe {
            let metas = if b.metas.is_null() { &[][..] } else { std::slice::from_raw_parts(b.metas, b.n_metas as usize) };
            (metas, std::slice::from_raw_parts(b.datas, b.n_datas as usize))
        };
        let d = &datas[0];
        // SAFETY: `chunk` selalu terisi pada buffer yang sudah dikirim.
        let chunk = unsafe { d.chunk.as_ref() }.context("buffer tanpa keterangan")?;
        let header = meta::<[u32; 8]>(metas, META_HEADER);
        // Ukuran pada memori GPU hanya penanda, tetapi nol tetap berarti tidak ada gambar.
        if chunk.size == 0 || chunk.flags & CORRUPTED != 0 || header.is_some_and(|h| h[0] & 2 != 0) {
            return Ok(None);
        }
        let area = area(meta::<[i32; 4]>(metas, META_CROP), format.size);
        let size = limit((area[2], area[3]));
        let stride = if chunk.stride > 0 { chunk.stride as usize } else { format.size.0 * 4 };

        if d.kind != DATA_DMABUF {
            anyhow::ensure!(!d.data.is_null(), "memori gambar tidak terpetakan");
            // SAFETY: PipeWire memetakan `max_size` bita mulai dari `data`.
            let bytes = unsafe { std::slice::from_raw_parts(d.data, d.max_size as usize) };
            let bytes = bytes.get(chunk.offset as usize..).context("letak gambar di luar buffer")?;
            return convert(bytes, stride, area, size, format.video).map(Some);
        }
        if let Some(gpu) = &mut self.gpu {
            let planes = datas.iter().filter(|d| !d.chunk.is_null()).map(|d| {
                // SAFETY: penunjuk kosong sudah disaring.
                let c = unsafe { &*d.chunk };
                Plane { fd: d.fd as i32, offset: c.offset, stride: c.stride.max(0) as u32 }
            });
            let modifier = format.modifier.context("susunan memori GPU tidak disebut")?;
            let image = Image { size: format.size, fourcc: format.video.fourcc, modifier, planes: planes.collect() };
            return Ok(Some(Frame::new(size.0, size.1, gpu.read(&image, area, size)?)));
        }
        let map = Map::new(d.fd as i32)?;
        let start = d.map_offset as usize + chunk.offset as usize;
        let bytes = map.bytes().get(start..).context("letak gambar di luar buffer")?;
        convert(bytes, stride, area, size, format.video).map(Some)
    }
}

fn meta<T: Copy>(metas: &[Meta], kind: u32) -> Option<T> {
    let m = metas.iter().find(|m| m.kind == kind && m.size as usize >= size_of::<T>() && !m.data.is_null())?;
    // SAFETY: ukurannya sudah dicocokkan, dan `T` hanya dipakai untuk larik angka.
    Some(unsafe { m.data.cast::<T>().read_unaligned() })
}

/// Bagian buffer yang berisi gambar: x, y, lebar, tinggi. Jendela sering lebih kecil daripada buffer-nya.
fn area(crop: Option<[i32; 4]>, (w, h): (usize, usize)) -> [usize; 4] {
    let whole = [0, 0, w, h];
    let Some(c) = crop else { return whole };
    let c = c.map(|v| v.max(0) as usize);
    if c[2] == 0 || c[3] == 0 || c[0] + c[2] > w || c[1] + c[3] > h { whole } else { c }
}

fn limit((w, h): (usize, usize)) -> (usize, usize) {
    let long = w.max(h);
    if long <= LONGEST {
        return (w, h);
    }
    let fit = |n: usize| (n * LONGEST).div_ceil(long).max(1);
    (fit(w), fit(h))
}

/// Memori GPU yang dipetakan supaya bisa dibaca prosesor.
struct Map {
    fd: c_int,
    data: *mut c_void,
    len: usize,
}

impl Map {
    fn new(fd: c_int) -> Result<Self> {
        // SAFETY: panggilan sistem biasa. Hasilnya diperiksa sebelum dipakai.
        unsafe {
            let len = libc::lseek(fd, 0, libc::SEEK_END);
            anyhow::ensure!(len > 0, "ukuran memori GPU tidak diketahui");
            let data = libc::mmap(null_mut(), len as usize, libc::PROT_READ, libc::MAP_SHARED, fd, 0);
            anyhow::ensure!(data != libc::MAP_FAILED, "memori GPU tidak bisa dibaca: {}", std::io::Error::last_os_error());
            let map = Self { fd, data, len: len as usize };
            map.sync(0);
            Ok(map)
        }
    }

    /// Memberi tahu driver kapan prosesor mulai (0) dan selesai (4) membaca, supaya isinya tidak basi.
    fn sync(&self, step: u64) {
        const READ: u64 = 1;
        // DMA_BUF_IOCTL_SYNC
        const SYNC: libc::c_ulong = 0x4008_6200;
        let flags = READ | step;
        // SAFETY: `flags` sama bentuknya dengan struct dma_buf_sync dan hidup selama panggilan.
        while unsafe { libc::ioctl(self.fd, SYNC, &flags) } < 0 {
            let e = std::io::Error::last_os_error();
            // Penanda ini hanya untuk memori GPU sungguhan. Memori bersama biasa menolaknya dan tetap boleh dibaca.
            if !matches!(e.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                break;
            }
        }
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: `len` bita terpetakan selama nilai ini hidup.
        unsafe { std::slice::from_raw_parts(self.data.cast(), self.len) }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        self.sync(4);
        // SAFETY: alamat dan panjangnya berasal dari mmap di atas.
        unsafe { libc::munmap(self.data, self.len) };
    }
}

/// Mengubah gambar mentah menjadi RGBA, sekaligus mengecilkannya bila perlu.
fn convert(src: &[u8], stride: usize, [x, y, w, h]: [usize; 4], (ow, oh): (usize, usize), v: pod::Video) -> Result<Frame> {
    use rayon::prelude::*;
    let end = (y + h - 1).checked_mul(stride).and_then(|n| n.checked_add((x + w) * 4));
    anyhow::ensure!(stride >= (x + w) * 4 && end.is_some_and(|e| e <= src.len()), "gambar lebih besar daripada buffer-nya");
    let line = |r: usize| &src[(y + r) * stride + x * 4..][..w * 4];
    let order = |p: [u8; 4]| {
        let [a, g, b, alpha] = p;
        let (r, b) = if v.blue_first { (b, a) } else { (a, b) };
        [r, g, b, if v.alpha { alpha } else { 255 }]
    };
    let mut out = vec![0; ow * oh * 4];
    if (ow, oh) == (w, h) {
        out.par_chunks_mut(ow * 4).enumerate().for_each(|(r, row)| {
            for (d, s) in row.as_chunks_mut::<4>().0.iter_mut().zip(line(r).as_chunks::<4>().0) {
                *d = order(*s);
            }
        });
        return Ok(Frame::new(ow, oh, out));
    }
    // Letak titik asal dalam 1/256 piksel, dihitung dari tengah piksel.
    let from = |i: usize, n: usize, of: usize| (((2 * i + 1) * n * 128 / of).saturating_sub(128)).min((n - 1) * 256);
    let cols: Vec<(usize, u32)> = (0..ow).map(|i| from(i, w, ow)).map(|p| (p / 256, (p % 256) as u32)).collect();
    out.par_chunks_mut(ow * 4).enumerate().for_each(|(r, row)| {
        let p = from(r, h, oh);
        // Disalin lebih dulu karena memori GPU lambat dibaca berulang kali.
        let (a, b) = (line(p / 256).to_vec(), line((p / 256 + 1).min(h - 1)).to_vec());
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        let fy = (p % 256) as u32;
        for (d, &(c, fx)) in row.as_chunks_mut::<4>().0.iter_mut().zip(&cols) {
            let n = (c + 1).min(w - 1);
            *d = order(std::array::from_fn(|k| {
                let mix = |q: &[[u8; 4]]| q[c][k] as u32 * (256 - fx) + q[n][k] as u32 * fx;
                ((mix(a) * (256 - fy) + mix(b) * fy + (1 << 15)) >> 16) as u8
            }));
        }
    });
    Ok(Frame::new(ow, oh, out))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// 4x2 piksel dengan jarak baris 20 bita. Isi tiap piksel: kolom, baris, 9, 0.
    fn picture() -> Vec<u8> {
        let row = |y: u8| (0..4).flat_map(move |x| [x, y, 9, 0]).chain([255; 4]);
        (0..2).flat_map(row).collect()
    }

    #[test]
    fn reorders_colours_and_crops() {
        let f = convert(&picture(), 20, [1, 1, 2, 1], (2, 1), pod::VIDEO[0]).unwrap();
        assert_eq!((f.w, f.h, &f.data[..]), (2, 1, &[9, 1, 1, 255, 9, 1, 2, 255][..]));
    }

    #[test]
    fn shrinks_smoothly() {
        let src: Vec<u8> = [0, 100, 200, 100].iter().flat_map(|v| [*v; 4]).collect();
        let f = convert(&src, 16, [0, 0, 4, 1], (2, 1), pod::VIDEO[0]).unwrap();
        assert_eq!(f.data[..], [50, 50, 50, 255, 150, 150, 150, 255]);
    }

    #[test]
    fn refuses_pictures_larger_than_their_memory() {
        assert!(convert(&picture(), 20, [0, 0, 4, 3], (4, 3), pod::VIDEO[0]).is_err());
        assert!(convert(&picture(), 12, [0, 0, 4, 2], (4, 2), pod::VIDEO[0]).is_err());
    }

    #[test]
    fn keeps_the_wanted_area_inside_the_picture() {
        assert_eq!(area(None, (100, 50)), [0, 0, 100, 50]);
        assert_eq!(area(Some([10, 5, 20, 20]), (100, 50)), [10, 5, 20, 20]);
        let [x, y, w, h] = area(Some([90, -5, 500, 500]), (100, 50));
        assert!(x + w <= 100 && y + h <= 50 && w > 0 && h > 0);
        assert_eq!((limit((1920, 1200)), limit((3840, 2160)), limit((1440, 2880))), ((1920, 1200), (1920, 1080), (960, 1920)));
    }
}
