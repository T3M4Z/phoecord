//! Where a chat message keeps its author: decoded from `<Message as Serialize>::serialize`, which
//! writes each field under its JSON key (`serialize_field(state, "author", len, &field)`), so the
//! key strings name the offsets the field addresses are formed from.
//!
//! IrcColors (`hooks::header_nodes`) colours a header's name by its author's id. The loader's
//! names model learns authors from the gateway and REST histories, but on 2.0.x the REST answers
//! are streamed past the loader (`http_poll: not read in-process`), so a channel's history has no
//! known author there: the colour was never applied to messages loaded from history (live on
//! Stable 2.0.101321, 2026-12-16). Read from the message the client builds the header for, the
//! author needs no model.
//!
//! On Stable 2.0.101321 (Windows): `id` at `+0x1e8`, `guild_id` at `+0` (an `Option<u64>`: a word
//! tag, `1` for `Some`, then the id), `author` an `Rc<User>` pointer at `+0x1d0` whose `User` is
//! at `+0x10` in its allocation, and the user's `id` at `User + 0x28`.

use crate::{
    Found,
    index::{Func, Index, Isa, Op, Reg, Step, Value},
    locate,
};

/// The fields IrcColors reads off a `Message`, as offsets into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MessageAuthor {
    /// `<Message as Serialize>::serialize`.
    pub serialize: usize,
    /// The message's id, a `u64`.
    pub message_id: usize,
    /// The server's id, an `Option<u64>`: a word tag (`1` for `Some`), then the id.
    pub guild_id: usize,
    /// The author's `Rc<User>`, a pointer to its allocation.
    pub author: usize,
    /// Where the `User` sits in that allocation (after the counts).
    pub user: usize,
    /// The user's id in `User`, a `u64`.
    pub user_id: usize,
}

/// How far around a key's load its length and field address are set.
const NEAR: usize = 8;
/// The most bytes a field sits into its struct.
const FIELD: isize = 0x1000;

/// A field address a key is written with: `base + offset`, or a stack slot holding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Field {
    base: Reg,
    offset: isize,
    /// The serializer is handed a stack slot holding the field's address.
    indirect: bool,
}

/// One `serialize_field` key: its step, its text and the field it writes.
#[derive(Clone, Debug)]
struct Key {
    at: usize,
    text: Vec<u8>,
    field: Option<Field>,
}

/// Locates [`MessageAuthor`]: the one function loading `"mention_everyone"` that writes the
/// `id`, `channel_id`, `guild_id` and `author` keys, then the `User` serializer its author's
/// field serializer ends in, with its `id` and `username` keys.
pub fn message_author(ix: &Index<'_>) -> Found<MessageAuthor> {
    let mut loaders = ix
        .text(b"mention_everyone")
        .into_iter()
        .flat_map(|hit| ix.flat_loaders(hit..hit + 1))
        .collect::<Vec<_>>();
    loaders.sort_unstable_by_key(|func| func.start);
    loaders.dedup_by_key(|func| func.start);
    let found = loaders
        .iter()
        .filter_map(|func| decode(ix, func))
        .collect::<Vec<_>>();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err("no Message serializer writes its author".to_owned()),
        more => Err(format!(
            "{} Message serializers write an author",
            more.len()
        )),
    }
}

/// Locates [`MessageFields`](super::message::MessageFields): the one `Message` serializer that
/// writes the `id`, `channel_id` and `edited_timestamp` keys from fields of the same base.
pub fn message_fields(ix: &Index<'_>) -> Found<super::message::MessageFields> {
    let mut loaders = ix
        .text(b"mention_everyone")
        .into_iter()
        .flat_map(|hit| ix.flat_loaders(hit..hit + 1))
        .collect::<Vec<_>>();
    loaders.sort_unstable_by_key(|func| func.start);
    loaders.dedup_by_key(|func| func.start);
    let found = loaders
        .iter()
        .filter_map(|func| fields(ix, func))
        .collect::<Vec<_>>();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err("no Message serializer writes its id, channel and edit time".to_owned()),
        more => Err(format!(
            "{} Message serializers write an id, channel and edit time",
            more.len()
        )),
    }
}

/// The id, channel and edit time fields when `func` is the message serializer.
fn fields(ix: &Index<'_>, func: &Func<'_>) -> Option<super::message::MessageFields> {
    let steps = func.steps();
    let keys = based_keys(ix, &steps);
    let key = |name: &[u8]| keys.iter().find(|key| key.text == name);
    if keys.iter().any(|key| key.text == b"kind") {
        return None;
    }
    let id = key(b"id")?.field?;
    let channel = key(b"channel_id")?.field?;
    let edited = key(b"edited_timestamp")?.field?;
    let direct = |f: &Field| !f.indirect && f.base == id.base;
    if !(direct(&id) && direct(&channel) && direct(&edited)) {
        return None;
    }
    let offset = |field: Field| usize::try_from(field.offset).ok();
    let (id, channel_id, edited) = (offset(id)?, offset(channel)?, offset(edited)?);
    (id != channel_id && id != edited && channel_id != edited).then_some(
        super::message::MessageFields {
            id,
            channel_id,
            edited,
        },
    )
}

/// [`MessageAuthor`] when `func` is the message serializer.
fn decode(ix: &Index<'_>, func: &Func<'_>) -> Option<MessageAuthor> {
    let steps = func.steps();
    let keys = based_keys(ix, &steps);
    let key = |name: &[u8]| keys.iter().find(|key| key.text == name);
    if keys.iter().any(|key| key.text == b"kind") {
        return None;
    }
    let id = key(b"id")?.field?;
    key(b"channel_id")?;
    let guild = key(b"guild_id")?.field?;
    let author_key = key(b"author")?;
    let author = author_key.field?;
    if id.indirect || guild.indirect || guild.base != id.base || author.base != id.base {
        return None;
    }
    // The field serializer is the first call after the key.
    let field_serializer = steps[author_key.at..]
        .iter()
        .find_map(|step| match step.op {
            Op::Call(target) => Some(target),
            _ => None,
        })?;
    let (user, users) = user_serializer(ix, field_serializer)?;
    let user_id = users.iter().find(|key| key.text == b"id")?.field?;
    if user_id.indirect || !users.iter().any(|key| key.text == b"username") {
        return None;
    }
    let offset = |field: Field| usize::try_from(field.offset).ok();
    Some(MessageAuthor {
        serialize: func.start,
        message_id: offset(id)?,
        guild_id: offset(guild)?,
        author: offset(author)?,
        user,
        user_id: offset(user_id)?,
    })
}

/// The `User` serializer the author's field serializer passes on to (a call or tail jump with its
/// first argument moved into the allocation, `add arg0, user`): `(user, its keys)`.
fn user_serializer(ix: &Index<'_>, field_serializer: usize) -> Option<(usize, Vec<Key>)> {
    let arg0 = ix.isa.arg(0)?;
    let func = ix.func(field_serializer).ok()?;
    let steps = func.steps();
    steps.iter().enumerate().find_map(|(at, step)| {
        let target = match step.op {
            Op::Call(target) => target,
            Op::Jump(target) if !(func.start..func.end).contains(&target) => target,
            _ => return None,
        };
        // `arg0 += user` (or `arg0 = reg + user`) since the last call.
        let user = steps[..at]
            .iter()
            .rev()
            .take_while(|step| !matches!(step.op, Op::Call(_)))
            .find_map(|step| match step.op {
                Op::Offset { reg, offset, .. } if reg == arg0 => Some(offset),
                _ => None,
            })?;
        let user = usize::try_from(user).ok().filter(|&user| user <= 0x40)?;
        let callee = ix.func(target).ok()?;
        let keys = based_keys(ix, &callee.steps());
        keys.iter()
            .any(|key| key.text == b"id")
            .then_some((user, keys))
    })
}

/// The [`keys`] of a serializer's `steps`, on arm64 with every field counted from the struct in the
/// first argument: macOS 2.0.102170 reaches the message's id from a register it moved into the
/// message (`ldr x26, [x24, #0x60]!`), and the other fields from another one.
fn based_keys(ix: &Index<'_>, steps: &[Step]) -> Vec<Key> {
    let mut keys = keys(ix, steps);
    if ix.isa == Isa::Aarch64
        && let Some(arg0) = ix.isa.arg(0)
    {
        let seeded = locate::seeded_steps(ix, steps.to_vec(), &[(arg0, 0)]);
        let regs = locate::regs_of(ix, &seeded);
        for Key { at, field, .. } in &mut keys {
            *field = field.and_then(|field| {
                // One step on: the seed stands before the first.
                let base = locate::arg_offset(regs[*at + 1][usize::from(field.base)])?;
                let offset = base + field.offset;
                (0..FIELD).contains(&offset).then_some(Field {
                    base: arg0,
                    offset,
                    ..field
                })
            });
        }
    }
    keys
}

/// The `serialize_field` keys `steps` load: the key's address in the second argument, its length
/// in the third, the field's address in the fourth. A first key written in place is
/// [`first_key`]'s.
fn keys(ix: &Index<'_>, steps: &[Step]) -> Vec<Key> {
    let (Some(key_reg), Some(len_reg), Some(value_reg)) =
        (ix.isa.arg(1), ix.isa.arg(2), ix.isa.arg(3))
    else {
        return Vec::new();
    };
    steps
        .iter()
        .enumerate()
        .filter_map(|(at, step)| {
            let Op::Addr { reg, target } = step.op else {
                return None;
            };
            if reg != key_reg {
                return first_key(ix, steps, at);
            }
            // The length set for the same call: after the key up to the call, else before it
            // back to the last call.
            let len_of = |step: &Step| match step.op {
                Op::Imm { reg, value } if reg == len_reg && (1..=32).contains(&value) => {
                    usize::try_from(value).ok()
                }
                _ => None,
            };
            let unbroken = |step: &&Step| !matches!(step.op, Op::Call(_) | Op::Jump(_));
            let len = steps[at + 1..(at + NEAR).min(steps.len())]
                .iter()
                .take_while(unbroken)
                .find_map(len_of)
                .or_else(|| {
                    steps[at.saturating_sub(NEAR)..at]
                        .iter()
                        .rev()
                        .take_while(unbroken)
                        .find_map(len_of)
                })?;
            let text = ix.image.read(target, len)?.to_vec();
            if !text.iter().all(|b| b.is_ascii_graphic()) {
                return None;
            }
            Some(Key {
                at,
                text,
                field: field(ix.isa, steps, at, value_reg),
            })
        })
        .collect()
}

/// The first key of a struct whose `serialize_field` is inlined (Canary 2.0.102222): there is no
/// comma to write, so what is left of it is the key as an escaped string, a colon and the field:
///
/// ```text
/// lea rdx, [writer + 8]; lea r8, ["id"]; mov r9d, 2; mov rcx, writer; call escaped_str
/// lea rbx, [message + 0x1e8]; lea rdx, [":"]; ..; call write_all
/// mov rcx, rbx; mov rdx, writer; call serialize
/// ```
///
/// arm64 forms the field's address where it is handed on: `add x0, message, #0x1e8`.
fn first_key(ix: &Index<'_>, steps: &[Step], at: usize) -> Option<Key> {
    let [arg0, arg1, key_reg, len_reg] = [0, 1, 2, 3].map(|n| ix.isa.arg(n));
    let (arg0, arg1, key_reg, len_reg) = (arg0?, arg1?, key_reg?, len_reg?);
    let Op::Addr { reg, target } = steps[at].op else {
        return None;
    };
    if reg != key_reg {
        return None;
    }
    let next_call = |from: usize| {
        steps[from..]
            .iter()
            .take(NEAR)
            .position(|step| matches!(step.op, Op::Call(_)))
            .map(|n| from + n)
    };
    let escaped = next_call(at + 1)?;
    let colon = next_call(escaped + 1)?;
    let written = next_call(colon + 1)?;
    let len = steps[at + 1..escaped]
        .iter()
        .find_map(|step| match step.op {
            Op::Imm { reg, value } if reg == len_reg && (1..=32).contains(&value) => {
                usize::try_from(value).ok()
            }
            _ => None,
        })?;
    let between = &steps[escaped + 1..colon];
    between
        .iter()
        .any(|step| {
            matches!(step.op, Op::Addr { reg, target }
                if reg == arg1 && ix.image.read(target, 1) == Some(b":"))
        })
        .then_some(())?;
    // The field's address waits in a register the colon's call keeps, or is formed after it.
    let handed = steps[colon + 1..written]
        .iter()
        .find(|step| step.writes & (1 << arg0) != 0)?;
    let formed = match handed.op {
        Op::Move { src, .. } => between
            .iter()
            .rev()
            .find(|step| step.writes & (1 << src) != 0)?,
        _ if ix.isa == Isa::Aarch64 => handed,
        _ => return None,
    };
    let field = match formed.op {
        Op::Offset { base, offset, .. } if base != ix.isa.sp() && (0..FIELD).contains(&offset) => {
            Field {
                base,
                offset,
                indirect: false,
            }
        }
        _ => return None,
    };
    let text = ix.image.read(target, len)?.to_vec();
    text.iter().all(u8::is_ascii_graphic).then_some(Key {
        at,
        text,
        field: Some(field),
    })
}

/// The field address in `value` for the key loaded at `steps[at]`: formed within [`NEAR`] steps
/// of it with no call in between, from a register (`lea value, [base + offset]`, `mov value,
/// base`), or from a stack slot an earlier `lea` stored that address in. arm64 may reach that slot
/// from the frame pointer: `sub x3, x29, #0x58`.
fn field(isa: Isa, steps: &[Step], at: usize, value: Reg) -> Option<Field> {
    let on_stack = |base: Reg| base == isa.sp() || isa == Isa::Aarch64 && base == 29;
    let before = steps[at.saturating_sub(NEAR)..at]
        .iter()
        .rev()
        .take_while(|step| !matches!(step.op, Op::Call(_) | Op::Jump(_)));
    let after = steps[at + 1..(at + NEAR).min(steps.len())]
        .iter()
        .take_while(|step| !matches!(step.op, Op::Call(_) | Op::Jump(_)));
    let formed = before.chain(after).find_map(|step| match step.op {
        Op::Offset { reg, base, offset } if reg == value => Some((base, offset)),
        Op::Move { dst, src } if dst == value => Some((src, 0)),
        _ => None,
    })?;
    match formed {
        (frame, slot) if on_stack(frame) => {
            // `lea x, [base + offset]; mov [sp + slot], x` earlier in the function.
            let stored = steps[..at].iter().rposition(|step| {
                matches!(
                    step.op,
                    Op::Store { value: Value::Reg(_), base, offset, size: 8 } if base == frame && offset == slot
                )
            })?;
            let Op::Store {
                value: Value::Reg(held),
                ..
            } = steps[stored].op
            else {
                return None;
            };
            steps[..stored]
                .iter()
                .rev()
                .take(NEAR)
                .find_map(|step| match step.op {
                    Op::Offset { reg, base, offset }
                        if reg == held && !on_stack(base) && (0..FIELD).contains(&offset) =>
                    {
                        Some(Field {
                            base,
                            offset,
                            indirect: true,
                        })
                    }
                    _ => None,
                })
        }
        // An arm64 base may stand inside the struct ([`based_keys`]).
        (base, offset)
            if (0..FIELD).contains(&offset)
                || isa == Isa::Aarch64 && (-FIELD..0).contains(&offset) =>
        {
            Some(Field {
                base,
                offset,
                indirect: false,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        image::{DataHits, Format, Image, Segment},
        index::Isa,
    };
    use std::borrow::Cow;

    const TEXT: usize = 0x10_0000;
    /// How the message serializer writes `id` on Canary 2.0.102222, from `lea r8,["id"]` on; what
    /// it calls is the `ret` at [`RET`], and the texts follow that.
    const FIRST: [u8; 0x3C] = [
        0x4C, 0x8D, 0x05, 0x36, 0, 0, 0, // lea r8,["id"]
        0x41, 0xB9, 0x02, 0, 0, 0, // mov r9d,2
        0x48, 0x89, 0xF9, // mov rcx,rdi
        0xE8, 0x24, 0, 0, 0, // call escaped_str
        0x48, 0x8D, 0x9E, 0xE8, 0x01, 0, 0, // lea rbx,[rsi+1E8h]
        0x48, 0x8D, 0x15, 0x1C, 0, 0, 0, // lea rdx,[":"]
        0x41, 0xB8, 0x01, 0, 0, 0, // mov r8d,1
        0xE8, 0x0B, 0, 0, 0, // call write_all
        0x48, 0x89, 0xD9, // mov rcx,rbx
        0x48, 0x89, 0xFA, // mov rdx,rdi
        0xE8, 0, 0, 0, 0, // call serialize
        0xC3, 0xCC, 0xCC, // ret
    ];
    const RET: usize = 0x39;

    fn first(code: &[u8]) -> Option<Key> {
        let mut bytes = code.to_vec();
        bytes.resize(0x3D, 0xCC);
        bytes.extend(b"id:");
        let image = Image {
            path: "mock.exe".into(),
            format: Format::Pe,
            build_id: None,
            segments: vec![Segment {
                addr: TEXT,
                bytes: Cow::Owned(bytes),
                executable: true,
                writable: false,
            }],
            eh_frame_hdr: None,
            arm_exidx: None,
            pdata: None,
            pointer_width: 8,
            function_starts: None,
            data_hits: DataHits::default(),
        };
        let isa = Isa::X86_64 { win64: true };
        let ix = Index::new(&image, isa);
        let steps = crate::index::op::decode_head(&image, isa, TEXT, TEXT + RET + 1, 100);
        first_key(&ix, &steps, 0)
    }

    #[test]
    fn a_first_key_written_in_place_names_the_field_after_the_colon() {
        let key = first(&FIRST).expect("the id");
        assert_eq!(key.text, b"id");
        let field = key.field.expect("its field");
        assert_eq!(
            (field.base, field.offset, field.indirect),
            (6, 0x1e8, false)
        );
    }

    /// As macOS 2.0.102170's serializers write them: `id` counted back from a register moved into
    /// the struct, `author` handed on by the address of a frame slot.
    #[test]
    fn arm64_fields_are_counted_from_the_message() {
        use crate::index::test_image::arm64;
        /// The byte of the page the names are at, `id` first.
        const NAMES: u32 = 18 * 4;
        let words = [
            0xAA00_03F8,                     // mov x24, x0
            0xF846_0F1A,                     // ldr x26, [x24, #0x60]!
            0x9000_0001,                     // adrp x1, page
            0x9100_0021 | NAMES << 10,       // add x1, x1, "id"
            0xD100_A303,                     // sub x3, x24, #0x28
            0x5280_0042,                     // mov w2, #2
            0x9400_000A,                     // bl <the last ret>
            0x9103_C308,                     // add x8, x24, #0xf0
            0xF81A_83A8,                     // stur x8, [x29, #-0x58]
            0x9000_0001,                     // adrp x1, page
            0x9100_0021 | (NAMES + 2) << 10, // add x1, x1, "author"
            0xD101_63A3,                     // sub x3, x29, #0x58
            0x5280_00C2,                     // mov w2, #6
            0x9400_0003,                     // bl <the last ret>
            0xD65F_03C0,                     // ret
            0xD503_201F,                     // nop
            0xD65F_03C0,                     // ret
            0xD503_201F,                     // nop
            u32::from_le_bytes(*b"idau"),
            u32::from_le_bytes(*b"thor"),
        ];
        arm64(&words, |ix| {
            let steps = crate::index::op::decode(ix.image, ix.isa, 0x1000, 0x1000 + 17 * 4);
            let found = based_keys(ix, &steps)
                .into_iter()
                .filter_map(|key| {
                    let field = key.field?;
                    Some((key.text, field.offset, field.indirect))
                })
                .collect::<Vec<_>>();
            assert_eq!(
                found,
                [
                    (b"id".to_vec(), 0x38, false),
                    (b"author".to_vec(), 0x150, true)
                ]
            );
        });
    }

    #[test]
    fn a_string_with_no_colon_after_it_is_no_key() {
        let mut code = FIRST;
        code[31] += 1; // the byte after the colon
        assert!(first(&code).is_none());
    }

    #[test]
    fn a_field_whose_address_is_not_known_is_no_key() {
        let mut code = FIRST;
        // `mov rbx,[rsi+1E8h]`: a pointer, not the field's address.
        code[22] = 0x8B;
        assert!(first(&code).is_none());
    }
}
