//! ChannelTabs keeps its release train separate from the workspace version.
use std::{env, process::Command};
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn main() {
    println!("cargo:rerun-if-changed=channel-tabs.version");
    println!("cargo:rerun-if-env-changed=CHANNEL_TABS_COMMIT");
    for args in [
        &["rev-parse", "--git-path", "HEAD"][..],
        &["symbolic-ref", "-q", "HEAD"],
    ] {
        if let Some(mut path) = git(args) {
            if path.starts_with("refs/") {
                path = git(&["rev-parse", "--git-path", &path]).unwrap_or_default();
            }
            if std::path::Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
    let rev = env::var("CHANNEL_TABS_COMMIT")
        .ok()
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .filter(|s| s.len() >= 12 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|s| format!("g{}", &s[..12]))
        .unwrap_or_else(|| "local".into());
    let version = include_str!("channel-tabs.version").trim();
    println!("cargo:rustc-env=CHANNEL_TABS_BUILD={version}+{rev}");
}
