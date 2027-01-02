//! A signature of its own for the macOS copy of Discord Phoenix (P.89), so that macOS keeps the
//! permissions the user gave it.
//!
//! macOS ties Screen Recording, Input Monitoring and the other privacy permissions to the app's
//! bundle id and its signature. Signed ad hoc, every new copy (a Discord update, a new loader
//! environment baked in) is a new app to macOS: the switch in System Settings stays on, but
//! belongs to the old copy, and screen sharing shows nothing until the permission is reset.
//!
//! So the copy is signed with a certificate of its own, made once on this Mac:
//!
//! * a self-signed code-signing certificate ([`COMMON_NAME`]) whose key is not exportable, in a
//!   keychain of PhoeCord's own beside the copy ([`KEYCHAIN`], no password), with only
//!   `/usr/bin/codesign` allowed to use the key. Nothing goes into the login keychain and the
//!   certificate is not trusted system-wide;
//! * the copy gets its own bundle id, [`ID_PREFIX`] and the start of the certificate's SHA-1, and
//!   a designated requirement that names both ([`Identity::requirement`]). A rebuild with the same
//!   key meets it, so the grant stays; anything else signed with that id does not;
//! * `codesign` finds a key only in a keychain on the user's search list, so PhoeCord's keychain is
//!   put on the list for the signing and taken off right after ([`with_keychain`]). A start that
//!   was killed in between leaves it listed: the next one takes it off ([`unlist`]), so does the
//!   uninstall ([`forget`]);
//! * a lost or broken keychain gets a new key, and with it a new bundle id: the new copy asks for
//!   the permissions again and never meets a grant made for the old one.
//!
//! When any of it fails, the copy is signed ad hoc as before and starts all the same.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// PhoeCord's own keychain, in the copy's folder.
pub const KEYCHAIN: &str = "signing.keychain-db";
/// The certificate's name.
pub const COMMON_NAME: &str = "PhoeCord Local";
/// The start of the copy's bundle id.
pub const ID_PREFIX: &str = "dev.phoecord.phoenix.";
/// How many hex digits of the certificate's SHA-1 go into the bundle id.
const ID_DIGITS: usize = 12;

/// The signing identity of the copy: its certificate's SHA-1 (40 hex digits, upper case as
/// `security` prints it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub leaf: String,
}

impl Identity {
    /// The copy's bundle id.
    #[must_use]
    pub fn bundle_id(&self) -> String {
        format!("{ID_PREFIX}{}", self.leaf[..ID_DIGITS].to_ascii_lowercase())
    }

    /// The designated requirement the copy is signed with: its id and this very certificate.
    #[must_use]
    pub fn requirement(&self) -> String {
        format!(
            "identifier \"{}\" and certificate leaf = H\"{}\"",
            self.bundle_id(),
            self.leaf
        )
    }
}

/// The identity named [`COMMON_NAME`] in `security find-identity -p codesigning` output. A
/// self-signed certificate is listed with `CSSMERR_TP_NOT_TRUSTED` after it; that is expected.
#[must_use]
pub fn parse_identity(text: &str) -> Option<Identity> {
    let quoted = format!("\"{COMMON_NAME}\"");
    text.lines().find_map(|line| {
        if !line.contains(&quoted) {
            return None;
        }
        let leaf = line.split_whitespace().nth(1)?;
        (leaf.len() == 40 && leaf.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Identity {
            leaf: leaf.to_ascii_uppercase(),
        })
    })
}

/// The keychains of `security list-keychains -d user` output, each a quoted path on a line.
/// `None` when a line is not one: the list is then left alone.
#[must_use]
pub fn parse_search_list(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let path = line.strip_prefix('"')?.strip_suffix('"')?;
        out.push(path.to_string());
    }
    Some(out)
}

/// `list` with `keychain` added at its end (`add`) or taken out; `None` when it is already so.
#[must_use]
pub fn with_keychain(list: &[String], keychain: &str, add: bool) -> Option<Vec<String>> {
    let listed = list.iter().any(|k| k == keychain);
    match (add, listed) {
        (true, false) => {
            let mut out = list.to_vec();
            out.push(keychain.to_string());
            Some(out)
        }
        (false, true) => Some(list.iter().filter(|k| *k != keychain).cloned().collect()),
        _ => None,
    }
}

/// Where PhoeCord's keychain is for the copies in `copy_dir`.
#[must_use]
pub fn keychain_path(copy_dir: &Path) -> PathBuf {
    copy_dir.join(KEYCHAIN)
}

const SECURITY: &str = "/usr/bin/security";
const OPENSSL: &str = "/usr/bin/openssl";
const CODESIGN: &str = "/usr/bin/codesign";

fn output(cmd: &mut Command) -> Result<String> {
    let out = cmd
        .output()
        .with_context(|| format!("running {:?}", cmd.get_program()))?;
    if !out.status.success() {
        bail!(
            "{:?} failed: {}",
            cmd.get_program(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Puts PhoeCord's keychain on the user's search list (`add`) or takes it off. Reads the list
/// right before, so a keychain another program added meanwhile stays.
fn search_list(keychain: &Path, add: bool) -> Result<()> {
    let text = output(Command::new(SECURITY).args(["list-keychains", "-d", "user"]))?;
    let list = parse_search_list(&text).context("the keychain search list does not read")?;
    let Some(new) = with_keychain(&list, &keychain.to_string_lossy(), add) else {
        return Ok(());
    };
    output(
        Command::new(SECURITY)
            .args(["list-keychains", "-d", "user", "-s"])
            .args(&new),
    )
    .map(|_| ())
}

/// Takes PhoeCord's keychain off the search list if a start that was stopped while signing left
/// it there. Never fails the caller.
pub fn unlist(copy_dir: &Path) {
    let keychain = keychain_path(copy_dir);
    if !keychain.exists() {
        return;
    }
    if let Err(e) = search_list(&keychain, false) {
        tracing::warn!("macOS copy: keychain search list not restored: {e:#}");
    }
}

/// The identity in PhoeCord's keychain, or `None` when there is none or it does not read.
pub fn identity(copy_dir: &Path) -> Option<Identity> {
    let keychain = keychain_path(copy_dir);
    if !keychain.is_file() {
        return None;
    }
    output(
        Command::new(SECURITY)
            .args(["unlock-keychain", "-p", ""])
            .arg(&keychain),
    )
    .ok()?;
    let text = output(
        Command::new(SECURITY)
            .args(["find-identity", "-p", "codesigning"])
            .arg(&keychain),
    )
    .ok()?;
    parse_identity(&text)
}

/// Makes a new key and certificate in a new PhoeCord keychain. A keychain that is there but
/// gives no identity is kept aside as `signing.previous` (never deleted), so a key that was only
/// unreadable for a moment is not lost.
fn make_identity(copy_dir: &Path) -> Result<()> {
    let keychain = keychain_path(copy_dir);
    if keychain.exists() {
        let aside = copy_dir.join("signing.previous");
        let _ = std::fs::remove_file(&aside);
        std::fs::rename(&keychain, &aside).context("putting the old signing keychain aside")?;
    }
    let work = copy_dir.join(format!("signing.new-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o700))?;
    }
    let made = (|| -> Result<()> {
        let conf = work.join("cert.conf");
        std::fs::write(
            &conf,
            "[req]\ndistinguished_name=dn\nx509_extensions=ext\n[dn]\n[ext]\n\
             basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n\
             extendedKeyUsage=critical,codeSigning\n",
        )?;
        let (key, cert, p12) = (
            work.join("key.pem"),
            work.join("cert.pem"),
            work.join("id.p12"),
        );
        let pass = output(Command::new(OPENSSL).args(["rand", "-hex", "32"]))?
            .trim()
            .to_string();
        output(
            Command::new(OPENSSL)
                .args(["req", "-new", "-x509", "-nodes", "-newkey", "rsa:2048"])
                .args(["-days", "7300", "-subj"])
                .arg(format!("/CN={COMMON_NAME}"))
                .arg("-config")
                .arg(&conf)
                .arg("-keyout")
                .arg(&key)
                .arg("-out")
                .arg(&cert),
        )?;
        output(
            Command::new(OPENSSL)
                .args(["pkcs12", "-export", "-name", COMMON_NAME])
                .arg("-inkey")
                .arg(&key)
                .arg("-in")
                .arg(&cert)
                .args(["-passout", "env:PHOECORD_SIGNING_PASS"])
                .env("PHOECORD_SIGNING_PASS", &pass)
                .arg("-out")
                .arg(&p12),
        )?;
        output(
            Command::new(SECURITY)
                .args(["create-keychain", "-p", ""])
                .arg(&keychain),
        )?;
        // `create-keychain` puts the new keychain on the search list; it is wanted there only
        // while signing.
        let _ = search_list(&keychain, false);
        // No lock after a timeout or on sleep: the copy is signed at a Discord start.
        let _ = output(
            Command::new(SECURITY)
                .arg("set-keychain-settings")
                .arg(&keychain),
        );
        output(
            Command::new(SECURITY)
                .args(["unlock-keychain", "-p", ""])
                .arg(&keychain),
        )?;
        // `-x`: the key cannot be exported again; `-T`: codesign may use it without asking.
        output(
            Command::new(SECURITY)
                .arg("import")
                .arg(&p12)
                .args(["-f", "pkcs12", "-P", &pass, "-x", "-T", CODESIGN, "-k"])
                .arg(&keychain),
        )?;
        // Since macOS 10.12 a key also names the tools allowed by partition; without this
        // codesign may still ask for the (empty) keychain password once.
        let _ = output(
            Command::new(SECURITY)
                .args([
                    "set-key-partition-list",
                    "-S",
                    "apple-tool:,apple:",
                    "-s",
                    "-k",
                    "",
                ])
                .arg(&keychain),
        );
        Ok(())
    })();
    // The key's PEM and the transfer file are gone either way: the key lives on only in the
    // keychain.
    let _ = std::fs::remove_dir_all(&work);
    if made.is_err() {
        let _ = std::fs::remove_file(&keychain);
    }
    made
}

/// A file in the copy's folder: signing with the copy's own certificate failed at this time.
const FAILED: &str = "signing.failed";
/// How long the copy stays ad hoc after such a failure before the next try.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Whether signing with the copy's own certificate failed less than [`RETRY_AFTER`] ago. A copy
/// whose own signature keeps failing is signed ad hoc meanwhile, instead of being made again at
/// every start.
#[must_use]
pub fn failed_lately(copy_dir: &Path) -> bool {
    std::fs::metadata(copy_dir.join(FAILED))
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < RETRY_AFTER))
}

/// Notes a failure for [`failed_lately`].
pub fn note_failure(copy_dir: &Path) {
    let _ = std::fs::write(copy_dir.join(FAILED), b"");
}

/// The identity of the copies in `copy_dir`, made first when there is none.
pub fn ensure_identity(copy_dir: &Path) -> Result<Identity> {
    if let Some(id) = identity(copy_dir) {
        return Ok(id);
    }
    make_identity(copy_dir).context("making the local signing certificate")?;
    identity(copy_dir).context("the new signing certificate does not read")
}

/// Signs `bundle` with `id` from PhoeCord's keychain in `copy_dir`, and checks the signature
/// against its requirement. The keychain is on the search list only for the `codesign` call.
pub fn sign(bundle: &Path, copy_dir: &Path, id: &Identity) -> Result<()> {
    let keychain = keychain_path(copy_dir);
    search_list(&keychain, true).context("making the signing key available")?;
    let signed = output(
        Command::new(CODESIGN)
            .args(["--force", "--keychain"])
            .arg(&keychain)
            .args(["--sign", &id.leaf, "--timestamp=none", "--requirements"])
            .arg(format!("=designated => {}", id.requirement()))
            .arg(bundle),
    );
    let unlisted = search_list(&keychain, false);
    signed.context("signing the copy")?;
    unlisted.context("taking the signing keychain off the search list")?;
    output(
        Command::new(CODESIGN)
            .arg("--verify")
            .arg(format!("-R={}", id.requirement()))
            .arg(bundle),
    )
    .context("the copy's signature does not meet its requirement")?;
    Ok(())
}

/// Signs `bundle` ad hoc, without the hardened runtime (what every copy got before).
pub fn sign_ad_hoc(bundle: &Path) -> Result<()> {
    output(
        Command::new(CODESIGN)
            .args(["--force", "--sign", "-"])
            .arg(bundle),
    )
    .map(|_| ())
}

/// Uninstall: PhoeCord's keychain off the search list and closed, before its folder goes.
pub fn forget(copy_dir: &Path) {
    let keychain = keychain_path(copy_dir);
    if !keychain.exists() {
        return;
    }
    unlist(copy_dir);
    let _ = output(Command::new(SECURITY).arg("delete-keychain").arg(&keychain));
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAF: &str = "0A1B2C3D4E5F60718293A4B5C6D7E8F901234567";

    #[test]
    fn the_identity_is_read_from_security_s_list() {
        let text = format!(
            "\nPolicy: Code Signing\n  Matching identities\n  1) {LEAF} \"PhoeCord Local\" (CSSMERR_TP_NOT_TRUSTED)\n     1 identities found\n"
        );
        let id = parse_identity(&text).unwrap();
        assert_eq!(id.leaf, LEAF);
        assert_eq!(id.bundle_id(), "dev.phoecord.phoenix.0a1b2c3d4e5f");
        assert_eq!(
            id.requirement(),
            format!(
                "identifier \"dev.phoecord.phoenix.0a1b2c3d4e5f\" and certificate leaf = H\"{LEAF}\""
            )
        );
        assert_eq!(parse_identity("     0 identities found\n"), None);
        assert_eq!(
            parse_identity("  1) NOTHEX \"PhoeCord Local\"\n"),
            None,
            "only a 40-digit SHA-1"
        );
        assert_eq!(
            parse_identity(&format!("  1) {LEAF} \"Someone Else\"\n")),
            None
        );
    }

    #[test]
    fn a_failure_waits_a_day() {
        let t = tempfile::tempdir().unwrap();
        assert!(!failed_lately(t.path()));
        note_failure(t.path());
        assert!(failed_lately(t.path()));
    }

    #[test]
    fn the_search_list_keeps_every_other_keychain() {
        let text = "    \"/Users/u/Library/Keychains/login.keychain-db\"\n    \"/Library/Keychains/System.keychain\"\n";
        let list = parse_search_list(text).unwrap();
        assert_eq!(list.len(), 2);
        let ours =
            "/Users/u/Library/Application Support/phoecord/phoenix-macos/signing.keychain-db";
        let added = with_keychain(&list, ours, true).unwrap();
        assert_eq!(added.len(), 3);
        assert_eq!(added[..2], list[..]);
        assert_eq!(with_keychain(&added, ours, true), None, "listed once");
        assert_eq!(with_keychain(&added, ours, false).unwrap(), list);
        assert_eq!(with_keychain(&list, ours, false), None);
        assert_eq!(parse_search_list("not quoted\n"), None, "left alone");
    }
}
