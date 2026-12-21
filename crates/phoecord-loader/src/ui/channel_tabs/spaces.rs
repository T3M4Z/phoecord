//! Only the active strip owns live controls. Hidden slots are local to their strip.
use super::*;

pub const SPACES: usize = 12;
pub const HISTORY: usize = 20;
pub const STYLES: usize = 128;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub style: Group,
    pub tabs: Vec<Tab>,
    pub selected: Option<u8>,
    pub rails: Vec<(u8, u8)>,
    pub recent: Vec<(usize, Tab)>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub route: Route,
    pub style: Group,
}

fn style(g: &Group) -> bool {
    g.members.is_empty()
        && g.uid == 0
        && (g.name.is_empty() || valid_name(&g.name))
        && g.color as usize <= COLORS.len()
        && g.icon as usize <= SYMBOLS.len()
        && g.rgb.is_none_or(|v| v <= 0xffffff)
        && (g.pixels.is_empty() || g.pixels.len() == 100 && g.icon == 0)
}
fn history(rows: &[(usize, Tab)]) -> bool {
    rows.len() <= HISTORY
        && rows
            .iter()
            .all(|(i, t)| *i < LIMIT as usize && t.slot < LIMIT && t.route.valid())
}
impl Book {
    pub fn spaces_valid(&self) -> bool {
        if self.others.len() >= SPACES
            || self.current > self.others.len()
            || !style(&self.desk)
            || !history(&self.recent)
            || self.looks.len() > STYLES
        {
            return false;
        }
        let mut ids = std::collections::HashSet::new();
        self.looks
            .iter()
            .all(|s| s.route.valid() && style(&s.style) && ids.insert(s.route.channel))
            && self.others.iter().all(|s| {
                style(&s.style)
                    && history(&s.recent)
                    && s.tabs.len() <= LIMIT as usize
                    && s.tabs.iter().enumerate().all(|(i, t)| {
                        t.slot < LIMIT
                            && t.route.valid()
                            && s.tabs[..i].iter().all(|a| {
                                a.slot != t.slot
                                    && (a.route.channel != t.route.channel
                                        || a.route.guild == t.route.guild)
                            })
                    })
                    && s.selected
                        .is_none_or(|slot| s.tabs.iter().any(|t| t.slot == slot))
                    && s.rails.len() <= RAIL_LIMIT
                    && s.rails.iter().all(|r| r.1 as usize <= s.tabs.len())
            })
    }
    pub fn space(&self, i: usize) -> (&Group, &[Tab]) {
        if self.current == i {
            (&self.desk, &self.tabs)
        } else {
            let s = &self.others[i - usize::from(i > self.current)];
            (&s.style, &s.tabs)
        }
    }
    pub fn rotate(&mut self, i: usize) -> bool {
        if i == self.current || i > self.others.len() {
            return false;
        }
        let next = self.others.remove(i - usize::from(i > self.current));
        let old = Space {
            style: std::mem::replace(&mut self.desk, next.style),
            tabs: std::mem::replace(&mut self.tabs, next.tabs),
            selected: std::mem::replace(&mut self.selected, next.selected),
            rails: std::mem::replace(&mut self.rails, next.rails),
            recent: std::mem::replace(&mut self.recent, next.recent),
        };
        self.others
            .insert(self.current - usize::from(i < self.current), old);
        self.current = i;
        true
    }
    pub fn create_space(&mut self, name: &str, duplicate: bool, shown: Route) -> bool {
        if self.others.len() + 1 >= SPACES || !valid_name(name) || !shown.valid() {
            return false;
        }
        let mut next = Space {
            style: Group {
                name: name.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        if duplicate {
            next.tabs = self.tabs.clone();
            next.selected = self.selected;
            next.style = self.desk.clone();
            next.style.name = name.into();
            let mut temp = self.clone();
            for &(_, at) in &self.rails {
                let Some(id) = temp.next_divider() else {
                    return false;
                };
                temp.rails.push((id, at));
                next.rails.push((id, at));
            }
        } else {
            next.tabs.push(Tab {
                slot: 0,
                route: shown,
                pinned: false,
                minimized: false,
            });
            next.selected = Some(0);
        }
        self.others.push(next);
        self.rotate(self.others.len())
    }
    pub fn remove_space(&mut self, i: usize) {
        if i == self.current || i > self.others.len() {
            return;
        }
        self.others.remove(i - usize::from(i > self.current));
        if i < self.current {
            self.current -= 1;
        }
    }
    pub fn copy_to_space(&mut self, slot: u8, i: usize) -> bool {
        if i == self.current || i > self.others.len() {
            return false;
        }
        let Some(mut tab) = self.tab(slot).copied() else {
            return false;
        };
        let dst = &mut self.others[i - usize::from(i > self.current)];
        let Some(free) = (0..LIMIT).find(|s| dst.tabs.iter().all(|a| a.slot != *s)) else {
            return false;
        };
        if dst
            .tabs
            .iter()
            .any(|a| a.route.channel == tab.route.channel && a.route != tab.route)
        {
            return false;
        }
        tab.slot = free;
        dst.tabs.push(tab);
        dst.selected.get_or_insert(free);
        true
    }
    pub fn look(&self, r: Route) -> Option<&Group> {
        self.looks.iter().find(|s| s.route == r).map(|s| &s.style)
    }
    pub fn decorate(&mut self, r: Route, g: Group) {
        if !style(&g) || !r.valid() {
            return;
        }
        self.looks.retain(|s| s.route.channel != r.channel);
        if g != Group::default() && self.looks.len() < STYLES {
            self.looks.push(Look { route: r, style: g });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_slots_rails_order_and_history() {
        let mut t = Tabs::default();
        let r = Route {
            channel: 1000000000000000001,
            guild: None,
        };
        t.observe(r, true);
        t.library(Library::Rail(1));
        t.book.tabs[0].pinned = true;
        assert!(t.book.create_space("Games", true, r));
        assert!(t.book.valid());
        assert_eq!(t.book.rails, [(1, 1)]);
        assert!(t.book.copy_to_space(0, 0));
        assert!(t.book.rotate(0));
        assert_eq!(t.book.tabs.len(), 2);
        assert_eq!(t.book.rails, [(0, 1)]);
        t.book.remove_space(1);
        assert!(t.book.valid());
        for _ in 0..25 {
            t.apply(Action::Duplicate);
            t.apply(Action::Close(t.active().unwrap()));
        }
        assert_eq!(t.book.recent.len(), HISTORY);
        t.apply(Action::Reopen);
        assert_eq!(t.book.recent.len(), HISTORY - 1);
    }
}
