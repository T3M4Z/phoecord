//! USRBG's banners and Decor's decorations on the proxy transport (#978): every launch of Discord
//! 2.0.x goes through the proxy, since the loader cannot read its REST answers, so both plugins run
//! in the proxy, which gives a listed user a stand-in banner hash or Decor's asset. The picture URL
//! hook's detours (`super::cdn`) run here, in the client, and read this process's
//! `phoecord_plugins::picture_overrides::shared_pictures`. This keeps a `pictures.sub` connection
//! to the proxy, which counts the detours as in while the connection lives and pushes every change
//! of its pictures (`pictures.push`) into that model.
//!
//! Only the pictures the proxy pushed are ever changed or removed here: one named by hand in
//! `[plugins.picture_hook]` (`cdn::fill`, read when the loader starts) is left alone. When the
//! connection ends the pushed ones stay until the next one resets them: the client keeps the
//! stand-in it was given, and its picture would otherwise be a broken one.
//!
//! The same shape as MessageLogger's marks push (`super::logger_marks`).

use crate::ipc::{self, Msg};
use phoecord_plugins::picture_overrides::PictureOverrides;
use std::collections::HashSet;
use std::io::BufRead;
use std::sync::atomic::{AtomicU8, Ordering};

/// What the subscription asks for: [`BANNER`], [`DECORATION`] and [`PROFILE`] together. The
/// profile surface may want its pictures after the picture URL hook subscribed: a change makes
/// the connection subscribe again ([`read_pushes`]).
static WANTED: AtomicU8 = AtomicU8::new(0);
const BANNER: u8 = 1;
const DECORATION: u8 = 2;
const PROFILE: u8 = 4;

/// What the loader took from the proxy.
#[derive(Default)]
pub struct Pushed {
    users: HashSet<u64>,
    assets: HashSet<String>,
    /// The profile backgrounds' keys.
    profiles: HashSet<String>,
    /// The first profile backgrounds pushed were logged.
    profiles_said: bool,
    /// The first banner was logged (one line for a live check).
    told: bool,
    /// [`WANTED`] when this connection subscribed.
    wanted: u8,
}

impl Pushed {
    /// Applies one `pictures.push` to `model`; returns the user of the first banner ever put.
    pub fn apply(
        &mut self,
        model: &PictureOverrides,
        reset: bool,
        banners: Vec<(u64, String)>,
        remove: &[u64],
    ) -> Option<u64> {
        if reset {
            for user in self.users.drain() {
                model.remove_banner(user);
            }
        }
        for user in remove {
            if self.users.remove(user) {
                model.remove_banner(*user);
            }
        }
        let mut first = None;
        for (user, url) in banners {
            // One named by hand in the config stays.
            if !self.users.contains(&user) && model.banner(user).is_some() {
                continue;
            }
            if model.set_banner(user, &url) {
                self.users.insert(user);
                if !std::mem::replace(&mut self.told, true) {
                    first = Some(user);
                }
            }
        }
        first
    }

    /// The same for the decorations of one `pictures.push`.
    pub fn apply_decorations(
        &mut self,
        model: &PictureOverrides,
        reset: bool,
        decorations: Vec<(String, String)>,
        remove: &[String],
    ) {
        if reset {
            for asset in self.assets.drain() {
                model.remove_decoration(&asset);
            }
        }
        for asset in remove {
            if self.assets.remove(asset) {
                model.remove_decoration(asset);
            }
        }
        for (asset, url) in decorations {
            let named_by_hand = !self.assets.contains(&asset) && model.decoration(&asset).is_some();
            if !named_by_hand && model.set_decoration(&asset, &url) {
                self.assets.insert(asset);
            }
        }
    }

    /// The same for the profile backgrounds of one `pictures.push`; they come only from the proxy.
    pub fn apply_profiles(
        &mut self,
        model: &PictureOverrides,
        reset: bool,
        profiles: Vec<(String, String)>,
        remove: &[String],
    ) {
        if reset {
            for key in self.profiles.drain() {
                model.remove_profile(&key);
            }
        }
        for key in remove {
            if self.profiles.remove(key) {
                model.remove_profile(key);
            }
        }
        for (key, url) in profiles {
            if model.set_profile(&key, &url) {
                self.profiles.insert(key);
            }
        }
    }
}

/// Reads `pictures.push` lines into `model` until the connection ends; returns why it ended.
pub fn read_pushes(
    r: &mut impl BufRead,
    model: &PictureOverrides,
    pushed: &mut Pushed,
    log: &dyn Fn(&str),
) -> String {
    loop {
        match ipc::read_line(r) {
            Err(e) => return format!("read failed: {e}"),
            Ok(Err(e)) => return format!("dropped: {e}"),
            Ok(Ok(ipc::Read1::Eof)) => return "closed".to_string(),
            Ok(Ok(ipc::Read1::Line(line))) => match ipc::decode_line(&line) {
                Ok(Msg::PicturesPush {
                    reset,
                    banners,
                    remove,
                    decorations,
                    remove_decorations,
                    profiles,
                    remove_profiles,
                }) => {
                    let changed = reset
                        || !(banners.is_empty()
                            && remove.is_empty()
                            && decorations.is_empty()
                            && remove_decorations.is_empty()
                            && profiles.is_empty()
                            && remove_profiles.is_empty());
                    pushed.apply_decorations(model, reset, decorations, &remove_decorations);
                    let pushed_profiles = profiles.len();
                    pushed.apply_profiles(model, reset, profiles, &remove_profiles);
                    if pushed_profiles > 0 && !pushed.profiles_said {
                        pushed.profiles_said = true;
                        log(&format!(
                            "profile backgrounds: first list from the proxy ({pushed_profiles} pushed, {} known)",
                            model.profile_count()
                        ));
                    }
                    if let Some(user) = pushed.apply(model, reset, banners, &remove) {
                        log(&format!(
                            "{}: first USRBG banner from the proxy (user {user})",
                            super::cdn::ID
                        ));
                    }
                    // One frame for the whole push, so a picture on screen changes now. Asked
                    // after the model has it: a frame drawn in between would use up the ask.
                    if changed {
                        crate::hooks::element_rules::refresh::want_frame();
                    }
                    if WANTED.load(Ordering::Acquire) != pushed.wanted {
                        return "the loader wants other pictures now".to_string();
                    }
                }
                Ok(_) => return "not a pictures.push".to_string(),
                Err(e) => return format!("bad line: {e}"),
            },
        }
    }
}

/// Keeps the push connection: subscribes, reads until it breaks, tries again with a growing
/// pause (an older proxy drops the subscription at once).
#[cfg(native_hooks)]
fn subscribe_forever() {
    use phoecord_plugins::picture_overrides::shared_pictures;
    use std::io::{BufReader, Write};
    use std::time::{Duration, Instant};
    const RECONNECT: Duration = Duration::from_secs(2);
    const RECONNECT_MAX: Duration = Duration::from_secs(30);
    let model = shared_pictures();
    let mut pushed = Pushed::default();
    let mut pause = RECONNECT;
    let mut said = false;
    let log = |l: &str| crate::log::Logger::from_env().log(l);
    loop {
        let began = Instant::now();
        let Ok(name) = crate::pipe::current_pipe_name() else {
            return;
        };
        let wanted = WANTED.load(Ordering::Acquire);
        pushed.wanted = wanted;
        let (banner, decoration, profile) = (
            wanted & BANNER != 0,
            wanted & DECORATION != 0,
            wanted & PROFILE != 0,
        );
        if let Ok(mut f) = crate::pipe::connect_waiting(&name)
            && let Ok(line) = ipc::encode_line(&Msg::PicturesSub {
                banner,
                decoration,
                profile,
            })
            && f.write_all(&line).and_then(|()| f.flush()).is_ok()
        {
            let why = read_pushes(&mut BufReader::new(f), &model, &mut pushed, &log);
            if WANTED.load(Ordering::Acquire) != wanted {
                // Subscribe again at once, with what is wanted now.
                continue;
            }
            if !said || began.elapsed() > RECONNECT_MAX {
                log(&format!("{}: pictures push ended ({why})", super::cdn::ID));
                said = true;
            }
        }
        pause = if began.elapsed() > RECONNECT_MAX {
            RECONNECT
        } else {
            (pause * 2).min(RECONNECT_MAX)
        };
        std::thread::sleep(pause);
    }
}

/// Starts the push connection (once), on the proxy transport, after the detours for banners
/// (`banner`) and decorations (`decoration`) went in.
#[cfg(native_hooks)]
pub fn start(banner: bool, decoration: bool, log: &dyn Fn(&str)) {
    let wanted = if banner { BANNER } else { 0 } | if decoration { DECORATION } else { 0 };
    want(wanted);
    log(&format!(
        "{}: the detours read the proxy's pictures (pictures.sub; banners {banner}, decorations {decoration})",
        super::cdn::ID
    ));
}

/// Asks the proxy for the profile backgrounds too (the profile surface draws them), on the
/// proxy transport.
#[cfg(native_hooks)]
pub fn start_profiles(log: &dyn Fn(&str)) {
    want(PROFILE);
    log("profile backgrounds: read from the proxy (pictures.sub with profile)");
}

/// Adds `wanted` to what the connection subscribes to, and starts it (once).
#[cfg(native_hooks)]
fn want(wanted: u8) {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    WANTED.fetch_or(wanted, Ordering::AcqRel);
    STARTED.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("phoecord-pictures".into())
            .spawn(subscribe_forever);
        if let Err(e) = spawned {
            crate::log::Logger::from_env().log(&format!(
                "{}: no pictures push thread ({e})",
                super::cdn::ID
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn lines(msgs: &[Msg]) -> Vec<u8> {
        msgs.iter()
            .flat_map(|m| ipc::encode_line(m).unwrap())
            .collect()
    }

    #[test]
    fn pushed_banners_fill_the_model_and_leave_the_hand_named_ones() {
        let model = PictureOverrides::default();
        let mine = "https://e.org/mine.png";
        assert!(model.set_banner(9, mine));
        assert!(model.set_decoration("mine", mine));
        let said = Mutex::new(Vec::<String>::new());
        let log = |l: &str| said.lock().unwrap().push(l.to_string());
        let mut pushed = Pushed::default();
        let wire = lines(&[
            Msg::PicturesPush {
                reset: true,
                banners: vec![
                    (5, "https://usrbg.example/5".into()),
                    (9, "https://usrbg.example/9".into()),
                    (7, "http://not-https".into()),
                ],
                remove: Vec::new(),
                decorations: vec![
                    ("cat".into(), "https://decor.example/cat.png".into()),
                    ("mine".into(), "https://decor.example/mine.png".into()),
                ],
                remove_decorations: Vec::new(),
                profiles: vec![
                    ("k5".into(), "https://raw.example/k5-p-0.png".into()),
                    ("k6".into(), "https://raw.example/k6-p-0.png".into()),
                ],
                remove_profiles: Vec::new(),
            },
            Msg::PicturesPush {
                reset: false,
                banners: vec![(6, "https://usrbg.example/6".into())],
                remove: vec![9],
                decorations: vec![("dog".into(), "https://decor.example/dog.png".into())],
                remove_decorations: vec!["cat".into(), "mine".into()],
                profiles: Vec::new(),
                remove_profiles: vec!["k6".into()],
            },
        ]);
        let end = read_pushes(&mut wire.as_slice(), &model, &mut pushed, &log);
        assert_eq!(end, "closed");
        assert_eq!(model.banner(5).as_deref(), Some("https://usrbg.example/5"));
        assert_eq!(model.banner(6).as_deref(), Some("https://usrbg.example/6"));
        assert_eq!(model.banner(9).as_deref(), Some(mine), "named by hand");
        assert_eq!(model.banner(7), None);
        assert_eq!(model.decoration("cat"), None);
        assert!(model.decoration("dog").is_some());
        assert_eq!(model.decoration("mine").as_deref(), Some(mine));
        let profiles = model.profiles();
        assert_eq!(profiles.len(), 1, "k6 was taken out");
        assert_eq!(profiles[0].0, "k5");
        let said = said.lock().unwrap().clone();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].contains("profile backgrounds: first list from the proxy (2 pushed"));
        assert!(said[1].contains("first USRBG banner from the proxy (user 5)"));
        // A new connection resets what came from the proxy, never the config's.
        let wire = lines(&[ipc::banners_push(true, Vec::new(), vec![5])]);
        read_pushes(&mut wire.as_slice(), &model, &mut pushed, &|_| {});
        assert_eq!(model.banner(5), None);
        assert_eq!(model.banner(6), None);
        assert_eq!(model.decoration("dog"), None);
        assert_eq!(model.decoration("mine").as_deref(), Some(mine));
        assert!(
            model.profiles().is_empty(),
            "the proxy's profile backgrounds go too"
        );
        assert_eq!(model.banner(9).as_deref(), Some(mine));
    }

    #[test]
    fn another_message_or_garbage_ends_the_connection() {
        let model = PictureOverrides::default();
        let mut pushed = Pushed::default();
        let wire = lines(&[Msg::AvatarsSub]);
        assert!(read_pushes(&mut wire.as_slice(), &model, &mut pushed, &|_| {}).contains("not a"));
        let garbage: &[u8] = b"nope\n";
        assert!(
            read_pushes(&mut { garbage }, &model, &mut pushed, &|_| {}).starts_with("bad line")
        );
    }
}
