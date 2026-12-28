# Plugin catalog

**The catalog lives in [phoecord/phoecord-plugins](https://github.com/phoecord/phoecord-plugins).** PhoeCord reads its `plugins.json` from the `main` branch at run time, so a merged entry is live at once. To add your plugin, follow [the guide](https://phoecord.dev/guides/share-a-plugin).

`plugins.json` in this folder stays empty. PhoeCord 1.6.7 and older read it, and they cannot read the newer fields of the common catalog. Do not add entries here.

```
phoecord catalog              # what is listed, what is installed
phoecord install <id>         # shows what the plugin asks for, asks, installs
phoecord update [id]          # newer versions of what you installed from a list
phoecord remove <id>
phoecord source add <link>    # a list of your own, see below
```

The same list is inside Discord (Settings, PhoeCord, Catalog) and on the Catalog page of the installer window. `PHOECORD_CATALOG_URL` points a copy of PhoeCord at a mirror.

## What a list guarantees

- Every download is checked against the `sha256` of its entry **before it is unpacked**. A different file is refused and nothing is installed.
- The unpacked package must have the entry's `id` and `version`, and its `plugin.toml` (or the header of its `plugin.js`) may not ask for a right the entry does not list. The user still sees the rights dialog (window) or the rights list and question (CLI).
- Updates come only from the list a package was installed from.
- An update that asks for a new right, event or host is never installed without a question of its own. The same holds for an update of a checked version to an unchecked one.

A list does **not** make a plugin safe by itself. In the common catalog the source of every plugin is in the repository itself: somebody of the PhoeCord team read it (`"checked": true`), and GitHub Actions built the file from it. Everything from a source of your own is shown as not checked.

## A source of your own

Anyone can publish a list in the same format, for themselves or their friends: [how to host one](../docs/plugins/publishing.md#a-source-of-your-own). [`plugins.schema.json`](plugins.schema.json) describes the format for editors. The `catalog_plugins_json_is_valid` test in `crates/phoecord-catalog` checks the file in this folder.
