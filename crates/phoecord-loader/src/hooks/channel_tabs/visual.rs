//! Test-only adapter. Capture the production Block tree before ABI conversion.
//! Child tokens are private to this thread and are never passed to GPUI.
use super::{Bridge, Snapshot, drag, draw, editor, popup};
use crate::hooks::{
    abi::Memory,
    element::{Block, Child, stand_in::BUILDERS},
    style::{Align, Direction, Hsla, Justify, Length, Style},
};
use crate::ui::channel_tabs::{
    Action, Library, Route, Tabs,
    bar::{Bar, Control::*, Labels, Options},
};
use phoecord_transport::phoenix_store::channels::Channel;
use std::{
    cell::RefCell,
    fmt::Write,
    sync::{Arc, mpsc},
};

#[derive(Default)]
struct Scene {
    nodes: Vec<String>,
    html: String,
}
thread_local! {static SCENE:RefCell<Option<Scene>>=const{RefCell::new(None)};}
fn color(c: Hsla) -> String {
    format!(
        "hsla({},{:.2}%,{:.2}%,{})",
        360. * c.h,
        100. * c.s,
        100. * c.l,
        c.a
    )
}
fn css(s: Style) -> String {
    let mut out = String::new();
    macro_rules! put {
        ($key:expr,$val:expr) => {
            write!(out, "{}:{};", $key, $val).unwrap()
        };
    }
    if let Some(axis) = s.flex {
        put!("display", "flex");
        put!(
            "flex-direction",
            match axis {
                Direction::Column => "column",
                Direction::ColumnReverse => "column-reverse",
                Direction::Row => "row",
            }
        );
    }
    if s.wrap {
        put!("flex-wrap", "wrap");
    }
    if s.clip {
        put!("overflow", "hidden");
    }
    if let Some(a) = s.align {
        put!(
            "align-items",
            match a {
                Align::Center => "center",
                Align::End | Align::FlexEnd => "flex-end",
                Align::Stretch => "stretch",
                _ => "flex-start",
            }
        );
    }
    if let Some(j) = s.justify {
        put!(
            "justify-content",
            match j {
                Justify::Center => "center",
                Justify::End | Justify::FlexEnd => "flex-end",
                Justify::SpaceBetween => "space-between",
                _ => "flex-start",
            }
        );
    }
    for (k, v) in [
        ("width", s.width),
        ("height", s.height),
        ("min-width", s.min_width),
        ("min-height", s.min_height),
        ("max-height", s.max_height),
    ] {
        if let Some(l) = v {
            put!(
                k,
                match l {
                    Length::Fraction(p) => format!("{}%", p * 100.),
                    Length::Px(x) => format!("{x}px"),
                    Length::Auto => "auto".into(),
                }
            );
        }
    }
    for (k, v) in [("padding", s.padding), ("margin", s.margin)] {
        if let Some(e) = v {
            put!(
                k,
                format!("{}px {}px {}px {}px", e.top, e.right, e.bottom, e.left)
            );
        }
    }
    if let Some(edges) = s.inset {
        put!("position", "absolute");
        for (k, v) in ["top", "right", "bottom", "left"].into_iter().zip(edges) {
            if let Some(p) = v {
                put!(k, format!("{p}px"));
            }
        }
    }
    for (k, v) in [
        ("border-radius", s.radius),
        ("gap", s.gap),
        ("font-size", s.text_size),
    ] {
        if let Some(p) = v {
            put!(k, format!("{p}px"));
        }
    }
    for (k, v) in [("color", s.text_color), ("background", s.background)] {
        if let Some(c) = v {
            put!(k, color(c));
        }
    }
    for (k, v) in [
        ("flex-shrink", s.shrink),
        ("flex-grow", s.grow),
        ("opacity", s.opacity),
    ] {
        if let Some(n) = v {
            put!(k, n);
        }
    }
    if let Some(border) = s.border {
        put!(
            "border",
            format!("{}px solid {}", border.width, color(border.color))
        );
    }
    out
}
pub(super) fn capture(block: Block<'_>) -> Option<Child> {
    SCENE.with_borrow_mut(|slot| {
        let s = slot.as_mut()?;
        let mut html = format!("<div style='{}'>", css(block.style));
        for child in block.children {
            match child {
                Child::Ready([id, 0, 0, 0]) => html.push_str(&std::mem::take(&mut s.nodes[*id])),
                Child::Text(v) => write!(
                    html,
                    "<span>{}</span>",
                    v.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                )
                .unwrap(),
                _ => panic!("unexpected native element in offline capture"),
            }
        }
        html.push_str("</div>");
        let id = s.nodes.len();
        s.nodes.push(html);
        Some(Child::Ready([id, 0, 0, 0]))
    })
}
pub(super) fn place(child: Child, x: f32, y: f32) -> bool {
    SCENE.with_borrow_mut(|slot| {
        let Some(s) = slot else { return false };
        let Child::Ready([id, 0, 0, 0]) = child else {
            panic!()
        };
        write!(
            s.html,
            "<section style='left:{x}px;top:{y}px'>{}</section>",
            s.nodes[id]
        )
        .unwrap();
        true
    })
}
struct Words;
impl Memory for Words {
    fn read(&self, at: usize, buf: &mut [u8]) -> bool {
        if buf.len() != 8 || !(128..160).contains(&at) {
            return false;
        }
        buf.copy_from_slice(&u64::from(at < 152).to_le_bytes());
        true
    }
}
pub(super) fn fixture(w: usize, lang: &str) -> Snapshot {
    build_fixture(w, lang, false, "")
}
fn build_fixture(w: usize, lang: &str, scoped: bool, scene: &str) -> Snapshot {
    let mut t = Tabs::default();
    let mut data = std::collections::HashMap::new();
    for (i, name) in ["разработка", "дизайн-интерфейса", "релизы", "объявления"]
        .iter()
        .enumerate()
    {
        let r = Route {
            channel: 1000000000000000001 + i as u64,
            guild: if scoped && i == 3 {
                None
            } else {
                Some(1000000000000000000)
            },
        };
        t.observe(r, true);
        data.insert(
            r,
            Channel {
                group_dm: false,
                guild: r.guild,
                name: Some(if scoped && i == 3 {
                    "Алиса".into()
                } else {
                    name.to_string()
                }),
                guild_name: None,
                icon: Some(
                    if i == 3 {
                        "fixture:avatar"
                    } else {
                        "fixture:server"
                    }
                    .into(),
                ),
                mentions: if i == 1 { 3 } else { 0 },
                unread: i == 1,
            },
        );
    }
    t.book.tabs[0].pinned = true;
    t.book.name_group(None, "Проекты");
    t.book.name_group(None, "Работа");
    t.book.subgroup(0, "Документы");
    t.book.groups[0].icon = 2;
    t.book.groups[0].rgb = Some(0x95b8ff);
    let r: Vec<_> = t.book.tabs.iter().map(|v| v.route).collect();
    t.book.save_copies(&r[..2], Some(0), 0);
    t.book.save_copies(&r[2..], None, 2);
    t.library(Library::Divider(1));
    t.library(Library::Rail(2));
    t.book.desk.name = "Разработка".into();
    t.book.desk.rgb = Some(0x87baff);
    t.book.create_space("Личное", false, r[1]);
    t.book.rotate(0);
    t.book.create_space("Игры", false, r[0]);
    t.book.rotate(0);
    t.book.recent = vec![(0, t.book.tabs[1]), (2, t.book.tabs[2])];
    let mut look = crate::ui::channel_tabs::Group {
        name: "Релизы".into(),
        icon: 2,
        rgb: Some(0xa6c9ff),
        ..Default::default()
    };
    t.book.decorate(r[2], look.clone());
    look.name = "Планирование задач команды разработки и дизайна".into();
    t.book.decorate(r[0], look);
    t.book.desk.icon = 3;
    t.book.others[0].style.pixels = (0..100)
        .map(|p| {
            if (p % 10 == p / 10) || (p % 10 + p / 10 == 9) {
                0xffcc88ff
            } else {
                0
            }
        })
        .collect();
    t.book.others[0].style.rgb = Some(0xffcc88);
    if scoped {
        use crate::ui::channel_tabs::{Entry, Shelf};
        t.book.shelf = Shelf::Combined;
        assert!(t.book.transfer_entries(&[Entry::Group(0)], Some(0), false));
        assert!(
            t.book
                .transfer_entries(&[Entry::Bookmark(2)], Some(1), false)
        );
    }
    if matches!(scene, "coldready" | "colddm") {
        let dm = scene == "colddm";
        let target = Route {
            channel: r[0].channel + 80,
            guild: if dm { None } else { r[0].guild },
        };
        data.insert(
            target,
            Channel {
                guild: target.guild,
                name: Some(if dm { "Алиса" } else { "новости" }.into()),
                mentions: if dm { 0 } else { 5 },
                unread: !dm,
                ..Default::default()
            },
        );
        t.observe(target, false);
    }
    let options = Options {
        viewport: w,
        hub: true,
        fit: true,
        drag_list: true,
        unread: true,
        ..Default::default()
    };
    let mut bar = Bar::default();
    if scene.starts_with("cold") {
        // Session::observe reveals the selected slot, including on narrow windows.
        bar.reveal(&t, t.active(), options);
    }
    let panel = bar.panel(&t, options, &Labels::new(lang.into()), &data, None);
    Snapshot {
        revision: 3,
        account: 1,
        channel: t.shown.unwrap().channel,
        book: t.book,
        panel,
        awaiting_mount: false,
    }
}
#[test]
#[ignore = "run scripts/channel_tabs_visual.py to export synthetic frames"]
fn export_channel_tabs() {
    let out = std::path::PathBuf::from(std::env::var_os("CHANNEL_TABS_VISUAL").unwrap());
    let (tx, _) = mpsc::sync_channel(4);
    let b = Bridge::new(tx, Arc::new(|_| {}));
    for (w, h, lang) in [
        (1024, 640, "ru"),
        (640, 480, "ru"),
        (460, 480, "ru"),
        (820, 560, "en"),
        (820, 560, "pl"),
    ] {
        for kind in [
            "coldstart",
            "coldwait",
            "coldready",
            "colddm",
            "quickopen",
            "nativeclick",
            "nativeshift",
            "nativeoff",
            "typing",
            "appearance",
            "studio",
            "arrange",
            "global",
            "switcher",
            "mixed",
            "locations",
            "remove",
            "localcommands",
            "localmodes",
            "modes",
            "spaces",
            "manage",
            "inside",
            "saved",
            "none",
            "crowded",
            "copy",
            "search",
            "previous",
            "wherechat",
            "reveal",
            "unique",
            "commands",
            "recent",
            "empty",
            "import",
            "personal",
            "channel",
            "workspace",
            "order",
            "rail",
            "gallery",
            "design",
            "branch",
            "preview",
            "tab",
            "folder",
            "list",
            "art",
            "dragcopy",
            "draglocal",
            "dragshared",
            "dragmixed",
            "dragfull",
            "dragline",
            "drag",
            "edge",
            "multi",
            "kind1",
            "kind2",
            "kind3",
            "kind4",
            "kind5",
            "kind6",
        ] {
            SCENE.with_borrow_mut(|v| *v = Some(Scene::default()));
            if std::env::var("CHANNEL_TABS_SCENES").is_ok_and(|s| !s.split(',').any(|k| k == kind))
            {
                continue;
            }
            let mut f = build_fixture(
                w,
                lang,
                matches!(
                    kind,
                    "mixed"
                        | "locations"
                        | "remove"
                        | "modes"
                        | "draglocal"
                        | "dragshared"
                        | "dragmixed"
                        | "dragline"
                ),
                kind,
            );
            if matches!(kind, "localcommands" | "localmodes") {
                f.book.prefs.mode = Some(crate::ui::channel_tabs::Shelf::Local);
            }
            if kind == "coldwait" {
                f.panel.passive = true;
            }
            if matches!(kind, "nativeshift" | "quickopen") {
                f.panel.base.menu_click = crate::ui::channel_tabs::bar::MenuClick::CtrlShift;
            }
            if kind == "nativeoff" {
                f.panel.base.menu_click = crate::ui::channel_tabs::bar::MenuClick::Off;
            }
            if kind == "dragfull" {
                while f.book.copy_to_space(1, 1) {}
            }
            if matches!(kind, "switcher" | "dragcopy" | "dragfull") {
                use crate::ui::channel_tabs::personal::Switcher;
                f.book.prefs.switcher = Some(Switcher::Names);
                let mut tabs = Tabs::start(f.book.clone());
                tabs.shown = Some(tabs.book.tabs[0].route);
                let data = f
                    .panel
                    .names
                    .iter()
                    .map(|(&r, (name, _))| {
                        (
                            r,
                            Channel {
                                guild: r.guild,
                                icon: f.panel.icons.get(&r).cloned(),
                                name: Some(name.clone()),
                                ..Default::default()
                            },
                        )
                    })
                    .collect();
                f.panel = Bar::default().panel(
                    &tabs,
                    f.panel.base,
                    &Labels::new(lang.into()),
                    &data,
                    None,
                );
            }
            if kind == "previous" {
                f.panel.previous_chat = Some((1, 0, f.book.tabs[1].route));
            }
            if matches!(kind, "wherechat" | "reveal") {
                let r = f.book.tabs[1].route;
                f.book.insert(r, 2, false);
                f.book.save_copies(&[r], Some(2), 0);
                assert!(f.book.transfer_entries(
                    &[crate::ui::channel_tabs::Entry::Group(0)],
                    Some(1),
                    false
                ));
            }
            if kind == "unique" {
                f.book.remove_all(f.book.tabs[2].route);
            }
            if kind == "none" {
                f.book.favorites.clear();
                f.book.order.clear();
                f.book.groups.clear();
            }
            if kind == "crowded" {
                for i in 4..=12 {
                    f.book
                        .create_space(&format!("Studio {i}"), true, f.book.tabs[0].route);
                }
                f.book.rotate(0);
            }
            if kind == "import" {
                f.panel.import = Some((3, 14, 24, 5));
            }
            let h = h as f32;
            let tab = Edit(Action::Select(1));
            if kind == "drag" || kind == "multi" {
                drag::choose(&f, tab, false, true);
                drag::choose(&f, Edit(Action::Select(0)), false, true);
                if kind == "drag" {
                    drag::preview(&f, tab, Some((Folder(0), false, true)), (42., 50., h));
                }
            }
            if matches!(kind, "dragcopy" | "dragfull") {
                if let Some((x, _)) = draw::cells(&f.panel)
                    .iter()
                    .scan(3., |x, (b, w)| {
                        let mid = *x + *w * 0.5;
                        *x += *w;
                        Some((mid, b.control))
                    })
                    .find(|(_, c)| *c == Space(1))
                {
                    let full = kind == "dragfull";
                    let source = if full { tab } else { OpenFavorite(3) };
                    let (_, action) =
                        drag::preview(&f, source, Some((Space(1), false, false)), (x, 16., h));
                    assert_eq!(action.is_none(), full, "{kind} at {w}");
                } else {
                    // Narrow title bars use the space list, not a drop target.
                    drag::preview(&f, OpenFavorite(3), None, (36., 16., h));
                }
            }
            if matches!(kind, "draglocal" | "dragshared" | "dragmixed" | "dragline") {
                let (src, dest) = if kind == "dragshared" {
                    (Folder(0), Folder(1))
                } else {
                    (OpenFavorite(3), Folder(0))
                };
                if kind == "dragmixed" {
                    drag::choose(&f, src, false, true);
                    drag::choose(&f, OpenFavorite(0), false, true);
                }
                let mut x = 3.;
                for (b, width) in f.panel.cells(0) {
                    if b.control == dest {
                        x += if kind == "dragline" { 2. } else { width / 2. };
                        break;
                    }
                    x += width;
                }
                drag::preview(
                    &f,
                    src,
                    Some((dest, false, kind != "dragline")),
                    (x, 48., h),
                );
            }
            // SAFETY: all blocks and final placements intercepted by capture.
            unsafe { draw::mount(&BUILDERS, &Words, 128, &f.panel) }.unwrap();
            match kind {
                "wherechat" | "unique" | "reveal" | "previous" | "spaces" | "manage" | "inside"
                | "saved" | "none" | "crowded" | "search" | "localcommands" | "commands"
                | "recent" | "empty" | "import" => super::hub::sample(&b, &f, kind, h),
                "typing" | "appearance" | "studio" | "arrange" | "global" | "personal"
                | "channel" | "copy" => editor::sample(&b, &f, kind, h),
                "workspace" | "switcher" | "coldstart" | "coldwait" | "coldready" | "colddm" => {}
                "quickopen" => popup::sample(
                    &f,
                    Edit(Action::Duplicate),
                    true,
                    w as f32 - 150.,
                    25.,
                    h,
                    Some(u8::MAX),
                ),
                "nativeclick" | "nativeshift" | "nativeoff" => popup::sample_native(&f, h),
                s if s.starts_with("kind")
                    || matches!(
                        s,
                        "order" | "rail" | "gallery" | "design" | "branch" | "art" | "preview"
                    ) =>
                {
                    editor::sample(&b, &f, kind, h)
                }
                "tab" | "multi" => popup::sample(&f, tab, true, 125., 42., h, Some(5)),
                "edge" => popup::sample(&f, tab, true, w as f32 - 20., h - 20., h, Some(28)),
                "mixed" => super::hub::sample(&b, &f, "saved", h),
                "locations" => popup::sample(&f, Folder(0), true, 12., 72., h, Some(186)),
                "remove" => popup::sample(&f, Folder(0), true, 12., 72., h, Some(179)),
                "localmodes" | "modes" => popup::sample(&f, More, true, 12., 72., h, Some(182)),
                "folder" => popup::sample(&f, Folder(0), true, 12., 72., h, Some(82)),
                "list" => popup::sample(&f, Folder(0), false, 6., 68., h, None),
                // SAFETY: same isolated scene as the strip.
                s if s.starts_with("drag") => {
                    unsafe { drag::ghost(&BUILDERS, &Words, 128, &f) }.unwrap()
                }
                _ => unreachable!(),
            }
            let scene = SCENE.with_borrow_mut(Option::take).unwrap();
            let html = format!(
                "<!doctype html><meta charset=utf-8><style>*{{box-sizing:border-box}}body{{margin:0;background:#101115;color:#eee;font:13px/1.25 'Segoe UI','Liberation Sans',sans-serif}}section{{position:absolute;width:100%}}div{{position:relative}}span{{white-space:pre;flex-shrink:0}}</style>{}",
                scene.html
            );
            std::fs::write(
                out.join(format!("{kind}-{lang}-{w}-{}.html", h as usize)),
                html,
            )
            .unwrap();
            drag::clear();
            drag::reset();
        }
    }
}
