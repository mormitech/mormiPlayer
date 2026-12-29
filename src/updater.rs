//! Help → Check for Updates, ported from mormiAmp/mormiCommander/mormiView. The app never contacts
//! GitHub on its own: only when the user starts the check.
//! It looks for the newest `v*` release, downloads the package for this platform, verifies it
//! against SHA256SUMS.txt and swaps the app with a small helper script once mormiPlayer exits.
//!
//! The Windows and Linux packages are a `mormiPlayer/` folder (the binary plus libmpv and its
//! libraries), so the whole folder is replaced, not just the executable.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::Sender,
    time::Duration,
};

use serde_json::Value;
use sha2::{Digest, Sha256};

const REPO: &str = "mormitech/mormiPlayer";
const TAG_PREFIX: &str = "v";
pub const PAGE: &str = "https://github.com/mormitech/mormiPlayer/releases";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// download url and size of the package for this platform, if the release has one
    pub asset: Option<(String, String, u64)>,
    pub sums_url: Option<String>,
}

pub enum Msg {
    /// a step of Download and Install, for the title bar ("Downloading the update… 42%")
    Progress(String),
    UpToDate,
    Available(Release),
    Downloaded(PathBuf),
    Failed(String),
}

/// File name of the package for this platform (matches the CI workflow).
pub fn asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("mormiPlayer-macos-arm64.zip")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("mormiPlayer-windows-x64.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("mormiPlayer-linux-x64.tar.gz")
    } else {
        None
    }
}

fn parse_version(v: &str) -> Option<[u64; 3]> {
    let v = v.trim().trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>());
    Some([it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?])
}

pub fn newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(x), Some(y)) if x > y)
}

fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', ':']).next().unwrap_or("");
    host == "api.github.com" || host == "github.com" || host.ends_with(".githubusercontent.com")
}

/// GET restricted to GitHub hosts; redirects are followed by hand so every hop is checked.
fn get(url: &str) -> Result<Box<dyn Read + Send + Sync>, String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();
    let mut current = url.to_string();
    for _ in 0..6 {
        if !allowed(&current) {
            return Err(format!("Refusing to fetch {current}"));
        }
        let res = agent
            .get(&current)
            .set("User-Agent", &format!("mormiPlayer/{VERSION}"))
            .set("Accept", "application/vnd.github+json")
            .call();
        match res {
            Ok(r) if (300..400).contains(&r.status()) => match r.header("location") {
                Some(l) => current = l.to_string(),
                None => return Err("Bad redirect".into()),
            },
            Ok(r) => return Ok(r.into_reader()),
            Err(ureq::Error::Status(c, r)) if (300..400).contains(&c) => match r.header("location") {
                Some(l) => current = l.to_string(),
                None => return Err("Bad redirect".into()),
            },
            Err(ureq::Error::Status(c, _)) => return Err(format!("GitHub answered HTTP {c}")),
            Err(e) => return Err(format!("Could not reach GitHub: {e}")),
        }
    }
    Err("Too many redirects".into())
}

fn latest() -> Result<Option<Release>, String> {
    let mut body = String::new();
    get(&format!("https://api.github.com/repos/{REPO}/releases?per_page=30"))?
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    let list: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut best: Option<(String, &Value)> = None;
    for r in list.as_array().ok_or("Unexpected answer from GitHub")? {
        if r["draft"].as_bool() == Some(true) {
            continue;
        }
        let Some(tag) = r["tag_name"].as_str().and_then(|t| t.strip_prefix(TAG_PREFIX)) else { continue };
        if parse_version(tag).is_none() {
            continue;
        }
        if best.as_ref().map_or(true, |(v, _)| newer(tag, v)) {
            best = Some((tag.to_string(), r));
        }
    }
    let Some((version, r)) = best else { return Ok(None) };
    let assets = r["assets"].as_array().cloned().unwrap_or_default();
    let find = |name: &str| {
        assets.iter().find(|a| a["name"].as_str() == Some(name)).and_then(|a| {
            Some((a["name"].as_str()?.to_string(), a["browser_download_url"].as_str()?.to_string(), a["size"].as_u64().unwrap_or(0)))
        })
    };
    Ok(Some(Release {
        version,
        notes: r["body"].as_str().unwrap_or("").to_string(),
        page: r["html_url"].as_str().unwrap_or(PAGE).to_string(),
        asset: asset_name().and_then(find).map(|(n, u, s)| (n, u, s)),
        sums_url: find("SHA256SUMS.txt").map(|a| a.1),
    }))
}

/// The newest release if it is newer than this app. Blocks.
pub fn find_update() -> Result<Option<Release>, String> {
    Ok(latest()?.filter(|r| newer(&r.version, VERSION)))
}

pub fn check(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let msg = match find_update() {
            Ok(Some(r)) => Msg::Available(r),
            Ok(None) => Msg::UpToDate,
            Err(e) => Msg::Failed(e),
        };
        let _ = tx.send(msg);
    });
}

/// Downloads the package and checks it against the release's SHA256SUMS. `progress` gets
/// (bytes so far, total bytes or 0 when unknown).
fn download_verified(asset: &(String, String, u64), sums_url: &str, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, String> {
    let mut sums = String::new();
    get(sums_url)?.read_to_string(&mut sums).map_err(|e| e.to_string())?;
    let expected = sums
        .lines()
        .filter_map(|l| {
            let (h, n) = l.trim().split_once(char::is_whitespace)?;
            (n.trim().trim_start_matches('*') == asset.0).then(|| h.to_lowercase())
        })
        .next()
        .ok_or("The release has no checksum for this package")?;

    let dir = std::env::temp_dir().join(format!("mormiplayer-update-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(Path::new(&asset.0).file_name().ok_or("Bad file name")?);
    let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut rd = get(&asset.1)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    progress(0, asset.2);
    loop {
        let n = rd.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done, asset.2);
    }
    drop(out);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != expected {
        let _ = fs::remove_file(&dest);
        return Err("Checksum mismatch, the download was discarded".into());
    }
    Ok(dest)
}

/// `--update-test`: download the newest release, check it and install it over this copy, as
/// Download and Install does, without any window. Used by scripts/update-test.sh, here and in CI.
pub fn update_test() -> Result<String, String> {
    let r = latest()?.ok_or("No release found")?;
    let (Some(asset), Some(sums)) = (r.asset.clone(), r.sums_url.clone()) else {
        return Err(format!("Release {} has no package or checksum file for this system", r.version));
    };
    let pkg = download_verified(&asset, &sums, &mut |_, _| {})?;
    install(&pkg)?;
    Ok(r.version)
}

pub fn download(release: &Release, tx: Sender<Msg>) {
    let (Some(asset), Some(sums)) = (release.asset.clone(), release.sums_url.clone()) else {
        let _ = tx.send(Msg::Failed("No package for this platform".into()));
        return;
    };
    let version = release.version.clone();
    std::thread::spawn(move || {
        // at most every 200 ms, and always the last step
        let mut sent = std::time::Instant::now() - Duration::from_secs(1);
        let mut last = String::new();
        let mut progress = |done: u64, total: u64| {
            let text = progress_text(&version, done, total);
            if text != last && (sent.elapsed() >= Duration::from_millis(200) || total > 0 && done >= total) {
                sent = std::time::Instant::now();
                last = text.clone();
                let _ = tx.send(Msg::Progress(text));
            }
        };
        let res = download_verified(&asset, &sums, &mut progress);
        let _ = tx.send(match res {
            Ok(p) => Msg::Downloaded(p),
            Err(e) => Msg::Failed(e),
        });
    });
}

/// "Downloading mormiPlayer 0.17.0… 42%", or the megabytes when the size is unknown.
pub fn progress_text(version: &str, done: u64, total: u64) -> String {
    if total > 0 {
        format!("Downloading mormiPlayer {version}… {}%", (done * 100 / total).min(100))
    } else {
        format!("Downloading mormiPlayer {version}… {:.1} MB", done as f64 / 1_048_576.0)
    }
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Windows' canonical paths start with \\?\ (\\?\C:\..., \\?\UNC\server\...), which xcopy and
/// other tools refuse ("Invalid drive specification"): back to the usual form.
fn plain_path(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

/// Where the running app lives and whether we may replace it.
fn target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // started through a symlink (Homebrew's bin/), the app is where the link points
    let exe = plain_path(fs::canonicalize(&exe).unwrap_or(exe));
    let root = if cfg!(target_os = "macos") {
        // .../mormiPlayer.app/Contents/MacOS/mormiplayer
        let app = exe.ancestors().nth(3).ok_or("Unexpected app location")?.to_path_buf();
        if app.extension().and_then(|e| e.to_str()) != Some("app") {
            return Err("Not running from an .app bundle (development build)".into());
        }
        app
    } else {
        exe.parent().ok_or("Unexpected app location")?.to_path_buf()
    };
    let parent = root.parent().ok_or("Unexpected app location")?;
    let probe = parent.join(".mormiplayer-write-test");
    fs::File::create(&probe).map_err(|_| format!("The folder {} is not writable", parent.display()))?;
    let _ = fs::remove_file(probe);
    Ok(root)
}

/// True when this build can replace itself.
pub fn can_install() -> bool {
    asset_name().is_some() && target().is_ok()
}

/// Swaps the app for the downloaded package with a detached helper; the caller must exit right after.
pub fn install(pkg: &Path) -> Result<(), String> {
    let current = target()?;
    let parent = current.parent().ok_or("Unexpected app location")?;
    let stage = parent.join(format!(".mormiplayer-update-{}", std::process::id()));
    fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let pid = std::process::id();
    let cur = current.display().to_string();
    let stg = stage.display().to_string();

    if cfg!(target_os = "macos") {
        let ok = Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(pkg).arg(&stage).status().map_err(|e| e.to_string())?;
        let app = fs::read_dir(&stage)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"));
        let Some(app) = app.filter(|a| ok.success() && a.join("Contents/Info.plist").exists()) else {
            let _ = fs::remove_dir_all(&stage);
            return Err("The downloaded archive does not contain an app".into());
        };
        let _ = Command::new("/usr/bin/xattr").args(["-dr", "com.apple.quarantine"]).arg(&app).status();
        let new = app.display().to_string();
        let old = format!("{cur}.old");
        run_helper(&format!(
            "while kill -0 {pid} 2>/dev/null; do sleep 0.2; done\n\
             mv {c} {o} || {{ open {c}; exit 1; }}\n\
             if mv {n} {c}; then rm -rf {o}; else mv {o} {c}; fi\n\
             rm -rf {s}\nopen {c}\n",
            c = sh_quote(&cur), o = sh_quote(&old), n = sh_quote(&new), s = sh_quote(&stg)
        ))
    } else if cfg!(target_os = "linux") {
        // the package is mormiPlayer/{mormiplayer, lib/, ...}; replace the whole folder
        let ok = Command::new("tar").arg("-xzf").arg(pkg).arg("-C").arg(&stage).status().map_err(|e| e.to_string())?;
        let new = stage.join("mormiPlayer");
        if !ok.success() || !new.join("mormiplayer").exists() {
            let _ = fs::remove_dir_all(&stage);
            return Err("The downloaded archive does not contain the app".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_name = exe.file_name().and_then(|n| n.to_str()).unwrap_or("mormiplayer").to_string();
        let old = format!("{cur}.old");
        run_helper(&format!(
            "while kill -0 {pid} 2>/dev/null; do sleep 0.2; done\n\
             mv {c} {o} || exit 1\n\
             if mv {n} {c}; then rm -rf {o}; else mv {o} {c}; fi\n\
             rm -rf {s}\nnohup {c}/{e} >/dev/null 2>&1 &\n",
            c = sh_quote(&cur), o = sh_quote(&old), n = sh_quote(&new.display().to_string()),
            s = sh_quote(&stg), e = sh_quote(&exe_name)
        ))
    } else {
        // Windows: the zip holds mormiPlayer\{mormiplayer.exe, libmpv-2.dll, ...}; unpack it, then
        // copy it over the app folder once this process is gone
        let mut z = zip::ZipArchive::new(fs::File::open(pkg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        z.extract(&stage).map_err(|e| e.to_string())?;
        let new = stage.join("mormiPlayer");
        if !new.join("mormiplayer.exe").exists() {
            let _ = fs::remove_dir_all(&stage);
            return Err("The downloaded archive does not contain the app".into());
        }
        // The helper waits for this process to be gone (two minutes at most), then copies the new
        // files over the app folder, trying again while Windows still holds the old ones, and
        // starts the player. `ping` is the pause: `timeout` fails without a console of its own.
        let cmd = std::env::temp_dir().join(format!("mormiplayer-update-{pid}.cmd"));
        let log = std::env::temp_dir().join("mormiplayer-update.log");
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let sys = Path::new(&system).join("System32");
        // the system's own tools by their full path: another `find` (Git's) may come first in PATH
        let (tasklist, find, ping, xcopy) = (sys.join("tasklist.exe"), sys.join("find.exe"), sys.join("PING.EXE"), sys.join("xcopy.exe"));
        fs::write(
            &cmd,
            format!(
                "@echo off\r\nset L=\"{log}\"\r\necho %date% %time% waiting for {pid} >> %L%\r\nset n=0\r\n:wait\r\n\
                 \"{tasklist}\" /FI \"PID eq {pid}\" /NH 2>nul | \"{find}\" \"{pid}\" >nul || goto copy\r\n\
                 set /a n+=1\r\nif %n% gtr 120 goto copy\r\n\"{ping}\" -n 2 127.0.0.1 >nul\r\ngoto wait\r\n\
                 :copy\r\necho %date% %time% copying after %n% s >> %L%\r\nset t=0\r\n:again\r\n\
                 \"{xcopy}\" /e /y /q /i /r \"{new}\" \"{cur}\" >> %L% 2>&1 && goto done\r\n\
                 set /a t+=1\r\nif %t% gtr 15 goto done\r\n\"{ping}\" -n 2 127.0.0.1 >nul\r\ngoto again\r\n\
                 :done\r\necho %date% %time% copy done (retries %t%), starting the player >> %L%\r\n\
                 rmdir /s /q \"{stg}\"\r\nstart \"\" \"{cur}\\mormiplayer.exe\"\r\n(goto) 2>nul & del \"%~f0\"\r\n",
                new = new.display(),
                log = log.display(),
                tasklist = tasklist.display(),
                find = find.display(),
                ping = ping.display(),
                xcopy = xcopy.display(),
            ),
        )
        .map_err(|e| e.to_string())?;
        spawn_detached(Command::new(sys.join("cmd.exe")).arg("/c").arg(&cmd))
    }
}

fn run_helper(script: &str) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("mormiplayer-update-{}.sh", std::process::id()));
    fs::write(&path, format!("#!/bin/sh\n{script}")).map_err(|e| e.to_string())?;
    spawn_detached(Command::new("/bin/sh").arg(&path))
}

pub fn spawn_detached(cmd: &mut Command) -> Result<(), String> {
    use std::process::Stdio;
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP: a hidden console the helper's tasklist, find
        // and ping share. DETACHED_PROCESS gave each of them a console window of its own and made
        // the wait end at once, so the copy ran while the old player still held its files and the
        // old version started again (fixed the same way in mormiView 0.59.1, mormiCommander 0.23.1).
        cmd.creation_flags(0x08000000 | 0x00000200);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn open_page(url: &str) {
    let url = if allowed(url) { url } else { PAGE };
    let _ = if cfg!(target_os = "macos") {
        Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        Command::new("cmd").args(["/c", "start", "", url]).spawn()
    } else {
        Command::new("xdg-open").arg(url).spawn()
    };
}

/// GitHub's generated release notes as plain lines for a message: no headings, no "Full
/// Changelog" link, and "* Title by @someone in https://…" becomes "• Title".
pub fn plain_notes(notes: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in notes.lines() {
        let l = line.trim();
        if l.starts_with('#') || l.contains("Full Changelog") || l.starts_with("<!--") {
            continue;
        }
        let l = match l.strip_prefix("* ").or_else(|| l.strip_prefix("- ")) {
            Some(item) => {
                let item = item.split(" by @").next().unwrap_or(item);
                let item = item.split(" in https://").next().unwrap_or(item);
                format!("• {}", item.trim())
            }
            None => l.replace("**", ""),
        };
        if l.is_empty() && out.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        out.push(l);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

#[cfg(test)]
mod notes_tests {
    #[test]
    fn plain() {
        let n = "## What's Changed\n* mormiPlayer 0.14.0: new alerts by @mormitech in https://github.com/x/pull/108\n\n\n**Full Changelog**: https://github.com/x/compare/a...b";
        assert_eq!(super::plain_notes(n), "• mormiPlayer 0.14.0: new alerts");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_paths() {
        assert_eq!(plain_path(PathBuf::from(r"\\?\C:\Users\me\mormiPlayer")), PathBuf::from(r"C:\Users\me\mormiPlayer"));
        assert_eq!(plain_path(PathBuf::from(r"\\?\UNC\srv\share\p")), PathBuf::from(r"\\srv\share\p"));
        assert_eq!(plain_path(PathBuf::from("/Applications/mormiPlayer.app")), PathBuf::from("/Applications/mormiPlayer.app"));
    }

    #[test]
    fn versions() {
        assert!(newer("0.5.1", "0.5.0"));
        assert!(newer("v1.0.0", "0.9.9"));
        assert!(!newer("0.5.0", "0.5.0"));
        assert!(!newer("dev", "0.5.0"));
        assert!(newer("0.10.0", "0.9.0"));
    }
    #[test]
    fn hosts() {
        assert!(allowed("https://github.com/x"));
        assert!(allowed("https://objects.githubusercontent.com/a?b=c"));
        assert!(!allowed("http://github.com/x"));
        assert!(!allowed("https://github.com.evil.com/x"));
        assert!(!allowed("https://evilgithub.com/x"));
    }
}

#[cfg(test)]
mod net {
    #[test]
    #[ignore]
    fn live_lookup() {
        let r = super::latest().unwrap();
        println!("latest release: {:?}", r.map(|r| r.version));
    }

    /// The download half of Help → Check for Updates against the published release: finds
    /// this system's package, downloads it and checks it against SHA256SUMS.txt.
    /// `cargo test -- --ignored download_latest --nocapture`
    #[test]
    #[ignore]
    fn download_latest() {
        let r = super::latest().unwrap().expect("no release published");
        let asset = r.asset.clone().expect("no package for this system in the release");
        let sums = r.sums_url.clone().expect("no SHA256SUMS.txt in the release");
        let path = super::download_verified(&asset, &sums, &mut |_, _| {}).unwrap();
        println!("{} {}: {} verified", r.version, asset.0, path.display());
    }
}
