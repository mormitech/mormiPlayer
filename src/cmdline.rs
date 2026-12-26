//! The command line: files plus MPC-HC's switches (Help → Command Line Switches).
//!
//! MPC-HC writes switches as `/name`; that form works on Windows, where a path never starts
//! with `/`. Every system takes `--name` (and `-name`). Switch names ignore case.

use std::path::{Path, PathBuf};

/// What one run (or one forwarded run, see instance.rs) asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    pub files: Vec<PathBuf>,
    /// /add: append the files to the playlist instead of replacing it
    pub add: bool,
    /// /open: open without starting playback
    pub open_only: bool,
    /// /play: start playing (the default, kept for MPC-HC command lines)
    pub play: bool,
    /// /close: quit when playback ends
    pub close: bool,
    pub fullscreen: bool,
    pub minimized: bool,
    /// /new: a new player even when one is running
    pub new: bool,
    pub randomize: bool,
    /// /start ms or /startpos hh:mm:ss, in seconds
    pub start: Option<f64>,
    pub subs: Vec<PathBuf>,
    pub dubs: Vec<PathBuf>,
    /// /dubdelay "file" ms: the audio delay, in seconds
    pub audio_delay: Option<f64>,
    pub mute: bool,
    /// /volume 0..100
    pub volume: Option<f64>,
    /// /fixedsize w,h: the window size
    pub fixed_size: Option<(f32, f32)>,
    /// /help, /h, /?: show the switches
    pub help: bool,
    /// Plays the files for this many seconds, writes what played as JSON and exits (CI and
    /// scripts/smoke-test.sh).
    pub smoke_test: Option<f64>,
    /// With --smoke-test: saves a PNG of the window at the end.
    pub screenshot: Option<PathBuf>,
    /// With --smoke-test: writes the JSON report to this file instead of stdout (a release
    /// build on Windows is a GUI program, which may have no stdout).
    pub report: Option<PathBuf>,
    /// --version
    pub version: bool,
}

impl Args {
    /// Anything for a running player to do (otherwise a second start opens a second player).
    pub fn has_work(&self) -> bool {
        !self.files.is_empty() || !self.subs.is_empty() || !self.dubs.is_empty()
    }
}

/// The text of Help → Command Line Switches and `--help`.
pub const HELP: &str = "\
Usage: mormiplayer [switches] [files or URLs]

On Windows each switch can also be written MPC-HC style, as /name.

  --open            Open the files but do not start playing
  --play            Start playing the files (the default)
  --add             Add the files to the playlist of the running player
  --new             Start a new player even if one is running
  --close           Quit when playback ends
  --fullscreen      Start in full screen
  --minimized       Start minimized
  --randomize       Shuffle the playlist
  --start MS        Start at MS milliseconds
  --startpos TIME   Start at hh:mm:ss (or mm:ss, or seconds)
  --sub FILE        Load a subtitle file
  --dub FILE        Load an extra audio track
  --dubdelay FILE MS  Load an extra audio track, delayed by MS milliseconds
  --mute            Start muted
  --volume N        Set the volume (0 to 100)
  --fixedsize W,H   Set the window size
  --version         Print the version
  --help, /?        Show this help";

fn switch_name(a: &str) -> Option<String> {
    let name = if let Some(s) = a.strip_prefix("--") {
        s
    } else if cfg!(windows) && a.starts_with('/') && a.len() > 1 {
        &a[1..]
    } else if a.starts_with('-') && a.len() > 1 && !a[1..].starts_with(|c: char| c.is_ascii_digit()) {
        &a[1..]
    } else {
        return None;
    };
    Some(name.to_ascii_lowercase())
}

fn absolute(p: &str, cwd: &Path) -> PathBuf {
    // URLs stay as they are
    if p.contains("://") {
        return PathBuf::from(p);
    }
    let path = PathBuf::from(p);
    if path.is_absolute() { path } else { cwd.join(path) }
}

/// Parses `args` (without the program name). Relative paths are made absolute against `cwd`,
/// so a forwarded command line means the same in the running player.
pub fn parse(args: &[String], cwd: &Path) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();
    let need = |it: &mut std::slice::Iter<String>, what: &str| -> Result<String, String> {
        it.next().cloned().ok_or_else(|| format!("{what} needs a value"))
    };
    while let Some(a) = it.next() {
        // macOS passes -psn_... when launched from Finder on old systems
        if a.starts_with("-psn_") {
            continue;
        }
        let Some(name) = switch_name(a) else {
            out.files.push(absolute(a, cwd));
            continue;
        };
        match name.as_str() {
            "open" => out.open_only = true,
            "play" => out.play = true,
            "add" => out.add = true,
            "new" => out.new = true,
            "close" => out.close = true,
            "fullscreen" => out.fullscreen = true,
            "minimized" => out.minimized = true,
            "randomize" => out.randomize = true,
            "mute" => out.mute = true,
            "version" | "v" => out.version = true,
            "help" | "h" | "?" => out.help = true,
            "start" => {
                let v = need(&mut it, a)?;
                let ms: f64 = v.parse().map_err(|_| format!("Bad number of milliseconds: {v}"))?;
                out.start = Some(ms / 1000.0);
            }
            "startpos" => {
                let v = need(&mut it, a)?;
                out.start = Some(crate::ui::parse_time(&v).ok_or_else(|| format!("Bad time: {v}"))?);
            }
            "sub" => out.subs.push(absolute(&need(&mut it, a)?, cwd)),
            "dub" => out.dubs.push(absolute(&need(&mut it, a)?, cwd)),
            "dubdelay" => {
                out.dubs.push(absolute(&need(&mut it, a)?, cwd));
                let v = need(&mut it, a)?;
                let ms: f64 = v.parse().map_err(|_| format!("Bad number of milliseconds: {v}"))?;
                out.audio_delay = Some(ms / 1000.0);
            }
            "volume" => {
                let v = need(&mut it, a)?;
                let n: f64 = v.parse().map_err(|_| format!("Bad volume: {v}"))?;
                out.volume = Some(n.clamp(0.0, 100.0));
            }
            "fixedsize" => {
                let v = need(&mut it, a)?;
                let (w, h) = v.split_once(',').ok_or_else(|| format!("Bad size: {v} (use W,H)"))?;
                let w: f32 = w.trim().parse().map_err(|_| format!("Bad size: {v}"))?;
                let h: f32 = h.trim().parse().map_err(|_| format!("Bad size: {v}"))?;
                out.fixed_size = Some((w.max(200.0), h.max(150.0)));
            }
            "smoke-test" => {
                let v = need(&mut it, a)?;
                out.smoke_test = Some(v.parse().map_err(|_| format!("Bad number: {v}"))?);
            }
            "screenshot" => out.screenshot = Some(PathBuf::from(need(&mut it, a)?)),
            "report" => out.report = Some(PathBuf::from(need(&mut it, a)?)),
            // MPC-HC switches with no meaning here yet; accepted so its command lines still work
            "minimized_tray" | "nofocus" | "unregall" | "regvid" | "regaud" | "regpl" | "regall" | "unregvid"
            | "unregaud" | "unregpl" | "nocrashreporter" | "reset" | "d3dfs" | "slave" | "viewpreset" | "monitor"
            | "shutdown" | "standby" | "hibernate" | "logoff" | "lock" | "monitoroff" | "playnext" | "audiorenderer"
            | "device" | "cd" | "dvd" | "dvdpos" | "pns" | "iconsassoc" | "adminoption" | "ab_start" | "ab_end"
            | "thumbnails" => {
                // the ones that take a value
                if matches!(name.as_str(), "viewpreset" | "monitor" | "slave" | "pns" | "audiorenderer" | "device" | "dvdpos" | "adminoption" | "ab_start" | "ab_end") {
                    it.next();
                }
            }
            _ => return Err(format!("Unknown switch {a} (see --help)")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    fn p(v: &[&str]) -> Args {
        parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>(), Path::new("/base")).unwrap()
    }

    // on Windows a leading / is a switch, so these Unix paths only parse elsewhere
    #[cfg(not(windows))]
    #[test]
    fn files_and_switches() {
        let a = p(&["--add", "a.mkv", "/abs/b.mp4", "https://x.y/v", "--startpos", "1:02", "--Volume", "150"]);
        assert!(a.add);
        assert_eq!(a.files, vec![PathBuf::from("/base/a.mkv"), PathBuf::from("/abs/b.mp4"), PathBuf::from("https://x.y/v")]);
        assert_eq!(a.start, Some(62.0));
        assert_eq!(a.volume, Some(100.0));
        let b = p(&["-start", "1500", "-fixedsize", "800,600", "--dubdelay", "d.mka", "-250", "-viewpreset", "2", "x.mkv"]);
        assert_eq!(b.start, Some(1.5));
        assert_eq!(b.fixed_size, Some((800.0, 600.0)));
        assert_eq!(b.audio_delay, Some(-0.25));
        assert_eq!(b.dubs, vec![PathBuf::from("/base/d.mka")]);
        assert_eq!(b.files, vec![PathBuf::from("/base/x.mkv")]);
        assert!(parse(&["--bogus".into()], Path::new("/")).is_err());
        assert!(p(&["-?"]).help);
    }

    #[cfg(windows)]
    #[test]
    fn slash_switches() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let a = parse(&v(&["/fullscreen", "/Close", "/start", "1500", "--add", "C:\\v.mkv", "rel.mkv"]), Path::new("C:\\w")).unwrap();
        assert!(a.fullscreen && a.close && a.add);
        assert_eq!(a.start, Some(1.5));
        assert_eq!(a.files, vec![PathBuf::from("C:\\v.mkv"), PathBuf::from("C:\\w\\rel.mkv")]);
        assert!(parse(&v(&["/?"]), Path::new("C:\\")).unwrap().help);
    }
}
