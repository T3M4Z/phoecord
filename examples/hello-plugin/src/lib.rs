//! Hello: logs every `MESSAGE_CREATE` (ids and a running count, never the text), and shows the UI a
//! package can have: a settings page, a menu entry that opens a window, a notice card and the
//! command `/phoecord hello` (`docs/plugins/ui.md`).

use phoecord::ui::{self, Tone, Window};
use phoecord::{Event, Manifest, Outcome, Plugin, UiEvent, host};

struct Hello {
    seen: u64,
    name: String,
}

impl Hello {
    /// The settings page: the window whose id is the `[[menu]]` entry's, `page`.
    fn page(&self) -> Window {
        Window::new("page", "Hello")
            .text(format!("Messages seen since it started: {}", self.seen))
            .field("name", "Your name")
            .button_with("save", "Save", Tone::Primary, true)
            .button_with("notice", "Show a notice", Tone::Plain, true)
    }

    fn greeting(&self, who: &str) -> String {
        match who {
            "" => "Hello!".into(),
            who => format!("Hello, {who}!"),
        }
    }

    fn on_ui(&mut self, event: &UiEvent) -> Result<(), String> {
        let at = |key| event.payload.str_at(&[key]).unwrap_or_default();
        match event.name.as_str() {
            // The page was opened in PhoeCord's settings: give it its content.
            "settings_page_action" => host::open_modal(&self.page().tree()),
            // Our entry in a message's menu.
            "menu_action" => {
                let window = Window::new("greet", "Hello")
                    .text(self.greeting(&self.name))
                    .muted(format!("From message {}", at("message_id")))
                    .button("close", "Close");
                host::open_modal(&window.tree())
            }
            "modal_field" if at("field") == "name" => {
                self.name = at("value").to_string();
                Ok(())
            }
            "modal_action" if at("action") == "save" => host::open_modal(&self.page().tree()),
            "modal_action" if at("action") == "notice" => {
                ui::notice("Hello", &self.greeting(&self.name))
            }
            // `/phoecord hello who:...`: the answer only the user sees.
            "slash_command" => {
                let who = event.payload.str_at(&["options", "who"]).unwrap_or(&self.name);
                host::command_reply(&self.greeting(who))
            }
            // Closes the menu's window from the plugin's side.
            "modal_closed" if at("modal") == "page" => host::close_modal("greet"),
            _ => Ok(()),
        }
    }
}

#[phoecord::plugin]
impl Plugin for Hello {
    fn new() -> Self {
        Hello {
            seen: 0,
            name: String::new(),
        }
    }

    fn manifest(&mut self) -> Manifest {
        let mut m = phoecord::manifest(
            "hello_plugin",
            "Hello (SDK example)",
            "Logs the ids of every new message and shows a page, a window and a command",
        );
        m.authors = vec!["buslan07".into()];
        m
    }

    fn on_event(&mut self, event: Event) -> Outcome {
        match event {
            Event::Dispatch(d) if d.name == "MESSAGE_CREATE" => {
                // The payload is the whole gateway frame; the message is under `d`.
                let id = |key| d.payload.id_at(&["d", key]).unwrap_or(0);
                self.seen += 1;
                host::log(&format!(
                    "MESSAGE_CREATE #{}: message {} in channel {}",
                    self.seen,
                    id("id"),
                    id("channel_id")
                ));
            }
            Event::Ui(u) => {
                if let Err(e) = self.on_ui(&u) {
                    host::log(&e);
                }
            }
            _ => {}
        }
        Outcome::pass()
    }
}
