//! No bridge or dispatch path. Build ordinary menus against a private, synthetic book.
use super::*;
use crate::ui::channel_tabs::{MenuLayout, Route, Tabs};
#[derive(Clone, Default)]
pub(in super::super) struct Preview {
    pub(in super::super) transient: bool,
    lists: Vec<List>,
    width: f32,
}
impl Preview {
    pub(in super::super) fn build(
        t: &[String],
        menus: &[MenuLayout],
        kind: usize,
        rail: bool,
        w: f32,
        h: f32,
    ) -> Self {
        use Control::*;
        let mut tabs = Tabs::default();
        for channel in 1..=3 {
            tabs.observe(
                Route {
                    channel: 1_000_000_000_000_000_000 + channel,
                    guild: Some(1_000_000_000_000_000_004),
                },
                true,
            );
        }
        for i in 1..=2 {
            tabs.book.name_group(None, &format!("{} {i}", t[40]));
        }
        let routes: Vec<_> = tabs.book.tabs.iter().map(|v| v.route).collect();
        tabs.book
            .save_copies(&routes[..routes.len().min(2)], Some(0), 0);
        tabs.library(if rail {
            Library::Rail(1)
        } else {
            Library::Divider(1)
        });
        let controls = [
            Edit(Action::Select(1)),
            OpenFavorite(0),
            Folder(0),
            Divider(0),
            OpenFavorite(0),
            More,
            Edit(Action::Select(0)),
        ];
        if let Some(&route) = routes.first() {
            tabs.book
                .create_space(&format!("{} 2", t[126]), false, route);
            tabs.book.rotate(0);
        }
        tabs.book.menus = menus.to_vec();
        let f = Snapshot {
            revision: 0,
            account: 0,
            channel: 0,
            book: tabs.book,
            panel: Panel {
                menu: t.into(),
                can_reopen: true,
                ..Default::default()
            },
            awaiting_mount: false,
        };
        let picked = match kind {
            4 => vec![Folder(0), Folder(1)],
            6 => vec![Edit(Action::Select(0)), Edit(Action::Select(1))],
            _ => vec![controls[kind]],
        };
        let (k, rows) = actions::for_selection(&f, controls[kind], picked);
        let rows = actions::layout(&f, k, rows);
        let mut root = List::new(0., 0., rows, w, h);
        // Single-column layouts reserve the left side for the open child.
        root.x = (w - root.width) * if w > 316. { 1. } else { 0.5 };
        Self {
            transient: false,
            lists: vec![root],
            width: w,
        }
    }
    pub(in super::super) fn focus(
        &mut self,
        x: f32,
        y: f32,
        left: f32,
        h: f32,
    ) -> (bool, Option<u8>) {
        let Some(level) = self.lists.iter().rposition(|v| v.contains(x, y)) else {
            self.lists.truncate(1);
            if let Some(root) = self.lists.first_mut() {
                root.hover = None;
            }
            return (false, None);
        };
        let list = &self.lists[level];
        let Some((i, top)) = list.hit(x, y) else {
            return (true, None);
        };
        let id = if level == 0
            || self.lists[..level].iter().all(|l| {
                l.hover
                    .is_some_and(|i| matches!(l.rows[i].id, None | Some(27)))
            }) {
            list.rows[i].id
        } else {
            None
        };
        let width = left + self.width;
        if list.hover != Some(i) {
            self.lists.truncate(level + 1);
            let list = &mut self.lists[level];
            list.hover = Some(i);
            if let Command::Choices(rows) = &list.rows[i].command {
                let mut parent = list.clone();
                parent.x += left;
                let mut child = parent.child(rows.clone(), top, width, h);
                if parent.x >= 154. && child.x + child.width > parent.x && child.x < parent.x {
                    child.width = child.width.min(parent.x - 6.);
                    child.x = parent.x - child.width;
                }
                child.x -= left;
                self.lists.push(child);
            }
        }
        (true, id)
    }
    pub(in super::super) unsafe fn paint(
        &self,
        b: &Builders,
        x: f32,
        y: f32,
        highlight: Option<u8>,
        editing: u8,
        children: &mut Vec<Child>,
    ) -> Option<()> {
        for list in &self.lists {
            let mut styled = list.clone();
            styled.editing = Some(editing);
            if let Some(id) = highlight
                && let Some(i) = list.rows.iter().position(|r| r.id == Some(id))
            {
                styled.hover = Some(i);
            }
            let list = &styled;
            // SAFETY: use ordinary popup blocks without mounting listeners or executing actions.
            let child = unsafe {
                layer(
                    b,
                    list,
                    &Panel {
                        passive: self.transient,
                        ..Default::default()
                    },
                )
            }?;
            let wrapper = Block {
                style: Style {
                    inset: Some([Some(y + list.y), None, None, Some(x + list.x)]),
                    width: Some(Length::Px(list.width)),
                    height: Some(Length::Px(list.height())),
                    ..Style::default()
                },
                children: &[child],
                ..Default::default()
            };
            // SAFETY: child consumed once in its positioned wrapper.
            children.push(unsafe { draw::make(b, wrapper) }?);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn labels() -> Vec<String> {
        (0..crate::ui::channel_tabs::bar::MENU_KEYS.len())
            .map(|i| format!("Label {i}"))
            .collect()
    }
    #[test]
    fn examples_cover_all_contexts_without_repeated_separator_actions() {
        for kind in 0..7 {
            let p = Preview::build(&labels(), &[], kind, false, 340., 900.);
            let root = &p.lists[0];
            assert!(root.rows.len() >= 3, "empty example for {kind}");
            let ids: Vec<_> = root.rows.iter().filter_map(|r| r.id).collect();
            for row in &root.rows {
                if let (Some(83), Command::Choices(items)) = (&row.id, &row.command) {
                    assert!(
                        items
                            .iter()
                            .filter_map(|r| r.id)
                            .all(|id| !ids.contains(&id))
                    );
                }
            }
            assert_eq!(ids.contains(&27), kind <= 1);
        }
    }
    #[test]
    fn narrow_examples_keep_the_parent_label_visible() {
        let mut p = Preview::build(&labels(), &[], 0, false, 420., 340.);
        let x = p.lists[0].x;
        assert_eq!(
            p.focus(x + 20., PAD + ROW * 2. + 10., 12., 340.),
            (true, Some(28))
        );
        let child = &p.lists[1];
        assert!(child.x >= -12. && child.x + child.width <= x);
    }
    #[test]
    fn divider_examples_do_not_mix_shelf_and_strip_actions() {
        for rail in [true, false] {
            let p = Preview::build(&labels(), &[], 3, rail, 320., 500.);
            let has = |id| p.lists[0].rows.iter().any(|r| r.id == Some(id));
            assert_eq!(has(16), rail);
            assert_eq!(has(15), !rail);
        }
    }
    #[test]
    fn edited_submenu_drills_down_and_returns_the_original_command_id() {
        let mut m = actions::defaults(0);
        m.rows[0].nested = true;
        m.rows[0].title = "My copy".into();
        m.rows[1].hidden = true;
        let mut p = Preview::build(&labels(), &[m], 0, false, 320., 500.);
        let r = &p.lists[0];
        assert!(!r.rows.iter().any(|row| row.id == Some(62)));
        let y = r.height() - PAD - 10.;
        assert_eq!(p.focus(160., y, 320., 500.), (true, Some(27)));
        let child = &p.lists[1];
        assert_eq!(child.rows[0].label, "My copy");
        assert_eq!(
            p.focus(child.x + 12., child.y + 12., 320., 500.),
            (true, Some(0))
        );
        assert!(!p.focus(-310., -1., 320., 500.).0);
        assert_eq!(p.lists.len(), 1);
    }
}
