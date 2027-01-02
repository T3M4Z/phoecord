# PhoeCord on NixOS

A Nix flake for x86_64 Linux ([`flake.nix`](../flake.nix), issue #1601).

**Not tried on a real system.** It is built in CI on Ubuntu with Nix, where the command line starts inside its environment (`phoecord --version`). Nobody has yet opened the window, installed or started Discord, or seen the loader work in it on NixOS. If you try it, please say what happened in the issue.

## Run it, install it

Flakes have to be switched on (`experimental-features = nix-command flakes`).

```bash
nix run github:Nanda070/phoecord -- --help          # the command line
nix profile install github:Nanda070/phoecord        # for one user, with menu entries
```

In a system or home configuration:

```nix
# flake.nix of your configuration
inputs.phoecord.url = "github:Nanda070/phoecord";

# a NixOS module (Home Manager: home.packages)
environment.systemPackages = [ inputs.phoecord.packages.${pkgs.system}.default ];
```

The package has `phoecord`, the window (`phoecord-installer`) and two menu entries. Nix builds it from source, so the first build takes a while.

## Discord Phoenix

```bash
phoecord phoenix install                # Discord's own package, into ~/.local/share/phoecord-phoenix
phoecord launch --channel phoenix       # or the menu entry "Discord Phoenix (PhoeCord, Nix)"
```

**Do not use the menu entry "Discord Phoenix (PhoeCord)"** (without "Nix"), which `phoenix install` and the window write into `~/.local/share/applications`: it starts PhoeCord outside its environment, where the downloaded Discord cannot run. It also points into `/nix/store`, at the version that wrote it.

## Why an FHS environment

Discord's Phoenix is built for an ordinary Linux: it asks for `/lib64/ld-linux-x86-64.so.2` and finds its libraries in the usual folders, which NixOS does not have. So `phoecord` and `phoecord-installer` of the package run in an FHS environment (`buildFHSEnv`) with the client's libraries, and the Discord they start stays in it. That holds for the Phoenix PhoeCord downloads and for the one ordinary Discord downloads into `~/.config/discord` (early access). The loader is preloaded as on any Linux.

nixpkgs' own `discord-phoenix` package starts in a sandbox of its own. PhoeCord does not look for it, and starting it through PhoeCord was not tried.

## Updating and removing

PhoeCord in `/nix/store` never replaces itself: like a command line archive or a build from source, it only says that a release is out. Update it through Nix (`nix profile upgrade`, or `nix flake update` for your configuration). Before you remove the package, run `phoecord uninstall`.

## Not in this package

- `.js` plugins: the engine that runs them is not built (it needs the `wasm32-wasip2` target). WASM and built-in plugins are not affected.
- The window's Android page: `libpcl.so` needs the Android NDK.
- aarch64: Discord has no stable Phoenix for it, and the loader is x86_64 only.
