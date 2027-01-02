# PhoeCord on NixOS (x86_64-linux). What it does and what was not tried: docs/NIXOS.md.
{
  description = "PhoeCord: a native mod loader for Discord";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      inherit (pkgs) lib;
      version = (lib.importTOML ./Cargo.toml).workspace.package.version;
      meta = {
        description = "Native mod loader for Discord";
        homepage = "https://phoecord.dev";
        license = lib.licenses.gpl3Plus;
        platforms = [ system ];
        mainProgram = "phoecord";
      };

      # The window, the command line and the loader, as the .deb and .rpm ship them.
      unwrapped = pkgs.rustPlatform.buildRustPackage {
        pname = "phoecord-unwrapped";
        inherit version meta;
        src = self;
        cargoLock.lockFile = ./Cargo.lock;
        cargoBuildFlags = [
          "-p"
          "phoecord-installer-gui"
          "-p"
          "phoecord-cli"
          "-p"
          "phoecord-loader"
        ];
        nativeBuildInputs = [ pkgs.pkg-config ];
        buildInputs = [ pkgs.alsa-lib ];
        # nixpkgs asks these crates for the system's libraries; the releases build their own
        # copies in, and the loader is preloaded into Discord, so this does too.
        preBuild = ''
          unset ZSTD_SYS_USE_PKG_CONFIG AWS_LC_SYS_USE_SYSTEM LIBSQLITE3_SYS_USE_PKG_CONFIG LIBZ_SYS_STATIC
        '';
        # The tests run in ci.yml.
        doCheck = false;
        # Where `phoecord` looks for the loader from bin/ (`loader::PACKAGED_SO_DIR`).
        postInstall = ''
          mkdir -p $out/lib/phoecord-installer
          mv $out/lib/libphoecord_loader.so $out/lib/phoecord-installer/
        '';
        doInstallCheck = true;
        installCheckPhase = ''
          $out/bin/phoecord --version
          # ld.so only prints when it cannot preload the loader; it exits 0 either way.
          said=$(LD_PRELOAD=$out/lib/phoecord-installer/libphoecord_loader.so ${pkgs.coreutils}/bin/true 2>&1)
          test -z "$said" || { echo "$said"; exit 1; }
        '';
      };

      # Discord's Phoenix, as PhoeCord or Discord downloads it, is built for an ordinary Linux
      # (/lib64/ld-linux-x86-64.so.2), so PhoeCord runs in an FHS environment and the client it
      # starts inherits it. The libraries follow nixpkgs' discord-phoenix package.
      runtime =
        p: with p; [
          # Linked by the client and its web view
          alsa-lib
          at-spi2-core
          cairo
          cups.lib
          dbus.lib
          expat
          libgbm
          libx11
          libxcomposite
          libxdamage
          libxext
          libxfixes
          libxkbcommon
          libxrandr
          nspr
          nss
          pango
          stdenv.cc.cc.lib
          systemdLibs
          # Opened at run time, by the client and by PhoeCord's window
          curl.out
          fontconfig
          gdk-pixbuf
          glib
          gst_all_1.gstreamer
          gst_all_1.gst-plugins-base
          gst_all_1.gst-plugins-bad
          gst_all_1.gst-plugins-good
          gst_all_1.gst-libav
          glib-networking
          gsettings-desktop-schemas
          gtk3
          krb5.lib
          libglvnd
          libpulseaudio
          libva
          libxcb
          libxcursor
          libxi
          mesa
          pciutils
          pipewire
          shared-mime-info
          speechd-minimal
          tzdata
          vulkan-loader
          wayland
          xkeyboard-config
          # Programs PhoeCord and the client start
          nss.tools
          wl-clipboard
          xclip
          xdg-utils
          zenity
        ];

      inFhs =
        program:
        pkgs.buildFHSEnv {
          pname = program;
          inherit version meta;
          targetPkgs = runtime;
          runScript = "${unwrapped}/bin/${program}";
          # Discord restarts itself through a new process that has to outlive the first one.
          dieWithParent = false;
        };

      phoecord = pkgs.symlinkJoin {
        pname = "phoecord";
        inherit version meta;
        paths = [
          (inFhs "phoecord")
          (inFhs "phoecord-installer")
        ];
        postBuild = ''
          apps=$out/share/applications
          mkdir -p $apps $out/share/icons/hicolor/256x256/apps $out/share/licenses/phoecord
          assets=${self}/crates/phoecord-installer-gui/assets
          cp $assets/linux/phoecord-installer.desktop $apps/
          cp $assets/icon/icon-256.png $out/share/icons/hicolor/256x256/apps/phoecord-installer.png
          cp -r ${self}/LICENSE ${self}/NOTICE ${self}/LICENSES $out/share/licenses/phoecord/
          # Discord Phoenix through PhoeCord, inside the FHS environment.
          cat > $apps/phoecord-discord-phoenix.desktop <<EOF
          [Desktop Entry]
          Type=Application
          Name=Discord Phoenix (PhoeCord, Nix)
          Exec=phoecord launch --channel phoenix
          Icon=phoecord-installer
          Terminal=false
          Categories=Network;InstantMessaging;
          EOF
        '';
      };
    in
    {
      packages.${system} = {
        default = phoecord;
        inherit phoecord;
      };
      checks.${system} = { inherit phoecord; };
    };
}
