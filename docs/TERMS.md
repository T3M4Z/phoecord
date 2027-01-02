# PhoeCord terms of use

Version: 3

Please read this before you install PhoeCord. It is short. You must accept it once; if it changes, you will be asked again.

## 1. What PhoeCord is

PhoeCord is an unofficial, open-source modification for the Discord client. It is **not affiliated with, endorsed by or supported by Discord Inc.** "Discord" is a trademark of its owner.

## 2. It breaks Discord's rules, and your account is at risk

Modifying the Discord client is against Discord's Terms of Service. Discord may limit, suspend or ban an account that uses a client modification. **You accept that risk.** Plugins that do many actions at once (mass delete, mass send, mass join and the like) make it higher. Nobody on the PhoeCord team can restore a banned account.

## 3. No warranty, no liability

PhoeCord is provided "as is". The developers are not liable for any loss or damage from using it. The exact wording is in sections 15 and 16 of the GPL-3.0-or-later in the [`LICENSE`](https://github.com/Nanda070/phoecord/blob/main/LICENSE) file.

## 4. What PhoeCord does on your computer

- It creates a **local certificate authority (CA)** that exists only on your computer. It can sign certificates only for `discord.com`, `discordapp.com`, `discord.gg` and their subdomains.
- It **adds that CA to your trust store**.
- It runs a **local proxy on `127.0.0.1`** that reads Discord API and Gateway traffic on this machine only. Other traffic is passed through untouched.
- It can **start at startup**, if you leave that on.
- It **updates itself**, if you leave that on. At most once an hour it contacts `api.github.com` and GitHub's download servers, or PhoeCord's own site `phoecord.dev` when GitHub can't be reached (GitHub, which also hosts the site, sees your IP address; nothing about you or your Discord account is sent) and downloads the installer for this system, `SHA256SUMS` and `SHA256SUMS.minisig`. It installs only if `SHA256SUMS` is signed with the owner's offline minisign key (the public key is built into PhoeCord) for that same version and the installer's SHA-256 matches; otherwise nothing is installed. The update is installed when you start Discord with PhoeCord's shortcut while no Discord is open, when the PhoeCord window or its background proxy starts, or in the background once Discord is closed, never in the middle of a session; on Linux the window asks for your password. Turn it off in Settings in the window or with `[update] auto = false` in `config.toml`; `phoecord upgrade` checks by hand. CLI archives and source builds are never updated automatically.
- There is **no telemetry**. PhoeCord has no account and collects nothing about you for its developers.
- It **contacts other sites**, and each of them sees your IP address. None of them gets your Discord token. On its own PhoeCord asks GitHub for the lists of PhoeCord badges and banners (once an hour while the plugins GlobalBadges and USRBG are on, and they are on by default; the banners you see come from there too) and for the plugin catalog when you open the Plugins page, and, while **Update plugins automatically** is on, for signed plugin data and for updates of installed catalog plugins (at start and every few hours), Discord for new builds of Phoenix, and the site of a theme or an icon pack you installed for its updates and pictures. A list of plugins you added yourself is read from its own site.
- **Some plugins send data to other services** while they are on: Translate sends the text it translates to Google, GrammarCheck the text you ask it to check to LanguageTool, FileUpload a file you pick to the file host you chose, only after you said yes, others ask with the IDs of the people you see. These plugins are off until you turn them on. All of them, and what each one sends, are listed on the [privacy page](https://phoecord.dev/wiki/privacy).
- The **bypass for blocked networks** is off until you turn it on. It then checks Discord's hosts and a few others, and may ask Cloudflare, Google or AdGuard for Discord's addresses. Flow, a separate download for it, installs a Windows service and a driver, and asks you first.

To remove all of it, run `phoecord uninstall`. It undoes everything `phoecord setup` did.

## 5. Plugins from other people

Installing a third-party plugin is your choice and your responsibility. WASM plugins run in a sandbox and have only the rights they show. So do plugins in a single `.js` file. PhoeCord loads no other kind of plugin from outside. A plugin can still misuse a right you gave it, so install plugins only from people you trust. A green tick in the catalog means that we read the code of that version, not a guarantee.

## 6. Unsigned releases

Releases are not code-signed (the binaries have no publisher certificate), so your system may warn you when you run them. Check the file against `SHA256SUMS` from the release page, and `SHA256SUMS` itself with `minisign -Vm SHA256SUMS -p update-key-2.pub` (the owner's public key, `crates/phoecord-installer/update-key-2.pub`; for 0.10.4 and older, `update-key.pub`). Since 1.6.12 the `.rpm` for Linux also has an OpenPGP signature.

## 7. Where to report

- Any problem, bug or question: [GitHub Issues](https://github.com/Nanda070/phoecord/issues).
- A leak of personal data or secrets, or a vulnerability: **privately** to `nandak070` on Discord, as described in [`SECURITY.md`](https://github.com/Nanda070/phoecord/blob/main/SECURITY.md). Never in a public issue.

## 8. Changes

These terms can change. Every version has a number. When the number goes up, PhoeCord shows the terms again and you must accept them again.
