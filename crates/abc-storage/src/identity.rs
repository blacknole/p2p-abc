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
    let identity =
        age::scrypt::Identity::new(age::secrecy::SecretString::from(passphrase.to_string()));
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
    // OS randomness via /dev/urandom (Linux/macOS). Other platforms get a
    // clear error rather than a weak hand-rolled fallback; wiring the OS
    // RNG per platform is part of ADR-014's implementation.
    #[cfg(unix)]
    {
        use std::io::Read as _;
        let mut seed = [0u8; 32];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut seed))
            .map_err(|e| PortError::storage(format!("read /dev/urandom: {e}")))?;
        Ok(seed)
    }
    #[cfg(not(unix))]
    {
        Err(PortError::storage(
            "no OS RNG wired for this platform yet (ADR-014)".to_string(),
        ))
    }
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

    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    /// Raw 32-byte seed for deriving protocol keypairs in-process
    /// (e.g. libp2p identity). Never log or persist the returned value.
    pub fn seed_bytes(&self) -> [u8; 32] {
        self.signing_key.to_bytes()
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
}
