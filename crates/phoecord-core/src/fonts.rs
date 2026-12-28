//! Plain font payloads for [`crate::Host::apply_fonts`].

/// One SFNT (`.ttf` or `.otf`) file inside a [`FontPack`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// `family` is the verified SFNT family name.
/// Empty `files` loads cached files for `slug`; non-empty `files` validates and writes the cache first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPack {
    pub family: String,
    pub slug: String,
    pub files: Vec<FontFile>,
}

/// Setting a slot to `None` clears it back to the active theme's font.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontUpdate {
    pub main: Option<FontPack>,
    pub mono: Option<FontPack>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Host, Val};

    // Implements only required Host methods to exercise default trait behavior.
    struct BareHost;

    impl Host for BareHost {
        fn setting(&self, _: &str) -> Option<Val> {
            None
        }
        fn kv_get(&self, _: &str) -> Option<Val> {
            None
        }
        fn kv_set(&mut self, _: &str, _: Val) {}
        fn self_id(&self) -> Option<u64> {
            None
        }
        fn notify(&mut self, _: &str, _: &str) {}
        fn log(&mut self, _: &str) {}
        fn emit_send(&mut self, _: i64, _: Val) {}
        fn guild_emojis(&self, _: u64) -> Vec<u64> {
            Vec::new()
        }
        fn channel_guild(&self, _: u64) -> Option<u64> {
            None
        }
    }

    #[test]
    fn default_host_reports_no_cache_and_refuses_apply() {
        let mut host = BareHost;
        assert!(!host.font_cache_has("inter-reg-v1"));
        assert_eq!(
            host.apply_fonts(FontUpdate::default()),
            Err("Host::apply_fonts is not supported by this host".into())
        );
    }

    #[test]
    fn font_update_default_clears_both_slots() {
        let update = FontUpdate::default();
        assert_eq!(update.main, None);
        assert_eq!(update.mono, None);
    }
}
