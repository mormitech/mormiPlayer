//! macOS: the menus in the system menu bar at the top of the screen, through muda, instead of
//! a menu bar inside the window. The menus are the same functions that draw the egui menus
//! (menus.rs): they run against [`Builder`], which records a tree and answers "chosen" for the
//! entry the user clicked. The tree is rebuilt a few times a second while the player is busy
//! and on every click; the system menu is changed in place, and made again only when its
//! shape changes (new tracks, recent files, chapters). A child module of ui.rs.

use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

use eframe::egui;
use muda::{accelerator::Accelerator, CheckMenuItem, IsMenuItem, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

use super::{menus::Menu, Player};

#[derive(Clone, PartialEq, Debug)]
enum Node {
    Item { id: String, label: String, accel: Option<String>, enabled: bool, checked: Option<bool> },
    Sub { id: String, label: String, enabled: bool, kids: Vec<Node> },
    Sep,
    Services,
    Hide,
    HideOthers,
    ShowAll,
}

/// Text editing keys that also have menu entries in MPC-HC's layout (⌘C Close, ⌘V Add to
/// Playlist from Clipboard, ⌘A Always on Top): in a dialog's text field they edit the text.
const EDIT_KEYS: &[(&str, &str)] = &[("⌘C", "copy"), ("⌘X", "cut"), ("⌘V", "paste"), ("⌘A", "selectall")];

pub struct Builder {
    ctx: egui::Context,
    path: String,
    nodes: Vec<Node>,
    seen: HashMap<String, usize>,
    keys: HashSet<String>,
    clicked: Option<String>,
    /// a dialog window has the keyboard
    dialog_focused: bool,
    /// a text-editing key the menu caught for a dialog
    edit: Option<&'static str>,
}

impl Builder {
    fn new(ctx: &egui::Context, clicked: Option<String>, dialog_focused: bool) -> Builder {
        Builder { ctx: ctx.clone(), path: String::new(), nodes: Vec::new(), seen: HashMap::new(), keys: HashSet::new(), clicked, dialog_focused, edit: None }
    }

    /// The same entry gets the same id on every pass: its submenu path, its label and which
    /// one of that label it is.
    fn id(&mut self, label: &str) -> String {
        let n = self.seen.entry(label.to_string()).or_insert(0);
        *n += 1;
        format!("{}/{}#{}", self.path, label, n)
    }

    /// A menu key (as the menus show it) as a system menu key equivalent. Only keys with ⌘ or ⌥,
    /// or function keys: a bare key (Space, arrows, letters) as a key equivalent would be taken
    /// from text fields too, so those stay with the player's own shortcuts.
    fn accel(&mut self, key: &str) -> Option<String> {
        let a = accel_string(key)?;
        self.keys.insert(a.clone()).then_some(a)
    }

    fn hit(&mut self, id: &str, key: &str) -> bool {
        if self.clicked.as_deref() != Some(id) {
            return false;
        }
        if self.dialog_focused {
            if let Some((_, e)) = EDIT_KEYS.iter().find(|(k, _)| *k == key) {
                self.edit = Some(e);
                return false;
            }
        }
        true
    }

    fn entry(&mut self, label: &str, key: &str, enabled: bool, checked: Option<bool>) -> bool {
        let id = self.id(label);
        let accel = self.accel(key);
        self.nodes.push(Node::Item { id: id.clone(), label: label.to_string(), accel, enabled, checked });
        enabled && self.hit(&id, key)
    }

    fn begin(&mut self, label: &str) -> (String, Vec<Node>, HashMap<String, usize>, String) {
        let id = self.id(label);
        let saved = (std::mem::replace(&mut self.path, id.clone()), std::mem::take(&mut self.nodes), std::mem::take(&mut self.seen), id);
        saved
    }

    fn end(&mut self, saved: (String, Vec<Node>, HashMap<String, usize>, String), label: &str, enabled: bool) {
        let (path, nodes, seen, id) = saved;
        let mut kids = std::mem::replace(&mut self.nodes, nodes);
        while kids.last() == Some(&Node::Sep) {
            kids.pop();
        }
        self.path = path;
        self.seen = seen;
        self.nodes.push(Node::Sub { id, label: label.to_string(), enabled, kids });
    }
}

impl Menu for Builder {
    fn ctx(&self) -> egui::Context {
        self.ctx.clone()
    }
    fn item(&mut self, label: &str, key: &str, enabled: bool) -> bool {
        self.entry(label, key, enabled, None)
    }
    fn check(&mut self, label: &str, key: &str, checked: bool, enabled: bool) -> bool {
        self.entry(label, key, enabled, Some(checked))
    }
    fn radio(&mut self, label: &str, selected: bool, enabled: bool) -> bool {
        self.entry(label, "", enabled, Some(selected))
    }
    fn sub(&mut self, label: &str, enabled: bool, f: &mut dyn FnMut(&mut dyn Menu)) {
        let saved = self.begin(label);
        f(self);
        self.end(saved, label, enabled);
    }
    fn sep(&mut self) {
        if !matches!(self.nodes.last(), None | Some(Node::Sep)) {
            self.nodes.push(Node::Sep);
        }
    }
    fn note(&mut self, text: &str) {
        self.entry(text, "", false, None);
    }
    fn native(&self) -> bool {
        true
    }
}

/// "⌘⇧F10" style keys as muda's accelerator text ("SUPER+SHIFT+F10").
fn accel_string(key: &str) -> Option<String> {
    let key = key.split(", ").last()?.trim();
    if key.is_empty() {
        return None;
    }
    let mut mods = Vec::new();
    let mut rest = key;
    loop {
        if let Some(r) = rest.strip_prefix('⌘') {
            mods.push("SUPER");
            rest = r;
        } else if let Some(r) = rest.strip_prefix('⌥') {
            mods.push("ALT");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            mods.push("SHIFT");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Ctrl+") {
            mods.push("CONTROL");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            mods.push("ALT");
            rest = r;
        } else {
            break;
        }
    }
    let fkey = rest.len() >= 2 && rest.starts_with('F') && rest[1..].chars().all(|c| c.is_ascii_digit());
    if !(mods.contains(&"SUPER") || mods.contains(&"ALT") || fkey) {
        return None;
    }
    let code = match rest {
        "PgUp" => "PAGEUP".to_string(),
        "PgDn" => "PAGEDOWN".to_string(),
        "⌫" => "BACKSPACE".to_string(),
        "Del" => "DELETE".to_string(),
        "Enter" => "ENTER".to_string(),
        "Left" | "Right" | "Up" | "Down" | "Home" | "End" => rest.to_uppercase(),
        r if r.chars().count() == 1 && r.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{}", r.to_uppercase()),
        r => r.to_string(),
    };
    let s = if mods.is_empty() { code } else { format!("{}+{code}", mods.join("+")) };
    s.parse::<Accelerator>().ok().map(|_| s)
}

enum Handle {
    Item(MenuItem),
    Check(CheckMenuItem),
    Sub(Submenu),
}

pub struct MacMenu {
    rx: mpsc::Receiver<String>,
    menu: Option<muda::Menu>,
    tree: Vec<Node>,
    handles: HashMap<String, Handle>,
    last: Instant,
}

impl MacMenu {
    pub fn install(ctx: &egui::Context) -> MacMenu {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let _ = tx.send(e.id().0.clone());
            ctx.request_repaint();
        })));
        MacMenu { rx, menu: None, tree: Vec::new(), handles: HashMap::new(), last: Instant::now() - Duration::from_secs(1) }
    }

    /// The menu bar's titles and how many entries each has, for the smoke-test report.
    pub fn titles(&self) -> Vec<String> {
        self.tree
            .iter()
            .filter_map(|n| match n {
                Node::Sub { label, kids, .. } => Some(format!("{label} ({})", kids.len())),
                _ => None,
            })
            .collect()
    }

    fn sync(&mut self, tree: Vec<Node>, force_checks: bool) {
        if self.menu.is_some() && same_shape(&self.tree, &tree) {
            update(&self.handles, &self.tree, &tree, force_checks);
        } else {
            let menu = muda::Menu::new();
            let mut handles = HashMap::new();
            for n in &tree {
                if let Some(item) = make(n, &mut handles) {
                    let _ = menu.append(item.as_ref());
                }
            }
            menu.init_for_nsapp();
            self.menu = Some(menu);
            self.handles = handles;
        }
        self.tree = tree;
    }
}

fn same_shape(a: &[Node], b: &[Node]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (Node::Item { id: i1, accel: a1, checked: c1, .. }, Node::Item { id: i2, accel: a2, checked: c2, .. }) => i1 == i2 && a1 == a2 && c1.is_some() == c2.is_some(),
            (Node::Sub { id: i1, kids: k1, .. }, Node::Sub { id: i2, kids: k2, .. }) => i1 == i2 && same_shape(k1, k2),
            (x, y) => std::mem::discriminant(x) == std::mem::discriminant(y),
        })
}

fn update(h: &HashMap<String, Handle>, old: &[Node], new: &[Node], force_checks: bool) {
    for (o, n) in old.iter().zip(new) {
        match (o, n, h.get(node_id(n))) {
            (Node::Item { label: l1, enabled: e1, checked: c1, .. }, Node::Item { label: l2, enabled: e2, checked: c2, .. }, Some(Handle::Item(i))) => {
                if l1 != l2 {
                    i.set_text(l2);
                }
                if e1 != e2 {
                    i.set_enabled(*e2);
                }
                let _ = (c1, c2);
            }
            (Node::Item { label: l1, enabled: e1, checked: c1, .. }, Node::Item { label: l2, enabled: e2, checked: c2, .. }, Some(Handle::Check(i))) => {
                if l1 != l2 {
                    i.set_text(l2);
                }
                if e1 != e2 {
                    i.set_enabled(*e2);
                }
                // a click flips the mark by itself, so after a click every mark is set again
                if c1 != c2 || force_checks {
                    i.set_checked(c2.unwrap_or(false));
                }
            }
            (Node::Sub { label: l1, enabled: e1, kids: k1, .. }, Node::Sub { label: l2, enabled: e2, kids: k2, .. }, Some(Handle::Sub(s))) => {
                if l1 != l2 {
                    s.set_text(l2);
                }
                if e1 != e2 {
                    s.set_enabled(*e2);
                }
                update(h, k1, k2, force_checks);
            }
            _ => {}
        }
    }
}

fn node_id(n: &Node) -> &str {
    match n {
        Node::Item { id, .. } | Node::Sub { id, .. } => id,
        _ => "",
    }
}

fn make(n: &Node, handles: &mut HashMap<String, Handle>) -> Option<Box<dyn IsMenuItem>> {
    let accel = |a: &Option<String>| a.as_deref().and_then(|s| s.parse::<Accelerator>().ok());
    Some(match n {
        Node::Item { id, label, accel: a, enabled, checked: None } => {
            let i = MenuItem::with_id(id.as_str(), label, *enabled, accel(a));
            handles.insert(id.clone(), Handle::Item(i.clone()));
            Box::new(i)
        }
        Node::Item { id, label, accel: a, enabled, checked: Some(c) } => {
            let i = CheckMenuItem::with_id(id.as_str(), label, *enabled, *c, accel(a));
            handles.insert(id.clone(), Handle::Check(i.clone()));
            Box::new(i)
        }
        Node::Sub { id, label, enabled, kids } => {
            let s = Submenu::with_id(id.as_str(), label, *enabled);
            for k in kids {
                if let Some(item) = make(k, handles) {
                    let _ = s.append(item.as_ref());
                }
            }
            handles.insert(id.clone(), Handle::Sub(s.clone()));
            Box::new(s)
        }
        Node::Sep => Box::new(PredefinedMenuItem::separator()),
        Node::Services => Box::new(PredefinedMenuItem::services(None)),
        Node::Hide => Box::new(PredefinedMenuItem::hide(None)),
        Node::HideOthers => Box::new(PredefinedMenuItem::hide_others(None)),
        Node::ShowAll => Box::new(PredefinedMenuItem::show_all(None)),
    })
}

impl Player {
    /// One pass over the menus: the application menu, then File … Help.
    fn mac_menus(&mut self, b: &mut Builder) {
        let ctx = b.ctx.clone();
        let saved = b.begin("mormiPlayer");
        if b.item("About mormiPlayer", "", true) {
            self.show_about();
        }
        b.sep();
        if b.item("Settings…", "⌘,", true) {
            self.open_options(None);
        }
        if b.item("Check for Updates…", "", true) {
            self.check_updates();
        }
        b.sep();
        b.nodes.push(Node::Services);
        b.sep();
        b.nodes.push(Node::Hide);
        b.nodes.push(Node::HideOthers);
        b.nodes.push(Node::ShowAll);
        b.sep();
        if b.item("Quit mormiPlayer", "⌘Q", true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        b.end(saved, "mormiPlayer", true);
        // the system's own key equivalents in the application menu
        b.keys.extend(["SUPER+KeyH".to_string(), "ALT+SUPER+KeyH".to_string()]);
        self.all_menus(b);
    }

    /// Runs the clicks that came from the system menu bar and brings it up to date.
    pub(super) fn native_menu(&mut self, ctx: &egui::Context) {
        let Some(mut mm) = self.mac_menu.take() else { return };
        let clicks: Vec<String> = mm.rx.try_iter().collect();
        if clicks.is_empty() && mm.last.elapsed() < Duration::from_millis(250) {
            self.mac_menu = Some(mm);
            return;
        }
        mm.last = Instant::now();
        let focused = super::dialogs::any_focused(ctx);
        let mut tree = None;
        for c in clicks.iter().map(|c| Some(c.clone())).chain(std::iter::once(None)) {
            let mut b = Builder::new(ctx, c, focused);
            self.mac_menus(&mut b);
            if let Some(e) = b.edit {
                super::dialogs::send_edit(ctx, e);
            }
            tree = Some(b.nodes);
        }
        mm.sync(tree.unwrap_or_default(), !clicks.is_empty());
        self.mac_menu = Some(mm);
    }
}

#[cfg(test)]
mod tests {
    use super::accel_string;
    #[test]
    fn accelerators() {
        assert_eq!(accel_string("⌘Q").as_deref(), Some("SUPER+KeyQ"));
        assert_eq!(accel_string("⌘Shift+F10").as_deref(), Some("SUPER+SHIFT+F10"));
        assert_eq!(accel_string("⌥`").as_deref(), Some("ALT+`"));
        assert_eq!(accel_string("⌘⌫").as_deref(), Some("SUPER+BACKSPACE"));
        assert_eq!(accel_string("⌘PgDn").as_deref(), Some("SUPER+PAGEDOWN"));
        assert_eq!(accel_string("F5").as_deref(), Some("F5"));
        assert_eq!(accel_string("⌘,").as_deref(), Some("SUPER+,"));
        assert_eq!(accel_string("Space"), None);
        assert_eq!(accel_string("Shift+Right"), None);
        assert_eq!(accel_string("["), None);
    }
}
