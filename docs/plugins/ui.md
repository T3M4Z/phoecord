# Windows, pages and commands

A package can show UI of its own: a window over Discord, a card in its corner, a page in PhoeCord's section of Discord's settings, and a subcommand of `/phoecord`. All of it is new in the version after 1.6.24. A package that uses it does not load, or gets an error from the call, in an older PhoeCord. Back to the [index](README.md). A working example of every call is [`examples/hello-plugin`](../../examples/hello-plugin).

It works where PhoeCord's loader draws in Discord (Windows x64, Linux x64, macOS on Apple Silicon). Elsewhere `open-modal` answers an error.

## The calls

| Call (WIT / Rust / JavaScript) | Right | What it does |
|:---|:---|:---|
| `open-modal(window)` / `host::open_modal(&tree)` / `host.openModal(obj)` | `ui` | Opens a window, a card or the content of your settings page. A window with the id of an open one replaces it |
| `close-modal(id)` / `host::close_modal(id)` / `host.closeModal(id)` | `ui` | Closes it; no `modal_closed` follows |
| `command-reply(text)` / `host::command_reply(text)` / `host.commandReply(text)` | none | Answers your `/phoecord` command, only while you handle `slash_command` |

The user sees the `ui` right before installing: it is on the list of what the plugin can do.

## A window

The window is a value: a JavaScript object, or in Rust the tree that `phoecord::ui::Window` builds. An unknown key, item type or tone is an error.

```js
host.openModal({
  id: "greet",
  title: "Hello",
  body: [
    { type: "text", text: "Who are you?" },
    { type: "field", id: "name", label: "Your name" },
  ],
  buttons: [{ id: "ok", label: "OK", tone: "primary" }],
});
```

```rust
use phoecord::{host, ui::Window};

let window = Window::new("greet", "Hello")
    .text("Who are you?")
    .field("name", "Your name")
    .button("ok", "OK");
host::open_modal(&window.tree())?;
```

| Key | Meaning |
|:---|:---|
| `id`, `title` | required |
| `card` | `true`: a card in the corner, which does not cover Discord |
| `keep_typed` | `true`: replacing this window keeps what was typed |
| `body` | the items, top to bottom |
| `buttons` | `{ id, label, tone?, keep_open? }`; `tone` is `plain`, `primary`, `danger` or `corner`. A button closes the window unless `keep_open` is `true` |

### Items

| `type` | Keys |
|:---|:---|
| `text`, `muted`, `alert` | `text` |
| `field` | `id`, `label`. It always starts empty |
| `image` | `url`, `width`, `height` (1 to 2048) |
| `entry` | a clickable line of a list: `action`, `label`, `selected?`, `color?` (`0xRRGGBB`), `icon?` (a picture's URL) |
| `row` | a line with a second line under it: `action`, `title`, `detail?`, `tag?` |
| `flag` | a named switch state: `label`, `state?` (`true`, `false` or left out), `info?`, `note?` |
| `choice` | a dropdown: `action`, `label`, `options` (strings), `open?`, `picked?` (from 0). A click on the bar sends `action`, on option `i` sends `action:i`: open the window again with the new `open` and `picked` |

A picture (`image`, `entry.icon`) must be `https` on `cdn.discordapp.com`, `media.discordapp.net` or a host of your `fetch` list. Discord loads it, so any other host would learn the user's address.

### What comes back

List `ui:modal_field`, `ui:modal_action` and `ui:modal_closed` (or `ui:*`) in `events`. The payloads are in [Events](events.md#modal_field-modal_action-modal_closed): the typed fields first, then the action.

## Rules

- A window that is not a card opens only while you handle something the user did: a menu entry, a button, a chat bar or title bar button, the settings page, your command, a modal's button. From any other event (a message, a timer) open a card; this also redraws your settings page from such an event.
- Every window, card and settings page starts with the line `PhoeCord · <your plugin's name>`, so it can't pass for Discord's or PhoeCord's own.
- At most 30 opens in 10 seconds, 3 windows open at once for one plugin and 8 in all. A window holds at most 32 items besides list lines, 256 list lines, and texts of up to 4000 characters.
- Text is shown as text: no HTML, no Markdown, no links to click.

## A notice

A short message that does not cover Discord is a card with an OK button. In Rust `phoecord::ui::notice("Title", "Text")` does it; in JavaScript:

```js
host.openModal({ id: "notice", title: "Title", card: true,
  body: [{ type: "text", text: "Text" }], buttons: [{ id: "ok", label: "OK" }] });
```

To take it away by itself, `schedule` a timer and `close-modal` it. For a desktop notification there is `notify` (the `notify` right).

## A settings page

Declare a `[[menu]]` of kind `settings_page` and list `ui:settings_page_action`:

```toml
rights = ["ui"]
events = ["ui:*"]

[[menu]]
id = "page"
label = "My plugin"
kind = "settings_page"
```

While the plugin is on, PhoeCord's section of Discord's settings lists a page with that label. Opening it sends `settings_page_action` with `{"entry": "page"}`; the window you then open **with the entry's id** is the page. Open it again to redraw it (with `keep_typed`, what was typed stays). A button of the page that should leave it there needs `keep_open`. Windows with other ids open over it as usual.

One page a plugin, and six plugins' pages at most. The switches of `[[setting]]` are in the plugin's window as before; the page is for what they can't do.

In `.js`: `@menu page = { label = "My plugin", kind = "settings_page" }`.

## A `/phoecord` command

```toml
events = ["ui:slash_command"]

[[command]]
name = "hello"                 # 1 to 32 of a-z, 0-9, _ and -
description = "Say hello"      # or a key of your i18n/<lang>.ftl
options = [{ name = "who", description = "Who to greet", required = false }]
```

The user finds `/phoecord hello` in Discord's command list. Running it sends your package alone the UI event `slash_command`:

```json
{"command": "hello", "options": {"who": "there"}, "channel_id": "…", "guild_id": "…"}
```

Option values are strings; an option the user left out is absent; `guild_id` is absent in DMs. `command-reply` shows its text to the user only, with your plugin's name under it. Nothing reaches Discord. Without a reply nothing is shown. An answer is at most 4000 characters.

- The commands appear while the `commands` plugin of PhoeCord is on, and Discord reads the list when it loads it: after installing, a restart of Discord may be needed.
- A name a built-in subcommand has (`toggle`, `export` and others) is not yours: the package's command is left out. Of two packages with one name, the first by id gets it.
- At most 25 options, required ones first.

In `.js`: `@command hello = { description = "Say hello" }`.
