//! The pictures to show instead of the client's own (task 2.3.8): a user's banner and an avatar
//! decoration; and a picture behind a user's whole profile card, which the client has no URL for
//! and the loader's profile surface draws itself. The picture URL hook of the loader reads
//! [`shared_pictures`]. The loader fills it
//! from `[plugins.picture_hook]`, and the USRBG and Decor plugins (task 3.2.7) from their
//! databases.
//!
//! The hook runs inside Phoenix, and each of its two detours can miss on a build. For each detour
//! that is on in this process the loader calls [`PictureOverrides::mark_hooked`] with its
//! [`Picture`]; a plugin whose kind is not hooked fetches nothing and leaves the client's data
//! alone, since a banner or decoration it adds there would point at a picture the Discord CDN
//! does not have.
//!
//! On a proxy launch (every launch of Discord 2.0.x, whose REST answers the loader cannot read)
//! the plugins run in the proxy, not next to the hook. The loader then says over its pipe which of
//! its detours are in (`pictures.sub`); the proxy holds [`PictureOverrides::hook_remotely`] for
//! each of them as long as that connection lasts and pushes every change of its pictures
//! ([`PictureOverrides::generation`]) to the loader's copy, which the detours read (#978).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError, RwLock};
use std::time::Duration;

/// The longest URL accepted.
pub const MAX_URL: usize = 2048;

/// The product number (`sku_id`) that stands for the decoration `asset`. Phoenix 2.0 asks for a
/// decoration's picture by its product and shows none without one, so each override needs its own.
/// 48 bits of FNV-1a: far below every real id, which is a snowflake.
pub fn decoration_sku(asset: &str) -> u64 {
    let hash = asset.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    (hash >> 16).max(1)
}

/// The kinds of picture the loader shows: the two the hook replaces, one detour each, and the
/// profile background its profile surface draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Banner,
    Decoration,
    /// The picture behind a profile card (USRBG's `profileBackgrounds`).
    Profile,
}

/// The avatar and the banner EditUsers shows for a user.
pub type Edited = (Option<String>, Option<String>);

/// Replacement picture URLs: banners by user id, decorations by the decoration's asset.
#[derive(Debug, Default)]
pub struct PictureOverrides {
    banners: RwLock<HashMap<u64, String>>,
    decorations: RwLock<HashMap<String, String>>,
    /// Profile backgrounds by the user's key in PhoeCord's lists (`usrbg::banner_key`): the list
    /// names no user ids, so a user is matched when their profile is drawn.
    profiles: RwLock<HashMap<String, String>>,
    /// EditUsers' pictures by user id: before any other of that user's.
    edited: RwLock<HashMap<u64, Edited>>,
    banner_hooked: AtomicBool,
    decoration_hooked: AtomicBool,
    profile_hooked: AtomicBool,
    /// Loaders whose detour of that kind reads a copy of these overrides (a proxy launch).
    banner_remote: AtomicUsize,
    decoration_remote: AtomicUsize,
    profile_remote: AtomicUsize,
    /// Counts every change, so a copy elsewhere can follow them.
    generation: Mutex<u64>,
    changed: Condvar,
}

/// A loader's detour reads a copy of the overrides while this is held
/// ([`PictureOverrides::hook_remotely`]).
#[derive(Debug)]
pub struct RemoteHook {
    model: Arc<PictureOverrides>,
    kind: Picture,
}

impl Drop for RemoteHook {
    fn drop(&mut self) {
        self.model.remote(self.kind).fetch_sub(1, Ordering::AcqRel);
    }
}

/// An `https` URL with a host part, no spaces or control characters, at most [`MAX_URL`] bytes.
pub(crate) fn usable(url: &str) -> bool {
    url.len() <= MAX_URL
        && url.strip_prefix("https://").is_some_and(|r| !r.is_empty())
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl PictureOverrides {
    /// Shows `url` as `user`'s banner. `false`: the URL is not accepted.
    pub fn set_banner(&self, user: u64, url: &str) -> bool {
        let ok = usable(url);
        if ok {
            self.banners
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(user, url.to_string());
            self.bump();
        }
        ok
    }

    /// Lets the client's own banner of `user` show again.
    pub fn remove_banner(&self, user: u64) {
        let removed = self
            .banners
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&user)
            .is_some();
        if removed {
            self.bump();
        }
    }

    /// Takes EditUsers' pictures, all of them. They are not in [`PictureOverrides::banners`], which
    /// is pushed to a loader: each process reads them from the settings itself.
    pub fn set_edited(&self, mut edited: HashMap<u64, Edited>) {
        for (avatar, banner) in edited.values_mut() {
            for url in [avatar, banner] {
                if url.as_deref().is_some_and(|u| !usable(u)) {
                    *url = None;
                }
            }
        }
        *self.edited.write().unwrap_or_else(PoisonError::into_inner) = edited;
    }

    fn edited(&self, user: u64) -> Edited {
        self.edited
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&user)
            .cloned()
            .unwrap_or_default()
    }

    /// EditUsers' avatar of `user`.
    pub fn avatar(&self, user: u64) -> Option<String> {
        self.edited(user).0
    }

    pub fn banner(&self, user: u64) -> Option<String> {
        if let Some(url) = self.edited(user).1 {
            return Some(url);
        }
        self.banners
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&user)
            .cloned()
    }

    /// Shows `url` for the decoration `asset`. `false`: no asset or the URL is not accepted.
    pub fn set_decoration(&self, asset: &str, url: &str) -> bool {
        let ok = !asset.is_empty() && usable(url);
        if ok {
            self.decorations
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(asset.to_string(), url.to_string());
            self.bump();
        }
        ok
    }

    /// Lets the client's own picture of the decoration `asset` show again.
    pub fn remove_decoration(&self, asset: &str) {
        let removed = self
            .decorations
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(asset)
            .is_some();
        if removed {
            self.bump();
        }
    }

    /// Puts the profile background of the user whose key is `key`. `false`: the URL is not
    /// accepted.
    pub fn set_profile(&self, key: &str, url: &str) -> bool {
        let ok = !key.is_empty() && usable(url);
        if ok {
            let old = self
                .profiles
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.to_string(), url.to_string());
            if old.as_deref() != Some(url) {
                self.bump();
            }
        }
        ok
    }

    /// Takes the profile background of the user whose key is `key` away.
    pub fn remove_profile(&self, key: &str) {
        let removed = self
            .profiles
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key)
            .is_some();
        if removed {
            self.bump();
        }
    }

    /// Makes `profiles` (key, URL) the whole list of profile backgrounds; a URL that is not
    /// accepted is left out.
    pub fn set_profiles(&self, profiles: Vec<(String, String)>) {
        let now: HashMap<String, String> = profiles
            .into_iter()
            .filter(|(key, url)| !key.is_empty() && usable(url))
            .collect();
        let mut held = self
            .profiles
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if *held != now {
            *held = now;
            drop(held);
            self.bump();
        }
    }

    /// Every profile background, by key.
    pub fn profiles(&self) -> Vec<(String, String)> {
        self.profiles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(key, url)| (key.clone(), url.clone()))
            .collect()
    }

    /// The picture behind `user`'s profile card, if they have one.
    pub fn profile(&self, user: u64) -> Option<String> {
        let profiles = self.profiles.read().unwrap_or_else(PoisonError::into_inner);
        if profiles.is_empty() {
            return None;
        }
        profiles.get(&crate::usrbg::banner_key(user)).cloned()
    }

    /// How many profile backgrounds are known.
    pub fn profile_count(&self) -> usize {
        self.profiles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Every banner override, by user id.
    pub fn banners(&self) -> Vec<(u64, String)> {
        self.banners
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(user, url)| (*user, url.clone()))
            .collect()
    }

    /// Every decoration override, by asset.
    pub fn decorations(&self) -> Vec<(String, String)> {
        self.decorations
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(asset, url)| (asset.clone(), url.clone()))
            .collect()
    }

    fn bump(&self) {
        *self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
        self.changed.notify_all();
    }

    /// How many changes there were so far.
    pub fn generation(&self) -> u64 {
        *self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits up to `limit` for a change after generation `seen`; returns the generation then.
    pub fn wait_changed(&self, seen: u64, limit: Duration) -> u64 {
        let guard = self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (guard, _) = self
            .changed
            .wait_timeout_while(guard, limit, |g| *g == seen)
            .unwrap_or_else(PoisonError::into_inner);
        *guard
    }

    pub fn decoration(&self, asset: &str) -> Option<String> {
        self.decorations
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(asset)
            .cloned()
    }

    /// The override of the decoration [`decoration_sku`] gave the product number `sku`.
    // Hashes every override on a decoration of ours: worth a map by number if Decor's users in
    // sight ever reach the thousands.
    pub fn decoration_of_sku(&self, sku: u64) -> Option<String> {
        if sku >> 48 != 0 {
            return None;
        }
        self.decorations
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(asset, _)| decoration_sku(asset) == sku)
            .map(|(_, url)| url.clone())
    }

    fn flag(&self, kind: Picture) -> &AtomicBool {
        match kind {
            Picture::Banner => &self.banner_hooked,
            Picture::Decoration => &self.decoration_hooked,
            Picture::Profile => &self.profile_hooked,
        }
    }

    /// Says that the picture URL hook's detour for `kind` reads these overrides in this process
    /// (an in-process launch on Phoenix).
    pub fn mark_hooked(&self, kind: Picture) {
        self.flag(kind).store(true, Ordering::Release);
    }

    fn remote(&self, kind: Picture) -> &AtomicUsize {
        match kind {
            Picture::Banner => &self.banner_remote,
            Picture::Decoration => &self.decoration_remote,
            Picture::Profile => &self.profile_remote,
        }
    }

    /// Says that a loader's detour for `kind` reads a copy of these overrides, pushed to it, until
    /// the guard is dropped (the proxy, while a loader is subscribed).
    pub fn hook_remotely(self: &Arc<Self>, kind: Picture) -> RemoteHook {
        self.remote(kind).fetch_add(1, Ordering::AcqRel);
        RemoteHook {
            model: self.clone(),
            kind,
        }
    }

    /// Whether the picture URL hook's detour for `kind` reads these overrides, here or as a copy
    /// a loader is pushed.
    pub fn hooked(&self, kind: Picture) -> bool {
        self.flag(kind).load(Ordering::Acquire) || self.remote(kind).load(Ordering::Acquire) > 0
    }

    pub fn is_empty(&self) -> bool {
        self.banners
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
            && self
                .decorations
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
            && self
                .profiles
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
    }
}

/// The overrides of this process, which the picture URL hook reads.
pub fn shared_pictures() -> Arc<PictureOverrides> {
    static SHARED: OnceLock<Arc<PictureOverrides>> = OnceLock::new();
    SHARED.get_or_init(Arc::default).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_banner_and_a_decoration_are_kept_by_their_keys() {
        let p = PictureOverrides::default();
        assert!(p.is_empty());
        assert!(p.set_banner(7, "https://example.org/b.png"));
        assert!(p.set_decoration("a_asset", "https://example.org/d.png"));
        assert!(!p.is_empty());
        assert_eq!(p.banner(7).as_deref(), Some("https://example.org/b.png"));
        assert_eq!(p.banner(8), None);
        assert_eq!(
            p.decoration("a_asset").as_deref(),
            Some("https://example.org/d.png")
        );
        assert_eq!(p.decoration("other"), None);
        assert_eq!(
            p.decoration_of_sku(decoration_sku("a_asset")).as_deref(),
            Some("https://example.org/d.png")
        );
        assert_eq!(p.decoration_of_sku(decoration_sku("other")), None);
        assert_eq!(p.decoration_of_sku(1_212_569_433_839_636_530), None);
        p.remove_banner(7);
        assert_eq!(p.banner(7), None);
        p.remove_decoration("a_asset");
        assert_eq!(p.decoration("a_asset"), None);
    }

    #[test]
    fn a_profile_background_is_found_by_the_users_key() {
        let p = PictureOverrides::default();
        let key = crate::usrbg::banner_key(5);
        let url =
            "https://raw.githubusercontent.com/phoecord/phoecord-banners/main/x-p-0123abcd.png";
        let g = p.generation();
        p.set_profiles(vec![
            (key.clone(), url.to_string()),
            ("other".into(), "http://not-https.org/a.png".into()),
        ]);
        assert!(p.generation() > g, "a change is counted");
        assert_eq!(p.profile(5).as_deref(), Some(url));
        assert_eq!(p.profile(6), None);
        assert_eq!(p.profiles().len(), 1, "a URL that is not https is left out");
        assert!(!p.is_empty());
        let g = p.generation();
        p.set_profiles(vec![(key.clone(), url.to_string())]);
        assert_eq!(p.generation(), g, "the same list again is no change");
        assert!(!p.set_profile("", url));
        p.remove_profile(&key);
        assert_eq!(p.profile(5), None);
        assert!(!p.hooked(Picture::Profile));
        p.mark_hooked(Picture::Profile);
        assert!(p.hooked(Picture::Profile));
        assert!(!p.hooked(Picture::Banner), "each kind on its own");
    }

    #[test]
    fn an_edited_users_pictures_go_first_and_are_not_pushed() {
        let p = PictureOverrides::default();
        assert!(p.set_banner(7, "https://example.org/usrbg.png"));
        let g = p.generation();
        let edited = (
            Some("https://example.org/a.png".to_string()),
            Some("https://example.org/b.png".to_string()),
        );
        p.set_edited([(7, edited), (8, (Some("http://x".into()), None))].into());
        assert_eq!(p.avatar(7).as_deref(), Some("https://example.org/a.png"));
        assert_eq!(p.banner(7).as_deref(), Some("https://example.org/b.png"));
        assert_eq!(p.avatar(8), None, "https only");
        assert_eq!(
            p.banners(),
            [(7, "https://example.org/usrbg.png".to_string())]
        );
        assert_eq!(p.generation(), g);
        p.set_edited(HashMap::new());
        assert_eq!(p.avatar(7), None);
        assert_eq!(
            p.banner(7).as_deref(),
            Some("https://example.org/usrbg.png")
        );
    }

    #[test]
    fn each_kind_is_hooked_on_its_own() {
        let p = PictureOverrides::default();
        assert!(!p.hooked(Picture::Banner) && !p.hooked(Picture::Decoration));
        p.mark_hooked(Picture::Banner);
        assert!(p.hooked(Picture::Banner));
        assert!(!p.hooked(Picture::Decoration));
        p.mark_hooked(Picture::Decoration);
        assert!(p.hooked(Picture::Decoration));
    }

    #[test]
    fn a_remote_hook_counts_while_it_is_held() {
        let p = Arc::new(PictureOverrides::default());
        let first = p.hook_remotely(Picture::Banner);
        let second = p.hook_remotely(Picture::Banner);
        assert!(p.hooked(Picture::Banner));
        assert!(!p.hooked(Picture::Decoration));
        drop(first);
        assert!(p.hooked(Picture::Banner), "another loader still reads it");
        drop(second);
        assert!(!p.hooked(Picture::Banner));
    }

    #[test]
    fn each_change_moves_the_generation_and_wakes_a_waiter() {
        let p = Arc::new(PictureOverrides::default());
        let g = p.generation();
        p.remove_banner(7);
        assert_eq!(p.generation(), g, "nothing was removed");
        assert!(!p.set_banner(7, "http://example.org/b.png"));
        assert_eq!(p.generation(), g, "a refused URL changes nothing");
        let seen = p.generation();
        let waiter = {
            let p = p.clone();
            std::thread::spawn(move || p.wait_changed(seen, Duration::from_secs(10)))
        };
        std::thread::sleep(Duration::from_millis(20));
        assert!(p.set_banner(7, "https://example.org/b.png"));
        assert_ne!(waiter.join().unwrap(), seen);
        assert_eq!(
            p.banners(),
            vec![(7, "https://example.org/b.png".to_string())]
        );
        let g = p.generation();
        p.remove_banner(7);
        assert!(p.set_decoration("a", "https://example.org/d.png"));
        p.remove_decoration("a");
        assert_eq!(p.generation(), g + 3);
        assert_eq!(p.wait_changed(g + 3, Duration::ZERO), g + 3);
    }

    #[test]
    fn only_clean_https_urls_are_accepted() {
        let p = PictureOverrides::default();
        let long = format!("https://example.org/{}", "a".repeat(MAX_URL));
        for bad in [
            "",
            "https://",
            "http://example.org/a.png",
            "file:///c:/a.png",
            "https://example.org/a b.png",
            "https://example.org/a\n.png",
            long.as_str(),
        ] {
            assert!(!p.set_banner(7, bad), "{bad:?}");
            assert!(!p.set_decoration("a", bad), "{bad:?}");
        }
        assert!(!p.set_decoration("", "https://example.org/a.png"));
        assert!(p.is_empty());
    }
}
