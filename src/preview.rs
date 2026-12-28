//! The seek bar's preview picture (MPC-HC Options → Theme "video preview on seek bar hover"):
//! a second, hidden mpv in its own thread opens the same file and seeks to the time under the
//! pointer (to the nearest keyframe, which is quick). Its frame is drawn by mpv's renderer on the
//! window's OpenGL context, like the main video (so Dolby Vision and HDR colours come out right),
//! into a small framebuffer that is read back into a texture. Only local files: a network stream
//! is not opened twice.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use eframe::glow::{self, HasContext};

use crate::mpv::{self, GetProc, Mpv};

const PLAYBACK_RESTART: i32 = 21;
/// The preview's width in pixels.
pub const WIDTH: u32 = 240;

/// The preview's GL side, served from the video area's paint callback (the GL context is
/// current there): creates the preview mpv's render context, keeps its frames drawn, and reads
/// the picture back when the worker has seeked.
#[derive(Default)]
pub struct Gl {
    get_proc: Option<GetProc>,
    mpv: Option<Arc<Mpv>>,
    /// the render context exists, so the worker may load files
    ready: bool,
    failed: bool,
    /// a seek finished: read back the frame at this size
    job: Option<(String, f64, i32, i32)>,
    tx: Option<Sender<Shot>>,
    fbo: Option<glow::Framebuffer>,
    tex: Option<glow::Texture>,
    size: (i32, i32),
}

pub type SharedGl = Arc<Mutex<Gl>>;

pub fn shared_gl(get_proc: Option<GetProc>) -> SharedGl {
    Arc::new(Mutex::new(Gl { get_proc, ..Gl::default() }))
}

impl Gl {
    pub fn paint(&mut self, gl: &glow::Context) {
        let Some(m) = self.mpv.clone() else { return };
        if !self.ready {
            if self.failed {
                return;
            }
            let Some(gp) = self.get_proc.clone() else {
                self.failed = true;
                return;
            };
            // the worker only holds the Arc and waits for `ready`; nothing else touches it now
            let p = Arc::as_ptr(&m) as *mut Mpv;
            if unsafe { (*p).init_gl(gp) }.is_err() {
                self.failed = true;
                return;
            }
            self.ready = true;
        }
        let update = m.render_update();
        let job = self.job.take();
        if update & 1 == 0 && job.is_none() {
            return;
        }
        let (w, h) = job.as_ref().map(|j| (j.2, j.3)).unwrap_or(if self.size.0 > 0 { self.size } else { (WIDTH as i32, WIDTH as i32 * 9 / 16) });
        unsafe {
            let prev = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING) as u32;
            if self.fbo.is_none() {
                self.tex = gl.create_texture().ok();
                self.fbo = gl.create_framebuffer().ok();
            }
            let (Some(fbo), Some(tex)) = (self.fbo, self.tex) else { return };
            if self.size != (w, h) {
                self.size = (w, h);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.tex_image_2d(
                    glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            gl.disable(glow::SCISSOR_TEST);
            // not flipped: row 0 of the framebuffer is the picture's top row, as read_pixels wants
            m.render_fbo(fbo.0.get(), w, h, false);
            if let Some((path, time, _, _)) = job {
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
                gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut rgba)));
                rgba.chunks_exact_mut(4).for_each(|px| px[3] = 255);
                let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                if let Some(tx) = &self.tx {
                    let _ = tx.send(Shot { path, time, image });
                }
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, std::num::NonZeroU32::new(prev).map(glow::NativeFramebuffer));
            if scissor {
                gl.enable(glow::SCISSOR_TEST);
            }
        }
        m.report_swap();
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        unsafe {
            if let Some(f) = self.fbo.take() {
                gl.delete_framebuffer(f);
            }
            if let Some(t) = self.tex.take() {
                gl.delete_texture(t);
            }
        }
    }
}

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
    pub fn start(ctx: &egui::Context, gl: SharedGl) -> Preview {
        let (tx, rx_req) = channel::<(String, f64)>();
        let (tx_shot, rx) = channel::<Shot>();
        gl.lock().unwrap().tx = Some(tx_shot);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("seek-preview".into())
            .spawn(move || worker(rx_req, gl, ctx))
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

fn wait_for(m: &Mpv, event: i32, limit: Duration) -> bool {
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
        std::thread::sleep(Duration::from_millis(4));
    }
    false
}

fn worker(rx: Receiver<(String, f64)>, gl: SharedGl, ctx: egui::Context) {
    let opts: Vec<(&str, &str)> = vec![
        ("vo", "libmpv"),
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
    let repaint = ctx.clone();
    let Ok(m) = Mpv::new(&opts, Box::new(move || repaint.request_repaint())) else { return };
    let m = Arc::new(m);
    gl.lock().unwrap().mpv = Some(m.clone());
    ctx.request_repaint();
    // the render context is made on the GL thread; without it mpv would turn video off
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let (ready, failed) = {
            let g = gl.lock().unwrap();
            (g.ready, g.failed)
        };
        if ready {
            break;
        }
        if failed || Instant::now() > until {
            return;
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut loaded = String::new();
    while let Ok(mut req) = rx.recv() {
        // only the newest request matters
        while let Ok(r) = rx.try_recv() {
            req = r;
        }
        let (path, time) = req;
        if path != loaded {
            loaded.clear();
            if m.command(&["loadfile", &path, "replace"]).is_err() || !wait_for(&m, mpv::EVENT_FILE_LOADED, Duration::from_secs(5)) {
                continue;
            }
            loaded = path.clone();
        }
        let t = format!("{time}");
        if m.command(&["seek", &t, "absolute+keyframes"]).is_err() {
            continue;
        }
        if !wait_for(&m, PLAYBACK_RESTART, Duration::from_secs(3)) {
            continue;
        }
        let (dw, dh) = (m.get_i64("dwidth").unwrap_or(16), m.get_i64("dheight").unwrap_or(9));
        let w = WIDTH as i32;
        let h = ((w as i64 * dh / dw.max(1)) as i32).clamp(16, w * 2) & !1;
        gl.lock().unwrap().job = Some((path, time, w, h));
        ctx.request_repaint();
    }
}
