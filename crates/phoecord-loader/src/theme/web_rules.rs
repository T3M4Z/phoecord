//! The part of a web theme's CSS that is not colour variables: rules such as
//! `[class*="sidebar_"] { background: #111; }`, turned into element rules for the parts of
//! Discord that exist here under an ID.
//!
//! Only what can be told for sure is carried over: a selector whose class names are all known
//! ([`PARTS`]), and the declarations the element rules read that change how a part looks, not
//! where it is. Everything else is listed, so the user knows what a theme lost.

use super::elements::Elements;
use super::elements::read;
use std::collections::{BTreeMap, BTreeSet};

/// The web client's class name (lower case, without its hash) → the element's ID.
pub const PARTS: &[(&str, &str)] = &[
    ("app", "app-body"),
    ("guilds", "rail-nav"),
    ("sidebar", "sidebar-nav"),
    ("sidebarlist", "sidebar-nav"),
    ("privatechannels", "dm-list"),
    ("panels", "user-panels"),
    ("chat", "chat-pane"),
    ("chatcontent", "chat-pane"),
    ("messageswrapper", "chat-messages-document"),
    ("channeltextarea", "composer-area"),
    ("titlewrapper", "channel-header"),
    ("subtitlecontainer", "channel-header"),
    ("titlebar", "title-bar"),
    ("typewindows", "title-bar"),
    ("members", "member-list-aside"),
    ("memberswrap", "member-list-aside"),
    ("userpopout", "profile-popout"),
    ("userpopoutouter", "profile-popout"),
    ("emojipicker", "emoji-picker-dialog"),
    ("peoplecolumn", "friends-main"),
    ("nowplayingcolumn", "friends-active-now"),
    ("profilepanel", "dm-profile-aside"),
];

/// An `aria-label` (lower case) of the web client → the element's ID.
const LABELS: &[(&str, &str)] = &[
    ("servers", "rail-nav"),
    ("servers sidebar", "rail-nav"),
    ("members", "member-list-aside"),
];

/// The declarations carried over.
const PROPS: &[&str] = &[
    "background",
    "background-color",
    "color",
    "border",
    "border-color",
    "border-width",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "border-radius",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
    "opacity",
    "display",
    "backdrop-filter",
];

/// The most rules taken and names listed from one file.
const MOST: usize = 500;

/// What [`translate`] made of a CSS file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WebRules {
    /// Element rules for a theme's `[elements]` `css`; empty when there is none.
    pub css: String,
    /// How many selectors got a rule.
    pub count: usize,
    /// Selectors and at-rules with no place here, once each, in file order.
    pub not_applied: Vec<String>,
    /// Declarations of a selector that did apply which did not (`selector: property`).
    pub dropped: Vec<String>,
    /// The custom properties the rules read.
    pub used: BTreeSet<String>,
}

fn add(list: &mut Vec<String>, item: String) {
    if list.len() < MOST && !list.contains(&item) {
        list.push(item);
    }
}

/// `text` on one line, short enough to be listed.
fn short(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = one.chars().take(80).collect();
    if out.len() < one.len() {
        out.push('…');
    }
    out
}

/// The rules of `css` (comments, `!important` and all) that carry over. `vars` are the file's own
/// custom properties, `colors` the palette it became (`var()` of either is read).
pub fn translate(
    css: &str,
    vars: &BTreeMap<String, String>,
    colors: &BTreeMap<String, String>,
) -> WebRules {
    let (clean, _) = read::blank_comments(css);
    let mut out = WebRules::default();
    let palette: BTreeMap<String, String> = colors
        .iter()
        .map(|(k, v)| (format!("--{k}"), v.clone()))
        .collect();
    let (mut dark, mut light) = (String::new(), String::new());
    for statement in read::statements(&clean, 0).0 {
        let head = statement.head.trim();
        let Some((body, _)) = statement.body else {
            // `@import` is counted by the caller.
            continue;
        };
        if head.starts_with('@') {
            add(&mut out.not_applied, short(head));
            continue;
        }
        let decls: Vec<(String, String)> = read::declarations(body, 0)
            .filter_map(|d| {
                let (name, value) = d.said.ok()?;
                Some((
                    name.trim().to_string(),
                    read::strip_important(value.trim()).trim().to_string(),
                ))
            })
            .filter(|(name, value)| !name.starts_with("--") && !value.is_empty())
            .collect();
        if decls.is_empty() {
            continue;
        }
        for selector in read::list(head) {
            let selector = selector.trim();
            let Some(target) = target(selector) else {
                add(&mut out.not_applied, short(selector));
                continue;
            };
            let mut block = String::new();
            for (name, value) in &decls {
                let name = name.to_ascii_lowercase();
                let value = super::import::resolve(value, vars, &mut out.used);
                if kept(&name, &value, &palette) {
                    block.push_str(&format!("{name}: {value}; "));
                } else {
                    add(&mut out.dropped, format!("{}: {name}", short(selector)));
                }
            }
            if block.is_empty() || out.count >= MOST {
                add(&mut out.not_applied, short(selector));
                continue;
            }
            let hover = if target.hover { ":hover" } else { "" };
            let rule = format!("#{}{hover} {{ {block}}}\n", target.id);
            let into = if target.light { &mut light } else { &mut dark };
            into.push_str(&rule);
            out.count += 1;
        }
    }
    out.css = dark;
    if !light.is_empty() {
        out.css.push_str(&format!(".theme-light {{\n{light}}}\n"));
    }
    out
}

/// Whether the element rules read `name: value`, and it cannot make a part unusable.
fn kept(name: &str, value: &str, palette: &BTreeMap<String, String>) -> bool {
    if !PROPS.contains(&name) || value.contains('\'') {
        return false;
    }
    match name {
        "display" => value == "none",
        // A part faded out on the web comes back on a hover that is not carried over.
        "opacity" => value.parse::<f32>().is_ok_and(|o| o >= 0.3),
        _ => {
            let sheet = Elements::parse(&[format!("#x {{ {name}: {value}; }}")], palette);
            sheet.problems.is_empty() && !sheet.dark.rules.is_empty()
        }
    }
}

struct Target {
    id: &'static str,
    hover: bool,
    light: bool,
}

/// Cuts `selector` at its combinators, keeping brackets and quotes whole; `None` for a sibling
/// combinator.
fn compounds(selector: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut part = String::new();
    let mut depth = 0usize;
    let mut quote = None;
    for c in selector.chars() {
        if let Some(q) = quote {
            part.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            '+' | '~' if depth == 0 => return None,
            c if depth == 0 && (c.is_whitespace() || c == '>') => {
                if !part.is_empty() {
                    out.push(std::mem::take(&mut part));
                }
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    if !part.is_empty() {
        out.push(part);
    }
    Some(out)
}

/// A class name without the hash the web client's build adds (`panels_c48ade`, `panels-2PC5Qz`).
fn stem(class: &str) -> String {
    let stem = class.split(['_', '-']).next().unwrap_or_default();
    stem.to_ascii_lowercase()
}

/// One compound: the ID its class names all stand for (`None` for a part every selector may start
/// with, such as `.theme-dark`), whether it is hovered, and whether it names the light theme.
fn compound(text: &str) -> Option<(Option<&'static str>, bool, bool)> {
    let (mut id, mut hover, mut light, mut global) = (None, false, false, false);
    let mut rest = text;
    let tag: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    match tag.to_ascii_lowercase().as_str() {
        "html" | "body" => global = true,
        "" | "div" | "nav" | "section" | "main" | "aside" | "header" | "form" => {}
        _ => return None,
    }
    rest = &rest[tag.len()..];
    while !rest.is_empty() {
        let found: Option<&'static str> = if let Some(after) = rest.strip_prefix('.') {
            let len = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(after.len());
            let class = &after[..len];
            rest = &after[len..];
            match class {
                "theme-dark" | "visual-refresh" => {
                    global = true;
                    continue;
                }
                "theme-light" => {
                    (global, light) = (true, true);
                    continue;
                }
                _ => Some(lookup(PARTS, &stem(class))?),
            }
        } else if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']')?;
            let inner = &after[..end];
            rest = &after[end + 1..];
            let (name, value) = inner.split_once('=')?;
            let name = name.trim_end_matches(['*', '^', '|']).trim();
            let value = value.trim().trim_matches(['"', '\'']);
            match name {
                "class" => Some(lookup(PARTS, &stem(value.trim_start_matches('.')))?),
                "aria-label" => Some(lookup(LABELS, &value.to_ascii_lowercase())?),
                _ => return None,
            }
        } else if let Some(after) = rest.strip_prefix(":hover") {
            rest = after;
            hover = true;
            continue;
        } else if let Some(after) = rest.strip_prefix(":root") {
            rest = after;
            global = true;
            continue;
        } else {
            rest = rest.strip_prefix("#app-mount")?;
            global = true;
            continue;
        };
        if id.is_some() && id != found {
            return None;
        }
        id = found;
    }
    (id.is_some() || global).then_some((id, hover, light))
}

fn lookup(table: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == name).map(|(_, id)| *id)
}

/// Where a selector's rule goes: its last part's ID, when every part before it is one known here.
fn target(selector: &str) -> Option<Target> {
    let parts = compounds(selector)?;
    let mut light = false;
    let mut last = None;
    for (n, part) in parts.iter().enumerate() {
        let (id, hover, is_light) = compound(part)?;
        light |= is_light;
        let is_last = n + 1 == parts.len();
        if hover && !is_last {
            return None;
        }
        if is_last {
            last = id.map(|id| (id, hover));
        }
    }
    let (id, hover) = last?;
    Some(Target { id, hover, light })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(css: &str) -> WebRules {
        let vars = BTreeMap::from([("accent".to_string(), "#ff0080".to_string())]);
        translate(css, &vars, &BTreeMap::new())
    }

    #[test]
    fn known_parts_become_element_rules() {
        let r = run(
            r#"[class*="guilds_"] { background: #111 !important; width: 90px; }
               .panels_c48ade:hover, .sidebar-2K8pFh { border-radius: 16px; }
               .theme-dark [class^="chat_"] { background-color: var(--accent); }
               nav[aria-label="Servers sidebar"] { display: none; }"#,
        );
        assert_eq!(
            r.css,
            "#rail-nav { background: #111; }\n\
             #user-panels:hover { border-radius: 16px; }\n\
             #sidebar-nav { border-radius: 16px; }\n\
             #chat-pane { background-color: #ff0080; }\n\
             #rail-nav { display: none; }\n"
        );
        assert_eq!(r.count, 5);
        assert!(r.not_applied.is_empty(), "{:?}", r.not_applied);
        assert_eq!(r.dropped, [r#"[class*="guilds_"]: width"#]);
        // The rules load without a complaint.
        let sheet = Elements::parse(&[r.css], &BTreeMap::new());
        assert!(sheet.problems.is_empty(), "{:?}", sheet.problems);
        assert_eq!(sheet.dark.rules.len(), 5);
    }

    #[test]
    fn light_rules_stay_light() {
        let r = run(".theme-light .panels_a1b2c3 { color: #000; }");
        assert_eq!(r.css, ".theme-light {\n#user-panels { color: #000; }\n}\n");
    }

    #[test]
    fn what_cannot_be_told_is_listed() {
        let r = run(r#"[class*="name_"] { color: red; }
               .panels_c48ade .name_1234ab { color: #fff; }
               .sidebar_a.hasNotice_b { color: #fff; }
               ::-webkit-scrollbar { width: 4px; }
               .chat_1:hover .members_2 { color: #fff; }
               .panels_1 + .chat_2 { color: #fff; }
               @media (max-width: 800px) { .chat_1 { color: #fff; } }
               .chat_1 { width: 10px; }
               :root { --accent: #000; }"#);
        assert!(r.css.is_empty(), "{}", r.css);
        assert_eq!(r.not_applied.len(), 8, "{:?}", r.not_applied);
        assert_eq!(r.dropped, [".chat_1: width"]);
    }

    #[test]
    fn a_picture_or_a_faded_part_is_left_out() {
        let r = run(".chat_1 { background: url(x.png); opacity: 0; color: #fff; }");
        assert_eq!(r.css, "#chat-pane { color: #fff; }\n");
        assert_eq!(r.dropped.len(), 2);
    }

    #[test]
    fn every_part_has_an_element_the_built_in_themes_recorded() {
        let paths = [
            include_str!("midnight/element-paths.txt"),
            include_str!("system24/element-paths.txt"),
            include_str!("modern_glass/element-paths.txt"),
        ]
        .concat();
        for (_, id) in PARTS {
            assert!(
                paths
                    .split([' ', '>', '\n'])
                    .any(|p| p == *id || p.strip_prefix(id).is_some_and(|r| r.starts_with(':'))),
                "{id} was never recorded"
            );
        }
    }
}
