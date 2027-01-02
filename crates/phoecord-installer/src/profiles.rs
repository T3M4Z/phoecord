//! The files and shortcuts of profiles (`phoecord_core::profile`): a second Discord Phoenix with
//! its own account, plugins and data. A new profile starts signed out; nothing of the main
//! account's is copied, only PhoeCord's own settings and themes.

use crate::ca::create_dir_logged;
use crate::log::{InstallLog, Step};
use crate::shortcut;
use crate::system::{Env, Os, System};
use anyhow::{Context, Result};
use phoecord_core::profile;
use phoecord_loader::taskbar;
use phoecord_proxy::config::Config;
use std::path::{Path, PathBuf};

/// Why a profile could not be made or removed.
#[derive(Debug)]
pub enum ProfileError {
    /// Not a name a profile can have (`profile::valid_name`).
    BadName,
    /// There is one of that name already (in any case).
    Exists,
    /// There is none of that name.
    Missing,
    /// Its folder is in use: its Discord runs.
    Running,
    Other(anyhow::Error),
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProfileError::BadName => f.write_str("not a name a profile can have"),
            ProfileError::Exists => f.write_str("there is a profile of that name already"),
            ProfileError::Missing => f.write_str("there is no profile of that name"),
            ProfileError::Running => f.write_str("the profile's Discord runs"),
            ProfileError::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for ProfileError {}

impl From<anyhow::Error> for ProfileError {
    fn from(e: anyhow::Error) -> Self {
        ProfileError::Other(e)
    }
}

/// The profiles under `main_data`, by name.
pub fn list(main_data: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(main_data.join(profile::DIR)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| profile::valid_name(n) && exists(main_data, n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Whether profile `name` has been made.
pub fn exists(main_data: &Path, name: &str) -> bool {
    profile::valid_name(name) && profile::dir(main_data, name).join("config.toml").is_file()
}

/// Makes profile `name`: its folder, a copy of the main settings with a proxy port of its own, and
/// a copy of the themes.
pub fn create(main_config: &Path, main_data: &Path, name: &str) -> Result<(), ProfileError> {
    if !profile::valid_name(name) {
        return Err(ProfileError::BadName);
    }
    let low = name.to_lowercase();
    if list(main_data).iter().any(|n| n.to_lowercase() == low) {
        return Err(ProfileError::Exists);
    }
    let mut config = if main_config.is_file() {
        Config::load(main_config)?
    } else {
        Config::default()
    };
    config.listen = free_listen(&config.listen, main_data);
    let dir = profile::dir(main_data, name);
    copy_dir(&main_data.join("themes"), &dir.join("themes"))?;
    config.save(&dir.join("config.toml"))?;
    Ok(())
}

/// The main proxy's address with the first port after its own that no profile has.
fn free_listen(main: &str, main_data: &Path) -> String {
    let (host, port) = main
        .rsplit_once(':')
        .and_then(|(h, p)| Some((h, p.parse::<u16>().ok()?)))
        .unwrap_or(("127.0.0.1", 18463));
    let taken: Vec<String> = list(main_data)
        .iter()
        .filter_map(|n| Config::load(&profile::dir(main_data, n).join("config.toml")).ok())
        .map(|c| c.listen)
        .collect();
    (1..=u16::MAX - port)
        .map(|i| format!("{host}:{}", port + i))
        .find(|a| !taken.contains(a))
        .unwrap_or_else(|| format!("{host}:{port}"))
}

/// A profile starts the same Discord the same way as the main one: its `clients`, `[phoenix]` and
/// `[bypass]` are the main config's, its plugins and address its own. `true` when `own` changed.
pub fn sync(main: &Config, own: &mut Config) -> bool {
    let before = toml::to_string(own).ok();
    own.clients = main.clients.clone();
    own.phoenix = main.phoenix.clone();
    own.bypass = main.bypass.clone();
    toml::to_string(own).ok() != before
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry.with_context(|| format!("reading {}", from.display()))?;
        let target = to.join(entry.file_name());
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Removes profile `name` and everything in it, its sign-in data included. A profile whose
/// Discord runs is left whole (Windows does not move a folder with open files).
pub fn remove(main_data: &Path, name: &str) -> Result<(), ProfileError> {
    if !exists(main_data, name) {
        return Err(ProfileError::Missing);
    }
    let dir = profile::dir(main_data, name);
    // A name no profile can have, so a half removed one is never listed.
    let gone = main_data
        .join(profile::DIR)
        .join(format!(".removing-{}", profile::tag(name)));
    let _ = std::fs::remove_dir_all(&gone);
    std::fs::rename(&dir, &gone).map_err(|_| ProfileError::Running)?;
    std::fs::remove_dir_all(&gone).with_context(|| format!("removing {}", gone.display()))?;
    Ok(())
}

/// `Discord (PhoeCord, <name>)`: the shortcut's name, and the name of the taskbar button.
pub fn shortcut_name(name: &str) -> String {
    taskbar::display_name(Some(name))
}

/// Where the profile's shortcut goes; `None` on an OS without shortcuts.
pub fn shortcut_path(env: &Env, name: &str) -> Option<PathBuf> {
    let title = shortcut_name(name);
    match env.os {
        Os::Windows => Some(env.start_menu.join(format!("{title}.lnk"))),
        Os::Linux => Some(env.applications_dir.join(format!("{title}.desktop"))),
        Os::MacOs => Some(shortcut::macos_bundle(env, &title)),
    }
}

/// Makes the profile's shortcut, `phoecord launch --profile <name>`, and logs it, so uninstall
/// removes it. `None` where none is made (portable mode).
pub fn install_shortcut(
    env: &Env,
    sys: &dyn System,
    log: &InstallLog,
    name: &str,
) -> Result<Option<PathBuf>> {
    if env.skip_host_write("shortcuts (Start menu, desktop, .desktop entries)") {
        return Ok(None);
    }
    let Some(file) = shortcut_path(env, name) else {
        return Ok(None);
    };
    let title = shortcut_name(name);
    let args = vec!["launch".to_string(), "--profile".into(), name.to_string()];
    let existed = file.exists();
    if let Some(dir) = file.parent() {
        create_dir_logged(log, dir)?;
    }
    match env.os {
        Os::Windows => {
            sys.shortcut_create(
                &file,
                &env.proxy_exe,
                &format!("launch --profile \"{name}\""),
                &format!("Start {title} through PhoeCord"),
            )?;
            let id = taskbar::app_id(Some(name));
            if let Err(e) = sys.shortcut_brand(&file, Some(&env.proxy_exe), &id) {
                tracing::warn!("{}: taskbar icon not set: {e:#}", file.display());
            }
        }
        Os::Linux => std::fs::write(
            &file,
            shortcut::desktop_entry(&title, &env.proxy_exe, &args, Some("discord")),
        )
        .with_context(|| format!("writing {}", file.display()))?,
        Os::MacOs => shortcut::write_macos_bundle(&file, &env.proxy_exe, &title, &args)?,
    }
    if !existed {
        log.record(Step::File { path: file.clone() })?;
    }
    Ok(Some(file))
}

/// Removes the profile's shortcut, if there is one.
pub fn remove_shortcut(env: &Env, name: &str) -> Result<()> {
    if env.skip_host_write("shortcuts (Start menu, desktop, .desktop entries)") {
        return Ok(());
    }
    let Some(file) = shortcut_path(env, name) else {
        return Ok(());
    };
    let done = if file.is_dir() {
        std::fs::remove_dir_all(&file)
    } else {
        std::fs::remove_file(&file)
    };
    match done {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("removing {}", file.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main_folder() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let config = t.path().join("config.toml");
        Config::default().save(&config).unwrap();
        (t, config)
    }

    #[test]
    fn profiles_get_ports_of_their_own_and_the_themes() {
        let (t, config) = main_folder();
        std::fs::create_dir_all(t.path().join("themes/a")).unwrap();
        std::fs::write(t.path().join("themes/a/theme.json"), "{}").unwrap();
        create(&config, t.path(), "work").unwrap();
        create(&config, t.path(), "alt").unwrap();
        assert_eq!(list(t.path()), ["alt", "work"]);
        let listen = |n: &str| {
            Config::load(&profile::dir(t.path(), n).join("config.toml"))
                .unwrap()
                .listen
        };
        assert_eq!(listen("work"), "127.0.0.1:18464");
        assert_eq!(listen("alt"), "127.0.0.1:18465");
        assert!(
            profile::dir(t.path(), "alt")
                .join("themes/a/theme.json")
                .is_file()
        );
    }

    #[test]
    fn a_name_is_taken_once_and_a_bad_one_never() {
        let (t, config) = main_folder();
        create(&config, t.path(), "Alt").unwrap();
        assert!(matches!(
            create(&config, t.path(), "alt"),
            Err(ProfileError::Exists)
        ));
        assert!(matches!(
            create(&config, t.path(), "../x"),
            Err(ProfileError::BadName)
        ));
    }

    #[test]
    fn a_removed_profile_is_gone_with_its_data() {
        let (t, config) = main_folder();
        create(&config, t.path(), "alt").unwrap();
        let data = profile::phoenix_data(t.path(), "alt").join("local");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("accounts.json"), "{}").unwrap();
        remove(t.path(), "alt").unwrap();
        assert!(list(t.path()).is_empty());
        assert!(!profile::dir(t.path(), "alt").exists());
        assert!(matches!(
            remove(t.path(), "alt"),
            Err(ProfileError::Missing)
        ));
    }

    #[cfg(windows)]
    #[test]
    fn a_profile_with_an_open_file_is_left_whole() {
        let (t, config) = main_folder();
        create(&config, t.path(), "alt").unwrap();
        let file = profile::dir(t.path(), "alt").join("app.lock");
        std::fs::write(&file, "").unwrap();
        let held = std::fs::File::open(&file).unwrap();
        assert!(matches!(
            remove(t.path(), "alt"),
            Err(ProfileError::Running)
        ));
        assert!(exists(t.path(), "alt"));
        drop(held);
        remove(t.path(), "alt").unwrap();
    }

    #[test]
    fn sync_takes_the_client_settings_and_keeps_the_plugins() {
        let mut main = Config::default();
        main.phoenix.no_tray = true;
        let mut own = Config {
            listen: "127.0.0.1:1".into(),
            ..Config::default()
        };
        own.plugins_off = vec!["x".into()];
        assert!(sync(&main, &mut own));
        assert!(own.phoenix.no_tray);
        assert_eq!(own.listen, "127.0.0.1:1");
        assert_eq!(own.plugins_off, ["x"]);
        assert!(!sync(&main, &mut own));
    }
}
