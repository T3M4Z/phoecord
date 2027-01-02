//! VoicePing: your own ping to the voice server, from the keepalive packets the voice engine
//! exchanges with it (`hooks::voice_flow` sees them leave and come back). This module needs no
//! OS: the packet, the samples of each connection, what is shown and when a warning is due.
//!
//! The packet is eight bytes: `13 37`, `ca fe` in a request or `f0 0d` in its answer, and a
//! number that the answer repeats. This is your own round trip: the voice server tells a client
//! nobody else's. With `others`, how each member's voice reaches you (lost packets and jitter of
//! their stream, not their ping) is shown over their row ([`crate::voice_quality`]).
//!
//! ```toml
//! [plugins.voice_ping]
//! enabled = true
//! warnMs = 150     # from this many milliseconds the ping is shown as poor
//! showGraph = true
//! notify = true    # one notification when the connection turns bad
//! others = false   # over a call member's row: how their voice reaches you
//! ```

use phoecord_transport::config::Config;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The table in `config.toml`.
pub const ID: &str = "voice_ping";

/// Samples kept for the graph.
const HISTORY: usize = 12;
/// Requests waiting for an answer, per connection.
const PENDING: usize = 16;
/// Connections followed at once: a call, and a stream or two.
const CONNECTIONS: usize = 4;
/// A connection with no request for this long is over.
const GONE_MS: u64 = 15_000;
/// Requests unanswered for this long: the connection does not answer.
const SILENT_MS: u64 = 8_000;
/// This many samples in a row over the limit (or silence) warn.
const BAD_SAMPLES: usize = 3;
/// After a warning, the next one waits until the ping was fine for this long.
const REARM_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Request,
    Answer,
}

/// The keepalive in the first eight bytes of a packet of eight bytes.
pub fn packet(bytes: [u8; 8]) -> Option<(Kind, u32)> {
    let [0x13, 0x37, a, b, c, d, e, f] = bytes else {
        return None;
    };
    let kind = match (a, b) {
        (0xca, 0xfe) => Kind::Request,
        (0xf0, 0x0d) => Kind::Answer,
        _ => return None,
    };
    Some((kind, u32::from_be_bytes([c, d, e, f])))
}

/// One connection's requests and answers. Times are milliseconds of any steady clock.
struct Connection {
    socket: usize,
    first: u64,
    last: u64,
    /// When the oldest request without an answer since the last answer left.
    waiting_since: Option<u64>,
    pending: VecDeque<(u32, u64)>,
    samples: VecDeque<u32>,
}

/// What is shown of the connection in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The newest ping, in milliseconds; `None` before the first answer.
    pub ping: Option<u32>,
    /// The newest pings, the oldest first.
    pub history: Vec<u32>,
    /// The server has not answered for a while.
    pub silent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Good,
    /// At or over the limit, under twice it.
    Poor,
    /// Twice the limit, or no answer.
    Bad,
}

impl Reading {
    pub fn quality(&self, warn_ms: u32) -> Quality {
        match self.ping {
            _ if self.silent => Quality::Bad,
            Some(p) if p >= warn_ms.saturating_mul(2) => Quality::Bad,
            Some(p) if p >= warn_ms => Quality::Poor,
            _ => Quality::Good,
        }
    }

    /// Whether the last few pings say the connection is bad, not one stray packet.
    fn stays_bad(&self, warn_ms: u32) -> bool {
        self.silent
            || (self.history.len() >= BAD_SAMPLES
                && self
                    .history
                    .iter()
                    .rev()
                    .take(BAD_SAMPLES)
                    .all(|&p| p >= warn_ms))
    }
}

#[derive(Default)]
pub struct Tracker {
    connections: Vec<Connection>,
}

impl Tracker {
    pub const fn new() -> Tracker {
        Tracker {
            connections: Vec::new(),
        }
    }

    /// A request left `socket`.
    pub fn sent(&mut self, socket: usize, number: u32, now: u64) {
        self.connections
            .retain(|c| now.saturating_sub(c.last) <= GONE_MS);
        let at = match self.connections.iter().position(|c| c.socket == socket) {
            Some(at) => at,
            None => {
                if self.connections.len() >= CONNECTIONS {
                    return;
                }
                self.connections.push(Connection {
                    socket,
                    first: now,
                    last: now,
                    waiting_since: None,
                    pending: VecDeque::new(),
                    samples: VecDeque::new(),
                });
                self.connections.len() - 1
            }
        };
        let c = &mut self.connections[at];
        c.last = now;
        c.waiting_since.get_or_insert(now);
        c.pending.retain(|&(n, _)| n != number);
        if c.pending.len() >= PENDING {
            c.pending.pop_front();
        }
        c.pending.push_back((number, now));
    }

    /// An answer came to `socket`; whether it was to a request seen leaving.
    pub fn answered(&mut self, socket: usize, number: u32, now: u64) -> bool {
        let Some(c) = self.connections.iter_mut().find(|c| c.socket == socket) else {
            return false;
        };
        let Some(at) = c.pending.iter().position(|&(n, _)| n == number) else {
            return false;
        };
        let (_, sent) = c.pending.remove(at).unwrap_or_default();
        c.waiting_since = None;
        if c.samples.len() >= HISTORY {
            c.samples.pop_front();
        }
        c.samples
            .push_back(u32::try_from(now.saturating_sub(sent)).unwrap_or(u32::MAX));
        true
    }

    /// The call's connection: of those still sending, the one that began first (a stream's comes
    /// later); `None` out of a call.
    pub fn reading(&self, now: u64) -> Option<Reading> {
        let c = self
            .connections
            .iter()
            .filter(|c| now.saturating_sub(c.last) <= GONE_MS)
            .min_by_key(|c| c.first)?;
        Some(Reading {
            ping: c.samples.back().copied(),
            history: c.samples.iter().copied().collect(),
            silent: c
                .waiting_since
                .is_some_and(|since| now.saturating_sub(since) >= SILENT_MS),
        })
    }
}

/// When a warning is due: once per bad spell.
#[derive(Default)]
pub struct Alarm {
    warned: bool,
    fine_since: Option<u64>,
}

impl Alarm {
    /// Whether to warn now.
    pub fn step(&mut self, reading: &Reading, warn_ms: u32, now: u64) -> bool {
        if reading.stays_bad(warn_ms) {
            self.fine_since = None;
            return !std::mem::replace(&mut self.warned, true);
        }
        let since = *self.fine_since.get_or_insert(now);
        if now.saturating_sub(since) >= REARM_MS {
            self.warned = false;
        }
        false
    }
}

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker::new());

/// Milliseconds since the first call, the clock of the samples.
pub fn clock() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    u64::try_from(
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
}

/// The process's samples.
pub fn shared() -> MutexGuard<'static, Tracker> {
    TRACKER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the settings ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub warn_ms: u32,
    pub graph: bool,
    pub notify: bool,
    /// How each member's voice reaches you, over their row.
    pub others: bool,
}

/// The options of `config`; `None` unless the table is enabled.
pub fn wanted(config: &Config) -> Option<Options> {
    if !config.is_enabled(ID) {
        return None;
    }
    let get = |key: &str| config.plugins.get(ID).and_then(|table| table.get(key));
    let warn = get("warnMs")
        .and_then(|v| v.as_integer())
        .unwrap_or(150)
        .clamp(10, 5_000);
    Some(Options {
        warn_ms: u32::try_from(warn).unwrap_or(150),
        graph: get("showGraph").and_then(|v| v.as_bool()).unwrap_or(true),
        notify: get("notify").and_then(|v| v.as_bool()).unwrap_or(true),
        others: get("others").and_then(|v| v.as_bool()).unwrap_or(false),
    })
}

/// The bars of the graph, low to high.
static BARS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// The bar of a ping: the top one is twice the limit and over.
fn bar(ping: u32, warn_ms: u32) -> &'static str {
    let top = u64::from(warn_ms.max(1)) * 2;
    BARS[(u64::from(ping).min(top) * 7 / top) as usize]
}

/// The pieces of the chip, in the order they are drawn: `⚠ `, the ping, ` ms`, the graph. All
/// fixed strings: a text element's string is never freed.
pub fn pieces(reading: &Reading, options: Options) -> Vec<&'static str> {
    use crate::ui::call_timer::{padded, plain};
    let mut out = Vec::new();
    if reading.quality(options.warn_ms) != Quality::Good {
        out.push("⚠ ");
    }
    match reading.ping {
        // Up to four digits, from the call timer's fixed strings.
        Some(p) if !reading.silent => {
            let p = u64::from(p.min(9_999));
            if p >= 100 {
                out.push(plain(p / 100));
                out.push(padded(p % 100));
            } else {
                out.push(plain(p));
            }
            out.push(" ms");
        }
        _ => out.push("… ms"),
    }
    if options.graph && !reading.history.is_empty() {
        out.push("  ");
        out.extend(reading.history.iter().map(|&p| bar(p, options.warn_ms)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: Options = Options {
        warn_ms: 100,
        graph: true,
        notify: true,
        others: false,
    };

    #[test]
    fn others_is_off_until_switched_on() {
        let config = |text: &str| -> Config { toml::from_str(text).unwrap() };
        let on = "[plugins.voice_ping]\nenabled = true\n";
        assert_eq!(wanted(&config(on)).map(|o| o.others), Some(false));
        let others = format!("{on}others = true\n");
        assert_eq!(wanted(&config(&others)).map(|o| o.others), Some(true));
        assert_eq!(wanted(&config("")), None);
    }

    #[test]
    fn only_the_keepalive_is_read() {
        assert_eq!(
            packet([0x13, 0x37, 0xca, 0xfe, 0, 0, 1, 2]),
            Some((Kind::Request, 258))
        );
        assert_eq!(
            packet([0x13, 0x37, 0xf0, 0x0d, 0, 0, 0, 7]),
            Some((Kind::Answer, 7))
        );
        assert_eq!(packet([0x13, 0x37, 0, 0, 0, 0, 0, 1]), None);
        assert_eq!(packet([0x90, 0x78, 0xca, 0xfe, 0, 0, 0, 1]), None);
    }

    #[test]
    fn an_answer_gives_the_time_of_its_own_request() {
        let mut t = Tracker::new();
        assert!(t.reading(0).is_none(), "no call");
        t.sent(1, 5, 1_000);
        assert_eq!(t.reading(1_000).unwrap().ping, None);
        t.sent(1, 6, 1_500);
        assert!(!t.answered(1, 9, 1_600), "no such request");
        assert!(!t.answered(2, 5, 1_600), "another socket");
        assert!(t.answered(1, 5, 1_042));
        assert_eq!(t.reading(1_600).unwrap().ping, Some(42));
        assert!(!t.answered(1, 5, 1_700), "answered once");
    }

    #[test]
    fn the_call_is_shown_not_the_stream_and_ends_with_it() {
        let mut t = Tracker::new();
        t.sent(1, 0, 0);
        t.answered(1, 0, 20);
        t.sent(2, 0, 5_000);
        t.answered(2, 0, 5_300);
        t.sent(1, 1, 6_000);
        t.answered(1, 1, 6_021);
        assert_eq!(t.reading(6_100).unwrap().history, [20, 21]);
        assert!(t.reading(6_000 + GONE_MS + 1).is_none());
    }

    #[test]
    fn no_answer_for_a_while_is_silence() {
        let mut t = Tracker::new();
        t.sent(1, 0, 0);
        t.answered(1, 0, 10);
        t.sent(1, 1, 5_000);
        assert!(!t.reading(10_000).unwrap().silent);
        t.sent(1, 2, 10_000);
        assert!(t.reading(13_000).unwrap().silent);
        t.answered(1, 2, 13_100);
        assert!(!t.reading(13_100).unwrap().silent);
    }

    fn reading(history: &[u32]) -> Reading {
        Reading {
            ping: history.last().copied(),
            history: history.to_vec(),
            silent: false,
        }
    }

    #[test]
    fn a_warning_comes_once_for_a_bad_spell() {
        let mut alarm = Alarm::default();
        assert!(
            !alarm.step(&reading(&[10, 300]), 100, 0),
            "one stray packet"
        );
        assert!(alarm.step(&reading(&[300, 300, 300]), 100, 1_000));
        assert!(!alarm.step(&reading(&[300, 300, 300]), 100, 2_000));
        assert!(!alarm.step(&reading(&[10]), 100, 3_000));
        assert!(!alarm.step(&reading(&[300, 300, 300]), 100, 4_000));
        assert!(!alarm.step(&reading(&[10]), 100, 5_000));
        assert!(!alarm.step(&reading(&[10]), 100, 5_000 + REARM_MS));
        assert!(alarm.step(&reading(&[300, 300, 300]), 100, 6_000 + REARM_MS));
    }

    #[test]
    fn the_chip_reads_as_a_ping_with_its_graph() {
        let text = |r: &Reading, o| pieces(r, o).concat();
        assert_eq!(text(&reading(&[0, 100, 200]), OPTIONS), "⚠ 200 ms  ▁▄█");
        let plain_options = Options {
            graph: false,
            ..OPTIONS
        };
        assert_eq!(text(&reading(&[7]), plain_options), "7 ms");
        assert_eq!(text(&reading(&[105]), plain_options), "⚠ 105 ms");
        assert_eq!(text(&reading(&[]), OPTIONS), "… ms");
        assert_eq!(reading(&[250]).quality(100), Quality::Bad);
        assert_eq!(reading(&[150]).quality(100), Quality::Poor);
    }
}
