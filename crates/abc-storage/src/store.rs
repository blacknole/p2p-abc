//! Content-addressed object store (handbook §10, ADR-0005).
//!
//! Objects are addressed by CIDv1 (raw codec, sha2-256, base32 text) and
//! stored sharded by CID prefix under the store root. Writes are atomic:
//! bytes go to a temp file, are hashed back and verified, then renamed
//! into place. Paths stored in SQLite are always relative to the root.

use abc_application::{ObjectStore, PortError, PortResult, StoredObject};
use abc_domain::Cid;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Mutex;

/// Lowercase hex SHA-256 of `bytes` (the `original_hash` shape).
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Multicodec/multihash codes: raw = 0x55, sha2-256 = 0x12 (ADR-0005).
const CODEC_RAW: u64 = 0x55;
const CODE_SHA2_256: u64 = 0x12;

/// Computes the CIDv1 (raw, sha2-256) of `bytes` with the `cid` crate.
pub fn cid_for_bytes(bytes: &[u8]) -> PortResult<Cid> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let multihash = multihash::Multihash::<64>::wrap(CODE_SHA2_256, &digest)
        .map_err(|e| PortError::storage(format!("multihash failed: {e}")))?;
    let cid = cid::Cid::new_v1(CODEC_RAW, multihash);
    Cid::new(cid.to_string()).map_err(PortError::from)
}

fn cid_digest(cid: &Cid) -> PortResult<Vec<u8>> {
    let parsed = cid::Cid::from_str(cid.as_str())
        .map_err(|e| PortError::invalid(format!("unparsable CID {cid}: {e}")))?;
    Ok(parsed.hash().digest().to_vec())
}

/// File-backed object store rooted at a directory.
pub struct FileObjectStore {
    root: PathBuf,
}

impl FileObjectStore {
    pub fn new(root: impl Into<PathBuf>) -> PortResult<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("objects"))
            .map_err(|e| PortError::storage(format!("cannot create object store: {e}")))?;
        fs::create_dir_all(root.join("tmp"))
            .map_err(|e| PortError::storage(format!("cannot create store tmp dir: {e}")))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Deterministic sharded relative path for a CID.
    pub fn relative_path(cid: &Cid) -> String {
        format!("objects/{}/{cid}", &cid.as_str()[..2])
    }

    fn absolute_path(&self, cid: &Cid) -> PathBuf {
        self.root.join(Self::relative_path(cid))
    }
}

impl ObjectStore for FileObjectStore {
    fn put_verified(&self, bytes: &[u8]) -> PortResult<StoredObject> {
        let cid = cid_for_bytes(bytes)?;
        let stored = StoredObject {
            cid: cid.clone(),
            file_path: Self::relative_path(&cid),
            size_bytes: bytes.len() as u64,
        };
        let target = self.absolute_path(&cid);
        if target.exists() {
            // Idempotent: only trust the existing copy if it still verifies.
            if self.verify(&cid)? {
                return Ok(stored);
            }
            return Err(PortError::storage(format!(
                "existing object for {cid} failed verification; refusing to overwrite"
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| PortError::storage(format!("cannot create shard dir: {e}")))?;
        }
        let unique = format!(
            "{cid}.tmp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let tmp_path = self.root.join("tmp").join(unique);
        fs::write(&tmp_path, bytes)
            .map_err(|e| PortError::storage(format!("cannot write temp object: {e}")))?;
        // Verify the temp file hashes back to the CID before publishing it.
        let written = fs::read(&tmp_path)
            .map_err(|e| PortError::storage(format!("cannot re-read temp object: {e}")))?;
        if cid_for_bytes(&written)? != cid {
            let _ = fs::remove_file(&tmp_path);
            return Err(PortError::storage(
                "temp object hash mismatch; refusing to store",
            ));
        }
        fs::rename(&tmp_path, &target)
            .map_err(|e| PortError::storage(format!("cannot publish object atomically: {e}")))?;
        Ok(stored)
    }

    fn read(&self, cid: &Cid) -> PortResult<Vec<u8>> {
        let path = self.absolute_path(cid);
        fs::read(&path).map_err(|e| {
            PortError::not_found(format!(
                "object {cid} unreadable at {}: {e}",
                path.display()
            ))
        })
    }

    fn verify(&self, cid: &Cid) -> PortResult<bool> {
        let bytes = match self.read(cid) {
            Ok(b) => b,
            Err(_) => return Ok(false),
        };
        Ok(cid_for_bytes(&bytes)? == *cid && cid_digest(cid).is_ok())
    }

    fn contains(&self, cid: &Cid) -> PortResult<bool> {
        Ok(self.absolute_path(cid).exists())
    }
}

/// In-memory object store for tests and development.
#[derive(Default)]
pub struct InMemoryObjectStore {
    objects: Mutex<HashMap<Cid, Vec<u8>>>,
}

impl ObjectStore for InMemoryObjectStore {
    fn put_verified(&self, bytes: &[u8]) -> PortResult<StoredObject> {
        let cid = cid_for_bytes(bytes)?;
        self.objects
            .lock()
            .map_err(|_| PortError::storage("object store lock poisoned"))?
            .insert(cid.clone(), bytes.to_vec());
        Ok(StoredObject {
            file_path: FileObjectStore::relative_path(&cid),
            cid,
            size_bytes: bytes.len() as u64,
        })
    }

    fn read(&self, cid: &Cid) -> PortResult<Vec<u8>> {
        self.objects
            .lock()
            .map_err(|_| PortError::storage("object store lock poisoned"))?
            .get(cid)
            .cloned()
            .ok_or_else(|| PortError::not_found(format!("object {cid} not in store")))
    }

    fn verify(&self, cid: &Cid) -> PortResult<bool> {
        match self.read(cid) {
            Ok(bytes) => Ok(cid_for_bytes(&bytes)? == *cid),
            Err(_) => Ok(false),
        }
    }

    fn contains(&self, cid: &Cid) -> PortResult<bool> {
        Ok(self
            .objects
            .lock()
            .map_err(|_| PortError::storage("object store lock poisoned"))?
            .contains_key(cid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cid_is_deterministic_and_verifiable() {
        let bytes = b"hello p2p abc";
        let cid = cid_for_bytes(bytes).unwrap();
        assert!(cid.as_str().starts_with('b'));
        assert_eq!(cid, cid_for_bytes(bytes).unwrap());
        assert_ne!(cid, cid_for_bytes(b"hello p2p abd").unwrap());
        // SHA-256 of empty input is a well-known constant.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(cid_digest(&cid).unwrap().len(), 32);
    }

    #[test]
    fn file_store_roundtrip_and_idempotence() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileObjectStore::new(dir.path()).unwrap();
        let a = store.put_verified(b"object-bytes").unwrap();
        let b = store.put_verified(b"object-bytes").unwrap();
        assert_eq!(a, b);
        assert_eq!(store.read(&a.cid).unwrap(), b"object-bytes");
        assert!(store.verify(&a.cid).unwrap());
        assert!(store.contains(&a.cid).unwrap());
        // Corruption on disk is detected.
        fs::write(store.absolute_path(&a.cid), b"tampered").unwrap();
        assert!(!store.verify(&a.cid).unwrap());
    }
}
