//! The video area: mpv draws each frame into an offscreen framebuffer, which is then blitted
//! into the part of the window egui gave the video. This runs inside an egui paint callback, so
//! the GL context is current and the menus and dialogs egui draws afterwards stay on top.

use std::sync::{Arc, Mutex};

use eframe::glow::{self, HasContext};

use crate::mpv::{GetProc, Mpv};

#[derive(Default)]
pub struct Stats {
    /// frames drawn by mpv into the framebuffer
    pub frames: u64,
    /// the pixel at the centre of the last drawn frame (RGBA), for the smoke test
    pub probe: Option<[u8; 4]>,
    pub error: Option<String>,
}

pub struct Video {
    mpv: Arc<Mpv>,
    get_proc: Option<GetProc>,
    ready: bool,
    fbo: Option<glow::Framebuffer>,
    tex: Option<glow::Texture>,
    size: (i32, i32),
    pub stats: Stats,
    pub want_probe: bool,
}

impl Video {
    pub fn new(mpv: Arc<Mpv>, get_proc: Option<GetProc>) -> Video {
        Video { mpv, get_proc, ready: false, fbo: None, tex: None, size: (0, 0), stats: Stats::default(), want_probe: false }
    }

    /// Draws the current frame into the given pixel rectangle of the bound framebuffer.
    /// `x, y` is the bottom-left corner in GL coordinates.
    /// True once mpv's render context exists, so files can be loaded.
    pub fn is_ready(&self) -> bool {
        self.ready && self.stats.error.is_none()
    }

    pub fn paint(&mut self, gl: &glow::Context, x: i32, y: i32, w: i32, h: i32, draw: bool) {
        if w <= 0 || h <= 0 {
            return;
        }
        if !self.ready {
            self.ready = true;
            let Some(gp) = self.get_proc.take() else {
                self.stats.error = Some("No OpenGL loader".into());
                return;
            };
            // mpv_render_context_create needs mutable access; we hold the only other Arc in ui
            let mpv = Arc::as_ptr(&self.mpv) as *mut Mpv;
            if let Err(e) = unsafe { (*mpv).init_gl(gp) } {
                self.stats.error = Some(e);
                return;
            }
        }
        if self.stats.error.is_some() || !draw {
            self.mpv.render_update();
            return;
        }
        unsafe {
            let prev_draw = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) as u32;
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
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }

            self.mpv.render_update();
            gl.disable(glow::SCISSOR_TEST);
            self.mpv.render_fbo(fbo.0.get(), w, h, true); // GL rows run bottom-up
            self.stats.frames += 1;

            if self.want_probe {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
                let mut px = [0u8; 4];
                gl.read_pixels(w / 2, h / 2, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
                self.stats.probe = Some(px);
            }

            let target = std::num::NonZeroU32::new(prev_draw).map(glow::NativeFramebuffer);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
            gl.blit_framebuffer(0, 0, w, h, x, y, x + w, y + h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, target);
            gl.enable(glow::SCISSOR_TEST);
        }
        self.mpv.report_swap();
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

pub type Shared = Arc<Mutex<Video>>;
