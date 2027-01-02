//! Windows, cards and settings pages: a builder for the value tree `host::open_modal` takes
//! (`docs/plugins/ui.md`). The tree can also be written by hand; an unknown key is an error.
//!
//! ```ignore
//! use phoecord::{host, ui::Window};
//! let window = Window::new("greet", "Hello")
//!     .text("Who are you?")
//!     .field("name", "Your name")
//!     .button("ok", "OK");
//! host::open_modal(&window.tree())?;
//! ```
//!
//! Needs the `ui` right. What the user does comes back as `Event::Ui` named `modal_field`
//! (`{"modal", "field", "value"}`), `modal_action` (`{"modal", "action"}`) and `modal_closed`.

use crate::bindings::phoecord::plugin::types::{Node, Tree};

/// A window over Discord, or with [`Window::card`] a card in its corner.
#[derive(Clone, Debug)]
pub struct Window {
    id: String,
    title: String,
    card: bool,
    keep_typed: bool,
    body: Vec<Value>,
    buttons: Vec<Value>,
}

/// A value of the tree, before it is laid out as an arena.
#[derive(Clone, Debug)]
enum Value {
    Bool(bool),
    Int(i64),
    Str(String),
    List(Vec<Value>),
    Map(Vec<(&'static str, Value)>),
}

fn text(s: impl Into<String>) -> Value {
    Value::Str(s.into())
}

/// A button's look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Primary,
    Danger,
}

impl Window {
    /// `id` names the window in events. To make it the content of the package's settings page, use
    /// the id of the `[[menu]]` entry of kind `settings_page`.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Window {
        Window {
            id: id.into(),
            title: title.into(),
            card: false,
            keep_typed: false,
            body: Vec::new(),
            buttons: Vec::new(),
        }
    }

    /// A card in the corner: Discord stays usable under it. The only kind of window that opens
    /// from an event the user did not cause.
    pub fn card(mut self) -> Window {
        self.card = true;
        self
    }

    /// Keep what was typed when a window of the same id replaces this one.
    pub fn keep_typed(mut self) -> Window {
        self.keep_typed = true;
        self
    }

    fn item(mut self, kind: &str, mut rest: Vec<(&'static str, Value)>) -> Window {
        rest.insert(0, ("type", text(kind)));
        self.body.push(Value::Map(rest));
        self
    }

    pub fn text(self, s: impl Into<String>) -> Window {
        self.item("text", vec![("text", text(s))])
    }

    /// Secondary text.
    pub fn muted(self, s: impl Into<String>) -> Window {
        self.item("muted", vec![("text", text(s))])
    }

    /// Text that warns.
    pub fn alert(self, s: impl Into<String>) -> Window {
        self.item("alert", vec![("text", text(s))])
    }

    /// A text field. It starts empty; what is typed comes as `modal_field` before the action.
    pub fn field(self, id: impl Into<String>, label: impl Into<String>) -> Window {
        self.item("field", vec![("id", text(id)), ("label", text(label))])
    }

    /// A picture: `https` on Discord's CDN or a host of the package's `fetch` list.
    pub fn image(self, url: impl Into<String>, width: u32, height: u32) -> Window {
        self.item(
            "image",
            vec![
                ("url", text(url)),
                ("width", Value::Int(width.into())),
                ("height", Value::Int(height.into())),
            ],
        )
    }

    /// A clickable line of a list: a click sends `modal_action` with `action`.
    pub fn entry(
        self,
        action: impl Into<String>,
        label: impl Into<String>,
        selected: bool,
    ) -> Window {
        self.item(
            "entry",
            vec![
                ("action", text(action)),
                ("label", text(label)),
                ("selected", Value::Bool(selected)),
            ],
        )
    }

    /// A dropdown. A click on its bar sends `action`, on option `i` `action:i`; open the window
    /// again with the new `open` and `picked`.
    pub fn choice<S: Into<String>>(
        self,
        action: impl Into<String>,
        label: impl Into<String>,
        options: impl IntoIterator<Item = S>,
        open: bool,
        picked: Option<u32>,
    ) -> Window {
        let mut rest = vec![
            ("action", text(action)),
            ("label", text(label)),
            (
                "options",
                Value::List(options.into_iter().map(text).collect()),
            ),
            ("open", Value::Bool(open)),
        ];
        if let Some(i) = picked {
            rest.push(("picked", Value::Int(i.into())));
        }
        self.item("choice", rest)
    }

    /// A button that closes the window; its click sends `modal_action` with `id`.
    pub fn button(self, id: impl Into<String>, label: impl Into<String>) -> Window {
        self.button_with(id, label, Tone::Plain, false)
    }

    /// A button with a look, which may leave the window open.
    pub fn button_with(
        mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        tone: Tone,
        keep_open: bool,
    ) -> Window {
        let tone = match tone {
            Tone::Plain => "plain",
            Tone::Primary => "primary",
            Tone::Danger => "danger",
        };
        self.buttons.push(Value::Map(vec![
            ("id", text(id)),
            ("label", text(label)),
            ("tone", text(tone)),
            ("keep_open", Value::Bool(keep_open)),
        ]));
        self
    }

    /// What `host::open_modal` takes.
    pub fn tree(&self) -> Tree {
        let top = Value::Map(vec![
            ("id", text(&*self.id)),
            ("title", text(&*self.title)),
            ("card", Value::Bool(self.card)),
            ("keep_typed", Value::Bool(self.keep_typed)),
            ("body", Value::List(self.body.clone())),
            ("buttons", Value::List(self.buttons.clone())),
        ]);
        let mut nodes = Vec::new();
        push(&mut nodes, &top);
        Tree { nodes }
    }
}

/// A notice card with an OK button (`modal` id `notice`): a short message that does not cover
/// Discord. Needs the `ui` right.
pub fn notice(title: &str, body: &str) -> Result<(), String> {
    let card = Window::new("notice", title)
        .card()
        .text(body)
        .button("ok", "OK");
    crate::host::open_modal(&card.tree())
}

/// Lays `v` out in `nodes`, children after their parent; its index.
fn push(nodes: &mut Vec<Node>, v: &Value) -> u32 {
    let at = nodes.len() as u32;
    nodes.push(Node::Null);
    let node = match v {
        Value::Bool(b) => Node::Bool(*b),
        Value::Int(n) => Node::Int(*n),
        Value::Str(s) => Node::String(s.clone()),
        Value::List(items) => Node::List(items.iter().map(|i| push(nodes, i)).collect()),
        Value::Map(pairs) => Node::Map(
            pairs
                .iter()
                .map(|(k, v)| {
                    let key = push(nodes, &Value::Str((*k).into()));
                    (key, push(nodes, v))
                })
                .collect(),
        ),
    };
    nodes[at as usize] = node;
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_an_arena_with_children_after_parents() {
        let tree = Window::new("w", "T")
            .text("a")
            .choice("c", "C", ["x"], false, Some(0))
            .button("ok", "OK")
            .tree();
        assert_eq!(tree.str_at(&["id"]), Some("w"));
        for (i, node) in tree.nodes.iter().enumerate() {
            let children: Vec<u32> = match node {
                Node::List(ids) => ids.clone(),
                Node::Map(pairs) => pairs.iter().flat_map(|(k, v)| [*k, *v]).collect(),
                _ => Vec::new(),
            };
            assert!(children.iter().all(|c| *c as usize > i));
        }
    }
}
