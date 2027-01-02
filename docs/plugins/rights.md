# Rights and limits

Checked against code: `dd16f80cd`, 2026-12-26 (the WIT, the nine rights, the host functions and the UI event names were compared with `wit/phoecord.wit`, `Right::ALL` and `UiEvent`; before: `24e0362`, 26.11.2026).

A WASM plugin runs in a sandbox: no WASI, no files, no sockets, no clock of its own. Its only door to the outside is the `host` interface of [`wit/phoecord.wit`](../../wit/phoecord.wit), and most of that door is locked until `plugin.toml` lists the **right** for it. This page lists every right, the `Host` methods behind it, the limits that apply, and what the user sees. Back to the [index](README.md).

Sources: the table at the top of [`package.rs`](../../crates/phoecord-plugin-runtime/src/package.rs), `Right` and `WasmLimits` in [`wasm.rs`](../../crates/phoecord-plugin-runtime/src/wasm.rs), `ProxyHost` in [`crates/phoecord-transport/src/host.rs`](../../crates/phoecord-transport/src/host.rs), `Net` in [`crates/phoecord-proxy/src/hostnet.rs`](../../crates/phoecord-proxy/src/hostnet.rs), its limits in [`net_rules.rs`](../../crates/phoecord-transport/src/net_rules.rs).

## How rights work

```toml
rights = ["kv", "notify"]
fetch = ["api.example.com"]     # hosts for the `fetch` right; see below
```

- Rights are plain names in `rights`. **None are granted by default.** A name PhoeCord does not know makes the package fail to load (`unknown right "x" (known: kv, notify, …)`).
- A call without its right **returns an error to the plugin** (WIT `result<_, string>`; in TypeScript the call throws) and writes one log line per right: ``this plugin has no `kv` right (add it to `rights` in plugin.toml, or to `@rights` in a .js file)``. The plugin keeps running.
- The error text of any failing `Host` call is for logs and people, **not a contract**: do not match on it. A plugin cannot tell a refusal from a failure except by reading the text.
- Which events you receive is a separate list, `events` ([Events](events.md)). Rights are about what you may *do*; events are about what you may *see*.

## The rights

There are ten, in this order in `Right::ALL`:

| Right | Host methods (WIT / Rust) | What it grants |
|:---|:---|:---|
| `kv` | `kv-get`, `kv-set` | A small key/value store of your own that survives restarts |
| `notify` | `notify` | Desktop notifications |
| `emit_send` | `emit-send` | Queue a **client → server** gateway frame: act on the user's gateway session (presence, voice state …) |
| `guilds` | `guild-emojis`, `channel-guild` | Read which custom emoji a server has and which server a channel belongs to |
| `fetch` | `fetch`, `fetch-with` | HTTPS to the outside hosts you list in `fetch = [...]` |
| `rest` | `rest`, `rest-files` | Call Discord's API **as the user** |
| `emit_dispatch` | `emit-dispatch` | Queue a **server → client** frame that only this client sees (a local answer to a slash command) |
| `plugins` | `plugin-enabled`, `set-plugin-enabled` | See and switch the user's other plugins |
| `data` | `append-data` | Append lines to a file in your own folder |
| `overlay` | `pointer`, `sprite-image`, `sprite-show`, `sprite-hide` | Read where the mouse is over Discord's window and draw small pictures there |
| `ui` | `open-modal`, `close-modal` | Show windows, cards and a settings page of your own ([Windows, pages and commands](ui.md)) |

Always allowed, no right needed: `setting`, `self-id`, `log`, `t`, `schedule`, `cancel-schedule`, `request-query`, `now-ms`, `command-reply` (only while handling your own [command](ui.md#a-phoecord-command)).

`now-ms` (milliseconds since 1970, UTC) is newer than the v1 freeze: a plugin that calls it does not load in a PhoeCord from before it (the changelog names the version). It is the only host call that also answers while the plugin starts.

**Call the host from `on-event` (or `wants`), not while the plugin starts.** `manifest()` and the SDK's `new()` run before there is anyone to answer: `setting` and `self-id` give nothing there, `t` gives the key, a call that can fail fails, and the log says so once. Read a setting when you handle an event; it is cheap, and the user may change it at any time.

`self-id` is the account the event belongs to when the client has several signed in; `kv`, settings and your plugin's own fields are shared by all of them, so keep what belongs to one account under its id.

In Rust these are `phoecord::host::<name>` with `-` as `_` (`host::kv_get`, `host::emit_send`, `host::set_plugin_enabled` …); in TypeScript they are imports from `phoecord:plugin/host@1.0.0` in camelCase (`kvGet`, `emitSend` …).

### `overlay`

For pets and other small things that move over Discord (the built-in oneko is one). Windows only: elsewhere `pointer` gives `none` and `sprite-show` fails. These calls are newer than the v1 freeze: a plugin that uses them does not load in a PhoeCord from before them.

- `pointer() -> result<option<tuple<x, y, width, height>>, string>`: the mouse over Discord's window and the window's size, in logical pixels from the top left. `none` while the mouse is elsewhere or the window is hidden. There is no event for it: ask on a [timer](events.md#phoecord_timer) (50 ms is the shortest).
- `sprite-image(name, data: list<u8>)`: keep a PNG or GIF (at most 256 KiB, 1024 by 1024, the first frame of a GIF) under `name` (`a-z`, `0-9`, `_`, `-`); 8 per plugin. A sprite sheet is one picture.
- `sprite-show(id, image, at: tuple<x, y>, cut: tuple<x, y, width, height>, scale)`: show the sprite `id`, or move it. `cut` is the piece of the picture (at most 256 by 256; a width or height of 0 takes the rest), `scale` is 0.25 to 4. 8 sprites per plugin. It takes no clicks.
- `sprite-hide(id)`.
- **A sprite that is not shown again within 10 seconds goes away**, so a plugin that was switched off or stopped leaves nothing behind.
- With several Discord windows open the sprites are on the one that asked last.

[`examples/pointer-pet-js`](../../examples/pointer-pet-js/plugin.js) is a whole pet in one file. In JavaScript: `host.pointer()` gives `{ x, y, width, height }` or `undefined`; `host.spriteImage(name, bytes)`, `host.spriteShow(id, image, { x, y, cut: [x, y, width, height], scale })`, `host.spriteHide(id)`.

### `kv`

- `kv-get(key) -> result<option<tree>, string>`, `kv-set(key, value: tree) -> result<_, string>`.
- Stored per plugin in `plugins/<id>/kv.json` in the data folder, cached in memory, written atomically. Plugins do not share a store. Updating a package keeps it; removing the package deletes it.
- Small JSON-like values; not a database. If saving fails, the host logs it and the call still returns `ok`.
- The user shown: "Remember its own settings and data".

### `notify`

- `notify(title, body)`: a desktop notification.
- **At most 5 per 60 s per plugin**; further ones are dropped silently (the call still returns `ok`). `PHOECORD_NO_NOTIFY` in the environment turns notifications off.
- The user shown: "Show notifications".

### `emit_send`

- `emit-send(op: s64, payload: tree)`: queue a client → server gateway payload (a re-sent presence, a voice state). From a gateway frame it is sent right after that frame; from a REST event or a [timer](events.md#phoecord_timer) it goes to the newest live gateway connection at once.
- Every queued send passes the Send chain once, so other plugins can change or drop it; sends queued while that chain runs are not chained again.
- It acts as the user on Discord: the catalog review looks hard at this right. The user shown: "Send live events as you, such as changing your status".

### `emit_dispatch`

- `emit-dispatch(payload: tree)`: queue a whole server → client frame (`{"op":0,"t":"MESSAGE_CREATE","d":{…}}`) that only this client sees. From a REST event it goes to the open gateway connections at once.
- Nothing reaches Discord. The user shown: "Show made-up events in your Discord, on this computer only".

### `guilds`

- `guild-emojis(guild-id: u64) -> result<list<u64>, string>`: the custom emoji ids of a server the user is in (empty when unknown).
- `channel-guild(channel-id: u64) -> result<option<u64>, string>`: the server a channel belongs to (`none` for DMs and unknown channels).
- Both answer from what the client has already shown PhoeCord (READY, `GUILD_CREATE` …). The user shown: "Read server emoji and which server a channel is in".

### `fetch`

- `fetch(method, url, body: option<tree>) -> result<host-response, string>` and `fetch-with(method, url, headers: list<tuple<string,string>>, body)` with extra request headers.
- Needs the right **and** the host in `fetch = [...]` of `plugin.toml`. Rules:

| Rule | Detail |
|:---|:---|
| Allowed hosts | Exact bare host names, lower case, no scheme, port or path: `"api.example.com"`. A pattern `"*.example.com"` matches **exactly one more label** (`123.example.com`; not `example.com`, not `a.b.example.com`). At least two labels |
| Hosts the user adds | `[plugins.<id>] fetch_hosts = ["lb.example.org"]` in `config.toml` adds exact host names for that one plugin (a self-hosted service the plugin supports). Only the user writes `config.toml`; a plugin cannot add hosts to its own list. Patterns, schemes, ports and paths there are skipped |
| URL | `https://` only, port 443 only, no `user:pass@`, no spaces or control characters |
| Redirects | **Not followed.** A 3xx comes back as the answer; the `location` header is available |
| Credentials | No Discord credentials, no cookies. Refused request headers: `Host`, `Authorization`, `Cookie`, `Proxy-*`, `Connection`, `Content-Length`, `Transfer-Encoding`, `TE`, `Upgrade`, `Keep-Alive`, `Trailer`, and anything with CR or LF |
| Size | Request body at most 1 MB; the answer is capped at 16 MB. It is copied into your 32 MB of memory, an answer that is not JSON twice (`text` and `bytes`): one that does not fit disables the plugin, so ask for small files |
| Time | 15 s for the whole call, connect to last byte |
| Through the user's proxy | When the user set an upstream proxy for PhoeCord (VPN, zapret …), plugin calls take it too |

- The answer, `host-response`, has `status`, `body` (the JSON, if there was one), `text` (when it was not JSON, UTF-8, lossy), `headers` (lower-case names; only `content-type`, `retry-after`, `x-ratelimit-*`, `link`, `location`, never cookies) and `bytes` (the raw body when it was not JSON, e.g. an image).
- The host sets **no rate limit** on `fetch` of its own. Be considerate: a call that waits for a slow server holds your event (the wait does not count toward your time limit, but the user's client waits for your verdict).
- The user shown: "Connect to the sites listed below", and the host list.

### `rest`

- `rest(method, route, body: option<tree>)` and `rest-files(method, route, payload, files: list<file-part { filename, content-type, data }>)`.
- Calls Discord's API **as the user's own client session.** The proxy keeps the client's `Authorization` and client headers in memory only (never on disk, in logs or in a plugin's hands), drops them after 30 minutes without client traffic or on a 401, and sends only to the client's own API host.
- **The route is a plain path** such as `/channels/123/messages?limit=5`, optionally with `/api/v9` in front. Absolute URLs, other hosts, `..`, `//`, backslashes, `#` and whitespace are refused.
- **The client must be signed in** first: until Discord has made an authenticated API request through PhoeCord, calls return an error ("client not signed in yet"). Retry after the first event you see.
- **Limits:** 5 calls per 5 s per plugin (a short burst is fine, 1 a second on average), 5 per second over all plugins, and Discord's own rate-limit buckets (`X-RateLimit-*`, `Retry-After`) are remembered per route. A refusal says `retry in X s`; treat it like a 429.
- Size and time: request body at most 1 MB, answer at most 16 MB, 15 s per call. `rest-files` sends `multipart/form-data` the way the client uploads attachments (`payload_json` + `files[n]`): **at most 10 files and 25 MB** in total.
- **This right acts as the user.** A plugin that sends, edits or deletes messages in bulk can get an account rate-limited or flagged: say so in the description. The user shown: "Use the Discord API as you: send, edit and delete on your behalf".

### `plugins`

- `plugin-enabled(id) -> result<option<bool>, string>`: whether a plugin is switched on in the config. An id no plugin has answers `false` today, though the WIT speaks of `none`: treat both as off.
- `set-plugin-enabled(id, on) -> result<_, string>`: switch another plugin on or off in `config.toml`; PhoeCord applies it within seconds.
- The user shown: "See and switch your other plugins".

### `data`

- `append-data(file, line) -> result<_, string>`: append one line (plus a newline) to `plugins/<id>/<file>`. `file` is a bare file name: no `/`, `\` or `:`, no dot or space at the end, and not one of the package's own files (`plugin.toml`, `plugin.wasm`, `kv.json`, `.catalog.json`, `i18n`); anything else is an error. It is the only way a plugin writes a file; there is no read-back, and the host enforces no size cap, so rotate or limit what you write.
- The user shown: "Save files in its own folder".

### `ui`

- `open-modal(window: tree) -> result<_, string>`, `close-modal(id) -> result<_, string>`: what a window may hold, when it may open and the limits are in [Windows, pages and commands](ui.md). Newer than the v1 freeze, as `now-ms` is: a plugin that calls them does not load in an older PhoeCord.
- The user shown: "Show windows, cards and a settings page in Discord".

## `hide`: parts of Discord

A plugin can take parts of Discord's window away while it is on. It is a list of its own, beside `rights` as `fetch` is, and the list is the whole permission: there is no name for it in `rights`, and no call from your code.

```toml
hide = ["gift", "apps"]
```

In a `.js` plugin: `@hide gift, apps`.

| Name | What goes |
|:---|:---|
| `gift` | the Nitro gift button at the message box |
| `gif` | the GIF button there |
| `stickers` | the sticker button there |
| `emoji` | the emoji button there |
| `apps` | the apps button there |

- **While the plugin is on.** Switched on or off, installed or removed, it counts within a couple of seconds, without a restart. A part is back when no running plugin hides it and no setting of PhoeCord's own does (HideComposerButtons, CollapsibleUI).
- **A name you write, never an element or a function**, so a new Discord build does not break the plugin.
- **A name this PhoeCord does not know** (one from a newer version) is left out: the install dialog and the log say so, and the rest of the plugin runs. A name that is not `snake_case` is a mistake and the package does not load.
- **Where it works:** Windows x64, Linux x64 and macOS on Apple Silicon, wherever PhoeCord's element rules run. Elsewhere, and on a Discord build where they are off, the plugin runs and `loader.log` says once that nothing is hidden. Plugin packages do not run on Android.
- **What the user sees:** one line per part before the install ("Hide the gift button at the message box"), and an update that hides more asks again.
- A PhoeCord from before `hide` (1.6.11 and earlier) refuses a `plugin.toml` with it (`unknown field`), and a `.js` file with `@hide` (`unknown tag`).

An example: [`examples/hide-buttons-js`](../../examples/hide-buttons-js/plugin.js).

## Limits on the guest

Defaults of `WasmLimits` in `wasm.rs`; they apply to every WASM plugin.

| Limit | Value | What happens |
|:---|:---|:---|
| Soft time limit per event | 50 ms of **guest** time (wall time minus time spent waiting in host calls) | The event still completes and its verdict counts, but it is logged with the measured time and counts as a **strike** |
| Strikes | 3 within 60 s | The plugin is **disabled** |
| Hard ceiling per call | 1 s of guest time (enforced by epoch interruption, about a millisecond accurate) | The guest is stopped and the plugin is **disabled at once** |
| Memory | 32 MB of linear memory per plugin, the event's payload included (a `READY` can be several megabytes: list only the dispatches you need). A [`.js` plugin](javascript.md#limits) is not given an event that would not fit | A failed growth traps, which disables the plugin |
| Trap, panic, bad answer | – | The plugin is disabled and the event counts as `Pass` |
| WASI | the hash seed only | Any other WASI call traps: no files, sockets, clocks, randomness or stdio. The Rust standard library links, but what needs the OS disables the plugin: `println!`, `Instant` and `SystemTime` (use `now-ms`), `std::fs`. `HashMap` and `HashSet` work: their seed (`wasi:random/insecure-seed`) is **the same fixed number for every plugin and every run**. Never make a token, a key or anything else secret or random from it |

A disabled plugin is shown as stopped, with the reason, on PhoeCord's plugin cards in Discord and in the `plugins` command of `phoecord dev console` (there with the error itself). It stays off until PhoeCord restarts or a new version of its package is loaded (any changed file of the package gives it a fresh start). Measured overhead of the WASM path: about 26 µs per event per plugin on a `MESSAGE_CREATE` payload (Windows, release, `cargo bench -p phoecord-plugin-runtime`); a Rust plugin that does little stays far below the 50 ms limit. A JavaScript plugin is slower per call and about 17 s slower to load ([Quick start](quick-start.md)).

Other limits worth knowing: `schedule` (50 ms minimum, 24 h maximum, 64 pending timers per plugin, [details](events.md#phoecord_timer)); payload trees are checked for bounds, depth (at most 256) and single use of every node when you return them, and a malformed tree counts as a bad answer.

## What the user sees

At install time (`phoecord install`, and the installer window's Plugins tab) the user gets a dialog or prompt built from your `plugin.toml`:

```
My plugin 0.1.0 by <author> asks for:
  It will see:
    - Live events from Discord: MESSAGE_CREATE
  It can:
    - Remember its own settings and data (kv)
  It can connect to:
    - api.example.com
Install My plugin? [y/N]
```

- **"It will see"** lists your `events` entries: "Requests your Discord sends", "Answers from Discord", "Live events from Discord", "Live events your Discord sends", each with your glob (or "all of them"). A `ui:` entry is shown as `ui: <name>`.
- **"It can"** lists your `rights`, each with the sentence quoted above and the right's name; "Nothing beyond reading the events above" for none.
- **"It can connect to"** lists `fetch`.
- A package that is not from the catalog gets a warning that nobody reviewed it and its hash is not checked. With no terminal, `phoecord install` refuses unless `--yes` is given.
- For a catalog install, `plugin.toml` may not ask for a right the catalog entry does not list, and the entry's `sha256` must match the download.

The user can turn any plugin off at any time, and `phoecord remove <id>` deletes the package and its data.

Ask for the least: every right is on that dialog, `rest` and `emit_send` (which act as the user) get the closest review, and a plugin that lists rights it never calls is a reason for the review to ask for changes ([`catalog/README.md`](../../catalog/README.md)).
