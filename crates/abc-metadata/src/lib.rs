//! Bibliographic metadata and manifests (Milestone 3, handbook §8/§12.1, ADR-007).
//!
//! A *manifest* binds one digital asset to its content blocks under a
//! signature. Content is chunked into fixed-size blocks (1 MiB) whose
//! SHA-256 hex digests are recorded; the manifest itself is encoded as
//! CBOR (ciborium) and signed with Ed25519 through the
//! `abc_application::Signer` port — key custody lives in the storage
//! identity (ADR-014 pending) and peer exchange in the Milestone 4
//! protocol. Verification here is purely cryptographic: it proves the
//! envelope was produced by the claimed signer over exactly these
//! bytes; it says nothing about bibliographic authenticity.

#![forbid(unsafe_code)]

use abc_application::{PortError, PortResult, Signer};
use abc_domain::{AssetFormat, AssetId, Cid, ContentBlock, ManifestationId, WorkId};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Fixed content-block size (handbook §12.1 allows fixed or content-defined;
/// fixed 1 MiB is the Milestone 3 choice).
pub const BLOCK_SIZE: u64 = 1024 * 1024;

/// Current manifest format version. v2 = canonical CBOR payload
/// (v1 used struct-field order; pre-release, no compat shim).
pub const MANIFEST_VERSION: u32 = 2;

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Splits `data` into fixed-size content blocks with SHA-256 digests.
pub fn chunk_blocks(data: &[u8], cid: &Cid) -> Vec<ContentBlock> {
    let size = BLOCK_SIZE as usize;
    data.chunks(size)
        .enumerate()
        .map(|(index, slice)| ContentBlock {
            asset_cid: cid.clone(),
            index: index as u32,
            block_hash: sha256_hex(slice),
            offset: (index * size) as u64,
            length: slice.len() as u64,
        })
        .collect()
}

/// Verifies stored bytes against recorded blocks (bounds + digests).
pub fn verify_blocks(data: &[u8], blocks: &[ContentBlock]) -> bool {
    blocks.iter().all(|block| {
        let start = block.offset as usize;
        let end = start.saturating_add(block.length as usize);
        match data.get(start..end) {
            Some(slice) => {
                slice.len() as u64 == block.length && sha256_hex(slice) == block.block_hash
            }
            None => false,
        }
    })
}

/// One block entry inside a manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestBlock {
    pub index: u32,
    pub offset: u64,
    pub length: u64,
    pub hash: String,
}

impl From<&ContentBlock> for ManifestBlock {
    fn from(block: &ContentBlock) -> Self {
        Self {
            index: block.index,
            offset: block.offset,
            length: block.length,
            hash: block.block_hash.clone(),
        }
    }
}

/// Signed description of one asset and its blocks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub work_id: WorkId,
    pub manifestation_id: ManifestationId,
    pub asset_id: AssetId,
    pub cid: Cid,
    pub format: AssetFormat,
    pub size_bytes: u64,
    pub blocks: Vec<ManifestBlock>,
    pub created_at: i64,
}

/// Manifest plus signer public key and signature (both lowercase hex).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEnvelope {
    pub manifest: Manifest,
    pub signer_public_key: String,
    pub signature: String,
}

/// Inputs for [`build_manifest`].
pub struct BuildManifestRequest {
    pub work_id: WorkId,
    pub manifestation_id: ManifestationId,
    pub asset_id: AssetId,
    pub cid: Cid,
    pub format: AssetFormat,
    pub size_bytes: u64,
    pub blocks: Vec<ContentBlock>,
    pub created_at: i64,
}

pub fn build_manifest(request: BuildManifestRequest) -> Manifest {
    Manifest {
        version: MANIFEST_VERSION,
        work_id: request.work_id,
        manifestation_id: request.manifestation_id,
        asset_id: request.asset_id,
        cid: request.cid,
        format: request.format,
        size_bytes: request.size_bytes,
        blocks: request.blocks.iter().map(ManifestBlock::from).collect(),
        created_at: request.created_at,
    }
}

/// Deterministic CBOR encoding used as the signing payload:
/// RFC 8949 §4.2 core deterministic encoding — definite lengths,
/// minimal integer encoding (ciborium), and map keys ordered first by
/// encoded length, then bytewise lexicographic.
pub fn encode_manifest(manifest: &Manifest) -> PortResult<Vec<u8>> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(manifest, &mut bytes)
        .map_err(|e| PortError::storage(format!("manifest CBOR encode: {e}")))?;
    canonicalize_cbor(&bytes)
}

/// Re-encodes a CBOR value with canonically ordered map keys.
pub fn canonicalize_cbor(bytes: &[u8]) -> PortResult<Vec<u8>> {
    let value: ciborium::value::Value = ciborium::de::from_reader(bytes)
        .map_err(|e| PortError::storage(format!("manifest CBOR decode: {e}")))?;
    let canonical = canonical_value(&value);
    let mut out = Vec::new();
    ciborium::ser::into_writer(&canonical, &mut out)
        .map_err(|e| PortError::storage(format!("manifest CBOR re-encode: {e}")))?;
    Ok(out)
}

fn canonical_value(value: &ciborium::value::Value) -> ciborium::value::Value {
    use ciborium::value::Value;
    match value {
        Value::Map(map) => {
            let mut entries: Vec<(Value, Value)> = map
                .iter()
                .map(|(key, item)| (key.clone(), canonical_value(item)))
                .collect();
            entries.sort_by(|left, right| {
                let left_key = encode_value(&left.0);
                let right_key = encode_value(&right.0);
                (left_key.len(), &left_key).cmp(&(right_key.len(), &right_key))
            });
            Value::Map(entries.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_value).collect()),
        Value::Tag(tag, inner) => Value::Tag(*tag, Box::new(canonical_value(inner))),
        other => other.clone(),
    }
}

fn encode_value(value: &ciborium::value::Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = ciborium::ser::into_writer(value, &mut bytes);
    bytes
}

pub fn decode_manifest(bytes: &[u8]) -> PortResult<Manifest> {
    ciborium::de::from_reader(bytes)
        .map_err(|e| PortError::invalid(format!("manifest CBOR decode: {e}")))
}

/// Signs the CBOR encoding of `manifest` through the signer port.
pub fn sign_manifest(manifest: &Manifest, signer: &dyn Signer) -> PortResult<ManifestEnvelope> {
    let payload = encode_manifest(manifest)?;
    let signature = signer.sign(&payload)?;
    Ok(ManifestEnvelope {
        manifest: manifest.clone(),
        signer_public_key: signer.public_key_hex(),
        signature: hex_encode(&signature),
    })
}

/// Cryptographically verifies an envelope: signature over the CBOR
/// encoding of the manifest under the claimed signer public key.
pub fn verify_envelope(envelope: &ManifestEnvelope) -> bool {
    if envelope.manifest.version != MANIFEST_VERSION {
        return false;
    }
    let Ok(payload) = encode_manifest(&envelope.manifest) else {
        return false;
    };
    verify_hex_signature(&payload, &envelope.signer_public_key, &envelope.signature)
}

/// Signed community collection (Milestone 7): a named, versioned list of
/// content IDs. Signing proves origin; importing still validates every
/// item locally and never grants access to the signer's library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionManifest {
    pub version: u32,
    pub name: String,
    pub items: Vec<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionEnvelope {
    pub manifest: CollectionManifest,
    pub signer_public_key: String,
    pub signature: String,
}

pub fn encode_collection(manifest: &CollectionManifest) -> PortResult<Vec<u8>> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(manifest, &mut bytes)
        .map_err(|e| PortError::storage(format!("collection CBOR encode: {e}")))?;
    Ok(bytes)
}

pub fn sign_collection(
    manifest: &CollectionManifest,
    signer: &dyn Signer,
) -> PortResult<CollectionEnvelope> {
    let payload = encode_collection(manifest)?;
    let signature = signer.sign(&payload)?;
    Ok(CollectionEnvelope {
        manifest: manifest.clone(),
        signer_public_key: signer.public_key_hex(),
        signature: hex_encode(&signature),
    })
}

pub fn verify_collection_envelope(envelope: &CollectionEnvelope) -> bool {
    let Ok(payload) = encode_collection(&envelope.manifest) else {
        return false;
    };
    verify_hex_signature(&payload, &envelope.signer_public_key, &envelope.signature)
}

/// Verifies an Ed25519 signature (hex) over `payload` under a hex public key.
pub fn verify_hex_signature(payload: &[u8], public_key_hex: &str, signature_hex: &str) -> bool {
    let Ok(public_key) = hex_decode(public_key_hex) else {
        return false;
    };
    let Ok(public_key_bytes) = <[u8; 32]>::try_from(public_key.as_slice()) else {
        return false;
    };
    let Ok(verifying_key) = VerifyingKey::from_bytes(&public_key_bytes) else {
        return false;
    };
    let Ok(signature_bytes) = hex_decode(signature_hex) else {
        return false;
    };
    let Ok(signature_bytes) = <[u8; 64]>::try_from(signature_bytes.as_slice()) else {
        return false;
    };
    let signature = Signature::from_bytes(&signature_bytes);
    verifying_key.verify(payload, &signature).is_ok()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(text: &str) -> Result<Vec<u8>, ()> {
    if !text.len().is_multiple_of(2) {
        return Err(());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let hi = char::from(bytes[index]).to_digit(16).ok_or(())? as u8;
        let lo = char::from(bytes[index + 1]).to_digit(16).ok_or(())? as u8;
        out.push((hi << 4) | lo);
        index += 2;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abc_domain::{AssetFormat, WorkId};
    use ed25519_dalek::{Signer as DalekSigner, SigningKey};

    struct TestSigner(SigningKey);

    impl abc_application::Signer for TestSigner {
        fn sign(&self, bytes: &[u8]) -> PortResult<Vec<u8>> {
            Ok(self.0.sign(bytes).to_bytes().to_vec())
        }

        fn public_key_hex(&self) -> String {
            hex_encode(&self.0.verifying_key().to_bytes())
        }
    }

    fn sample_manifest() -> (Manifest, TestSigner, Vec<u8>) {
        let cid = Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap();
        let data = b"hello manifest world".to_vec();
        let blocks = chunk_blocks(&data, &cid);
        let manifest = build_manifest(BuildManifestRequest {
            work_id: WorkId::new_v7(),
            manifestation_id: ManifestationId::new_v7(),
            asset_id: AssetId::new_v7(),
            cid,
            format: AssetFormat::Pdf,
            size_bytes: data.len() as u64,
            blocks,
            created_at: 1_700_000_000,
        });
        let signer = TestSigner(SigningKey::from_bytes(&[7u8; 32]));
        (manifest, signer, data)
    }

    #[test]
    fn chunking_and_block_verification() {
        let cid = Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap();
        assert!(chunk_blocks(&[], &cid).is_empty());
        let data = vec![b'x'; (BLOCK_SIZE as usize) + 5];
        let blocks = chunk_blocks(&data, &cid);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[1].offset, BLOCK_SIZE);
        assert_eq!(blocks[1].length, 5);
        assert!(verify_blocks(&data, &blocks));
        let mut tampered = data.clone();
        tampered[0] = b'y';
        assert!(!verify_blocks(&tampered, &blocks));
    }

    #[test]
    fn manifest_encoding_uses_canonical_map_order() {
        let (manifest, _signer, _data) = sample_manifest();
        let encoded = encode_manifest(&manifest).unwrap();
        let value: ciborium::value::Value = ciborium::de::from_reader(encoded.as_slice()).unwrap();
        let ciborium::value::Value::Map(map) = value else {
            panic!("manifest must encode as a map");
        };
        let keys: Vec<String> = map
            .iter()
            .filter_map(|(key, _)| key.as_text().map(str::to_string))
            .collect();
        // RFC 8949 §4.2: by encoded key length, then bytewise.
        assert_eq!(
            keys,
            vec![
                "cid",
                "blocks",
                "format",
                "version",
                "work_id",
                "asset_id",
                "created_at",
                "size_bytes",
                "manifestation_id"
            ]
        );
        // Canonical encoding is idempotent.
        assert_eq!(canonicalize_cbor(&encoded).unwrap(), encoded);
    }

    #[test]
    fn sign_verify_and_tamper_detection() {
        let (manifest, signer, _data) = sample_manifest();
        let envelope = sign_manifest(&manifest, &signer).unwrap();
        assert!(verify_envelope(&envelope));

        // CBOR round-trip of the manifest itself.
        let encoded = encode_manifest(&manifest).unwrap();
        assert_eq!(decode_manifest(&encoded).unwrap(), manifest);

        // Tampering with claimed content breaks the signature.
        let mut tampered = envelope.clone();
        tampered.manifest.size_bytes += 1;
        assert!(!verify_envelope(&tampered));

        // A different signer key does not verify either.
        let other = TestSigner(SigningKey::from_bytes(&[9u8; 32]));
        let foreign = sign_manifest(&manifest, &other).unwrap();
        let mut swapped = envelope;
        swapped.signer_public_key = foreign.signer_public_key;
        swapped.signature = foreign.signature;
        // foreign signature IS valid for its own key; swapping signer+sig together verifies.
        // Keep the original public key with the foreign signature: must fail.
        let mut mixed = swapped.clone();
        mixed.signer_public_key = signer.public_key_hex();
        assert!(!verify_envelope(&mixed));
    }
}
