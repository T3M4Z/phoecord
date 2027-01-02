//! PlatformSpoofer: others see you on another device than the one you are on (task 4.5.8,
//! issue #1506). Off by default. It tells Discord something untrue about your client, at your own
//! risk; nothing promises that Discord accepts it.
//!
//! The client says what it runs on in its identify (`op 2`, `d.properties`: `os`, `browser`,
//! `device`), and the server shows others an icon by that, the one PlatformIndicators draws. While
//! the plugin is on, these three fields of the identify are replaced by what [`PLATFORM`] names,
//! and nothing else in the frame (no token, no `client_build_number`, no presence). With the plugin
//! off the frame is not touched. An identify is sent when the client connects, so a change of the
//! setting or the switch takes hold at the next connect. A resume (`op 6`) carries no properties:
//! the session goes on as it was identified.
//!
//! Settings (`[plugins.platform_spoofer]`): `platform`, `mobile` (the default), `web` or
//! `desktop`. `console` and `vr` are left out until a test account shows that Discord accepts them.
//!
//! `mobile` says Android, not iOS, on purpose: [`crate::iphone::Iphone`] reads `properties.os` to
//! tell a real iPhone, and the plugins that care (FavoriteEmojiFirst, ImageLink, FakeProfileThemes)
//! must not take a PC for one.

use crate::presence::IDENTIFY;
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};

pub const PLUGIN_ID: &str = "platform_spoofer";
/// The setting that names the platform to show.
pub const PLATFORM: &str = "platform";
/// What `platform` is when nobody chose.
pub const DEFAULT: &str = "mobile";

/// The platforms on offer, in the settings' order.
pub const PLATFORMS: [&str; 3] = ["mobile", "web", "desktop"];

/// `platform`'s options, for the settings page.
pub fn options() -> Vec<Val> {
    PLATFORMS.iter().map(|p| Val::Str((*p).into())).collect()
}

/// What goes into `properties`: `os` (`None`: the client's own stays), `browser` and `device`.
fn identity(platform: &str) -> Option<(Option<&'static str>, &'static str, &'static str)> {
    Some(match platform {
        // The Android app's own words.
        "mobile" => (Some("Android"), "Discord Android", "Pixel 7"),
        "web" => (None, "Chrome", ""),
        "desktop" => (None, "Discord Client", ""),
        _ => return None,
    })
}

/// Puts `platform`'s identity into an identify frame. Whether the frame changed. A frame that is
/// not an identify, has no `properties` or names an unknown platform is left alone.
fn spoof(frame: &mut Val, platform: &str) -> bool {
    if frame.get("op").and_then(Val::as_i64) != Some(IDENTIFY) {
        return false;
    }
    let Some((os, browser, device)) = identity(platform) else {
        return false;
    };
    let Some(props) = frame.get_mut("d").and_then(|d| d.get_mut("properties")) else {
        return false;
    };
    let mut changed = false;
    let mut put = |key: &str, value: &str| {
        if props.get(key).and_then(Val::as_str) != Some(value) {
            props.set(key, Val::Str(value.into()));
            changed = true;
        }
    };
    if let Some(os) = os {
        put("os", os);
    }
    put("browser", browser);
    put("device", device);
    changed
}

/// The platform the user chose, `mobile` when nothing is set.
fn chosen(host: &dyn Host) -> String {
    match host.setting(PLATFORM) {
        Some(Val::Str(s)) => s,
        Some(_) => String::new(),
        None => DEFAULT.into(),
    }
}

pub struct PlatformSpoofer {
    manifest: Manifest,
}

impl PlatformSpoofer {
    pub fn new() -> PlatformSpoofer {
        PlatformSpoofer {
            manifest: Manifest::new(
                PLUGIN_ID,
                "PlatformSpoofer",
                env!("CARGO_PKG_VERSION"),
                "Shows others another device than yours (gives Discord false information about your client, at your own risk)",
            ),
        }
    }
}

impl Default for PlatformSpoofer {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for PlatformSpoofer {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        matches!(event, EventKind::Send { op } if *op == IDENTIFY)
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        let Event::Send {
            op: IDENTIFY,
            payload,
        } = event
        else {
            return Verdict::Pass;
        };
        if spoof(payload, &chosen(host)) {
            Verdict::Changed
        } else {
            Verdict::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Cfg, j};
    use phoecord_plugin_runtime::{Chain, Outcome};

    /// An identify as Phoenix on Windows sends it (the fields that matter, and others around).
    const IDENTIFY_FRAME: &str = r#"{"op":2,"d":{"token":"t","properties":{"os":"Windows","browser":"Discord Client","device":"","system_locale":"en-US","client_build_number":1},"compress":false,"presence":{"status":"online","activities":[]}}}"#;

    fn props(frame: &Val) -> (String, String, String) {
        let get = |k: &str| frame.str_at(&["d", "properties", k]).unwrap().to_string();
        (get("os"), get("browser"), get("device"))
    }

    #[test]
    fn mobile_is_android_and_only_the_three_fields_change() {
        let mut f = j(IDENTIFY_FRAME);
        assert!(spoof(&mut f, "mobile"));
        assert_eq!(
            props(&f),
            ("Android".into(), "Discord Android".into(), "Pixel 7".into())
        );
        let mut expected = j(IDENTIFY_FRAME);
        for (k, v) in [
            ("os", "Android"),
            ("browser", "Discord Android"),
            ("device", "Pixel 7"),
        ] {
            expected
                .get_mut("d")
                .and_then(|d| d.get_mut("properties"))
                .unwrap()
                .set(k, Val::Str(v.into()));
        }
        assert_eq!(f, expected, "token, locale, build and presence stay");
    }

    #[test]
    fn web_and_desktop_keep_the_real_os() {
        let mut f = j(IDENTIFY_FRAME);
        assert!(spoof(&mut f, "web"));
        assert_eq!(props(&f), ("Windows".into(), "Chrome".into(), "".into()));
        assert!(spoof(&mut f, "desktop"));
        assert_eq!(
            props(&f),
            ("Windows".into(), "Discord Client".into(), "".into())
        );
        assert!(!spoof(&mut f, "desktop"), "already so: nothing to change");
    }

    #[test]
    fn other_frames_and_unknown_platforms_are_left_alone() {
        for frame in [
            r#"{"op":1,"d":5}"#,
            r#"{"op":6,"d":{"token":"t","session_id":"s","seq":3}}"#,
            r#"{"op":3,"d":{"properties":{"os":"Windows"},"status":"idle"}}"#,
            r#"{"op":2,"d":{"token":"t"}}"#,
        ] {
            let mut f = j(frame);
            assert!(!spoof(&mut f, "mobile"), "{frame}");
            assert_eq!(f, j(frame));
        }
        for platform in ["", "console", "vr", "Mobile"] {
            let mut f = j(IDENTIFY_FRAME);
            assert!(!spoof(&mut f, platform), "{platform}");
            assert_eq!(f, j(IDENTIFY_FRAME));
        }
    }

    #[test]
    fn the_setting_chooses_and_mobile_is_the_default() {
        let p = PlatformSpoofer::new();
        let run = |host: &mut Cfg| {
            let mut f = j(IDENTIFY_FRAME);
            let event = Event::Send {
                op: IDENTIFY,
                payload: &mut f,
            };
            (p.on_event(host, event), props(&f).1)
        };
        assert_eq!(
            run(&mut Cfg::default()),
            (Verdict::Changed, "Discord Android".into())
        );
        let mut web = Cfg::default().with(PLATFORM, Val::Str("web".into()));
        assert_eq!(run(&mut web), (Verdict::Changed, "Chrome".into()));
        // A value that is not a platform leaves the frame as the client made it.
        let mut bad = Cfg::default().with(PLATFORM, Val::Int(3));
        assert_eq!(run(&mut bad), (Verdict::Pass, "Discord Client".into()));
        assert!(p.wants(&EventKind::Send { op: IDENTIFY }));
        assert!(!p.wants(&EventKind::Send { op: 3 }));
        assert!(!p.wants(&EventKind::Dispatch { name: "READY" }));
    }

    #[test]
    fn the_frame_is_untouched_while_the_plugin_is_off() {
        let chain = Chain::new(vec![Box::new(PlatformSpoofer::new())]);
        let mut host = Cfg::default();

        chain.set_enabled(Vec::<String>::new());
        let mut f = j(IDENTIFY_FRAME);
        assert_eq!(chain.send(&mut host, 2, &mut f), Outcome::Untouched);
        assert_eq!(
            f,
            j(IDENTIFY_FRAME),
            "off: byte for byte what the client sent"
        );

        chain.set_enabled([PLUGIN_ID.to_string()]);
        let mut f = j(IDENTIFY_FRAME);
        assert_eq!(chain.send(&mut host, 2, &mut f), Outcome::Changed);
        assert_eq!(props(&f).1, "Discord Android");

        // Switched off again: the next identify is the client's own.
        chain.set_enabled(Vec::<String>::new());
        let mut f = j(IDENTIFY_FRAME);
        assert_eq!(chain.send(&mut host, 2, &mut f), Outcome::Untouched);
        assert_eq!(f, j(IDENTIFY_FRAME));
    }

    #[test]
    fn mobile_is_not_taken_for_an_iphone() {
        let iphone = crate::iphone::Iphone::default();
        let mut f = j(IDENTIFY_FRAME);
        spoof(&mut f, "mobile");
        iphone.see(&Event::Send {
            op: IDENTIFY,
            payload: &mut f,
        });
        assert!(!iphone.is());
    }
}
