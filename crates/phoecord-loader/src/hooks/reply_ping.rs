//! NoReplyMention on desktop: a reply's ping switch starts by the plugin's rule (Vencord:
//! NoReplyMention), and the user's own click on it wins.
//!
//! Every way of starting a reply (the message menu, the row's hover button, the keys) ends in
//! one function of the chat pane (`phoecord_sigs::locate::chat::pane_commands`, `start`):
//! `fn(context, command: u8, message_id: u64, shift: bool)` (Canary 102280 has a fifth argument,
//! which is passed on untouched), `command` 0 for a reply. The client
//! starts the switch on unless Shift is held (or the message is the user's own). The detour
//! turns `shift` around when the rule says "do not ping", so the switch starts off, is drawn so,
//! and the send carries what it shows. Shift held still turns the start around, as in Vencord.
//!
//! The rule needs the message's author, which the plugin knows: in this process
//! ([`phoecord_plugins::no_reply_mention::reply_started`]), or in the proxy, asked over the pipe
//! (`reply.ping`). Without an answer the start is the client's, and the plugin decides on the
//! send as it does where there is no hook.

use phoecord_transport::config::{Config, Paths};

/// The plugin this works for, and the hook's name in `PHOECORD_SKIP` and `PHOECORD_MAC_TRY`.
pub const ID: &str = "no_reply_mention";
pub const PART: &str = "reply_ping";

/// The command number of a reply (`chat/message_command.rs`).
const REPLY: u8 = 0;

/// The `shift` the client's function gets: for a reply, turned around when `ask` says the reply
/// to `message` should not ping.
pub fn shift_for(
    command: u8,
    message: u64,
    shift: bool,
    ask: impl FnOnce(u64) -> Option<bool>,
) -> bool {
    if command != REPLY {
        return shift;
    }
    match ask(message) {
        Some(false) => !shift,
        Some(true) | None => shift,
    }
}

/// The function to hook (its RVA), when the plugin is on at start, `PHOECORD_SKIP` does not
/// name [`PART`] and this build has it; else `log` says why not (nothing while the plugin is
/// off).
pub fn wanted_at(log: impl Fn(&str)) -> Option<usize> {
    if !enabled() {
        return None;
    }
    if crate::hooks::skip::skipped(PART) {
        log(&format!("{PART}: off (PHOECORD_SKIP)"));
        return None;
    }
    let why = match crate::structural::current().map(|s| &s.targets.pane_commands) {
        Some(Ok(found)) => match found.start {
            Some(rva) => return Some(rva),
            None => "what starts a reply is not found on this build".to_owned(),
        },
        Some(Err(e)) => e.clone(),
        None => "no structural locators on this build".to_owned(),
    };
    log(&format!("reply_ping: off ({why})"));
    None
}

/// Whether the plugin is on now: it can be switched off while the client runs.
fn enabled() -> bool {
    Config::load(&Paths::resolve().config).is_ok_and(|config| config.is_enabled(ID))
}

/// Should the reply to `message` ping? `None` when the plugin cannot say.
fn ask(message: u64) -> Option<bool> {
    if !enabled() {
        return None;
    }
    if crate::worker::in_process().is_some() {
        return phoecord_plugins::no_reply_mention::reply_started(message);
    }
    crate::worker::reply_ping_waiting(message)
}

/// `start` with the arguments it is called with: the small ones ride in whole registers. The
/// fifth is Canary's; where the client's function takes four, what is passed on is unread.
pub type StartFn = unsafe extern "C-unwind" fn(usize, usize, usize, usize, usize) -> usize;

static ORIGINAL: std::sync::OnceLock<StartFn> = std::sync::OnceLock::new();

unsafe extern "C-unwind" fn start(
    context: usize,
    command: usize,
    message: usize,
    shift: usize,
    fifth: usize,
) -> usize {
    let Some(&original) = ORIGINAL.get() else {
        return 0;
    };
    let held = shift & 0xff != 0;
    // Only the low bytes of the two small arguments are the values.
    let given = shift_for(command as u8, message as u64, held, |message| {
        std::panic::catch_unwind(|| ask(message)).unwrap_or(None)
    });
    let shift = if given == held {
        shift
    } else {
        usize::from(given)
    };
    // SAFETY: the client's own function with the arguments it was called with, but `shift`, a
    // `bool` it takes as 0 or 1.
    unsafe { original(context, command, message, shift, fifth) }
}

/// Prepares the detour over the client's function at `target`.
///
/// # Safety
/// `target` must be the `start` function the structural locator found in this image.
pub unsafe fn prepare(
    set: &mut crate::hook::HookSet,
    target: usize,
) -> Result<(), crate::hook::HookError> {
    // SAFETY: forwarded from the caller's contract; `start` has the signature of the function it
    // replaces.
    let hook = unsafe { set.add(target as *const (), start as StartFn as *const ()) }?;
    // SAFETY: the trampoline runs the original with its signature.
    let original = unsafe { std::mem::transmute::<usize, StartFn>(hook.original() as usize) };
    // A second `prepare` keeps the first: the hook set holds one detour per target.
    let _ = ORIGINAL.set(original);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_should_not_ping_starts_as_if_shift_were_held() {
        assert!(shift_for(REPLY, 5, false, |m| Some(m != 5)));
        // Shift held pings it after all, as in Vencord.
        assert!(!shift_for(REPLY, 5, true, |_| Some(false)));
    }

    #[test]
    fn a_reply_that_should_ping_or_is_unknown_is_the_clients() {
        for shift in [false, true] {
            assert_eq!(shift_for(REPLY, 5, shift, |_| Some(true)), shift);
            assert_eq!(shift_for(REPLY, 5, shift, |_| None), shift);
        }
    }

    #[test]
    fn other_commands_are_not_asked_about() {
        assert!(!shift_for(1, 5, false, |_| panic!("asked for an edit")));
    }
}
