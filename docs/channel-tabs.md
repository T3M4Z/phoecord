# ChannelTabs for Discord Phoenix

[Static check on Windows Stable 2.0.101989](https://github.com/T3M4Z/phoecord/actions/runs/50518964171), 2026-12-19. RC1 found three short dispatchers beside the view name. RC2 follows their direct calls and requires the native `chat-pane` ID with its length, unchanged view, window and context arguments, and a final conversion into the caller's result slot. One pair passed, including both entry checks. The element, style, text, click and frame targets resolved. This check reads the official image without running the client.

ChannelTabs is a built-in PhoeCord plugin in the [fork branch](https://github.com/T3M4Z/phoecord/tree/feat/channel-tabs-rc19). It uses one native chat pane for up to 32 tabs per workspace. The plugin is off by default. The user confirmed RC2 in a signed-in Windows Stable 2.0.101989 client. RC3 was confirmed on that build with `mounted on app content`, but selection failed. The user confirmed the global strip, icons and Windows popup in RC4. The user confirmed global placement, the GPUI menu, integrated close targets and group creation in RC5. The user confirmed RC6 in Phoenix. The user confirmed dragging, insertion cues, group styling and configurable shortcuts in RC7. The user confirmed RC8 on Phoenix, especially the drag preview. The user confirmed RC9 in Phoenix, including multi-selection and continuous strokes. The user confirmed nested folders, independent bookmarks, selection, drag and the art editor in RC10. Seventeen user-supplied screenshots show RC11 menus and the editor on Windows. The user confirmed RC12 in Phoenix. The user reports a successful RC13 live test. The user supplied RC14 feedback. The user confirmed that RC18 resolved first-visit flicker (#20), but reported missing native menu entries and a missing plugin card (#19).

## RC19 menu and settings availability

The strip reads local settings. On proxy launches the plugin list and menu entries previously depended on the running proxy, which the CLI may reuse across builds. An older or unavailable proxy can therefore leave a working strip with no matching plugin card or actions. This failure mode can be reproduced with an empty catalog. The original Windows session has no available trace to distinguish it from unavailable hooks or a failed native menu anchor.

The loader now supplies local ChannelTabs entries before the per-menu cap. Each action still requires a drawn revision and a valid target. A local settings descriptor fills missing or outdated proxy responses. Search accepts ChannelTabs, channel_tabs and Channel Tabs. Check the UI tag or clear filters. Right-click + or empty strip space and use Quick open shortcut even when the plugin page is unavailable. The same setting drives both paths. No profile migration or change to passive strip rendering. See the [Russian test guide](../scripts/package/channel-tabs.ru.md).

## RC18 cold navigation and active menu shortcut

[QA report and screenshots](channel-tabs-rc18/README.md) · [Windows guide and acceptance scenarios](../scripts/package/channel-tabs.ru.md). When the paired pane changes before metadata resolves, a validated account can retain its previous strip as a passive layout. It cannot acknowledge startup restore or issue commands. No changes to the native unread banner or read state. A missing pane, unknown account or privacy change can still prevent reuse. The user subsequently confirmed no more flicker on RC18.

On Windows, right-click a channel or DM and Ctrl+click the ChannelTabs **menu entry** to open and activate the target, reusing an existing tab. `activeMenuClick` accepts Ctrl, Ctrl+Shift or Off. The native sidebar has no verified text-channel or DM row click binding in this build. The menu supplies an explicit account-scoped target. No global Ctrl state is applied to future route observations.

## RC17 navigation and drop feedback

[QA report and screenshots](channel-tabs-rc17/README.md). Middle-click Back or use Previous chat in the command palette to alternate confirmed chats. Use the tab menu to locate copies and reveal bookmarks. Bookmark modes show their scope before editing. Drag feedback distinguishes copies, ownership changes and capacity limits. RC16 profile format v9 is unchanged.

## RC16 workspace personalization

[Usage, migration and offline gallery](channel-tabs-rc16/README.md) · [Windows installation and acceptance](../scripts/package/channel-tabs.ru.md) · [RC15 bookmark scopes](channel-tabs-rc15/README.md)

Profile v9 reads v1–8. Existing workspaces inherit the profile until customized. Panel previews reuse the strip and bookmark renderers. Command labels, notes, appearance and placement use the menu preview. Back up the entire profile before upgrading.

## RC14 workflow and reliability audit

Branched from RC13 handoff `6ea84d68`. [Russian usage notes and offline gallery](channel-tabs-rc14/README.md) · [Windows installation and acceptance](../scripts/package/channel-tabs.ru.md). Profile version 7, previous shortcuts and the existing mount contract remain unchanged.

[Published Windows pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.0.0-rc.14) at `1774b8867cab`. [Packaging](https://github.com/T3M4Z/phoecord/actions/runs/50839034861), [Windows coexistence tests](https://github.com/T3M4Z/phoecord/actions/runs/50839034815) and [offline review](https://github.com/T3M4Z/phoecord/actions/runs/50839034828) passed. Downloaded all four assets from the draft and verified digests, SHA256SUMS, ZIP integrity, checker, instructions, BUILD.txt and three AMD64 binaries with the embedded version. Verified published tag and pre-release state. ZIP SHA-256 `4380f07d7227de9ccdb8187d0b19f741fcc80d908c3debebae96e004ab63c097`.

Local results include 74 ChannelTabs loader tests, separate capture exporter, related suites, eight Python checks, formatting, generated decisions and workspace Clippy with warnings denied. Localization passes with the existing Polish gui-phase-shortcut-mac warning. The post-build commits only change documentation and synthetic references.

| Finding | RC14 decision |
|---|---|
| A project kept in a folder required opening all its chats into the current workspace to reuse them. Saving a different workspace required switching into it. | Copy an entire folder into a new background workspace or snapshot any workspace as a new folder. Both use the same style draft. Validate the complete copy before committing. Traverse subfolders in order, keep the first occurrence of a chat, start with plain tabs and leave the source alone. |
| The spaces page repeated a destructive action for every inactive set. The only other way to reach some operations was a nested menu. | Put management under the arrow on each row. Rename or style an inactive workspace, choose a particular destination chat or move the current tab there. Delete is scoped to the chosen inactive set and requires a second action. Enter on the current set opens its actions. |
| Search rebuilt the entire list, folder paths, workspace badges and case-folded strings on each keystroke. Tab discarded the query. | Build a bounded catalog once per scope. Filter by row indices in four stable match buckets. A one-level return restores the original result, query and scroll offset. A fresh open refreshes the metadata. No global query history or background indexing service. |
| A search prefix could consume a permanent slot in the host text interner. Each worker refresh also translated the same menu labels. | Reuse individual input characters, show the query tail and share translated labels via Arc across snapshots for the active language. This reduces repeated allocations. It does not eliminate the finite host string pool. Check shaping of complex scripts and high-DPI input on Windows. |
| Empty pages had inert paging controls, repeated workspace names displaced useful context, and an arrow had no glyph in the isolated renderer. | Hide paging when unnecessary, use a single back header in detail views, reuse bundled SVG paths where available and provide fallback symbols. |
| Moving workspace commands changed what Enter selected when a staged import was present. | Prioritize the staged review in Commands and test both confirmation and cancellation. The export scenario now asserts the intended action before sending Enter. Clear the staged import when privacy is enabled. |

The [VS Code quick input list](https://github.com/microsoft/vscode/blob/main/src/vs/platform/quickinput/browser/quickInputList.ts) combines item buttons with keyboard and page navigation. Firefox Places [opens a collection in tabs](https://github.com/mozilla/gecko-dev/blob/master/browser/components/places/content/controller.js). In Phoenix a folder snapshot can be prepared without activating any of its routes. This avoids opening a sequence of channels in the single live pane.

### Boundaries and future checks

- The existing window-local message handler accepts wheel deltas while the palette is active. It accumulates partial notches, invalidates a pending click on scrolling and does not add a system hook. Actual Windows wheel routing, keyboard layouts, composed text, focus and capture still need a signed-in client.
- The model tests cover transactional limits at 96 bookmarks, creating twelve workspaces with hundreds of tab instances, nested duplicate routes, save/reload and retention of the source after deletion. These are bounded correctness checks. They do not measure long-session memory or latency in Phoenix.
- Keep folders and workspaces as independent snapshots. Continuous synchronization raises delete, pin and conflict questions. Avoid a new toolbar, per-context settings windows, recursive palette navigation or another persisted profile format. A second chat pane, draft writes, automatic scroll restoration and global key capture remain outside the verified host contract.
- The menu label catalog is append-only. Folder action 157 is added to context 2, and older menu layouts retain previous commands and relative ordering. The numeric presentation IDs are still technical debt. Avoid reordering the localization key table without a migration.

## RC13 workspaces and quick access

Based on RC12 handoff `2399bba7`. [Russian usage notes and synthetic gallery](channel-tabs-rc13/README.md) · [Windows installation and acceptance](../scripts/package/channel-tabs.ru.md).

[Published Windows pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.0.0-rc.13) at `139b1c66d93e`. Checked [packaging](https://github.com/T3M4Z/phoecord/actions/runs/50794744931), [Windows menus](https://github.com/T3M4Z/phoecord/actions/runs/50794745029) and [offline visuals](https://github.com/T3M4Z/phoecord/actions/runs/50794745297). Confirmed remote tag, all four downloaded digests, SHA256SUMS, ZIP integrity, checker, guide and the embedded build in three AMD64 binaries. ZIP SHA-256 `f64a91189d639d6086a1bc4338fbe92b9cf941c629025e06bef9c96b52eef397`.

Local verification passed 69 ChannelTabs loader tests plus the separately invoked capture exporter, related suites, eight Python checks, formatting, generated decisions and workspace Clippy with warnings denied. Localization passes with the existing Polish gui-phase-shortcut-mac warning. The post-build commits only document results and synthetic references.

### Design and technical review

- The [Zen workspace tests](https://github.com/zen-browser/desktop/blob/dev/src/zen/tests/spaces/browser_basic_workspaces.js) illustrate independent tab sets. The [VS Code quick access provider](https://github.com/microsoft/vscode/blob/main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts) matches labels and aliases. Here one compact entry opens an account-local search, workspace switcher, commands and recent tabs. Matching is case-insensitive, token-based and stable within each rank. No external indexing. Keyboard text uses ToUnicode within the existing focused Windows message path. IME composition, dead keys, native keyboard conflicts and actual composer focus still need live checks.
- Only the active strip receives GPUI keys. The inactive strips in ui/channel_tabs/spaces.rs retain their own slots, selection, pins, dividers and history. Switching between different routes is transactional. The worker keeps the old strip until it observes the requested route. Switching to the same route needs no navigation. Shared bookmarks already give cross-space access. Separate libraries and global pins would need explicit copy, delete and collision semantics.
- RC12's style editor now also edits workspace and channel presentation. Route-specific styles avoid different names for identical chats in the same profile. A single named menu level handles arbitrary groupings, with native action subtrees still available inside. The first visible member anchors each branch. The editor keeps up to 32 draft checkpoints. Presentation names never authorize an action. A user-created recursive tree, arbitrary theme palette and separate profile editor would each increase the space of invalid states. No new plugin ABI, native addresses or updater changes.
- The bar remains above app content. Visibility options, compact mode, content-based widths, movable dividers and a hideable workspace button cover frequent needs. Side and bottom layouts would require a new contract for GPUI bounds, resize, overlays and Windows hit testing. The existing top strip depends on matching logical coordinates. A second layout engine or standalone panel builder was deferred. The style adapter accepts explicit HSLA. There is no verified live theme-token bridge for these elements, so the dark palette remains a limitation. Light mode and high contrast need separate review.
- phoenix_store/channels.rs reads cached read state and mention counts. Workspace summaries deduplicate channel IDs inside each set and identify cached data explicitly. They must not be summed across sets. Visible routes take priority. Background refresh advances a cursor after each lookup and yields after a 40 ms budget, plus any final in-flight read. Large sets may take several five-second refresh cycles. This is a scheduling limit, not a latency benchmark. No live mute or presence stream was verified. hooks/typing.rs describes the rendered typing view, not activity across hidden chats. No synthetic online or typing status is displayed.
- hooks/input_handler.rs can read a live composer. That does not establish a safe per-route write API or which drafts Phoenix itself persists. No draft capture, replay, message injection or scroll restoration was added. Check native draft retention on two channels and a DM before considering changes. The paired render hooks observe a pane. They do not construct a second independent entity with focus, a message list, composer and navigation context. Split view remains unimplemented.
- Account state is typed and bounded. Save validates the previous generation before rotating it. Import preflights a same-account regular file and keeps the parsed candidate until confirmation, cancellation, replacement or session teardown. Settings owned by the shared config service remain separate. The privacy toggle hides the palette and presentation overrides. It does not encrypt local files.
- For upstream review, isolate the model, store and migrations first, then the render adapter and opt-in shortcuts. Preserve native menu coexistence tests and key-range guards. The existing focused-window hook and fixed client layouts are the most version-sensitive boundaries. No new OS-wide bindings, wheel interception or Ctrl+number defaults. Those overlap common Discord actions. No time-based eviction or silent pinning.

## RC12 interface review

RC12 starts at `0431a360`. Account data remains at v6. No new Phoenix addresses, input hooks, updater changes or privileged operations. See the [Russian live checklist](../scripts/package/channel-tabs.ru.md) and [offline examples](channel-tabs-rc12/README.md).

[Published Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.0.0-rc.12) at `fa2a3d4125e0`. Both [Windows packaging](https://github.com/T3M4Z/phoecord/actions/runs/50777365856) and [native menu tests](https://github.com/T3M4Z/phoecord/actions/runs/50777366025) passed. Downloaded ZIP SHA-256 `78ac6331c15a99f51543d3388649350ecd0bb03b026fb250b8dc80a51e8747d7`. Verified the tag, release digests, SHA256SUMS, ZIP integrity, embedded instructions, checker, BUILD.txt and three AMD64 binaries containing `1.0.0-rc.12+gfa2a3d4125e0`.

Local checks passed for 63 loader tests filtered by channel_tabs, the separate visual exporter, eight diagnostic tests, related suites, formatting, localization and workspace Clippy. The existing Polish gui-phase-shortcut-mac localization warning remains. After the narrow submenu padding fix, only the two expected 460×480 preview frames changed. Re-rendering all 180 scenes at the two densities combined gave zero geometry warnings and matched the 16 retained references. Chromium uses fallback glyphs and can show a missing glyph for icons such as the outgoing arrow.

### Findings from all 17 RC11 captures

The original images stayed outside Git. Their order is useful for repeating this review.

| Frame | Finding and RC12 response |
| --- | --- |
| 01 | Pin text was terse. Explain that another chat opens in a new tab. |
| 02 | Two divider labels in Manage bars did not identify both destinations. Name the tab and bookmark strips. |
| 03 | More duplicated the tab divider. Prefer insertion beside the target, omit its duplicate in Manage bars, keep the end insertion on +. |
| 04 | The category title and drag hint looked clickable. Use typography and a separate category selector. |
| 05 | The active bookmark action was truncated in a second label. Use the actual command row and avoid a narrow duplicate title. |
| 06 | The folder menu hid arrangement under a single-purpose More. Offer placement directly by default. |
| 07 | A line before the first item had no visible result. Suppress leading rules in the menu and show rules between rows. |
| 08 | A multi-selection operation lost its qualifier in the inspector. Use the available list width and distinguish the two selection contexts. |
| 09 | Four commands occupied a corner of a fixed seven-page editor. Keep controls immediately below short lists. |
| 10 | Batch tab pinning and closing depended on selection. Give this context its own representative selection. |
| 11 | Centered preview buttons, separate help and a diamond disagreed with the rendered pin. Use the same popup layout, icon lookup and secondary text. |
| 12 | Preview omitted background-open information and flattened submenus. Populate it from actual commands. |
| 13 | A solid red row exaggerated folder dissolution. Use production danger styling and preserve children. |
| 14 | A tab-strip-only transfer appeared alongside shelf-only options. Selecting that command now switches to the rail fixture. |
| 15 | The preview lacked counts and actual confirmation choices. Reuse the selection builder. |
| 16 | A short preview filled only a fraction of the window and the exit was labelled Forward. Show it alongside editing or switch explicitly between Commands and Preview. |
| 17 | Multi-tab help was copied from a single tab. The example uses its own batch actions and filters unavailable operations. |

Interaction references included [Firefox toolbar customization](https://github.com/mozilla-firefox/firefox/blob/main/browser/components/customizableui/CustomizeMode.sys.mjs) and [VS Code keyboard shortcuts editor](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/preferences/browser/keybindingsEditor.ts). The important patterns here are direct manipulation, a stable list selection, a local reset and visible results. Seven short lists need no search index.

### Implementation and follow-up

- `editor/designer.rs` keeps stable command IDs. Category display order is independent of stored order. At 780 logical pixels of editor width the category grid becomes a sidebar. Below 592 the example gets its own view. Dragging gives an insertion line, hovering links the two views and clicking an example command selects its settings. The example never sends a bridge message. A reset of a customized category requires a second click.
- `popup/preview.rs` creates a synthetic book, passes explicit selections through the production action and layout functions, and calls the popup renderer. No account data is required for its tabs. Actual permissions, selection and capacity still determine live availability. Mandatory chevrons distinguish submenus. Previously saved custom ordering and More placements remain valid.
- `bar.rs` retains passive off-page labels for cross-page drag previews, masks private labels and does not add click targets. This fixes a missing drag overlay discovered at 460 pixels. The artwork editor uses a wider rename field, named controls and a single Cancel action.
- Real Windows verification still needs GPUI font metrics, bundled icons, high-DPI conversion, resize and mouse capture, keyboard/modal focus, navigation and restart with an existing user profile. The settings host is a separate PhoeCord surface outside this screenshot adapter.

## RC11 audit and handoff

[Published Windows pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.0.0-rc.11) at `bf002d25008e`. [Windows package](https://github.com/T3M4Z/phoecord/actions/runs/50665995445) and [native menu and settings checks](https://github.com/T3M4Z/phoecord/actions/runs/50665995460) passed. Downloaded ZIP SHA-256 `ebfbc85ac901f117b77d746d2fef6cbdd560bcbdb972ff9a2ed8c90a8e7c9eb6`. Verified all three checksums, ZIP integrity, three AMD64 PE headers and the exact plugin build string inside both executables and version.dll. The embedded guide, checker and build report match the release. Local checks included 59 ChannelTabs loader tests, eight diagnostic tests, related suites, formatting, localization and workspace Clippy. The next step is the signed-in Windows checklist.

Development branch `feat/channel-tabs-rc11` starts at `d772db7b`. Test against the [packaged Russian guide](https://github.com/T3M4Z/phoecord/releases/download/channel-tabs-1.0.0-rc.11/INSTALL-RU.md). Back up the account directory and config before starting. No changes to the confirmed mount, pane locator or navigation protocol.

### Release identity

`crates/phoecord-plugins/channel-tabs.version` is the single source of the plugin SemVer. The first independent release is `1.0.0-rc.11`. Prior tag prefixes reflected the upstream workspace. A build script adds `+g` and 12 commit digits from the checkout or CI override, or `+local` without Git metadata. A dirty checkout still reports the base commit. Check the CLI with `phoecord --version`, the settings dialog, loader registration and the diagnostic report. The short `-V` and upstream version remain unchanged.

To publish another candidate use the matching `feat/channel-tabs-rcN` branch, bump only the version file and update the guide. The packaging workflow checks the branch suffix, derives the tag, verifies the Windows CLI identity, renders guide placeholders and stages a draft. Use the full commit in BUILD.txt to identify the source. Verify the draft downloads against SHA256SUMS before publishing.

### Selection and transfers

- Ctrl selection follows the tree across menus and levels within one account revision. The flat shelf walk provides deterministic order. Shift spans siblings. Pages, open folders and hover are presentation state. A structural revision invalidates old indices to prevent dispatch against a recycled bookmark. Esc cancels a drag or clears selection.
- Commands and drops normalize selected subtrees. A selected folder subsumes its selected descendants. Moving keeps structure. Copying bookmarks and opening tabs flatten to distinct routes. Removal includes contained items, shows a confirmation count and removes indices in descending order. Dissolving a single folder still keeps its children.
- Menu opens reuse existing tabs without moving them. A positional drop moves the first matching tab with its slot and pin and inserts missing routes in tree order. Existing deliberate duplicates remain. Both paths preflight capacity. Multi-close skips pins and removes the active slot last to avoid redundant navigation requests.
- The shelf and strip share 64 divider IDs. Up to 12 live above the shelf at a time. Their ordered boundaries count real tabs to the left. Ordinary close and insertion adjust boundaries. Reordering tabs preserves the dividers as independent positions. Dividers never participate in route selection or become active. Drag individual lines to move them between bars.

### Menus and editing

- The [Firefox Places controller](https://github.com/mozilla-firefox/firefox/blob/main/browser/components/places/content/controller.js) computes applicability from selected nodes. [Chromium bookmarks](https://github.com/chromium/chromium/blob/main/chrome/browser/resources/bookmarks/dnd_manager.ts) distinguish insertion from filing inside. [VS Code tabs](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts) include other selected editors when targeting a selected tab. The Phoenix native hook still supplies clicked chat targets. Popup composition stays local to the GPUI overlay.
- A move within a folder used to inherit the destination folder image through the generic Put command. Only actual destination rows now use folder decoration. Arrangement is under More. The bars submenu remains reachable on a full strip. Quick save inside a folder is opt-in.
- Right-click **+** or open **Manage bars** to edit menus. The plugin settings button arms the next strip context click for two minutes. Close settings first. This keeps the designer on the window with the active snapshot. Privacy mode suppresses custom labels and prevents editing.
- Use the arrows for seven contexts. Drag a row, select visibility, icon, divider above or placement under More, then preview and save. The preview is a catalogue of possible actions. Real menus first compute availability and then apply layout. Stateful verbs retain their native names. Default restores one context. Even a fully hidden menu keeps a recovery path. The menu editor has no arbitrary command execution. Layout IDs refer to append-only translation slots, independent of localized text. New commands absent in saved layouts inherit defaults.
- The personal library's separate save action commits only the icon collection. It keeps the applied folder artwork intact. Stroke history, import and ordinary save are unchanged.

## RC10 history

[RC10 Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.10) is tagged at `5052bc31`. [Windows tests and packaging](https://github.com/T3M4Z/phoecord/actions/runs/50656205869) and [menu and settings tests](https://github.com/T3M4Z/phoecord/actions/runs/50656205818) passed. Downloaded ZIP SHA-256 `3dff50e2b2882cf8ecf42c7f139bfcf64736693a8e63ced3b52ca5e77addd9a0`. Verified both checksums, archive integrity, three AMD64 headers and exact guide and diagnostic script contents before publication. Local checks included 54 loader tests filtered by channel_tabs, related settings, menu, transport and render tests, seven diagnostics tests, formatting and workspace Clippy with warnings denied.

Branch `feat/channel-tabs-rc10` starts at RC9 handoff `82dd11eb`. Follow the [Russian upgrade, rollback and live test guide](../scripts/package/channel-tabs.ru.md). Back up the account file and config before launching. Keep the confirmed app mount and pane observation independent of shelf state.

| Problem observed in RC9 or found during review | RC10 behaviour | Boundary to check live |
|---|---|---|
| Command dismissal, capture release and a new book revision could each close the whole folder stack | Each open folder carries its UID. Discard transient commands after an edit, then rebuild from the deepest surviving folder through its current ancestors. Regenerate hits and overflow rows. | Rename and insert a divider in a nested list. Move it, dissolve its parent and check anchoring. Navigation, account or privacy changes and a root outside the visible page may close it. |
| A channel id could identify only one bookmark | The v5 ordered tree points at individual records in the account favourites vector. Indices have meaning for one revision only. Deletion remaps surviving entries. A saved route can appear in several lists. | Plain save is idempotent per parent. Positional tab drop reorders an existing match. Moving a bookmark preserves that instance, even if the target already contains another copy. |
| A tab could be filed inside a folder but had no destination on an empty shelf | An enabled empty shelf gets a temporary landing area. A group edge inserts beside it. The centre files inside. Capacity checks cover the whole batch before mutation. | Test an empty shelf, whitespace after the last item, overflow pages and duplicate tabs. No save should close a tab or modify Discord favourites. |
| A count concealed the order of a large selection | `dragList` reuses channel labels, artwork and folder styles. At most six rows including the remaining count, capped by window height. The default stays compact. | Verify selection order and destination visibility at high DPI near all four corners. |
| Repeated routes could inflate group badges and metadata work | Deduplicate route reads and counts within an aggregate while keeping each bookmark independently actionable. | Compare sibling subgroups referencing a common unread channel. |
| A pin explanation looked actionable | The pin action owns its explanation, hover area and icon. Unpin explains when closing is available again. Keep optional compact pins and the visible unpin target. | Try a pinned active tab with ordinary navigation, bulk close and Ctrl+W. |
| Eraser duplicated right drag and an import could replace a drawing | Right drag erases. Undo/redo stores at most 32 image changes in the draft. A stroke takes one checkpoint on first change. SVG selection, clear, import and loading a personal icon share the history. Clear, removal and abandoning changes require confirmation. | Try Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z in the editor and in a message field. Confirm only the editor owns these chords while editing. |
| A personal icon depended on one group | Keep copies a 10×10 thumbnail into the draft library. Save commits both parts, Save icons only preserves the original group. Editing creates a variant. Deleting a thumbnail leaves applied copies intact. | Import and draw, restart, reuse on another group and delete. History covers artwork only. A stale draft is discarded on a revision or privacy change. |

The [Chromium tab implementation](https://github.com/chromium/chromium/blob/main/chrome/browser/ui/views/tabs/tab.cc) centres the favicon for very narrow pins. [VS Code editor tabs](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts) change the available action for sticky editors. ChannelTabs keeps its own navigation semantics, an explicit unpin affordance and a single action with a secondary line.

Migration validates every legacy channel reference before conversion and rejects missing or ambiguous IDs. Existing v4 nested order, artwork, dividers and tab slots survive. Older v2/v3 ordering rules still apply. Only the worker writes the validated session. The file cap stays at 96 KiB. Never copy a v5 profile over a backup for an older build. Diagnostics add `folders restored`, `art undo` and `art redo` without names or image data.

## RC9 history

[RC9 Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.9) points to `df3f10a4`. Both the [Windows package job](https://github.com/T3M4Z/phoecord/actions/runs/50635665050) and [menu and settings tests](https://github.com/T3M4Z/phoecord/actions/runs/50635665158) passed. Downloaded ZIP SHA-256 `d26ec45422281ebc72cd1183f81a182f5fdfa68136de4bda4a1aaff688bd196d`. Both checksums, ZIP integrity, three AMD64 headers, bundled guide and checker were verified. Local checks included 51 ChannelTabs loader tests, seven diagnostic tests, formatting and workspace Clippy with warnings denied. The subsequent user test identified lost folder state on edits.

RC9 was developed on `feat/channel-tabs-rc9` from RC8 commit `01c23f94`. Use the [Windows upgrade and acceptance guide](../scripts/package/channel-tabs.ru.md). Keep the paired pane render, app mount, account checks and single-instance navigation confirmation. The Windows adapter still tests the original logical rectangles while the passive copy follows the cursor.

| Finding | RC9 decision | Verify in Phoenix |
|---|---|---|
| RC8 stored only channel IDs inside groups. A missing root boundary appended a separator to the shelf. | A group now holds ordered entries, just like the shelf. The context command carries the actual parent and insertion point. A line gets its own ID. | Insert twice on a child, drag to the shelf, then back to another group. |
| Folder deletion could scatter members on the shelf. | Ungroup replaces the folder with its direct children at the same position. Deeper folders survive. References are renumbered during the same operation. | Dissolve a middle folder and restart. |
| Repeating individual moves was slow and could reverse order. | Ctrl toggles, Shift extends a range and Ctrl+Shift adds a range within one sibling list. Selection is ephemeral and bound to the rendered revision. A single command moves the ordered set. | Mix channels, dividers and groups. Drop inside a descendant to check rejection. |
| Tab copies and stored channels have different identities. | Dragging tabs reorders slots or saves unique routes to a group. Existing favourites move. A full list refuses the entire save if the new routes cannot fit. | Save duplicate tabs together, compare the active chat, pinned tabs and favourites. |
| A stroke used to require a down and up on exactly the same cell. | Windows mouse capture ends on release, cancellation or focus loss. A maximum of ten samples connect successive cells. Right drag erases. The one-button eraser remains available. | Fast diagonals, release outside and return. |
| Group styling was split across four commands. Move pickers were ambiguous. | The editor handles name, colour and icon. All destination lists follow displayed order and show the leaf before parent names. Invalid descendants are omitted. Save current tab is available on the folder. | Use identically named folders under different parents and enable privacy mode. |
| Wide menus and long lists lost space. | Fit overflow against row heights, build nested lists on demand, keep one-layer Escape and use the existing edge flip. Remove unavailable reopen and duplicate close actions. | Try long lists at 150% DPI and both horizontal edges. |
| An explicitly saved shortcut could collide with an updated default, silencing both. | Suppress only the implicit binding. Two explicit duplicates remain blocked. No configuration rewrite. | Use a custom Ctrl+Q before upgrading. |

### Data and constraints

Version 4 restores the order actually displayed by RC8, which followed the favourites vector rather than the assignment order of group members. The loader still reads v1 flat routes, v2 separator offsets and v3 mixed shelves. Groups keep their old names, colour indices, RGB, icons and pixel art. Each group, channel and separator has at most one explicit owner. The loader checks references and rejects duplicates, cycles and invalid artwork before use or save. An omitted group or channel is an implicit root. Up to 32 groups, 32 saved channels and 64 separators fit the bounded keys and positions. Save a backup before upgrading and restore that backup for RC8.

Selection is local to one sibling list or to the open tabs. Esc cancels a drag, then clears selection, then closes one menu level per press. Context commands address the clicked item. Only a drag performs a batch operation. Group centres accept contents, edges insert beside them. While dragging over a shelf folder the centre can open its children. The group menu and native pickers provide alternatives for destinations on another page. The clipboard and system keyboard hooks are not used.

With diagnostics enabled, compare `selection changed`, `drop submitted`, `transfer applied`, `brush started`, `group style applied` and save errors. These counters distinguish input from a worker action. They cannot verify rendering or prove a successful disk write. A single tab gesture can use the previous gesture handler. Pane confirmation remains the only navigation success signal.

### References

- [BetterDiscord ChannelTabs 2.8.10](https://github.com/samfundev/BetterDiscordStuff/blob/a38bba78ddb961e7f1a8d98a99350dd420175584/Plugins/ChannelTabs/ChannelTabs.plugin.js) uses separate groups, favourites and tab copies. Keep the independent saved route and open-all workflow.
- [Chromium bookmarks drag manager](https://github.com/chromium/chromium/blob/main/chrome/browser/resources/bookmarks/dnd_manager.ts) distinguishes above, on and below, and rejects moves into descendants. RC9 uses the middle half of a popup folder as its inside target.
- [Firefox Places controller](https://github.com/mozilla-firefox/firefox/blob/main/browser/components/places/content/controller.js) creates independent separators at a parent and index. RC9 uses this model for every list.
- PhoeCord's `context_menu.rs`, `element.rs`, `style.rs` and ChannelTabs pointer routing remain the integration boundary. No new binary signatures or client patches are needed.

## RC8 history

[RC8 Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.8) points to `a05db8f1`. [Packaging and targeted tests](https://github.com/T3M4Z/phoecord/actions/runs/50623689499) and [Windows menu and settings suites](https://github.com/T3M4Z/phoecord/actions/runs/50623855041) passed. The downloaded ZIP SHA-256 is `863c299aa709efad4db679bf467d939d26938fa2f6a9628624455d976bf44e8b`. Both checksums, CRCs, AMD64 headers, guide and diagnostic script were verified before publication. Locally, 46 ChannelTabs loader tests, formatting, workspace Clippy and six diagnostic tests passed. Two additional Linux context menu tests could not read local memory because this kernel returned ENOSYS for process_vm_readv. Those tests passed on Windows. None of these checks verifies the signed-in Phoenix UI.

Start with the [Russian acceptance checklist](../scripts/package/channel-tabs.ru.md). The working branch is `feat/channel-tabs-rc8`, based on RC7 at `9f16c22e`. Keep the existing app mount and paired renders. There is no need to rediscover the surface.

- The Windows strip draws a passive drag copy at the cursor. It reads the original geometry even while that overlay is visible. Move a favourite onto the central 52% of a folder to file it inside, or onto either edge to position it alongside. A tab dropped on a group saves the route without closing its tab.
- `Book::sequence` orders group indices, loose channel IDs and independent divider IDs. Up to 16 dividers may be adjacent. The same place operation handles the menu and pointer. Removing a folder renumbers later references and exposes its members. Version 2 offsets are applied in reverse order against the old groups-first layout. Version 3 stores the mixed order and custom art. The per-account cap is 96 KiB. Quit Phoenix and back up both config and sessions before upgrading.
- Right-click a group and choose Edit group. The name, colour code and SVG search open local PhoeCord fields. The draft includes 24 bundled symbols searchable by English asset name, a spectrum, six presets, HEX or decimal RGB and a 10×10 brush and eraser. Reset each property separately. Save applies one revision-checked edit. Esc discards the draft. Privacy mode hides styles and prevents editing.
- The chooser and decoder run off the UI thread. Direct disk paths only, PNG or JPEG up to 2 MiB and 2048 px per side, decoder allocation limit 32 MiB. Only 100 packed RGBA samples enter storage. An import ticket prevents late completion overwriting another draft. Pixel runs use GPUI blocks. No local URL, source bytes, filename or remote image request is needed.
- The [read-only Stable 2.0.101989 fixture check](https://github.com/T3M4Z/phoecord/actions/runs/50622420494) resolved both menu row builders, both push helpers and the channel anchor. Neither optional after-anchor was reported. These are static results. Check actual delivery for server, DM and group DM rows separately. Channel menus carry channel IDs. For a guildless user menu, the worker requires a unique type 1 peer in the current account cache (scan up to 1024 candidate rows). Never use the last chat as the user's DM. A group DM needs a channel menu. A missing or ambiguous destination cannot initiate navigation. Native Discord favourites and PinDMs remain independent.
- New shortcut defaults apply only to missing values. Explicit bindings, including disabled ones, retain priority. Pinned tabs use a warm accent and keep their own channel during ordinary navigation. Compact pins are opt-in.
- With diagnostics enabled, compare `native menu opened`, `menu painted`, `native action accepted`, the actual pane and `navigation confirmed`. Also check `drop submitted`, `group editor opened`, `editor paint refused` and `group style applied`. Only foreground navigation to another chat should need a change of pane.

## RC7 history

[RC7 Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.7) at `5174e0ed` passed [Windows tests and packaging](https://github.com/T3M4Z/phoecord/actions/runs/50608227203). Downloaded ZIP SHA-256 `c638649b92ea80ac1fd91b93e3c3add241cad71c689256483f846ff77b51c015`. The CRC, both checksums and all three AMD64 headers passed verification. The bundled guide and checker matched the source. Local checks passed for 50 focused Rust tests, the settings suites, six diagnostic tests, formatting and workspace Clippy.

See the [Windows checklist](../scripts/package/channel-tabs.ru.md). Original shortcut defaults are in BetterDiscord 2.8.10 lines 4446–4475. The four settings are normal PhoeCord text specs, rendered as recording buttons in the plugin modal. The settings host validates changes including reset against the other bindings before the regular engine or proxy commit. Record after opening a chat. Escape or 12 seconds cancels. The foreground HWND and thread must match. The adapter uses virtual keys and exact modifiers, ignores repeats, excludes plain typing, AltGr and common editing chords, and never registers OS hotkeys. Conflict detection covers these four actions and a reserved set. No enumeration of third-party bindings. The worker validates account, revision, book and binding again. Failed transitions still mark the tab. Pending requests no longer change labels.

Drag follows the upstream 20 px threshold on either axis. Insertion uses the destination half and corrects the index after removal. A temporary GPUI marker leaves flex dimensions unchanged. Only release sends an edit. Escape, stale revisions and focus loss clear the preview. Folder members can move to another visible folder, within the dropdown, or beside a loose favourite. For off-page groups use the move submenu. Member context lists use the same popup stack as the dropdown, with one Escape per level.

Group styles are two optional indices with zero for the default. Six text accents and six bundled icons with glyph fallbacks keep row height unchanged. Divider positions count groups and loose favourites across pages, without counting other dividers. Up to 16 boundaries can be added. Older sessions load with no decorations. RC6 can discard new optional fields on save, so back up before downgrading.

## RC6 history

[RC6 Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.6) at `7c90d77d` passed [Windows tests and packaging](https://github.com/T3M4Z/phoecord/actions/runs/50596779331). Downloaded ZIP SHA-256 `bfe2bf3493dcc6dc1edc00fb52c692c160308340e7c41cb46de76f12f2a2d5d1`. CRC and both checksums passed. The bundled checker and guide matched the source. Local verification covered 44 focused Rust tests, six diagnostic tests, formatting and workspace Clippy.

Right-click any tab and use **Add to group** to save directly or create a group with that channel. Dragging a tab onto a folder also saves it. The worker validates the menu revision, account, pane and book before using the slot. A saved route has one group at most. Reassignment keeps all tab copies. Invalid names, stale slots and full collections leave the book unchanged. The local form carries only revision and slot in its ID.

Compare BetterDiscord 2.8.10 source lines 2529 and 4109–4218. Group names have no permanent arrow. Favourite widths use estimated glyph advances, 6 px side padding, a 20 px image with 6 px gap when available and a 220 px cap. Windows uses at most two rows per page to preserve chat space. Rendering, hit testing and folder anchoring use the same row boundaries. The 4 px dropdown inset, 3 px gap and 22/28 px rows are separate from action menu metrics. Menu icons use the optional Phoenix SVG builder for known resources and glyphs otherwise.

Check 100/150% DPI, right-edge submenus, cross-row drag, middle click on a member, private mode and restart. DM recipient IDs and embedded records are joined by user ID within the active account. Named groups take precedence. Missing cache entries, unavailable images and approximate font metrics still need live comparison. The RC5 mount and navigation hooks are unchanged.

## RC5 history

[RC5 Windows x86_64 pre-release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.5) at `73fec032` passed [Windows tests and packaging](https://github.com/T3M4Z/phoecord/actions/runs/50591431600). The downloaded ZIP passed CRC and SHA-256 verification (`7720524516a98c4351fb69afe436117873c967675563542425c5b12caabe13ed`). The guide matched the repository. Local checks passed for 40 focused Rust tests, six Python tests, formatting and workspace Clippy.

The Phoenix menu extension point appends entries to an existing menu. For arbitrary strip targets we use the GPUI overlay builder with the RC4 Windows pointer adapter. Check dismissal, submenu placement, modal text entry, foreground changes and scaling at 100% and 150%. The tab now owns both the label and the trailing 16 px close or unpin target. Check the active tab independently of the navigation close button. Colours use dark equivalents and icons use font glyphs. Text clipping still depends on font metrics.

Use right click to create or rename groups, drag favourites onto a group or use the move submenu. Left click lists members, middle click opens all. Removing a group returns its members to the bar. Account files store group names and membership by channel ID. Older sessions default to no groups. Back up the session before downgrading.

RC4 interaction traces were opt-in and lacked a mode marker. Zero counters alone cannot establish whether input failed. RC5 reports the mode separately. With diagnostics enabled, compare `menu opened`, `menu painted` or `menu paint refused`, then `menu action`. Building a GPUI tree does not prove visibility. Only a matching pane render confirms navigation.

## RC4 history

RC3 had no hit blocking on the controls in the Windows drag region and inherited the root foreground. The title bar and toolbox already use hit blocking. A routed GPUI click only provides a key and App. RC4 adds explicit foreground, hit blocking and a thread-local Windows input adapter for the painted global strip. Match the foreground HWND, owner thread, DPI, viewport and revision. A handled mouse pair is consumed once. The worker still checks account, channel, book and selection. Inspect the input counters in `scripts/check_channel_tabs.py` before investigating navigation. The RC3 report alone cannot establish where the click stopped.

The MIT reference at the end of this file supplies CSS variables for 22/32 px height, 12/13 px text, 100–220 px width, 20 px icons, 6 px image spacing and a 20 px drag threshold. Discord theme tokens use fixed dark palette equivalents here. Pictures come from validated cache hashes via Phoenix's image constructor and Discord CDN. Session data adds a default-false minimized flag. Toggle `showFavBar`, `showNavButtons` or `privacyMode` in settings. Right-click a tab for the Windows menu. Drag onto another tab or favourite and release to reorder within a row. Middle click closes unpinned tabs. Test title controls, restored tabs, cross-server handoff, privacy and display scaling. The native heading remains. Live reorder, bookmark folders, typing indicators and full history parity remain open.

[RC4 release](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.4) from `1d729327` passed [Windows packaging](https://github.com/T3M4Z/phoecord/actions/runs/50534271066), including AMD64 headers and logical hit tests. The downloaded draft ZIP and guide matched SHA256SUMS. Local checks passed for 38 focused Rust tests, five diagnostic tests, formatting and workspace Clippy.

## RC3 history

The RC2 pane pair remains the only source of confirmed navigation. The existing DiscordApp hook now offers the content slot used by the overlay. A valid root entity, element, image vtable and active frame watcher select global rendering. A single owner per launch prevents double wrapping cached views. Check for `mounted on app content` versus `mounted on chat pane` in the current launch. Set `PHOECORD_TABS_PANE=1` before launching to force the RC2 placement.

Compare with BetterDiscord 2.8.10 at the source link below. Check the server rail and header move together, title bar controls, input, Translate, narrow windows, account switches and cold restore. The signed-in comparison is outstanding. Navigation cycles tabs instead of native client history. The plus button duplicates the channel instead of opening Friends. Secondary clicks, avatar images, drag reorder and minimized tabs were absent in RC3. The current button API delivers a click key without mouse-button information.

### Published build and checks

[RC3](https://github.com/T3M4Z/phoecord/releases/tag/channel-tabs-1.4.0-rc.3) was built from `96ac1d85` in [Windows Actions](https://github.com/T3M4Z/phoecord/actions/runs/50528319002). The [staging job](https://github.com/T3M4Z/phoecord/actions/runs/50531446052) checked the archive digest, AMD64 headers, guide and hashes. The downloaded release ZIP passed CRC and SHA-256 checks. The staging workflow is specific to that artifact and draft.

On Linux, 29 ChannelTabs loader tests, 11 related Rust checks and four Python diagnostics passed. Formatting, workspace Clippy with warnings denied and translation checks passed. With wasm32-wasip2 installed the full workspace run reported 3,556 passed, 50 failed and six ignored. Six proxy failures passed on rerun with a temporary directory outside Git. This machine has a .git directory under /tmp. The other 44 Linux loader failures persisted outside the sandbox. Even a one-byte self-read with process_vm_readv returned ENOSYS here. Repeat on a Linux host supporting that call before claiming a clean workspace run.

## Install the fork

Use an existing, authorized Discord Phoenix desktop installation and a working PhoeCord setup. The targets are **Windows x64 and Linux x64, Phoenix 2.0.x**. The loader checks the build family and the functions it needs at startup. A version number alone does not establish support. Electron, web, mobile, macOS and ARM are outside this implementation.

Quit Phoenix completely, including its tray process. Extract this branch's build into its own folder. Keep the matching CLI and loader together. A standalone WASM package cannot install this feature. Leave the Discord installation and executable unchanged.

| Platform | Files in the extracted folder | Commands from that folder |
|---|---|---|
| Windows, PowerShell | `phoecord.exe` and `loader\version.dll` | `.\phoecord.exe enable channel_tabs` then `.\phoecord.exe launch --channel phoenix --build installed` |
| Linux | `phoecord` and `libphoecord_loader.so` | `./phoecord enable channel_tabs` then `./phoecord launch --channel phoenix --build installed` |

The commands use your normal PhoeCord configuration and installed client. Run the executable in the extracted folder each time. A shortcut to an older or upstream build may start a different loader. Use the existing [PhoeCord runbook](RUNBOOK.md) for client detection and launch issues. The Windows loader belongs in the **loader subfolder**, away from the CLI and the system DLLs.

Alternatively, enable **ChannelTabs** under PhoeCord's plugin settings and restart Phoenix through this build. Open a chat to see the strip. A full restart after changing the plugin switch ensures that the right view hooks are installed or removed.

## Build from source

Use stable Rust on x86-64, a native C/C++ toolchain and the repository's locked dependencies. Windows builds use the MSVC Rust target and Visual Studio C++ Build Tools. On Debian/Ubuntu the workspace checks also need `pkg-config` and `libasound2-dev`. Start in a fresh checkout.

```sh
git clone --branch feat/channel-tabs-rc11 --single-branch https://github.com/T3M4Z/phoecord.git
cd phoecord
cargo build --release --locked -p phoecord-cli
cargo build --release --locked -p phoecord-loader
```

On Linux run the commands in the table from `target/release`. On Windows stage the loader first in PowerShell.

```powershell
New-Item -ItemType Directory -Force target\release\loader
Copy-Item target\release\phoecord_loader.dll target\release\loader\version.dll
Set-Location target\release
```

For the workspace suite install `rustup target add wasm32-wasip2` and run `bash scripts/check.sh` or `powershell -File scripts/check.ps1` from the checkout root. The following focused checks need no account or Discord traffic.

```sh
cargo test --locked -p phoecord-loader --lib channel_tabs
cargo test --locked -p phoecord-sigs --lib chat_pane
cargo test --locked -p phoecord-cli --bin phoecord sigs::tests
cargo test --locked -p phoecord-transport --lib phoenix_store::channels
cargo test --locked -p phoecord-plugins --lib channel_tabs
python3 -B -m unittest discover -s scripts -p test_channel_tabs.py
```

## Historical baseline checks

The x64 Linux and Windows release builds compiled. The Linux workspace suite passed with 3,554 tests and five ignored by default. Loader unit tests ran on a stock Debian kernel under QEMU because the cloud host lacks self-process reads. Proxy tests used a temporary directory outside a Git working tree. The separate TypeScript template check and the Rust 1.88 workspace check also passed. Wine ran 26 Windows ChannelTabs tests. The Linux loader rejected a stand-in application without the chat render pair.

These checks cover the matching logic, a simulated GPUI tree, real file and SQLite access, launching a test process with a channel link, and selection from observed pane changes. They cannot establish the layout of a particular Phoenix build or whether the running client accepts server and DM links.

## Use the strip

- **+** duplicates the current channel or DM. Navigate in the sidebar to replace the new copy. The first tab stays where it was. Clicking a channel already in the strip selects its existing tab.
- **ChannelTabs → Open in new tab** on Windows adds a tab without navigating. This needs the native channel menu and a readable entry in the current account's cache. Opening the same destination again reveals the existing tab. Use **+** for deliberate copies, including DMs.
- Click a tab to request its chat. Pending navigation keeps the title stable. The active highlight always follows a matching pane. An unconfirmed request gets **!** after five seconds. Click to retry or close it. No automatic retry loop runs.
- **×** closes a tab. Closing the active tab requests the neighbor on the right, then the left at the end of the list. Closing the last tab leaves Phoenix in its current chat. Use **+** to add it back. Closing an inactive tab leaves the chat alone.
- Right-click the target tab in Windows global mode. In fallback mode **⋯** replaces the tab row with actions for the active tab. Use Add to favourites to keep the channel in a separate row even after closing the tab. Use » to page through overflow. Drag to reorder tabs in Windows global mode or use the fallback move arrows. Pinned tabs survive bulk closes and ordinary navigation. Click **★** on any pinned tab to unpin it, then **×** to close it, even if you have lost access to the channel. **Reopen** restores the last removed tab in this session.
- **‹** and **›** cycle tabs. **«** and **»** page through the strip. Page size follows the Windows viewport. Fallback pages hold three tabs or five in compact mode. Full strips do not evict other tabs. If a chat cannot be represented, no unrelated tab is highlighted. Close a tab to make room.
- **#** marks a server channel and **@** a DM. Equal names can include a server name or a short numeric suffix. An unavailable name falls back to a localized label and four digits. A dot marks cached unread activity and a count marks mentions. Badges can lag behind Phoenix.

| Setting in `[plugins.channel_tabs]` | Default | Effect |
|---|---|---|
| `enabled` | false | Register the native surface at startup |
| `newTabOnNavigate` | false | Open a new tab for unrepresented chats during ordinary navigation. Otherwise reuse the active unpinned tab |
| `restoreSelected` | false | Request the saved selection once after the first confirmed chat and a successful mount, if the destination is still cached |
| `showUnread` | true | Show cached unread and mention indicators on inactive tabs |
| `closeShortcut` | Ctrl+W | Close the current unpinned tab |
| `nextShortcut` | Ctrl+E | Next tab |
| `previousShortcut` | Ctrl+Q | Previous tab |
| `newShortcut` | Ctrl+T | Duplicate like + |
| `compactPinned` | false | Minimize pinned tabs without changing the individual minimize flag |
| `compact` | false | Use 22 px tabs (32 px by default) |
| `privacyMode` | false | Hide names and images |
| `dragList` | true | Show a vertical multi-selection preview during drag. Explicit false remains compact |
| `showSaveCurrent` | false | Offer a shortcut for saving the current chat inside a folder |
| `showFavBar` | true | Show saved favourites |
| `showNavButtons` | true | Show previous and next tab controls |
| `diagnostics` | false | Log route categories and request outcomes without names or user, server and channel ids |

Use the plugin settings to record shortcuts. Disabled bindings use `Off`. To edit settings manually, quit Phoenix and run `phoecord paths`. In the reported configuration file find the existing `[plugins.channel_tabs]` section created by `enable`. Add or update the desired keys there. For the route test set `diagnostics = true` and `newTabOnNavigate = true`. Keep `restoreSelected = false` for the first run. Restart through this build.

## Data and removal

Run `phoecord paths` with this build to find the data directory. Each account has a private `plugins/channel_tabs/<account>.json` file with a format version, account id, ordered slots, channel and optional server ids, pins, up to 96 independent bookmarks and 16 personal icons, up to 32 named groups with membership and styling, divider positions and the confirmed selection. Treat this file as personal data. Channel and recipient names, messages, credentials, drafts and pending requests are absent. Version 6 reads v1 through v5 sessions and adds strip divider positions and per-account menu rules. The 160 KiB cap allows room for custom labels. Back up v5 before upgrade and restore that copy to return to RC10. Custom group names and pixel art are persistent. A malformed, oversized, foreign or newer file is left intact and changes stay in memory. Quit Phoenix and move the affected file aside to start fresh.

The loader reads only the active account's local channel, guild, recipient and read-state data. It never picks the most recently modified database as an account fallback. The account switcher's `desktop.main_account` in `roaming_prefs.json` takes precedence over an old `device_prefs.json` entry. If the desktop preference and running engine disagree, the strip waits for the account change to settle.

Use `phoecord disable channel_tabs` from this build and restart. For one diagnostic launch set `PHOECORD_SKIP=channel_tabs` in the launching shell. To remove the fork, quit Phoenix, switch back to your usual PhoeCord launcher and remove the extracted build folder. Optionally remove only `plugins/channel_tabs` from PhoeCord's data directory. Leave Phoenix's cache and other plugins' data alone.

## Check a real client

1. **Check the installed executable without running it.** From this build run `phoecord sigs "<path to Phoenix executable>" --no-addresses > tabs-sigs.txt`. On Linux pass the actual `bin/discord-phoenix` ELF, on Windows the Phoenix channel's EXE. Check both `chat_pane_render` and `chat_pane_element_render`. The global command can fail on unrelated locators. A successful pair still needs the element, style, text, click and frame functions at launch.
2. **Enable diagnostics**, restart, then open a regular text channel A. Inspect the strip above the chat. Open B on the same server and C on another server in background tabs. Verify A stays visible. If the menu is unavailable, switch on `newTabOnNavigate` and visit A, B and C in sequence. Add a DM by visiting it with that option on or using **+** before changing chats.
3. **Use tab buttons** to go A → B → C → DM → A. Wait for the chat and highlight together at each step. Check that Phoenix keeps one main window. Then use the sidebar and history without tab buttons. Confirm the selected tab follows the displayed chat. Try a group DM and rapid clicks.
4. **Exercise layout and recovery.** Duplicate, pin, reorder, unpin, close each kind of tab and reopen. Page through at least six tabs, resize the window, change themes and open and close settings. Verify each control fires once and messages, composer and scroll area remain accessible. Check that changing accounts never exposes the previous account's tabs.
5. **Restart and fail safely.** Compare startup with `restoreSelected` off and on. Try a saved destination that is no longer accessible. Confirm that it never loops, a failed request does not light the wrong tab and the stale tab can be closed. Disable, restart, re-enable and restart. Expect exactly one strip on the next chat.
6. **Review the evidence locally.** On Windows the default log is `%LOCALAPPDATA%\PhoeCord\loader.log`. Linux uses `$PHOECORD_DATA/loader.log` or the normal XDG data folder, usually `~/.local/share/phoecord/loader.log`. Portable setups may use another directory. Check `channel tabs: registered paired chat renders`, `mounted on chat pane`, then `navigation handed off` and `navigation confirmed`. A timeout may mean the client rejected the link. Registration alone does not establish that both hooks installed. Look for an `off` line for ChannelTabs or either `view wrap: chat_pane` target. Switch diagnostics off after testing.

The optional Python 3 helper prints only fixed labels and counts. Use `py -3` in place of `python3` on Windows. The commands below assume the repository root or the extracted bundle.

```sh
python3 scripts/check_channel_tabs.py --sigs tabs-sigs.txt
python3 scripts/check_channel_tabs.py --log "<path to loader.log>" --require-routes
```

The second check expects one mounted launch, the four confirmed tab transitions and a separate observed pane change. It cannot verify the visual layout, test access permissions or prove that the correct message content is on screen. Report only the platform, Phoenix build, fork commit and redacted counts. Keep raw logs, account files and cache databases private.

## Implementation and limits

The [native integration](ARCHITECTURE.md#channeltabs-in-the-chat-pane-p86-fork) pairs a structurally located view render with the outer GPUI render. The borrowed view provides the channel. The completed element is moved into a flexible column once. The existing click router, frame notifications and per-view guards handle interaction. A worker owns account files, read-only SQLite access and navigation. The plugin contributes its switch, translations, settings and channel-menu action through the existing registry. The frozen plugin ABI, WIT and IPC are unchanged.

Navigation hands `discord://-/channels/<server-or-@me>/<channel>` to the current Phoenix executable as one argument. This depends on the client's single-instance forwarding and support for those links. Clicks within 80 ms coalesce. A child process starting alone cannot change the highlighted channel. No REST request, gateway message or typing event is used to infer which pane is visible. The optional typing view supplies missing route metadata only for the same locally rendered channel.

The implementation targets a single main chat pane. It does not manage separate pop-outs, per-tab scroll positions or drafts. Phoenix retains control of those. Paging handles overflow. There is no global keyboard or wheel capture. Stale cache entries can still describe a channel whose permissions changed.

The [BetterDiscord ChannelTabs plugin](https://github.com/samfundev/BetterDiscordStuff/tree/a38bba78ddb961e7f1a8d98a99350dd420175584/src/ChannelTabs) (MIT) and [Equicord's tabs](https://github.com/Equicord/Equicord/tree/5e7e680dd4dbfe865069a322565c50440948539d/src/equicordplugins/channelTabs) (GPL-3.0) informed the interaction design. Public observations of the [pane's channel field](https://github.com/sunbird-tools/sunbird/blob/671c04f22d7e088d0c0765b7223543aa19e35d2d/crates/runtime-desktop/src/sticker.rs#L26-L31) and [client handoff](https://github.com/sunbird-tools/sunbird/blob/671c04f22d7e088d0c0765b7223543aa19e35d2d/crates/plugin-harness/src/live.rs#L585) informed the checks. The implementation uses PhoeCord's own Rust components. No third-party plugin code or assets were copied.
