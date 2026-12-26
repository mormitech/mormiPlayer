//! One player for every file opened (MPC-HC Options → Player → "Use the same player for each
//! media file"), and the files the system hands to a running player.
//!
//! The first player listens on a loopback TCP port that depends only on the user's config
//! folder, so starting it is atomic: whoever binds the port is the running player. A later
//! start connects, sends its command line and the token from `instance.json` (readable only
//! by the user), and quits. `--new` skips all this.
//!
//! macOS sends files from Finder (double-click, Open With, a drop on the Dock icon) to the
//! running app as an Apple Event instead of a command line; see `mac` below. Both paths put
//! the request into one queue that the UI drains every frame (`take`).

use std::{
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use eframe::egui;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{cmdline, remind::config_dir};

/// A run's command line, waiting for the UI.
pub struct Request {
    pub args: cmdline::Args,
    /// from another start of the program or from the system, not the player's own command line
    pub forwarded: bool,
}

static QUEUE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();

pub fn push(r: Request) {
    QUEUE.lock().unwrap().push(r);
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

pub fn take() -> Vec<Request> {
    std::mem::take(&mut *QUEUE.lock().unwrap())
}

/// Lets requests that arrive later wake the UI.
pub fn set_context(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
}

fn port() -> u16 {
    let dir = config_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let h = Sha256::digest(format!("mormiplayer-instance:{dir}").as_bytes());
    40000 + (u16::from_be_bytes([h[0], h[1]]) % 10000)
}

fn token_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("instance.json"))
}

fn new_token() -> String {
    let seed = format!("{:?}{}{:?}", Instant::now(), std::process::id(), std::time::SystemTime::now());
    let h = Sha256::digest(seed.as_bytes());
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_token() -> Option<String> {
    let s = std::fs::read_to_string(token_path()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    v["token"].as_str().map(str::to_owned)
}

fn write_token(token: &str) {
    let Some(p) = token_path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let text = json!({ "port": port(), "pid": std::process::id(), "token": token }).to_string();
    let _ = std::fs::write(&p, text);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
}

/// What `start` decided.
pub enum Start {
    /// this is the player: go on
    Run,
    /// a running player took the command line: quit
    Forwarded,
}

/// Called first thing in main. `raw` is the command line without the program name.
pub fn start(raw: &[String], args: &cmdline::Args, single: bool) -> Start {
    if args.smoke_test.is_some() || args.new || !single {
        return Start::Run;
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port()));
    match TcpListener::bind(addr) {
        Ok(l) => {
            let token = new_token();
            write_token(&token);
            std::thread::Builder::new().name("instance".into()).spawn(move || serve(l, token)).ok();
            Start::Run
        }
        // the port is taken: most likely by the running player
        Err(_) => {
            if !args.has_work() {
                // a plain second start brings the running player forward
                return if forward(addr, raw).is_ok() { Start::Forwarded } else { Start::Run };
            }
            match forward(addr, raw) {
                Ok(()) => Start::Forwarded,
                Err(e) => {
                    eprintln!("mormiplayer: could not reach the running player ({e}); starting a new one");
                    Start::Run
                }
            }
        }
    }
}

fn forward(addr: SocketAddr, raw: &[String]) -> Result<(), String> {
    // the running player may have just bound the port and not written its token yet
    let deadline = Instant::now() + Duration::from_secs(2);
    let token = loop {
        if let Some(t) = read_token() {
            break t;
        }
        if Instant::now() > deadline {
            return Err("no token".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok();
    let cwd = std::env::current_dir().unwrap_or_default();
    let msg = json!({ "token": token, "cwd": cwd.to_string_lossy(), "args": raw });
    s.write_all(format!("{msg}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply).map_err(|e| e.to_string())?;
    if reply.trim() == "ok" { Ok(()) } else { Err(format!("refused: {}", reply.trim())) }
}

fn serve(l: TcpListener, token: String) {
    for conn in l.incoming() {
        let Ok(mut s) = conn else { continue };
        s.set_read_timeout(Some(Duration::from_secs(3))).ok();
        let mut line = String::new();
        // at most 1 MiB per request
        if BufReader::new(std::io::Read::take(&s, 1 << 20)).read_line(&mut line).is_err() {
            continue;
        }
        let reply = match handle(&line, &token) {
            Ok(()) => "ok".to_string(),
            Err(e) => e,
        };
        let _ = s.write_all(format!("{reply}\n").as_bytes());
    }
}

fn handle(line: &str, token: &str) -> Result<(), String> {
    let v: serde_json::Value = serde_json::from_str(line).map_err(|_| "bad request".to_string())?;
    if v["token"].as_str() != Some(token) {
        return Err("bad token".into());
    }
    let cwd = PathBuf::from(v["cwd"].as_str().unwrap_or(""));
    let raw: Vec<String> = v["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default();
    let args = cmdline::parse(&raw, &cwd)?;
    push(Request { args, forwarded: true });
    Ok(())
}

/// Files the system asks the running app to open (macOS Finder).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn push_files(files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    push(Request { args: cmdline::Args { files, ..Default::default() }, forwarded: true });
}

/// `file:///a%20b` → `/a b`
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let s = String::from_utf8(out).ok()?;
    let p = Path::new(s.trim_end_matches('/'));
    Some(if p.as_os_str().is_empty() { PathBuf::from("/") } else { p.to_path_buf() })
}

#[cfg(target_os = "macos")]
pub mod mac {
    //! Finder's "open documents" Apple Event. winit does not handle it, so this installs its
    //! own handler, from the will-finish-launching notification: AppKit installs its default
    //! handlers just before that, and a handler installed earlier would be replaced.
    use objc2::{define_class, msg_send, rc::Retained, runtime::{AnyObject, NSObject}, sel, ClassType};

    const AEVT: u32 = u32::from_be_bytes(*b"aevt"); // kCoreEventClass
    const ODOC: u32 = u32::from_be_bytes(*b"odoc"); // kAEOpenDocuments
    const DIRECT: u32 = u32::from_be_bytes(*b"----"); // keyDirectObject
    const FURL: u32 = u32::from_be_bytes(*b"furl"); // typeFileURL

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "MormiPlayerOpenHandler"]
        struct OpenHandler;

        impl OpenHandler {
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish(&self, _note: *mut AnyObject) {
                unsafe {
                    let mgr: *mut AnyObject = msg_send![objc2::class!(NSAppleEventManager), sharedAppleEventManager];
                    let _: () = msg_send![mgr, setEventHandler: self, andSelector: sel!(handleOpen:withReply:), forEventClass: AEVT, andEventID: ODOC];
                }
            }

            #[unsafe(method(handleOpen:withReply:))]
            fn handle_open(&self, event: *mut AnyObject, _reply: *mut AnyObject) {
                let files = unsafe { files_of(event) };
                super::push_files(files);
            }
        }
    );

    unsafe fn files_of(event: *mut AnyObject) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        if event.is_null() {
            return out;
        }
        let list: *mut AnyObject = msg_send![event, paramDescriptorForKeyword: DIRECT];
        if list.is_null() {
            return out;
        }
        let n: isize = msg_send![list, numberOfItems];
        // a single file can come as the descriptor itself rather than a list of one
        let items: Vec<*mut AnyObject> = if n <= 0 { vec![list] } else { (1..=n).map(|i| msg_send![list, descriptorAtIndex: i]).collect() };
        for item in items {
            if item.is_null() {
                continue;
            }
            let furl: *mut AnyObject = msg_send![item, coerceToDescriptorType: FURL];
            if furl.is_null() {
                continue;
            }
            let data: *mut AnyObject = msg_send![furl, data];
            if data.is_null() {
                continue;
            }
            let len: usize = msg_send![data, length];
            let ptr: *const u8 = msg_send![data, bytes];
            if ptr.is_null() || len == 0 {
                continue;
            }
            let url = String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned();
            if let Some(p) = super::file_url_path(url.trim_end_matches('\0')) {
                out.push(p);
            }
        }
        out
    }

    /// Call before eframe starts the app.
    pub fn install() {
        unsafe {
            let h: Retained<OpenHandler> = msg_send![OpenHandler::class(), new];
            let center: *mut AnyObject = msg_send![objc2::class!(NSNotificationCenter), defaultCenter];
            let name = objc2_foundation::NSString::from_str("NSApplicationWillFinishLaunchingNotification");
            let _: () = msg_send![center, addObserver: &*h, selector: sel!(willFinishLaunching:), name: &*name, object: std::ptr::null_mut::<AnyObject>()];
            // the notification center does not keep its observers alive
            std::mem::forget(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls() {
        assert_eq!(file_url_path("file:///Users/a/My%20Movie.mkv"), Some(PathBuf::from("/Users/a/My Movie.mkv")));
        assert_eq!(file_url_path("file://localhost/tmp/x%C3%A9.mp4"), Some(PathBuf::from("/tmp/xé.mp4")));
        assert_eq!(file_url_path("file:///tmp/dir/"), Some(PathBuf::from("/tmp/dir")));
        assert_eq!(file_url_path("http://x"), None);
    }

    #[test]
    fn requests() {
        assert!(handle(r#"{"token":"t","cwd":"/w","args":["a.mkv"]}"#, "u").is_err());
        handle(r#"{"token":"t","cwd":"/w","args":["--add","a.mkv"]}"#, "t").unwrap();
        let r = take();
        assert_eq!(r.len(), 1);
        assert!(r[0].args.add && r[0].forwarded);
        assert_eq!(r[0].args.files, vec![PathBuf::from("/w/a.mkv")]);
    }
}
