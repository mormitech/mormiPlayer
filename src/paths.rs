//! Where mormiPlayer keeps its files: the user's config folder, or a portable folder next to
//! the player.

use std::{fs, path::PathBuf};

/// The name of the folder that makes the player portable (MPC-BE Options → Player → "Location
/// of settings: player folder"): when it sits next to the player, everything is kept in it.
pub const PORTABLE_DIR: &str = "mormiPlayer-settings";

/// The folder the player is in: the one with mormiplayer(.exe), or on macOS the one with the
/// .app. A symlink (Homebrew's bin/) leads to where it points.
pub fn player_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = fs::canonicalize(&exe).unwrap_or(exe);
    if cfg!(target_os = "macos") {
        if let Some(app) = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app")) {
            return app.parent().map(PathBuf::from);
        }
    }
    exe.parent().map(PathBuf::from)
}

/// The portable settings folder, when there is one.
pub fn portable_dir() -> Option<PathBuf> {
    player_dir().map(|d| d.join(PORTABLE_DIR)).filter(|d| d.is_dir())
}

/// The user's own settings folder, whether or not the player is portable.
pub fn user_config_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "APPDATA" } else { "HOME" }).map(PathBuf::from)?;
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Application Support/mormiPlayer")
    } else if cfg!(windows) {
        home.join("mormiPlayer")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("mormiPlayer")
    })
}

/// Where settings, playback positions and the update preferences live.
pub fn config_dir() -> Option<PathBuf> {
    portable_dir().or_else(user_config_dir)
}

/// Moves everything between the user's folder and the portable folder (Options → Player).
/// The files are copied, then the old copies removed; positions/ comes along.
pub fn set_portable(on: bool) -> Result<PathBuf, String> {
    let player = player_dir().ok_or("Cannot tell where the player is")?;
    let portable = player.join(PORTABLE_DIR);
    let user = user_config_dir().ok_or("No home folder")?;
    let (from, to) = if on { (user, portable.clone()) } else { (portable.clone(), user) };
    fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    copy_tree(&from, &to)?;
    if on {
        // only the copy in the player folder is used from now on; leave the user's folder alone
        // so nothing is lost if the player folder goes away
        Ok(to)
    } else {
        fs::remove_dir_all(&portable).map_err(|e| format!("{}: {e}", portable.display()))?;
        Ok(to)
    }
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    let Ok(rd) = fs::read_dir(from) else { return Ok(()) };
    for e in rd.flatten() {
        let name = e.file_name();
        if name == "instance.json" {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        if src.is_dir() {
            fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
            copy_tree(&src, &dst)?;
        } else {
            fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}
