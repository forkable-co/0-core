//! Server-side cross-signing + key-backup bootstrap: mint a user's Matrix cross-signing identity
//! (master / self-signing / user-signing keys) AND their key-backup key so the org can custody both
//! and the user's device comes up *verified* on first link, with no browser, no IT-assisted "setup"
//! visit, and no interactive auth — and so a later device restores message history silently.
//!
//! Why this works without the one-time auth-server approval the browser setup needs: the homeserver
//! skips UIA for a FIRST-TIME cross-signing upload (MSC3967 — the account has no existing keys), and
//! `keys/device_signing/upload` does not verify the key signatures (it stores them as presented). So
//! an appservice-authenticated session can publish a fresh identity directly. We still sign the
//! self/user-signing keys (and the backup's `auth_data`) with the master so other clients trust them.
//!
//! The custodied value is the SDK `SecretsBundle` the device imports (`importSecretsBundle`): the three
//! cross-signing PRIVATE seeds plus an optional `backup` field (the curve25519 backup private key + its
//! homeserver version), base64 standard-unpadded — byte-for-byte the shape the browser's
//! `exportSecretsBundle()` produces, so custody is interchangeable with the browser flow.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use x25519_dalek::{PublicKey, StaticSecret};

/// The one key-backup algorithm Matrix uses.
pub const BACKUP_ALGORITHM: &str = "m.megolm_backup.v1.curve25519-aes-sha2";

/// Matrix key encoding: standard base64, no padding.
fn b64(bytes: &[u8]) -> String {
    STANDARD_NO_PAD.encode(bytes)
}

/// Decode a standard-unpadded-base64 32-byte key.
fn b64_32(s: &str) -> Option<[u8; 32]> {
    STANDARD_NO_PAD.decode(s).ok()?.try_into().ok()
}

/// A fresh ed25519 key from the OS CSPRNG. Fallible so no panicking accessor sits on a production path;
/// the only failure is the OS RNG being unavailable.
fn gen_key() -> Result<SigningKey, getrandom::Error> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed)?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Append `s` as a JSON string literal (minimal escaping). Infallible — avoids a panicking
/// `serde_json::to_string` on the signing path.
fn push_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serialise `v` as Matrix canonical JSON (object keys sorted, no insignificant whitespace). Used only
/// to produce the exact bytes a signature is computed over, so it must not depend on `serde_json`'s map
/// ordering (which varies with the `preserve_order` feature), and it is infallible so no panicking
/// serialiser sits on the signing path.
fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                push_json_string(k, out);
                out.push(':');
                canonical(&map[*k], out);
            }
            out.push('}');
        }
        Value::Array(arr) => {
            out.push('[');
            for (i, e) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(e, out);
            }
            out.push(']');
        }
        Value::String(s) => push_json_string(s, out),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Null => out.push_str("null"),
        Value::Number(n) => out.push_str(&n.to_string()),
    }
}

/// Sign `obj` (which must have no `signatures` yet) with `master` and return the Matrix `signatures`
/// value `{ mxid: { "ed25519:<master_pub>": "<sig>" } }`.
fn master_signature(obj: &Value, mxid: &str, master: &SigningKey, master_pub: &str) -> Value {
    let mut canon = String::new();
    canonical(obj, &mut canon);
    let sig = b64(&master.sign(canon.as_bytes()).to_bytes());
    json!({ mxid: { format!("ed25519:{master_pub}"): sig } })
}

/// One `CrossSigningKey` object. When `master` is given, the object is signed by it (self/user signing
/// keys are signed by the master; the master itself carries no signature on upload).
fn cross_signing_key(
    mxid: &str,
    usage: &str,
    pub_b64: &str,
    master: Option<(&SigningKey, &str)>,
) -> Value {
    let mut key = json!({
        "user_id": mxid,
        "usage": [usage],
        "keys": { format!("ed25519:{pub_b64}"): pub_b64 },
    });
    if let Some((master_sk, master_pub)) = master {
        key["signatures"] = master_signature(&key, mxid, master_sk, master_pub);
    }
    key
}

/// A key-backup setup: the homeserver `auth_data` to create the version with, and the private key to
/// custody (base64). The `auth_data` is signed by the user's master cross-signing key so their own
/// devices trust the backup.
pub struct BackupSetup {
    /// `auth_data` for `POST /_matrix/client/v3/room_keys/version` (public key + master signature).
    pub auth_data: Value,
    /// The curve25519 backup PRIVATE key (base64, standard unpadded) for the bundle's `backup.key`.
    pub key_b64: String,
}

/// Build a key-backup key for a user whose master cross-signing seed is known, signing the published
/// `auth_data` with the master. Works both for a fresh identity and for adding backup to an existing
/// one (the master seed comes from the custodied bundle in that case).
///
/// # Errors
/// Returns a [`getrandom::Error`] only if the OS CSPRNG is unavailable.
pub fn build_backup(mxid: &str, master_seed: &[u8; 32]) -> Result<BackupSetup, getrandom::Error> {
    let master = SigningKey::from_bytes(master_seed);
    let master_pub = b64(master.verifying_key().as_bytes());

    let mut secret = [0u8; 32];
    getrandom::getrandom(&mut secret)?;
    let static_secret = StaticSecret::from(secret);
    let public = PublicKey::from(&static_secret);

    let mut auth_data = json!({ "public_key": b64(public.as_bytes()) });
    auth_data["signatures"] = master_signature(&auth_data, mxid, &master, &master_pub);

    Ok(BackupSetup {
        auth_data,
        key_b64: b64(&secret),
    })
}

/// The artefacts of a full bootstrap: what to publish to the homeserver (cross-signing keys + the
/// backup version `auth_data`), and the private material to custody once the homeserver has assigned a
/// backup version.
pub struct Bootstrap {
    /// Body for `POST /_matrix/client/v3/keys/device_signing/upload`.
    pub upload: Value,
    /// `auth_data` for `POST /_matrix/client/v3/room_keys/version`.
    pub backup_auth_data: Value,
    /// The `cross_signing` object of the custodied bundle (the three private seeds).
    cross_signing: Value,
    /// The custodiable backup private key (base64).
    backup_key_b64: String,
}

impl Bootstrap {
    /// The custodiable `SecretsBundle` once the homeserver assigned `backup_version`.
    #[must_use]
    pub fn bundle(&self, backup_version: &str) -> String {
        json!({
            "cross_signing": self.cross_signing,
            "backup": {
                "algorithm": BACKUP_ALGORITHM,
                "backup_version": backup_version,
                "key": self.backup_key_b64,
            },
        })
        .to_string()
    }

    /// Fallback bundle with cross-signing only (used if key-backup setup had to be skipped).
    #[must_use]
    pub fn bundle_without_backup(&self) -> String {
        json!({ "cross_signing": self.cross_signing }).to_string()
    }
}

/// Generate a fresh cross-signing identity and key-backup key for `mxid`. The master key signs the
/// self/user-signing keys and the backup `auth_data` so everything verifies for other clients; the
/// custodied bundle holds the private seeds the device restores from.
///
/// # Errors
/// Returns a [`getrandom::Error`] only if the OS CSPRNG is unavailable.
pub fn build(mxid: &str) -> Result<Bootstrap, getrandom::Error> {
    let master = gen_key()?;
    let self_signing = gen_key()?;
    let user_signing = gen_key()?;

    let m_pub = b64(master.verifying_key().as_bytes());
    let s_pub = b64(self_signing.verifying_key().as_bytes());
    let u_pub = b64(user_signing.verifying_key().as_bytes());

    let upload = json!({
        "master_key": cross_signing_key(mxid, "master", &m_pub, None),
        "self_signing_key": cross_signing_key(mxid, "self_signing", &s_pub, Some((&master, &m_pub))),
        "user_signing_key": cross_signing_key(mxid, "user_signing", &u_pub, Some((&master, &m_pub))),
    });

    let cross_signing = json!({
        "master_key": b64(master.to_bytes().as_slice()),
        "self_signing_key": b64(self_signing.to_bytes().as_slice()),
        "user_signing_key": b64(user_signing.to_bytes().as_slice()),
    });

    let backup = build_backup(mxid, &master.to_bytes())?;

    Ok(Bootstrap {
        upload,
        backup_auth_data: backup.auth_data,
        cross_signing,
        backup_key_b64: backup.key_b64,
    })
}

/// The master cross-signing seed stored in an existing custodied bundle, to re-sign a backup for a user
/// who already has an identity (the backfill path). Returns `None` if the bundle is malformed.
#[must_use]
pub fn master_seed_from_bundle(bundle_json: &str) -> Option<[u8; 32]> {
    let v: Value = serde_json::from_str(bundle_json).ok()?;
    b64_32(v.get("cross_signing")?.get("master_key")?.as_str()?)
}

/// Whether a custodied bundle already carries a key-backup (so the backfill can skip it).
#[must_use]
pub fn bundle_has_backup(bundle_json: &str) -> bool {
    serde_json::from_str::<Value>(bundle_json)
        .ok()
        .and_then(|v| v.get("backup").map(Value::is_object))
        .unwrap_or(false)
}

/// Inject a `backup` field into an existing bundle JSON, keeping its cross-signing keys unchanged.
///
/// # Errors
/// Returns a [`serde_json::Error`] if `bundle_json` is not a JSON object.
pub fn add_backup_field(
    bundle_json: &str,
    backup_version: &str,
    key_b64: &str,
) -> Result<String, serde_json::Error> {
    let mut v: Value = serde_json::from_str(bundle_json)?;
    if let Some(obj) = v.as_object_mut() {
        obj.insert(
            "backup".to_owned(),
            json!({
                "algorithm": BACKUP_ALGORITHM,
                "backup_version": backup_version,
                "key": key_b64,
            }),
        );
    }
    Ok(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    fn decode(seed_b64: &str) -> [u8; 32] {
        STANDARD_NO_PAD
            .decode(seed_b64)
            .unwrap()
            .try_into()
            .unwrap()
    }

    fn verify_master_sig(signed: &Value, mxid: &str, master_pub: &VerifyingKey) {
        let mut obj = signed.clone();
        let sig_b64 = obj["signatures"][mxid][format!("ed25519:{}", b64(master_pub.as_bytes()))]
            .as_str()
            .unwrap()
            .to_owned();
        obj.as_object_mut().unwrap().remove("signatures");
        let mut canon = String::new();
        canonical(&obj, &mut canon);
        let sig = Signature::from_slice(&STANDARD_NO_PAD.decode(sig_b64).unwrap()).unwrap();
        master_pub
            .verify(canon.as_bytes(), &sig)
            .expect("master signature verifies");
    }

    #[test]
    fn bundle_seeds_match_published_public_keys_and_signatures_verify() {
        let mxid = "@abc:example.org";
        let bs = build(mxid).unwrap();
        let cs = &bs.cross_signing;

        // Each private seed in the bundle derives to the public key published in the upload.
        for (field, usage) in [
            ("master_key", "master"),
            ("self_signing_key", "self_signing"),
            ("user_signing_key", "user_signing"),
        ] {
            let seed = cs[field].as_str().unwrap();
            assert_eq!(seed.len(), 43, "{field} is a 32-byte unpadded-b64 seed");
            let derived = b64(SigningKey::from_bytes(&decode(seed))
                .verifying_key()
                .as_bytes());
            let published: Vec<String> = bs.upload[field]["keys"]
                .as_object()
                .unwrap()
                .values()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect();
            assert_eq!(
                published,
                vec![derived],
                "{usage} seed derives to published key"
            );
        }

        // The self/user signing keys carry a master signature that verifies over canonical JSON.
        let master_pub =
            SigningKey::from_bytes(&decode(cs["master_key"].as_str().unwrap())).verifying_key();
        for field in ["self_signing_key", "user_signing_key"] {
            verify_master_sig(&bs.upload[field], mxid, &master_pub);
        }
    }

    #[test]
    fn backup_key_matches_published_public_key_and_bundle_round_trips() {
        let mxid = "@abc:example.org";
        let bs = build(mxid).unwrap();

        // The custodied backup private key derives to the published backup public key.
        let bundle: Value = serde_json::from_str(&bs.bundle("7")).unwrap();
        let backup = &bundle["backup"];
        assert_eq!(backup["algorithm"], BACKUP_ALGORITHM);
        assert_eq!(backup["backup_version"], "7");
        let priv_b64 = backup["key"].as_str().unwrap();
        assert_eq!(
            priv_b64.len(),
            43,
            "backup key is a 32-byte unpadded-b64 seed"
        );
        let derived = b64(PublicKey::from(&StaticSecret::from(decode(priv_b64))).as_bytes());
        assert_eq!(
            bs.backup_auth_data["public_key"].as_str().unwrap(),
            derived,
            "backup private key derives to the published public key"
        );

        // auth_data is master-signed.
        let master_pub = SigningKey::from_bytes(&master_seed_from_bundle(&bs.bundle("7")).unwrap())
            .verifying_key();
        verify_master_sig(&bs.backup_auth_data, mxid, &master_pub);

        // Existing-identity path: add a backup to a cross-signing-only bundle.
        let csonly = bs.bundle_without_backup();
        assert!(!bundle_has_backup(&csonly));
        let added = add_backup_field(&csonly, "9", priv_b64).unwrap();
        assert!(bundle_has_backup(&added));
        let seed = master_seed_from_bundle(&csonly).unwrap();
        assert!(build_backup(mxid, &seed).is_ok());
    }
}
