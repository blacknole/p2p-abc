//! Local Ed25519 identity (Milestone 3, ADR-014 provisional custody).
//!
//! The seed is stored only as an age-encrypted file under a passphrase.
//! Plaintext private keys never touch disk or logs. Platform keychain
//! integration remains ADR-014 future work; this file format is the
//! agreed interim boundary for manifest signing.

use abc_application::{PortError, PortResult, Signer};
use ed25519_dalek::{SigningKey, VerifyingKey};
use std::io::Read;
use std::path::Path;

pub struct LocalIdentity {
    signing_key: SigningKey,
}

fn age_encrypt(passphrase: &str, plaintext: &[u8]) -> PortResult<Vec<u8>> {
    use std::io::Write;
    let encryptor = age::Encryptor::with_user_passphrase(age::secrecy::SecretString::from(
        passphrase.to_string(),
    ));
    let mut writer = encryptor
        .wrap_output(Vec::new())
        .map_err(|e| PortError::storage(format!("age encryptor: {e}")))?;
    writer
        .write_all(plaintext)
        .map_err(|e| PortError::storage(format!("age encrypt write: {e}")))?;
    writer
        .finish()
        .map_err(|e| PortError::storage(format!("age encrypt finish: {e}")))
}

fn age_decrypt(passphrase: &str, ciphertext: &[u8]) -> PortResult<Vec<u8>> {
    let decryptor = age::Decryptor::new(std::io::Cursor::new(ciphertext.to_vec()))
        .map_err(|e| PortError::storage(format!("age decryptor: {e}")))?;
    let mut identity =
        age::scrypt::Identity::new(age::secrecy::SecretString::from(passphrase.to_string()));
    // Our own identity/backup files may have been encrypted when the
    // calibration benchmark measured a faster machine (age's default cap
    // is target+4). Accept up to logN=22 (~few GB / tens of seconds worst
    // case) — inputs here are the user's own files, explicitly provided.
    identity.set_max_work_factor(22);
    let identities: [&dyn age::Identity; 1] = [&identity];
    let mut reader = decryptor
        .decrypt(identities.into_iter())
        .map_err(|e| PortError::storage(format!("age decrypt: {e}")))?;
    let mut plaintext = Vec::new();
    reader
        .read_to_end(&mut plaintext)
        .map_err(|e| PortError::storage(format!("age decrypt read: {e}")))?;
    Ok(plaintext)
}

fn random_seed() -> PortResult<[u8; 32]> {
    // OS randomness via getrandom (Linux, macOS and Windows alike).
    // This must work on every desktop target; a Unix-only /dev/urandom
    // shortcut broke Windows CI (18/12/2026).
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed)
        .map_err(|e| PortError::storage(format!("OS RNG fill failed: {e}")))?;
    Ok(seed)
}

const KEYRING_SERVICE: &str = "p2p-abc";
const KEYRING_USER: &str = "identity-seed-v1";

fn keychain_enabled() -> bool {
    std::env::var("P2P_ABC_KEYCHAIN").map_or(true, |value| value != "off")
}

fn keyring_user_for(path: &Path) -> String {
    // One keychain entry per identity file (data dir): the shell
    // and the embedded node resolve the same path, so they derive
    // the same identity, while independent installs/tests on the
    // same machine/account stay distinct (a single global entry
    // made every node on the machine share one identity).
    format!(
        "identity-seed-v1:{}",
        crate::sha256_hex(path.to_string_lossy().as_bytes())
    )
}

fn seed_from_entry(user: &str) -> Option<[u8; 32]> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, user).ok()?;
    let hex = entry.get_password().ok()?;
    // Corrupt/truncated entries (odd length, non-hex, non-ASCII)
    // must degrade to "no keychain seed", never panic on slicing.
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes: Vec<u8> = hex
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    <[u8; 32]>::try_from(bytes.as_slice()).ok()
}

fn seed_from_keychain(path: &Path) -> Option<[u8; 32]> {
    if !keychain_enabled() {
        return None;
    }
    seed_from_entry(&keyring_user_for(path))
}

fn store_seed_keychain(path: &Path, seed: &[u8; 32]) -> bool {
    if !keychain_enabled() {
        return false;
    }
    let hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
    keyring::Entry::new(KEYRING_SERVICE, &keyring_user_for(path))
        .and_then(|entry| entry.set_password(&hex))
        .is_ok()
}

impl LocalIdentity {
    /// Loads the age-encrypted seed at `path`, or generates and stores a
    /// fresh identity there under `passphrase` (0600 on Unix).
    pub fn load_or_create(path: impl AsRef<Path>, passphrase: &str) -> PortResult<Self> {
        let path = path.as_ref();
        if path.exists() {
            let ciphertext = std::fs::read(path)
                .map_err(|e| PortError::storage(format!("read identity file: {e}")))?;
            let seed = age_decrypt(passphrase, &ciphertext)?;
            let seed_bytes: [u8; 32] = seed
                .as_slice()
                .try_into()
                .map_err(|_| PortError::invalid("identity seed has wrong length".to_string()))?;
            return Ok(Self {
                signing_key: SigningKey::from_bytes(&seed_bytes),
            });
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| PortError::storage(format!("create identity dir: {e}")))?;
        }
        let seed = random_seed()?;
        let ciphertext = age_encrypt(passphrase, &seed)?;
        #[cfg(unix)]
        {
            use std::io::Write as _;
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
                .map_err(|e| PortError::storage(format!("create identity file: {e}")))?;
            file.write_all(&ciphertext)
                .map_err(|e| PortError::storage(format!("write identity file: {e}")))?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(path, &ciphertext)
                .map_err(|e| PortError::storage(format!("write identity file: {e}")))?;
        }
        Ok(Self {
            signing_key: SigningKey::from_bytes(&seed),
        })
    }

    /// ADR-014 custody: OS keychain first (GNOME Keyring / macOS
    /// Keychain / Windows Credential Manager via the `keyring` crate),
    /// age-encrypted file as fallback (always written/maintained).
    /// Set `P2P_ABC_KEYCHAIN=off` to force the file-only path.
    pub fn load_or_create_keychain(
        path: impl AsRef<std::path::Path>,
        passphrase: &str,
    ) -> PortResult<Self> {
        let path = path.as_ref();
        if let Some(seed) = seed_from_keychain(path) {
            return Ok(Self {
                signing_key: SigningKey::from_bytes(&seed),
            });
        }
        let identity = Self::load_or_create(path, passphrase)?;
        // Legacy global entry migration: adopt (and copy to the
        // per-path entry) only if it is actually this data dir's
        // seed. A mismatched legacy entry belongs to another
        // install/profile on this machine and is ignored — the age
        // file is this data dir's identity and wins.
        if keychain_enabled() {
            if let Some(legacy) = seed_from_entry(KEYRING_USER) {
                if legacy == identity.seed_bytes() {
                    let _ = store_seed_keychain(path, &legacy);
                    return Ok(identity);
                }
            }
        }
        let _ = store_seed_keychain(path, &identity.seed_bytes());
        Ok(identity)
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    /// Raw 32-byte seed for deriving protocol keypairs in-process
    /// (e.g. libp2p identity). Never log or persist the returned value.
    pub fn seed_bytes(&self) -> [u8; 32] {
        self.signing_key.to_bytes()
    }
}

/// One paired device known to this installation (public keys only —
/// this registry never holds secrets).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceRecord {
    pub pubkey_hex: String,
    pub name: String,
    pub added_at: i64,
    pub revoked_at: Option<i64>,
}

/// Persistent paired-device registry (`devices.json` in the data dir).
pub struct DeviceRegistry {
    path: std::path::PathBuf,
    devices: Vec<DeviceRecord>,
}

impl DeviceRegistry {
    pub fn load(path: impl AsRef<std::path::Path>) -> PortResult<Self> {
        let path = path.as_ref().to_path_buf();
        if !path.exists() {
            return Ok(Self {
                path,
                devices: Vec::new(),
            });
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| PortError::storage(format!("read devices file: {e}")))?;
        let devices: Vec<DeviceRecord> = serde_json::from_str(&text)
            .map_err(|e| PortError::storage(format!("parse devices file: {e}")))?;
        Ok(Self { path, devices })
    }

    pub fn save(&self) -> PortResult<()> {
        let text = serde_json::to_string_pretty(&self.devices)
            .map_err(|e| PortError::storage(format!("encode devices: {e}")))?;
        std::fs::write(&self.path, text)
            .map_err(|e| PortError::storage(format!("write devices file: {e}")))
    }

    pub fn list(&self) -> &[DeviceRecord] {
        &self.devices
    }

    pub fn pair(&mut self, pubkey_hex: &str, name: &str, now: i64) -> PortResult<()> {
        let key = pubkey_hex.trim().to_lowercase();
        if key.len() != 64 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(PortError::invalid(format!(
                "device public key must be 64 hex chars: {pubkey_hex}"
            )));
        }
        if let Some(existing) = self.devices.iter_mut().find(|d| d.pubkey_hex == key) {
            existing.name = name.to_string();
            existing.revoked_at = None;
        } else {
            self.devices.push(DeviceRecord {
                pubkey_hex: key,
                name: name.to_string(),
                added_at: now,
                revoked_at: None,
            });
        }
        self.save()
    }

    pub fn revoke(&mut self, pubkey_hex: &str, now: i64) -> PortResult<()> {
        let key = pubkey_hex.trim().to_lowercase();
        let device = self
            .devices
            .iter_mut()
            .find(|d| d.pubkey_hex == key)
            .ok_or_else(|| PortError::not_found(format!("device {pubkey_hex}")))?;
        device.revoked_at = Some(now);
        self.save()
    }

    /// Public keys currently trusted for sync imports (not revoked).
    pub fn trusted_pubkeys(&self) -> Vec<String> {
        self.devices
            .iter()
            .filter(|device| device.revoked_at.is_none())
            .map(|device| device.pubkey_hex.clone())
            .collect()
    }
}

impl Signer for LocalIdentity {
    fn sign(&self, bytes: &[u8]) -> PortResult<Vec<u8>> {
        use ed25519_dalek::Signer as _;
        Ok(self.signing_key.sign(bytes).to_bytes().to_vec())
    }

    fn public_key_hex(&self) -> String {
        self.verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_load_sign_and_wrong_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.age");
        let identity = LocalIdentity::load_or_create(&path, "pw-123456").unwrap();
        let signature = identity.sign(b"manifest-bytes").unwrap();
        assert_eq!(signature.len(), 64);
        assert_eq!(identity.public_key_hex().len(), 64);

        let loaded = LocalIdentity::load_or_create(&path, "pw-123456").unwrap();
        assert_eq!(loaded.public_key_hex(), identity.public_key_hex());
        assert_eq!(loaded.sign(b"manifest-bytes").unwrap(), signature);

        assert!(LocalIdentity::load_or_create(&path, "wrong").is_err());

        // Plaintext seed never appears in the encrypted file.
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw
            .windows(32)
            .any(|w| w == identity.signing_key.as_bytes()));
    }

    #[test]
    fn keychain_fallback_when_disabled() {
        std::env::set_var("P2P_ABC_KEYCHAIN", "off");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.age");
        let first = LocalIdentity::load_or_create_keychain(&path, "pw").unwrap();
        let second = LocalIdentity::load_or_create_keychain(&path, "pw").unwrap();
        assert_eq!(first.public_key_hex(), second.public_key_hex());
        assert!(path.exists());
        std::env::remove_var("P2P_ABC_KEYCHAIN");
    }

    #[test]
    fn device_registry_pair_revoke_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let key_a = "aa".repeat(32);
        let key_b = "bb".repeat(32);
        let mut registry = DeviceRegistry::load(&path).unwrap();
        assert!(registry.trusted_pubkeys().is_empty());
        registry.pair(&key_a, "portatil", 100).unwrap();
        registry.pair(&key_b, "nas", 110).unwrap();
        assert_eq!(registry.trusted_pubkeys().len(), 2);

        registry.revoke(&key_a, 200).unwrap();
        assert_eq!(registry.trusted_pubkeys(), vec![key_b.clone()]);

        let reloaded = DeviceRegistry::load(&path).unwrap();
        assert_eq!(reloaded.list().len(), 2);
        assert_eq!(reloaded.trusted_pubkeys(), vec![key_b]);

        // Re-pairing a revoked device restores trust; bad keys rejected.
        let mut registry = reloaded;
        registry.pair(&key_a, "portatil", 300).unwrap();
        assert_eq!(registry.trusted_pubkeys().len(), 2);
        assert!(registry.pair("short", "x", 1).is_err());
        assert!(registry.revoke(&"cc".repeat(32), 1).is_err());
    }
}
