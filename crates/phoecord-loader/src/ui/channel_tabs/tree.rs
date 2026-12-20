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
            None => self.sequence(),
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
            Entry::Channel(c) => {
                Control::OpenFavorite(self.favorites.iter().position(|r| r.channel == c)? as u8)
            }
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
        let mut pending = self.list(parent);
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
                        Entry::Channel(c) => self.favorites.iter().any(|r| r.channel == c),
                    }
            })
    }
    pub fn next_divider(&self) -> Option<u8> {
        (0..DIVIDERS as u8).find(|&i| self.entry(Control::Divider(i)).is_none())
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
    pub(super) fn detach(&mut self, e: Entry) {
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
                    Entry::Channel(c) => !self.favorites.iter().any(|r| r.channel == c),
                }
            {
                return;
            }
        }
        self.order = self.sequence();
        for v in self.lists() {
            v.retain(|e| !items.contains(e));
        }
        let v = match parent {
            None => &mut self.order,
            Some(i) => &mut self.groups[i as usize].members,
        };
        let at = (pos as usize).min(v.len());
        v.splice(at..at, items.iter().copied());
    }
    pub(super) fn dissolve(&mut self, i: u8) {
        self.order = self.sequence();
        let group = self.groups.remove(i as usize);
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
