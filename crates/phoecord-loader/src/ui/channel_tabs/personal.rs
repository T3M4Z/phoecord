//! Sparse preferences follow their Space through rotation. None always
//! inherits, including when a parent is changed after a workspace is created.
use super::{Book, MenuLayout, Shelf, bar::Options, valid_menus};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Switcher {
    #[default]
    Hidden,
    Icons,
    Names,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    Search,
    Spaces,
    Navigation,
    Tabs,
    Create,
    History,
    Studio,
    Gap,
    Rule,
}
pub const PARTS: [Part; 9] = [
    Part::Search,
    Part::Spaces,
    Part::Navigation,
    Part::Tabs,
    Part::Create,
    Part::History,
    Part::Studio,
    Part::Gap,
    Part::Rule,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub order: [Part; 9],
    pub hidden: Vec<Part>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            order: PARTS,
            hidden: vec![Part::History, Part::Studio, Part::Gap, Part::Rule],
        }
    }
}
impl Layout {
    pub fn valid(&self) -> bool {
        PARTS.iter().all(|p| self.order.contains(p))
            && !self.hidden.contains(&Part::Tabs)
            && !self.hidden.contains(&Part::Spaces)
            && self
                .hidden
                .iter()
                .enumerate()
                .all(|(i, p)| !self.hidden[..i].contains(p))
    }
    pub fn shows(&self, p: Part) -> bool {
        !self.hidden.contains(&p)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub mode: Option<Shelf>,
    pub switcher: Option<Switcher>,
    pub width: Option<u16>,
    pub compact: Option<bool>,
    pub favorites: Option<bool>,
    pub activity: Option<bool>,
    pub fit: Option<bool>,
    pub layout: Option<Layout>,
    pub separate: bool,
    pub menus: Option<Vec<MenuLayout>>,
}
impl Prefs {
    pub fn valid(&self) -> bool {
        (!self.separate || self.menus.is_some())
            && self
                .width
                .is_none_or(|v| matches!(v, 128 | 160 | 198 | 240))
            && self.layout.as_ref().is_none_or(Layout::valid)
            && self.menus.as_deref().is_none_or(valid_menus)
    }
}
impl Book {
    pub fn mode(&self) -> Shelf {
        self.prefs.mode.unwrap_or(self.shelf)
    }
    pub fn menu_profile(&self) -> &[MenuLayout] {
        if self.prefs.separate {
            self.prefs.menus.as_deref().unwrap_or(&self.menus)
        } else {
            &self.menus
        }
    }
    pub fn arrangement(&self) -> Layout {
        self.prefs
            .layout
            .as_ref()
            .or(self.defaults.layout.as_ref())
            .cloned()
            .unwrap_or_default()
    }
    pub fn resolve(&self, mut o: Options) -> Options {
        for p in [&self.defaults, &self.prefs] {
            o.compact = p.compact.unwrap_or(o.compact);
            o.hide_fav = !p.favorites.unwrap_or(!o.hide_fav);
            o.unread = p.activity.unwrap_or(o.unread);
            o.fit = p.fit.unwrap_or(o.fit);
            if let Some(l) = &p.layout {
                o.hub = l.shows(Part::Search);
                o.hide_nav = !l.shows(Part::Navigation);
            }
        }
        o
    }
    pub fn tab_width(&self) -> u16 {
        self.prefs.width.or(self.defaults.width).unwrap_or(198)
    }
    pub fn switcher(&self) -> Switcher {
        self.prefs
            .switcher
            .or(self.defaults.switcher)
            .unwrap_or_default()
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub global: Prefs,
    pub local: Prefs,
    pub shelf: Shelf,
}
#[cfg(any(windows, test))]
impl Settings {
    pub fn from_book(b: &Book) -> Self {
        Self {
            global: b.defaults.clone(),
            local: b.prefs.clone(),
            shelf: b.shelf,
        }
    }
    pub fn apply(&self, b: &mut Book) -> bool {
        if !self.global.valid()
            || self.global.mode.is_some()
            || self.global.menus.is_some()
            || !self.local.valid()
        {
            return false;
        }
        b.shelf = self.shelf;
        b.defaults = self.global.clone();
        b.prefs = self.local.clone();
        true
    }
}
