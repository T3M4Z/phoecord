//! The two warnings of Discord's own channel permission editor, which PermissionFreeWill's
//! `lockout` and `onboarding` switches skip.
//!
//! When a permission of an overwrite is switched in a channel's Permissions page, the client
//! works out the permissions you would keep. If the change takes away the permission it switched
//! (`not kept; test kept, bit; jne`), it builds the "Pretty sure you don't want to do this"
//! dialog (a function that panics in `channel_permission_dialogs.rs`) instead of saving. Past that
//! test, a change to the @everyone overwrite goes through a second check first, the server's
//! onboarding, which can open "Making this change will make your server incompatible with
//! Community Onboarding"; any other change is saved at once. The first conditional branch after
//! the lockout test chooses between the two:
//! - Stable 2.0.102170: `test rax, rax; je` on the lookup of the server's onboarding (none: no
//!   check);
//! - Canary 2.0.102280, Windows and Linux: `cmp target, server; jne` (not @everyone: no check).
//!
//! macOS arm64 (Stable 2.0.102170) has the same shape: `bics xzr, bit, kept; b.ne`, then
//! `cbz` on the onboarding lookup. There the `b.ne` becomes a `nop` and the branch a `b`.
//!
//! Both checks are the client's only: Discord's API takes the overwrite either way. The patches:
//! the lockout test's `jne` (`0F 85`) becomes `jo` (`0F 80`), one byte, which never jumps after a
//! `test` (it clears the overflow flag), so the change is saved; the onboarding branch becomes a
//! `jmp` to the path without the check (one byte for a short branch, six for a near one).

use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, Mnemonic, OpKind, Register};

use crate::{
    Found,
    arm64::{self, Insn},
    index::{Func, Index, Isa},
    locate::{CodePatch, arm64_b},
};

/// The dialogs' file. `Index::source` matches `/` against either path separator.
const SOURCE: &str = "channel_permission_dialogs.rs";
/// How far past the lockout branch's target the call to the dialog builder is: 0x1c bytes on
/// Windows Stable 2.0.102170, 0x48 on Windows Canary 2.0.102280, 0x25 on Linux Canary 2.0.102280.
const DIALOG_REACH: usize = 0x100;
/// The second opcode byte of `jo rel32`, which a `jne rel32`'s `0F 85` becomes.
const JO: u8 = 0x80;
/// `bics xzr, xn, xm` (64-bit, no shift): `ANDS` of the shifted-register form with `N`, `Rd` 31.
const BICS_XZR: u32 = 0xEA20_001F;
/// The bits [`BICS_XZR`] fixes: all but `Rm` and `Rn`.
const BICS_MASK: u32 = 0xFFE0_FC1F;
/// arm64 `nop`, which the lockout `b.ne` becomes.
const NOP: u32 = 0xD503_201F;

/// Where the two warnings are skipped, in the order to write them.
#[derive(Clone, Copy, Debug)]
pub struct Warnings {
    /// The second opcode byte of the lockout test's `jne`, made a `jo`.
    pub lockout: CodePatch,
    /// The onboarding branch, made a `jmp`.
    pub onboarding: CodePatch,
}

/// Both of Discord's checks in its own channel permission editor skipped.
pub fn warnings(ix: &Index<'_>) -> Found<Warnings> {
    let dialogs: Vec<usize> = ix.source(SOURCE).iter().map(|func| func.start).collect();
    let arm64 = match ix.isa {
        Isa::X86_64 { .. } => false,
        Isa::Aarch64 => true,
        Isa::Thumb2 => return Err("Desktop Phoenix has no Thumb-2 build".into()),
    };
    if dialogs.is_empty() {
        return Err(format!("no function panics in {SOURCE}"));
    }
    let mut editors: Vec<usize> = dialogs
        .iter()
        .filter_map(|&dialog| ix.func(dialog).ok())
        .flat_map(|dialog| {
            dialog
                .flat_callers()
                .iter()
                .map(|caller| caller.start)
                .collect::<Vec<_>>()
        })
        .collect();
    editors.sort_unstable();
    editors.dedup();
    let found: Vec<(usize, usize)> = editors
        .into_iter()
        .filter_map(|start| ix.func(start).ok())
        .filter_map(|editor| {
            if arm64 {
                arm64_sites(ix, &editor, &dialogs)
            } else {
                sites(ix, &editor, &dialogs)
            }
        })
        .collect();
    let (lockout, onboarding) = crate::one("the permission editor's lockout test", &found)?;
    if arm64 {
        let target = arm64_target(arm64_at(ix, onboarding))
            .ok_or_else(|| format!("the onboarding branch at {onboarding:#x} is not one"))?;
        return Ok(Warnings {
            lockout: CodePatch::at(ix, lockout, &NOP.to_le_bytes())?,
            onboarding: CodePatch::at(ix, onboarding, &arm64_b(onboarding, target)?.to_le_bytes())?,
        });
    }
    Ok(Warnings {
        lockout: CodePatch::at(ix, lockout, &[JO])?,
        onboarding: CodePatch::at(ix, onboarding, &jump_of(ix, onboarding)?)?,
    })
}

/// The lockout `jne`'s second opcode byte and the onboarding branch in `editor`, if it has them.
fn sites(ix: &Index<'_>, editor: &Func<'_>, dialogs: &[usize]) -> Option<(usize, usize)> {
    let code = ix.image.read(editor.start, editor.size())?;
    let insns: Vec<Instruction> =
        Decoder::with_ip(64, code, editor.start as u64, DecoderOptions::NONE)
            .into_iter()
            .collect();
    // A direct call on Windows; on Linux a call through the pointer at `[rip + slot]`.
    let callee = |insn: &Instruction| match insn.op0_kind() {
        OpKind::NearBranch64 => Some(insn.near_branch_target() as usize),
        OpKind::Memory if insn.is_ip_rel_memory_operand() => {
            ix.image.read_usize(insn.ip_rel_memory_address() as usize)
        }
        _ => None,
    };
    let calls_dialog = |from: usize| {
        insns.iter().any(|insn| {
            let at = insn.ip() as usize;
            (from..from + DIALOG_REACH).contains(&at)
                && insn.mnemonic() == Mnemonic::Call
                && callee(insn).is_some_and(|to| dialogs.contains(&to))
        })
    };
    let mut found = Vec::new();
    for (at, window) in insns.windows(3).enumerate() {
        let [not, test, jne] = window else {
            continue;
        };
        if !is_lockout_test(not, test, jne) {
            continue;
        }
        let dialog = jne.near_branch_target() as usize;
        if !calls_dialog(dialog) {
            continue;
        }
        // The fall-through ends where the dialog's block starts.
        let onboarding = insns[at + 3..]
            .iter()
            .take_while(|insn| (insn.ip() as usize) < dialog)
            .find(|insn| insn.flow_control() == FlowControl::ConditionalBranch)
            .filter(|branch| branch.near_branch_target() as usize > dialog)?;
        found.push((jne.ip() as usize + 1, onboarding.ip() as usize));
    }
    match found.as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// [`sites`] on arm64 (macOS): `bics xzr, bit, kept; b.ne`, the `b.ne`'s address, and the first
/// conditional branch after it that jumps past the dialog's block.
fn arm64_sites(ix: &Index<'_>, editor: &Func<'_>, dialogs: &[usize]) -> Option<(usize, usize)> {
    let code = ix.image.read(editor.start, editor.size())?;
    let insns: Vec<(usize, Insn)> = arm64::decode_all(code, editor.start).collect();
    let calls_dialog = |from: usize| {
        insns.iter().any(|&(at, insn)| {
            (from..from + DIALOG_REACH).contains(&at)
                && matches!(insn, Insn::Bl { target } if dialogs.contains(&target))
        })
    };
    let mut found = Vec::new();
    for (at, window) in insns.windows(2).enumerate() {
        let [
            (_, Insn::Other(word)),
            (
                site,
                Insn::BCond {
                    cond,
                    target: dialog,
                },
            ),
        ] = *window
        else {
            continue;
        };
        if word & BICS_MASK != BICS_XZR || cond != arm64::cond::NE || !calls_dialog(dialog) {
            continue;
        }
        let onboarding = insns[at + 2..]
            .iter()
            .take_while(|&&(at, _)| at < dialog)
            .find(|&&(_, insn)| arm64_target(insn).is_some_and(|to| to > dialog))?;
        found.push((site, onboarding.0));
    }
    match found.as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// Where a conditional branch goes: `b.cond`, `cbz`/`cbnz` or `tbz`/`tbnz`.
fn arm64_target(insn: Insn) -> Option<usize> {
    match insn {
        Insn::BCond { target, .. } | Insn::Cbz { target, .. } | Insn::Tbz { target, .. } => {
            Some(target)
        }
        _ => None,
    }
}

/// The instruction at `site`.
fn arm64_at(ix: &Index<'_>, site: usize) -> Insn {
    ix.image
        .read(site, 4)
        .and_then(|b| b.try_into().ok())
        .map_or(Insn::Other(0), |word| {
            arm64::decode(u32::from_le_bytes(word), site)
        })
}

/// `not r64; test r64, r64; jne rel32`, with the `not`'s register tested.
fn is_lockout_test(not: &Instruction, test: &Instruction, jne: &Instruction) -> bool {
    let reg64 = |insn: &Instruction, op: u32| {
        insn.op_kind(op) == OpKind::Register && insn.op_register(op).is_gpr64()
    };
    if not.mnemonic() != Mnemonic::Not || !reg64(not, 0) {
        return false;
    }
    let kept: Register = not.op0_register();
    test.mnemonic() == Mnemonic::Test
        && reg64(test, 0)
        && reg64(test, 1)
        && (test.op0_register() == kept || test.op1_register() == kept)
        && jne.mnemonic() == Mnemonic::Jne
        && jne.len() == 6
}

/// The conditional branch at `site` made unconditional to the same target: `jcc rel8` becomes
/// `jmp rel8`, and `jcc rel32` (`0F 8x`) a `nop` and a `jmp rel32`, which ends where it did.
fn jump_of(ix: &Index<'_>, site: usize) -> Found<Vec<u8>> {
    let head = ix
        .image
        .read(site, 6)
        .ok_or_else(|| format!("{site:#x} is unmapped"))?;
    match head {
        [0x70..=0x7F, rel, ..] => Ok(vec![0xEB, *rel]),
        [0x0F, 0x80..=0x8F, rel @ ..] => {
            let mut jump = vec![0x90, 0xE9];
            jump.extend_from_slice(rel);
            Ok(jump)
        }
        _ => Err(format!(
            "the onboarding branch at {site:#x} is not a plain jcc"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: &[u8], ip: u64) -> Vec<Instruction> {
        Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE)
            .into_iter()
            .collect()
    }

    #[test]
    fn the_stable_lockout_test_is_recognised() {
        // Stable 2.0.102170 at 0x1425a52ac: `not rax; test rax, rbx; jne 0x1425a5344`.
        let insns = decode(
            &[
                0x48, 0xF7, 0xD0, 0x48, 0x85, 0xD8, 0x0F, 0x85, 0x8C, 0, 0, 0,
            ],
            0x1_425a_52ac,
        );
        assert!(is_lockout_test(&insns[0], &insns[1], &insns[2]));
        assert_eq!(insns[2].near_branch_target(), 0x1_425a_5344);
    }

    #[test]
    fn a_test_of_another_register_is_not_the_lockout_test() {
        // `not rax; test rcx, rbx; jne`.
        let insns = decode(
            &[
                0x48, 0xF7, 0xD0, 0x48, 0x85, 0xD9, 0x0F, 0x85, 0x8C, 0, 0, 0,
            ],
            0x1000,
        );
        assert!(!is_lockout_test(&insns[0], &insns[1], &insns[2]));
    }

    #[test]
    fn a_short_jne_is_not_the_lockout_test() {
        // `not rax; test rax, rbx; jne rel8`: no room for the 6-byte nop.
        let insns = decode(&[0x48, 0xF7, 0xD0, 0x48, 0x85, 0xD8, 0x75, 0x10], 0x1000);
        assert!(!is_lockout_test(&insns[0], &insns[1], &insns[2]));
    }

    #[test]
    fn the_lockout_jne_made_jo_never_jumps_after_the_test() {
        // `test rax, rbx; jo`: `test` always clears OF, so the `jo` falls through.
        let insns = decode(&[0x48, 0x85, 0xD8, 0x0F, JO, 0x8C, 0, 0, 0], 0x1000);
        assert_eq!(insns[1].mnemonic(), Mnemonic::Jo);
        assert_eq!(insns[1].len(), 6);
    }

    #[test]
    fn the_mac_lockout_test_is_a_bics_into_xzr() {
        // macOS Stable 2.0.102170 at 0x101b2085c: `bics xzr, x22, x0; b.ne 0x101b208d8`.
        assert_eq!(0xEA20_02DF & BICS_MASK, BICS_XZR);
        // `bics x0, x1, x2` keeps its result and `tst x22, x0` has no `N`: neither is it.
        assert_ne!(0xEA22_0020 & BICS_MASK, BICS_XZR);
        assert_ne!(0xEA00_02DF & BICS_MASK, BICS_XZR);
        let at = 0x1_01b2_0860;
        assert!(matches!(
            arm64::decode(0x5400_03C1, at),
            Insn::BCond {
                cond: arm64::cond::NE,
                target: 0x1_01b2_08d8
            }
        ));
    }

    #[test]
    fn a_mac_cbz_made_a_b_keeps_its_target() {
        // macOS Stable 2.0.102170 at 0x101b208c0: `cbz x0, 0x101b20918`.
        let (site, target) = (0x1_01b2_08c0, 0x1_01b2_0918);
        let b = arm64_b(site, target).unwrap();
        assert!(matches!(arm64::decode(b, site), Insn::B { target: t } if t == target));
    }

    #[test]
    fn a_near_jcc_made_a_jmp_keeps_its_target() {
        // Canary 2.0.102280 at 0x141de5134: `jne 0x141de5437`.
        let site = 0x1_41de_5134_u64;
        let rel = (0x1_41de_5437_u64 - (site + 6)) as u32;
        let mut patched = vec![0x90, 0xE9];
        patched.extend_from_slice(&rel.to_le_bytes());
        let insns = decode(&patched, site);
        assert_eq!(insns[0].mnemonic(), Mnemonic::Nop);
        assert_eq!(insns[1].mnemonic(), Mnemonic::Jmp);
        assert_eq!(insns[1].near_branch_target(), 0x1_41de_5437);
    }
}
