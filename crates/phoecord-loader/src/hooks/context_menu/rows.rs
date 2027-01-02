//! MenuRows' hook: the client's own rows of a built message, user, channel or server menu left
//! out or put first ([`crate::ui::menu_rows`] decides the order). It runs where PhoeCord's entries
//! go into a finished Vec of records: a build whose builders inline their push ([`super::grow`],
//! the message, user and channel menus) and the 2.0.x server menu's record pass
//! ([`super::Records`]). After PhoeCord's entries went in, the records are moved into the new
//! order, as Rust moves values (their bytes are copied, nothing is dropped twice), and the ones
//! left out end the Vec, which is then made that much shorter. A menu built one push at a time
//! (older builds) keeps its rows as they are, with one log line.
//!
//! These builds give no drop glue for a record (the one MessageLogger uses comes from a push
//! helper, which they do not have), so a record left out is not dropped: its bytes stay in the
//! Vec's spare room and what it owns (its click handler's closure) is never freed, a few dozen
//! bytes for each one left out, each time the menu is built (once per opening on Stable
//! 2.0.102170, by its log). That is bounded ([`LEAK_MAX`]); past it MenuRows only puts rows in
//! order, with one log line.
//!
//! The rules are read from `config.toml` by the menu thread ([`refresh`], every 3 s) and only
//! when the file changed; a menu frame never waits for them.

use super::{Menu, STATE, State};
use crate::hooks::ProcessMemory;
#[cfg(windows)]
use crate::hooks::abi::Memory;
use crate::ui::context_menu::{self as layout, ITEM_MAX};
use crate::ui::menu_rows::{self, MenuRules, Rules};
use phoecord_core::MenuKind;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::SystemTime;

/// The rules in force, from the last `config.toml` read.
static RULES: RwLock<Option<MenuRules>> = RwLock::new(None);
/// The size and time of the `config.toml` they were read from.
static READ_FROM: Mutex<Option<(u64, Option<SystemTime>)>> = Mutex::new(None);
/// Whether any menu has rules: a frame checks this before it takes a lock.
static ANY: AtomicBool = AtomicBool::new(false);

/// How many records were left out with nothing to drop them, and the most there may be.
static LEAKED: AtomicUsize = AtomicUsize::new(0);
pub const LEAK_MAX: usize = 50_000;

/// Which menus' ids were logged (a bit per [`MenuKind`] index), and the other one-time lines.
static SAID: AtomicU32 = AtomicU32::new(0);
const SAID_LEAK: u32 = 1 << 16;
const SAID_PUSH: u32 = 1 << 17;

fn once(state: &State, bit: u32, line: impl FnOnce() -> String) {
    if SAID.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        (state.log)(&line());
    }
}

/// Reads the rules again when `config.toml` changed. On the menu thread.
pub(super) fn refresh() {
    let path = phoecord_transport::config::Paths::resolve().config;
    let stamp = std::fs::metadata(&path)
        .ok()
        .filter(|m| m.is_file() && m.len() > 0)
        .map(|m| (m.len(), m.modified().ok()));
    {
        let mut last = READ_FROM.lock().unwrap_or_else(PoisonError::into_inner);
        if stamp.is_none() || *last == stamp {
            return;
        }
        *last = stamp;
    }
    // A file that does not parse (an editor mid-save) keeps the rules in force.
    let Ok(cfg) = phoecord_transport::config::Config::load(&path) else {
        return;
    };
    let rules = MenuRules::from_config(&cfg);
    let changed = {
        let mut held = RULES.write().unwrap_or_else(PoisonError::into_inner);
        let changed = held.as_ref() != Some(&rules);
        ANY.store(!rules.is_empty(), Ordering::Release);
        *held = Some(rules.clone());
        changed
    };
    if changed && let Some(state) = STATE.get() {
        let push = state.menus.iter().any(|m| {
            let built = m.grow.is_some() || (m.dispatched && m.append == 0);
            !built && rules.of(m.kind).is_some_and(|r| !r.is_empty())
        });
        if push {
            once(state, SAID_PUSH, || {
                "menu rows: on this build some menus are built one push at a time; their rows \
                 stay as the client made them"
                    .to_owned()
            });
        }
        (state.log)(&format!(
            "menu rows: rules read ({} left out, {} put first)",
            [&rules.message, &rules.user, &rules.channel, &rules.server]
                .iter()
                .map(|r| r.hide.len())
                .sum::<usize>(),
            [&rules.message, &rules.user, &rules.channel, &rules.server]
                .iter()
                .map(|r| r.first.len())
                .sum::<usize>(),
        ));
    }
}

/// The rules of `kind`'s menu, when it has any.
fn rules_of(kind: MenuKind) -> Option<Rules> {
    if !ANY.load(Ordering::Acquire) {
        return None;
    }
    let held = RULES.read().unwrap_or_else(PoisonError::into_inner);
    held.as_ref()?.of(kind).filter(|r| !r.is_empty()).cloned()
}

/// Puts the finished `Vec<MenuItem>` at `vec`, `kind`'s menu, in MenuRows' order. On the client's
/// UI thread, inside the hook's breaker.
pub(super) fn apply(state: &State, menu: &Menu, kind: MenuKind, vec: usize) {
    let Some(mut rules) = rules_of(kind) else {
        return;
    };
    let mem = ProcessMemory;
    let (Some(ptr), Some(len)) = (mem.word(vec + 8), mem.word(vec + 0x10)) else {
        return;
    };
    let shape = menu.shape;
    let size = shape.size;
    if len == 0 || len > super::SCAN_MAX || size > ITEM_MAX {
        return;
    }
    let mut record = [0u8; ITEM_MAX];
    let record = &mut record[..size];
    let mut ids: Vec<Option<String>> = Vec::with_capacity(len);
    for i in 0..len {
        if !mem.read(ptr + i * size, record) {
            return;
        }
        ids.push(shape.id_of(record).map(str::to_owned));
    }
    let bit = 1 << super::kind_index(kind).min(15);
    once(state, bit, || {
        let named: Vec<&str> = ids
            .iter()
            .flatten()
            .map(String::as_str)
            .filter(|id| !layout::is_phoecord_id(id))
            .collect();
        format!(
            "menu rows: the {} menu's rows: {}",
            kind.name(),
            named.join(", ")
        )
    });
    let refs: Vec<Option<&str>> = ids.iter().map(Option::as_deref).collect();
    let mut keep = menu_rows::plan(&refs, &rules, layout::is_phoecord_id);
    let hidden = keep.as_ref().map_or(0, |k| len - k.len());
    if hidden > 0 && LEAKED.fetch_add(hidden, Ordering::Relaxed) + hidden > LEAK_MAX {
        once(state, SAID_LEAK, || {
            format!(
                "menu rows: {LEAK_MAX} rows were left out on this build, which has no drop for \
                 them; from now on rows are only put in order, none is left out"
            )
        });
        rules.hide.clear();
        keep = menu_rows::plan(&refs, &rules, layout::is_phoecord_id);
    }
    let Some(keep) = keep else {
        return;
    };
    let order = menu_rows::with_hidden_last(&keep, len);
    // SAFETY: `vec` is the finished menu Vec the hook was handed on the client's UI thread, its
    // `len` records of `size` bytes each; `order` names each of them once.
    if !unsafe { super::grow::reorder(vec, &order, size) } {
        return;
    }
    let kept = keep.len();
    if kept == len {
        return;
    }
    // SAFETY: as above. The length goes down, so the records after `kept` are no longer the
    // Vec's: their bytes stay in its spare room, never read or dropped again.
    unsafe { *((vec + 0x10) as *mut usize) = kept };
}
