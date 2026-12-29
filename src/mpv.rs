//! A small binding to libmpv, loaded at run time.
//!
//! libmpv is not linked: it is opened with `libloading` from the place the package puts it
//! (inside the .app on macOS, next to the .exe on Windows, in `lib/` on Linux), so the binary
//! builds without libmpv and the user never installs anything. See docs/architecture.md.

use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::PathBuf,
    ptr,
};

use libloading::Library;

pub const FORMAT_NONE: c_int = 0;
pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_INT64: c_int = 4;
pub const FORMAT_DOUBLE: c_int = 5;

pub const EVENT_NONE: c_int = 0;
pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;
pub const EVENT_HOOK: c_int = 25;

pub const END_FILE_REASON_ERROR: c_int = 4;

const RENDER_PARAM_INVALID: c_int = 0;
const RENDER_PARAM_API_TYPE: c_int = 1;
const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_PARAM_OPENGL_FBO: c_int = 3;
const RENDER_PARAM_FLIP_Y: c_int = 4;
const RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
// mpv 0.43+: which renderer draws into the render context; older libmpv ignores it
const RENDER_PARAM_RENDERER: c_int = 23;


#[repr(C)]
pub struct Event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventHook {
    pub name: *const c_char,
    pub id: u64,
}

#[repr(C)]
pub struct EventEndFile {
    pub reason: c_int,
    pub error: c_int,
}

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct OpenGlInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct OpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type Handle = *mut c_void;
type RenderCtx = *mut c_void;
type Callback = unsafe extern "C" fn(*mut c_void);

struct Api {
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    terminate_destroy: unsafe extern "C" fn(Handle),
    set_option_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(Handle, *mut *const c_char) -> c_int,
    set_property: unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    get_property: unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    observe_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, f64) -> *mut Event,
    hook_add: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    hook_continue: unsafe extern "C" fn(Handle, u64) -> c_int,
    set_wakeup_callback: unsafe extern "C" fn(Handle, Option<Callback>, *mut c_void),
    free: unsafe extern "C" fn(*mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    render_create: unsafe extern "C" fn(*mut RenderCtx, Handle, *mut RenderParam) -> c_int,
    render_set_update_callback: unsafe extern "C" fn(RenderCtx, Option<Callback>, *mut c_void),
    render_update: unsafe extern "C" fn(RenderCtx) -> u64,
    render_render: unsafe extern "C" fn(RenderCtx, *mut RenderParam) -> c_int,
    render_report_swap: unsafe extern "C" fn(RenderCtx),
    render_free: unsafe extern "C" fn(RenderCtx),
    path: PathBuf,
    _lib: Library,
}

/// The file names libmpv has on each system.
fn lib_names() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"]
    } else {
        &["libmpv.so.2", "libmpv.so"]
    }
}

/// Where to look for libmpv, bundled copies first. `MORMIPLAYER_LIBMPV` overrides everything.
pub fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("MORMIPLAYER_LIBMPV") {
        out.push(PathBuf::from(p));
    }
    // through a symlink (Homebrew's /opt/homebrew/bin/mormiplayer) the bundled copy is next to
    // the real file, not the link
    let exe = std::env::current_exe().ok().map(|e| std::fs::canonicalize(&e).unwrap_or(e));
    if let Some(dir) = exe.and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        for n in lib_names() {
            if cfg!(target_os = "macos") {
                out.push(dir.join("../Frameworks").join(n));
            }
            out.push(dir.join("lib").join(n));
            out.push(dir.join(n));
        }
    }
    // A development build falls back to a system copy (Homebrew, distro package).
    for n in lib_names() {
        if cfg!(target_os = "macos") {
            out.push(PathBuf::from("/opt/homebrew/lib").join(n));
            out.push(PathBuf::from("/usr/local/lib").join(n));
        }
        out.push(PathBuf::from(n));
    }
    out
}

impl Api {
    fn load() -> Result<Api, String> {
        let mut errors = Vec::new();
        for path in candidates() {
            if path.components().count() > 1 && !path.exists() {
                continue;
            }
            match unsafe { Library::new(&path) } {
                Ok(lib) => return unsafe { Api::from_lib(lib, path.clone()) }.map_err(|e| format!("{}: {e}", path.display())),
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
        Err(format!("libmpv was not found.\n{}", errors.join("\n")))
    }

    unsafe fn from_lib(lib: Library, path: PathBuf) -> Result<Api, String> {
        macro_rules! sym {
            ($name:literal) => {
                *lib.get(concat!($name, "\0").as_bytes()).map_err(|e| format!("{}: {e}", $name))?
            };
        }
        Ok(Api {
            create: sym!("mpv_create"),
            initialize: sym!("mpv_initialize"),
            terminate_destroy: sym!("mpv_terminate_destroy"),
            set_option_string: sym!("mpv_set_option_string"),
            command: sym!("mpv_command"),
            set_property: sym!("mpv_set_property"),
            get_property: sym!("mpv_get_property"),
            observe_property: sym!("mpv_observe_property"),
            wait_event: sym!("mpv_wait_event"),
            hook_add: sym!("mpv_hook_add"),
            hook_continue: sym!("mpv_hook_continue"),
            set_wakeup_callback: sym!("mpv_set_wakeup_callback"),
            free: sym!("mpv_free"),
            error_string: sym!("mpv_error_string"),
            render_create: sym!("mpv_render_context_create"),
            render_set_update_callback: sym!("mpv_render_context_set_update_callback"),
            render_update: sym!("mpv_render_context_update"),
            render_render: sym!("mpv_render_context_render"),
            render_report_swap: sym!("mpv_render_context_report_swap"),
            render_free: sym!("mpv_render_context_free"),
            path,
            _lib: lib,
        })
    }
}

/// One mpv player instance.
pub struct Mpv {
    api: Api,
    handle: Handle,
    render: RenderCtx,
    wakeup: *mut Box<dyn Fn() + Send + Sync>,
    get_proc: Option<Box<GetProc>>,
}

pub type GetProc = std::sync::Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

// mpv's client API is thread safe; the render context is only used on the GL thread.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

unsafe extern "C" fn call_wakeup(ctx: *mut c_void) {
    let f = &*(ctx as *const Box<dyn Fn() + Send + Sync>);
    f();
}

impl Mpv {
    /// Creates and initializes mpv with the given options. `wakeup` is called from mpv's threads
    /// whenever there are events or a new video frame.
    pub fn new(options: &[(&str, &str)], wakeup: Box<dyn Fn() + Send + Sync>) -> Result<Mpv, String> {
        let api = Api::load()?;
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create failed".into());
        }
        let wakeup = Box::into_raw(Box::new(wakeup));
        let mpv = Mpv { api, handle, render: ptr::null_mut(), wakeup, get_proc: None };
        for (k, v) in options {
            let (k, v) = (cstr(k), cstr(v));
            let r = unsafe { (mpv.api.set_option_string)(mpv.handle, k.as_ptr(), v.as_ptr()) };
            if r < 0 {
                eprintln!("mpv option {k:?}={v:?}: {}", mpv.error(r));
            }
        }
        let r = unsafe { (mpv.api.initialize)(mpv.handle) };
        if r < 0 {
            return Err(format!("mpv_initialize: {}", mpv.error(r)));
        }
        unsafe { (mpv.api.set_wakeup_callback)(mpv.handle, Some(call_wakeup), mpv.wakeup as *mut c_void) };
        Ok(mpv)
    }

    /// The libmpv file that was loaded.
    pub fn lib_path(&self) -> &std::path::Path {
        &self.api.path
    }

    pub fn error(&self, code: c_int) -> String {
        unsafe { CStr::from_ptr((self.api.error_string)(code)) }.to_string_lossy().into_owned()
    }

    /// Creates the OpenGL render context. Must be called with the GL context current.
    pub fn init_gl(&mut self, get_proc: GetProc) -> Result<(), String> {
        unsafe extern "C" fn trampoline(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
            let f = &*(ctx as *const GetProc);
            f(CStr::from_ptr(name)) as *mut c_void
        }
        // kept for the life of the render context, mpv may look functions up later
        let boxed = Box::new(get_proc);
        let mut init = OpenGlInitParams {
            get_proc_address: trampoline,
            get_proc_address_ctx: &*boxed as *const GetProc as *mut c_void,
        };
        self.get_proc = Some(boxed);
        let api_type = cstr("opengl");
        // gpu-next (libplacebo) applies Dolby Vision reshaping and does better HDR tone
        // mapping; the old gpu renderer drops the Dolby Vision data, so profile 5 files
        // come out green and purple. Fall back to gpu if gpu-next does not start.
        let gpu_next = cstr("gpu-next");
        let mut ctx: RenderCtx = ptr::null_mut();
        let mut r = -1;
        for renderer in [Some(&gpu_next), None] {
            let mut params = vec![
                RenderParam { kind: RENDER_PARAM_API_TYPE, data: api_type.as_ptr() as *mut c_void },
                RenderParam { kind: RENDER_PARAM_OPENGL_INIT_PARAMS, data: &mut init as *mut _ as *mut c_void },
            ];
            if let Some(name) = renderer {
                params.push(RenderParam { kind: RENDER_PARAM_RENDERER, data: name.as_ptr() as *mut c_void });
            }
            params.push(RenderParam { kind: RENDER_PARAM_INVALID, data: ptr::null_mut() });
            ctx = ptr::null_mut();
            r = unsafe { (self.api.render_create)(&mut ctx, self.handle, params.as_mut_ptr()) };
            if r >= 0 {
                break;
            }
        }
        if r < 0 {
            return Err(format!("mpv_render_context_create: {}", self.error(r)));
        }
        self.render = ctx;
        unsafe { (self.api.render_set_update_callback)(ctx, Some(call_wakeup), self.wakeup as *mut c_void) };
        Ok(())
    }

    /// Asks the render context what changed; returns RENDER_UPDATE_* bits.
    pub fn render_update(&self) -> u64 {
        if self.render.is_null() {
            return 0;
        }
        unsafe { (self.api.render_update)(self.render) }
    }

    /// Draws the current video frame into the given framebuffer object.
    pub fn render_fbo(&self, fbo: u32, w: i32, h: i32, flip_y: bool) {
        if self.render.is_null() {
            return;
        }
        let mut f = OpenGlFbo { fbo: fbo as c_int, w, h, internal_format: 0 };
        let mut flip: c_int = flip_y as c_int;
        let mut block: c_int = 0;
        let mut params = [
            RenderParam { kind: RENDER_PARAM_OPENGL_FBO, data: &mut f as *mut _ as *mut c_void },
            RenderParam { kind: RENDER_PARAM_FLIP_Y, data: &mut flip as *mut _ as *mut c_void },
            RenderParam { kind: RENDER_PARAM_BLOCK_FOR_TARGET_TIME, data: &mut block as *mut _ as *mut c_void },
            RenderParam { kind: RENDER_PARAM_INVALID, data: ptr::null_mut() },
        ];
        unsafe { (self.api.render_render)(self.render, params.as_mut_ptr()) };
    }

    pub fn report_swap(&self) {
        if !self.render.is_null() {
            unsafe { (self.api.render_report_swap)(self.render) };
        }
    }

    /// Runs an mpv command, e.g. `["loadfile", path]`.
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        let r = unsafe { (self.api.command)(self.handle, ptrs.as_mut_ptr()) };
        if r < 0 {
            Err(format!("{}: {}", args.first().unwrap_or(&""), self.error(r)))
        } else {
            Ok(())
        }
    }

    pub fn set_str(&self, name: &str, value: &str) {
        let (n, v) = (cstr(name), cstr(value));
        let mut p = v.as_ptr();
        unsafe { (self.api.set_property)(self.handle, n.as_ptr(), FORMAT_STRING, &mut p as *mut _ as *mut c_void) };
    }

    pub fn set_flag(&self, name: &str, value: bool) {
        let n = cstr(name);
        let mut v: c_int = value as c_int;
        unsafe { (self.api.set_property)(self.handle, n.as_ptr(), FORMAT_FLAG, &mut v as *mut _ as *mut c_void) };
    }

    pub fn set_f64(&self, name: &str, value: f64) {
        let n = cstr(name);
        let mut v = value;
        unsafe { (self.api.set_property)(self.handle, n.as_ptr(), FORMAT_DOUBLE, &mut v as *mut _ as *mut c_void) };
    }

    pub fn get_str(&self, name: &str) -> Option<String> {
        let n = cstr(name);
        let mut p: *mut c_char = ptr::null_mut();
        let r = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), FORMAT_STRING, &mut p as *mut _ as *mut c_void) };
        if r < 0 || p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (self.api.free)(p as *mut c_void) };
        Some(s)
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        let n = cstr(name);
        let mut v = 0f64;
        let r = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), FORMAT_DOUBLE, &mut v as *mut _ as *mut c_void) };
        (r >= 0).then_some(v)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let n = cstr(name);
        let mut v = 0i64;
        let r = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), FORMAT_INT64, &mut v as *mut _ as *mut c_void) };
        (r >= 0).then_some(v)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let n = cstr(name);
        let mut v: c_int = 0;
        let r = unsafe { (self.api.get_property)(self.handle, n.as_ptr(), FORMAT_FLAG, &mut v as *mut _ as *mut c_void) };
        (r >= 0).then_some(v != 0)
    }

    pub fn observe(&self, id: u64, name: &str) {
        let n = cstr(name);
        unsafe { (self.api.observe_property)(self.handle, id, n.as_ptr(), FORMAT_NONE) };
    }

    /// Asks mpv to stop at a hook (e.g. "on_load") and send EVENT_HOOK; answer with hook_continue.
    pub fn hook_add(&self, name: &str, userdata: u64, priority: i32) {
        let n = cstr(name);
        unsafe { (self.api.hook_add)(self.handle, userdata, n.as_ptr(), priority) };
    }

    pub fn hook_continue(&self, id: u64) {
        unsafe { (self.api.hook_continue)(self.handle, id) };
    }

    /// Takes the next pending event without waiting. The pointer is valid until the next call.
    pub fn next_event(&self) -> Option<&Event> {
        let e = unsafe { &*(self.api.wait_event)(self.handle, 0.0) };
        (e.event_id != EVENT_NONE).then_some(e)
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe {
            if !self.render.is_null() {
                (self.api.render_free)(self.render);
            }
            (self.api.set_wakeup_callback)(self.handle, None, ptr::null_mut());
            (self.api.terminate_destroy)(self.handle);
            drop(Box::from_raw(self.wakeup));
        }
    }
}

/// One audio, video or subtitle track as mpv's `track-list` describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub external: bool,
    pub selected: bool,
    pub default: bool,
    pub forced: bool,
    /// the file of an external track (subtitle or audio added from disk)
    pub file: Option<String>,
}

impl Track {
    /// The menu label, in the spirit of MPC-HC's "English [eng] (AC-3, 6ch)".
    pub fn label(&self) -> String {
        let mut s = self.title.clone().unwrap_or_default();
        if let Some(l) = &self.lang {
            if s.is_empty() {
                s = l.clone();
            } else {
                s.push_str(&format!(" [{l}]"));
            }
        }
        if s.is_empty() {
            s = format!("Track {}", self.id);
        }
        let mut extra = Vec::new();
        if let Some(c) = &self.codec {
            extra.push(c.clone());
        }
        if self.external {
            extra.push("external".into());
        }
        if self.forced {
            extra.push("forced".into());
        }
        if !extra.is_empty() {
            s.push_str(&format!(" ({})", extra.join(", ")));
        }
        s
    }
}

impl Mpv {
    pub fn tracks(&self) -> Vec<Track> {
        let n = self.get_i64("track-list/count").unwrap_or(0);
        (0..n)
            .filter_map(|i| {
                let p = |k: &str| format!("track-list/{i}/{k}");
                Some(Track {
                    id: self.get_i64(&p("id"))?,
                    kind: self.get_str(&p("type"))?,
                    title: self.get_str(&p("title")),
                    lang: self.get_str(&p("lang")),
                    codec: self.get_str(&p("codec")),
                    external: self.get_flag(&p("external")).unwrap_or(false),
                    selected: self.get_flag(&p("selected")).unwrap_or(false),
                    default: self.get_flag(&p("default")).unwrap_or(false),
                    forced: self.get_flag(&p("forced")).unwrap_or(false),
                    file: self.get_str(&p("external-filename")),
                })
            })
            .collect()
    }
}
