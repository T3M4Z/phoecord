//! The client's handler of a keybind's key, where push-to-talk on a mouse button is lost while the
//! fullscreen stream viewer has the focus (Windows).
//!
//! Every key a keybind uses reaches one function, `(key, key_len, pressed, global, held_back, cx)`,
//! the key a name like `mouse3`: once from the OS-wide listener (`global` set; raw input for mouse
//! buttons) and once more from a listener inside the client's window. With `global` set and a
//! window of the client in front, it drops a press and leaves it to the in-window listener; for
//! mouse buttons that listener exists only in the account panel, which the fullscreen viewer does
//! not draw. The function logs `keybinds: global key foreground` when it checks the front window,
//! a text only Windows builds have.

use crate::{Found, index::Index, locate::stack_arity};

/// The tracing message of the front window check.
const FOREGROUND: &[u8] = b"keybinds: global key foreground";
/// Argument words the loader's detour forwards: four registers and two stack slots.
pub const MAX_ARGS: usize = 6;
/// Callers the handler may have: the OS-wide listener, the in-window one and one more on
/// Canary 2.0.102280.
const MAX_CALLERS: usize = 6;

/// Locates the handler of a keybind's key.
pub fn global_key(ix: &Index<'_>) -> Found<usize> {
    let func = ix.literal(FOREGROUND).one("keybind key handler")?;
    let callers = func.callers().len();
    if !(1..=MAX_CALLERS).contains(&callers) {
        return Err(format!(
            "keybind key handler at {:#x} has {callers} callers, expected 1 to {MAX_CALLERS}",
            func.start
        ));
    }
    match stack_arity(ix, &func) {
        Some(arity) if arity > MAX_ARGS => Err(format!(
            "keybind key handler at {:#x} takes {arity} arguments, expected at most {MAX_ARGS}",
            func.start
        )),
        _ => Ok(func.start),
    }
}
