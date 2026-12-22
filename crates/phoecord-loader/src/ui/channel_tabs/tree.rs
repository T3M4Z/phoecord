//! One ordered list per parent. Group IDs are indices within one book revision.
//! Omitted loose channels and groups are implicit roots, as in v3.
use super::{Book, DIVIDERS, Entry, LIMIT, bar::Control};
use std::collections::HashSet;

impl Book {
    pub fn parent(&self, e: Entry) -> Option<u8> {
        self.groups
            .iter()
            .position(|g| g.members.contains(&e))
            .map(|i| i as u8)
    }
    pub fn list(&self, parent: Option<u8>) -> Vec<Entry> {
        match parent {
            None => self
                .sequence()
                .into_iter()
                .filter(|e| self.visible_entry(*e))
                .collect(),
            Some(i) => self
                .groups
                .get(i as usize)
                .map(|g| g.members.clone())
                .unwrap_or_default(),
        }
    }
    pub fn control(&self, e: Entry) -> Option<Control> {
        Some(match e {
            Entry::Group(i) => Control::Folder(i),
            Entry::Bookmark(i) => Control::OpenFavorite(i),
            Entry::Divider(i) => Control::Divider(i),
        })
    }
    pub fn contains_group(&self, ancestor: u8, mut child: u8) -> bool {
        for _ in 0..=LIMIT {
            if ancestor == child {
                return true;
            }
            let Some(p) = self.parent(Entry::Group(child)) else {
                return false;
            };
            child = p;
        }
        true
    }
    pub fn walk(&self, parent: Option<u8>) -> Vec<Entry> {
        let mut out = vec![];
        let mut pending = if parent.is_none() {
            self.sequence()
        } else {
            self.list(parent)
        };
        pending.reverse();
        while let Some(e) = pending.pop() {
            if out.contains(&e) {
                continue;
            }
            out.push(e);
            if let Entry::Group(i) = e
                && let Some(g) = self.groups.get(i as usize)
            {
                pending.extend(g.members.iter().rev().copied());
            }
        }
        out
    }
    pub(super) fn tree_valid(&self) -> bool {
        let mut seen = HashSet::new();
        if !self
            .rails
            .iter()
            .chain(self.others.iter().flat_map(|s| &s.rails))
            .all(|&(id, _)| (id as usize) < DIVIDERS && seen.insert(Entry::Divider(id)))
        {
            return false;
        }
        self.order
            .iter()
            .chain(self.groups.iter().flat_map(|g| &g.members))
            .all(|&e| {
                seen.insert(e)
                    && match e {
                        Entry::Group(i) => {
                            (i as usize) < self.groups.len()
                                && self.parent(e).is_none_or(|p| !self.contains_group(i, p))
                        }
                        Entry::Divider(i) => (i as usize) < DIVIDERS,
                        Entry::Bookmark(i) => (i as usize) < self.favorites.len(),
                    }
            })
    }
    pub fn rail(&self, c: Control) -> Option<u8> {
        self.rails
            .iter()
            .find_map(|&(id, at)| (c == Control::Divider(id)).then_some(at))
    }
    pub fn to_rail(&mut self, id: u8, at: u8, anchor: Option<(u8, bool)>) {
        if at as usize > self.tabs.len()
            || id as usize >= DIVIDERS
            || self.rails.len() >= super::RAIL_LIMIT && self.rail(Control::Divider(id)).is_none()
        {
            return;
        }
        self.detach(Entry::Divider(id));
        let i = anchor
            .and_then(|(k, after)| {
                self.rails
                    .iter()
                    .position(|r| r.0 == k)
                    .map(|i| i + usize::from(after))
            })
            .unwrap_or(self.rails.len());
        self.rails.insert(i, (id, at));
    }
    pub fn next_divider(&self) -> Option<u8> {
        (0..DIVIDERS as u8).find(|&i| {
            self.entry(Control::Divider(i)).is_none()
                && self.rail(Control::Divider(i)).is_none()
                && !self.others.iter().any(|s| s.rails.iter().any(|a| a.0 == i))
        })
    }
    pub fn boundary(&self, c: Control) -> Option<u8> {
        let e = self.entry(c)?;
        self.list(self.parent(e))
            .iter()
            .position(|&v| v == e)
            .map(|i| i as u8)
    }
    fn lists(&mut self) -> impl Iterator<Item = &mut Vec<Entry>> {
        std::iter::once(&mut self.order).chain(self.groups.iter_mut().map(|g| &mut g.members))
    }
    pub(crate) fn detach(&mut self, e: Entry) {
        self.local.retain(|x| x.0 != e);
        self.rails.retain(|r| Entry::Divider(r.0) != e);
        for v in self.lists() {
            v.retain(|&x| x != e);
        }
    }
    // Position is measured after removal. Every precondition precedes mutation.
    pub fn relocate(&mut self, items: &[Entry], parent: Option<u8>, pos: u8) {
        if items.is_empty() || parent.is_some_and(|i| i as usize >= self.groups.len()) {
            return;
        }
        for (index, &e) in items.iter().enumerate() {
            if items[..index].contains(&e)
                || match e {
                    Entry::Group(i) => {
                        i as usize >= self.groups.len()
                            || parent.is_some_and(|p| self.contains_group(i, p))
                    }
                    Entry::Divider(i) => i as usize >= DIVIDERS,
                    Entry::Bookmark(i) => i as usize >= self.favorites.len(),
                }
            {
                return;
            }
        }
        // The drop boundary counts visible roots only. A nested item
        // leaving its parent keeps the inherited scope. A drop into a
        // folder always adopts the destination scope.
        let anchor = if parent.is_none() {
            self.list(None)
                .into_iter()
                .filter(|e| !items.contains(e))
                .nth(pos as usize)
        } else {
            None
        };
        let owners: Vec<_> = items
            .iter()
            .map(|&e| {
                if self.control(e).is_some_and(|c| self.rail(c).is_some()) {
                    (self.mode() != super::Shelf::Shared).then_some(self.current)
                } else {
                    self.owner(e)
                }
            })
            .collect();
        self.local.retain(|x| !items.contains(&x.0));
        if parent.is_none() {
            for (&e, owner) in items.iter().zip(owners) {
                if let Some(i) = owner {
                    self.local.push((e, i));
                }
            }
        }
        self.order = self.sequence();
        self.rails.retain(|r| !items.contains(&Entry::Divider(r.0)));
        for v in self.lists() {
            v.retain(|e| !items.contains(e));
        }
        let v = match parent {
            None => &mut self.order,
            Some(i) => &mut self.groups[i as usize].members,
        };
        let at = if parent.is_none() {
            anchor
                .and_then(|a| v.iter().position(|e| *e == a))
                .unwrap_or(v.len())
        } else {
            (pos as usize).min(v.len())
        };
        v.splice(at..at, items.iter().copied());
    }
    pub(crate) fn dissolve(&mut self, i: u8) {
        self.order = self.sequence();
        let group = self.groups.remove(i as usize);
        if let Some((_, owner)) = self.local.iter().find(|x| x.0 == Entry::Group(i)).copied() {
            self.local.extend(group.members.iter().map(|&e| (e, owner)));
        }
        self.forget_root(Entry::Group(i));
        for v in self.lists() {
            if let Some(at) = v.iter().position(|e| *e == Entry::Group(i)) {
                v.splice(at..=at, group.members.iter().copied());
            }
            for e in v {
                if let Entry::Group(j) = e
                    && *j > i
                {
                    *j -= 1;
                }
            }
        }
    }
    pub fn subgroup(&mut self, parent: u8, name: &str) {
        if parent as usize >= self.groups.len() {
            return;
        }
        let i = self.groups.len();
        self.name_group(None, name);
        if i < self.groups.len() {
            self.relocate(&[Entry::Group(i as u8)], Some(parent), u8::MAX);
        }
    }
}

impl Book {
    pub fn saved_at(&self, r: super::Route, parent: Option<u8>) -> Option<u8> {
        self.favorites.iter().enumerate().find_map(|(i, &route)| {
            (route == r
                && self.parent(Entry::Bookmark(i as u8)) == parent
                && (parent.is_some() || self.visible_entry(Entry::Bookmark(i as u8))))
            .then_some(i as u8)
        })
    }
    pub fn can_save(&self, routes: &[super::Route], parent: Option<u8>) -> bool {
        !routes.is_empty()
            && parent.is_none_or(|p| (p as usize) < self.groups.len())
            && routes.iter().enumerate().all(|(i, r)| {
                r.valid()
                    && !self
                        .favorites
                        .iter()
                        .chain(&routes[..i])
                        .any(|prev| prev.channel == r.channel && prev != r)
            })
            && self.favorites.len()
                + routes
                    .iter()
                    .enumerate()
                    .filter(|(i, r)| {
                        !routes[..*i].contains(r) && self.saved_at(**r, parent).is_none()
                    })
                    .count()
                <= super::BOOKMARKS
    }
    // The drop boundary belongs to the original list. An existing bookmark at
    // this destination participates in a positional drop but not a plain save.
    pub fn save_copies(&mut self, routes: &[super::Route], parent: Option<u8>, at: u8) {
        if !self.can_save(routes, parent) {
            return;
        }
        let mut entries = Vec::new();
        let before = self.list(parent);
        for &r in routes {
            let id = if let Some(id) = self.saved_at(r, parent) {
                if at == u8::MAX {
                    continue;
                }
                id
            } else {
                let id = self.favorites.len() as u8;
                self.favorites.push(r);
                if parent.is_none() {
                    self.new_root(Entry::Bookmark(id));
                }
                id
            };
            let entry = Entry::Bookmark(id);
            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }
        let pos = before
            .iter()
            .take(at as usize)
            .filter(|e| !entries.contains(e))
            .count();
        self.relocate(&entries, parent, pos as u8);
    }
    pub fn remove_favorite(&mut self, i: usize) {
        if i >= self.favorites.len() {
            return;
        }
        self.favorites.remove(i);
        self.forget_root(Entry::Bookmark(i as u8));
        self.detach(Entry::Bookmark(i as u8));
        for list in self.lists() {
            for e in list {
                if let Entry::Bookmark(j) = e
                    && (*j as usize) > i
                {
                    *j -= 1;
                }
            }
        }
    }
    pub fn remove_all(&mut self, route: super::Route) {
        for i in (0..self.favorites.len()).rev() {
            if self.favorites[i] == route && self.visible_entry(Entry::Bookmark(i as u8)) {
                self.remove_favorite(i);
            }
        }
    }
    pub fn toggle_root(&mut self, r: super::Route) {
        if let Some(i) = self.saved_at(r, None) {
            self.remove_favorite(i as usize);
        } else {
            self.save_copies(&[r], None, u8::MAX);
        }
    }
}
