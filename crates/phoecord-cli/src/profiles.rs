//! `phoecord launch --profile <name>` and `phoecord profiles`: a second Discord Phoenix with its
//! own account (`phoecord_core::profile`).

use anyhow::{Context, Result, bail};
use phoecord_core::profile;
use phoecord_i18n::{Args, Localizer};
use phoecord_installer::log::InstallLog;
use phoecord_installer::profiles::{self, ProfileError};
use phoecord_installer::system::{Env, RealSystem};
use phoecord_proxy::config::{Config, Paths};
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;

fn tf(l: &Localizer, key: &str, vars: &[(&str, &str)]) -> String {
    let mut a = Args::new();
    for (k, v) in vars {
        a.set(*k, v.to_string());
    }
    l.t_args(key, &a)
}

/// The main config and data folder, also from inside a profile.
pub fn main_paths() -> Paths {
    match (
        std::env::var_os(profile::ENV_MAIN_CONFIG),
        std::env::var_os(profile::ENV_MAIN_DATA),
    ) {
        (Some(config), Some(data)) => Paths {
            config: PathBuf::from(config),
            data: PathBuf::from(data),
        },
        _ => Paths::resolve(),
    }
}

/// Puts this process into the profile its command line asks for (`launch --profile`), or, for
/// the restart a profile's client asked for (`--after-exit`), into the one it came from. Any other
/// command that inherited a profile's variables (started from inside its Discord) gets the main
/// folders back. A profile that does not exist is left alone; `launch` says so.
///
/// Called first in `main`: it changes this process's environment, which the client inherits.
pub fn enter(args: &[String]) {
    let asked = profile::from_args(args);
    let inherited = std::env::var_os(profile::ENV).is_some();
    let restarting = args.iter().any(|a| a == "--after-exit");
    let name = asked.or_else(|| restarting.then(profile::current).flatten());
    if name.is_none() && !inherited {
        return;
    }
    let main = main_paths();
    let name = name.filter(|n| {
        phoecord_core::portable::current().is_none() && profiles::exists(&main.data, n)
    });
    // SAFETY: the first thing `main` does, before any thread of this process is started.
    unsafe {
        match name {
            Some(name) => {
                for (var, value) in profile::env_vars(&main.config, &main.data, &name) {
                    std::env::set_var(var, value);
                }
            }
            None if inherited => {
                std::env::set_var("PHOECORD_CONFIG", &main.config);
                std::env::set_var("PHOECORD_DATA", &main.data);
                for var in [
                    profile::ENV,
                    profile::ENV_MAIN_CONFIG,
                    profile::ENV_MAIN_DATA,
                    "LIBDISCORD_DATA_DIR",
                    "LIBDISCORD_ROAMING_DIR",
                ] {
                    std::env::remove_var(var);
                }
            }
            None => {}
        }
    }
}

/// `launch --profile <name>`: the profile must be the one this process entered ([`enter`]).
pub fn check_entered(name: &str, l: &Localizer) -> Result<()> {
    if phoecord_core::portable::current().is_some() {
        bail!(l.t("cli-profile-portable"));
    }
    if profile::current().as_deref() != Some(name) {
        bail!(tf(l, "cli-profile-missing", &[("name", name)]));
    }
    Ok(())
}

/// The folder of the profile's Discord data, when this process is in a profile.
pub fn phoenix_data() -> Option<PathBuf> {
    let name = profile::current()?;
    Some(profile::phoenix_data(&main_paths().data, &name))
}

/// The config a profile's launch runs with: its own, with the client settings of the main one.
pub fn config(paths: &Paths) -> Result<Config> {
    let mut own = Config::load(&paths.config)?;
    let main = main_paths().config;
    if main.is_file() && profiles::sync(&Config::load(&main)?, &mut own) {
        own.save(&paths.config)?;
    }
    Ok(own)
}

fn failed(e: ProfileError, name: &str, l: &Localizer) -> anyhow::Error {
    let key = match e {
        ProfileError::BadName => "cli-profile-bad-name",
        ProfileError::Exists => "cli-profile-exists",
        ProfileError::Missing => "cli-profile-missing",
        ProfileError::Running => "cli-profile-running",
        ProfileError::Other(e) => return e,
    };
    anyhow::anyhow!(tf(l, key, &[("name", name)]))
}

/// The installer's environment for shortcuts: the main data folder's.
fn env() -> Result<Env> {
    let mut env = Env::system()?;
    env.data_dir = main_paths().data;
    Ok(env)
}

pub fn list(l: &Localizer) -> Result<()> {
    let names = profiles::list(&main_paths().data);
    if names.is_empty() {
        println!("{}", l.t("cli-profile-none"));
    }
    for name in names {
        println!("{name}");
    }
    Ok(())
}

pub fn add(name: &str, l: &Localizer) -> Result<()> {
    if phoecord_core::portable::current().is_some() {
        bail!(l.t("cli-profile-portable"));
    }
    let main = main_paths();
    profiles::create(&main.config, &main.data, name).map_err(|e| failed(e, name, l))?;
    println!("{}", tf(l, "cli-profile-added", &[("name", name)]));
    let env = env()?;
    let log = InstallLog::in_dir(&env.data_dir);
    let made = profiles::install_shortcut(&env, &RealSystem, &log, name)
        .with_context(|| tf(l, "cli-profile-no-shortcut", &[("name", name)]))?;
    if let Some(path) = made {
        println!(
            "{}",
            tf(
                l,
                "cli-profile-shortcut",
                &[("path", &path.display().to_string())]
            )
        );
    }
    Ok(())
}

pub fn remove(name: &str, yes: bool, l: &Localizer) -> Result<()> {
    let data = main_paths().data;
    if !profiles::exists(&data, name) {
        return Err(failed(ProfileError::Missing, name, l));
    }
    if !yes {
        if !std::io::stdin().is_terminal() {
            bail!(l.t("cli-profile-needs-yes"));
        }
        print!("{} [y/N] ", tf(l, "cli-profile-confirm", &[("name", name)]));
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line)?;
        if !matches!(
            line.trim().to_lowercase().as_str(),
            "y" | "yes" | "д" | "да" | "t" | "tak"
        ) {
            println!("{}", l.t("cli-profile-kept"));
            return Ok(());
        }
    }
    profiles::remove(&data, name).map_err(|e| failed(e, name, l))?;
    profiles::remove_shortcut(&env()?, name)?;
    println!("{}", tf(l, "cli-profile-removed", &[("name", name)]));
    Ok(())
}
