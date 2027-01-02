//! VoicePing's `others`: how well each call member's voice reaches you. This module needs no OS:
//! the packets, the streams, who sends which, and what is shown.
//!
//! **What can be known.** A client in a Discord call talks to one voice server, never to the other
//! members. Their voice comes through that server, and the RTCP reports a client gets back are the
//! server's reports on what *you* send, so the only round trip a client can measure is its own
//! (the keepalive ping, [`crate::voice_ping`]). Nobody's ping to anybody else is in what a client
//! receives. What a client does see of each member is their audio stream as it arrives: every RTP
//! packet carries its stream's SSRC, a sequence number and a timestamp in the clear (the voice is
//! encrypted, the header is not). From those, as RFC 3550 counts them:
//! - **lost**: the share of their packets that never came, from the gaps in the sequence numbers;
//! - **jitter**: how unevenly they come, the interarrival jitter in milliseconds.
//!
//! Both are of the whole way from their computer through the voice server to yours, so a bad
//! number may be their connection, yours or the server's. The voice gateway says which user sends
//! which SSRC (`SPEAKING`, op 5), which `hooks::voice_gateway` reads.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Discord's payload type for Opus voice.
pub const OPUS: u8 = 0x78;
/// Opus timestamps count 48 000 per second.
const RATE_PER_MS: i64 = 48;
/// The packet counts are kept in steps of this long.
const STEP_MS: u64 = 2_000;
/// Steps kept: the share lost is over the last ten seconds.
const STEPS: usize = 5;
/// A gap this long is a pause in talking, not jitter: the next packet starts the count again.
const PAUSE_MS: u64 = 250;
/// Packets needed in the steps kept before a share is shown.
const ENOUGH: u32 = 50;
/// A stream with no packet for this long is forgotten.
const GONE_MS: u64 = 120_000;
/// Streams followed at once.
const STREAMS: usize = 64;

/// The fields of an RTP header that are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rtp {
    pub seq: u16,
    pub timestamp: u32,
    pub ssrc: u32,
}

/// The header of a voice packet: version 2, payload type [`OPUS`]. RTCP, video and anything else
/// is `None`.
pub fn rtp(head: &[u8; 12]) -> Option<Rtp> {
    if head[0] >> 6 != 2 || head[1] & 0x7f != OPUS {
        return None;
    }
    let word = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    Some(Rtp {
        seq: u16::from_be_bytes([head[2], head[3]]),
        timestamp: word(4),
        ssrc: word(8),
    })
}

#[derive(Clone, Copy, Debug, Default)]
struct Step {
    expected: u32,
    received: u32,
}

/// One member's audio stream.
#[derive(Debug)]
struct Stream {
    /// The highest sequence number, counting wraps.
    top: u64,
    /// `top` when the current step began.
    step_top: u64,
    step_received: u32,
    step_began: u64,
    steps: VecDeque<Step>,
    /// Arrival (microseconds) and timestamp of the last packet.
    last: (u64, u32),
    /// RFC 3550's jitter, in timestamp units times 16.
    jitter16: i64,
    received: u64,
}

impl Stream {
    fn new(p: Rtp, now_us: u64) -> Stream {
        Stream {
            top: u64::from(p.seq),
            step_top: u64::from(p.seq).saturating_sub(1),
            step_received: 0,
            step_began: now_us / 1_000,
            steps: VecDeque::new(),
            last: (now_us, p.timestamp),
            jitter16: 0,
            received: 0,
        }
    }

    fn packet(&mut self, p: Rtp, now_us: u64) {
        let now_ms = now_us / 1_000;
        self.roll(now_ms);
        // The sequence number nearest the top: a wrap moves on, an old one stays behind.
        let low = self.top as u16;
        let ahead = p.seq.wrapping_sub(low);
        if ahead != 0 && ahead < 0x8000 {
            self.top += u64::from(ahead);
        }
        self.step_received += 1;
        self.received += 1;
        let (at, stamp) = self.last;
        let gap_us = i64::try_from(now_us).unwrap_or(i64::MAX) - i64::try_from(at).unwrap_or(0);
        let paused = gap_us > i64::try_from(PAUSE_MS * 1_000).unwrap_or(i64::MAX);
        if self.received > 1 && !paused && ahead != 0 && ahead < 0x8000 {
            let arrived = gap_us * RATE_PER_MS / 1_000;
            let sent = i64::from(p.timestamp.wrapping_sub(stamp).cast_signed());
            let d = (arrived - sent).abs();
            // J += (|D| - J) / 16, kept times 16.
            self.jitter16 += d - (self.jitter16 + 8) / 16;
        }
        if (ahead != 0 && ahead < 0x8000) || self.received == 1 {
            self.last = (now_us, p.timestamp);
        }
    }

    /// Closes the steps that are over by `now_ms`.
    fn roll(&mut self, now_ms: u64) {
        while now_ms.saturating_sub(self.step_began) >= STEP_MS {
            let expected = self.top.saturating_sub(self.step_top);
            self.steps.push_back(Step {
                expected: u32::try_from(expected).unwrap_or(u32::MAX),
                received: self.step_received,
            });
            if self.steps.len() > STEPS {
                self.steps.pop_front();
            }
            self.step_top = self.top;
            self.step_received = 0;
            self.step_began += STEP_MS;
            if now_ms.saturating_sub(self.step_began) >= STEP_MS * STEPS as u64 {
                // Silent for longer than the steps kept: start from now.
                self.steps.clear();
                self.step_began = now_ms;
            }
        }
    }

    fn quality(&mut self, now_ms: u64) -> Option<Member> {
        self.roll(now_ms);
        let (expected, received) = self.steps.iter().fold((0u32, 0u32), |(e, r), s| {
            (e.saturating_add(s.expected), r.saturating_add(s.received))
        });
        let jitter_ms = u32::try_from(self.jitter16 / 16 / RATE_PER_MS).unwrap_or(u32::MAX);
        if received < ENOUGH {
            // Not enough heard lately; what was last measured stays, if anything was.
            return None;
        }
        let lost = expected.saturating_sub(received);
        let lost_percent = (u64::from(lost) * 100 + u64::from(expected) / 2)
            .checked_div(u64::from(expected))
            .unwrap_or(0);
        Some(Member {
            lost_percent: u32::try_from(lost_percent.min(100)).unwrap_or(100),
            jitter_ms,
        })
    }

    fn last_ms(&self) -> u64 {
        self.last.0 / 1_000
    }
}

/// How a member's voice reaches you.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// Of their packets in the last ten seconds, the share that never came, in percent.
    pub lost_percent: u32,
    /// How unevenly they come, in milliseconds.
    pub jitter_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Good,
    Poor,
    Bad,
}

impl Member {
    /// Good under 2 % lost and 30 ms of jitter; bad from 10 % or 60 ms.
    pub fn grade(&self) -> Grade {
        if self.lost_percent >= 10 || self.jitter_ms >= 60 {
            Grade::Bad
        } else if self.lost_percent >= 2 || self.jitter_ms >= 30 {
            Grade::Poor
        } else {
            Grade::Good
        }
    }
}

/// Every stream heard and who sends it.
#[derive(Default)]
pub struct Calls {
    streams: HashMap<u32, Stream>,
    /// SSRC to user, from the voice gateway.
    senders: HashMap<u32, u64>,
    /// What was last shown of each user, kept through a pause in their talking.
    shown: HashMap<u64, Member>,
}

impl Calls {
    /// A voice packet came, `now_us` microseconds of a steady clock.
    pub fn packet(&mut self, p: Rtp, now_us: u64) {
        if let Some(s) = self.streams.get_mut(&p.ssrc) {
            return s.packet(p, now_us);
        }
        let now_ms = now_us / 1_000;
        self.streams
            .retain(|_, s| now_ms.saturating_sub(s.last_ms()) <= GONE_MS);
        if self.streams.len() >= STREAMS {
            return;
        }
        let mut s = Stream::new(p, now_us);
        s.packet(p, now_us);
        self.streams.insert(p.ssrc, s);
    }

    /// The voice gateway said `user` sends `ssrc`.
    pub fn sender(&mut self, ssrc: u32, user: u64) {
        if ssrc != 0 && user != 0 && self.senders.len() < STREAMS * 2 {
            self.senders.insert(ssrc, user);
        }
    }

    /// `user` left the call.
    pub fn left(&mut self, user: u64) {
        self.senders.retain(|_, u| *u != user);
        self.shown.remove(&user);
    }

    /// A new call began (the voice gateway's `READY`): nobody is known yet.
    pub fn new_call(&mut self) {
        self.senders.clear();
        self.shown.clear();
    }

    /// How `user`'s voice reaches you; `None` before they were heard long enough. Of several
    /// streams of theirs, the one heard last.
    pub fn member(&mut self, user: u64, now_ms: u64) -> Option<Member> {
        let ssrc = self
            .senders
            .iter()
            .filter(|&(_, &u)| u == user)
            .filter_map(|(ssrc, _)| Some((*ssrc, self.streams.get(ssrc)?.last_ms())))
            .max_by_key(|&(_, last)| last)
            .map(|(ssrc, _)| ssrc);
        let now = ssrc.and_then(|ssrc| self.streams.get_mut(&ssrc)?.quality(now_ms));
        match now {
            Some(m) => {
                self.shown.insert(user, m);
                Some(m)
            }
            None => self.shown.get(&user).copied(),
        }
    }
}

static CALLS: Mutex<Option<Calls>> = Mutex::new(None);

/// Microseconds since the first call, the clock of the packets.
pub fn clock_us() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    u64::try_from(
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_micros(),
    )
    .unwrap_or(u64::MAX)
}

/// The process's streams.
pub fn shared() -> MutexGuard<'static, Option<Calls>> {
    CALLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What one text frame of the voice gateway says about who sends what.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    /// `READY`: a new connection.
    Ready,
    /// `user` sends `ssrc` (`SPEAKING`, or the older `CLIENT_CONNECT`'s audio stream).
    Sends { user: u64, ssrc: u32 },
    /// `CLIENT_DISCONNECT`.
    Left { user: u64 },
}

/// The voice gateway frame `text`; `None` for anything else.
pub fn said(text: &[u8]) -> Option<Said> {
    let v: serde_json::Value = serde_json::from_slice(text).ok()?;
    let d = v.get("d");
    let id = |key: &str| -> Option<u64> {
        let field = d?.get(key)?;
        field
            .as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| field.as_u64())
    };
    let ssrc = |key: &str| u32::try_from(d?.get(key)?.as_u64()?).ok();
    match v.get("op")?.as_u64()? {
        2 => Some(Said::Ready),
        5 => Some(Said::Sends {
            user: id("user_id")?,
            ssrc: ssrc("ssrc")?,
        }),
        12 => Some(Said::Sends {
            user: id("user_id")?,
            ssrc: ssrc("audio_ssrc").filter(|&s| s != 0)?,
        }),
        13 => Some(Said::Left {
            user: id("user_id")?,
        }),
        _ => None,
    }
}

/// Takes what a voice gateway frame says.
pub fn hear(calls: &mut Calls, said: Said) {
    match said {
        Said::Ready => calls.new_call(),
        Said::Sends { user, ssrc } => calls.sender(ssrc, user),
        Said::Left { user } => calls.left(user),
    }
}

/// Whether a frame of `len` bytes is worth reading: the ones that name senders are small.
pub fn worth_reading(len: usize) -> bool {
    (16..=16 * 1024).contains(&len)
}

/// The words of the card, in the user's language: "lost" and "jitter".
#[derive(Clone, Copy, Debug)]
pub struct Words {
    pub lost: &'static str,
    pub jitter: &'static str,
}

/// The pieces of a member's card, in the order they are drawn: the bars, the share lost, the
/// jitter. All fixed strings: a text element's string is never freed.
pub fn pieces(m: Member, words: Words) -> Vec<&'static str> {
    use crate::ui::call_timer::plain;
    let bars = match m.grade() {
        Grade::Good => "▂▄▆ ",
        Grade::Poor => "▂▄  ",
        Grade::Bad => "▂   ",
    };
    let mut out = vec![
        bars,
        plain(u64::from(m.lost_percent.min(99))),
        "% ",
        words.lost,
    ];
    out.extend([
        " · ",
        plain(u64::from(m.jitter_ms.min(99))),
        " ms ",
        words.jitter,
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(seq: u16, ts: u32, ssrc: u32) -> [u8; 12] {
        let mut h = [0u8; 12];
        h[0] = 0x90;
        h[1] = OPUS;
        h[2..4].copy_from_slice(&seq.to_be_bytes());
        h[4..8].copy_from_slice(&ts.to_be_bytes());
        h[8..12].copy_from_slice(&ssrc.to_be_bytes());
        h
    }

    #[test]
    fn only_voice_packets_are_read() {
        assert_eq!(
            rtp(&head(7, 960, 42)),
            Some(Rtp {
                seq: 7,
                timestamp: 960,
                ssrc: 42
            })
        );
        let mut rtcp = head(0, 0, 1);
        rtcp[1] = 0xc9;
        assert_eq!(rtp(&rtcp), None, "a receiver report");
        let mut video = head(0, 0, 1);
        video[1] = 0x65;
        assert_eq!(rtp(&video), None);
        let mut keepalive = head(0, 0, 1);
        keepalive[0] = 0x13;
        assert_eq!(rtp(&keepalive), None);
    }

    /// `count` packets of `ssrc` every 20 ms from `start_ms`, skipping those `lose` says, with
    /// `wobble` microseconds more on every other one.
    fn talk(
        calls: &mut Calls,
        ssrc: u32,
        first: u16,
        count: u16,
        start_ms: u64,
        lose: impl Fn(u16) -> bool,
        wobble: u64,
    ) {
        for i in 0..count {
            let seq = first.wrapping_add(i);
            if lose(i) {
                continue;
            }
            let at = (start_ms + u64::from(i) * 20) * 1_000 + if i % 2 == 1 { wobble } else { 0 };
            let ts = u32::from(seq).wrapping_mul(960);
            calls.packet(
                Rtp {
                    seq,
                    timestamp: ts,
                    ssrc,
                },
                at,
            );
        }
    }

    #[test]
    fn a_steady_stream_is_good_and_its_losses_are_counted() {
        let mut c = Calls::default();
        c.sender(1, 100);
        c.sender(2, 200);
        talk(&mut c, 1, 0, 500, 0, |_| false, 0);
        talk(&mut c, 2, 65_400, 500, 0, |i| i % 10 == 0, 0);
        let one = c.member(100, 10_000).unwrap();
        assert_eq!(one.lost_percent, 0);
        assert_eq!(one.jitter_ms, 0);
        assert_eq!(one.grade(), Grade::Good);
        let two = c.member(200, 10_000).unwrap();
        assert_eq!(two.lost_percent, 10, "and over the wrap of the numbers");
        assert_eq!(two.grade(), Grade::Bad);
        assert_eq!(c.member(300, 10_000), None, "never heard");
    }

    #[test]
    fn uneven_arrival_is_jitter_and_a_pause_is_not() {
        let mut c = Calls::default();
        c.sender(1, 100);
        // Every other packet 15 ms late: each arrives 15 ms off its neighbour's pace.
        talk(&mut c, 1, 0, 250, 0, |_| false, 15_000);
        let shaky = c.member(100, 5_000).unwrap();
        assert!((13..=15).contains(&shaky.jitter_ms), "{shaky:?}");
        let mut c = Calls::default();
        c.sender(1, 100);
        talk(&mut c, 1, 0, 200, 0, |_| false, 0);
        // Two seconds of silence, then the next packet: no gap in the numbers, no jitter.
        talk(&mut c, 1, 200, 200, 6_000, |_| false, 0);
        let calm = c.member(100, 10_000).unwrap();
        assert_eq!((calm.lost_percent, calm.jitter_ms), (0, 0));
    }

    #[test]
    fn what_was_shown_stays_through_a_pause_and_goes_when_they_leave() {
        let mut c = Calls::default();
        c.sender(1, 100);
        talk(&mut c, 1, 0, 300, 0, |_| false, 0);
        assert!(c.member(100, 6_000).is_some());
        assert!(c.member(100, 60_000).is_some(), "kept while they are quiet");
        c.left(100);
        assert_eq!(c.member(100, 60_000), None);
    }

    #[test]
    fn the_gateway_names_the_senders() {
        let f = |s: &str| said(s.as_bytes());
        assert_eq!(
            f(r#"{"op":5,"d":{"user_id":"123","ssrc":456,"speaking":1}}"#),
            Some(Said::Sends {
                user: 123,
                ssrc: 456
            })
        );
        assert_eq!(
            f(r#"{"op":12,"d":{"user_id":"9","audio_ssrc":77,"video_ssrc":0}}"#),
            Some(Said::Sends { user: 9, ssrc: 77 })
        );
        assert_eq!(f(r#"{"op":12,"d":{"user_id":"9","audio_ssrc":0}}"#), None);
        assert_eq!(
            f(r#"{"op":13,"d":{"user_id":"9"}}"#),
            Some(Said::Left { user: 9 })
        );
        assert_eq!(
            f(r#"{"op":2,"d":{"ssrc":1,"ip":"x","port":1}}"#),
            Some(Said::Ready)
        );
        assert_eq!(f(r#"{"op":3,"d":1}"#), None);
        assert_eq!(f("not json"), None);
        let mut c = Calls::default();
        hear(
            &mut c,
            Said::Sends {
                user: 123,
                ssrc: 456,
            },
        );
        assert_eq!(c.senders.get(&456), Some(&123));
        hear(&mut c, Said::Ready);
        assert!(c.senders.is_empty());
    }

    #[test]
    fn the_card_reads_as_loss_and_jitter() {
        let words = Words {
            lost: "lost",
            jitter: "jitter",
        };
        let text = |lost, jitter| {
            pieces(
                Member {
                    lost_percent: lost,
                    jitter_ms: jitter,
                },
                words,
            )
            .concat()
        };
        assert_eq!(text(0, 4), "▂▄▆ 0% lost · 4 ms jitter");
        assert_eq!(text(3, 4), "▂▄  3% lost · 4 ms jitter");
        assert_eq!(text(100, 500), "▂   99% lost · 99 ms jitter");
    }
}
