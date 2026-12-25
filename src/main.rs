//! mormiPlayer: an MPC-HC style video player for Linux, macOS and Windows, built on libmpv.
//! See docs/architecture.md for how the pieces fit and docs/mpc-hc-parity.md for what is done.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod mpv;
mod folder;
mod remind;
mod settings;
mod ui;
mod updater;
mod video;

use std::path::PathBuf;

use eframe::egui;

/// Command line: `mormiplayer [--smoke-test SECONDS [--screenshot PNG]] [FILE]`.
pub struct Args {
    pub file: Option<PathBuf>,
    /// Plays FILE for this many seconds, prints what played as JSON and exits (used by CI and
    /// the macOS smoke test; see scripts/smoke-test.sh).
    pub smoke_test: Option<f64>,
    /// With --smoke-test: saves a PNG of the window at the end.
    pub screenshot: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args { file: None, smoke_test: None, screenshot: None };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--version" | "-v" => {
                println!("mormiPlayer {}", updater::VERSION);
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("mormiPlayer {}\n\nUsage: mormiplayer [--smoke-test SECONDS [--screenshot PNG]] [FILE]", updater::VERSION);
                std::process::exit(0);
            }
            "--smoke-test" => {
                let s = it.next().ok_or("--smoke-test needs a number of seconds")?;
                args.smoke_test = Some(s.parse().map_err(|_| format!("Bad number: {s}"))?);
            }
            "--screenshot" => args.screenshot = Some(PathBuf::from(it.next().ok_or("--screenshot needs a path")?)),
            // macOS passes -psn_... when launched from Finder on old systems
            s if s.starts_with("-psn_") => {}
            s if s.starts_with("--") => return Err(format!("Unknown option {s}")),
            _ => args.file = Some(PathBuf::from(a)),
        }
    }
    Ok(args)
}

fn main() -> eframe::Result {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("mormiplayer: {e}");
            std::process::exit(2);
        }
    };
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("mormiPlayer")
            .with_inner_size([960.0, 600.0])
            .with_min_inner_size([360.0, 240.0])
            .with_drag_and_drop(true),
        // remembers the window size and position between runs (MPC-HC: Options → Player)
        persist_window: args.smoke_test.is_none(),
        ..Default::default()
    };
    eframe::run_native("mormiPlayer", options, Box::new(move |cc| Ok(Box::new(ui::Player::new(cc, args)?))))
}
