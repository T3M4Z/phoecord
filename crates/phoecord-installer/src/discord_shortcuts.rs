//! Discord's own shortcuts start Discord through PhoeCord (Windows, off by default).
//!
//! Discord's installer makes its own shortcuts: `Discord Inc\Discord.lnk` in the Start menu, one on
//! the desktop, and the pin a user puts on the taskbar. They run Discord's stub with
//! `--processStart Discord.exe` (`<Discord>\Discord.exe` on a Stable that got early access,
//! `Update.exe` on older installs), which starts the client without PhoeCord. Only PhoeCord's own
//! "Discord (PhoeCord)" shortcut started it with PhoeCord.
//!
//! With this option on (the app's Settings, `phoecord shortcuts discord on`):
//!
//! * each of Discord's own shortcuts in those folders ([`folders`]) runs the command of PhoeCord's
//!   own shortcut for that install instead ([`crate::shortcut::target_arguments`]), with the icon,
//!   name, working folder and taskbar id it had, so a pin stays where it was and groups with
//!   Discord's window as before;
//! * what each shortcut ran before is logged first ([`Step::DiscordShortcutRouted`]): turning the
//!   option off, and the uninstall, put it back exactly ([`restore`]). A shortcut Discord has
//!   written again since is Discord's own again and stays as it is;
//! * Discord writes its shortcuts again on its updates: `phoecord run` and `phoecord launch` call
//!   [`enforce`], which routes them again while the option is on.
//!
//! A shortcut is read only when its bytes carry `--processStart` (UTF-16, as the shell writes
//! arguments), so a start with nothing to do costs a few file reads. Reading and writing a
//! shortcut goes through [`System`] (the shell's `IShellLinkW`, saved in place), so tests use the
//! fake one. Linux and macOS: nothing here (their Discord shortcuts are not touched).

use crate::Channel;
use crate::discover::{Client, Source};
use crate::log::{InstallLog, Step};
use crate::shortcut::{self, Target};
use crate::system::{Env, Os, System};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// A file in the data folder: the user turned the option on.
pub const ON_FILE: &str = "route-discord-shortcuts";
/// What Discord's shortcuts pass to its stub.
const PROCESS_START: &str = "--processStart";
/// `SW_SHOWMINNOACTIVE`: PhoeCord's own shortcut starts its console-less launcher minimized, so
/// no window flashes; a routed shortcut does the same.
pub const SHOW_MINIMIZED: i32 = 7;

/// What a `.lnk` runs, as the shell reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The program (`TargetPath`).
    pub target: PathBuf,
    pub args: String,
    /// `path,index`, or empty when the shortcut shows its program's icon.
    pub icon: String,
    /// `SW_*` the program is started with.
    pub show: i32,
}

/// The folders Discord's own shortcuts are in: the Start menu (and its `Discord Inc` folder), the
/// taskbar's pins and the desktop.
#[must_use]
pub fn folders(env: &Env, desktop: Option<&Path>) -> Vec<PathBuf> {
    let mut out = vec![env.start_menu.join("Discord Inc"), env.start_menu.clone()];
    // `%APPDATA%\Microsoft\Windows\Start Menu\Programs` → `%APPDATA%\Microsoft`.
    if let Some(microsoft) = env.start_menu.ancestors().nth(3) {
        out.push(microsoft.join(r"Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    }
    out.extend(desktop.map(Path::to_path_buf));
    out
}

/// Whether the bytes of a `.lnk` may be one of Discord's own: its arguments name
/// `--processStart`. A `false` is certain; a `true` is read properly ([`discord_of`]).
#[must_use]
pub fn may_be_discords(lnk: &[u8]) -> bool {
    let needle: Vec<u8> = PROCESS_START
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    lnk.windows(needle.len()).any(|w| w == needle.as_slice())
}

/// The channel whose install folder is named `name` (`%LOCALAPPDATA%\Discord`, `DiscordPTB`,
/// `DiscordCanary`).
fn channel_of_folder(name: &str) -> Option<Channel> {
    [
        ("Discord", Channel::Stable),
        ("DiscordPTB", Channel::Ptb),
        ("DiscordCanary", Channel::Canary),
    ]
    .into_iter()
    .find(|(n, _)| n.eq_ignore_ascii_case(name))
    .map(|(_, c)| c)
}

/// The install folder and channel a shortcut of Discord's own starts: its program is that
/// folder's `Update.exe` or stub `Discord*.exe`, run with `--processStart`. `None` for anything
/// else (PhoeCord's own shortcuts included).
#[must_use]
pub fn discord_of(link: &Link) -> Option<(PathBuf, Channel)> {
    if !link
        .args
        .split_whitespace()
        .any(|w| w.eq_ignore_ascii_case(PROCESS_START))
    {
        return None;
    }
    let file = link
        .target
        .file_name()?
        .to_string_lossy()
        .to_ascii_lowercase();
    if !(file == "update.exe" || (file.starts_with("discord") && file.ends_with(".exe"))) {
        return None;
    }
    let dir = link.target.parent()?;
    let channel = channel_of_folder(&dir.file_name()?.to_string_lossy())?;
    Some((dir.to_path_buf(), channel))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a.as_os_str()
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(
            b.as_os_str()
                .to_string_lossy()
                .trim_end_matches(['\\', '/']),
        )
}

/// What a routed shortcut of the install in `dir` starts: the install of `channel` whose builds
/// are in `dir` (its Electron `app-x.y.z`, which `launch` follows to Phoenix when Discord is
/// switched to it), else for Stable the early-access Phoenix in it. `None` when PhoeCord does not
/// know that install: the shortcut is left alone.
#[must_use]
pub fn target_for(listed: &[Client], dir: &Path, channel: Channel) -> Option<Target> {
    let in_dir = |c: &&Client| c.root.parent().is_some_and(|p| same_dir(p, dir));
    let client = listed
        .iter()
        .filter(in_dir)
        .find(|c| c.channel == channel && c.source == Source::Native)
        .or_else(|| {
            (channel == Channel::Stable)
                .then(|| {
                    listed
                        .iter()
                        .filter(in_dir)
                        .find(|c| crate::discover::is_early_access(c))
                })
                .flatten()
        })?;
    Some(Target::of(listed, client))
}

fn on_path(env: &Env) -> PathBuf {
    env.data_dir.join(ON_FILE)
}

/// Is the option on?
#[must_use]
pub fn is_on(env: &Env) -> bool {
    env.os == Os::Windows && !env.portable && on_path(env).exists()
}

/// The shortcut a [`Step::DiscordShortcutRouted`] is about, and what it ran before.
#[must_use]
pub fn link_of(step: &Step) -> Option<(&Path, Link)> {
    match step {
        Step::DiscordShortcutRouted {
            path,
            target,
            args,
            icon,
            show,
        } => Some((
            path.as_path(),
            Link {
                target: target.clone(),
                args: args.clone(),
                icon: icon.clone(),
                show: *show,
            },
        )),
        _ => None,
    }
}

/// Logs what `path` ran before it is routed. A shortcut routed before that Discord wrote again
/// changes its line instead of getting a second one.
fn record(log: &InstallLog, path: &Path, was: &Link) -> Result<()> {
    let step = Step::DiscordShortcutRouted {
        path: path.to_path_buf(),
        target: was.target.clone(),
        args: was.args.clone(),
        icon: was.icon.clone(),
        show: was.show,
    };
    let mut entries = log.read()?;
    if let Some(e) = entries
        .iter_mut()
        .find(|e| matches!(&e.step, Step::DiscordShortcutRouted { path: p, .. } if p == path))
    {
        e.step = step;
        return log.rewrite(&entries);
    }
    log.record(step).map(|_| ())
}

/// Routes every shortcut of Discord's own in [`folders`] that PhoeCord knows the install of.
/// Returns the shortcuts changed now.
fn route_all(
    env: &Env,
    sys: &dyn System,
    log: &InstallLog,
    listed: &[Client],
    desktop: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for dir in folders(env, desktop) {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for lnk in read.flatten().map(|e| e.path()) {
            if !lnk
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                || !std::fs::read(&lnk).is_ok_and(|b| may_be_discords(&b))
            {
                continue;
            }
            let link = match sys.shortcut_read(&lnk) {
                Ok(l) => l,
                Err(e) => {
                    tracing::warn!("{}: not read: {e:#}", lnk.display());
                    continue;
                }
            };
            let Some(t) = discord_of(&link).and_then(|(d, c)| target_for(listed, &d, c)) else {
                continue;
            };
            // Log first, so that a crash in between is still undone.
            record(log, &lnk, &link)?;
            // A shortcut without an icon of its own showed its program's.
            let icon = if link.icon.trim_matches(',').trim_end_matches('0').is_empty() {
                format!("{},0", link.target.display())
            } else {
                link.icon.clone()
            };
            let routed = Link {
                target: env.proxy_exe.clone(),
                args: shortcut::target_arguments(&t),
                icon,
                show: SHOW_MINIMIZED,
            };
            match sys.shortcut_write(&lnk, &routed) {
                Ok(()) => changed.push(lnk),
                Err(e) => tracing::warn!("{}: not routed: {e:#}", lnk.display()),
            }
        }
    }
    Ok(changed)
}

/// Turns the option on and routes Discord's shortcuts now; returns the shortcuts changed. Nothing
/// is changed when this is not Windows or a portable run.
pub fn enable(
    env: &Env,
    sys: &dyn System,
    log: &InstallLog,
    listed: &[Client],
    desktop: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    if env.os != Os::Windows || env.skip_host_write("Discord's own shortcuts") {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(&env.data_dir)?;
    std::fs::write(on_path(env), b"")?;
    route_all(env, sys, log, listed, desktop)
}

/// On `run` and `launch`: routes the shortcuts Discord wrote again. Nothing while the option is
/// off. Returns the shortcuts changed.
pub fn enforce(
    env: &Env,
    sys: &dyn System,
    listed: &[Client],
    desktop: Option<&Path>,
) -> Result<Vec<PathBuf>> {
    if !is_on(env) {
        return Ok(Vec::new());
    }
    route_all(
        env,
        sys,
        &InstallLog::in_dir(&env.data_dir),
        listed,
        desktop,
    )
}

/// Puts one routed shortcut back: only while it still starts PhoeCord, so one Discord wrote again
/// (or the user changed) is left as it is. A shortcut that is gone counts as done.
pub(crate) fn restore_one(env: &Env, sys: &dyn System, path: &Path, was: &Link) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let now = sys.shortcut_read(path)?;
    let ours = now
        .target
        .as_os_str()
        .eq_ignore_ascii_case(env.proxy_exe.as_os_str());
    if ours {
        sys.shortcut_write(path, was)?;
    }
    Ok(())
}

/// Turns the option off: every routed shortcut back as it was, their lines out of the log.
pub fn disable(env: &Env, sys: &dyn System, log: &InstallLog) -> Result<()> {
    if env.os != Os::Windows || env.skip_host_write("Discord's own shortcuts") {
        return Ok(());
    }
    if let Err(e) = std::fs::remove_file(on_path(env))
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(e.into());
    }
    let entries = log.read()?;
    let mut keep = Vec::new();
    let mut failed = false;
    for e in entries {
        let Some((path, was)) = link_of(&e.step) else {
            keep.push(e);
            continue;
        };
        if let Err(err) = restore_one(env, sys, path, &was) {
            tracing::warn!("{}: not put back: {err:#}", path.display());
            failed = true;
            keep.push(e);
        }
    }
    log.rewrite(&keep)?;
    if failed {
        anyhow::bail!("could not put every Discord shortcut back; try again");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::fake::{FakeSystem, env};

    fn link(target: &Path, args: &str, icon: &str) -> Link {
        Link {
            target: target.to_path_buf(),
            args: args.into(),
            icon: icon.into(),
            show: 1,
        }
    }

    // Windows paths: `Path` splits them only on Windows.
    #[cfg(windows)]
    #[test]
    fn only_discords_own_stub_shortcuts_are_taken() {
        let stub = Path::new(r"C:\Users\u\AppData\Local\Discord\Discord.exe");
        let got = discord_of(&link(stub, "--processStart Discord.exe", "")).unwrap();
        assert_eq!(
            got,
            (
                PathBuf::from(r"C:\Users\u\AppData\Local\Discord"),
                Channel::Stable
            )
        );
        let update = Path::new(r"C:\Users\u\AppData\Local\DiscordCanary\Update.exe");
        assert_eq!(
            discord_of(&link(update, "--processStart DiscordCanary.exe", "")).map(|(_, c)| c),
            Some(Channel::Canary)
        );
        let ours = Path::new(r"C:\Users\u\AppData\Local\PhoeCord\phoecord.exe");
        assert_eq!(discord_of(&link(ours, "launch --channel stable", "")), None);
        assert_eq!(discord_of(&link(stub, "", "")), None, "no --processStart");
        let dev = Path::new(r"C:\Users\u\AppData\Local\DiscordDevelopment\Update.exe");
        assert_eq!(
            discord_of(&link(dev, "--processStart DiscordDevelopment.exe", "")),
            None
        );
        let other = Path::new(r"C:\Users\u\AppData\Local\Discord\Other.exe");
        assert_eq!(
            discord_of(&link(other, "--processStart Discord.exe", "")),
            None
        );
    }

    #[test]
    fn the_bytes_check_finds_the_utf16_argument() {
        let bytes: Vec<u8> = "x --processStart Discord.exe"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(may_be_discords(&bytes));
        assert!(
            !may_be_discords(b"--processStart"),
            "ASCII is not what the shell writes"
        );
    }

    /// A Stable install that got early access, its Start menu shortcut and a taskbar pin.
    fn setup() -> (
        tempfile::TempDir,
        Env,
        FakeSystem,
        InstallLog,
        Vec<Client>,
        [PathBuf; 3],
        Link,
    ) {
        let t = tempfile::tempdir().unwrap();
        let e = env(Os::Windows, t.path());
        std::fs::create_dir_all(&e.data_dir).unwrap();
        let discord = t.path().join("local/Discord");
        let listed = vec![Client {
            channel: Channel::Stable,
            source: Source::Native,
            root: discord.join("app-1.0.9275"),
            exe: discord.join("app-1.0.9275/Discord.exe"),
            version: None,
        }];
        let sys = FakeSystem::default();
        let own = link(
            &discord.join("Discord.exe"),
            "--processStart Discord.exe",
            &format!("{},0", discord.join("app.ico").display()),
        );
        let start = e.start_menu.join("Discord Inc/Discord.lnk");
        let pin = folders(&e, None)[2].join("Discord.lnk");
        let other = e.start_menu.join("Steam.lnk");
        sys.put_link(&start, own.clone());
        sys.put_link(
            &pin,
            Link {
                icon: String::new(),
                ..own.clone()
            },
        );
        sys.put_link(&other, link(Path::new(r"C:\Steam\steam.exe"), "", ""));
        let log = InstallLog::in_dir(&e.data_dir);
        (t, e, sys, log, listed, [start, pin, other], own)
    }

    #[test]
    fn discords_shortcuts_start_phoecord_and_go_back_exactly() {
        let (_t, e, sys, log, listed, [start, pin, other], own) = setup();
        assert_eq!(enable(&e, &sys, &log, &listed, None).unwrap().len(), 2);
        assert!(is_on(&e));
        for lnk in [&start, &pin] {
            let now = sys.link(lnk).unwrap();
            assert_eq!(now.target, e.proxy_exe);
            assert_eq!(now.args, "launch --channel stable");
            assert_eq!(now.show, SHOW_MINIMIZED);
        }
        assert_eq!(
            sys.link(&start).unwrap().icon,
            own.icon,
            "its own icon stays"
        );
        assert_eq!(
            sys.link(&pin).unwrap().icon,
            format!("{},0", own.target.display()),
            "one without an icon keeps showing Discord's"
        );
        assert_eq!(
            sys.link(&other).unwrap().target,
            Path::new(r"C:\Steam\steam.exe")
        );
        // Nothing left to do: no shortcut is read again.
        let reads = |s: &FakeSystem| {
            s.calls()
                .iter()
                .filter(|c| c.starts_with("shortcut_read"))
                .count()
        };
        let before = reads(&sys);
        assert!(enforce(&e, &sys, &listed, None).unwrap().is_empty());
        assert_eq!(reads(&sys), before);
        // Discord's update wrote its Start menu shortcut again: routed again, logged once.
        sys.put_link(&start, own.clone());
        assert_eq!(
            enforce(&e, &sys, &listed, None).unwrap(),
            std::slice::from_ref(&start)
        );
        let steps = |l: &InstallLog| {
            l.read()
                .unwrap()
                .iter()
                .filter(|x| link_of(&x.step).is_some())
                .count()
        };
        assert_eq!(steps(&log), 2);
        disable(&e, &sys, &log).unwrap();
        assert!(!is_on(&e));
        assert_eq!(sys.link(&start).unwrap(), own);
        assert_eq!(
            sys.link(&pin).unwrap(),
            Link {
                icon: String::new(),
                ..own
            }
        );
        assert_eq!(steps(&log), 0);
        assert!(
            enforce(&e, &sys, &listed, None).unwrap().is_empty(),
            "off now"
        );
    }

    #[test]
    fn a_shortcut_changed_since_is_left_alone_and_uninstall_puts_the_rest_back() {
        let (_t, e, sys, log, listed, [start, pin, _], own) = setup();
        enable(&e, &sys, &log, &listed, None).unwrap();
        let mine = link(Path::new(r"C:\Tools\discord-wrapper.exe"), "", "");
        sys.put_link(&pin, mine.clone());
        let report = crate::uninstall::uninstall_all(&e, &sys).unwrap();
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(sys.link(&start).unwrap(), own);
        assert_eq!(sys.link(&pin).unwrap(), mine);
        assert!(!is_on(&e));
    }

    #[test]
    fn an_install_phoecord_does_not_know_is_left_alone() {
        let (_t, e, sys, log, _listed, [start, ..], own) = setup();
        enable(&e, &sys, &log, &[], None).unwrap();
        assert_eq!(sys.link(&start).unwrap(), own);
        assert!(log.read().unwrap().is_empty());
    }
}
