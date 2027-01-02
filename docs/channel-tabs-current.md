# ChannelTabs on current PhoeCord

This integration includes upstream PhoeCord v1.6.28. The existing `channel_tabs` plugin enables Phoenix's own channel tabs and draws a bookmark bar. Phoenix handles tab clicks, scroll positions and drafts. [Base commit](https://github.com/trincaxt/phoecord/commit/38fe0931f63bb1234258343a84d57676e59c8da6)

Windows test builds use the upstream installer workflow. CI checks the pinned upstream commit and `[workspace.package].version` from the checkout before compilation and again before packaging. It requires the Git history and can run with the upstream release service offline. When moving the integration to another release, update both the commit and version in [the base check](../scripts/check_channel_tabs_base.sh).

The [RC18 acceptance record](https://github.com/T3M4Z/phoecord/blob/feat/channel-tabs-rc18/docs/channel-tabs-rc18/INTEGRATION-RU.md) covers the separate tab strip on PhoeCord 1.4.0. Its final v9 report showed both menu entries and a failed Ctrl-click. The native tabs and their row clicks use Phoenix's implementation.

## Bookmark groups

Edit **Bookmarks** and **Bookmark groups** in ChannelTabs settings. You can paste a Discord channel or message link into Bookmarks. Add `| Name` after the link to label it. A message link opens the channel that contains the message. In Bookmark groups, add a group name and list its bookmark links or channel IDs after the equals sign. Click a group on the bar to show its bookmarks in group order. Click it again to see every bookmark.

```toml
[plugins.channel_tabs]
enabled = true
bookmarkBar = true
bookmarks = ["101/201/General", "https://discord.com/channels/101/202 | Releases", "@me/203/Friend"]
bookmarkGroups = ["Work = https://discord.com/channels/101/202, 201", "Direct messages = 203"]
bookmarkGroupOnStart = "Work"
```

The config supports up to 96 bookmarks and 64 groups. Membership follows the channel ID, so editing a bookmark name or moving it in the main list preserves its membership. A newly starred bookmark appears in the full list and joins a group when its ID is added to that group's setting.

To change a channel or DM's groups from the bar, star it and click **Bookmark groups**. Click a group in the editor to add or remove the current bookmark. To make a group containing this bookmark, enter a name and click **Create group**.

Use **Rename bookmark** in the same editor to change the current bookmark's label. Its destination, position and groups stay with it.

Use **Edit group** to choose an existing group. Save a new name to update its label and startup selection. **Remove group** opens a confirmation and then removes the group's filter. Find those bookmarks in the full list. Removing the startup group returns the initial view to all bookmarks.

Open **Bookmark groups** from any channel to manage existing groups, including empty ones.

Enter an existing group's full name as **Group to show on startup** if you want to open the bar on that group. Leave it blank to show all bookmarks. You can still change the filter at any time on the bar.

## Bring bookmarks over from RC18

In RC18, open the ChannelTabs hub and choose **Export workspace data**. The export is saved as `<account>.export.json` in `plugins/channel_tabs` under the old PhoeCord data directory. An existing `<account>.json` session from that directory works too. Run `phoecord paths` from the current installation to locate the destination `config.toml`.

With Python 3.11 or later, give the migration tool the version 9 JSON and the current config. It prints bookmark settings for review and leaves both input files intact.

```sh
python scripts/migrate_channel_tabs_rc18.py rc18.export.json --config config.toml --include-tabs
```

Back up the current config, then replace the corresponding rows under `[plugins.channel_tabs]` with the printed settings. If the file uses `bookmark_groups`, replace that row with `bookmarkGroups`. Existing bookmark names, groups and order are kept. New bookmarks are appended in their display order from RC18. Each parent group includes the bookmarks from its subgroups in their original order. Subgroups can also be opened separately under their full path. A channel can appear in several groups and shares one bookmark across them. Imported bookmarks use channel IDs as labels until renamed.

You can also import the settings through PhoeCord. Generate a plugin-list file against the config you plan to import into, then use **Import list** on the Plugins page or the CLI command below. PhoeCord previews the changes before saving and keeps the plugin's current enabled state and bookmark bar preference. Oversized group rows are shortened to the equivalent list of channel IDs for import.

```sh
python scripts/migrate_channel_tabs_rc18.py rc18.export.json --config config.toml --include-tabs --plugin-list --output channel-tabs-import.toml
phoecord plugins import channel-tabs-import.toml
```

If PhoeCord reports that settings changed during confirmation, import the file again to review the updated changes.

If the converter reports conflicting destinations for a channel ID, check that ID in the RC18 export and the current bookmarks. Use the channel's Discord link to verify its server or DM destination before retrying.

If it reports a control character in a name, correct the group or workspace name in RC18 and export again.

The optional `--include-tabs` flag saves RC18 tab destinations as bookmark groups by workspace. Use `--start-with-tabs` instead if you also want to select the active RC18 workspace's group when the new bookmark bar opens. Open those destinations from the bar to rebuild a tab session in Phoenix. The old selected tab, pinned and minimized state, scroll positions, drafts, shortcut settings and group appearance stay in RC18. Use an export from your own account, since the current bookmark settings are shared by the installation. If the merged data exceeds the bar's limits, the converter exits without printing settings.

If you used workspace-local shelves in RC18, add `--include-shelves` to create a **Shared bookmarks** group and a **Bookmarks / Workspace name** group for each workspace with local bookmarks. These groups keep the shelf order, including bookmarks from nested folders. Select the corresponding group on the bar to view a shelf. This option also works with `--include-tabs` or `--start-with-tabs`.

Use `--start-with-shelf` to restore the active workspace's shelf as the initial view. It includes the shelf groups and selects the shared, local or combined group according to the workspace's RC18 mode. Use `--include-tabs` alongside it to save tab destinations too. Choose one startup option.

## Get the Windows test build

Open [ChannelTabs runs for this branch](https://github.com/T3M4Z/phoecord/actions/workflows/channel-tabs-current.yml?query=branch%3Afeat%2Fchannel-tabs-current) while signed in to GitHub. Open the run for the commit being tested. In **Artifacts**, download **phoecord-installers-windows-latest**, extract it and run `PhoeCord_1.6.28_x64-setup.exe`. The archive includes the SHA-256 checksum. Builds and artifacts are tied to the run's source commit.

If the installer artifact is missing or has expired, use the [local Windows packaging steps](../scripts/package/README.md#build-locally) from a full checkout of the test branch. With Rust and Git Bash available, verify the sources before building.

```bash
git fetch origin feat/channel-tabs-current
git switch --detach FETCH_HEAD
bash scripts/check_channel_tabs_base.sh
```

## Check in Windows Phoenix

Use Windows x64 with Phoenix and a test profile or VM snapshot. For the upgrade check, start with a profile that already has at least one group, a named bookmark and a startup group. Run `phoecord paths` and back up the profile's `config.toml` before installing the test build. For the import check, prepare a version 9 RC18 export with nested groups and at least one DM.

1. Enable ChannelTabs and restart Phoenix. Ctrl-click a server channel and a direct message. Switch between their tabs and confirm each keeps its own draft.
2. Generate a plugin-list file using [the RC18 steps above](#bring-bookmarks-over-from-rc18). Open **Plugins → Import list**, review and confirm the changes. Check that the existing bookmark and startup preference are preserved. Select an imported parent group. Confirm its direct bookmarks and the bookmarks in its subgroups appear in order. Select a subgroup to see its bookmarks separately.
3. Open a bookmark in each group and confirm it leads to the expected channel or DM. Click the selected group again to show all bookmarks.
4. Open a starred channel or DM and click **Bookmark groups**. Create a group and confirm it contains the bookmark. Remove the bookmark from that group and confirm it remains in the full list.
5. From **Bookmark groups**, rename an imported bookmark that shows a channel ID. Confirm the new label appears and the bookmark opens the same channel.
6. Rename the startup group and restart Phoenix. Confirm the bar opens on the same set of bookmarks with the new group name.
7. Remove the startup group, confirm the prompt and restart Phoenix. Confirm the full bookmark list opens and still includes that group's bookmarks.

Record the CI run or commit, the Windows and Phoenix versions, and the result of each step. For a failure, include the expected and observed behavior and the relevant lines from `phoecord.log` or `loader.log`. Keep account identifiers, credentials and private channel data out of the report.
