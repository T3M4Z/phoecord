//! Profiles: a second (third, ...) Discord Phoenix beside the first, each with its own account.
//!
//! ```text
//! <PhoeCord data>\profiles\<name>\config.toml   PHOECORD_CONFIG
//! <PhoeCord data>\profiles\<name>\              PHOECORD_DATA
//! <PhoeCord data>\profiles\<name>\phoenix\{local,roaming}
//!                                               LIBDISCORD_DATA_DIR / LIBDISCORD_ROAMING_DIR
//! ```
//!
//! The client keeps its single-instance lock in its data folder, so a client with folders of its
//! own runs beside the others and needs no hook. `phoecord launch --profile <name>` puts
//! [`env_vars`] into its own environment, which the client and every restart of it inherit. What
//! would otherwise be shared by all profiles is told apart by [`current`]: the loader's pipe, the
//! taskbar identity and the proxy certificate (which stays the main one).

use std::path::{Path, PathBuf};

/// The profile this process (and the client it starts) belongs to.
pub const ENV: &str = "PHOECORD_PROFILE";
/// The main `config.toml`, kept while a profile's own is in `PHOECORD_CONFIG`.
pub const ENV_MAIN_CONFIG: &str = "PHOECORD_MAIN_CONFIG";
/// The main data folder, kept while a profile's own is in `PHOECORD_DATA`.
pub const ENV_MAIN_DATA: &str = "PHOECORD_MAIN_DATA";
/// The folder of the profiles, in the main data folder.
pub const DIR: &str = "profiles";
/// The longest name, in characters.
pub const MAX_NAME: usize = 32;

/// Whether `name` can name a profile: a folder, a shortcut and a command line argument. Letters
/// and digits of any language, spaces, `-` and `_`; not starting with `-` or a space, not ending
/// with a space, and no name Windows keeps for a device.
pub fn valid_name(name: &str) -> bool {
    let n = name.chars().count();
    if n == 0 || n > MAX_NAME || name.starts_with(['-', ' ']) || name.ends_with(' ') {
        return false;
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    {
        return false;
    }
    let low = name.to_ascii_lowercase();
    let device = matches!(low.as_str(), "con" | "prn" | "aux" | "nul")
        || ((low.starts_with("com") || low.starts_with("lpt"))
            && low.len() == 4
            && low.ends_with(|c: char| c.is_ascii_digit()));
    !device
}

/// The profile named by the environment; `None` for the main one.
pub fn current() -> Option<String> {
    std::env::var(ENV).ok().filter(|n| valid_name(n))
}

/// The name asked for by `--profile <name>` / `--profile=<name>` among a command line's words,
/// before any `--`.
pub fn from_args(args: &[String]) -> Option<String> {
    let mut words = args.iter().take_while(|a| *a != "--");
    while let Some(a) = words.next() {
        if a == "--profile" {
            return words.next().cloned();
        }
        if let Some(v) = a.strip_prefix("--profile=") {
            return Some(v.to_string());
        }
    }
    None
}

/// Eight hex digits of the name, the same for any case (Windows names do not differ by case):
/// for names that take no spaces or other letters, such as a pipe or an AppUserModel ID.
pub fn tag(name: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.to_lowercase().bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// `pipe` of the current profile; unchanged for the main one.
pub fn own_name(pipe: String) -> String {
    match current() {
        Some(name) => format!("{pipe}-u{}", tag(&name)),
        None => pipe,
    }
}

/// The folder of profile `name` under the main data folder.
pub fn dir(main_data: &Path, name: &str) -> PathBuf {
    main_data.join(DIR).join(name)
}

/// The folder of the profile's Discord data (`local` and `roaming` inside it).
pub fn phoenix_data(main_data: &Path, name: &str) -> PathBuf {
    dir(main_data, name).join("phoenix")
}

/// The variables of a profile's launch, set over the inherited ones.
pub fn env_vars(main_config: &Path, main_data: &Path, name: &str) -> Vec<(&'static str, PathBuf)> {
    let own = dir(main_data, name);
    let phoenix = phoenix_data(main_data, name);
    vec![
        (ENV, PathBuf::from(name)),
        (ENV_MAIN_CONFIG, main_config.to_path_buf()),
        (ENV_MAIN_DATA, main_data.to_path_buf()),
        ("PHOECORD_CONFIG", own.join("config.toml")),
        ("PHOECORD_DATA", own),
        ("LIBDISCORD_DATA_DIR", phoenix.join("local")),
        ("LIBDISCORD_ROAMING_DIR", phoenix.join("roaming")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_folder_safe() {
        for ok in ["alt", "Work 2", "запасной", "a-b_c", "COM10", "console"] {
            assert!(valid_name(ok), "{ok}");
        }
        let long = "a".repeat(MAX_NAME + 1);
        for bad in [
            "", " a", "a ", "-x", "a/b", "a\\b", "..", "a\"b", "a.b", "con", "NUL", "com1", "LPT9",
            &long,
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_name_is_read_from_the_command_line() {
        let v = |a: &[&str]| from_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(v(&["p", "launch", "--profile", "alt"]), Some("alt".into()));
        assert_eq!(v(&["p", "launch", "--profile=a b"]), Some("a b".into()));
        assert_eq!(v(&["p", "launch", "--", "--profile", "x"]), None);
        assert_eq!(v(&["p", "launch"]), None);
    }

    #[test]
    fn a_tag_does_not_differ_by_case_and_differs_by_name() {
        assert_eq!(tag("Alt"), tag("alt"));
        assert_eq!(tag("Запас"), tag("запас"));
        assert_ne!(tag("alt"), tag("work"));
        assert_eq!(tag("alt").len(), 8);
    }

    #[test]
    fn a_profile_has_folders_of_its_own_under_the_main_data() {
        let vars = env_vars(Path::new("m/config.toml"), Path::new("m"), "alt");
        let get = |k: &str| vars.iter().find(|(n, _)| *n == k).unwrap().1.clone();
        let own = Path::new("m").join("profiles").join("alt");
        assert_eq!(get("PHOECORD_DATA"), own);
        assert_eq!(get("PHOECORD_CONFIG"), own.join("config.toml"));
        assert_eq!(
            get("LIBDISCORD_DATA_DIR"),
            own.join("phoenix").join("local")
        );
        assert_eq!(
            get("LIBDISCORD_ROAMING_DIR"),
            own.join("phoenix").join("roaming")
        );
        assert_eq!(get(ENV_MAIN_DATA), Path::new("m"));
    }
}
