//! Previous / next media file in the same folder (Navigate → Previous/Next file, After
//! Playback → Play next file in the folder), in MPC-HC's natural order ("2" before "10").

use std::{cmp::Ordering, path::{Path, PathBuf}};

use crate::ui::VIDEO_EXTS;

/// Compares names the way people count: digit runs by value, the rest case-insensitively.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(|c| c.is_ascii_digit()) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)).then_with(|| na.len().cmp(&nb.len()));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

pub fn is_media(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.contains(&e.to_lowercase().as_str()))
}

/// The media files of a folder in natural order.
pub fn media_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && is_media(p)).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| natural_cmp(&a.file_name().unwrap_or_default().to_string_lossy(), &b.file_name().unwrap_or_default().to_string_lossy()));
    v
}

/// The file after (or before) `current` among `files`.
pub fn neighbour(files: &[PathBuf], current: &Path, forward: bool) -> Option<PathBuf> {
    let i = files.iter().position(|f| f == current)?;
    let j = if forward { i.checked_add(1)? } else { i.checked_sub(1)? };
    files.get(j).cloned()
}

pub fn next_in_folder(current: &Path, forward: bool) -> Option<PathBuf> {
    neighbour(&media_in(current.parent()?), current, forward)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn natural_order() {
        let mut v = vec!["ep10.mkv", "Ep2.mkv", "ep1.mkv", "ep02b.mkv", "a.mkv"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a.mkv", "ep1.mkv", "Ep2.mkv", "ep02b.mkv", "ep10.mkv"]);
    }
    #[test]
    fn neighbours() {
        let f: Vec<PathBuf> = ["/d/1.mkv", "/d/2.mkv", "/d/3.mkv"].iter().map(PathBuf::from).collect();
        assert_eq!(neighbour(&f, Path::new("/d/2.mkv"), true), Some(PathBuf::from("/d/3.mkv")));
        assert_eq!(neighbour(&f, Path::new("/d/1.mkv"), false), None);
        assert_eq!(neighbour(&f, Path::new("/d/3.mkv"), true), None);
    }
}
