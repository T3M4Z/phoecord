//! Checking that a file was signed with a PhoeCord release key (minisign, the same keys as the
//! app's own updates: `phoecord-installer`, `update.rs`). The trusted comment says what was
//! signed, so a signature of one kind of file never passes for another.

use minisign_verify::{PublicKey, Signature};

/// The release public keys; a signature of either is accepted.
pub const RELEASE_KEYS: [&str; 2] = [
    include_str!("../../phoecord-installer/update-key.pub"),
    include_str!("../../phoecord-installer/update-key-2.pub"),
];

/// The trusted comment of `signature` when it is a signature of `data` by one of `keys`
/// (`minisign.pub` texts). Only prehashed (current minisign) signatures count.
pub fn trusted_comment(keys: &[&str], data: &[u8], signature: &[u8]) -> Option<String> {
    let signature = Signature::decode(std::str::from_utf8(signature).ok()?).ok()?;
    keys.iter()
        .filter_map(|k| PublicKey::decode(k).ok())
        .find(|k| k.verify(data, &signature, false).is_ok())?;
    Some(signature.trusted_comment().trim().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use base64::Engine as _;
    use blake2::Digest as _;
    use ed25519_dalek::{Signer as _, SigningKey};

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// `minisign.pub` of the key made from `seed`.
    pub(crate) fn public(seed: u8) -> String {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let bin = [&b"Ed"[..], &[seed; 8], key.verifying_key().as_bytes()].concat();
        format!("untrusted comment: test key\n{}\n", b64(&bin))
    }

    /// `minisign -S -m <data> -t <comment>` with that key.
    pub(crate) fn sign(seed: u8, data: &[u8], comment: &str) -> Vec<u8> {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let sig = key.sign(&blake2::Blake2b512::digest(data)).to_bytes();
        let bin = [&b"ED"[..], &[seed; 8], &sig].concat();
        let global = key
            .sign(&[&sig[..], comment.as_bytes()].concat())
            .to_bytes();
        format!(
            "untrusted comment: test\n{}\ntrusted comment: {comment}\n{}\n",
            b64(&bin),
            b64(&global)
        )
        .into_bytes()
    }

    #[test]
    fn only_a_signature_of_these_bytes_by_one_of_the_keys_passes() {
        let (one, two) = (public(1), public(2));
        let keys = [one.as_str(), two.as_str()];
        let sig = sign(2, b"data", "phoecord-data 1");
        assert_eq!(
            trusted_comment(&keys, b"data", &sig).as_deref(),
            Some("phoecord-data 1")
        );
        assert_eq!(trusted_comment(&keys, b"other", &sig), None);
        assert_eq!(trusted_comment(&keys[..1], b"data", &sig), None);
        assert_eq!(trusted_comment(&keys, b"data", b"not a signature"), None);
        for key in RELEASE_KEYS {
            assert!(PublicKey::decode(key).is_ok());
            assert_eq!(trusted_comment(&[key], b"data", &sig), None);
        }
    }
}
