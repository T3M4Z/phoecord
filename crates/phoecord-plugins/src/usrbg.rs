//! USRBG: user banners without Nitro (Vencord: USRBG, task 3.2.7), from two lists: PhoeCord's own
//! ([`own`]), on from the start, and the USRBG database with `usrbgBanners` on.
//!
//! **PhoeCord's own banners** are those people gave themselves on our Discord server: they send a
//! picture in #banners, somebody of the team looks at it, and the server's bot writes the list and
//! the pictures into the repository `phoecord/phoecord-banners`. Someone on both lists gets this
//! one. With `nitroFirst` (the default) a Nitro banner of their own stands before it, as before a
//! USRBG one: a banner set by hand in Discord shows.
//!
//! Ported from Vencord `src/plugins/usrbg/index.tsx` (GPL-3.0-or-later, Copyright (c) 2023
//! Vendicated and contributors; authors AutumnVN, katlyn, pylix, TheKodeToad). Vencord patches the
//! profile's banner URL in the web client; here the picture URL hook (task 2.3.8,
//! `phoecord-loader` `hooks/cdn.rs`) swaps the URL Phoenix builds for a user's banner, and this
//! plugin tells it which URL through [`PictureOverrides`].
//!
//! **Privacy:** PhoeCord's list is downloaded whole from GitHub every [`own::REFRESH_MS`], and
//! matched here: GitHub sees your IP address, never whose profile you open. With `usrbgBanners` on,
//! PhoeCord also downloads the whole USRBG list,
//! `https://usrbg.is-hardly.online/users` (every user with a USRBG banner), through
//! `Host::fetch_with`: when the gateway connects and again every [`REFRESH_MS`] (after
//! [`RETRY_MS`] when it failed). That server sees your IP address and when you connect; it is never
//! told whose profile you open, since the list is matched locally. The pictures themselves are
//! loaded by the client from the list's `endpoint`. Off by default; who had the plugin on before
//! PhoeCord 1.6.19 keeps it (`Config::load`).
//!
//! On the way in, the answer to `GET /users/{id}/profile` (or `@me`) of a user in the list decides
//! the banner. With Vencord's `nitroFirst` (`true`, the default) a user's own Nitro banner wins and
//! the override is removed; otherwise the USRBG picture is set for that user id. A user with no
//! banner of their own gets a stand-in hash ([`STAND_IN`]) in `user.banner` and
//! `user_profile.banner`, so the client asks for a banner at all; it is an animated one (`a_`), so
//! an animated USRBG banner (a GIF) plays (#987). A user with a Nitro banner of their own keeps
//! its hash (with `nitroFirst` off), so a still Nitro hash still gives a still USRBG picture.
//!
//! Only the banners this plugin set itself are ever changed or removed: one named by hand in
//! `[plugins.picture_hook]` is left alone, and its user gets no stand-in. A user who was given the
//! stand-in and then leaves the list keeps their last override until their profile is opened
//! again (which tells the client they have no banner), because the client keeps the stand-in in
//! its user store and would otherwise ask the Discord CDN for it (what the client does there is on
//! 2.5.1's list).
//!
//! Nothing is downloaded and nothing is edited unless the hook's banner detour reads these
//! overrides ([`PictureOverrides::hooked`] for [`Picture::Banner`]): in this process on an
//! in-process launch, or, on a proxy launch (every launch of Discord 2.0.x), in the loader the
//! proxy pushes them to while it is subscribed (#978). Anywhere else the plugin could show
//! nothing, and the client would load the stand-in from the Discord CDN as a broken picture. The
//! loader subscribes a moment after the client starts, often after `READY`: until it does, the
//! plugin looks again every [`HOOK_WAIT_MS`], at most [`HOOK_WAITS`] times, without the network.
//!
//! **Sending your own** from inside the client: the sidebar page of `usrbg_send`.
//!
//! **Profile backgrounds** come the same way: people send a picture to the bot, which writes
//! `profiles.json` beside `banners.json` ([`own::PROFILES`], the same shape; the picture is
//! `<key>-p-<8 hex digits>.<ext>`). The list is downloaded with the banner list's rhythm, every
//! [`own::REFRESH_MS`], and only while the loader's profile surface can draw it
//! ([`PictureOverrides::hooked`] for [`Picture::Profile`]); a list that is not there is an empty
//! one. It goes whole into [`PictureOverrides`] (keys, not user ids: the list names none), and the
//! loader draws a user's picture behind their whole profile card when it draws the card.
//!
//! Settings (`[plugins.usrbg]`): `usrbgBanners` (`false`): the USRBG list too; `nitroFirst`
//! (`true`): the Nitro banner when a user has both it and a USRBG one; `profileBackgrounds`
//! (`true`): pictures behind whole profile cards.
//! Not ported: `voiceBackground` (USRBG banners behind voice chat tiles) needs a hook on Phoenix's
//! voice tile *(2)*. The hook is installed when the client starts, so switching the plugin on
//! takes a restart of the client, as Vencord's patches do. Needs a live Phoenix run (2.5.1),
//! including whether the client accepts the stand-in hash.

use crate::picture_overrides::{Picture, PictureOverrides, shared_pictures};
use crate::state::Shared;
use crate::usrbg_send;
use phoecord_core::{
    Event, EventKind, Host, HostResponse, Manifest, MenuEntry, MenuKind, Plugin, TIMER_EVENT,
    UiEvent, Val, Verdict,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PLUGIN_ID: &str = "usrbg";
const HOST: &str = "usrbg.is-hardly.online";
/// Vencord's `API_URL`.
pub const API_URL: &str = "https://usrbg.is-hardly.online/users";
/// How often the list is downloaded again.
pub const REFRESH_MS: u64 = 6 * 60 * 60 * 1000;
/// How long after a failed download it is tried again.
pub const RETRY_MS: u64 = 60 * 1000;
/// How long after `READY` the plugin looks again whether a loader's banner detour reads it.
pub const HOOK_WAIT_MS: u64 = 15 * 1000;
/// How many times it looks before it waits for an opened profile instead.
pub const HOOK_WAITS: u32 = 8;
/// How long after its time a download can still be running.
const LOST: Duration = Duration::from_secs(120);
const TAG: &str = "refresh";
const OWN_TAG: &str = "own";
const PROFILE_TAG: &str = "profiles";

/// A user's key in PhoeCord's lists (banners and profile backgrounds), as the bot makes it.
pub fn banner_key(user: u64) -> String {
    own::key(user)
}

/// PhoeCord's own list of banners:
///
/// ```json
/// {"version": 1, "users": {"<sha256 of phoecord-banner:<user id>, 32 hex digits>": "<8 hex digits>.gif"}}
/// ```
///
/// The picture is `<key>-<8 hex digits>.gif`, so a new one has a new address.
mod own {
    use phoecord_core::Val;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;

    pub const HOST: &str = "raw.githubusercontent.com";
    pub const LIST: &str =
        "https://raw.githubusercontent.com/phoecord/phoecord-banners/main/banners.json";
    pub const PICTURES: &str = "https://raw.githubusercontent.com/phoecord/phoecord-banners/main/";
    /// The list of profile backgrounds, in the same shape as [`LIST`].
    pub const PROFILES: &str =
        "https://raw.githubusercontent.com/phoecord/phoecord-banners/main/profiles.json";
    /// How often the list is downloaded again.
    /// Every 5 minutes: GitHub keeps the file 5 minutes in its cache, and the list is small, so a
    /// banner the bot took or took down shows within a few minutes.
    pub const REFRESH_MS: u64 = 5 * 60 * 1000;
    /// How long after a failed download it is tried again.
    pub const RETRY_MS: u64 = 5 * 60 * 1000;

    /// The user's key in the list, as the bot makes it (`bannerKey` in its `src/banners.ts`).
    pub fn key(user: u64) -> String {
        Sha256::digest(format!("phoecord-banner:{user}"))[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Whether `name` is `<8 hex digits>.<png, jpg or gif>`: nothing else becomes part of an address.
    pub fn is_file(name: &str) -> bool {
        name.split_once('.').is_some_and(|(hash, ext)| {
            hash.len() == 8
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && matches!(ext, "png" | "jpg" | "gif")
        })
    }

    /// Key -> file.
    #[derive(Debug)]
    pub struct Banners(pub HashMap<String, String>);

    impl Banners {
        pub fn parse(list: &Val) -> Option<Banners> {
            let Some(Val::Map(users)) = list.get("users") else {
                return None;
            };
            Some(Banners(
                users
                    .iter()
                    .filter_map(|(k, v)| Some((k.as_str()?.to_owned(), v.as_str()?.to_owned())))
                    .filter(|(_, file)| is_file(file))
                    .collect(),
            ))
        }

        pub fn image_url(&self, user: u64) -> Option<String> {
            let key = key(user);
            let file = self.0.get(&key)?;
            Some(format!("{PICTURES}{key}-{file}"))
        }

        /// The list as profile backgrounds: each key with its picture,
        /// `<key>-p-<8 hex digits>.<ext>`.
        pub fn profile_urls(&self) -> Vec<(String, String)> {
            self.0
                .iter()
                .map(|(key, file)| (key.clone(), format!("{PICTURES}{key}-p-{file}")))
                .collect()
        }
    }
}
/// The banner hash given to a user who has none, so the client builds a banner URL for them.
///
/// It starts with `a_`, Discord's mark of an animated picture (#987): the client builds the
/// animated URL of a banner, and hands its picture element an animated source, only for such a
/// hash (`starts_with("a_")` before the second, animated call of the banner builder; read
/// statically on Stable 2.0.101652). With any other hash it asks for the still alone, and a GIF
/// from USRBG shows its first frame. The hook swaps both URLs for the USRBG one; a picture that
/// is not animated shows as before.
pub const STAND_IN: &str = "a_phoecord_usrbg";

/// The downloaded list: Vencord's `UsrbgApiReturn`.
#[derive(Debug, Default, PartialEq, Eq)]
struct List {
    endpoint: String,
    bucket: String,
    prefix: String,
    /// User id -> etag.
    users: HashMap<u64, String>,
}

impl List {
    fn parse(body: &Val) -> Option<List> {
        let text = |key: &str| body.str_at(&[key]).map(str::to_string);
        let users = match body.get("users") {
            Some(Val::Map(m)) => m
                .iter()
                .filter_map(|(k, v)| Some((k.as_str()?.parse().ok()?, v.as_str()?.to_string())))
                .collect(),
            _ => return None,
        };
        Some(List {
            endpoint: text("endpoint")?.trim_end_matches('/').to_string(),
            bucket: text("bucket")?,
            prefix: text("prefix").unwrap_or_default(),
            users,
        })
    }

    /// Vencord's `getImageUrl`: `{endpoint}/{bucket}/{prefix}{userId}?{etag}`.
    fn image_url(&self, user: u64) -> Option<String> {
        let etag = self.users.get(&user)?;
        Some(format!(
            "{}/{}/{}{user}?{etag}",
            self.endpoint, self.bucket, self.prefix
        ))
    }
}

#[derive(Default)]
struct State {
    /// PhoeCord's own list.
    own: Option<own::Banners>,
    /// When its download is due, as `pending` for the other one.
    own_pending: Option<Instant>,
    /// The same for the list of profile backgrounds.
    profiles_pending: Option<Instant>,
    /// How many profile backgrounds the last list had (`None`: none came yet), for the log.
    profiles: Option<usize>,
    /// The banner list's count last said in the log.
    own_count: Option<usize>,
    list: Option<List>,
    /// When the scheduled download is due (cleared when it has finished).
    pending: Option<Instant>,
    /// The users whose banner override this plugin set; any other override is someone else's.
    ours: HashSet<u64>,
    /// The users given the stand-in hash, which the client keeps until their next profile.
    stand_in: HashSet<u64>,
    /// Users whose last profile had a banner of their own (Nitro): with `nitroFirst` it stands
    /// before ours too, also when a new list comes before their next profile.
    nitro: HashSet<u64>,
    /// How many times the plugin looked for the banner detour since `READY`, for each list.
    waits: u32,
    own_waits: u32,
    /// The same for the profile backgrounds and the loader's profile surface.
    profile_waits: u32,
    /// The first banner given was logged (one line for a live check).
    told_first: bool,
}

impl State {
    /// Whether a download is to come or running. One long past its time is lost: the plugin was
    /// off when its timer was due.
    fn busy(&self, tag: &str) -> bool {
        let pending = match tag {
            OWN_TAG => self.own_pending,
            PROFILE_TAG => self.profiles_pending,
            _ => self.pending,
        };
        pending.is_some_and(|due| due + LOST > Instant::now())
    }

    fn set_pending(&mut self, tag: &str, due: Option<Instant>) {
        match tag {
            OWN_TAG => self.own_pending = due,
            PROFILE_TAG => self.profiles_pending = due,
            _ => self.pending = due,
        }
    }

    /// `user`'s banner and whether it is from PhoeCord's own list, which goes first.
    fn pick(&self, user: u64, theirs: bool) -> Option<(String, bool)> {
        if let Some(url) = self.own.as_ref().and_then(|l| l.image_url(user)) {
            return Some((url, true));
        }
        let list = self.list.as_ref().filter(|_| theirs)?;
        Some((list.image_url(user)?, false))
    }

    /// The banners this plugin set follow a new list (a new address, or gone).
    fn follow(&mut self, pictures: &PictureOverrides, theirs: bool, nitro_first: bool) {
        for user in self.ours.iter().copied().collect::<Vec<u64>>() {
            let stand_in = self.stand_in.contains(&user);
            match self.pick(user, theirs) {
                // Without the stand-in the user has a banner of their own.
                Some((url, own))
                    if !nitro_first || stand_in || own && !self.nitro.contains(&user) =>
                {
                    self.set(pictures, user, &url);
                }
                // The client still holds the stand-in: the old override stays until the profile.
                _ if stand_in => {}
                _ => self.remove(pictures, user),
            }
        }
    }

    /// Sets `user`'s override unless one was named by someone else. Whether it is ours now.
    fn set(&mut self, pictures: &PictureOverrides, user: u64, url: &str) -> bool {
        if !self.ours.contains(&user) && pictures.banner(user).is_some() {
            return false;
        }
        if !pictures.set_banner(user, url) {
            return false;
        }
        self.ours.insert(user);
        true
    }

    /// Removes `user`'s override if it is ours; the client no longer holds the stand-in.
    fn remove(&mut self, pictures: &PictureOverrides, user: u64) {
        if self.ours.remove(&user) {
            pictures.remove_banner(user);
        }
        self.stand_in.remove(&user);
    }
}

/// The user of `GET /users/{id or @me}/profile`.
fn profile_user(method: &str, route: &str, me: Option<u64>) -> Option<u64> {
    if method != "GET" {
        return None;
    }
    let id = route
        .trim_end_matches('/')
        .strip_prefix("/users/")?
        .strip_suffix("/profile")?;
    if id == "@me" { me } else { id.parse().ok() }
}

/// A banner hash of the user's own: set, and not the stand-in.
fn own_banner(v: Option<&Val>) -> bool {
    v.and_then(Val::as_str)
        .is_some_and(|h| !h.is_empty() && h != STAND_IN)
}

pub struct Usrbg {
    manifest: Manifest,
    pictures: Arc<PictureOverrides>,
    state: Shared<State>,
    /// The page where the user sends their own banner.
    sender: usrbg_send::Sender,
}

/// A setting that is yes or no.
fn flag(host: &dyn Host, key: &str, default: bool) -> bool {
    host.setting(key)
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

/// Whether the USRBG list is wanted too.
fn theirs(host: &dyn Host) -> bool {
    flag(host, "usrbgBanners", false)
}

/// Whether pictures behind whole profile cards are wanted.
fn profile_backgrounds(host: &dyn Host) -> bool {
    flag(host, "profileBackgrounds", true)
}

impl Usrbg {
    /// The plugin, filling the overrides the loader's hook reads.
    pub fn new() -> Usrbg {
        Usrbg::with_pictures(shared_pictures())
    }

    /// The plugin, filling `pictures` (tests use their own).
    pub fn with_pictures(pictures: Arc<PictureOverrides>) -> Usrbg {
        Usrbg {
            manifest: {
                let mut m = Manifest::new(
                    PLUGIN_ID,
                    "USRBG",
                    env!("CARGO_PKG_VERSION"),
                    "Banners on profiles without Nitro: those of PhoeCord users, and from USRBG if you want them",
                );
                m.layers = vec![phoecord_core::Layer::Network, phoecord_core::Layer::Ui];
                m.authors = vec![
                    "AutumnVN".into(),
                    "katlyn".into(),
                    "pylix".into(),
                    "TheKodeToad".into(),
                ];
                m.vencord = Some("USRBG".into());
                m.fetch = vec![own::HOST.into(), HOST.into()];
                m.menu = vec![
                    MenuEntry::new(usrbg_send::PAGE, usrbg_send::PAGE_LABEL)
                        .in_menu(MenuKind::SettingsPage),
                ];
                m
            },
            pictures,
            state: Shared::default(),
            sender: usrbg_send::Sender::default(),
        }
    }

    fn schedule(&self, host: &mut dyn Host, tag: &str, after_ms: u64) {
        let mut st = self.state.lock();
        if !st.busy(tag) && host.schedule(after_ms, tag).is_ok() {
            st.set_pending(tag, Some(Instant::now() + Duration::from_millis(after_ms)));
        }
    }

    /// Asks for the lists that are wanted and neither here nor on their way, `after_ms` from now.
    fn schedule_lists(&self, host: &mut dyn Host, after_ms: u64) {
        self.schedule(host, OWN_TAG, after_ms);
        if theirs(host) {
            self.schedule(host, TAG, after_ms);
        }
    }

    /// The download has finished: the next one in `after_ms`.
    fn finish(&self, host: &mut dyn Host, tag: &str, after_ms: u64) {
        self.state.lock().set_pending(tag, None);
        self.schedule(host, tag, after_ms);
    }

    fn refresh(&self, host: &mut dyn Host, tag: &str) {
        if tag == PROFILE_TAG {
            return self.refresh_profiles(host);
        }
        if tag == OWN_TAG {
            // The profile backgrounds follow PhoeCord's banner list.
            self.schedule_profiles(host);
        }
        if !self.pictures.hooked(Picture::Banner) {
            // Nothing could show it (yet); no request for nothing.
            let again = {
                let mut st = self.state.lock();
                st.set_pending(tag, None);
                let waits = if tag == OWN_TAG {
                    &mut st.own_waits
                } else {
                    &mut st.waits
                };
                *waits += 1;
                *waits < HOOK_WAITS
            };
            if again {
                self.schedule(host, tag, HOOK_WAIT_MS);
            }
        } else if tag == OWN_TAG {
            self.refresh_own(host);
        } else if theirs(host) {
            self.refresh_usrbg(host);
        } else {
            // Switched off since.
            self.state.lock().pending = None;
        }
    }

    fn refresh_own(&self, host: &mut dyn Host) {
        let json = [("Accept", "application/json")];
        let list = match host.fetch_with("GET", own::LIST, &json, None) {
            Ok(HostResponse {
                status: 200..=299,
                body: Some(b),
                ..
            }) => own::Banners::parse(&b).ok_or_else(|| "not in the expected shape".to_owned()),
            Ok(HostResponse { status, .. }) => Err(format!("HTTP {status}")),
            Err(e) => Err(e),
        };
        let after = match list {
            Ok(list) => {
                let count = list.0.len();
                let said = self.state.lock().own_count.replace(count);
                if said != Some(count) {
                    host.log(&format!("PhoeCord's banner list: {count} banners"));
                }
                let (theirs, nitro) = (theirs(host), flag(host, "nitroFirst", true));
                let mut st = self.state.lock();
                st.own = Some(list);
                st.follow(&self.pictures, theirs, nitro);
                own::REFRESH_MS
            }
            Err(why) => {
                host.log(&format!("PhoeCord's banner list: {why}"));
                own::RETRY_MS
            }
        };
        self.finish(host, OWN_TAG, after);
    }

    /// Asks for the list of profile backgrounds now, unless it is on its way or not wanted
    /// (then the pictures held go).
    fn schedule_profiles(&self, host: &mut dyn Host) {
        if !profile_backgrounds(host) {
            self.pictures.set_profiles(Vec::new());
            return;
        }
        self.schedule(host, PROFILE_TAG, 0);
    }

    fn refresh_profiles(&self, host: &mut dyn Host) {
        if !profile_backgrounds(host) {
            self.state.lock().profiles_pending = None;
            self.pictures.set_profiles(Vec::new());
            return;
        }
        if !self.pictures.hooked(Picture::Profile) {
            // Nothing draws them (yet): the loader may ask for them a moment after the banners.
            // It looks again a few times, then the next banner list asks again.
            let again = {
                let mut st = self.state.lock();
                st.profiles_pending = None;
                st.profile_waits += 1;
                st.profile_waits < HOOK_WAITS
            };
            if again {
                self.schedule(host, PROFILE_TAG, HOOK_WAIT_MS);
            }
            return;
        }
        self.state.lock().profile_waits = 0;
        let json = [("Accept", "application/json")];
        let list = match host.fetch_with("GET", own::PROFILES, &json, None) {
            Ok(HostResponse {
                status: 200..=299,
                body: Some(b),
                ..
            }) => own::Banners::parse(&b).ok_or_else(|| "not in the expected shape".to_owned()),
            // No list yet: nobody has a profile background.
            Ok(HostResponse { status: 404, .. }) => Ok(own::Banners(HashMap::new())),
            Ok(HostResponse { status, .. }) => Err(format!("HTTP {status}")),
            Err(e) => Err(e),
        };
        let after = match list {
            Ok(list) => {
                let count = list.0.len();
                let said = self.state.lock().profiles.replace(count);
                if said != Some(count) {
                    host.log(&format!("PhoeCord's profile backgrounds: {count}"));
                }
                self.pictures.set_profiles(list.profile_urls());
                own::REFRESH_MS
            }
            Err(why) => {
                host.log(&format!("PhoeCord's profile backgrounds: {why}"));
                own::RETRY_MS
            }
        };
        self.finish(host, PROFILE_TAG, after);
    }

    fn refresh_usrbg(&self, host: &mut dyn Host) {
        let body = match host.fetch_with("GET", API_URL, &[("Accept", "application/json")], None) {
            Ok(HostResponse {
                status: 200..=299,
                body: Some(b),
                ..
            }) => b,
            Ok(HostResponse { status, .. }) => {
                host.log(&format!("usrbg list: HTTP {status}"));
                return self.finish(host, TAG, RETRY_MS);
            }
            Err(e) => {
                host.log(&format!("usrbg list: {e}"));
                return self.finish(host, TAG, RETRY_MS);
            }
        };
        let Some(list) = List::parse(&body) else {
            host.log("usrbg list: not in the expected shape");
            return self.finish(host, TAG, RETRY_MS);
        };
        host.log(&format!(
            "usrbg: list loaded ({} users); banners go to the picture URL hook",
            list.users.len()
        ));
        let nitro = flag(host, "nitroFirst", true);
        let mut st = self.state.lock();
        st.list = Some(list);
        st.follow(&self.pictures, true, nitro);
        drop(st);
        self.finish(host, TAG, REFRESH_MS);
    }

    /// Decides `user`'s banner from their profile; whether `body` was changed.
    fn on_profile(&self, host: &mut dyn Host, user: u64, body: &mut Val) -> bool {
        if !self.pictures.hooked(Picture::Banner) {
            return false;
        }
        // Lists that never arrived (the plugin or the setting was switched on after READY), or
        // whose refresh was lost.
        self.schedule_lists(host, 0);
        let picked = {
            let mut st = self.state.lock();
            let picked = st.pick(user, theirs(host));
            if picked.is_none() {
                // Not (or no longer) in a list; this answer gives the client their real banner.
                st.remove(&self.pictures, user);
            }
            picked
        };
        let Some((url, _)) = picked else {
            return false;
        };
        let has_own = own_banner(body.at(&["user_profile", "banner"]))
            || own_banner(body.at(&["guild_member_profile", "banner"]))
            || own_banner(body.at(&["user", "banner"]));
        let nitro_first = flag(host, "nitroFirst", true);
        let mut st = self.state.lock();
        if has_own {
            st.nitro.insert(user);
        } else {
            st.nitro.remove(&user);
        }
        // Someone who sets a Nitro banner by hand gets it shown, ours or USRBG's notwithstanding.
        if has_own && nitro_first {
            st.remove(&self.pictures, user);
            return false;
        }
        if !st.set(&self.pictures, user, &url) {
            // Named by hand in `[plugins.picture_hook]`, or not an https URL.
            return false;
        }
        if has_own {
            st.stand_in.remove(&user);
            return false;
        }
        st.stand_in.insert(user);
        let first = !std::mem::replace(&mut st.told_first, true);
        drop(st);
        let mut changed = false;
        for part in ["user", "user_profile"] {
            if let Some(obj @ Val::Map(_)) = body.get_mut(part) {
                obj.set("banner", Val::Str(STAND_IN.into()));
                changed = true;
            }
        }
        if first && changed {
            host.log(&format!(
                "usrbg: first banner given: user {user} (stand-in hash in the profile, picture {url})"
            ));
        }
        changed
    }
}

impl Default for Usrbg {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for Usrbg {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => *name == "READY" || *name == TIMER_EVENT,
            EventKind::RestResponse { method, route } => {
                *method == "GET" && route.starts_with("/users/") && route.ends_with("/profile")
            }
            EventKind::Ui { name } => matches!(*name, "settings_page_action" | "modal_action"),
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Dispatch { name: "READY", .. } => {
                // A proxy launch: the loader may subscribe a little later.
                {
                    let mut st = self.state.lock();
                    (st.waits, st.own_waits, st.profile_waits) = (0, 0, 0);
                }
                let hooked = self.pictures.hooked(Picture::Banner);
                self.schedule_lists(host, if hooked { 0 } else { HOOK_WAIT_MS });
                Verdict::Pass
            }
            Event::Dispatch {
                name: TIMER_EVENT,
                payload,
                ..
            } => {
                let tag = payload
                    .str_at(&["d", "tag"])
                    .or_else(|| payload.str_at(&["tag"]));
                match tag {
                    Some(TAG) => self.refresh(host, TAG),
                    Some(OWN_TAG) => self.refresh(host, OWN_TAG),
                    Some(PROFILE_TAG) => self.refresh(host, PROFILE_TAG),
                    Some(usrbg_send::PICK_TAG) => self.sender.look(host),
                    _ => {}
                }
                Verdict::Pass
            }
            Event::RestResponse {
                method,
                route,
                status: 200..=299,
                body,
            } => {
                let Some(user) = profile_user(method, route, host.self_id()) else {
                    return Verdict::Pass;
                };
                if matches!(body, Val::Map(_)) && self.on_profile(host, user, body) {
                    Verdict::Changed
                } else {
                    Verdict::Pass
                }
            }
            Event::Ui(UiEvent::SettingsPageAction {
                entry: usrbg_send::PAGE,
            }) => {
                self.sender.open(host);
                Verdict::Pass
            }
            Event::Ui(UiEvent::ModalAction {
                modal: usrbg_send::PAGE,
                action,
            }) => {
                self.sender.press(host, action);
                Verdict::Pass
            }
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{DuringFetch, Rec, j};

    const LIST: &str = r#"{"endpoint":"https://cdn.usrbg.example/","bucket":"usrbg","prefix":"v2/",
        "users":{"5":"etag5","6":"etag6","8":"etag8","x":"bad"}}"#;
    const URL5: &str = "https://cdn.usrbg.example/usrbg/v2/5?etag5";
    const NO_BANNER: &str = r#"{"user":{"id":"5","banner":null},"user_profile":{"banner":null}}"#;

    /// A host with the USRBG list on, as those had it who used the plugin before there was a choice.
    fn with_theirs() -> Rec {
        Rec::default().with("usrbgBanners", Val::Bool(true))
    }

    /// The timers of the USRBG list alone.
    fn usrbg_timers(h: &Rec) -> Vec<(u64, String)> {
        h.scheduled.iter().filter(|s| s.1 == TAG).cloned().collect()
    }

    fn ev(p: &Usrbg, h: &mut dyn Host, t: &str, frame: &str) {
        let mut f = j(frame);
        p.on_event(
            h,
            Event::Dispatch {
                name: t,
                payload: &mut f,
                extra: &mut Vec::new(),
            },
        );
    }

    fn timer(p: &Usrbg, h: &mut dyn Host) {
        ev(
            p,
            h,
            TIMER_EVENT,
            &Rec::timer_frame(TAG).to_json().to_string(),
        );
    }

    fn profile(p: &Usrbg, h: &mut dyn Host, route: &str, body: &str) -> (Verdict, Val) {
        let mut b = j(body);
        let v = p.on_event(
            h,
            Event::RestResponse {
                method: "GET",
                route,
                status: 200,
                body: &mut b,
            },
        );
        (v, b)
    }

    fn hooked() -> Arc<PictureOverrides> {
        let pictures = Arc::new(PictureOverrides::default());
        pictures.mark_hooked(Picture::Banner);
        pictures
    }

    fn loaded() -> (Usrbg, Rec, Arc<PictureOverrides>) {
        let pictures = hooked();
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = with_theirs().answer_fetch("GET", API_URL, 200, LIST);
        h.self_id = Some(6);
        ev(&p, &mut h, "READY", r#"{"op":0,"t":"READY","d":{}}"#);
        assert_eq!(usrbg_timers(&h), vec![(0, TAG.to_string())]);
        timer(&p, &mut h);
        assert_eq!(h.fetch_calls.len(), 1);
        assert_eq!(usrbg_timers(&h)[1], (REFRESH_MS, TAG.to_string()));
        (p, h, pictures)
    }

    fn new_list(h: Rec, users: &str) -> Rec {
        h.answer_fetch(
            "GET",
            API_URL,
            200,
            &format!(
                r#"{{"endpoint":"https://cdn.usrbg.example","bucket":"usrbg","prefix":"v2/","users":{users}}}"#
            ),
        )
    }

    #[test]
    fn a_user_without_a_banner_gets_the_usrbg_one() {
        let (p, mut h, pictures) = loaded();
        let (v, b) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Changed);
        assert_eq!(b.str_at(&["user", "banner"]), Some(STAND_IN));
        assert_eq!(b.str_at(&["user_profile", "banner"]), Some(STAND_IN));
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        // @me is the signed-in user; nobody outside the list is touched.
        profile(&p, &mut h, "/users/@me/profile", r#"{"user":{"id":"6"}}"#);
        assert!(pictures.banner(6).is_some());
        let (v, _) = profile(&p, &mut h, "/users/7/profile", r#"{"user":{"id":"7"}}"#);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(pictures.banner(7), None);
    }

    #[test]
    fn nitro_first_decides_between_two_banners() {
        let (p, mut h, pictures) = loaded();
        let own = r#"{"user":{"id":"5","banner":"a_nitro"},"user_profile":{"banner":"a_nitro"}}"#;
        // nitroFirst = false: the USRBG picture replaces it, the client's hash is kept.
        h.settings.insert("nitroFirst".into(), Val::Bool(false));
        let (v, b) = profile(&p, &mut h, "/users/5/profile", own);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(b.str_at(&["user_profile", "banner"]), Some("a_nitro"));
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        // Default: the Nitro banner stays, and our override goes.
        h.settings.remove("nitroFirst");
        let (v, b) = profile(&p, &mut h, "/users/5/profile", own);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(b.str_at(&["user", "banner"]), Some("a_nitro"));
        assert_eq!(pictures.banner(5), None);
    }

    #[test]
    fn a_banner_named_by_hand_is_never_touched() {
        let (p, mut h, pictures) = loaded();
        let mine = "https://e.org/mine.png";
        assert!(pictures.set_banner(5, mine));
        // Neither the profile (either nitroFirst) nor a refresh changes or removes it.
        let own = r#"{"user":{"id":"5","banner":"a_nitro"}}"#;
        assert_eq!(
            profile(&p, &mut h, "/users/5/profile", own).0,
            Verdict::Pass
        );
        h.settings.insert("nitroFirst".into(), Val::Bool(false));
        assert_eq!(
            profile(&p, &mut h, "/users/5/profile", own).0,
            Verdict::Pass
        );
        let (v, b) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Pass, "no stand-in for a hand-named banner");
        assert_eq!(b.str_at(&["user", "banner"]), None);
        h = new_list(h, r#"{"5":"new"}"#);
        timer(&p, &mut h);
        h = new_list(h, "{}");
        timer(&p, &mut h);
        assert_eq!(pictures.banner(5).as_deref(), Some(mine));
    }

    #[test]
    fn a_refresh_follows_the_new_list_and_keeps_stand_ins() {
        let (p, mut h, pictures) = loaded();
        // 5 gets the stand-in; 6 and 8 have banners of their own (nitroFirst off).
        h.settings.insert("nitroFirst".into(), Val::Bool(false));
        profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        let own = |id: u64| format!(r#"{{"user":{{"id":"{id}","banner":"own"}}}}"#);
        profile(&p, &mut h, "/users/6/profile", &own(6));
        profile(&p, &mut h, "/users/8/profile", &own(8));
        h = new_list(h, r#"{"8":"new"}"#);
        timer(&p, &mut h);
        assert_eq!(
            pictures.banner(8).as_deref(),
            Some("https://cdn.usrbg.example/usrbg/v2/8?new")
        );
        assert_eq!(pictures.banner(6), None, "own banner, so nothing to keep");
        // 5 left the list but the client still holds the stand-in: the old override stays.
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        // Their next profile gives the client their real banner, so it goes then.
        let (v, _) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(pictures.banner(5), None);
    }

    #[test]
    fn without_the_banner_detour_nothing_is_fetched_or_edited() {
        let pictures = Arc::new(PictureOverrides::default());
        // The decoration detour alone does not count for USRBG.
        pictures.mark_hooked(Picture::Decoration);
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = with_theirs().answer_fetch("GET", API_URL, 200, LIST);
        ev(&p, &mut h, "READY", r#"{"op":0,"t":"READY","d":{}}"#);
        let (v, b) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Pass);
        assert!(b.str_at(&["user", "banner"]).is_none());
        // It looks again a few times, then stops; never with the network.
        for _ in 0..HOOK_WAITS + 2 {
            timer(&p, &mut h);
        }
        assert_eq!(usrbg_timers(&h).len(), HOOK_WAITS as usize);
        assert!(usrbg_timers(&h).iter().all(|s| s.0 == HOOK_WAIT_MS));
        assert!(h.fetch_calls.is_empty());
        assert!(pictures.is_empty());
    }

    /// A proxy launch: the loader subscribes after `READY`, and the list comes then.
    #[test]
    fn a_loader_that_subscribes_after_ready_gets_the_list() {
        let pictures = Arc::new(PictureOverrides::default());
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = with_theirs().answer_fetch("GET", API_URL, 200, LIST);
        ev(&p, &mut h, "READY", r#"{"op":0,"t":"READY","d":{}}"#);
        assert_eq!(usrbg_timers(&h), vec![(HOOK_WAIT_MS, TAG.to_string())]);
        timer(&p, &mut h);
        assert!(h.fetch_calls.is_empty());
        let held = pictures.hook_remotely(Picture::Banner);
        timer(&p, &mut h);
        assert_eq!(h.fetch_calls.len(), 1);
        assert!(h.logs.iter().any(|l| l.contains("list loaded (3 users)")));
        let (v, _) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Changed);
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        assert!(
            h.logs
                .iter()
                .any(|l| l.contains("first banner given: user 5"))
        );
        profile(
            &p,
            &mut h,
            "/users/8/profile",
            r#"{"user":{"id":"8","banner":null}}"#,
        );
        let firsts = h.logs.iter().filter(|l| l.contains("first banner")).count();
        assert_eq!(firsts, 1, "said once");
        // The loader went: nothing more is edited.
        drop(held);
        let (v, _) = profile(&p, &mut h, "/users/6/profile", r#"{"user":{"id":"6"}}"#);
        assert_eq!(v, Verdict::Pass);
    }

    #[test]
    fn a_profile_during_the_download_starts_no_second_one() {
        let p = Usrbg::with_pictures(hooked());
        let mut rec = with_theirs().answer_fetch("GET", API_URL, 200, LIST);
        ev(&p, &mut rec, "READY", r#"{"op":0,"t":"READY","d":{}}"#);
        assert_eq!(usrbg_timers(&rec).len(), 1);
        {
            let p = &p;
            let mut h = DuringFetch {
                rec: &mut rec,
                during: Box::new(move |r| {
                    profile(p, r, "/users/5/profile", NO_BANNER);
                }),
            };
            timer(p, &mut h);
        }
        // Only the refresh after the download, no `refresh(0)` from the profile.
        assert_eq!(
            usrbg_timers(&rec),
            vec![(0, TAG.to_string()), (REFRESH_MS, TAG.to_string())]
        );
    }

    #[test]
    fn failures_retry_and_a_late_switch_on_fetches() {
        let pictures = hooked();
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = with_theirs();
        let (v, _) = profile(&p, &mut h, "/users/5/profile", r#"{"user":{"id":"5"}}"#);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(usrbg_timers(&h), vec![(0, TAG.to_string())]);
        timer(&p, &mut h);
        assert_eq!(usrbg_timers(&h)[1], (RETRY_MS, TAG.to_string()));
        // Only one timer at a time.
        profile(&p, &mut h, "/users/5/profile", r#"{"user":{"id":"5"}}"#);
        assert_eq!(usrbg_timers(&h).len(), 2);
        // A list in another shape is a failure too.
        let mut h = with_theirs().answer_fetch("GET", API_URL, 200, r#"{"users":[]}"#);
        let p = Usrbg::with_pictures(pictures.clone());
        ev(&p, &mut h, "READY", r#"{"op":0,"t":"READY","d":{}}"#);
        timer(&p, &mut h);
        assert_eq!(usrbg_timers(&h)[1], (RETRY_MS, TAG.to_string()));
        assert!(pictures.is_empty());
    }

    #[test]
    fn helpers() {
        let list = List::parse(&j(LIST)).unwrap();
        assert_eq!(list.users.len(), 3, "a key that is no user id is skipped");
        assert_eq!(list.image_url(5).as_deref(), Some(URL5));
        assert_eq!(list.image_url(7), None);
        assert_eq!(profile_user("GET", "/users/@me/profile", None), None);
        assert_eq!(profile_user("GET", "/users/5/profile", None), Some(5));
        assert_eq!(profile_user("PATCH", "/users/5/profile", None), None);
        assert_eq!(profile_user("GET", "/users/5/notes", None), None);
        assert!(!own_banner(Some(&Val::Str(STAND_IN.into()))));
        // The client builds an animated banner only for an `a_` hash (#987).
        assert!(STAND_IN.starts_with("a_"));
        assert!(!own_banner(Some(&Val::Null)));
        assert!(own_banner(Some(&Val::Str("abc".into()))));
    }

    #[test]
    fn a_refresh_lost_while_the_plugin_was_off_is_asked_for_again() {
        let (p, mut h, _) = loaded();
        profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(usrbg_timers(&h).len(), 2);
        let lost = Instant::now().checked_sub(LOST + Duration::from_secs(1));
        p.state.lock().pending = lost;
        let (v, _) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Changed, "the old list serves meanwhile");
        assert_eq!(usrbg_timers(&h)[2..], [(0, TAG.to_string())]);
    }

    const GIF: &str = "0123abcd.gif";

    fn own_list(users: &[(u64, &str)]) -> String {
        let users: Vec<String> = users
            .iter()
            .map(|(user, file)| format!(r#""{}":"{file}""#, own::key(*user)))
            .collect();
        format!(r#"{{"version":1,"users":{{{}}}}}"#, users.join(","))
    }

    fn own_url(file: &str) -> Option<String> {
        Some(format!("{}{}-{file}", own::PICTURES, own::key(5)))
    }

    /// PhoeCord's own list arrives with these users.
    fn own_arrives(p: &Usrbg, h: Rec, users: &[(u64, &str)]) -> Rec {
        let mut h = h.answer_fetch("GET", own::LIST, 200, &own_list(users));
        let frame = Rec::timer_frame(OWN_TAG).to_json().to_string();
        ev(p, &mut h, TIMER_EVENT, &frame);
        h
    }

    #[test]
    fn the_keys_of_our_list_never_change() {
        // The same as in the bot's test.
        assert_eq!(own::key(5), "6b23fe9b0ab99c5758e35ced488bfc25");
    }

    #[test]
    fn from_the_start_only_our_list_is_asked_for() {
        let pictures = hooked();
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = Rec::default();
        ev(&p, &mut h, "READY", r#"{"op":0,"t":"READY","d":{}}"#);
        assert_eq!(h.scheduled, [(0, OWN_TAG.to_string())]);
        h = own_arrives(&p, h, &[(5, GIF)]);
        assert_eq!(h.fetch_calls.len(), 1);
        let own: Vec<_> = h.scheduled.iter().filter(|s| s.1 == OWN_TAG).collect();
        assert_eq!(*own[1], (own::REFRESH_MS, OWN_TAG.to_string()));
        let (v, b) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Changed);
        assert_eq!(b.str_at(&["user_profile", "banner"]), Some(STAND_IN));
        assert_eq!(pictures.banner(5), own_url(GIF));
        let (v, _) = profile(&p, &mut h, "/users/6/profile", r#"{"user":{"id":"6"}}"#);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(pictures.banners().len(), 1);
    }

    #[test]
    fn ours_stands_before_usrbg_nitro_before_ours_and_theirs_comes_back() {
        let (p, mut h, pictures) = loaded();
        profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        // Ours comes later and takes its place; a new USRBG list does not take it back.
        h = own_arrives(&p, h, &[(5, GIF)]);
        assert_eq!(pictures.banner(5), own_url(GIF));
        timer(&p, &mut h);
        assert_eq!(pictures.banner(5), own_url(GIF));
        let nitro = r#"{"user":{"id":"5","banner":"a_nitro"}}"#;
        let (v, b) = profile(&p, &mut h, "/users/5/profile", nitro);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(b.str_at(&["user", "banner"]), Some("a_nitro"));
        // A Nitro banner of their own stands before ours (nitroFirst), also after the next list.
        assert_eq!(pictures.banner(5), None);
        h = own_arrives(&p, h, &[(5, GIF)]);
        assert_eq!(pictures.banner(5), None);
        // nitroFirst off: ours again.
        h.settings.insert("nitroFirst".into(), Val::Bool(false));
        profile(&p, &mut h, "/users/5/profile", nitro);
        assert_eq!(pictures.banner(5), own_url(GIF));
        h.settings.remove("nitroFirst");
        // The Nitro banner taken off: ours with the next profile.
        profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(pictures.banner(5), own_url(GIF));
        // Off our list: USRBG's again, as the last profile had no Nitro banner.
        h = own_arrives(&p, h, &[]);
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(pictures.banner(5).as_deref(), Some(URL5));
        // USRBG switched off: gone with the next profile.
        h.settings.insert("usrbgBanners".into(), Val::Bool(false));
        let (v, _) = profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(pictures.banner(5), None);
    }

    #[test]
    fn a_new_banner_of_ours_shows_and_one_by_hand_stays() {
        let pictures = hooked();
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = own_arrives(&p, Rec::default(), &[(5, GIF), (6, GIF)]);
        profile(&p, &mut h, "/users/5/profile", NO_BANNER);
        assert!(pictures.set_banner(6, "https://e.org/mine.png"));
        let (v, _) = profile(&p, &mut h, "/users/6/profile", r#"{"user":{"id":"6"}}"#);
        assert_eq!(v, Verdict::Pass);
        h = own_arrives(&p, h, &[(5, "ffffffff.jpg"), (6, "ffffffff.jpg")]);
        assert_eq!(pictures.banner(5), own_url("ffffffff.jpg"));
        assert_eq!(
            pictures.banner(6).as_deref(),
            Some("https://e.org/mine.png")
        );
        // A failed download keeps the list.
        h = h.answer_fetch("GET", own::LIST, 500, "{}");
        let frame = Rec::timer_frame(OWN_TAG).to_json().to_string();
        ev(&p, &mut h, TIMER_EVENT, &frame);
        assert_eq!(
            h.scheduled.last(),
            Some(&(own::RETRY_MS, OWN_TAG.to_string()))
        );
        assert_eq!(pictures.banner(5), own_url("ffffffff.jpg"));
    }

    fn profiles_timer(p: &Usrbg, h: &mut Rec) {
        let frame = Rec::timer_frame(PROFILE_TAG).to_json().to_string();
        ev(p, h, TIMER_EVENT, &frame);
    }

    fn profile_timers(h: &Rec) -> Vec<(u64, String)> {
        h.scheduled
            .iter()
            .filter(|s| s.1 == PROFILE_TAG)
            .cloned()
            .collect()
    }

    #[test]
    fn profile_backgrounds_follow_our_banner_list_while_the_loader_draws_them() {
        let pictures = hooked();
        pictures.mark_hooked(Picture::Profile);
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = own_arrives(&p, Rec::default(), &[(5, GIF)]);
        assert_eq!(profile_timers(&h), [(0, PROFILE_TAG.to_string())]);
        h = h.answer_fetch("GET", own::PROFILES, 200, &own_list(&[(5, "0123abcd.png")]));
        profiles_timer(&p, &mut h);
        assert_eq!(
            pictures.profile(5),
            Some(format!("{}{}-p-0123abcd.png", own::PICTURES, own::key(5)))
        );
        assert_eq!(pictures.profile(6), None);
        assert_eq!(pictures.banner(5), None, "no banner from this list");
        assert_eq!(
            profile_timers(&h)[1],
            (own::REFRESH_MS, PROFILE_TAG.to_string())
        );
        assert!(
            h.logs
                .iter()
                .any(|l| l == "PhoeCord's profile backgrounds: 1")
        );
        // A failure keeps the list; a list that is gone is an empty one.
        h = h.answer_fetch("GET", own::PROFILES, 500, "{}");
        profiles_timer(&p, &mut h);
        assert!(pictures.profile(5).is_some());
        assert_eq!(
            profile_timers(&h).last(),
            Some(&(own::RETRY_MS, PROFILE_TAG.to_string()))
        );
        h = h.answer_fetch("GET", own::PROFILES, 404, "{}");
        profiles_timer(&p, &mut h);
        assert_eq!(pictures.profile(5), None);
        // Switched off: the pictures go and nothing is downloaded.
        h = h.answer_fetch("GET", own::PROFILES, 200, &own_list(&[(5, "0123abcd.png")]));
        profiles_timer(&p, &mut h);
        assert!(pictures.profile(5).is_some());
        h.settings
            .insert("profileBackgrounds".into(), Val::Bool(false));
        let calls = h.fetch_calls.len();
        profiles_timer(&p, &mut h);
        assert_eq!(pictures.profile(5), None);
        assert_eq!(h.fetch_calls.len(), calls);
    }

    #[test]
    fn without_the_profile_surface_no_profile_list_is_downloaded() {
        let pictures = hooked();
        let p = Usrbg::with_pictures(pictures.clone());
        let mut h = own_arrives(&p, Rec::default(), &[(5, GIF)]);
        for _ in 0..HOOK_WAITS + 2 {
            profiles_timer(&p, &mut h);
        }
        assert!(
            h.fetch_calls
                .iter()
                .all(|c| c.0 != format!("GET {}", own::PROFILES))
        );
        // It looks a few times, never with the network, then stops.
        let timers = profile_timers(&h);
        assert_eq!(timers.len(), HOOK_WAITS as usize);
        assert!(timers[1..].iter().all(|t| t.0 == HOOK_WAIT_MS));
        // The loader asks for them later: the next look downloads the list.
        pictures.mark_hooked(Picture::Profile);
        p.state.lock().profile_waits = 0;
        h = h.answer_fetch("GET", own::PROFILES, 200, &own_list(&[(5, "0123abcd.png")]));
        profiles_timer(&p, &mut h);
        assert!(pictures.profile(5).is_some());
    }

    #[test]
    fn only_a_plain_file_name_becomes_an_address() {
        for bad in [
            "",
            "0123abcd.svg",
            "../abcde.png",
            "0123ABCD.png",
            "0123abcd.png?x",
            "0123abcd",
        ] {
            assert!(!own::is_file(bad), "{bad:?}");
        }
        assert!(own::is_file("0123abcd.jpg"));
        assert!(own::Banners::parse(&j(r#"{"version":1}"#)).is_none());
    }
}
