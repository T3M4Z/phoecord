# ChannelTabs on current PhoeCord

This integration branch starts at upstream PhoeCord [v1.6.7](https://github.com/Nanda070/phoecord/releases/tag/v1.6.7). The upstream `channel_tabs` plugin enables Phoenix's own channel tabs and draws a separate bookmark bar. Its plugin ID stays `channel_tabs`.

Windows builds of this branch use the upstream installer workflow. Before each build, CI resolves the latest stable release from `Nanda070/phoecord` and checks that its release commit is an ancestor of the build. When a new release is available, update the integration branch to that tag and run the checks with the integration changes in place. The build runs the ChannelTabs and bookmark bar tests before packaging.

The [RC18 acceptance record](https://github.com/T3M4Z/phoecord/blob/feat/channel-tabs-rc18/docs/channel-tabs-rc18/INTEGRATION-RU.md) covers the separate tab strip on PhoeCord 1.4.0. Its final v9 report showed both menu entries and a failed Ctrl-click. The native tabs and their row clicks use Phoenix's implementation.
