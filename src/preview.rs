//! The seek bar's preview picture (MPC-HC Options → Theme "video preview on seek bar hover"):
//! a second, hidden mpv in its own thread opens the same file and seeks to the time under the
//! pointer (to the nearest keyframe, which is quick).
//!
//! On macOS the thread has its own private OpenGL context, and mpv's renderer (gpu-next) draws
//! the frame into a small framebuffer there, so Dolby Vision and HDR colours come out as in the
//! main video. The context must be its own: two mpv renderers on the window's context change
//! each other's GL state, which garbled subtitles and could crash. Elsewhere mpv writes a
//! software screenshot (no Dolby Vision colours). Only local files: a network stream or a file
//! on a network share is not opened twice.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use super::read_png;
use crate::mpv::{self, Mpv};

const PLAYBACK_RESTART: i32 = 21;
/// The preview's width in pixels.
pub const WIDTH: u32 = 240;

struct Shot {
    path: String,
    time: f64,
    image: egui::ColorImage,
}

pub struct Preview {
    tx: Sender<(String, f64)>,
    rx: Receiver<Shot>,
    /// the last request, so the same one is not sent again
    asked: Option<(String, f64)>,
    /// the latest picture: for which file and time
    pub shown: Option<(String, f64, egui::TextureHandle)>,
}

impl Preview {
    pub fn start(ctx: &egui::Context) -> Preview {
        let (tx, rx_req) = channel::<(String, f64)>();
        let (tx_shot, rx) = channel::<Shot>();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("seek-preview".into())
            .spawn(move || worker(rx_req, tx_shot, ctx))
            .ok();
        Preview { tx, rx, asked: None, shown: None }
    }

    /// Asks for the picture at `time` in `path` (only the latest request is worked on).
    pub fn ask(&mut self, path: &str, time: f64) {
        let req = (path.to_string(), time);
        if self.asked.as_ref() != Some(&req) {
            self.asked = Some(req.clone());
            let _ = self.tx.send(req);
        }
    }

    /// Takes the pictures that arrived.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(s) = self.rx.try_recv() {
            let tex = ctx.load_texture("seek-preview", s.image, egui::TextureOptions::LINEAR);
            self.shown = Some((s.path, s.time, tex));
        }
    }
}

/// Waits for an mpv event; `tick` runs in between (draws frames mpv hands to the renderer, so
/// its video output does not wait for us).
fn wait_for(m: &Mpv, event: i32, limit: Duration, gpu: &mut Option<G>) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        while let Some(e) = m.next_event() {
            if e.event_id == event {
                return true;
            }
            if e.event_id == mpv::EVENT_END_FILE && event == mpv::EVENT_FILE_LOADED {
                return false;
            }
        }
        if let Some(g) = gpu.as_mut() {
            g.drain(m);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    false
}

fn options(gpu: bool, vf: &str) -> Vec<(&str, &str)> {
    let mut opts: Vec<(&str, &str)> = vec![
        ("vo", if gpu { "libmpv" } else { "null" }),
        ("ao", "null"),
        ("aid", "no"),
        ("sid", "no"),
        ("pause", "yes"),
        ("idle", "yes"),
        ("keep-open", "always"),
        ("config", "no"),
        ("terminal", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("resume-playback", "no"),
        ("hwdec", "no"),
        ("hr-seek", "no"),
        ("vd-lavc-threads", "2"),
    ];
    if !gpu {
        opts.extend([("vf", vf), ("screenshot-format", "png"), ("screenshot-png-compression", "1")]);
    }
    opts
}

fn worker(rx: Receiver<(String, f64)>, tx: Sender<Shot>, ctx: egui::Context) {
    let vf = format!("scale=w={WIDTH}:h=-2");
    #[cfg(target_os = "macos")]
    let mut gpu: Option<G> = gpu::Gpu::new().ok();
    #[cfg(not(target_os = "macos"))]
    let mut gpu: Option<G> = None;

    // with the GPU: mpv's render context on this thread's own GL context, else a software shot
    let mut m = None;
    if let Some(g) = &gpu {
        if let Ok(mut mm) = Mpv::new(&options(true, &vf), Box::new(|| {})) {
            if mm.init_gl(g.get_proc()).is_ok() {
                m = Some(mm);
            }
        }
    }
    if m.is_none() {
        gpu = None;
        m = Mpv::new(&options(false, &vf), Box::new(|| {})).ok();
    }
    let Some(m) = m else { return };

    let file: PathBuf = std::env::temp_dir().join(format!("mormiplayer-preview-{}.png", std::process::id()));
    let mut loaded = String::new();
    while let Ok(mut req) = rx.recv() {
        // only the newest request matters
        while let Ok(r) = rx.try_recv() {
            req = r;
        }
        let (path, time) = req;
        if path != loaded {
            loaded.clear();
            if m.command(&["loadfile", &path, "replace"]).is_err() || !wait_for(&m, mpv::EVENT_FILE_LOADED, Duration::from_secs(5), &mut gpu) {
                continue;
            }
            loaded = path.clone();
        }
        let t = format!("{time}");
        if m.command(&["seek", &t, "absolute+keyframes"]).is_err() {
            continue;
        }
        if !wait_for(&m, PLAYBACK_RESTART, Duration::from_secs(3), &mut gpu) {
            continue;
        }
        let image = if let Some(g) = gpu.as_mut() {
            let (dw, dh) = (m.get_i64("dwidth").unwrap_or(16), m.get_i64("dheight").unwrap_or(9));
            let w = WIDTH as i32;
            let h = ((w as i64 * dh / dw.max(1)) as i32).clamp(16, w * 2) & !1;
            g.shot(&m, w, h)
        } else {
            let f = file.to_string_lossy().into_owned();
            if m.command(&["screenshot-to-file", &f, "video"]).is_err() {
                continue;
            }
            read_png(&file).ok().map(|(w, h, rgba)| egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba))
        };
        if let Some(image) = image {
            let _ = tx.send(Shot { path, time, image });
            ctx.request_repaint();
        }
    }
    let _ = std::fs::remove_file(&file);
    // mpv's render context goes before the GL context it lives in
    drop(m);
    drop(gpu);
}

#[cfg(target_os = "macos")]
type G = gpu::Gpu;
#[cfg(not(target_os = "macos"))]
type G = NoGpu;

#[cfg(not(target_os = "macos"))]
struct NoGpu;
#[cfg(not(target_os = "macos"))]
impl NoGpu {
    fn get_proc(&self) -> mpv::GetProc {
        unreachable!()
    }
    fn drain(&mut self, _: &Mpv) {}
    fn shot(&mut self, _: &Mpv, _: i32, _: i32) -> Option<egui::ColorImage> {
        None
    }
}

#[cfg(target_os = "macos")]
mod gpu {
    //! A private, windowless OpenGL context (CGL) for the preview thread.
    use std::ffi::{c_void, CStr};
    use std::ptr;
    use std::sync::Arc;

    use eframe::egui;
    use eframe::glow::{self, HasContext};

    use crate::mpv::{GetProc, Mpv};

    type CglPixelFormat = *mut c_void;
    type CglContext = *mut c_void;
    const PFA_ACCELERATED: i32 = 73;
    const PFA_ALLOW_OFFLINE_RENDERERS: i32 = 96;
    const PFA_OPENGL_PROFILE: i32 = 99;
    const OGLP_VERSION_GL4_CORE: i32 = 0x4100;

    #[link(name = "OpenGL", kind = "framework")]
    extern "C" {
        fn CGLChoosePixelFormat(attribs: *const i32, pix: *mut CglPixelFormat, npix: *mut i32) -> i32;
        fn CGLDestroyPixelFormat(pix: CglPixelFormat) -> i32;
        fn CGLCreateContext(pix: CglPixelFormat, share: CglContext, ctx: *mut CglContext) -> i32;
        fn CGLDestroyContext(ctx: CglContext) -> i32;
        fn CGLSetCurrentContext(ctx: CglContext) -> i32;
    }

    pub struct Gpu {
        cgl: CglContext,
        lib: Arc<libloading::Library>,
        gl: glow::Context,
        fbo: glow::Framebuffer,
        tex: glow::Texture,
        size: (i32, i32),
    }

    impl Gpu {
        pub fn new() -> Result<Gpu, String> {
            unsafe {
                let attribs = [PFA_OPENGL_PROFILE, OGLP_VERSION_GL4_CORE, PFA_ACCELERATED, PFA_ALLOW_OFFLINE_RENDERERS, 0];
                let mut pix: CglPixelFormat = ptr::null_mut();
                let mut n = 0;
                if CGLChoosePixelFormat(attribs.as_ptr(), &mut pix, &mut n) != 0 || pix.is_null() {
                    return Err("no OpenGL pixel format".into());
                }
                let mut cgl: CglContext = ptr::null_mut();
                let r = CGLCreateContext(pix, ptr::null_mut(), &mut cgl);
                CGLDestroyPixelFormat(pix);
                if r != 0 || cgl.is_null() {
                    return Err("no OpenGL context".into());
                }
                CGLSetCurrentContext(cgl);
                let lib = Arc::new(
                    libloading::Library::new("/System/Library/Frameworks/OpenGL.framework/OpenGL").map_err(|e| e.to_string())?,
                );
                let l = lib.clone();
                let gl = glow::Context::from_loader_function_cstr(move |name| lookup(&l, name));
                let fbo = gl.create_framebuffer()?;
                let tex = gl.create_texture()?;
                Ok(Gpu { cgl, lib, gl, fbo, tex, size: (0, 0) })
            }
        }

        pub fn get_proc(&self) -> GetProc {
            let l = self.lib.clone();
            Arc::new(move |name: &CStr| lookup(&l, name))
        }

        fn resize(&mut self, w: i32, h: i32) {
            if self.size == (w, h) {
                return;
            }
            self.size = (w, h);
            unsafe {
                let gl = &self.gl;
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.tex), 0);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
        }

        fn draw(&mut self, m: &Mpv, w: i32, h: i32) {
            self.resize(w, h);
            // not flipped: row 0 of the framebuffer is the picture's top row, as read_pixels wants
            m.render_fbo(self.fbo.0.get(), w, h, false);
            m.report_swap();
        }

        /// Draws a frame mpv has handed over, if any, so its video output does not stall.
        pub fn drain(&mut self, m: &Mpv) {
            if m.render_update() & 1 != 0 {
                let (w, h) = if self.size.0 > 0 { self.size } else { (super::WIDTH as i32, super::WIDTH as i32 * 9 / 16) };
                self.draw(m, w, h);
            }
        }

        /// Draws the current frame at w×h and reads it back.
        pub fn shot(&mut self, m: &Mpv, w: i32, h: i32) -> Option<egui::ColorImage> {
            m.render_update();
            self.draw(m, w, h);
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            unsafe {
                self.gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.fbo));
                self.gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
            }
            rgba.chunks_exact_mut(4).for_each(|px| px[3] = 255);
            Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba))
        }
    }

    impl Drop for Gpu {
        fn drop(&mut self) {
            unsafe {
                self.gl.delete_framebuffer(self.fbo);
                self.gl.delete_texture(self.tex);
                CGLSetCurrentContext(ptr::null_mut());
                CGLDestroyContext(self.cgl);
            }
        }
    }

    fn lookup(lib: &libloading::Library, name: &CStr) -> *const c_void {
        unsafe {
            lib.get::<unsafe extern "C" fn()>(name.to_bytes_with_nul())
                .map(|s| *s as *const c_void)
                .unwrap_or(ptr::null())
        }
    }
}
