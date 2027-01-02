//! KeepBluetoothQuality: the phone's audio is set back from call mode while you are in no call.
//!
//! A thread of ours asks Android's `AudioManager` for its mode every few seconds while the plugin
//! is on. `MODE_IN_COMMUNICATION` with none of your accounts in a voice channel or a call (the
//! plugin follows that in the gateway) is Discord holding call mode with nothing to talk to: a
//! Bluetooth headset then sits in its mono call profile and everything else on the phone sounds
//! like a call. After a few seconds of that it is set back: the communication device cleared
//! (Android 12 and later), Bluetooth SCO stopped and the mode set to `MODE_NORMAL`, as Discord does
//! itself when a call ends.
//!
//! For a few seconds after joining or leaving a call nothing is touched, and in a call nothing
//! either unless the plugin's `inCalls` is on. Then, while a headset with a media profile (A2DP)
//! is connected, a call mode or SCO is set back the same way during the call: the voice goes to
//! the headset in stereo and the microphone is the phone's own, the only input Android has left
//! for it. The communication device is cleared rather than set to the built-in speaker: picking
//! that would move the voice to the speaker. When the headset goes or the setting is turned off
//! mid-call, call mode is set again.
//!
//! If Discord takes call mode back again and again, this stops with a line in the log (for the
//! rest of the start outside calls, until the call ends inside one), so the two never fight.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use phoecord_core::{SettingKind, SettingSpec, Val};
use phoecord_plugins::keep_bluetooth_quality::{IN_CALLS, PLUGIN_ID};

/// The plugin's settings on PhoeCord's page: the plugin is for Android alone, so the desktop's
/// list of settings does not have it.
pub fn specs(plugin: &str) -> Option<Vec<SettingSpec>> {
    (plugin == PLUGIN_ID).then(|| {
        vec![SettingSpec::new(
            IN_CALLS,
            SettingKind::Bool,
            Val::Bool(false),
            "setting-keep-bluetooth-quality-in-calls",
        )]
    })
}

/// `AudioManager.MODE_IN_COMMUNICATION`.
pub const MODE_IN_COMMUNICATION: i32 = 3;
/// `AudioManager.MODE_NORMAL`.
pub const MODE_NORMAL: i32 = 0;

/// How long after the last call ended call mode is left to Discord: it may still be leaving, or
/// joining the next one before the gateway says so.
const GRACE: Duration = Duration::from_secs(6);
/// Rounds in a row that have to see call mode before it is set back.
const ROUNDS: u32 = 2;
/// More resets than this within [`WINDOW`]: Discord wants call mode, and is left to it.
const MAX_RESETS: usize = 5;
const WINDOW: Duration = Duration::from_secs(120);

#[derive(Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    /// Set the audio back to normal.
    Reset,
    /// Still in a call that was set to normal here, and that should not be so any more: give it
    /// call mode again.
    Restore,
    /// Stop trying (for this start, or for this call); say so once.
    GiveUp,
}

/// What the phone's audio is at one round.
#[derive(Debug, Clone, Copy)]
pub struct Sound {
    /// `AudioManager.getMode()`.
    pub mode: i32,
    /// `AudioManager.isBluetoothScoOn()`.
    pub sco: bool,
    /// A headset with a media profile (A2DP) is connected.
    pub media_headset: bool,
}

#[derive(Debug, Default)]
pub struct Watcher {
    rounds: u32,
    resets: VecDeque<Instant>,
    gave_up: bool,
    /// As `resets` and `gave_up`, for the call going on; cleared when it ends.
    call_resets: VecDeque<Instant>,
    gave_up_call: bool,
    /// The call going on was set to normal by us.
    changed_call: bool,
}

impl Watcher {
    #[cfg(test)]
    fn gave_up(&self) -> bool {
        self.gave_up
    }

    /// One round at `now`: `free_since` is when the last call ended (`None`: in one now),
    /// `in_calls` the plugin's setting.
    pub fn step(
        &mut self,
        now: Instant,
        free_since: Option<Instant>,
        in_calls: bool,
        sound: Sound,
    ) -> Act {
        if let Some(since) = free_since {
            self.call_resets.clear();
            self.gave_up_call = false;
            self.changed_call = false;
            let free = now.saturating_duration_since(since) >= GRACE;
            if self.gave_up || !free || sound.mode != MODE_IN_COMMUNICATION {
                self.rounds = 0;
                return Act::Nothing;
            }
        } else if !(in_calls && sound.media_headset) {
            self.rounds = 0;
            return match std::mem::take(&mut self.changed_call) {
                true if sound.mode == MODE_NORMAL => Act::Restore,
                _ => Act::Nothing,
            };
        } else if self.gave_up_call || !(sound.mode == MODE_IN_COMMUNICATION || sound.sco) {
            self.rounds = 0;
            return Act::Nothing;
        }
        self.rounds += 1;
        if self.rounds < ROUNDS {
            return Act::Nothing;
        }
        self.rounds = 0;
        let (resets, gave_up) = match free_since {
            Some(_) => (&mut self.resets, &mut self.gave_up),
            None => (&mut self.call_resets, &mut self.gave_up_call),
        };
        while resets
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) > WINDOW)
        {
            resets.pop_front();
        }
        if resets.len() >= MAX_RESETS {
            *gave_up = true;
            return Act::GiveUp;
        }
        resets.push_back(now);
        if free_since.is_none() {
            self.changed_call = true;
        }
        Act::Reset
    }
}

#[cfg(target_os = "android")]
pub use android::run;

#[cfg(target_os = "android")]
mod android {
    use anyhow::bail;
    use jni_sys::{JNIEnv, jmethodID, jobject, jvalue};
    use phoecord_plugins::keep_bluetooth_quality::{PLUGIN_ID, voice_state};
    use std::ptr;
    use std::time::{Duration, Instant};

    use super::{Act, MODE_IN_COMMUNICATION, MODE_NORMAL, Sound, Watcher};
    use crate::calls::Calls;
    use crate::env::{self, checked, clear_exception, jni};
    use crate::log;

    /// How often the mode is asked while the plugin is on.
    const EVERY: Duration = Duration::from_secs(3);
    /// How often the switch is looked at while the plugin is off.
    const OFF_EVERY: Duration = Duration::from_secs(10);
    /// `AudioManager.GET_DEVICES_OUTPUTS`.
    const OUTPUTS: i32 = 2;
    /// `AudioDeviceInfo.TYPE_BLUETOOTH_A2DP`.
    const TYPE_A2DP: i32 = 8;

    struct Audio {
        manager: jobject,
        get_mode: jmethodID,
        set_mode: jmethodID,
        stop_sco: jmethodID,
        set_sco: jmethodID,
        is_sco: jmethodID,
        get_devices: jmethodID,
        device_type: jmethodID,
        /// Android 12 and later.
        clear_device: Option<jmethodID>,
    }

    /// Watches the audio mode for as long as the app runs.
    ///
    /// # Safety
    /// `env` is the current thread's, with no exception pending, and stays attached for as long as
    /// this runs; `application` is a live reference on it.
    pub unsafe fn run(env: *mut JNIEnv, application: jobject, calls: &Calls) -> anyhow::Result<()> {
        // SAFETY: by the contract above.
        let audio = unsafe { audio(env, application) }?;
        let mut watcher = Watcher::default();
        loop {
            if !calls.plugin_on(PLUGIN_ID) {
                std::thread::sleep(OFF_EVERY);
                continue;
            }
            std::thread::sleep(EVERY);
            let state = voice_state();
            let (free_since, in_calls) = (state.free_since(), state.in_calls());
            // SAFETY: as this function's contract.
            let sound = unsafe { sound(env, &audio, free_since.is_none() && in_calls) }?;
            match watcher.step(Instant::now(), free_since, in_calls, sound) {
                Act::Nothing => {}
                Act::Reset => {
                    // SAFETY: as above.
                    unsafe { reset(env, &audio) };
                    log::line(match free_since {
                        Some(_) => "bluetooth: call mode while in no call, set back to normal",
                        None => {
                            "bluetooth: in a call, set back to media sound; the phone's \
                             microphone is used"
                        }
                    });
                }
                Act::Restore => {
                    // SAFETY: as above.
                    unsafe { set_mode(env, &audio, MODE_IN_COMMUNICATION) };
                    log::line("bluetooth: call mode given back to the call");
                }
                Act::GiveUp => {
                    log::line(match free_since {
                        Some(_) => {
                            "bluetooth: Discord keeps taking call mode back, left to it until the \
                             next start"
                        }
                        None => {
                            "bluetooth: Discord keeps taking call mode back, left to it until this \
                             call ends"
                        }
                    });
                }
            }
        }
    }

    /// The audio now. The list of devices is read only when `headset` is asked for.
    ///
    /// # Safety
    /// As [`run`].
    unsafe fn sound(env: *mut JNIEnv, audio: &Audio, headset: bool) -> anyhow::Result<Sound> {
        // SAFETY: each method is the manager's and takes and returns what is given here; every
        // local reference made is deleted, so none piles up on this thread.
        unsafe {
            let mode = jni!(
                env,
                CallIntMethodA,
                audio.manager,
                audio.get_mode,
                ptr::null()
            );
            if clear_exception(env) {
                bail!("the audio mode cannot be read");
            }
            let sco = jni!(
                env,
                CallBooleanMethodA,
                audio.manager,
                audio.is_sco,
                ptr::null()
            );
            let sco = !clear_exception(env) && sco;
            let mut media_headset = false;
            if headset {
                let outputs = [jvalue { i: OUTPUTS }];
                let list = env::call(env, audio.manager, audio.get_devices, &outputs, "devices")?;
                for i in 0..jni!(env, GetArrayLength, list) {
                    let device = jni!(env, GetObjectArrayElement, list, i);
                    if clear_exception(env) || device.is_null() {
                        break;
                    }
                    let kind = jni!(env, CallIntMethodA, device, audio.device_type, ptr::null());
                    media_headset |= !clear_exception(env) && kind == TYPE_A2DP;
                    jni!(env, DeleteLocalRef, device);
                }
                jni!(env, DeleteLocalRef, list);
            }
            Ok(Sound {
                mode,
                sco,
                media_headset,
            })
        }
    }

    /// # Safety
    /// As [`run`].
    unsafe fn audio(env: *mut JNIEnv, application: jobject) -> anyhow::Result<Audio> {
        // SAFETY: every id is looked up on the class it is used with and has the signature it is
        // called by, and no exception stays behind.
        unsafe {
            let context = env::system_class(env, c"android/content/Context")?;
            let service = env::method(
                env,
                context,
                c"getSystemService",
                c"(Ljava/lang/String;)Ljava/lang/Object;",
            )?;
            let name = jni!(env, NewStringUTF, c"audio".as_ptr());
            let name = checked(env, name, "string")?;
            let manager = env::call(env, application, service, &[jvalue { l: name }], "audio")?;
            let class = env::system_class(env, c"android/media/AudioManager")?;
            let clear_device = jni!(
                env,
                GetMethodID,
                class,
                c"clearCommunicationDevice".as_ptr(),
                c"()V".as_ptr()
            );
            let clear_device =
                (!clear_exception(env) && !clear_device.is_null()).then_some(clear_device);
            let device = env::system_class(env, c"android/media/AudioDeviceInfo")?;
            Ok(Audio {
                is_sco: env::method(env, class, c"isBluetoothScoOn", c"()Z")?,
                get_devices: env::method(
                    env,
                    class,
                    c"getDevices",
                    c"(I)[Landroid/media/AudioDeviceInfo;",
                )?,
                device_type: env::method(env, device, c"getType", c"()I")?,
                manager,
                get_mode: env::method(env, class, c"getMode", c"()I")?,
                set_mode: env::method(env, class, c"setMode", c"(I)V")?,
                stop_sco: env::method(env, class, c"stopBluetoothSco", c"()V")?,
                set_sco: env::method(env, class, c"setBluetoothScoOn", c"(Z)V")?,
                clear_device,
            })
        }
    }

    /// What Discord does itself when a call ends. A refused step is passed over.
    ///
    /// # Safety
    /// As [`run`].
    unsafe fn reset(env: *mut JNIEnv, audio: &Audio) {
        // SAFETY: each method is the manager's, takes what is given and returns nothing.
        unsafe {
            if let Some(clear) = audio.clear_device {
                jni!(env, CallVoidMethodA, audio.manager, clear, ptr::null());
                clear_exception(env);
            }
            jni!(
                env,
                CallVoidMethodA,
                audio.manager,
                audio.stop_sco,
                ptr::null()
            );
            clear_exception(env);
            let off = [jvalue { z: false }];
            jni!(
                env,
                CallVoidMethodA,
                audio.manager,
                audio.set_sco,
                off.as_ptr()
            );
            clear_exception(env);
            set_mode(env, audio, MODE_NORMAL);
        }
    }

    /// # Safety
    /// As [`run`].
    unsafe fn set_mode(env: *mut JNIEnv, audio: &Audio, mode: i32) {
        let mode = [jvalue { i: mode }];
        // SAFETY: the method is the manager's, takes an int and returns nothing.
        unsafe {
            jni!(
                env,
                CallVoidMethodA,
                audio.manager,
                audio.set_mode,
                mode.as_ptr()
            );
            clear_exception(env);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    fn mode(mode: i32) -> Sound {
        Sound {
            mode,
            sco: false,
            media_headset: true,
        }
    }

    #[test]
    fn call_mode_outside_a_call_is_set_back_after_two_rounds() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let free = Some(start);
        assert_eq!(
            w.step(at(start, 7), free, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 10), free, false, mode(MODE_IN_COMMUNICATION)),
            Act::Reset
        );
        assert_eq!(
            w.step(at(start, 13), free, false, mode(MODE_NORMAL)),
            Act::Nothing
        );
    }

    #[test]
    fn in_a_call_and_just_after_it_nothing_is_touched() {
        let start = Instant::now();
        let mut w = Watcher::default();
        for s in [3, 6, 9, 12] {
            assert_eq!(
                w.step(at(start, s), None, false, mode(MODE_IN_COMMUNICATION)),
                Act::Nothing
            );
        }
        // Left at 12: the grace runs till 18.
        let left = Some(at(start, 12));
        assert_eq!(
            w.step(at(start, 15), left, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 17), left, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 18), left, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 21), left, false, mode(MODE_IN_COMMUNICATION)),
            Act::Reset
        );
    }

    #[test]
    fn a_normal_round_starts_the_count_again() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let free = Some(start);
        assert_eq!(
            w.step(at(start, 10), free, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 13), free, false, mode(MODE_NORMAL)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 16), free, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
        assert_eq!(
            w.step(at(start, 19), free, false, mode(MODE_IN_COMMUNICATION)),
            Act::Reset
        );
    }

    #[test]
    fn it_stops_when_discord_keeps_taking_call_mode_back() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let free = Some(start);
        let mut resets = 0;
        let mut s = 10;
        loop {
            match w.step(at(start, s), free, false, mode(MODE_IN_COMMUNICATION)) {
                Act::Reset => resets += 1,
                Act::GiveUp => break,
                Act::Nothing | Act::Restore => {}
            }
            s += 3;
            assert!(s < 200, "never gave up");
        }
        assert_eq!(resets, MAX_RESETS);
        assert!(w.gave_up());
        assert_eq!(
            w.step(at(start, s + 3), free, false, mode(MODE_IN_COMMUNICATION)),
            Act::Nothing
        );
    }

    #[test]
    fn resets_far_apart_go_on_for_good() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let free = Some(start);
        for n in 0..20u64 {
            let s = 10 + n * 60;
            assert_eq!(
                w.step(at(start, s), free, false, mode(MODE_IN_COMMUNICATION)),
                Act::Nothing
            );
            assert_eq!(
                w.step(at(start, s + 3), free, false, mode(MODE_IN_COMMUNICATION)),
                Act::Reset
            );
            assert_eq!(
                w.step(at(start, s + 6), free, false, mode(MODE_NORMAL)),
                Act::Nothing
            );
        }
    }

    #[test]
    fn in_a_call_the_setting_keeps_media_sound() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let call = mode(MODE_IN_COMMUNICATION);
        assert_eq!(w.step(at(start, 3), None, true, call), Act::Nothing);
        assert_eq!(w.step(at(start, 6), None, true, call), Act::Reset);
        assert_eq!(
            w.step(at(start, 9), None, true, mode(MODE_NORMAL)),
            Act::Nothing
        );
        // SCO alone is the call profile as well.
        let sco = Sound {
            sco: true,
            ..mode(MODE_NORMAL)
        };
        assert_eq!(w.step(at(start, 12), None, true, sco), Act::Nothing);
        assert_eq!(w.step(at(start, 15), None, true, sco), Act::Reset);
    }

    #[test]
    fn without_a_media_headset_a_call_is_left_alone() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let phone = Sound {
            media_headset: false,
            ..mode(MODE_IN_COMMUNICATION)
        };
        for s in [3, 6, 9, 12] {
            assert_eq!(w.step(at(start, s), None, true, phone), Act::Nothing);
        }
    }

    #[test]
    fn a_call_gets_its_mode_back_when_the_headset_or_setting_goes() {
        let start = Instant::now();
        for (setting, headset) in [(false, true), (true, false)] {
            let mut w = Watcher::default();
            let call = mode(MODE_IN_COMMUNICATION);
            w.step(at(start, 3), None, true, call);
            assert_eq!(w.step(at(start, 6), None, true, call), Act::Reset);
            let after = Sound {
                media_headset: headset,
                ..mode(MODE_NORMAL)
            };
            assert_eq!(w.step(at(start, 9), None, setting, after), Act::Restore);
            assert_eq!(w.step(at(start, 12), None, setting, after), Act::Nothing);
        }
    }

    #[test]
    fn giving_up_in_a_call_ends_with_the_call() {
        let start = Instant::now();
        let mut w = Watcher::default();
        let call = mode(MODE_IN_COMMUNICATION);
        let mut s = 3;
        while w.step(at(start, s), None, true, call) != Act::GiveUp {
            s += 3;
            assert!(s < 200, "never gave up");
        }
        assert_eq!(w.step(at(start, s + 3), None, true, call), Act::Nothing);
        let left = Some(at(start, s + 6));
        assert_eq!(
            w.step(at(start, s + 6), left, true, mode(MODE_NORMAL)),
            Act::Nothing
        );
        assert_eq!(w.step(at(start, s + 9), None, true, call), Act::Nothing);
        assert_eq!(w.step(at(start, s + 12), None, true, call), Act::Reset);
    }
}
