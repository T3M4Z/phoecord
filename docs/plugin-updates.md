Checked against code: the commit that adds this file, 2026-12-30.

# Plugin updates without a PhoeCord release

Built-in plugins are compiled into PhoeCord. This page says what can still change without a release, and how PhoeCord checks it before using it.

## What can change

| What | How it arrives | When it takes effect |
|:---|:---|:---|
| A catalog package (official list) | The list, signed; the package by its SHA-256 | At once: a running package is reloaded |
| Data lists of built-in plugins: `experiment_names`, `anti_rickroll_hosts`, `anti_rickroll_videos`, `clear_urls` | The data bundle | Next start |
| Texts: PhoeCord's own strings and built-in plugins' strings | The data bundle | Next start |
| Signature tables (`signatures/phoenix.toml` format) | The data bundle | Next start of the client, Windows |
| The logic of a built-in plugin | A hotfix package in the data bundle | Next start |
| Anything else: hooks, structural locators, the settings pages, a new built-in setting | A PhoeCord release | With the release |

## The rules

- Nothing that is not signed with a PhoeCord release key (the two minisign keys of the app's own updates) is run or used on its own. The trusted comment names what was signed: `phoecord-data <serial>` or `phoecord-catalog`.
- The bundle's signature and every file's SHA-256 are checked again at every start, not only after the download. What fails a check is left out and the copy compiled into PhoeCord stays.
- A bundle with a lower serial than the stored one is not taken.
- Signature tables and hotfixes must say the last PhoeCord version they are for (`max_app`). After an app update past it they are not used.
- `[catalog] auto_update = false` (the switch **Update plugins automatically** on the Plugins page) stops all downloads and leaves a downloaded bundle unused. Installed packages stay.
- Safe mode uses no bundle.

## Catalog packages

PhoeCord looks 30 seconds after the start and then every 4 hours, and only when a package from the official catalog is installed. It replaces one without a question when all of this holds:

1. `plugins.json.minisig` beside the list is a release key's signature of it with the comment `phoecord-catalog`;
2. the download's SHA-256 is the listed one;
3. the new version asks for no new event, right, host or part to hide, and does not lose the "read by the team" mark.

Otherwise the update waits on the Plugins page for a click, as before. Packages from the user's own sources are never updated on their own, because no release key covers them. A notice says what was updated.

## The data bundle

`plugin-data/data.json` and `data.json.minisig` on `main` of this repository, with the files beside them (`PHOECORD_DATA_URL` points somewhere else for a test; the signature is still required).

```json
{
  "schema": 1,
  "serial": 1,
  "files": [
    { "kind": "list", "name": "experiment_names", "path": "experiment_names.txt", "sha256": "..." },
    { "kind": "strings", "name": "clear_urls", "lang": "ru", "path": "clear_urls.ru.ftl", "sha256": "..." },
    { "kind": "strings", "name": "app", "lang": "en", "path": "app.en.ftl", "sha256": "..." },
    { "kind": "signatures", "path": "signatures.toml", "sha256": "...", "max_app": "1.6.25" }
  ],
  "hotfixes": [
    { "id": "clear_urls", "version": "1.6.26", "path": "clear_urls.zip", "sha256": "...", "max_app": "1.6.25" }
  ]
}
```

`min_app` and `max_app` are both ends included. A list has one entry per line; `#` starts a comment and a leading `-` takes away an entry that is compiled in (`anti_rickroll_*`, `clear_urls`; `experiment_names` only adds). `clear_urls` entries are `name` or `site:name`, as in the plugin's own extra rules.

The signature table is written as `00-data-<version>.toml` into the loader's signature folder, so the user's own files there win over it.

## Hotfix packages

A hotfix is an ordinary plugin package (WASM or JavaScript, `docs/plugins/README.md`) with the **id of a built-in plugin** and a version higher than the built-in's. It takes the built-in's place in the chain, with the same config section and the same stored keys. If it does not load, the built-in runs. It has what a package has and no more: events, `Host` calls, menu entries and settings. It cannot replace a plugin whose work is in the loader's hooks, or add UI hooks, and it has to declare the same settings and strings the built-in has. On Android, and in the loader's read-only observer of a proxy launch, the built-in always runs.

How to publish: [RUNBOOK](RUNBOOK.md) §3m.
