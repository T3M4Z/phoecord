//! The windows of the plugins whose window is a page of PhoeCord's settings section instead
//! (Experiments and BetterSessions, as Vencord keeps both in Discord's settings,
//! ImplicitRelationships, whose Friends tab has no hook on Phoenix 0.1.0.2498, QuestMaster,
//! whose dashboard Vencord opens from its settings, FontLoader, whose picker opens here, and USRBG's page to send your own banner): the plugin
//! still builds a [`Modal`]; it is kept here and `ui::section` lays it out as the page. Opening
//! the page's row asks the plugin for it, and a button of the page answers as the modal's would.
//!
//! A page's plugin may also be asked for its window from elsewhere: QuestMaster's title bar
//! button. Its window is then a real window ([`as_window`]) until its page is opened again, so
//! the click does not fill a page nobody looks at.

use crate::ui::modal::Outgoing;
use phoecord_core::{CloseReason, Modal};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Experiments' plugin id.
pub const EXPERIMENTS: &str = "experiments";
/// BetterSessions' plugin id.
pub const SESSIONS: &str = "better_sessions";
/// ImplicitRelationships' plugin id.
pub const IMPLICIT: &str = "implicit_relationships";
/// QuestMaster's plugin id.
pub const QUESTS: &str = "quest_master";
/// FontLoader's plugin id.
pub const FONTS: &str = "font_loader";
/// USRBG's plugin id.
pub const BANNER: &str = "usrbg";
/// Each page's plugin and its `MenuKind::SettingsPage` entry.
const PAGES: [(&str, &str); 6] = [
    (EXPERIMENTS, "experiments"),
    (SESSIONS, "sessions"),
    (IMPLICIT, "implicit"),
    (QUESTS, "page"),
    (FONTS, "page"),
    (BANNER, "banner"),
];

/// The most packages with a page of their own in the sidebar.
pub const SLOTS: usize = 6;

/// A package's page: who, the entry that opens it (also the id of the window that is the page),
/// and its name in the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackagePage {
    pub plugin: &'static str,
    pub entry: &'static str,
    pub label: &'static str,
    /// Whether the package still has the page; its slot is kept meanwhile.
    pub listed: bool,
}

static PACKAGES: Mutex<[Option<PackagePage>; SLOTS]> = Mutex::new([None; SLOTS]);

fn packages() -> std::sync::MutexGuard<'static, [Option<PackagePage>; SLOTS]> {
    PACKAGES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The page in slot `n`, if a package has it now or had it.
pub fn slot(n: usize) -> Option<PackagePage> {
    packages().get(n).copied().flatten()
}

/// The running packages' pages as `(plugin, entry, label)`; whether the list changed. A package
/// keeps its slot, so the open page stays the same page when another package comes or goes.
pub fn set_packages(pages: &[(String, String, String)]) -> bool {
    set_slots(&mut packages(), pages)
}

fn set_slots(slots: &mut [Option<PackagePage>; SLOTS], pages: &[(String, String, String)]) -> bool {
    let before = *slots;
    for page in slots.iter_mut().flatten() {
        page.listed = false;
    }
    let mut sorted: Vec<&(String, String, String)> = pages.iter().collect();
    sorted.sort();
    for (plugin, entry, label) in sorted {
        // Listed already: one page a package.
        if slots
            .iter()
            .flatten()
            .any(|p| p.plugin == plugin && p.listed)
        {
            continue;
        }
        let (Some(plugin), Some(entry), Some(label)) = (
            crate::hooks::element::intern(plugin),
            crate::hooks::element::intern(entry),
            crate::hooks::element::intern(label),
        ) else {
            continue;
        };
        let at = slots
            .iter()
            .position(|s| s.is_some_and(|p| p.plugin == plugin))
            .or_else(|| slots.iter().position(Option::is_none))
            .or_else(|| slots.iter().position(|s| s.is_some_and(|p| !p.listed)));
        if let Some(at) = at {
            slots[at] = Some(PackagePage {
                plugin,
                entry,
                label,
                listed: true,
            });
        }
    }
    before != *slots
}

/// The plugin and entry of `plugin`'s page, a built-in's or a package's.
fn page_of(plugin: &str) -> Option<(&'static str, &'static str)> {
    PAGES
        .iter()
        .find(|(id, _)| *id == plugin)
        .copied()
        .or_else(|| {
            (0..SLOTS)
                .filter_map(slot)
                .find(|p| p.listed && p.plugin == plugin)
                .map(|p| (p.plugin, p.entry))
        })
}

/// Whether the window `modal` of `plugin` is what its page shows. A built-in page's plugin has
/// only that window; a package's page is the window with the entry's id, its others are windows.
fn is_page(plugin: &str, modal: &str) -> bool {
    page_of(plugin)
        .is_some_and(|(_, entry)| PAGES.iter().any(|(id, _)| *id == plugin) || entry == modal)
}

/// How long a page waits for its plugin's window before it says there is no answer: longer than
/// the 15 s a Discord request may take.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// The page whose window was asked for and has not come, and when it was asked.
static AWAITED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Sends a plugin the click that opens its page: `(plugin, entry)`.
pub type Open = Arc<dyn Fn(&'static str, &'static str) + Send + Sync>;
/// Sends plugins what the user did with their windows.
pub type Say = Arc<dyn Fn(Vec<Outgoing>) + Send + Sync>;

static HOST: OnceLock<(Open, Say)> = OnceLock::new();
static WINDOWS: Mutex<BTreeMap<String, Modal>> = Mutex::new(BTreeMap::new());
/// The pages' plugins whose windows are real windows now, not their pages.
static AS_WINDOW: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Where the windows go, for the live checks: the log, and what was said once already.
static LOG: OnceLock<crate::hooks::guard::LogFn> = OnceLock::new();
static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Says `line` in the log once per run, when a log was given ([`set_log`]).
fn say_once(line: String) {
    let Some(log) = LOG.get() else { return };
    if SAID
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(line.clone())
    {
        log(&line);
    }
}

/// Where the pages say where their windows go (once per plugin and kind).
pub fn set_log(log: crate::hooks::guard::LogFn) {
    let _ = LOG.set(log);
}

fn as_window_set() -> std::sync::MutexGuard<'static, BTreeSet<String>> {
    AS_WINDOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `plugin`'s window was asked for outside its page (a title bar button): what it opens next is
/// a real window, until its page is opened again. Nothing for a plugin without a page.
pub fn as_window(plugin: &str) {
    if PAGES.iter().any(|(id, _)| *id == plugin) {
        as_window_set().insert(plugin.to_string());
    }
}

fn awaited() -> std::sync::MutexGuard<'static, Option<(String, Instant)>> {
    AWAITED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the draw should go on asking for frames: a page waits for its window. A second past
/// [`PATIENCE`], so the frame that says there is no answer is drawn too.
pub fn loading() -> bool {
    still_loading(awaited().as_ref().map(|(_, at)| at.elapsed()))
}

fn still_loading(waited: Option<Duration>) -> bool {
    waited.is_some_and(|w| w < PATIENCE + Duration::from_secs(1))
}

/// Whether `plugin`'s page has waited too long for its window.
pub fn gave_up(plugin: &str) -> bool {
    awaited()
        .as_ref()
        .is_some_and(|(id, at)| id == plugin && at.elapsed() >= PATIENCE)
}

fn windows() -> std::sync::MutexGuard<'static, BTreeMap<String, Modal>> {
    WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who opens the pages and hears their buttons; the first call counts.
pub fn connect(open: Open, say: Say) {
    let _ = HOST.set((open, say));
}

/// Keeps `modal` when `plugin`'s windows are pages; whether it did. A page's plugin asked for a
/// real window ([`as_window`]) gets one: its page drops what it kept, and asks anew once opened.
pub fn take(plugin: &str, modal: &Modal) -> bool {
    if !is_page(plugin, &modal.id) {
        return false;
    }
    if as_window_set().contains(plugin) {
        windows().remove(plugin);
        say_once(format!(
            "modal: {plugin}'s window opens as a window (asked outside its settings page)"
        ));
        return false;
    }
    awaited().take_if(|(id, _)| id == plugin);
    windows().insert(plugin.to_string(), modal.clone());
    say_once(format!(
        "modal: {plugin}'s window is kept for its settings page"
    ));
    true
}

/// The plugin closed its window `modal`; whether a page had it.
pub fn drop_window(plugin: &str, modal: &str) -> bool {
    is_page(plugin, modal) && windows().remove(plugin).is_some()
}

/// The window `plugin`'s page shows.
pub fn window(plugin: &str) -> Option<Modal> {
    windows().get(plugin).cloned()
}

/// A row of the settings sidebar was clicked: `plugin` is its page's, if it is a plugin's. The
/// windows of the pages left are closed (BetterSessions then counts its sessions as seen), and
/// the opened page's is asked for. Whether one was asked for.
pub fn selected(plugin: Option<&str>) -> bool {
    if let Some(id) = plugin {
        // The page is open: the plugin's window is its page again.
        as_window_set().remove(id);
    }
    let Some((open, say)) = HOST.get() else {
        return false;
    };
    let mut closed = Vec::new();
    windows().retain(|id, modal| {
        let keep = Some(id.as_str()) == plugin;
        if !keep {
            closed.push(Outgoing::Closed {
                plugin: id.clone(),
                modal: modal.id.clone(),
                reason: CloseReason::Button,
            });
        }
        keep
    });
    if !closed.is_empty() {
        say(closed);
    }
    let asked = plugin.and_then(page_of);
    // A window already there is shown while the new one comes.
    *awaited() = asked
        .filter(|(id, _)| !windows().contains_key(*id))
        .map(|(id, _)| (id.to_string(), Instant::now()));
    match asked {
        Some((id, entry)) => {
            say_once(format!(
                "settings page: {id}'s page asks {id}/{entry} for its window"
            ));
            open(id, entry);
            true
        }
        None => false,
    }
}

/// What the plugin hears for the button `action` of its window with `fields` filled in.
fn said(plugin: &str, modal: &str, action: &str, fields: Vec<(String, String)>) -> Vec<Outgoing> {
    let mut out: Vec<Outgoing> = fields
        .into_iter()
        .map(|(field, value)| Outgoing::Field {
            plugin: plugin.to_string(),
            modal: modal.to_string(),
            field,
            value,
        })
        .collect();
    out.push(Outgoing::Action {
        plugin: plugin.to_string(),
        modal: modal.to_string(),
        action: action.to_string(),
    });
    out
}

/// A button of `plugin`'s page was clicked; whether the plugin was told.
pub fn press(plugin: &str, action: &str, fields: Vec<(String, String)>) -> bool {
    let (Some((_, say)), Some(modal)) = (HOST.get(), window(plugin)) else {
        return false;
    };
    say(said(plugin, &modal.id, action, fields));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pages_plugins_windows_are_kept() {
        let modal = Modal::new("sessions", "Sessions");
        assert!(!take("custom_rpc", &modal));
        assert!(take(SESSIONS, &modal));
        assert_eq!(window(SESSIONS), Some(modal));
        assert!(drop_window(SESSIONS, "sessions"));
        assert_eq!(window(SESSIONS), None);
    }

    #[test]
    fn a_window_asked_outside_the_page_is_a_window_until_the_page_opens() {
        let modal = Modal::new("quest_master", "QuestMaster");
        assert!(take(QUESTS, &modal), "a page's window by default");
        as_window(QUESTS);
        assert!(!take(QUESTS, &modal), "the title bar asked: a real window");
        assert_eq!(window(QUESTS), None, "the page drops what it kept");
        assert!(!take(QUESTS, &modal), "until the page is opened");
        // No host connected in tests: `selected` asks nobody, but the page is open again.
        assert!(!selected(Some(QUESTS)));
        assert!(take(QUESTS, &modal));
        assert!(drop_window(QUESTS, "quest_master"));
        as_window("custom_rpc");
        assert!(
            !as_window_set().contains("custom_rpc"),
            "no page, nothing kept"
        );
    }

    #[test]
    fn font_loader_window_is_kept_for_its_page_and_respects_as_window() {
        let modal = Modal::new("font_loader", "FontLoader");
        assert!(take(FONTS, &modal));
        assert_eq!(window(FONTS), Some(modal.clone()));
        as_window(FONTS);
        assert!(!take(FONTS, &modal));
        assert_eq!(window(FONTS), None);
        assert!(!take(FONTS, &modal));
        assert!(!selected(Some(FONTS)));
        assert!(take(FONTS, &modal));
        assert_eq!(window(FONTS), Some(modal));
        assert!(drop_window(FONTS, "font_loader"));
        assert_eq!(window(FONTS), None);
    }

    #[test]
    fn packages_keep_their_slot_and_only_the_entrys_window_is_the_page() {
        let page = |id: &str| (id.to_string(), "page".to_string(), format!("{id} page"));
        let mut slots = [None; SLOTS];
        assert!(set_slots(&mut slots, &[page("b")]));
        assert!(set_slots(&mut slots, &[page("a"), page("b")]));
        assert_eq!(slots[0].unwrap().plugin, "b", "kept its slot");
        assert_eq!(slots[1].unwrap().plugin, "a");
        assert!(!set_slots(&mut slots, &[page("b"), page("a")]));
        assert!(set_slots(&mut slots, &[page("a")]));
        assert!(!slots[0].unwrap().listed);
        assert!(set_slots(&mut slots, &[page("a"), page("b")]));
        assert_eq!(slots[0].unwrap().plugin, "b");
        // More packages than slots: the rest have no page, none panics.
        let many: Vec<_> = (0..SLOTS + 2).map(|i| page(&format!("p{i}"))).collect();
        set_slots(&mut slots, &many);
        assert_eq!(slots.iter().flatten().filter(|p| p.listed).count(), SLOTS);
    }

    #[test]
    fn a_page_stops_waiting() {
        assert!(!still_loading(None));
        assert!(still_loading(Some(Duration::ZERO)));
        assert!(still_loading(Some(PATIENCE)));
        assert!(!still_loading(Some(PATIENCE * 2)));
        assert!(!gave_up(EXPERIMENTS));
    }

    #[test]
    fn a_button_says_the_fields_first() {
        let out = said(
            EXPERIMENTS,
            "w",
            "search",
            vec![("filter".into(), "x".into())],
        );
        assert!(matches!(&out[0], Outgoing::Field { field, value, .. }
            if field == "filter" && value == "x"));
        assert!(matches!(&out[1], Outgoing::Action { action, .. } if action == "search"));
    }
}
