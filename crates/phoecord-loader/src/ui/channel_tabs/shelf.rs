//! Only roots carry ownership. One canonical order survives filtering and
//! rotation. Space numbers are logical indices, never indices into 'others'.
use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shelf {
    #[default]
    Shared,
    Local,
    Combined,
}
impl Book {
    pub fn divider_count(&self) -> usize {
        self.rails.len()
            + self
                .order
                .iter()
                .chain(self.groups.iter().flat_map(|g| &g.members))
                .filter(|e| matches!(e, Entry::Divider(_)))
                .count()
    }
    pub fn owner(&self, mut e: Entry) -> Option<usize> {
        for _ in 0..=LIMIT {
            match self.parent(e) {
                Some(i) => e = Entry::Group(i),
                None => return self.local.iter().find(|x| x.0 == e).map(|x| x.1),
            }
        }
        None
    }
    pub fn visible_entry(&self, e: Entry) -> bool {
        match self.owner(e) {
            None => self.mode() != Shelf::Local,
            Some(i) => i == self.current && self.mode() != Shelf::Shared,
        }
    }
    pub(super) fn owners_valid(&self) -> bool {
        if self.local.is_empty() {
            return true;
        }
        let roots = self.sequence();
        self.local.len() <= roots.len()
            && self.local.iter().enumerate().all(|(j, &(e, i))| {
                i <= self.others.len()
                    && roots.contains(&e)
                    && self.parent(e).is_none()
                    && !self.local[..j].iter().any(|x| x.0 == e)
            })
    }
    pub(super) fn new_root(&mut self, e: Entry) {
        if self.mode() != Shelf::Shared {
            self.local.push((e, self.current));
        }
    }
    pub(super) fn forget_root(&mut self, e: Entry) {
        self.local.retain(|x| x.0 != e);
        for (root, _) in &mut self.local {
            match (root, e) {
                (Entry::Bookmark(j), Entry::Bookmark(i)) | (Entry::Group(j), Entry::Group(i))
                    if *j > i =>
                {
                    *j -= 1
                }
                _ => {}
            }
        }
    }
    pub fn local_roots(&self, i: usize) -> Vec<Entry> {
        self.sequence()
            .into_iter()
            .filter(|e| self.local.contains(&(*e, i)))
            .collect()
    }
    // Insert the cloned node before recursing so every new divider and UID
    // participates in the next allocation. Failure discards the entire draft.
    fn clone_branch(&mut self, src: &Book, e: Entry, parent: Option<u8>) -> Option<Entry> {
        let node = match e {
            Entry::Bookmark(i) => {
                if self.favorites.len() >= BOOKMARKS {
                    return None;
                }
                self.favorites.push(*src.favorites.get(i as usize)?);
                Entry::Bookmark((self.favorites.len() - 1) as u8)
            }
            Entry::Divider(_) => Entry::Divider(self.next_divider()?),
            Entry::Group(i) => {
                if self.groups.len() >= LIMIT as usize {
                    return None;
                }
                let mut g = src.groups.get(i as usize)?.clone();
                g.members.clear();
                g.uid = (1..=LIMIT as u64).find(|id| self.groups.iter().all(|g| g.uid != *id))?;
                self.groups.push(g);
                Entry::Group((self.groups.len() - 1) as u8)
            }
        };
        match parent {
            Some(p) => self.groups[p as usize].members.push(node),
            None => self.order.push(node),
        }
        if let (Entry::Group(i), Entry::Group(j)) = (e, node) {
            for &child in &src.groups[i as usize].members {
                self.clone_branch(src, child, Some(j))?;
            }
        }
        Some(node)
    }
    /// Explicit transfers always target the destination root. Preserve the
    /// position of existing roots on conversion. No implicit deduplication.
    pub fn transfer_entries(&mut self, entries: &[Entry], to: Option<usize>, copy: bool) -> bool {
        if entries.is_empty() || to.is_some_and(|i| i > self.others.len()) {
            return false;
        }
        let mut next = self.clone();
        next.order = self.sequence();
        for &e in entries {
            if self.control(e).and_then(|c| self.entry(c)) != Some(e) {
                return false;
            }
            let root = if copy {
                let Some(v) = next.clone_branch(self, e, None) else {
                    return false;
                };
                v
            } else {
                if next.parent(e).is_some() {
                    next.detach(e);
                    next.order.push(e);
                }
                next.local.retain(|x| x.0 != e);
                e
            };
            if let Some(i) = to {
                next.local.push((root, i));
            }
        }
        if !next.valid() {
            return false;
        }
        *self = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Entry::*;
    fn route(n: u64) -> Route {
        Route {
            channel: 1000000000000000000 + n,
            guild: None,
        }
    }
    #[test]
    fn shelves_keep_hidden_order_and_local_copies_across_rotations() {
        let mut t = Tabs::default();
        t.observe(route(1), true);
        t.book.save_copies(&[route(1)], None, 0);
        t.book.shelf = Shelf::Local;
        t.book.name_group(None, "Dev");
        t.book.subgroup(0, "Teams");
        t.library(Library::Insert(Some(1), 0));
        t.book.save_copies(&[route(2)], Some(1), 1);
        t.book.save_copies(&[route(1)], None, 1);
        let b = &mut t.book;
        assert!(b.valid());
        assert_eq!(b.owner(Divider(0)), Some(0));
        assert_eq!(b.list(None), [Group(0), Bookmark(2)]);
        assert!(b.create_space("Copy", true, route(1)));
        assert_eq!(b.list(None), [Group(2), Bookmark(4)]);
        assert_ne!(b.groups[0].uid, b.groups[2].uid);
        assert_eq!(b.owner(Divider(1)), Some(1));
        assert_eq!(b.folder_routes(2), [route(2)]);
        b.remove_all(route(1));
        assert_eq!(b.favorites.len(), 4);
        b.shelf = Shelf::Combined;
        assert_eq!(b.list(None), [Bookmark(0), Group(2)]);
        b.relocate(&[Group(2)], None, 0);
        assert_eq!(b.list(None), [Group(2), Bookmark(0)]);
        b.rotate(0);
        assert_eq!(b.list(None), [Bookmark(0), Group(0), Bookmark(2)]);
        b.relocate(&[Bookmark(0)], Some(1), 0);
        assert_eq!(b.owner(Bookmark(0)), Some(0));
        b.dissolve(0);
        assert_eq!(b.owner(Bookmark(0)), Some(0));
        assert_eq!(b.owner(Group(1)), Some(1));
        b.rotate(1);
        b.remove_space(0);
        assert_eq!(b.owner(Bookmark(0)), None);
        assert_eq!(b.owner(Group(1)), Some(0));
        assert!(b.valid());
        let d = tempfile::tempdir().unwrap();
        store::save(d.path(), 42, b).unwrap();
        assert_eq!(store::load(d.path(), 42).unwrap(), *b);
        store::export(d.path(), 42, b).unwrap();
        std::fs::copy(
            d.path().join("42.export.json"),
            d.path().join("42.import.json"),
        )
        .unwrap();
        assert_eq!(store::candidate(d.path(), 42, false).unwrap(), *b);
        b.shelf = Shelf::Shared;
        store::save(d.path(), 42, b).unwrap();
        assert_eq!(
            store::candidate(d.path(), 42, true).unwrap().shelf,
            Shelf::Combined
        );
    }
    #[test]
    fn failed_duplicate_rolls_back_and_orphan_owners_are_rejected() {
        let mut b = Book {
            shelf: Shelf::Combined,
            ..Book::default()
        };
        b.name_group(None, "A");
        b.subgroup(0, "B");
        b.save_copies(&[route(1)], Some(0), 0);
        b.save_copies(
            &(2..=BOOKMARKS as u64).map(route).collect::<Vec<_>>(),
            None,
            0,
        );
        assert!(b.valid());
        let before = b.clone();
        assert!(!b.create_space("Full", true, route(1)));
        assert_eq!(b, before);
        assert!(!b.transfer_entries(&[Group(0)], None, true));
        assert_eq!(b, before);
        for bad in [
            (Bookmark(0), 0),
            (Group(0), 0),
            (Divider(63), 0),
            (Group(1), 1),
        ] {
            b.local.push(bad);
            assert!(!b.valid());
            b.local.pop();
        }
    }
}
