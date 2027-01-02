//! The Zygisk module (Magisk, KernelSU and APatch) that loads PhoeCord's `libpcl.so` into Discord
//! on a rooted phone, so Discord's APK stays as the store installed it.
//!
//! In every app's process but Discord's main one it does nothing and is unloaded again. In
//! Discord's, the library is read from the module's folder before the process gives up its rights,
//! and afterwards loaded from memory (a `memfd`), so nothing is written into the app's folders.
//! The loader inside waits by itself for Discord's native library.
//!
//! The interface to Zygisk is the public one of its `zygisk.hpp` (API version 4), written out in
//! Rust.

/// Discord's package, and the only process the module touches: its main one.
const TARGET: &[u8] = b"com.discord";

/// Whether the process about to start is Discord's main one. Both the process's name and the
/// app's data folder have to say so: another app can give a process any name with a dot.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn is_target(process: &[u8], data_dir: &[u8]) -> bool {
    process == TARGET
        && data_dir
            .strip_suffix(TARGET)
            .is_some_and(|parent| parent.ends_with(b"/"))
}

#[cfg(target_os = "android")]
mod zygisk;

#[cfg(test)]
mod tests {
    use super::is_target;

    #[test]
    fn only_discords_main_process() {
        assert!(is_target(b"com.discord", b"/data/user/0/com.discord"));
        assert!(is_target(b"com.discord", b"/data/user/10/com.discord"));
        for (process, data) in [
            (&b"com.discord:remote"[..], &b"/data/user/0/com.discord"[..]),
            (b"com.discord", b"/data/user/0/other.app"),
            (b"com.discord", b"/data/user/0/not.com.discord"),
            (b"com.discord", b""),
            (
                b"dev.phoecord.discord",
                b"/data/user/0/dev.phoecord.discord",
            ),
            (b"other.app", b"/data/user/0/com.discord"),
        ] {
            assert!(!is_target(process, data));
        }
    }
}
