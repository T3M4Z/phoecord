//! MenuRows: the client's own rows of the message, user, channel and server menus left out or put
//! first, told by their element ids (`copy-link`, `reply`, `user-profile`, ...). The pure part: the
//! rules from `[plugins.menu_rows]` and the new order of one built menu. The hook that applies it to the
//! menu's records is `hooks::context_menu::rows`.
//!
//! A menu is a run of records; a record with no element id (a separator, a heading) ends a
//! section. A row named in `first` moves to the top of its own section, in the order the list
//! names them; a row named in `hide` is left out. Records whose id is not named, PhoeCord's own
//! entries and every record with no id keep their places, so a row of a newer client that nobody
//! knows yet is shown as the client made it.

use phoecord_core::MenuKind;
use phoecord_transport::config::Config;

/// The plugin, its switch and its settings table.
pub const PLUGIN_ID: &str = "menu_rows";

/// The settings, per menu: rows to leave out, rows to put first.
pub const SETTINGS: [(MenuKind, &str, &str); 4] = [
    (MenuKind::Message, "messageHidden", "messageFirst"),
    (MenuKind::User, "userHidden", "userFirst"),
    (MenuKind::Channel, "channelHidden", "channelFirst"),
    (MenuKind::Server, "serverHidden", "serverFirst"),
];

/// The most ids one list takes; more are not read.
pub const LIST_MAX: usize = 64;

/// What one menu's rows get.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Element ids of the rows left out.
    pub hide: Vec<String>,
    /// Element ids of the rows put first in their section, in this order.
    pub first: Vec<String>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.hide.is_empty() && self.first.is_empty()
    }
}

/// The rules of every menu MenuRows changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuRules {
    pub message: Rules,
    pub user: Rules,
    pub channel: Rules,
    pub server: Rules,
}

impl MenuRules {
    /// The rules `cfg` sets; none while the plugin is off.
    pub fn from_config(cfg: &Config) -> MenuRules {
        let mut rules = MenuRules::default();
        if !cfg.is_enabled(PLUGIN_ID) {
            return rules;
        }
        let table = cfg.plugins.get(PLUGIN_ID);
        let list = |key: &str| table.and_then(|t| t.get(key)).map_or(Vec::new(), ids_of);
        for (kind, hide, first) in SETTINGS {
            if let Some(r) = rules.of_mut(kind) {
                *r = Rules {
                    hide: list(hide),
                    first: list(first),
                };
            }
        }
        rules
    }

    /// The rules of `kind`'s menu (`None`: a menu MenuRows leaves alone).
    pub fn of(&self, kind: MenuKind) -> Option<&Rules> {
        match kind {
            MenuKind::Message => Some(&self.message),
            MenuKind::User => Some(&self.user),
            MenuKind::Channel => Some(&self.channel),
            MenuKind::Server => Some(&self.server),
            _ => None,
        }
    }

    fn of_mut(&mut self, kind: MenuKind) -> Option<&mut Rules> {
        match kind {
            MenuKind::Message => Some(&mut self.message),
            MenuKind::User => Some(&mut self.user),
            MenuKind::Channel => Some(&mut self.channel),
            MenuKind::Server => Some(&mut self.server),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        [&self.message, &self.user, &self.channel, &self.server]
            .iter()
            .all(|r| r.is_empty())
    }
}

/// The ids a setting holds: a list of strings (the settings page's list), or one string with an
/// id per line or between commas (a hand-written `config.toml`). Each trimmed and lower-cased;
/// empty ones and `#` comments are dropped.
pub fn ids_of(value: &toml::Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |text: &str| {
        for part in text.split([',', '\n']) {
            let id = part.trim().to_ascii_lowercase();
            if id.is_empty() || id.starts_with('#') || out.contains(&id) || out.len() >= LIST_MAX {
                continue;
            }
            out.push(id);
        }
    };
    match value {
        toml::Value::String(s) => add(s),
        toml::Value::Array(items) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    add(s);
                }
            }
        }
        _ => {}
    }
    out
}

/// The new order of a menu whose records have these element ids (`None`: no id): the indices of
/// the records to keep, in their new order; the ones left out are hidden. `None` when nothing
/// changes. `phoecord` says which ids are PhoeCord's own, which never move.
pub fn plan(
    ids: &[Option<&str>],
    rules: &Rules,
    phoecord: impl Fn(&str) -> bool,
) -> Option<Vec<usize>> {
    if rules.is_empty() {
        return None;
    }
    let named = |id: Option<&str>, list: &[String]| {
        id.filter(|id| !phoecord(id))
            .and_then(|id| list.iter().position(|x| x == id))
    };
    let mut order = Vec::with_capacity(ids.len());
    let mut section: Vec<usize> = Vec::new();
    let close = |section: &mut Vec<usize>, order: &mut Vec<usize>| {
        // A stable sort: the named rows first, by their place in the list; the rest as they were.
        section.sort_by_key(|&i| named(ids[i], &rules.first).unwrap_or(usize::MAX));
        order.append(section);
    };
    for (i, id) in ids.iter().enumerate() {
        match id {
            None => {
                close(&mut section, &mut order);
                order.push(i);
            }
            Some(_) if named(*id, &rules.hide).is_some() => {}
            Some(_) => section.push(i),
        }
    }
    close(&mut section, &mut order);
    let same = order.len() == ids.len() && order.iter().enumerate().all(|(n, &i)| n == i);
    (!same).then_some(order)
}

/// The whole permutation for [`plan`]'s `keep`: the kept records first, in their order, then the
/// left out ones, as they were.
pub fn with_hidden_last(keep: &[usize], len: usize) -> Vec<usize> {
    let mut taken = vec![false; len];
    for &i in keep {
        if let Some(t) = taken.get_mut(i) {
            *t = true;
        }
    }
    let mut all = keep.to_vec();
    all.extend((0..len).filter(|&i| !taken[i]));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(hide: &[&str], first: &[&str]) -> Rules {
        Rules {
            hide: hide.iter().map(|s| s.to_string()).collect(),
            first: first.iter().map(|s| s.to_string()).collect(),
        }
    }

    const MENU: [Option<&str>; 8] = [
        Some("reply"),
        Some("edit"),
        Some("pin"),
        None,
        Some("copy-text"),
        Some("copy-link"),
        Some("phoecord-0"),
        Some("copy-id"),
    ];

    fn ours(id: &str) -> bool {
        id.starts_with("phoecord-")
    }

    #[test]
    fn named_rows_go_first_in_their_own_section_and_hidden_ones_are_left_out() {
        let r = rules(&["edit", "copy-text"], &["copy-id", "pin"]);
        // pin first in the first section; copy-id first in the second; PhoeCord's stays.
        assert_eq!(plan(&MENU, &r, ours), Some(vec![2, 0, 3, 7, 5, 6]));
        let keep = plan(&MENU, &r, ours).unwrap();
        assert_eq!(
            with_hidden_last(&keep, MENU.len()),
            [2, 0, 3, 7, 5, 6, 1, 4]
        );
    }

    #[test]
    fn unknown_ids_separators_and_phoecord_entries_stay() {
        let r = rules(&["no-such-row", "phoecord-0"], &["phoecord-0", "nothing"]);
        assert_eq!(plan(&MENU, &r, ours), None, "nothing changes");
        assert_eq!(plan(&MENU, &Rules::default(), ours), None);
        // A row already first stays where it is: no change at all.
        assert_eq!(plan(&MENU, &rules(&[], &["reply"]), ours), None);
        let r = rules(&["reply", "edit", "pin"], &[]);
        assert_eq!(
            plan(&MENU, &r, ours),
            Some(vec![3, 4, 5, 6, 7]),
            "the separator stays"
        );
    }

    #[test]
    fn settings_are_read_from_a_list_or_from_lines_and_only_while_the_plugin_is_on() {
        let cfg: Config = toml::from_str(
            "[plugins.menu_rows]\nenabled = true\nmessageHidden = [\"Edit\", \" pin \", \"edit\"]\n\
             userFirst = \"user-profile\\n# a comment\\nnote, message-user\"\n",
        )
        .unwrap();
        let r = MenuRules::from_config(&cfg);
        assert_eq!(r.message.hide, ["edit", "pin"]);
        assert_eq!(r.user.first, ["user-profile", "note", "message-user"]);
        assert!(r.channel.is_empty() && r.of(MenuKind::Server).is_some_and(Rules::is_empty));
        assert!(r.of(MenuKind::ChatBar).is_none());
        let off: Config =
            toml::from_str("[plugins.menu_rows]\nmessageHidden = [\"edit\"]\n").unwrap();
        assert!(MenuRules::from_config(&off).is_empty(), "off by default");
    }
}
