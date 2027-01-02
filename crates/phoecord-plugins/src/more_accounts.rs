//! MoreAccounts: more than five accounts in the account switcher.
//!
//! Phoenix keeps at most five saved accounts: after each sign-in it cuts its list of saved
//! accounts at five and forgets the rest, the first start imports five accounts of the old
//! desktop app, and the "Manage Accounts" window says five in its notice. The loader rewrites
//! those counts in the client's code, every one of them or none, found by the structural locators
//! (`phoecord_sigs::locate::more_accounts`, `phoecord_loader::hooks::tweaks`); this plugin is the
//! switch and its setting, and reacts to no traffic. No sign-in or token is read or written by
//! PhoeCord: only the counts change.
//!
//! Settings (`[plugins.more_accounts]`, off by default): `maxAccounts` (`10`), 5 to 20; a value
//! outside is clamped. Read when the client starts: a change needs a client restart. With the
//! plugin off again, or on a build where a site is not found, the client is back at five: the
//! next sign-in keeps the first five accounts of the list and signs the others out.

use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Verdict};

pub const PLUGIN_ID: &str = "more_accounts";

pub struct MoreAccounts {
    manifest: Manifest,
}

impl MoreAccounts {
    pub fn new() -> MoreAccounts {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "MoreAccounts",
            env!("CARGO_PKG_VERSION"),
            "More than five accounts in the account switcher",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        MoreAccounts { manifest: m }
    }
}

impl Default for MoreAccounts {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MoreAccounts {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The loader patches the client; nothing in the traffic changes.
    fn wants(&self, _: &EventKind) -> bool {
        false
    }

    fn on_event(&self, _: &mut dyn Host, _: Event<'_>) -> Verdict {
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_switch_only() {
        let p = MoreAccounts::new();
        assert_eq!(p.manifest().id, PLUGIN_ID);
        assert!(!p.wants(&EventKind::Dispatch { name: "READY" }));
    }
}
