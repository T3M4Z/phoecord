//! No bridge or dispatch path. Build ordinary menus against a private, synthetic book.
use super::*;
use crate::ui::channel_tabs::{MenuLayout, Route, Tabs};
#[derive(Clone, Default)]
pub(in super::super) struct Preview(Vec<List>);
impl Preview {
    pub(in super::super) fn build(
        t: &[String],
        menus: &[MenuLayout],
        kind: usize,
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
        tabs.library(Library::Divider(1));
        let controls = [
            Edit(Action::Select(1)),
            OpenFavorite(0),
            Folder(0),
            Divider(0),
            OpenFavorite(0),
            More,
            Edit(Action::Select(0)),
        ];
        tabs.book.menus = menus.to_vec();
        let f = Snapshot {
            revision: 0,
            account: 0,
            channel: 0,
            book: tabs.book,
            panel: Panel {
                menu: t.to_vec(),
                can_reopen: true,
                ..Default::default()
            },
            awaiting_mount: false,
        };
        let picked = match kind {
            4 => vec![OpenFavorite(0), OpenFavorite(1)],
            6 => vec![Edit(Action::Select(0)), Edit(Action::Select(1))],
            _ => vec![],
        };
        let (k, rows) = actions::for_selection(&f, controls[kind], picked);
        let rows = actions::layout(&f, k, rows);
        let mut root = List::new(0., 0., rows, w, h);
        root.x = (w - root.width) * 0.5;
        Self(vec![root])
    }
    pub(in super::super) fn focus(
        &mut self,
        x: f32,
        y: f32,
        left: f32,
        h: f32,
    ) -> (bool, Option<u8>) {
        let Some(level) = self.0.iter().rposition(|v| v.contains(x, y)) else {
            self.0.truncate(1);
            if let Some(root) = self.0.first_mut() {
                root.hover = None;
            }
            return (false, None);
        };
        let list = &self.0[level];
        let Some((i, top)) = list.hit(x, y) else {
            return (true, None);
        };
        let id = if level == 0
            || self.0[..level].iter().all(|l| {
                l.hover
                    .is_some_and(|i| matches!(l.rows[i].id, None | Some(27)))
            }) {
            list.rows[i].id
        } else {
            None
        };
        let width = left + self.0[0].x * 2. + self.0[0].width;
        if list.hover != Some(i) {
            self.0.truncate(level + 1);
            let list = &mut self.0[level];
            list.hover = Some(i);
            if let Command::Choices(rows) = &list.rows[i].command {
                let mut parent = list.clone();
                parent.x += left;
                let mut child = parent.child(rows.clone(), top, width, h);
                child.x -= left;
                self.0.push(child);
            }
        }
        (true, id)
    }
    pub(in super::super) unsafe fn paint(
        &self,
        b: &Builders,
        x: f32,
        y: f32,
        children: &mut Vec<Child>,
    ) -> Option<()> {
        for list in &self.0 {
            // SAFETY: use ordinary popup blocks without mounting listeners or executing actions.
            let child = unsafe { layer(b, list, &Panel::default()) }?;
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
        (0..115).map(|i| format!("Label {i}")).collect()
    }
    #[test]
    fn examples_cover_all_contexts_without_repeated_separator_actions() {
        for kind in 0..7 {
            let p = Preview::build(&labels(), &[], kind, 340., 900.);
            let root = &p.0[0];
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
            assert!(!ids.contains(&27));
        }
    }
    #[test]
    fn edited_submenu_drills_down_and_returns_the_original_command_id() {
        let mut m = actions::defaults(0);
        m.rows[0].nested = true;
        m.rows[0].title = "My copy".into();
        m.rows[1].hidden = true;
        let mut p = Preview::build(&labels(), &[m], 0, 320., 500.);
        let r = &p.0[0];
        assert!(!r.rows.iter().any(|row| row.id == Some(62)));
        let y = r.height() - PAD - 10.;
        assert_eq!(p.focus(160., y, 320., 500.), (true, Some(27)));
        let child = &p.0[1];
        assert_eq!(child.rows[0].label, "My copy");
        assert_eq!(
            p.focus(child.x + 12., child.y + 12., 320., 500.),
            (true, Some(0))
        );
        assert!(!p.focus(-310., -1., 320., 500.).0);
        assert_eq!(p.0.len(), 1);
    }
}
