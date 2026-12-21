//! Only the focused Phoenix window supplies chords. Never store input events.
//! Canonical names use Windows virtual keys so Ctrl+W works on a Cyrillic layout.
use phoecord_plugins::channel_tabs::{ID, SHORTCUTS};
use phoecord_transport::config::Config;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    key: u8,
    mods: u8,
}

fn name(key: u8) -> Option<String> {
    Some(
        match key {
            b'A'..=b'Z' | b'0'..=b'9' => return Some(char::from(key).to_string()),
            112..=135 => return Some(format!("F{}", key - 111)),
            96..=105 => return Some(format!("Num{}", key - 96)),
            9 => "Tab",
            32 => "Space",
            33 => "PageUp",
            34 => "PageDown",
            35 => "End",
            36 => "Home",
            37 => "Left",
            38 => "Up",
            39 => "Right",
            40 => "Down",
            45 => "Insert",
            46 => "Delete",
            186 => ";",
            187 => "=",
            188 => ",",
            189 => "-",
            190 => ".",
            191 => "/",
            192 => "`",
            219 => "[",
            220 => "Backslash",
            221 => "]",
            222 => "'",
            _ => return None,
        }
        .into(),
    )
}

impl Chord {
    // ctrl=1, shift=2, alt=4. Protect ordinary text, AltGr, OS switching,
    // common editing keys and Discord's quick switcher.
    pub fn new(key: u8, mods: u8) -> Option<Self> {
        let function = (112..=135).contains(&key);
        if mods > 7
            || mods & 5 == 5
            || (!function && mods & 5 == 0)
            || (mods & 4 != 0 && matches!(key, 9 | 32 | 115))
            || (mods == 1
                && matches!(
                    key,
                    b'A' | b'C' | b'V' | b'X' | b'Z' | b'Y' | b'K' | 35..=40 | 46
                ))
            || (mods == 3 && matches!(key, b'V' | b'Z' | 35..=40))
            || key == 123
        {
            return None;
        }
        name(key)?;
        Some(Self { key, mods })
    }
    pub fn text(self) -> String {
        let mut s = String::new();
        for (bit, label) in [(1, "Ctrl+"), (2, "Shift+"), (4, "Alt+")] {
            if self.mods & bit != 0 {
                s.push_str(label);
            }
        }
        s.push_str(&name(self.key).unwrap_or_default());
        s
    }
    fn parse(text: &str) -> Option<Self> {
        let mut mods = 0;
        let mut rest = text;
        while let Some((m, tail)) = rest.split_once('+') {
            let bit = match m {
                "Ctrl" => 1,
                "Shift" => 2,
                "Alt" => 4,
                _ => return None,
            };
            if mods & bit != 0 {
                return None;
            }
            mods |= bit;
            rest = tail;
        }
        let key = match rest.as_bytes() {
            [k @ (b'A'..=b'Z' | b'0'..=b'9')] => *k,
            _ => (9..=222).find(|&k| name(k).as_deref() == Some(rest))?,
        };
        Self::new(key, mods)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bindings(pub [Option<Chord>; SHORTCUTS.len()]);
impl Bindings {
    pub fn load(c: &Config) -> Self {
        let explicit = SHORTCUTS.map(|(key, _, _)| c.plugins.get(ID).and_then(|t| t.get(key)));
        let mut keys = std::array::from_fn(|i| {
            Chord::parse(explicit[i].map_or(SHORTCUTS[i].1, |v| v.as_str().unwrap_or("")))
        });
        // A newly introduced default must never shadow an explicit binding.
        for i in 0..keys.len() {
            if explicit[i].is_none()
                && (0..keys.len()).any(|j| explicit[j].is_some() && keys[j] == keys[i])
            {
                keys[i] = None;
            }
        }
        Self(keys)
    }
    pub fn conflict(&self, index: usize, chord: Chord) -> bool {
        self.0
            .iter()
            .enumerate()
            .any(|(i, c)| i != index && *c == Some(chord))
    }
    pub fn action(&self, chord: Chord) -> Option<usize> {
        let i = self.0.iter().position(|c| *c == Some(chord))?;
        (!self.conflict(i, chord)).then_some(i)
    }
    pub fn default_for(i: usize) -> Option<Chord> {
        Chord::parse(SHORTCUTS.get(i)?.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    Record,
    Reset,
    Disable,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Listening(usize, Instant),
    Captured(usize, Option<Chord>),
    Error(usize, &'static str),
    Cancelled,
}
thread_local! {pub static RECORDER:Cell<State>=const{Cell::new(State::Idle)};}

pub fn poll() -> State {
    let state = RECORDER.get();
    if matches!(state,State::Listening(_,t) if t.elapsed()>Duration::from_secs(12)) {
        RECORDER.set(State::Cancelled);
    }
    RECORDER.get()
}
pub fn recording() -> bool {
    matches!(
        poll(),
        State::Listening(..) | State::Captured(..) | State::Cancelled
    )
}
pub fn cancel() {
    if recording() {
        RECORDER.set(State::Cancelled);
    }
}
pub fn capture(key: u8, mods: u8) -> bool {
    let State::Listening(i, _) = poll() else {
        return false;
    };
    match key {
        27 => cancel(),
        16..=18 | 91 | 92 | 160..=165 => return false,
        _ => RECORDER.set(State::Captured(i, Chord::new(key, mods))),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_roundtrip_and_duplicates_do_not_fire() {
        let mut b = Bindings::load(&Config::default());
        for (i, (_, default, _)) in SHORTCUTS.into_iter().enumerate() {
            let c = b.0[i].unwrap();
            assert_eq!(c.text(), default);
            assert_eq!(b.action(c), Some(i));
        }
        b.0[1] = b.0[0];
        assert_eq!(b.action(b.0[0].unwrap()), None);
        for mods in 0..8 {
            for k in 0..=255 {
                if let Some(c) = Chord::new(k, mods) {
                    assert_eq!(Chord::parse(&c.text()), Some(c));
                }
            }
        }
    }
    #[test]
    fn saved_binding_wins_over_new_default() {
        let mut c = Config::default();
        c.plugins
            .entry(ID.into())
            .or_default()
            .insert("closeShortcut".into(), "Ctrl+Q".into());
        let b = Bindings::load(&c);
        assert_eq!(b.0[2], None);
        assert_eq!(b.action(Chord::parse("Ctrl+Q").unwrap()), Some(0));
    }
    #[test]
    fn recorder_never_binds_plain_text_or_editor_commands() {
        for (k, m) in [
            (b'A', 0),
            (b'T', 2),
            (b'C', 1),
            (b'V', 3),
            (9, 4),
            (115, 4),
            (b'Q', 5),
            (13, 1),
        ] {
            assert!(Chord::new(k, m).is_none());
        }
        RECORDER.set(State::Listening(2, Instant::now()));
        assert!(!capture(17, 1));
        assert!(capture(b'G', 3));
        assert_eq!(poll(), State::Captured(2, Chord::parse("Ctrl+Shift+G")));
        RECORDER.set(State::Listening(0, Instant::now()));
        assert!(capture(27, 0));
        assert_eq!(poll(), State::Cancelled);
        RECORDER.set(State::Idle);
    }
}
