//! mormiPlayer: an MPC-HC style video player for Linux, macOS and Windows, built on libmpv.
//! See docs/architecture.md for how the pieces fit and docs/mpc-hc-parity.md for what is done.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cmdline;
mod display;
mod folder;
mod instance;
mod look;
mod mpv;
mod netfs;
mod paths;
mod settings;
mod ui;
mod updater;
mod video;

use eframe::egui;

pub use cmdline::Args;

fn main() -> eframe::Result {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw == ["--update-test"] {
        match updater::update_test() {
            Ok(v) => println!("installing {v}"),
            Err(e) => {
                eprintln!("mormiplayer: update test: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let args = match cmdline::parse(&raw, &cwd) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("mormiplayer: {e}");
            std::process::exit(2);
        }
    };
    if args.version {
        println!("mormiPlayer {}", updater::VERSION);
        return Ok(());
    }
    if args.help && !args.has_work() && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        println!("mormiPlayer {}\n\n{}", updater::VERSION, cmdline::HELP);
        return Ok(());
    }
    let single = args.smoke_test.is_none() && settings::Settings::load().single_instance;
    if let instance::Start::Forwarded = instance::start(&raw, &args, single) {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    instance::mac::install();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("mormiPlayer")
        .with_inner_size(args.fixed_size.map(|(w, h)| [w, h]).unwrap_or([960.0, 600.0]))
        .with_min_inner_size([360.0, 240.0])
        .with_drag_and_drop(true);
    if let Some(icon) = ui::app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        // remembers the window size and position between runs (MPC-HC: Options → Player)
        persist_window: args.smoke_test.is_none() && args.fixed_size.is_none(),
        ..Default::default()
    };
    let report = args.report.clone();
    let result = eframe::run_native("mormiPlayer", options, Box::new(move |cc| Ok(Box::new(ui::Player::new(cc, args)?))));
    // a smoke test that could not even start still leaves a report behind
    if let (Err(e), Some(path)) = (&result, report) {
        let out = serde_json::json!({ "ok": false, "version": updater::VERSION, "error": e.to_string() });
        let _ = std::fs::write(path, format!("{}\n", serde_json::to_string_pretty(&out).unwrap_or_default()));
    }
    result
}
