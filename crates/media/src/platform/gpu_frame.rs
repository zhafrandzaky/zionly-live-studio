//! Membuka gambar di memori GPU (DMA-BUF) lewat EGL, lalu menyalinnya ke memori biasa.
//! Susunan memorinya berbeda di tiap GPU, jadi hanya driver GPU itu sendiri yang bisa membacanya.
use super::pod;
use anyhow::{Context, Result};
use glow::HasContext;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
type Attr = isize;

const PLATFORM_DEVICE: u32 = 0x313F;
const VENDOR: i32 = 0x3053;
const EXTENSIONS: i32 = 0x3055;
const OPENGL_ES_API: u32 = 0x30A0;
const CONTEXT_VERSION: i32 = 0x3098;
const NONE: i32 = 0x3038;
const LINUX_DMA_BUF: u32 = 0x3270;
const WIDTH: Attr = 0x3057;
const HEIGHT: Attr = 0x3056;
const FOURCC: Attr = 0x3271;
/// fd, letak, dan jarak antarbaris tiap bidang.
const PLANE: [[Attr; 3]; 4] = [[0x3272, 0x3273, 0x3274], [0x3275, 0x3276, 0x3277], [0x3278, 0x3279, 0x327A], [0x3440, 0x3441, 0x3442]];
const MODIFIER: [Attr; 4] = [0x3443, 0x3445, 0x3447, 0x3449];
const TEXTURE_EXTERNAL: u32 = 0x8D65;
/// "Susunan tidak disebut". Isinya tidak bisa dipastikan, jadi tidak pernah diminta.
const UNKNOWN: u64 = 0x00ff_ffff_ffff_ffff;

macro_rules! egl {
    ($($name:ident: fn($($arg:ty),*) -> $ret:ty;)*) => {
        #[expect(non_snake_case, reason = "namanya sama dengan di EGL")]
        struct Egl { $($name: unsafe extern "C" fn($($arg),*) -> $ret,)* find: unsafe extern "C" fn(*const c_char) -> Handle, _file: libloading::Library }
        #[expect(non_snake_case, reason = "namanya sama dengan di EGL")]
        impl Egl {
            fn open() -> Result<Self> {
                // SAFETY: tipe setiap fungsi mengikuti EGL/egl.h dan EGL/eglext.h, dan alamat kosong ditolak.
                unsafe {
                    let file = libloading::Library::new("libEGL.so.1").context("libEGL tidak terpasang")?;
                    let find: unsafe extern "C" fn(*const c_char) -> Handle = *file.get(b"eglGetProcAddress\0")?;
                    $(
                        let at = find(concat!(stringify!($name), "\0").as_ptr().cast());
                        anyhow::ensure!(!at.is_null(), "driver GPU tidak punya {}", stringify!($name));
                        let $name = std::mem::transmute::<Handle, unsafe extern "C" fn($($arg),*) -> $ret>(at);
                    )*
                    Ok(Self { $($name,)* find, _file: file })
                }
            }
        }
    };
}

egl! {
    eglQueryDevicesEXT: fn(i32, *mut Handle, *mut i32) -> u32;
    eglGetPlatformDisplayEXT: fn(u32, Handle, *const i32) -> Handle;
    eglInitialize: fn(Handle, *mut i32, *mut i32) -> u32;
    eglQueryString: fn(Handle, i32) -> *const c_char;
    eglBindAPI: fn(u32) -> u32;
    eglCreateContext: fn(Handle, Handle, Handle, *const i32) -> Handle;
    eglDestroyContext: fn(Handle, Handle) -> u32;
    eglMakeCurrent: fn(Handle, Handle, Handle, Handle) -> u32;
    eglGetError: fn() -> i32;
    eglCreateImageKHR: fn(Handle, Handle, u32, Handle, *const i32) -> Handle;
    eglDestroyImageKHR: fn(Handle, Handle) -> u32;
    eglQueryDmaBufModifiersEXT: fn(Handle, i32, i32, *mut u64, *mut u32, *mut i32) -> u32;
    glEGLImageTargetTexture2DOES: fn(u32, Handle) -> ();
}

pub struct Plane {
    pub fd: i32,
    pub offset: u32,
    pub stride: u32,
}

pub struct Image {
    pub size: (usize, usize),
    pub fourcc: u32,
    pub modifier: u64,
    pub planes: Vec<Plane>,
}

/// Satu GPU yang driver-nya bisa membuka memori GPU.
struct Card {
    display: Handle,
    name: String,
    /// Susunan yang didukung untuk setiap warna.
    modifiers: Vec<(u32, Vec<u64>)>,
    painter: Option<Painter>,
}

pub struct Gpu {
    egl: Egl,
    cards: Vec<Card>,
}

// SAFETY: konteks GL hanya aktif selama satu panggilan `read` atau `drop`, jadi boleh berpindah thread di antaranya.
unsafe impl Send for Gpu {}

impl Gpu {
    /// Mencari semua GPU. Laptop sering punya dua, dan kompositor bisa memakai yang mana saja.
    pub fn open() -> Result<Self> {
        let egl = Egl::open()?;
        let mut devices = [null_mut(); 16];
        let mut n = 0;
        // SAFETY: larik dan jumlahnya cocok.
        let ok = unsafe { (egl.eglQueryDevicesEXT)(devices.len() as i32, devices.as_mut_ptr(), &mut n) };
        anyhow::ensure!(ok != 0, "daftar GPU tidak bisa dibaca");
        let cards: Vec<_> = devices.iter().take(n.max(0) as usize).filter_map(|d| Card::open(&egl, *d)).collect();
        Ok(Self { egl, cards })
    }

    pub fn names(&self) -> String {
        if self.cards.is_empty() { "tidak ada".into() } else { self.cards.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ") }
    }

    /// Susunan khusus GPU untuk satu warna, dari semua GPU. Susunan biasa ditawarkan terpisah.
    pub fn modifiers(&self, fourcc: u32) -> Vec<u64> {
        let mut all: Vec<u64> = vec![];
        for m in self.cards.iter().flat_map(|c| &c.modifiers).filter(|m| m.0 == fourcc).flat_map(|m| &m.1) {
            if !all.contains(m) {
                all.push(*m);
            }
        }
        all
    }

    /// Menyalin bagian `area` dari gambar menjadi RGBA berukuran `size`.
    pub fn read(&mut self, image: &Image, area: [usize; 4], size: (usize, usize)) -> Result<Vec<u8>> {
        let mut why = anyhow::anyhow!("tidak ada GPU yang mengenal susunan {:x}", image.modifier);
        for i in 0..self.cards.len() {
            let c = &mut self.cards[i];
            if !c.modifiers.iter().any(|m| m.0 == image.fourcc && m.1.contains(&image.modifier)) {
                continue;
            }
            match c.read(&self.egl, image, area, size) {
                Ok(v) => {
                    // GPU yang berhasil dicoba lebih dulu untuk gambar berikutnya.
                    self.cards.swap(0, i);
                    return Ok(v);
                }
                Err(e) => why = e.context(c.name.clone()),
            }
        }
        Err(why)
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        for c in &mut self.cards {
            if let Some(p) = c.painter.take() {
                p.close(&self.egl, c.display);
            }
        }
        // Display EGL dipakai bersama oleh seluruh aplikasi, jadi sengaja tidak ditutup.
    }
}

impl Card {
    fn open(egl: &Egl, device: Handle) -> Option<Self> {
        // SAFETY: `device` berasal dari daftar EGL, dan setiap larik cocok dengan jumlah yang disebutkan.
        unsafe {
            let display = (egl.eglGetPlatformDisplayEXT)(PLATFORM_DEVICE, device, null());
            if display.is_null() || (egl.eglInitialize)(display, null_mut(), null_mut()) == 0 {
                return None;
            }
            let text = |what| {
                let t = (egl.eglQueryString)(display, what);
                if t.is_null() { String::new() } else { CStr::from_ptr(t).to_string_lossy().into_owned() }
            };
            if !text(EXTENSIONS).contains("EGL_EXT_image_dma_buf_import_modifiers") {
                return None;
            }
            let ask = |fourcc: u32| {
                let mut n = 0;
                (egl.eglQueryDmaBufModifiersEXT)(display, fourcc as i32, 0, null_mut(), null_mut(), &mut n);
                let (mut list, mut external) = (vec![0; n.max(0) as usize], vec![0; n.max(0) as usize]);
                (egl.eglQueryDmaBufModifiersEXT)(display, fourcc as i32, n, list.as_mut_ptr(), external.as_mut_ptr(), &mut n);
                list.truncate(n.max(0) as usize);
                list.retain(|m| ![pod::LINEAR, UNKNOWN].contains(m));
                (fourcc, list)
            };
            let modifiers: Vec<_> = pod::VIDEO.iter().map(|v| ask(v.fourcc)).collect();
            let some = modifiers.iter().any(|m| !m.1.is_empty());
            some.then(|| Self { display, name: text(VENDOR), modifiers, painter: None })
        }
    }

    fn read(&mut self, egl: &Egl, image: &Image, area: [usize; 4], size: (usize, usize)) -> Result<Vec<u8>> {
        if self.painter.is_none() {
            self.painter = Some(Painter::open(egl, self.display)?);
        }
        let p = self.painter.as_ref().context("konteks GL")?;
        // SAFETY: konteks milik display yang sama, dan selalu dilepas lagi sebelum fungsi ini selesai.
        unsafe {
            let on = (egl.eglMakeCurrent)(self.display, null_mut(), null_mut(), p.context);
            anyhow::ensure!(on != 0, "konteks GL tidak bisa dipakai ({:x})", (egl.eglGetError)());
            let r = p.read(egl, self.display, image, area, size);
            (egl.eglMakeCurrent)(self.display, null_mut(), null_mut(), null_mut());
            r
        }
    }
}

/// Konteks GL kecil yang menggambar satu persegi.
struct Painter {
    context: Handle,
    gl: glow::Context,
    program: glow::Program,
    corners: glow::Buffer,
    source: glow::Texture,
    target: glow::Texture,
    frame: glow::Framebuffer,
}

const VERTEX: &str = "attribute vec2 at; varying vec2 uv; uniform vec4 area;
void main() { uv = area.xy + at * area.zw; gl_Position = vec4(at * 2.0 - 1.0, 0.0, 1.0); }";
const FRAGMENT: &str = "#extension GL_OES_EGL_image_external : require
precision mediump float; varying vec2 uv; uniform samplerExternalOES image;
void main() { gl_FragColor = texture2D(image, uv); }";

impl Painter {
    fn open(egl: &Egl, display: Handle) -> Result<Self> {
        // SAFETY: konteks aktif selama objek GL dibuat, lalu dilepas. Tanpa config dan permukaan, sesuai EGL_KHR_no_config_context.
        unsafe {
            (egl.eglBindAPI)(OPENGL_ES_API);
            let context = (egl.eglCreateContext)(display, null_mut(), null_mut(), [CONTEXT_VERSION, 2, NONE].as_ptr());
            anyhow::ensure!(!context.is_null(), "konteks GL tidak bisa dibuat ({:x})", (egl.eglGetError)());
            let on = (egl.eglMakeCurrent)(display, null_mut(), null_mut(), context);
            let made = if on == 0 { Err(anyhow::anyhow!("konteks GL tidak bisa dipakai")) } else { Self::build(egl, context) };
            (egl.eglMakeCurrent)(display, null_mut(), null_mut(), null_mut());
            if made.is_err() {
                (egl.eglDestroyContext)(display, context);
            }
            made
        }
    }

    /// # Safety
    /// `context` harus sedang aktif.
    unsafe fn build(egl: &Egl, context: Handle) -> Result<Self> {
        let find = |name: &str| match CString::new(name) {
            // SAFETY: nama adalah teks C yang sah.
            Ok(n) => unsafe { (egl.find)(n.as_ptr()) }.cast_const(),
            Err(_) => null(),
        };
        let bad = |e: String| anyhow::anyhow!("GL: {e}");
        // SAFETY: konteks aktif, dan semua objek dibuat di konteks ini.
        unsafe {
            let gl = glow::Context::from_loader_function(find);
            let program = gl.create_program().map_err(bad)?;
            for (kind, text) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let s = gl.create_shader(kind).map_err(bad)?;
                gl.shader_source(s, text);
                gl.compile_shader(s);
                anyhow::ensure!(gl.get_shader_compile_status(s), "GL: {}", gl.get_shader_info_log(s));
                gl.attach_shader(program, s);
                gl.delete_shader(s);
            }
            gl.bind_attrib_location(program, 0, "at");
            gl.link_program(program);
            anyhow::ensure!(gl.get_program_link_status(program), "GL: {}", gl.get_program_info_log(program));
            let corners = gl.create_buffer().map_err(bad)?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(corners));
            let quad = [0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0].map(f32::to_ne_bytes);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, quad.as_flattened(), glow::STATIC_DRAW);
            let texture = |target| {
                let t = gl.create_texture().map_err(bad)?;
                gl.bind_texture(target, Some(t));
                for (k, v) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(target, k, v as i32);
                }
                anyhow::Ok(t)
            };
            let (source, target) = (texture(TEXTURE_EXTERNAL)?, texture(glow::TEXTURE_2D)?);
            let frame = gl.create_framebuffer().map_err(bad)?;
            Ok(Self { context, gl, program, corners, source, target, frame })
        }
    }

    /// # Safety
    /// Konteks milik nilai ini harus sedang aktif.
    unsafe fn read(&self, egl: &Egl, display: Handle, i: &Image, area: [usize; 4], (w, h): (usize, usize)) -> Result<Vec<u8>> {
        let mut attrs = vec![WIDTH, i.size.0 as Attr, HEIGHT, i.size.1 as Attr, FOURCC, i.fourcc as Attr];
        anyhow::ensure!((1..=PLANE.len()).contains(&i.planes.len()), "jumlah bidang gambar tidak wajar");
        for (n, p) in i.planes.iter().enumerate() {
            attrs.extend([PLANE[n][0], p.fd as Attr, PLANE[n][1], p.offset as Attr, PLANE[n][2], p.stride as Attr]);
            attrs.extend([MODIFIER[n], (i.modifier & 0xffff_ffff) as Attr, MODIFIER[n] + 1, (i.modifier >> 32) as Attr]);
        }
        attrs.push(NONE as Attr);
        let attrs: Vec<i32> = attrs.into_iter().map(|a| a as i32).collect();
        let gl = &self.gl;
        // SAFETY: konteks aktif, `attrs` diakhiri EGL_NONE, dan `out` cukup untuk seluruh piksel.
        unsafe {
            let image = (egl.eglCreateImageKHR)(display, null_mut(), LINUX_DMA_BUF, null_mut(), attrs.as_ptr());
            anyhow::ensure!(!image.is_null(), "memori GPU ditolak driver ({:x})", (egl.eglGetError)());
            while gl.get_error() != glow::NO_ERROR {}
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.target));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA as i32,
                w as i32,
                h as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.frame));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.target), 0);
            gl.viewport(0, 0, w as i32, h as i32);
            gl.use_program(Some(self.program));
            gl.bind_texture(TEXTURE_EXTERNAL, Some(self.source));
            (egl.glEGLImageTargetTexture2DOES)(TEXTURE_EXTERNAL, image);
            let part = |n: usize, of: usize| n as f32 / of as f32;
            let place = gl.get_uniform_location(self.program, "area");
            let [x, y, aw, ah] = area;
            gl.uniform_4_f32(place.as_ref(), part(x, i.size.0), part(y, i.size.1), part(aw, i.size.0), part(ah, i.size.1));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.corners));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            let ready = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            let mut out = vec![0; w * h * 4];
            if ready {
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut out)));
            }
            let error = gl.get_error();
            (egl.eglDestroyImageKHR)(display, image);
            anyhow::ensure!(ready && error == glow::NO_ERROR, "gambar tidak bisa disalin dari GPU ({error:x})");
            Ok(out)
        }
    }

    fn close(self, egl: &Egl, display: Handle) {
        // SAFETY: menghancurkan konteks ikut menghapus seluruh objek GL di dalamnya.
        unsafe { (egl.eglDestroyContext)(display, self.context) };
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    /// Memori GPU tiruan. Driver perangkat lunak Mesa memetakan fd-nya seperti memori GPU sungguhan.
    fn buffer(bytes: &[u8]) -> OwnedFd {
        // SAFETY: nama adalah teks C, dan fd yang baru dibuat hanya dimiliki nilai ini.
        let fd = unsafe { OwnedFd::from_raw_fd(libc::memfd_create(c"uji".as_ptr(), 0)) };
        std::io::Write::write_all(&mut std::fs::File::from(fd.try_clone().unwrap()), bytes).unwrap();
        fd
    }

    #[test]
    fn copies_the_wanted_part_from_gpu_memory() {
        let egl = Egl::open().unwrap();
        let mut devices = [null_mut(); 16];
        let mut n = 0;
        // SAFETY: larik dan jumlahnya cocok.
        assert_ne!(unsafe { (egl.eglQueryDevicesEXT)(16, devices.as_mut_ptr(), &mut n) }, 0);
        // SAFETY: perangkat berasal dari daftar di atas.
        let display = unsafe { (egl.eglGetPlatformDisplayEXT)(PLATFORM_DEVICE, devices[n as usize - 1], null()) };
        // SAFETY: display yang sah.
        assert_ne!(unsafe { (egl.eglInitialize)(display, null_mut(), null_mut()) }, 0);
        let mut card = Card { display, name: "uji".into(), modifiers: vec![], painter: None };

        // 64x64 BGRx dengan jarak baris 512 bita: merah naik ke kanan, hijau naik ke bawah.
        let (w, h, stride) = (64, 64, 512);
        let mut bytes = vec![0; stride * h];
        for (y, row) in bytes.chunks_mut(stride).enumerate() {
            for (x, p) in row[..w * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *p = [7, y as u8 * 4, x as u8 * 4, 0];
            }
        }
        let fd = buffer(&bytes);
        let planes = vec![Plane { fd: fd.as_raw_fd(), offset: 0, stride: stride as u32 }];
        let image = Image { size: (w, h), fourcc: pod::VIDEO[0].fourcc, modifier: pod::LINEAR, planes };
        for _ in 0..3 {
            let out = card.read(&egl, &image, [16, 8, 32, 32], (32, 32)).unwrap();
            assert_eq!((&out[..4], &out[out.len() - 4..]), (&[64, 32, 7, 255][..], &[188, 156, 7, 255][..]));
        }
        let wrong = Image { modifier: 0x0100_0000_0000_0002, planes: vec![], ..image };
        assert!(card.read(&egl, &wrong, [0, 0, 64, 64], (64, 64)).is_err());
        card.painter.take().unwrap().close(&egl, display);
    }
}
