//! Wire message types of P2P Academic & Book Commons (Milestone 4).
//!
//! Handbook §14–§15: every message carries a protocol version, is encoded
//! as CBOR, and is validated (version, size limits, field shapes) before
//! use. This crate is deliberately independent of libp2p — the network
//! crate maps these types onto `/abc/catalog/1.0.0` and
//! `/abc/transfer/1.0.0` request-response protocols.
//!
//! Trust rules (AGENTS.md §11): peer metadata is never trusted — catalog
//! envelopes must pass `abc_metadata::verify_envelope` at the receiver,
//! and transferred bytes must hash back to the requested CID (and block
//! digests) before entering storage.

#![forbid(unsafe_code)]

use abc_domain::Cid;
use abc_metadata::ManifestEnvelope;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const PROTOCOL_VERSION: u32 = 1;
pub const CATALOG_PROTOCOL: &str = "/abc/catalog/1.0.0";
pub const TRANSFER_PROTOCOL: &str = "/abc/transfer/1.0.0";
pub const SYNC_PROTOCOL: &str = "/abc/sync/1.0.0";
pub const TRACKER_PROTOCOL: &str = "/abc/tracker/1.0.0";
/// Cap for encrypted sync bundle payloads (metadata only, no asset bytes).
pub const MAX_SYNC_BYTES: usize = 10 * 1024 * 1024;
/// Hard cap for any single frame (asset bytes + overhead).
pub const MAX_FRAME_BYTES: usize = 110 * 1024 * 1024;
/// Cap for asset payloads inside transfer responses.
pub const MAX_ASSET_BYTES: usize = 100 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    UnsupportedVersion(u32),
    TooLarge { actual: usize, limit: usize },
    InvalidCid(String),
    Decode(String),
    Encode(String),
    InvalidMessage(String),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported protocol version {v}"),
            Self::TooLarge { actual, limit } => {
                write!(f, "frame of {actual} bytes exceeds limit {limit}")
            }
            Self::InvalidCid(s) => write!(f, "invalid CID in message: {s}"),
            Self::Decode(s) => write!(f, "CBOR decode failed: {s}"),
            Self::Encode(s) => write!(f, "CBOR encode failed: {s}"),
            Self::InvalidMessage(s) => write!(f, "invalid message: {s}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

pub type ProtocolResult<T> = Result<T, ProtocolError>;

fn check_version(version: u32) -> ProtocolResult<()> {
    if version == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(ProtocolError::UnsupportedVersion(version))
    }
}

fn check_cid(cid: &str) -> ProtocolResult<()> {
    Cid::new(cid.to_string()).map_err(|_| ProtocolError::InvalidCid(cid.to_string()))?;
    Ok(())
}

fn encode<T: Serialize>(value: &T) -> ProtocolResult<Vec<u8>> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(value, &mut bytes)
        .map_err(|e| ProtocolError::Encode(e.to_string()))?;
    // RFC 8949 §4.2 core deterministic encoding (shared with manifests).
    let bytes = abc_metadata::canonicalize_cbor(&bytes)
        .map_err(|e| ProtocolError::Encode(e.to_string()))?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::TooLarge {
            actual: bytes.len(),
            limit: MAX_FRAME_BYTES,
        });
    }
    Ok(bytes)
}

fn decode<T>(bytes: &[u8]) -> ProtocolResult<T>
where
    T: serde::de::DeserializeOwned,
{
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::TooLarge {
            actual: bytes.len(),
            limit: MAX_FRAME_BYTES,
        });
    }
    ciborium::de::from_reader(bytes).map_err(|e| ProtocolError::Decode(e.to_string()))
}

/// Validation contract enforced by transports on every decoded
/// message: protocol version, per-message caps and field
/// constraints (CDDL schemas). Decoding without validating would
/// let peers bypass every cap the protocol defines.
pub trait ProtocolMessage {
    fn validate(&self) -> ProtocolResult<()>;
}

impl ProtocolMessage for CatalogRequest {
    fn validate(&self) -> ProtocolResult<()> {
        CatalogRequest::validate(self)
    }
}

impl ProtocolMessage for CatalogResponse {
    fn validate(&self) -> ProtocolResult<()> {
        CatalogResponse::validate(self)
    }
}

impl ProtocolMessage for TransferRequest {
    fn validate(&self) -> ProtocolResult<()> {
        TransferRequest::validate(self)
    }
}

impl ProtocolMessage for TransferResponse {
    fn validate(&self) -> ProtocolResult<()> {
        TransferResponse::validate(self)
    }
}

impl ProtocolMessage for SyncRequest {
    fn validate(&self) -> ProtocolResult<()> {
        SyncRequest::validate(self)
    }
}

impl ProtocolMessage for SyncResponse {
    fn validate(&self) -> ProtocolResult<()> {
        SyncResponse::validate(self)
    }
}

impl ProtocolMessage for TrackerRequest {
    fn validate(&self) -> ProtocolResult<()> {
        TrackerRequest::validate(self)
    }
}

impl ProtocolMessage for TrackerResponse {
    fn validate(&self) -> ProtocolResult<()> {
        TrackerResponse::validate(self)
    }
}

// --- Catalog ---

/// Maximum hits returned for one title search.
pub const MAX_TITLE_RESULTS: usize = 20;
/// Maximum title-query text (bytes).
pub const MAX_TITLE_QUERY_BYTES: usize = 512;
/// Maximum announced title length (bytes) in a title hit.
pub const MAX_TITLE_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogRequestKind {
    Announce {
        envelope: ManifestEnvelope,
    },
    Query {
        cid: String,
    },
    /// Discovery by (sub)title text, direct to connected peers only
    /// (never DHT: title queries would leak reading interests).
    /// Returns announcements only — no asset bytes move.
    QueryTitle {
        text: String,
    },
}

/// One title-search hit: the announcing node's local title for the
/// work (peer-claimed metadata, never bibliographic truth) plus its
/// signed manifest envelope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogTitleHit {
    pub title: String,
    pub envelope: ManifestEnvelope,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogRequest {
    pub version: u32,
    pub kind: CatalogRequestKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogResponseKind {
    Ack,
    Found { envelope: ManifestEnvelope },
    FoundList { results: Vec<CatalogTitleHit> },
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogResponse {
    pub version: u32,
    pub kind: CatalogResponseKind,
}

impl CatalogRequest {
    pub fn announce(envelope: ManifestEnvelope) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogRequestKind::Announce { envelope },
        }
    }

    pub fn query(cid: &Cid) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogRequestKind::Query {
                cid: cid.to_string(),
            },
        }
    }

    pub fn query_title(text: &str) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogRequestKind::QueryTitle {
                text: text.to_string(),
            },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        match &self.kind {
            CatalogRequestKind::Announce { envelope } => {
                check_cid(envelope.manifest.cid.as_str())?;
                Ok(())
            }
            CatalogRequestKind::Query { cid } => check_cid(cid),
            CatalogRequestKind::QueryTitle { text } => {
                if text.trim().is_empty() || text.len() > MAX_TITLE_QUERY_BYTES {
                    return Err(ProtocolError::InvalidMessage(
                        "title query must be 1..=512 bytes".to_string(),
                    ));
                }
                Ok(())
            }
        }
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

impl CatalogResponse {
    pub fn ack() -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogResponseKind::Ack,
        }
    }

    pub fn found(envelope: ManifestEnvelope) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogResponseKind::Found { envelope },
        }
    }

    pub fn found_list(results: Vec<CatalogTitleHit>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogResponseKind::FoundList { results },
        }
    }

    pub fn not_found() -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: CatalogResponseKind::NotFound,
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        match &self.kind {
            CatalogResponseKind::Found { envelope } => {
                check_cid(envelope.manifest.cid.as_str())?;
            }
            CatalogResponseKind::FoundList { results } => {
                if results.len() > MAX_TITLE_RESULTS {
                    return Err(ProtocolError::InvalidMessage(format!(
                        "title results exceed cap of {MAX_TITLE_RESULTS}"
                    )));
                }
                for hit in results {
                    if hit.title.is_empty() || hit.title.len() > MAX_TITLE_BYTES {
                        return Err(ProtocolError::InvalidMessage(
                            "title hit title must be 1..=512 bytes".to_string(),
                        ));
                    }
                    check_cid(hit.envelope.manifest.cid.as_str())?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

// --- Tracker rendezvous ---

/// Caps for tracker registrations and hit lists.
pub const MAX_TRACKER_ADDRS: usize = 16;
pub const MAX_TRACKER_TITLES: usize = 64;
pub const MAX_TRACKER_HITS: usize = 20;

/// One registered peer as stored/returned by a tracker node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerHit {
    pub peer_id: String,
    pub addrs: Vec<String>,
    pub titles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackerRequestKind {
    /// Announces (or refreshes) this node's reachable addresses
    /// (direct and/or relayed) and the titles it holds.
    Register {
        addrs: Vec<String>,
        titles: Vec<String>,
    },
    /// Asks which registered peers hold a title matching the text.
    Query { text: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerRequest {
    pub version: u32,
    pub kind: TrackerRequestKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackerResponseKind {
    Ack,
    Hits { hits: Vec<TrackerHit> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerResponse {
    pub version: u32,
    pub kind: TrackerResponseKind,
}

fn check_tracker_strings(values: &[String], max_count: usize, what: &str) -> ProtocolResult<()> {
    if values.len() > max_count {
        return Err(ProtocolError::InvalidMessage(format!(
            "{what} count {} exceeds cap {max_count}",
            values.len()
        )));
    }
    for value in values {
        if value.is_empty() || value.len() > 512 {
            return Err(ProtocolError::InvalidMessage(format!(
                "{what} entries must be 1..=512 bytes"
            )));
        }
    }
    Ok(())
}

impl TrackerRequest {
    pub fn register(addrs: Vec<String>, titles: Vec<String>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TrackerRequestKind::Register { addrs, titles },
        }
    }

    pub fn query(text: &str) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TrackerRequestKind::Query {
                text: text.to_string(),
            },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        match &self.kind {
            TrackerRequestKind::Register { addrs, titles } => {
                check_tracker_strings(addrs, MAX_TRACKER_ADDRS, "addr")?;
                check_tracker_strings(titles, MAX_TRACKER_TITLES, "title")
            }
            TrackerRequestKind::Query { text } => {
                if text.trim().is_empty() || text.len() > MAX_TITLE_QUERY_BYTES {
                    return Err(ProtocolError::InvalidMessage(
                        "tracker query must be 1..=512 bytes".to_string(),
                    ));
                }
                Ok(())
            }
        }
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

impl TrackerResponse {
    pub fn ack() -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TrackerResponseKind::Ack,
        }
    }

    pub fn hits(hits: Vec<TrackerHit>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TrackerResponseKind::Hits { hits },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        if let TrackerResponseKind::Hits { hits } = &self.kind {
            if hits.len() > MAX_TRACKER_HITS {
                return Err(ProtocolError::InvalidMessage(format!(
                    "tracker hits exceed cap of {MAX_TRACKER_HITS}"
                )));
            }
            for hit in hits {
                if hit.peer_id.is_empty() || hit.peer_id.len() > 128 {
                    return Err(ProtocolError::InvalidMessage(
                        "tracker hit peer_id must be 1..=128 bytes".to_string(),
                    ));
                }
                check_tracker_strings(&hit.addrs, MAX_TRACKER_ADDRS, "addr")?;
                check_tracker_strings(&hit.titles, MAX_TRACKER_TITLES, "title")?;
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

// --- Transfer ---

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferRequestKind {
    GetAsset { cid: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferRequest {
    pub version: u32,
    pub kind: TransferRequestKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferResponseKind {
    Asset { cid: String, data: Vec<u8> },
    Error { message: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferResponse {
    pub version: u32,
    pub kind: TransferResponseKind,
}

impl TransferRequest {
    pub fn get_asset(cid: &Cid) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TransferRequestKind::GetAsset {
                cid: cid.to_string(),
            },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        match &self.kind {
            TransferRequestKind::GetAsset { cid } => check_cid(cid),
        }
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

impl TransferResponse {
    pub fn asset(cid: &Cid, data: Vec<u8>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TransferResponseKind::Asset {
                cid: cid.to_string(),
                data,
            },
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: TransferResponseKind::Error {
                message: message.into(),
            },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        if let TransferResponseKind::Asset { cid, data } = &self.kind {
            check_cid(cid)?;
            if data.len() > MAX_ASSET_BYTES {
                return Err(ProtocolError::TooLarge {
                    actual: data.len(),
                    limit: MAX_ASSET_BYTES,
                });
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

// --- Private device sync (Milestone 8) ---

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncRequestKind {
    PushSync { ciphertext: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRequest {
    pub version: u32,
    pub kind: SyncRequestKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncResponseKind {
    Ack {
        works_added: usize,
        works_updated: usize,
        works_skipped: usize,
    },
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncResponse {
    pub version: u32,
    pub kind: SyncResponseKind,
}

impl SyncRequest {
    pub fn push_sync(ciphertext: Vec<u8>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: SyncRequestKind::PushSync { ciphertext },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)?;
        let SyncRequestKind::PushSync { ciphertext } = &self.kind;
        if ciphertext.len() > MAX_SYNC_BYTES {
            return Err(ProtocolError::TooLarge {
                actual: ciphertext.len(),
                limit: MAX_SYNC_BYTES,
            });
        }
        Ok(())
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

impl SyncResponse {
    pub fn ack(works_added: usize, works_updated: usize, works_skipped: usize) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: SyncResponseKind::Ack {
                works_added,
                works_updated,
                works_skipped,
            },
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            kind: SyncResponseKind::Error {
                message: message.into(),
            },
        }
    }

    pub fn validate(&self) -> ProtocolResult<()> {
        check_version(self.version)
    }

    pub fn encode(&self) -> ProtocolResult<Vec<u8>> {
        self.validate()?;
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> ProtocolResult<Self> {
        let message: Self = decode(bytes)?;
        message.validate()?;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abc_domain::{AssetFormat, ManifestationId, WorkId};
    use abc_metadata::{build_manifest, BuildManifestRequest};

    fn envelope(cid: &Cid) -> ManifestEnvelope {
        ManifestEnvelope {
            manifest: build_manifest(BuildManifestRequest {
                work_id: WorkId::new_v7(),
                manifestation_id: ManifestationId::new_v7(),
                asset_id: abc_domain::AssetId::new_v7(),
                cid: cid.clone(),
                format: AssetFormat::Pdf,
                size_bytes: 3,
                blocks: Vec::new(),
                created_at: 1_700_000_000,
            }),
            signer_public_key: "ab".repeat(32),
            signature: "cd".repeat(64),
        }
    }

    #[test]
    fn catalog_roundtrip_and_validation() {
        let cid = Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap();
        let request = CatalogRequest::announce(envelope(&cid));
        let decoded = CatalogRequest::decode(&request.encode().unwrap()).unwrap();
        assert_eq!(decoded, request);

        let query = CatalogRequest::query(&cid);
        assert_eq!(
            CatalogRequest::decode(&query.encode().unwrap()).unwrap(),
            query
        );

        let mut bad_version = query.clone();
        bad_version.version = 99;
        assert!(matches!(
            bad_version.encode(),
            Err(ProtocolError::UnsupportedVersion(99))
        ));

        let bad_cid = CatalogRequest {
            version: PROTOCOL_VERSION,
            kind: CatalogRequestKind::Query {
                cid: "not-a-cid".to_string(),
            },
        };
        assert!(matches!(
            bad_cid.encode(),
            Err(ProtocolError::InvalidCid(_))
        ));
    }

    #[test]
    fn title_search_roundtrip_and_validation() {
        let cid = Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap();
        let request = CatalogRequest::query_title("sistemas");
        assert_eq!(
            CatalogRequest::decode(&request.encode().unwrap()).unwrap(),
            request
        );
        let response = CatalogResponse::found_list(vec![CatalogTitleHit {
            title: "Sistemas distribuidos".to_string(),
            envelope: envelope(&cid),
        }]);
        assert_eq!(
            CatalogResponse::decode(&response.encode().unwrap()).unwrap(),
            response
        );

        for bad_text in ["", "   ", &"x".repeat(513)] {
            let bad = CatalogRequest::query_title(bad_text);
            assert!(matches!(
                bad.encode(),
                Err(ProtocolError::InvalidMessage(_))
            ));
        }
        let too_many = CatalogResponse::found_list(
            (0..=MAX_TITLE_RESULTS)
                .map(|_| CatalogTitleHit {
                    title: "t".to_string(),
                    envelope: envelope(&cid),
                })
                .collect(),
        );
        assert!(matches!(
            too_many.encode(),
            Err(ProtocolError::InvalidMessage(_))
        ));
    }

    #[test]
    fn tracker_roundtrip_and_validation() {
        let register = TrackerRequest::register(
            vec!["/ip4/1.2.3.4/tcp/4001/p2p-circuit/p2p/12D3KooW".to_string()],
            vec!["Sistemas distribuidos".to_string()],
        );
        assert_eq!(
            TrackerRequest::decode(&register.encode().unwrap()).unwrap(),
            register
        );
        let query = TrackerRequest::query("sistemas");
        assert_eq!(
            TrackerRequest::decode(&query.encode().unwrap()).unwrap(),
            query
        );
        let response = TrackerResponse::hits(vec![TrackerHit {
            peer_id: "12D3KooW".to_string(),
            addrs: vec!["/ip4/1.2.3.4/tcp/4001".to_string()],
            titles: vec!["Sistemas distribuidos".to_string()],
        }]);
        assert_eq!(
            TrackerResponse::decode(&response.encode().unwrap()).unwrap(),
            response
        );
        let bad_query = TrackerRequest::query("   ");
        assert!(matches!(
            bad_query.encode(),
            Err(ProtocolError::InvalidMessage(_))
        ));
        let bad_register = TrackerRequest::register(vec![String::new()], vec![]);
        assert!(matches!(
            bad_register.encode(),
            Err(ProtocolError::InvalidMessage(_))
        ));
    }

    #[test]
    fn encoding_uses_canonical_map_order() {
        let cid = Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap();
        let encoded = CatalogRequest::query(&cid).encode().unwrap();
        let value: ciborium::value::Value = ciborium::de::from_reader(encoded.as_slice()).unwrap();
        let ciborium::value::Value::Map(map) = value else {
            panic!("request must encode as a map");
        };
        let keys: Vec<String> = map
            .iter()
            .filter_map(|(key, _)| key.as_text().map(str::to_string))
            .collect();
        // "kind" (4 encoded bytes) sorts before "version" (8).
        assert_eq!(keys, vec!["kind", "version"]);
    }

    #[test]
    fn sync_roundtrip_and_oversize_rejected() {
        let request = SyncRequest::push_sync(vec![1, 2, 3]);
        assert_eq!(
            SyncRequest::decode(&request.encode().unwrap()).unwrap(),
            request
        );
        let ack = SyncResponse::ack(1, 2, 3);
        assert_eq!(SyncResponse::decode(&ack.encode().unwrap()).unwrap(), ack);
        let oversized = SyncRequest::push_sync(vec![0u8; MAX_SYNC_BYTES + 1]);
        assert!(matches!(
            oversized.validate(),
            Err(ProtocolError::TooLarge { .. })
        ));
    }

    #[test]
    fn transfer_roundtrip_and_oversize_rejected() {
        let cid = Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap();
        let response = TransferResponse::asset(&cid, b"abc".to_vec());
        assert_eq!(
            TransferResponse::decode(&response.encode().unwrap()).unwrap(),
            response
        );
        let oversized = TransferResponse::asset(&cid, vec![0u8; MAX_ASSET_BYTES + 1]);
        assert!(matches!(
            oversized.validate(),
            Err(ProtocolError::TooLarge { .. })
        ));
        assert!(matches!(
            TransferResponse::decode(b"not cbor"),
            Err(ProtocolError::Decode(_))
        ));
    }
}
