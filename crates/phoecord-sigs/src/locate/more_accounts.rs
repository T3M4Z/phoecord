//! Where Phoenix keeps its account switcher to five accounts, for MoreAccounts.
//!
//! The client has no check when an account is added. The five are kept in four places:
//!
//! - **keep**: after a sign-in the client puts the account into its list of saved accounts
//!   (`accounts.json`) and then splits the list at five (`split_off(5)`): what falls off is
//!   forgotten and its saved sign-in deleted. A small function the "remember" step calls holds
//!   it: the test `len > 5`, the `len - 5` of the tail, the `5` the list is cut to and the
//!   `5 * size` where the tail starts.
//! - **import**: the first start reads the accounts of the old desktop app and takes at most
//!   five (`len > 4` skips the rest).
//! - **notice**: the "Manage Accounts" window hides its "you can only add 5 accounts" notice
//!   after a log out when fewer than five are left (`len <= 4`).
//! - **text**: that notice says `{maxNumAccounts}` with a literal `5.0`.
//!
//! MoreAccounts needs all four or none: a higher limit in the window with the old `split_off(5)`
//! would sign the sixth account out at once. Each site is the immediate of one instruction, so
//! the loader rewrites it for the count set in the plugin.
//!
//! The sites are found by the strings their functions use and by the instruction shapes, the same
//! on Windows and Linux x86-64 and on macOS arm64. Tokens are never read: only the counts.

use crate::{Found, index::Index, index::Isa};

/// How many accounts Phoenix keeps.
pub const SHIPPED: u8 = 5;
/// The most MoreAccounts allows.
pub const MOST: u8 = 20;

/// The log line of the step that remembers an account after a sign-in.
const REMEMBER: &[u8] = b"saved accounts unreadable, not remembering this one now";
/// A log line of the old desktop app's import.
const IMPORT: &[u8] = b"electron sync: could not list Electron's accounts";
/// The element id of the "Add an account" button the window focuses after a log out.
const ADD: &[u8] = b"accounts-add";
/// The notice's translation key.
const TEXT: &[u8] = b"MULTI_ACCOUNT_MAX_ACCOUNTS_ERROR";
/// The biggest function the split can be.
const SPLIT_SIZE: usize = 0x180;

/// How the immediate of a site is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Field {
    /// x86-64: the last byte of the instruction, sign-extended.
    Imm8,
    /// x86-64: the last four bytes.
    Imm32,
    /// x86-64: the eight bytes of a `mov r64, imm64`.
    Imm64,
    /// arm64: the `imm12` of an `add` or `subs` with no shift.
    Imm12,
    /// arm64: the `imm16` of a `movz`.
    MovZ,
}

/// What the immediate is, for a limit of `n` accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Meaning {
    /// `n`.
    Most,
    /// `n - 1`.
    Below,
    /// `-n`.
    Minus,
    /// `n` times the size of a saved account.
    Bytes(u32),
    /// `n` as an `f64`.
    Float,
}

/// One immediate to rewrite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Limit {
    /// The first byte of the immediate on x86-64, of the instruction on arm64.
    pub site: usize,
    pub field: Field,
    pub meaning: Meaning,
    /// The bytes as the build ships them, `len()` of them.
    pub shipped: [u8; 8],
}

impl Limit {
    /// How many bytes the rewrite covers.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self.field {
            Field::Imm8 => 1,
            Field::Imm32 | Field::Imm12 | Field::MovZ => 4,
            Field::Imm64 => 8,
        }
    }

    /// Always false: a site has bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        false
    }

    /// The value the immediate holds for `n` accounts, or `None` when it does not fit.
    fn value(&self, n: u8) -> Option<u64> {
        let n = u64::from(n);
        match self.meaning {
            Meaning::Most => Some(n),
            Meaning::Below => n.checked_sub(1),
            Meaning::Minus => Some(n.wrapping_neg()),
            Meaning::Bytes(size) => n.checked_mul(u64::from(size)),
            Meaning::Float => Some((n as f64).to_bits()),
        }
    }

    /// The bytes for `n` accounts, `len()` of them used, or `None` when `n` does not fit here.
    #[must_use]
    pub fn with(&self, n: u8) -> Option<[u8; 8]> {
        let value = self.value(n)?;
        let mut out = self.shipped;
        match self.field {
            Field::Imm8 => {
                let v = value as i64;
                if !(-128..=127).contains(&v) {
                    return None;
                }
                out[0] = v as u8;
            }
            Field::Imm32 => out[..4].copy_from_slice(&u32::try_from(value).ok()?.to_le_bytes()),
            Field::Imm64 => out.copy_from_slice(&value.to_le_bytes()),
            Field::Imm12 => {
                if value > 0xFFF {
                    return None;
                }
                let word = u32::from_le_bytes(self.shipped[..4].try_into().ok()?);
                let word = word & !(0xFFF << 10) | (value as u32) << 10;
                out[..4].copy_from_slice(&word.to_le_bytes());
            }
            Field::MovZ => {
                let word = u32::from_le_bytes(self.shipped[..4].try_into().ok()?);
                let shift = 16 * ((word >> 21) & 3);
                if value & !(0xFFFF << shift) != 0 {
                    return None;
                }
                let imm = (value >> shift) as u32;
                let word = word & !(0xFFFF << 5) | imm << 5;
                out[..4].copy_from_slice(&word.to_le_bytes());
            }
        }
        Some(out)
    }
}

/// Every site of the limit, keep first, or why one is missing. All four parts must be found.
pub fn limits(ix: &Index<'_>) -> Found<Vec<Limit>> {
    if !matches!(ix.isa, Isa::X86_64 { .. } | Isa::Aarch64) {
        return Err("only x86-64 and arm64".into());
    }
    let mut all = keep(ix)?;
    all.push(import(ix)?);
    all.push(notice(ix)?);
    all.push(text(ix)?);
    for limit in &all {
        if limit.with(MOST).is_none() || limit.with(SHIPPED) != Some(limit.shipped) {
            return Err(format!("the limit at {:#x} does not hold 5", limit.site));
        }
    }
    Ok(all)
}

/// The instructions of `func` as `(address, bytes)`.
fn insns<'a>(ix: &'a Index<'_>, func: &crate::index::Func<'_>) -> Vec<(usize, &'a [u8])> {
    func.steps()
        .iter()
        .filter_map(|s| Some((s.at, ix.image.read(s.at, usize::from(s.len))?)))
        .collect()
}

fn word(code: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(code.get(..4)?.try_into().ok()?))
}

fn shipped(code: &[u8]) -> [u8; 8] {
    let mut out = [0; 8];
    let n = code.len().min(8);
    out[..n].copy_from_slice(&code[..n]);
    out
}

/// x86-64: a REX.W `op r/m64, imm8` (`83 /digit ib`) holding `value`, its `/digit` and whether
/// it works on a register.
fn x86_imm8(code: &[u8], digit: u8, value: u8) -> Option<bool> {
    let [rex, 0x83, modrm, ..] = *code else {
        return None;
    };
    (rex & 0xF8 == 0x48 && (modrm >> 3) & 7 == digit && code.last() == Some(&value))
        .then_some(modrm >> 6 == 3)
}

/// x86-64: a `ja` (`77` or `0F 87`) or `jbe` (`76` or `0F 86`), as its low opcode nibble.
fn x86_jcc(code: &[u8]) -> Option<u8> {
    match *code {
        [op @ (0x76 | 0x77), _] => Some(op & 0xF),
        [0x0F, op @ (0x86 | 0x87), ..] => Some(op & 0xF),
        _ => None,
    }
}

const JA: u8 = 7;
const JBE: u8 = 6;

/// arm64: `subs` (`cmp` when `rd` is `xzr`) or `add` of a 64-bit register and an unshifted
/// `imm12`, as `(is_subs, rd, rn, imm)`.
fn a64_imm12(word: u32) -> Option<(bool, u32, u32, u32)> {
    let subs = match word & 0xFFC0_0000 {
        0xF100_0000 => true,
        0x9100_0000 => false,
        _ => return None,
    };
    Some((subs, word & 31, (word >> 5) & 31, (word >> 10) & 0xFFF))
}

/// arm64: a `movz` as `(imm16, shift in halfwords)`.
fn a64_movz(word: u32) -> Option<(u32, u32)> {
    (word & 0x7F80_0000 == 0x5280_0000).then_some(((word >> 5) & 0xFFFF, (word >> 21) & 3))
}

/// arm64: `b.hi`.
fn a64_bhi(word: u32) -> bool {
    word & 0xFF00_001F == 0x5400_0008
}

/// The split at five, in the one small function the remember step calls that holds it.
fn keep(ix: &Index<'_>) -> Found<Vec<Limit>> {
    let mut callees: Vec<usize> = ix
        .literal(REMEMBER)
        .iter()
        .flat_map(|f| f.calls())
        .collect();
    if callees.is_empty() {
        return Err("no remember step".into());
    }
    callees.sort_unstable();
    callees.dedup();
    let found: Vec<Vec<Limit>> = ix
        .funcs(callees)
        .iter()
        .filter(|f| f.size() <= SPLIT_SIZE)
        .filter_map(|f| split(ix, f))
        .collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(format!("the split at five matched {} times", found.len())),
    }
}

/// The split's sites in `func`, when it has each of them once.
fn split(ix: &Index<'_>, func: &crate::index::Func<'_>) -> Option<Vec<Limit>> {
    let code = insns(ix, func);
    let mut sites = Vec::new();
    let mut one = |found: Vec<Limit>| -> Option<()> {
        let [only] = found[..] else { return None };
        sites.push(only);
        Some(())
    };
    if ix.isa == Isa::Aarch64 {
        let words: Vec<(usize, u32)> = code
            .iter()
            .filter_map(|&(at, c)| Some((at, word(c)?)))
            .collect();
        let at = |a: usize, w: u32, field, meaning| Limit {
            site: a,
            field,
            meaning,
            shipped: shipped(&w.to_le_bytes()),
        };
        // `subs xd, xn, #5` with `rd` a register: the tail's length and the test.
        one(words
            .iter()
            .filter(|&&(_, w)| {
                matches!(a64_imm12(w), Some((true, rd, _, imm)) if rd != 31 && imm == u32::from(SHIPPED))
            })
            .map(|&(a, w)| at(a, w, Field::Imm12, Meaning::Most))
            .collect())?;
        // `mov w, #5`: the length the list is cut to.
        one(words
            .iter()
            .filter(|&&(_, w)| a64_movz(w) == Some((u32::from(SHIPPED), 0)))
            .map(|&(a, w)| at(a, w, Field::MovZ, Meaning::Most))
            .collect())?;
        // `add x, x, #5 * size`, where `size` is a `movz` of the function.
        let sizes: Vec<u32> = words
            .iter()
            .filter_map(|&(_, w)| a64_movz(w).filter(|m| m.1 == 0).map(|m| m.0))
            .filter(|&s| s > 8)
            .collect();
        one(words
            .iter()
            .filter_map(|&(a, w)| {
                let (false, _, _, imm) = a64_imm12(w)? else {
                    return None;
                };
                let size = sizes.iter().find(|&&s| s * u32::from(SHIPPED) == imm)?;
                Some(at(a, w, Field::Imm12, Meaning::Bytes(*size)))
            })
            .collect())?;
        return Some(sites);
    }
    let x86 = |at: usize, c: &[u8], field: Field, meaning| {
        let width = match field {
            Field::Imm8 => 1,
            Field::Imm64 => 8,
            _ => 4,
        };
        let site = at + c.len() - width;
        Limit {
            site,
            field,
            meaning,
            shipped: shipped(&c[c.len() - width..]),
        }
    };
    // `cmp r64, 5; jbe`.
    one(code
        .windows(2)
        .filter(|p| x86_imm8(p[0].1, 7, SHIPPED) == Some(true) && x86_jcc(p[1].1) == Some(JBE))
        .map(|p| x86(p[0].0, p[0].1, Field::Imm8, Meaning::Most))
        .collect())?;
    // `add r64, -5`.
    one(code
        .iter()
        .filter(|(_, c)| x86_imm8(c, 0, SHIPPED.wrapping_neg()) == Some(true))
        .map(|&(at, c)| x86(at, c, Field::Imm8, Meaning::Minus))
        .collect())?;
    // `mov qword ptr [r + d8], 5`: the list's new length.
    one(code
        .iter()
        .filter(|(_, c)| {
            matches!(**c, [rex, 0xC7, modrm, ..] if rex & 0xF8 == 0x48 && (modrm >> 3) & 7 == 0 && modrm >> 6 != 3)
                && c.ends_with(&u32::from(SHIPPED).to_le_bytes())
        })
        .map(|&(at, c)| x86(at, c, Field::Imm32, Meaning::Most))
        .collect())?;
    // `mov r32, 5 * size`, where `size` is another immediate of the function.
    let imm32 = |c: &[u8]| -> Option<u32> {
        let body = match *c {
            [0x41, op, ..] if op & 0xF8 == 0xB8 && c.len() == 6 => &c[2..],
            [op, ..] if op & 0xF8 == 0xB8 && c.len() == 5 => &c[1..],
            _ => return None,
        };
        Some(u32::from_le_bytes(body.try_into().ok()?))
    };
    let sizes: Vec<u32> = code
        .iter()
        .filter_map(|(_, c)| {
            // `mov r32, imm32`, or `mov qword ptr [rsp + d8], imm32` (Win64's fifth argument).
            imm32(c).or_else(|| {
                if !matches!(**c, [0x48, 0xC7, 0x44, 0x24, _, ..]) {
                    return None;
                }
                Some(u32::from_le_bytes(c.get(c.len() - 4..)?.try_into().ok()?))
            })
        })
        .filter(|&s| s > 8)
        .collect();
    one(code
        .iter()
        .filter_map(|&(at, c)| {
            let v = imm32(c)?;
            let size = sizes.iter().find(|&&s| s * u32::from(SHIPPED) == v)?;
            Some(x86(at, c, Field::Imm32, Meaning::Bytes(*size)))
        })
        .collect())?;
    Some(sites)
}

/// `len > 4` in the import of the old app's accounts.
fn import(ix: &Index<'_>) -> Found<Limit> {
    let found = below_five(ix, IMPORT, |_| true);
    crate::one("the import's five", &found)
}

/// `len <= 4` before the window clears its notice and focuses "Add an account".
fn notice(ix: &Index<'_>) -> Found<Limit> {
    let found = below_five(ix, ADD, |next| next);
    crate::one("the notice's five", &found)
}

/// The `cmp len, 4; ja` (`b.hi`) sites in the functions using `literal`; `clears` tells whether
/// the instruction after the branch clears a byte, and filters on that.
fn below_five(ix: &Index<'_>, literal: &[u8], keep: impl Fn(bool) -> bool) -> Vec<Limit> {
    let below = SHIPPED - 1;
    let mut found = Vec::new();
    for func in ix.literal(literal).iter() {
        let code = insns(ix, func);
        for (n, w) in code.windows(3).enumerate() {
            let (at, c) = w[1];
            let next = code.get(n + 3).map(|x| x.1);
            if ix.isa == Isa::Aarch64 {
                let (Some(load), Some(cmp), Some(branch)) = (word(w[0].1), word(c), word(w[2].1))
                else {
                    continue;
                };
                let Some((true, 31, rn, imm)) = a64_imm12(cmp) else {
                    continue;
                };
                // `ldr x<rn>, [..]` right before: a length.
                let loads = load & 0xFFC0_0000 == 0xF940_0000 && load & 31 == rn;
                if imm != u32::from(below) || !loads || !a64_bhi(branch) {
                    continue;
                }
                // `strb wzr, [..]` after the branch.
                let clears = next
                    .and_then(word)
                    .is_some_and(|s| s & 0xFFC0_001F == 0x3900_001F);
                if keep(clears) {
                    found.push(Limit {
                        site: at,
                        field: Field::Imm12,
                        meaning: Meaning::Below,
                        shipped: shipped(c),
                    });
                }
                continue;
            }
            // `cmp qword ptr [..], 4; ja`.
            if x86_imm8(c, 7, below) != Some(false) || x86_jcc(w[2].1) != Some(JA) {
                continue;
            }
            // `mov byte ptr [..], 0` after the branch.
            let clears = next.is_some_and(|s| {
                matches!(*s, [0xC6, ..] | [0x41, 0xC6, ..]) && s.last() == Some(&0)
            });
            if keep(clears) {
                found.push(Limit {
                    site: at + c.len() - 1,
                    field: Field::Imm8,
                    meaning: Meaning::Below,
                    shipped: shipped(&c[c.len() - 1..]),
                });
            }
        }
    }
    found
}

/// The notice's `5.0`.
fn text(ix: &Index<'_>) -> Found<Limit> {
    let five = f64::from(SHIPPED).to_bits();
    let mut found = Vec::new();
    for func in ix.literal(TEXT).iter() {
        for (at, c) in insns(ix, func) {
            if ix.isa == Isa::Aarch64 {
                if word(c).and_then(a64_movz) == Some(((five >> 48) as u32, 3))
                    && word(c).is_some_and(|w| w >> 31 == 1)
                {
                    found.push(Limit {
                        site: at,
                        field: Field::MovZ,
                        meaning: Meaning::Float,
                        shipped: shipped(c),
                    });
                }
            } else if matches!(*c, [rex, op, ..] if rex & 0xFA == 0x48 && op & 0xF8 == 0xB8)
                && c.len() == 10
                && c[2..] == five.to_le_bytes()
            {
                found.push(Limit {
                    site: at + 2,
                    field: Field::Imm64,
                    meaning: Meaning::Float,
                    shipped: shipped(&c[2..]),
                });
            }
        }
    }
    crate::one("the notice text's 5", &found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(field: Field, meaning: Meaning, bytes: &[u8]) -> Limit {
        Limit {
            site: 0x1000,
            field,
            meaning,
            shipped: shipped(bytes),
        }
    }

    #[test]
    fn x86_immediates_take_the_count() {
        assert_eq!(
            limit(Field::Imm8, Meaning::Most, &[5]).with(12).unwrap()[0],
            12
        );
        assert_eq!(
            limit(Field::Imm8, Meaning::Below, &[4]).with(12).unwrap()[0],
            11
        );
        assert_eq!(
            limit(Field::Imm8, Meaning::Minus, &[0xFB])
                .with(12)
                .unwrap()[0],
            0xF4
        );
        let bytes = limit(Field::Imm32, Meaning::Bytes(0x68), &[8, 2, 0, 0]);
        assert_eq!(bytes.with(20).unwrap()[..4], 0x820u32.to_le_bytes());
        let text = limit(Field::Imm64, Meaning::Float, &5f64.to_bits().to_le_bytes());
        assert_eq!(text.with(7).unwrap(), 7f64.to_bits().to_le_bytes());
    }

    #[test]
    fn arm64_immediates_take_the_count() {
        // `subs x21, x8, #5`.
        let subs = limit(Field::Imm12, Meaning::Most, &0xF100_1515u32.to_le_bytes());
        assert_eq!(
            u32::from_le_bytes(subs.with(9).unwrap()[..4].try_into().unwrap()),
            0xF100_2515
        );
        // `add x1, x9, #0x208` becomes `#0x820` for 20.
        let add = limit(
            Field::Imm12,
            Meaning::Bytes(0x68),
            &0x9108_2121u32.to_le_bytes(),
        );
        let w = u32::from_le_bytes(add.with(20).unwrap()[..4].try_into().unwrap());
        assert_eq!((w >> 10) & 0xFFF, 0x820);
        // `mov w9, #5`.
        let movz = limit(Field::MovZ, Meaning::Most, &0x5280_00A9u32.to_le_bytes());
        let w = u32::from_le_bytes(movz.with(6).unwrap()[..4].try_into().unwrap());
        assert_eq!(w, 0x5280_00C9);
        // `mov x9, #0x4014000000000000` becomes 20.0.
        let float = limit(Field::MovZ, Meaning::Float, &0xD2E8_0289u32.to_le_bytes());
        let w = u32::from_le_bytes(float.with(20).unwrap()[..4].try_into().unwrap());
        assert_eq!(u64::from((w >> 5) & 0xFFFF) << 48, 20f64.to_bits());
    }

    #[test]
    fn the_shipped_count_gives_the_shipped_bytes() {
        for l in [
            limit(Field::Imm8, Meaning::Minus, &[0xFB]),
            limit(Field::Imm8, Meaning::Below, &[4]),
            limit(Field::MovZ, Meaning::Float, &0xD2E8_0289u32.to_le_bytes()),
            limit(
                Field::Imm12,
                Meaning::Bytes(0x68),
                &0x9108_2121u32.to_le_bytes(),
            ),
        ] {
            assert_eq!(l.with(SHIPPED), Some(l.shipped));
        }
    }

    #[test]
    fn a_count_that_does_not_fit_is_refused() {
        let add = limit(
            Field::Imm12,
            Meaning::Bytes(0x400),
            &0x9100_0000u32.to_le_bytes(),
        );
        assert_eq!(add.with(20), None);
    }
}
