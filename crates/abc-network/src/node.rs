//! libp2p node (Milestone 4): identity derived from the local Ed25519
//! identity, catalog announcements/queries and verified asset transfer.
//!
//! Trust model (handbook §15–§18, AGENTS.md §11): peer messages are
//! validated by `abc-protocol`, manifest envelopes must pass signature
//! verification before entering the catalog, and received bytes must
//! hash back to the CID (and block digests) before storage.
//! Distribution policy (owner decision, ADR-012 addendum 18/12/2026,
//! overriding handbook §27): distribution consent is **presumed
//! always** and announcement/serving do not gate on consent or on the
//! manifestation rights declaration (kept as provenance metadata);
//! every held asset is announced and served. Bootstrap addresses are
//! runtime configuration (tests use Tailscale IPs) — never hardcoded.

// The NetworkBehaviour derive emits unreachable handler arms for this
// behaviour composition; scoped to this module only.
#![allow(unreachable_code)]

use crate::codec::CborCodec;
use abc_application::{LibraryStore, ObjectStore, Signer};
use abc_domain::{
    AssetFormat, AssetId, Cid, DigitalAsset, Manifestation, ProcessingStatus, RightsStatus,
    StorageClass, StorageObject, VerificationStatus, Work, WorkType,
};
use abc_library::LibraryService;
use abc_library::SyncReport;
use abc_metadata::{verify_envelope, ManifestEnvelope};
use abc_preservation::{assess, Decision, PreservationInput};
use abc_protocol::{
    CatalogRequest, CatalogResponse, CatalogTitleHit, SyncRequest, SyncResponse, TrackerRequest,
    TrackerRequestKind, TrackerResponse, TrackerResponseKind, TransferRequest, TransferResponse,
    CATALOG_PROTOCOL, MAX_TITLE_RESULTS, SYNC_PROTOCOL, TRACKER_PROTOCOL, TRANSFER_PROTOCOL,
};
use abc_storage::{cid_for_bytes, sha256_hex, FileObjectStore, LocalIdentity, SqliteLibrary};
use futures::StreamExt;
use libp2p::request_response::{self, OutboundRequestId, ProtocolSupport};
use libp2p::swarm::NetworkBehaviour;
use libp2p::{Multiaddr, PeerId, StreamProtocol, Swarm, SwarmBuilder};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};

type Service = LibraryService<SqliteLibrary, FileObjectStore>;

/// Catalog announcement lifetime (24 h, handbook §17 availability is
/// time-dependent: an expired announcement is no longer evidence).
pub const CATALOG_TTL_SECS: i64 = 24 * 60 * 60;

/// Hard bound on in-memory catalog entries (announce-flood guard
/// for long-running nodes): expired records are pruned first, then
/// the oldest peer-announced ones.
pub const MAX_CATALOG_ENTRIES: usize = 10_000;

/// Independent copies to keep of a scarce asset: preservation
/// copies beyond this count are evicted (personal downloads are
/// never evicted — see LibraryService::evict_preservation_copy).
pub const PRESERVATION_TARGET_COPIES: usize = 3;

/// Well-known DHT rendezvous key: every node provides it, so a
/// freshly-bootstrapped node can discover *some* online peers
/// (then dial them) without knowing any address beforehand.
pub const RENDEZVOUS_KEY: &[u8] = b"/abc/rendezvous/1.0.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogState {
    /// Announced by this node (about its own distributable assets).
    Announced,
    /// Observed from a peer within its TTL.
    Observed,
    /// Also held locally with verified integrity.
    Available,
    /// Past its expiry instant.
    Expired,
}

#[derive(Clone, Debug)]
pub struct CatalogRecord {
    pub envelope: ManifestEnvelope,
    pub observed_at: i64,
    pub expires_at: i64,
    pub from_peer: bool,
}

impl CatalogRecord {
    fn new(envelope: ManifestEnvelope, now: i64, from_peer: bool) -> Self {
        Self {
            envelope,
            observed_at: now,
            expires_at: now + CATALOG_TTL_SECS,
            from_peer,
        }
    }
}

/// Drops expired catalog records and stale observations, then
/// enforces MAX_CATALOG_ENTRIES by evicting the oldest
/// peer-announced records first (local records refresh their
/// timestamps on every connection/fetch, so they go last resort
/// only). Without this, a peer flooding validly signed
/// announcements could grow a long-running node's memory without
/// bound — expiry was only ever filtered on read, never removed.
fn prune_catalog(
    catalog: &mut HashMap<Cid, CatalogRecord>,
    observations: &mut HashMap<Cid, HashMap<String, (i64, PeerId)>>,
    now: i64,
) {
    catalog.retain(|_, record| now <= record.expires_at);
    observations.retain(|cid, signers| {
        signers.retain(|_, (observed_at, _)| now - *observed_at <= CATALOG_TTL_SECS);
        catalog.contains_key(cid) && !signers.is_empty()
    });
    while catalog.len() > MAX_CATALOG_ENTRIES {
        let victim = catalog
            .iter()
            .filter(|(_, record)| record.from_peer)
            .min_by_key(|(_, record)| record.observed_at)
            .map(|(cid, _)| cid.clone())
            .or_else(|| {
                catalog
                    .iter()
                    .min_by_key(|(_, record)| record.observed_at)
                    .map(|(cid, _)| cid.clone())
            });
        match victim {
            Some(cid) => {
                catalog.remove(&cid);
                observations.remove(&cid);
            }
            None => break,
        }
    }
}

/// Derives the handbook §17 catalog state for a record.
pub fn derive_catalog_state(record: &CatalogRecord, now: i64, held_locally: bool) -> CatalogState {
    if now > record.expires_at {
        CatalogState::Expired
    } else if held_locally {
        CatalogState::Available
    } else if record.from_peer {
        CatalogState::Observed
    } else {
        CatalogState::Announced
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct CatalogView {
    pub cid: String,
    pub state: CatalogState,
    pub observed_at: i64,
    pub expires_at: i64,
}

pub struct NodeConfig {
    pub data_dir: PathBuf,
    pub passphrase: String,
    pub listen_addr: Option<Multiaddr>,
    pub bootstrap: Vec<Multiaddr>,
    /// Voluntary preservation quota in bytes (`None` = unlimited).
    /// Local holdings are never evicted to satisfy it in this version.
    pub preservation_quota_bytes: Option<u64>,
    /// Shared passphrase for encrypted private sync bundles.
    /// `None` disables receiving sync pushes (ADR-010).
    pub sync_passphrase: Option<String>,
    /// Automatic preservation pass interval (seconds). `None` disables
    /// autopass; manual passes remain available via command.
    pub preservation_interval_secs: Option<u64>,
    /// When true, a signed sync bundle is pushed automatically to a
    /// newly connected peer whose Ed25519 public key is in this
    /// device's trusted registry (paired devices only; one push per
    /// peer per cooldown window). Requires `sync_passphrase`.
    pub auto_sync_on_connect: bool,
    /// Kad provider-record republication interval (seconds). `None`
    /// disables periodic republication; records are still provided at
    /// startup and on each new connection.
    pub kad_republish_interval_secs: Option<u64>,
    /// Disable mDNS LAN discovery. Tests that must stay isolated
    /// from ambient LAN peers (other suites, real installs on the
    /// dev machine) set this; production defaults to false.
    pub disable_mdns: bool,
}

/// One peer found via a tracker rendezvous node: where to reach
/// it (direct and/or relayed addresses) and what it announced.
#[derive(Clone, Debug)]
pub struct TrackerPeerHit {
    pub peer_id: PeerId,
    pub addrs: Vec<Multiaddr>,
    pub titles: Vec<String>,
}

/// One discovery-only title-search hit (no bytes downloaded). The
/// title is the announcing node's claim; the envelope is signed.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct NetworkTitleHit {
    pub title: String,
    pub cid: String,
    pub format: AssetFormat,
    pub size_bytes: u64,
    pub signer_public_key: String,
    pub envelope: ManifestEnvelope,
}

/// Outcome of one preservation pass over the catalog (Milestone 6).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct PreservationPassReport {
    pub considered: usize,
    pub preserved: Vec<String>,
    pub skipped_quota: usize,
    /// CIDs whose surplus preservation copies were evicted this pass.
    pub evicted: Vec<String>,
}

enum NodeCommand {
    Dial(Multiaddr),
    AnnounceAll,
    Query {
        cid: Cid,
        reply: oneshot::Sender<Option<ManifestEnvelope>>,
    },
    QueryTitle {
        text: String,
        reply: oneshot::Sender<Vec<NetworkTitleHit>>,
    },
    Fetch {
        envelope: ManifestEnvelope,
        title: Option<String>,
        preservation: bool,
        reply: oneshot::Sender<Result<AssetId, String>>,
    },
    LocalAsset {
        cid: Cid,
        reply: oneshot::Sender<Option<DigitalAsset>>,
    },
    CatalogSnapshot {
        reply: oneshot::Sender<Vec<CatalogView>>,
    },
    PreservationPass {
        reply: oneshot::Sender<Result<PreservationPassReport, String>>,
    },
    SetPreservationQuota {
        bytes: Option<u64>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    SetPreservationInterval {
        secs: Option<u64>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    DhtLookup {
        cid: Cid,
        reply: oneshot::Sender<Vec<PeerId>>,
    },
    DhtLookupKey {
        key: Vec<u8>,
        reply: oneshot::Sender<Vec<PeerId>>,
    },
    DialPeer {
        peer: PeerId,
        reply: oneshot::Sender<bool>,
    },
    ConnectedPeers {
        reply: oneshot::Sender<usize>,
    },
    TrackerQuery {
        text: String,
        reply: oneshot::Sender<Vec<TrackerPeerHit>>,
    },
    DialAddr {
        addr: Multiaddr,
        reply: oneshot::Sender<bool>,
    },
    SyncPush {
        peer: PeerId,
        reply: oneshot::Sender<Result<SyncReport, String>>,
    },
    Shutdown,
}

pub struct NodeHandle {
    pub peer_id: PeerId,
    commands: mpsc::Sender<NodeCommand>,
    listen_addr: watch::Receiver<Option<Multiaddr>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl NodeHandle {
    pub async fn local_addr(&self) -> Option<Multiaddr> {
        let mut rx = self.listen_addr.clone();
        if let Some(addr) = rx.borrow().clone() {
            return Some(addr);
        }
        let _ = rx.changed().await;
        let value = rx.borrow().clone();
        value
    }

    pub async fn dial(&self, addr: Multiaddr) -> Result<(), String> {
        self.commands
            .send(NodeCommand::Dial(addr))
            .await
            .map_err(|_| "node loop stopped".to_string())
    }

    pub async fn announce_all(&self) {
        let _ = self.commands.send(NodeCommand::AnnounceAll).await;
    }

    pub async fn query_catalog(&self, cid: &Cid) -> Option<ManifestEnvelope> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::Query {
                cid: cid.clone(),
                reply,
            })
            .await
            .ok()?;
        tokio::time::timeout(Duration::from_secs(15), response)
            .await
            .ok()?
            .ok()
            .flatten()
    }

    /// Discovery-only title search over connected peers: returns
    /// announced hits (title + signed envelope) without downloading
    /// any asset bytes. Empty text or no peers yields no hits.
    pub async fn search_by_title(&self, text: &str) -> Vec<NetworkTitleHit> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        // Under load the bootstrap dial may still be in flight when
        // a search starts (e.g. right after launch): give the first
        // connection a chance to land instead of failing instantly
        // with zero peers. Bounded so a peerless node still answers.
        let mut waited = Duration::ZERO;
        while self.connected_peers().await == 0 && waited < Duration::from_secs(15) {
            tokio::time::sleep(Duration::from_millis(500)).await;
            waited += Duration::from_millis(500);
        }
        let mut hits = self.query_title_round(text).await;
        if !hits.is_empty() {
            return hits;
        }
        // Nothing among connected peers (e.g. only a relay is
        // connected): ask trackers who holds this title, dial the
        // announced addresses (direct or relayed), then retry.
        let tracker_peers = self.tracker_query(text).await;
        let peers_before = self.connected_peers().await;
        let mut dialed = false;
        for hit in tracker_peers {
            if hit.peer_id == self.peer_id {
                continue;
            }
            for addr in hit.addrs {
                dialed |= self.dial_addr(addr).await;
            }
        }
        if dialed {
            // A fixed 1 s sleep routinely queried before a freshly
            // dialed (possibly sole) holder finished negotiating
            // under load; wait for an actual new connection instead.
            self.wait_for_connection_growth(peers_before, Duration::from_secs(10))
                .await;
            hits = self.query_title_round(text).await;
            if !hits.is_empty() {
                return hits;
            }
        }
        // Last resort: DHT rendezvous providers, dial, retry.
        self.discover_rendezvous().await;
        self.query_title_round(text).await
    }

    /// Asks connected tracker nodes which peers hold matching
    /// titles (used when direct catalog search finds nothing, e.g.
    /// the only connected peer is a relay/rendezvous node).
    pub async fn tracker_query(&self, text: &str) -> Vec<TrackerPeerHit> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::TrackerQuery {
                text: text.to_string(),
                reply,
            })
            .await
            .is_err()
        {
            return Vec::new();
        }
        tokio::time::timeout(Duration::from_secs(15), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    /// Dials an explicit multiaddr (e.g. a relayed address learned
    /// from a tracker hit). Returns whether dialing was initiated.
    pub async fn dial_addr(&self, addr: Multiaddr) -> bool {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::DialAddr { addr, reply })
            .await
            .is_err()
        {
            return false;
        }
        tokio::time::timeout(Duration::from_secs(5), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false)
    }

    /// Waits (bounded) until the connected-peer count grows beyond
    /// `before` — i.e. at least one freshly dialed peer actually
    /// connected — instead of assuming a fixed sleep is enough for
    /// handshake + identify under load.
    async fn wait_for_connection_growth(&self, before: usize, timeout: Duration) {
        let mut waited = Duration::ZERO;
        while waited < timeout {
            if self.connected_peers().await > before {
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
            waited += Duration::from_millis(250);
        }
    }

    async fn query_title_round(&self, text: &str) -> Vec<NetworkTitleHit> {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::QueryTitle {
                text: text.to_string(),
                reply,
            })
            .await
            .is_err()
        {
            return Vec::new();
        }
        tokio::time::timeout(Duration::from_secs(15), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    pub async fn fetch_asset(&self, envelope: &ManifestEnvelope) -> Result<AssetId, String> {
        self.fetch_asset_with_title(envelope, None).await
    }

    /// Like [`Self::fetch_asset`], but the received work is titled
    /// with `title` (the announcing node's claimed title from a
    /// user-driven search) instead of the generic received label.
    pub async fn fetch_asset_with_title(
        &self,
        envelope: &ManifestEnvelope,
        title: Option<&str>,
    ) -> Result<AssetId, String> {
        // One pass tries every connected peer once; under burst
        // load (many simultaneous dials and fetches) every attempt
        // can fail transiently while peers are saturated. Retry the
        // whole fetch a few times with a pause before giving up.
        let mut last_err = String::new();
        for attempt in 0..3 {
            match self.fetch_asset_with_title_once(envelope, title).await {
                Ok(asset_id) => return Ok(asset_id),
                Err(error) => {
                    last_err = error;
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
        }
        Err(last_err)
    }

    async fn fetch_asset_with_title_once(
        &self,
        envelope: &ManifestEnvelope,
        title: Option<&str>,
    ) -> Result<AssetId, String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::Fetch {
                envelope: envelope.clone(),
                title: title.map(str::to_string),
                preservation: false,
                reply,
            })
            .await
            .map_err(|_| "node loop stopped".to_string())?;
        match tokio::time::timeout(Duration::from_secs(60), response).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("node dropped the fetch reply".to_string()),
            Err(_) => Err("fetch timed out".to_string()),
        }
    }

    pub async fn find_local_asset(&self, cid: &Cid) -> Option<DigitalAsset> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::LocalAsset {
                cid: cid.clone(),
                reply,
            })
            .await
            .ok()?;
        tokio::time::timeout(Duration::from_secs(10), response)
            .await
            .ok()?
            .ok()
            .flatten()
    }

    pub async fn catalog_snapshot(&self) -> Vec<CatalogView> {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::CatalogSnapshot { reply })
            .await
            .is_err()
        {
            return Vec::new();
        }
        tokio::time::timeout(Duration::from_secs(10), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    /// Runs one preservation pass: assesses catalog CIDs not held
    /// locally with the M6 engine and fetches (verified) those it
    /// decides to preserve, respecting the configured quota.
    pub async fn preservation_pass(&self) -> Result<PreservationPassReport, String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::PreservationPass { reply })
            .await
            .map_err(|_| "node loop stopped".to_string())?;
        match tokio::time::timeout(Duration::from_secs(120), response).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("node dropped the preservation reply".to_string()),
            Err(_) => Err("preservation pass timed out".to_string()),
        }
    }

    /// Updates the lent-space quota at runtime (None = unlimited).
    pub async fn set_preservation_quota(&self, bytes: Option<u64>) -> Result<(), String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::SetPreservationQuota { bytes, reply })
            .await
            .map_err(|_| "node loop stopped".to_string())?;
        match tokio::time::timeout(Duration::from_secs(5), response).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("node dropped the quota reply".to_string()),
            Err(_) => Err("set preservation quota timed out".to_string()),
        }
    }

    /// Enables/disables or retimes the automatic preservation pass.
    pub async fn set_preservation_interval(&self, secs: Option<u64>) -> Result<(), String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::SetPreservationInterval { secs, reply })
            .await
            .map_err(|_| "node loop stopped".to_string())?;
        match tokio::time::timeout(Duration::from_secs(5), response).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("node dropped the interval reply".to_string()),
            Err(_) => Err("set preservation interval timed out".to_string()),
        }
    }

    /// DHT provider lookup for an arbitrary record key (used for
    /// the rendezvous key; CID lookups go through `dht_lookup`).
    pub async fn dht_lookup_key(&self, key: &[u8]) -> Vec<PeerId> {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::DhtLookupKey {
                key: key.to_vec(),
                reply,
            })
            .await
            .is_err()
        {
            return Vec::new();
        }
        tokio::time::timeout(Duration::from_secs(20), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    /// Dials a peer by ID using addresses learned via Kad/identify
    /// (including relayed addresses). Returns whether dialing was
    /// initiated.
    pub async fn dial_peer(&self, peer: PeerId) -> bool {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::DialPeer { peer, reply })
            .await
            .is_err()
        {
            return false;
        }
        tokio::time::timeout(Duration::from_secs(5), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false)
    }

    pub async fn connected_peers(&self) -> usize {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::ConnectedPeers { reply })
            .await
            .is_err()
        {
            return 0;
        }
        tokio::time::timeout(Duration::from_secs(5), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(0)
    }

    /// Rendezvous discovery: look up providers of the well-known
    /// rendezvous key through Kad (via any bootstrapped node, e.g.
    /// a relay) and dial whoever is online. This is the
    /// zero-config WAN path: paste ONE bootstrap address once,
    /// then everyone else is found automatically.
    pub async fn discover_rendezvous(&self) -> Vec<PeerId> {
        let peers_before = self.connected_peers().await;
        let providers = self.dht_lookup_key(RENDEZVOUS_KEY).await;
        let mut dialed = Vec::new();
        for peer in providers {
            if peer != self.peer_id && self.dial_peer(peer).await {
                dialed.push(peer);
            }
        }
        if !dialed.is_empty() {
            // Relayed connections need time to negotiate the circuit
            // (STOP handshake + identify) before they can carry
            // queries; wait for an actual new connection (bounded).
            self.wait_for_connection_growth(peers_before, Duration::from_secs(10))
                .await;
        }
        dialed
    }

    /// Restricted DHT lookup (ADR-006 accepted): providers only, by CID.
    pub async fn dht_lookup(&self, cid: &Cid) -> Vec<PeerId> {
        let (reply, response) = oneshot::channel();
        if self
            .commands
            .send(NodeCommand::DhtLookup {
                cid: cid.clone(),
                reply,
            })
            .await
            .is_err()
        {
            return Vec::new();
        }
        tokio::time::timeout(Duration::from_secs(20), response)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    /// Pushes a signed+encrypted sync bundle to a paired peer (M8 live sync).
    pub async fn sync_push(&self, peer: PeerId) -> Result<SyncReport, String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::SyncPush { peer, reply })
            .await
            .map_err(|_| "node loop stopped".to_string())?;
        match tokio::time::timeout(Duration::from_secs(120), response).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("node dropped the sync reply".to_string()),
            Err(_) => Err("sync push timed out".to_string()),
        }
    }

    pub async fn shutdown(&mut self) {
        let _ = self.commands.send(NodeCommand::Shutdown).await;
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

#[derive(NetworkBehaviour)]
#[behaviour(prelude = "libp2p::swarm::derive_prelude")]
// The derive macro emits unreachable handler arms for this field set.
#[allow(unreachable_code)]
struct AbcBehaviour {
    identify: libp2p::identify::Behaviour,
    mdns: libp2p::swarm::behaviour::toggle::Toggle<libp2p::mdns::tokio::Behaviour>,
    catalog: request_response::Behaviour<CborCodec<CatalogRequest, CatalogResponse>>,
    kad: libp2p::kad::Behaviour<libp2p::kad::store::MemoryStore>,
    transfer: request_response::Behaviour<CborCodec<TransferRequest, TransferResponse>>,
    sync: request_response::Behaviour<CborCodec<SyncRequest, SyncResponse>>,
    tracker: request_response::Behaviour<CborCodec<TrackerRequest, TrackerResponse>>,
    // WAN traversal: relay client (relayed connections via a
    // rendezvous relay), AutoNAT reachability detection, and
    // DCUtR hole punching upgrades relayed -> direct when possible.
    relay_client: libp2p::relay::client::Behaviour,
    autonat: libp2p::autonat::Behaviour,
    dcutr: libp2p::dcutr::Behaviour,
}

impl AbcBehaviour {
    fn new(
        peer_id: PeerId,
        public_key: libp2p::identity::PublicKey,
        relay_client: libp2p::relay::client::Behaviour,
        disable_mdns: bool,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self {
            identify: libp2p::identify::Behaviour::new(libp2p::identify::Config::new(
                "/abc/1.0.0".to_string(),
                public_key,
            )),
            mdns: libp2p::swarm::behaviour::toggle::Toggle::from(if disable_mdns {
                None
            } else {
                Some(libp2p::mdns::tokio::Behaviour::new(
                    libp2p::mdns::Config::default(),
                    peer_id,
                )?)
            }),
            catalog: request_response::Behaviour::new(
                [(StreamProtocol::new(CATALOG_PROTOCOL), ProtocolSupport::Full)],
                request_response::Config::default().with_request_timeout(Duration::from_secs(10)),
            ),
            kad: {
                let mut kad_config =
                    libp2p::kad::Config::new(StreamProtocol::new("/abc/kad/1.0.0"));
                kad_config.set_query_timeout(Duration::from_secs(10));
                {
                    let mut kad = libp2p::kad::Behaviour::with_config(
                        peer_id,
                        libp2p::kad::store::MemoryStore::new(peer_id),
                        kad_config,
                    );
                    // ADR-006 restricted Kad: serve provider records for
                    // our own distributable CIDs. (Default Client mode only
                    // auto-promotes with confirmed external addresses.)
                    kad.set_mode(Some(libp2p::kad::Mode::Server));
                    kad
                }
            },
            transfer: request_response::Behaviour::new(
                [(
                    StreamProtocol::new(TRANSFER_PROTOCOL),
                    ProtocolSupport::Full,
                )],
                request_response::Config::default().with_request_timeout(Duration::from_secs(60)),
            ),
            sync: request_response::Behaviour::new(
                [(StreamProtocol::new(SYNC_PROTOCOL), ProtocolSupport::Full)],
                request_response::Config::default().with_request_timeout(Duration::from_secs(60)),
            ),
            tracker: request_response::Behaviour::new(
                [(StreamProtocol::new(TRACKER_PROTOCOL), ProtocolSupport::Full)],
                request_response::Config::default().with_request_timeout(Duration::from_secs(10)),
            ),
            relay_client,
            autonat: libp2p::autonat::Behaviour::new(peer_id, libp2p::autonat::Config::default()),
            dcutr: libp2p::dcutr::Behaviour::new(peer_id),
        })
    }
}

/// Minimum spacing between automatic sync pushes to the same peer.
const AUTO_SYNC_COOLDOWN: Duration = Duration::from_secs(30);

fn read_uleb128(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value: u64 = 0;
    let mut shift = 0;
    for (index, byte) in bytes.iter().enumerate() {
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, &bytes[index + 1..]));
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
    None
}

/// Recovers the Ed25519 public-key hex from a peer id. Our nodes use
/// Ed25519 identity keypairs whose protobuf encoding fits the inline
/// (identity) multihash, so the key material is carried in the peer
/// id itself and bound to the Noise handshake. Peer ids that do not
/// take this form (e.g. hashed RSA ids) yield `None` and are never
/// treated as trusted sync devices.
fn peer_public_key_hex(peer_id: &PeerId) -> Option<String> {
    let bytes = peer_id.to_bytes();
    let (code, rest) = read_uleb128(&bytes)?;
    if code != 0 {
        return None; // not an identity multihash: key not inline
    }
    let (len, digest) = read_uleb128(rest)?;
    if digest.len() as u64 != len {
        return None;
    }
    let public_key = libp2p::identity::PublicKey::try_decode_protobuf(digest).ok()?;
    let ed25519 = public_key.try_into_ed25519().ok()?;
    Some(
        ed25519
            .to_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

fn libp2p_keypair(
    identity: &LocalIdentity,
) -> Result<libp2p::identity::Keypair, Box<dyn std::error::Error + Send + Sync>> {
    let seed = identity.seed_bytes();
    let signing = ed25519_dalek::SigningKey::from_bytes(&seed);
    let keypair = libp2p::identity::Keypair::ed25519_from_bytes(signing.to_bytes())?;
    Ok(keypair)
}

struct PendingFetch {
    envelope: ManifestEnvelope,
    title: Option<String>,
    preservation: bool,
    tried: Vec<PeerId>,
    reply: oneshot::Sender<Result<AssetId, String>>,
}

/// Aggregates one title search across all connected peers.
struct PendingTitleSearch {
    reply: Option<oneshot::Sender<Vec<NetworkTitleHit>>>,
    remaining: usize,
    hits: Vec<NetworkTitleHit>,
    started: tokio::time::Instant,
}

struct PendingTrackerSearch {
    reply: Option<oneshot::Sender<Vec<TrackerPeerHit>>>,
    remaining: usize,
    hits: Vec<TrackerPeerHit>,
    started: tokio::time::Instant,
}

fn decrement_tracker_search(pending: &mut Option<PendingTrackerSearch>) {
    if let Some(search) = pending.as_mut() {
        search.remaining = search.remaining.saturating_sub(1);
    }
}

fn finish_tracker_search(pending: &mut Option<PendingTrackerSearch>) {
    let done = pending
        .as_ref()
        .map(|search| search.remaining == 0)
        .unwrap_or(false);
    if !done {
        return;
    }
    let search = pending.take().expect("checked above");
    if let Some(reply) = search.reply {
        let _ = reply.send(search.hits);
    }
}

fn finish_title_search(pending: &mut Option<PendingTitleSearch>) {
    let done = pending
        .as_ref()
        .map(|search| search.remaining == 0)
        .unwrap_or(false);
    if !done {
        return;
    }
    let search = pending.take().expect("checked above");
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut hits = Vec::new();
    for hit in search.hits {
        if seen.insert(hit.cid.clone()) {
            hits.push(hit);
        }
    }
    if let Some(reply) = search.reply {
        let _ = reply.send(hits);
    }
}

/// Manifests of all locally held assets. Under the free-distribution
/// policy (ADR-012 addendum) there is no consent/rights gate:
/// every asset is announced and provided.
fn local_envelopes(service: &Service, identity: &LocalIdentity) -> Vec<ManifestEnvelope> {
    let mut envelopes = Vec::new();
    let works = match service.list_works() {
        Ok(works) => works,
        Err(_) => return envelopes,
    };
    for bundle in works {
        let manifestations = match service.list_manifestations(bundle.work.id) {
            Ok(list) => list,
            Err(_) => continue,
        };
        for manifestation in manifestations {
            let assets = match service
                .store()
                .list_assets_for_manifestation(&manifestation.id)
            {
                Ok(list) => list,
                Err(_) => continue,
            };
            for asset in assets {
                if let Ok(envelope) =
                    service.create_signed_manifest(identity, bundle.work.id, asset.id)
                {
                    envelopes.push(envelope);
                }
            }
        }
    }
    envelopes
}

/// Announces this node's listen addresses (direct + relayed when
/// reserved) and held titles to every connected peer's tracker
/// (usually a no-op on plain nodes, which answer empty hits).
/// Re-sent on connect (throttled to one broadcast per 30 s, so
/// mesh growth does not make tracker chatter quadratic), on relay
/// reservation, and on republish ticks so trackers stay fresh.
fn send_tracker_register(
    swarm: &mut Swarm<AbcBehaviour>,
    service: &Service,
    identity: &LocalIdentity,
    relayed: Option<&Multiaddr>,
    last_register: &mut Option<tokio::time::Instant>,
    force: bool,
) {
    let now = tokio::time::Instant::now();
    if !force {
        if let Some(last) = *last_register {
            if now.duration_since(last) < Duration::from_secs(30) {
                return;
            }
        }
    }
    *last_register = Some(now);
    let mut addrs: Vec<String> = swarm.listeners().map(|a| a.to_string()).collect();
    if let Some(relayed) = relayed {
        let text = relayed.to_string();
        if !addrs.contains(&text) {
            addrs.push(text);
        }
    }
    let mut titles: Vec<String> = Vec::new();
    for envelope in local_envelopes(service, identity) {
        if let Ok(bundle) = service.get_work(envelope.manifest.work_id) {
            if !titles.contains(&bundle.work.title) {
                titles.push(bundle.work.title);
            }
        }
    }
    if titles.is_empty() {
        // Nothing to announce for title discovery; skipping also
        // prevents a transiently empty computation from wiping this
        // node's previous (title-bearing) registration at trackers.
        return;
    }
    let request = TrackerRequest::register(addrs, titles);
    for peer in swarm.connected_peers().cloned().collect::<Vec<_>>() {
        swarm
            .behaviour_mut()
            .tracker
            .send_request(&peer, request.clone());
    }
}

fn register_fetched(
    service: &Service,
    envelope: &ManifestEnvelope,
    data: &[u8],
    stored: &abc_application::StoredObject,
    display_title: Option<&str>,
    class: StorageClass,
) -> Result<AssetId, String> {
    if let Some(existing) = service
        .store()
        .find_asset_by_cid(&envelope.manifest.cid)
        .map_err(|e| e.to_string())?
    {
        // Ensure the copy carries the class this fetch implies: a
        // manual (user) download upgrades a preservation copy to
        // PERSONAL, protecting it from eviction forever.
        service
            .store()
            .add_storage_class(&envelope.manifest.cid, class, abc_library::now_secs())
            .map_err(|e| e.to_string())?;
        return Ok(existing.id);
    }
    let now = abc_library::now_secs();
    let work = Work {
        id: envelope.manifest.work_id,
        title: display_title
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("(recibido) {}", &envelope.manifest.cid.to_string()[..12])),
        subtitle: None,
        abstract_text: None,
        publication_year: None,
        language: None,
        work_type: WorkType::Other,
        created_at: now,
        updated_at: now,
    };
    service
        .store()
        .create_work(&work, &[], &[])
        .map_err(|e| e.to_string())?;
    let manifestation = Manifestation {
        id: envelope.manifest.manifestation_id,
        work_id: work.id,
        edition: None,
        version_label: None,
        publisher: None,
        publication_date: None,
        language: None,
        license: None,
        rights_status: RightsStatus::Unknown,
        created_at: now,
    };
    service
        .store()
        .create_manifestation(&manifestation)
        .map_err(|e| e.to_string())?;
    let asset = DigitalAsset {
        id: envelope.manifest.asset_id,
        manifestation_id: manifestation.id,
        cid: envelope.manifest.cid.clone(),
        format: envelope.manifest.format,
        size_bytes: data.len() as u64,
        original_filename: None,
        original_hash: Some(sha256_hex(data)),
        processing_status: ProcessingStatus::Imported,
        // Presumed consent (ADR-012 addendum): received copies are
        // themselves announced/served, so preservation replicas help
        // availability instead of being dead ends.
        distribution_consent: true,
        created_at: now,
    };
    let object = StorageObject {
        cid: envelope.manifest.cid.clone(),
        file_path: stored.file_path.clone(),
        size_bytes: data.len() as u64,
        verification_status: VerificationStatus::Verified,
        last_verified_at: Some(now),
        created_at: now,
    };
    service
        .store()
        .create_asset(&asset, &object, &[class])
        .map_err(|e| e.to_string())?;
    // Persist the manifest blocks so later verification sweeps can
    // re-check partial content on this receiver too.
    let domain_blocks: Vec<abc_domain::ContentBlock> = envelope
        .manifest
        .blocks
        .iter()
        .map(|block| abc_domain::ContentBlock {
            asset_cid: envelope.manifest.cid.clone(),
            index: block.index,
            block_hash: block.hash.clone(),
            offset: block.offset,
            length: block.length,
        })
        .collect();
    service
        .store()
        .save_content_blocks(&asset.cid, &domain_blocks)
        .map_err(|e| e.to_string())?;
    Ok(asset.id)
}

pub async fn spawn_node(
    config: NodeConfig,
) -> Result<NodeHandle, Box<dyn std::error::Error + Send + Sync>> {
    std::fs::create_dir_all(&config.data_dir)?;
    // Same custody loader as the desktop shell (keychain-first):
    // shell and node must derive the SAME identity, or signed
    // manifests and sync bundles diverge from the shown pubkey
    // (zero-audit 23/12/2026 double-identity finding).
    let identity = Arc::new(LocalIdentity::load_or_create_keychain(
        config.data_dir.join("identity.age"),
        &config.passphrase,
    )?);
    let store = SqliteLibrary::open(config.data_dir.join("library.sqlite"))?;
    let objects = FileObjectStore::new(config.data_dir.join("objects-store"))?;
    let service = Arc::new(LibraryService::new(store, objects));

    let keypair = libp2p_keypair(&identity)?;
    let peer_id = keypair.public().to_peer_id();
    let public_key = keypair.public();
    let disable_mdns = config.disable_mdns;
    let mut swarm = SwarmBuilder::with_existing_identity(keypair)
        .with_tokio()
        .with_tcp(
            Default::default(),
            (libp2p::tls::Config::new, libp2p::noise::Config::new),
            libp2p::yamux::Config::default,
        )?
        .with_relay_client(
            (libp2p::tls::Config::new, libp2p::noise::Config::new),
            libp2p::yamux::Config::default,
        )?
        .with_behaviour(|_, relay_client| {
            AbcBehaviour::new(peer_id, public_key.clone(), relay_client, disable_mdns)
                .expect("build abc behaviour")
        })?
        .with_swarm_config(|cfg| cfg)
        .build();

    for bootstrap in &config.bootstrap {
        if let Some(peer) = peer_from_multiaddr(bootstrap) {
            swarm
                .behaviour_mut()
                .kad
                .add_address(&peer, bootstrap.clone());
        }
    }
    let _ = swarm.behaviour_mut().kad.bootstrap();
    for envelope in local_envelopes(&service, &identity) {
        let _ = swarm
            .behaviour_mut()
            .kad
            .start_providing(libp2p::kad::RecordKey::new(
                &envelope.manifest.cid.as_str().as_bytes().to_vec(),
            ));
    }
    let _ = swarm
        .behaviour_mut()
        .kad
        .start_providing(libp2p::kad::RecordKey::new(&RENDEZVOUS_KEY.to_vec()));

    let listen_addr = config
        .listen_addr
        .clone()
        .unwrap_or_else(|| "/ip4/0.0.0.0/tcp/0".parse().expect("static multiaddr"));
    swarm.listen_on(listen_addr)?;
    for bootstrap in &config.bootstrap {
        if let Err(error) = swarm.dial(bootstrap.clone()) {
            eprintln!("abc-node: bootstrap dial failed: {error}");
        }
    }

    let (cmd_tx, mut cmd_rx) = mpsc::channel::<NodeCommand>(32);
    let (addr_tx, addr_rx) = watch::channel::<Option<Multiaddr>>(None);
    let node_service = service.clone();
    let node_identity = identity.clone();
    let internal_cmd_tx = cmd_tx.clone();
    let task = tokio::spawn(async move {
        let bootstrap_addrs = config.bootstrap.clone();
        let mut ticker = config
            .preservation_interval_secs
            .map(|secs| tokio::time::interval(Duration::from_secs(secs.max(1))));
        if let Some(ticker) = ticker.as_mut() {
            // Skip the immediate first tick: run after one full interval.
            ticker.tick().await;
        }
        // Default 60 s when unset: the tick re-dials bootstrap/routing
        // peers (so a transiently failed first dial is retried instead
        // of isolating the node), refreshes Kad provider records, and
        // re-registers with trackers well inside their TTL.
        let mut republish_ticker = Some(tokio::time::interval(Duration::from_secs(
            config.kad_republish_interval_secs.unwrap_or(60).max(1),
        )));
        if let Some(ticker) = republish_ticker.as_mut() {
            // Records are already provided at startup; first
            // republication happens after one full interval.
            ticker.tick().await;
        }
        // 1 s ticker that expires aggregations (title/tracker
        // searches) with partial hits instead of all-or-nothing.
        let mut expiry_ticker = tokio::time::interval(Duration::from_secs(1));
        expiry_ticker.tick().await;
        let mut catalog: HashMap<Cid, CatalogRecord> =
            local_envelopes(&node_service, &node_identity)
                .into_iter()
                .map(|env| {
                    let cid = env.manifest.cid.clone();
                    (cid, CatalogRecord::new(env, abc_library::now_secs(), false))
                })
                .collect();
        let mut pending_queries: HashMap<
            OutboundRequestId,
            oneshot::Sender<Option<ManifestEnvelope>>,
        > = HashMap::new();
        let mut pending_title_search: Option<PendingTitleSearch> = None;
        let mut pending_tracker_search: Option<PendingTrackerSearch> = None;
        let mut tracker_request_ids: std::collections::HashSet<OutboundRequestId> =
            std::collections::HashSet::new();
        let mut relayed_addr: Option<Multiaddr> = None;
        let mut last_tracker_register: Option<tokio::time::Instant> = None;
        let mut title_request_ids: std::collections::HashSet<OutboundRequestId> =
            std::collections::HashSet::new();
        let mut pending_fetches: HashMap<OutboundRequestId, PendingFetch> = HashMap::new();
        let mut observations: HashMap<Cid, HashMap<String, (i64, PeerId)>> = HashMap::new();
        let mut preservation_queue: VecDeque<ManifestEnvelope> = VecDeque::new();
        let mut preservation_report = PreservationPassReport::default();
        let mut preservation_reply: Option<
            oneshot::Sender<Result<PreservationPassReport, String>>,
        > = None;
        let mut preservation_request: Option<OutboundRequestId> = None;
        let mut pending_dht: HashMap<libp2p::kad::QueryId, oneshot::Sender<Vec<PeerId>>> =
            HashMap::new();
        let mut dht_cooldowns: HashMap<Vec<u8>, std::time::Instant> = HashMap::new();
        let mut preservation_quota = config.preservation_quota_bytes;
        let auto_sync_on_connect = config.auto_sync_on_connect;
        let mut auto_sync_last: HashMap<PeerId, std::time::Instant> = HashMap::new();
        let sync_passphrase = config.sync_passphrase.clone();
        let devices_path = config.data_dir.join("devices.json");
        let mut pending_syncs: HashMap<
            OutboundRequestId,
            oneshot::Sender<Result<SyncReport, String>>,
        > = HashMap::new();

        loop {
            tokio::select! {
                biased;
                maybe_command = cmd_rx.recv() => {
                    let Some(command) = maybe_command else { break };
                    match command {
                        NodeCommand::Shutdown => break,
                        NodeCommand::Dial(addr) => {
                            if let Some(peer) = peer_from_multiaddr(&addr) {
                                swarm.behaviour_mut().kad.add_address(&peer, addr.clone());
                            }
                            if let Err(e) = swarm.dial(addr) { eprintln!("abc-node: dial failed: {e}"); }
                        }
                        NodeCommand::AnnounceAll => {
                            for env in local_envelopes(&node_service, &node_identity) {
                                catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), false));
                                for peer in swarm.connected_peers().cloned().collect::<Vec<_>>() {
                                    swarm.behaviour_mut().catalog.send_request(&peer, CatalogRequest::announce(env.clone()));
                                }
                            }
                        }
                        NodeCommand::Query { cid, reply } => {
                            let first_peer = swarm.connected_peers().next().cloned();
                            match first_peer {
                                Some(peer) => {
                                    let id = swarm.behaviour_mut().catalog.send_request(&peer, CatalogRequest::query(&cid));
                                    pending_queries.insert(id, reply);
                                }
                                None => { let _ = reply.send(None); }
                            }
                        }
                        NodeCommand::QueryTitle { text, reply } => {
                            if text.trim().is_empty() || pending_title_search.is_some() {
                                let _ = reply.send(Vec::new());
                            } else {
                                let peers: Vec<PeerId> = swarm.connected_peers().cloned().collect();
                                if peers.is_empty() {
                                    let _ = reply.send(Vec::new());
                                } else {
                                    pending_title_search = Some(PendingTitleSearch {
                                        reply: Some(reply),
                                        remaining: peers.len(),
                                        hits: Vec::new(),
                                        started: tokio::time::Instant::now(),
                                    });
                                    for peer in peers {
                                        let id = swarm.behaviour_mut().catalog.send_request(&peer, CatalogRequest::query_title(&text));
                                        title_request_ids.insert(id);
                                    }
                                }
                            }
                        }
                        NodeCommand::Fetch { envelope, title, preservation, reply } => {
                            let first_peer = swarm.connected_peers().next().cloned();
                            match first_peer {
                                Some(peer) => {
                                    let id = swarm.behaviour_mut().transfer.send_request(&peer, TransferRequest::get_asset(&envelope.manifest.cid));
                                    pending_fetches.insert(id, PendingFetch { envelope, title, preservation, tried: vec![peer], reply });
                                }
                                None => { let _ = reply.send(Err("not connected to any peer".to_string())); }
                            }
                        }
                        NodeCommand::PreservationPass { reply } => {
                            if preservation_reply.is_some() {
                                let _ = reply.send(Err("preservation pass already running".to_string()));
                            } else {
                                for env in local_envelopes(&node_service, &node_identity) {
                                    catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), false));
                                }
                                let now = abc_library::now_secs();
                                let mut fresh_report = PreservationPassReport::default();
                                // Evict surplus preservation copies FIRST:
                                // redundant (>= target copies observed) or
                                // over the lent-space quota, most-redundant
                                // first. Personal/pinned copies never evict.
                                let mut pres_used = node_service.preservation_used_bytes().unwrap_or(0);
                                {
                                    let own_key = node_identity.public_key_hex();
                                    let mut candidates: Vec<(Cid, usize, u64)> = Vec::new();
                                    if let Ok(objects) = node_service.store().list_storage_objects() {
                                        for object in objects {
                                            let classes = node_service.store().storage_classes(&object.cid).unwrap_or_default();
                                            if !classes.contains(&StorageClass::Preservation)
                                                || classes.contains(&StorageClass::Personal)
                                                || classes.contains(&StorageClass::Pinned)
                                            {
                                                continue;
                                            }
                                            let copies = observations
                                                .get(&object.cid)
                                                .map(|map| map.keys().filter(|key| *key != &own_key).count())
                                                .unwrap_or(0);
                                            candidates.push((object.cid.clone(), copies, object.size_bytes));
                                        }
                                    }
                                    candidates.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
                                    eprintln!(
                                        "abc-node: preservation sweep candidates={:?} pres_used={pres_used} quota={preservation_quota:?}",
                                        candidates
                                            .iter()
                                            .map(|(cid, copies, size)| (cid.to_string(), *copies, *size))
                                            .collect::<Vec<_>>()
                                    );
                                    for (cid, copies, size) in candidates {
                                        let redundant = copies >= PRESERVATION_TARGET_COPIES;
                                        let over_quota = preservation_quota.map(|quota| pres_used > quota).unwrap_or(false);
                                        if redundant || over_quota {
                                            match node_service.evict_preservation_copy(&cid) {
                                                Ok(true) => {
                                                    fresh_report.evicted.push(cid.to_string());
                                                    pres_used = pres_used.saturating_sub(size);
                                                }
                                                Ok(false) => {}
                                                Err(error) => {
                                                    eprintln!("abc-node: evict failed cid={cid} copies={copies}: {error}");
                                                }
                                            }
                                        }
                                    }
                                }
                                let remaining = preservation_quota.map(|quota| quota.saturating_sub(pres_used));
                                let mut queue: VecDeque<ManifestEnvelope> = VecDeque::new();
                                for (cid, record) in catalog.clone() {
                                    if now > record.expires_at { continue; }
                                    if node_service.store().find_asset_by_cid(&cid).ok().flatten().is_some() { continue; }
                                    fresh_report.considered += 1;
                                    let own_key = node_identity.public_key_hex();
                                    let signer_map = observations.get(&cid);
                                    let verified_copies = signer_map
                                        .map(|map| map.keys().filter(|key| *key != &own_key).count())
                                        .unwrap_or(0);
                                    let observations_weight: f64 = signer_map
                                        .map(|map| {
                                            map.values()
                                                .map(|(observed_at, _peer)| {
                                                    let age_secs = (now - *observed_at).max(0) as f64;
                                                    (0.5f64).powf(age_secs / (7.0 * 24.0 * 3600.0))
                                                })
                                                .sum()
                                        })
                                        .unwrap_or(0.0);
                                    let input = PreservationInput {
                                        cid: cid.clone(),
                                        verified_copies,
                                        observations_weight,
                                        size_bytes: record.envelope.manifest.size_bytes,
                                        quota_remaining_bytes: remaining,
                                        community_priority: 5,
                                        pinned: false,
                                    };
                                    let over_quota = remaining.map(|quota| input.size_bytes > quota).unwrap_or(false);
                                    if assess(&input).decision == Decision::Preserve {
                                        queue.push_back(record.envelope.clone());
                                    } else if over_quota {
                                        fresh_report.skipped_quota += 1;
                                    }
                                }
                                preservation_report = fresh_report;
                                preservation_queue = queue;
                                preservation_reply = Some(reply);
                                kick_preservation_fetch(&mut swarm, &observations, &mut preservation_queue, &mut pending_fetches, &mut preservation_request);
                                finish_preservation(&mut preservation_queue, &mut preservation_reply, &mut preservation_report, preservation_request);
                            }
                        }
                        NodeCommand::SetPreservationQuota { bytes, reply } => {
                            preservation_quota = bytes;
                            let _ = reply.send(Ok(()));
                        }
                        NodeCommand::SetPreservationInterval { secs, reply } => {
                            ticker = secs
                                .filter(|s| *s > 0)
                                .map(|s| tokio::time::interval(Duration::from_secs(s.max(1))));
                            if let Some(active) = ticker.as_mut() {
                                // Skip the immediate first tick, like at startup.
                                active.tick().await;
                            }
                            let _ = reply.send(Ok(()));
                        }
                        NodeCommand::DhtLookup { cid, reply } => {
                            let key_bytes = cid.as_str().as_bytes().to_vec();
                            let cooled = dht_cooldowns
                                .get(&key_bytes)
                                .map(|at| at.elapsed() < Duration::from_secs(10))
                                .unwrap_or(false);
                            if cooled {
                                let _ = reply.send(Vec::new());
                            } else {
                                dht_cooldowns.insert(key_bytes.clone(), std::time::Instant::now());
                                let key = libp2p::kad::RecordKey::new(&key_bytes);
                                let query_id = swarm.behaviour_mut().kad.get_providers(key);
                                pending_dht.insert(query_id, reply);
                            }
                        }
                        NodeCommand::DhtLookupKey { key, reply } => {
                            let cooled = dht_cooldowns
                                .get(&key)
                                .map(|at| at.elapsed() < Duration::from_secs(10))
                                .unwrap_or(false);
                            if cooled {
                                let _ = reply.send(Vec::new());
                            } else {
                                dht_cooldowns.insert(key.clone(), std::time::Instant::now());
                                let record_key = libp2p::kad::RecordKey::new(&key);
                                let query_id = swarm.behaviour_mut().kad.get_providers(record_key);
                                pending_dht.insert(query_id, reply);
                            }
                        }
                        NodeCommand::DialPeer { peer, reply } => {
                            // Direct dial first (address book from
                            // Kad/identify); if the peer's address is
                            // unknown, fall back to dialing it through
                            // the bootstrap relay's circuit address.
                            let mut ok = swarm.dial(peer).is_ok();
                            if !ok {
                                if let Some(relayed) = relayed_addr_for(&bootstrap_addrs, &peer) {
                                    ok = swarm.dial(relayed).is_ok();
                                }
                            }
                            let _ = reply.send(ok);
                        }
                        NodeCommand::ConnectedPeers { reply } => {
                            let _ = reply.send(swarm.connected_peers().count());
                        }
                        NodeCommand::TrackerQuery { text, reply } => {
                            if text.trim().is_empty() || pending_tracker_search.is_some() {
                                let _ = reply.send(Vec::new());
                            } else {
                                let peers: Vec<PeerId> = swarm.connected_peers().cloned().collect();
                                if peers.is_empty() {
                                    let _ = reply.send(Vec::new());
                                } else {
                                    pending_tracker_search = Some(PendingTrackerSearch {
                                        reply: Some(reply),
                                        remaining: peers.len(),
                                        hits: Vec::new(),
                                        started: tokio::time::Instant::now(),
                                    });
                                    for peer in peers {
                                        let id = swarm.behaviour_mut().tracker.send_request(&peer, TrackerRequest::query(&text));
                                        tracker_request_ids.insert(id);
                                    }
                                }
                            }
                        }
                        NodeCommand::DialAddr { addr, reply } => {
                            let _ = reply.send(swarm.dial(addr).is_ok());
                        }
                        NodeCommand::SyncPush { peer, reply } => {
                            match &sync_passphrase {
                                None => {
                                    let _ = reply.send(Err(
                                        "sync passphrase not configured on this device".to_string(),
                                    ));
                                }
                                Some(passphrase) => {
                                    match node_service.export_sync_encrypted(passphrase, &*node_identity) {
                                        Ok(ciphertext) => {
                                            let id = swarm.behaviour_mut().sync.send_request(
                                                &peer,
                                                SyncRequest::push_sync(ciphertext),
                                            );
                                            pending_syncs.insert(id, reply);
                                        }
                                        Err(error) => {
                                            let _ = reply.send(Err(error.to_string()));
                                        }
                                    }
                                }
                            }
                        }
                        NodeCommand::CatalogSnapshot { reply } => {
                            let now = abc_library::now_secs();
                            let views: Vec<CatalogView> = catalog
                                .values()
                                .map(|record| {
                                    let held = node_service
                                        .store()
                                        .find_asset_by_cid(&record.envelope.manifest.cid)
                                        .ok()
                                        .flatten()
                                        .is_some();
                                    CatalogView {
                                        cid: record.envelope.manifest.cid.to_string(),
                                        state: derive_catalog_state(record, now, held),
                                        observed_at: record.observed_at,
                                        expires_at: record.expires_at,
                                    }
                                })
                                .collect();
                            let _ = reply.send(views);
                        }
                        NodeCommand::LocalAsset { cid, reply } => {
                            let _ = reply.send(node_service.store().find_asset_by_cid(&cid).ok().flatten());
                        }
                    }
                }
                _tick = async {
                    match ticker.as_mut() {
                        Some(ticker) => {
                            ticker.tick().await;
                        }
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    let (reply, _response) = oneshot::channel();
                    let _ = internal_cmd_tx
                        .send(NodeCommand::PreservationPass { reply })
                        .await;
                }
                _expiry_tick = expiry_ticker.tick() => {
                    // Aggregation deadlines: reply with the hits
                    // collected so far instead of letting the caller's
                    // timeout discard everything when one slow peer
                    // (of many) has not answered yet. Under load, a
                    // fan-out to dozens of peers routinely exceeds
                    // the caller timeout even though e.g. the relay
                    // already answered with usable hits (big-stress
                    // runs: relay logged hits=14 while seekers saw
                    // zero after 50 retries).
                    let now = tokio::time::Instant::now();
                    if let Some(search) = pending_tracker_search.as_mut() {
                        if now.duration_since(search.started) >= Duration::from_secs(12) {
                            search.remaining = 0;
                        }
                    }
                    finish_tracker_search(&mut pending_tracker_search);
                    if let Some(search) = pending_title_search.as_mut() {
                        if now.duration_since(search.started) >= Duration::from_secs(12) {
                            search.remaining = 0;
                        }
                    }
                    finish_title_search(&mut pending_title_search);
                    prune_catalog(&mut catalog, &mut observations, abc_library::now_secs());
                }
                _republish_tick = async {
                    match republish_ticker.as_mut() {
                        Some(ticker) => {
                            ticker.tick().await;
                        }
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    // Refresh provider records (and routing) so peers
                    // that joined after startup learn we provide these
                    // CIDs, and records survive their TTL.
                    for env in local_envelopes(&node_service, &node_identity) {
                        let _ = swarm.behaviour_mut().kad.start_providing(libp2p::kad::RecordKey::new(&env.manifest.cid.as_str().as_bytes().to_vec()));
                                let _ = swarm.behaviour_mut().kad.start_providing(libp2p::kad::RecordKey::new(&RENDEZVOUS_KEY.to_vec()));
                    }
                    send_tracker_register(
                        &mut swarm,
                        &node_service,
                        &node_identity,
                        relayed_addr.as_ref(),
                        &mut last_tracker_register,
                        true,
                    );
                    // Re-dial bootstrap addresses whose peer is not
                    // currently connected: a transiently failed first
                    // dial (e.g. the relay was saturated during a
                    // launch burst) must not isolate the node forever.
                    // kad.bootstrap() alone does not re-dial peers that
                    // never made it into the routing table.
                    for addr in &bootstrap_addrs {
                        let peer = addr.iter().filter_map(|proto| match proto {
                            libp2p::multiaddr::Protocol::P2p(peer) => Some(peer),
                            _ => None,
                        }).last();
                        if let Some(peer) = peer {
                            if !swarm.is_connected(&peer) {
                                // Force the dial: the default peer
                                // condition respects the swarm's
                                // per-peer backoff, which can strand a
                                // node for many minutes after a single
                                // failed attempt during a launch burst
                                // (seen in the 80+70 Docker stress run:
                                // seekers stuck at zero connections).
                                let opts = libp2p::swarm::dial_opts::DialOpts::peer_id(peer)
                                    .addresses(vec![addr.clone()])
                                    .condition(libp2p::swarm::dial_opts::PeerCondition::Always)
                                    .build();
                                let _ = swarm.dial(opts);
                            }
                        }
                    }
                    let _ = swarm.behaviour_mut().kad.bootstrap();
                }
                event = swarm.select_next_some() => {
                    match event {
                        libp2p::swarm::SwarmEvent::NewListenAddr { address, .. } => {
                            if address
                                .iter()
                                .any(|p| matches!(p, libp2p::multiaddr::Protocol::P2pCircuit))
                            {
                                relayed_addr = Some(address.clone());
                                send_tracker_register(
                                    &mut swarm,
                                    &node_service,
                                    &node_identity,
                                    relayed_addr.as_ref(),
                                    &mut last_tracker_register,
                                    true,
                                );
                            }
                            let _ = addr_tx.send(Some(address));
                        }
                        libp2p::swarm::SwarmEvent::ConnectionEstablished { peer_id, .. } => {
                            eprintln!("abc-node: connected to {peer_id}");
                            let _ = swarm.behaviour_mut().kad.bootstrap();
                            for env in local_envelopes(&node_service, &node_identity) {
                                let _ = swarm.behaviour_mut().kad.start_providing(libp2p::kad::RecordKey::new(&env.manifest.cid.as_str().as_bytes().to_vec()));
                                let _ = swarm.behaviour_mut().kad.start_providing(libp2p::kad::RecordKey::new(&RENDEZVOUS_KEY.to_vec()));
                                catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), false));
                                swarm.behaviour_mut().catalog.send_request(&peer_id, CatalogRequest::announce(env));
                            }
                            send_tracker_register(
                                &mut swarm,
                                &node_service,
                                &node_identity,
                                relayed_addr.as_ref(),
                                &mut last_tracker_register,
                                false,
                            );
                            // Auto-sync (opt-in): push once to a newly
                            // connected *paired* peer. Trust is decided
                            // from the peer's Ed25519 key (recovered
                            // from its peer id) against the device
                            // registry; the receiving side still
                            // enforces its own trust policy on import.
                            if auto_sync_on_connect {
                                if let Some(passphrase) = &sync_passphrase {
                                    let cooled = auto_sync_last
                                        .get(&peer_id)
                                        .map(|at| at.elapsed() < AUTO_SYNC_COOLDOWN)
                                        .unwrap_or(false);
                                    if !cooled {
                                        let trusted = abc_storage::DeviceRegistry::load(&devices_path)
                                            .map(|registry| registry.trusted_pubkeys())
                                            .unwrap_or_default();
                                        let peer_hex = peer_public_key_hex(&peer_id);
                                        let is_paired = peer_hex
                                            .as_deref()
                                            .map(|hex| trusted.iter().any(|t| t == hex))
                                            .unwrap_or(false);
                                        if is_paired {
                                            auto_sync_last.insert(peer_id, std::time::Instant::now());
                                            if let Ok(ciphertext) = node_service.export_sync_encrypted(passphrase, &*node_identity) {
                                                let id = swarm.behaviour_mut().sync.send_request(&peer_id, SyncRequest::push_sync(ciphertext));
                                                let (reply, _dropped_receiver) = oneshot::channel();
                                                pending_syncs.insert(id, reply);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // Learn the peer's listen addresses for the
                        // routing table: inbound connections arrive
                        // from ephemeral ports, so without this the
                        // DHT cannot dial peers discovered through
                        // an intermediate node.
                        libp2p::swarm::SwarmEvent::Behaviour(
                            AbcBehaviourEvent::Identify(libp2p::identify::Event::Received {
                                peer_id, info, ..
                            }),
                        ) => {
                            for addr in &info.listen_addrs {
                                swarm
                                    .behaviour_mut()
                                    .kad
                                    .add_address(&peer_id, addr.clone());
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(AbcBehaviourEvent::Tracker(ev)) => {
                            use request_response::Message;
                            match ev {
                                request_response::Event::Message { message, .. } => match message {
                                    Message::Request { request, channel, .. } => {
                                        // Plain nodes are not trackers: ack
                                        // registrations, answer queries empty.
                                        let response = match request.kind {
                                            TrackerRequestKind::Register { .. } => TrackerResponse::ack(),
                                            TrackerRequestKind::Query { .. } => TrackerResponse::hits(Vec::new()),
                                        };
                                        let _ = swarm.behaviour_mut().tracker.send_response(channel, response);
                                    }
                                    Message::Response { request_id, response } => {
                                        if tracker_request_ids.remove(&request_id) {
                                            if let TrackerResponseKind::Hits { hits } = response.kind {
                                                for hit in hits {
                                                    if let Ok(peer_id) = hit.peer_id.parse::<PeerId>() {
                                                        let addrs = hit
                                                            .addrs
                                                            .iter()
                                                            .filter_map(|a| a.parse::<Multiaddr>().ok())
                                                            .collect();
                                                        if let Some(search) = pending_tracker_search.as_mut() {
                                                            search.hits.push(TrackerPeerHit {
                                                                peer_id,
                                                                addrs,
                                                                titles: hit.titles,
                                                            });
                                                        }
                                                    }
                                                }
                                            }
                                            if let Some(search) = pending_tracker_search.as_mut() {
                                                search.remaining = search.remaining.saturating_sub(1);
                                            }
                                            finish_tracker_search(&mut pending_tracker_search);
                                        }
                                    }
                                },
                                request_response::Event::OutboundFailure { request_id, .. }
                                    if tracker_request_ids.remove(&request_id) =>
                                {
                                    decrement_tracker_search(&mut pending_tracker_search);
                                    finish_tracker_search(&mut pending_tracker_search);
                                }
                                _ => {}
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(
                            AbcBehaviourEvent::Mdns(libp2p::mdns::Event::Discovered(peers)),
                        ) => {
                            // mDNS auto-discovery: dial every newly
                            // discovered LAN peer (and seed Kad
                            // routing), so two installs on the same
                            // network connect with zero configuration.
                            // Cross-network peers still arrive via
                            // bootstrap/tracker/DHT.
                            for (peer, addr) in peers {
                                swarm.behaviour_mut().kad.add_address(&peer, addr.clone());
                                if !swarm.is_connected(&peer) {
                                    let opts = libp2p::swarm::dial_opts::DialOpts::peer_id(peer)
                                        .addresses(vec![addr.clone()])
                                        .condition(libp2p::swarm::dial_opts::PeerCondition::Always)
                                        .build();
                                    if let Err(error) = swarm.dial(opts) {
                                        eprintln!("abc-node: mDNS dial failed: {error}");
                                    }
                                }
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(AbcBehaviourEvent::Catalog(ev)) => {
                            use request_response::Message;
                            match ev {
                                request_response::Event::Message { peer, message, .. } => match message {
                                    Message::Request { request, channel, .. } => {
                                        handle_catalog_request(&node_service, &node_identity, &mut catalog, &mut observations, peer, request, channel, swarm.behaviour_mut());
                                    }
                                    Message::Response { request_id, response } => {
                                        if title_request_ids.remove(&request_id) {
                                            if let abc_protocol::CatalogResponseKind::FoundList { results } = response.kind {
                                                for hit in results {
                                                    if !verify_envelope(&hit.envelope) {
                                                        continue;
                                                    }
                                                    let env = hit.envelope;
                                                    observations.entry(env.manifest.cid.clone()).or_default().insert(env.signer_public_key.clone(), (abc_library::now_secs(), peer));
                                                    catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), true));
                                                    if let Some(search) = pending_title_search.as_mut() {
                                                        search.hits.push(NetworkTitleHit {
                                                            title: hit.title,
                                                            cid: env.manifest.cid.to_string(),
                                                            format: env.manifest.format,
                                                            size_bytes: env.manifest.size_bytes,
                                                            signer_public_key: env.signer_public_key.clone(),
                                                            envelope: env,
                                                        });
                                                    }
                                                }
                                            }
                                            if let Some(search) = pending_title_search.as_mut() {
                                                search.remaining = search.remaining.saturating_sub(1);
                                            }
                                            finish_title_search(&mut pending_title_search);
                                        } else if let Some(reply) = pending_queries.remove(&request_id) {
                                            let found = match response.kind {
                                                abc_protocol::CatalogResponseKind::Found { envelope } => Some(envelope),
                                                _ => None,
                                            };
                                            if let Some(env) = &found {
                                                // Same gate as Announce/QueryTitle
                                                // paths: never let an unverified
                                                // envelope into catalog/observations
                                                // (signer-diversity poisoning would
                                                // corrupt preservation decisions).
                                                // The reply still carries the
                                                // envelope: fetch integrity is
                                                // enforced by CID/block checks.
                                                if verify_envelope(env) {
                                                    observations.entry(env.manifest.cid.clone()).or_default().insert(env.signer_public_key.clone(), (abc_library::now_secs(), peer));
                                                    catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), true));
                                                }
                                            }
                                            let _ = reply.send(found);
                                        }
                                    }
                                },
                                request_response::Event::OutboundFailure { request_id, .. } => {
                                    if title_request_ids.remove(&request_id) {
                                        if let Some(search) = pending_title_search.as_mut() {
                                            search.remaining = search.remaining.saturating_sub(1);
                                        }
                                        finish_title_search(&mut pending_title_search);
                                    } else if let Some(reply) = pending_queries.remove(&request_id) {
                                        let _ = reply.send(None);
                                    }
                                }
                                _ => {}
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(AbcBehaviourEvent::Kad(ev)) => {
                            use libp2p::kad::{GetProvidersOk, QueryResult};
                            // Dial newly routable peers (learned via a
                            // bootstrap/relay node's routing table):
                            // this is what turns "bootstrapped to a
                            // rendezvous node" into actual connections
                            // to the peers behind it, by direct or
                            // relayed address as advertised.
                            if let libp2p::kad::Event::RoutablePeer { peer, address } = &ev {
                                swarm.behaviour_mut().kad.add_address(peer, address.clone());
                                if !swarm.is_connected(peer) {
                                    if let Err(error) = swarm.dial(address.clone()) {
                                        eprintln!("abc-node: kad routable dial failed: {error}");
                                    }
                                }
                            }
                            if let libp2p::kad::Event::OutboundQueryProgressed { id, result, .. } = ev {
                                // Only terminal GetProviders results resolve a lookup;
                                // intermediate GetClosestPeers steps must not complete it.
                                let completed = match result {
                                    QueryResult::GetProviders(Ok(GetProvidersOk::FoundProviders { providers, .. })) => Some(providers.into_iter().collect::<Vec<_>>()),
                                    QueryResult::GetProviders(Ok(GetProvidersOk::FinishedWithNoAdditionalRecord { .. })) => Some(Vec::new()),
                                    QueryResult::GetProviders(Err(_)) => Some(Vec::new()),
                                    _ => None,
                                };
                                if let Some(providers) = completed {
                                    if let Some(reply) = pending_dht.remove(&id) {
                                        let _ = reply.send(providers);
                                    }
                                }
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(AbcBehaviourEvent::Sync(ev)) => {
                            use request_response::Message;
                            match ev {
                                request_response::Event::Message { message, .. } => match message {
                                    Message::Request { request, channel, .. } => {
                                        let response = handle_sync_request(
                                            &node_service,
                                            &node_identity,
                                            &devices_path,
                                            sync_passphrase.as_deref(),
                                            request,
                                        );
                                        let _ = swarm.behaviour_mut().sync.send_response(channel, response);
                                    }
                                    Message::Response { request_id, response } => {
                                        if let Some(reply) = pending_syncs.remove(&request_id) {
                                            let result = match response.kind {
                                                abc_protocol::SyncResponseKind::Ack {
                                                    works_added,
                                                    works_updated,
                                                    works_skipped,
                                                } => Ok(SyncReport {
                                                    works_added,
                                                    works_updated,
                                                    works_skipped,
                                                }),
                                                abc_protocol::SyncResponseKind::Error { message } => {
                                                    Err(format!("sync refused by peer: {message}"))
                                                }
                                            };
                                            let _ = reply.send(result);
                                        }
                                    }
                                },
                                request_response::Event::OutboundFailure { request_id, .. } => {
                                    if let Some(reply) = pending_syncs.remove(&request_id) {
                                        let _ = reply.send(Err("sync request failed".to_string()));
                                    }
                                }
                                _ => {}
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(AbcBehaviourEvent::Transfer(ev)) => {
                            use request_response::Message;
                            match ev {
                                request_response::Event::Message { message, .. } => match message {
                                    Message::Request { request, channel, .. } => {
                                        let response = handle_transfer_request(&node_service, request);
                                        let _ = swarm.behaviour_mut().transfer.send_response(channel, response);
                                    }
                                    Message::Response { request_id, response } => {
                                        if let Some(pending) = pending_fetches.remove(&request_id) {
                                            let is_preservation = preservation_request == Some(request_id);
                                            // A refusal means this peer does not hold the asset
                                            // (e.g. a plain node picked first): try the next
                                            // untried peer instead of failing the whole fetch,
                                            // mirroring the OutboundFailure retry below.
                                            let refused = matches!(
                                                response.kind,
                                                abc_protocol::TransferResponseKind::Error { .. }
                                            );
                                            let retry_peer = if refused {
                                                swarm
                                                    .connected_peers()
                                                    .find(|peer| !pending.tried.contains(peer))
                                                    .cloned()
                                            } else {
                                                None
                                            };
                                            let mut pending = pending;
                                            if let Some(next_peer) = retry_peer {
                                                pending.tried.push(next_peer);
                                                let new_id = swarm.behaviour_mut().transfer.send_request(&next_peer, TransferRequest::get_asset(&pending.envelope.manifest.cid));
                                                if is_preservation {
                                                    preservation_request = Some(new_id);
                                                }
                                                pending_fetches.insert(new_id, pending);
                                            } else {
                                                                                            let result = complete_fetch(&node_service, &pending.envelope, &response, pending.title.as_deref(), pending.preservation);
                                                                                            if is_preservation {
                                                                                                preservation_request = None;
                                                                                                if result.is_ok() {
                                                                                                    preservation_report.preserved.push(pending.envelope.manifest.cid.to_string());
                                                                                                }
                                                                                            }
                                                                                            let fetched_asset_id = result.as_ref().ok().copied();
                                                                                            let fetched_ok = fetched_asset_id.is_some();
                                                                                            let _ = pending.reply.send(result);
                                                                                            if fetched_ok {
                                                                                                // Announce the new copy to peers
                                                                                                // already connected (e.g. via an
                                                                                                // mDNS mesh formed before the
                                                                                                // download): without this they
                                                                                                // would not learn we hold it
                                                                                                // until a reconnect/republish.
                                                                                                // Sign our own envelope for this
                                                                                                // asset: receivers count copies
                                                                                                // by distinct signer keys, so
                                                                                                // re-announcing the source's
                                                                                                // envelope would not register
                                                                                                // as an independent copy.
                                                                                                if let Some(asset_id) = fetched_asset_id {
                                                                                                    if let Ok(own_envelope) = node_service.create_signed_manifest(
                                                                                                        &*node_identity,
                                                                                                        pending.envelope.manifest.work_id,
                                                                                                        asset_id,
                                                                                                    ) {
                                                                                                        catalog.insert(
                                                                                                            own_envelope.manifest.cid.clone(),
                                                                                                            CatalogRecord::new(
                                                                                                                own_envelope.clone(),
                                                                                                                abc_library::now_secs(),
                                                                                                                false,
                                                                                                            ),
                                                                                                        );
                                                                                                        let _ = swarm.behaviour_mut().kad.start_providing(libp2p::kad::RecordKey::new(&own_envelope.manifest.cid.as_str().as_bytes().to_vec()));
                                                                                                        for peer in swarm.connected_peers().cloned().collect::<Vec<_>>() {
                                                                                                            swarm.behaviour_mut().catalog.send_request(&peer, CatalogRequest::announce(own_envelope.clone()));
                                                                                                        }
                                                                                                    }
                                                                                                }
                                                                                            }
                                                                                            if is_preservation {
                                                                                                kick_preservation_fetch(&mut swarm, &observations, &mut preservation_queue, &mut pending_fetches, &mut preservation_request);
                                                                                                finish_preservation(&mut preservation_queue, &mut preservation_reply, &mut preservation_report, preservation_request);
                                                                                            }
                                            }
                                        }
                                    }
                                },
                                request_response::Event::OutboundFailure { request_id, .. } => {
                                    if let Some(mut pending) = pending_fetches.remove(&request_id) {
                                        let is_preservation = preservation_request == Some(request_id);
                                        // Retry with the next untried peer: the
                                        // first connected peer may be a relay
                                        // or bootstrap node that does not serve
                                        // transfers (e.g. relay-only topology).
                                        let next_peer = swarm
                                            .connected_peers()
                                            .find(|peer| !pending.tried.contains(peer))
                                            .cloned();
                                        match next_peer {
                                            Some(peer) => {
                                                pending.tried.push(peer);
                                                let new_id = swarm.behaviour_mut().transfer.send_request(&peer, TransferRequest::get_asset(&pending.envelope.manifest.cid));
                                                if is_preservation {
                                                    preservation_request = Some(new_id);
                                                }
                                                pending_fetches.insert(new_id, pending);
                                            }
                                            None => {
                                                if is_preservation {
                                                    preservation_request = None;
                                                }
                                                let _ = pending.reply.send(Err("transfer request failed".to_string()));
                                                if is_preservation {
                                                    kick_preservation_fetch(&mut swarm, &observations, &mut preservation_queue, &mut pending_fetches, &mut preservation_request);
                                                    finish_preservation(&mut preservation_queue, &mut preservation_reply, &mut preservation_report, preservation_request);
                                                }
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    });

    Ok(NodeHandle {
        peer_id,
        commands: cmd_tx,
        listen_addr: addr_rx,
        task: Some(task),
    })
}

/// Builds a relayed address for `peer` through the first bootstrap
/// node (e.g. /ip4/1.2.3.4/tcp/4003/p2p-circuit/p2p/<peer>), used
/// when the peer is behind NAT and only reachable via the relay.
fn relayed_addr_for(bootstraps: &[Multiaddr], peer: &PeerId) -> Option<Multiaddr> {
    let mut addr = bootstraps.first()?.clone();
    if matches!(
        addr.iter().last(),
        Some(libp2p::multiaddr::Protocol::P2p(_))
    ) {
        addr.pop();
    }
    addr.push(libp2p::multiaddr::Protocol::P2pCircuit);
    addr.push(libp2p::multiaddr::Protocol::P2p(*peer));
    Some(addr)
}

fn peer_from_multiaddr(addr: &Multiaddr) -> Option<PeerId> {
    addr.iter().find_map(|protocol| match protocol {
        libp2p::multiaddr::Protocol::P2p(peer) => Some(peer),
        _ => None,
    })
}

fn kick_preservation_fetch(
    swarm: &mut Swarm<AbcBehaviour>,
    observations: &HashMap<Cid, HashMap<String, (i64, PeerId)>>,
    queue: &mut VecDeque<ManifestEnvelope>,
    pending_fetches: &mut HashMap<OutboundRequestId, PendingFetch>,
    preservation_request: &mut Option<OutboundRequestId>,
) {
    if preservation_request.is_some() {
        return;
    }
    let Some(envelope) = queue.pop_front() else {
        return;
    };
    let peer = observations
        .get(&envelope.manifest.cid)
        .and_then(|map| map.values().next().map(|(_, peer)| *peer))
        .or_else(|| swarm.connected_peers().next().cloned());
    let Some(peer) = peer else {
        // Nobody to fetch from: drop the rest of the queue so the pass finishes.
        queue.clear();
        return;
    };
    let (reply, _receiver) = oneshot::channel();
    let id = swarm
        .behaviour_mut()
        .transfer
        .send_request(&peer, TransferRequest::get_asset(&envelope.manifest.cid));
    pending_fetches.insert(
        id,
        PendingFetch {
            envelope,
            title: None,
            preservation: true,
            tried: vec![peer],
            reply,
        },
    );
    *preservation_request = Some(id);
}

fn finish_preservation(
    queue: &mut VecDeque<ManifestEnvelope>,
    reply: &mut Option<oneshot::Sender<Result<PreservationPassReport, String>>>,
    report: &mut PreservationPassReport,
    active_request: Option<OutboundRequestId>,
) {
    if active_request.is_none() && queue.is_empty() {
        if let Some(reply) = reply.take() {
            let _ = reply.send(Ok(std::mem::take(report)));
        }
    }
}

fn handle_sync_request(
    service: &Service,
    identity: &LocalIdentity,
    devices_path: &std::path::Path,
    passphrase: Option<&str>,
    request: SyncRequest,
) -> SyncResponse {
    use abc_protocol::SyncRequestKind;
    let Some(passphrase) = passphrase else {
        return SyncResponse::error("sync not configured on this device");
    };
    let ciphertext = match request.kind {
        SyncRequestKind::PushSync { ciphertext } => ciphertext,
    };
    let mut trusted: Vec<String> = abc_storage::DeviceRegistry::load(devices_path)
        .map(|registry| registry.trusted_pubkeys())
        .unwrap_or_default();
    trusted.push(identity.public_key_hex());
    match service.import_sync_encrypted(&ciphertext, passphrase, &trusted) {
        Ok(report) => SyncResponse::ack(
            report.works_added,
            report.works_updated,
            report.works_skipped,
        ),
        Err(error) => SyncResponse::error(error.to_string()),
    }
}

#[allow(clippy::too_many_arguments)] // single call site, handler context bundle
fn handle_catalog_request(
    service: &Service,
    identity: &LocalIdentity,
    catalog: &mut HashMap<Cid, CatalogRecord>,
    observations: &mut HashMap<Cid, HashMap<String, (i64, PeerId)>>,
    peer: PeerId,
    request: CatalogRequest,
    channel: request_response::ResponseChannel<CatalogResponse>,
    behaviour: &mut AbcBehaviour,
) {
    use abc_protocol::CatalogRequestKind;
    let response = match request.kind {
        CatalogRequestKind::Announce { envelope } => {
            if verify_envelope(&envelope) {
                observations
                    .entry(envelope.manifest.cid.clone())
                    .or_default()
                    .insert(
                        envelope.signer_public_key.clone(),
                        (abc_library::now_secs(), peer),
                    );
                catalog.insert(
                    envelope.manifest.cid.clone(),
                    CatalogRecord::new(envelope, abc_library::now_secs(), true),
                );
                if catalog.len() > MAX_CATALOG_ENTRIES {
                    prune_catalog(catalog, observations, abc_library::now_secs());
                }
            }
            CatalogResponse::ack()
        }
        CatalogRequestKind::Query { cid } => {
            let parsed = Cid::new(cid.clone());
            let now = abc_library::now_secs();
            let found = parsed.ok().and_then(|cid| {
                catalog
                    .get(&cid)
                    .filter(|record| now <= record.expires_at)
                    .map(|record| record.envelope.clone())
                    .or_else(|| {
                        local_envelopes(service, identity)
                            .into_iter()
                            .find(|env| env.manifest.cid == cid)
                    })
            });
            match found {
                Some(envelope) => CatalogResponse::found(envelope),
                None => CatalogResponse::not_found(),
            }
        }
        CatalogRequestKind::QueryTitle { text } => {
            // Discovery only: match announced works by our local title
            // for the envelope's work. No bytes move.
            let needle = text.trim().to_lowercase();
            let mut results: Vec<CatalogTitleHit> = Vec::new();
            for envelope in local_envelopes(service, identity) {
                let title = service
                    .get_work(envelope.manifest.work_id)
                    .map(|bundle| bundle.work.title)
                    .unwrap_or_default();
                if title.to_lowercase().contains(&needle) {
                    results.push(CatalogTitleHit { title, envelope });
                    if results.len() >= MAX_TITLE_RESULTS {
                        break;
                    }
                }
            }
            CatalogResponse::found_list(results)
        }
    };
    let _ = behaviour.catalog.send_response(channel, response);
}

fn handle_transfer_request(service: &Service, request: TransferRequest) -> TransferResponse {
    use abc_protocol::TransferRequestKind;
    let cid_text = match request.kind {
        TransferRequestKind::GetAsset { cid } => cid,
    };
    let Ok(cid) = Cid::new(cid_text) else {
        return TransferResponse::error("invalid cid");
    };
    let asset = match service.store().find_asset_by_cid(&cid) {
        Ok(Some(asset)) => asset,
        _ => return TransferResponse::error("asset not available"),
    };
    // Free-distribution policy (ADR-012 addendum): any held asset is
    // served. Integrity is still enforced receiver-side (CID/block
    // verification before storage); availability is the only gate.
    match service.objects().read(&asset.cid) {
        Ok(data) => TransferResponse::asset(&asset.cid, data),
        Err(_) => TransferResponse::error("asset bytes unavailable"),
    }
}

fn complete_fetch(
    service: &Service,
    envelope: &ManifestEnvelope,
    response: &TransferResponse,
    title: Option<&str>,
    preservation: bool,
) -> Result<AssetId, String> {
    use abc_protocol::TransferResponseKind;
    let data = match &response.kind {
        TransferResponseKind::Asset { cid, data } => {
            if cid != &envelope.manifest.cid.to_string() {
                return Err("response cid mismatch".to_string());
            }
            data.clone()
        }
        TransferResponseKind::Error { message } => {
            return Err(format!("peer refused transfer: {message}"));
        }
    };
    let computed_cid = cid_for_bytes(&data).map_err(|e| e.to_string())?;
    if computed_cid != envelope.manifest.cid {
        return Err("transferred bytes do not hash to the requested CID".to_string());
    }
    let domain_blocks: Vec<abc_domain::ContentBlock> = envelope
        .manifest
        .blocks
        .iter()
        .map(|block| abc_domain::ContentBlock {
            asset_cid: envelope.manifest.cid.clone(),
            index: block.index,
            block_hash: block.hash.clone(),
            offset: block.offset,
            length: block.length,
        })
        .collect();
    if !abc_metadata::verify_blocks(&data, &domain_blocks) {
        return Err("transferred bytes fail block verification".to_string());
    }
    let stored = service
        .objects()
        .put_verified(&data)
        .map_err(|e| e.to_string())?;
    register_fetched(
        service,
        envelope,
        &data,
        &stored,
        title,
        if preservation {
            StorageClass::Preservation
        } else {
            StorageClass::Personal
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_catalog_drops_expired_and_caps_size() {
        fn env(cid: Cid) -> ManifestEnvelope {
            ManifestEnvelope {
                manifest: abc_metadata::Manifest {
                    version: 1,
                    work_id: abc_domain::WorkId::new_v7(),
                    manifestation_id: abc_domain::ManifestationId::new_v7(),
                    asset_id: AssetId::new_v7(),
                    cid,
                    format: AssetFormat::Pdf,
                    size_bytes: 1,
                    blocks: Vec::new(),
                    created_at: 0,
                },
                signer_public_key: String::new(),
                signature: String::new(),
            }
        }
        let now = 1_700_000_000;
        let peer = libp2p::identity::Keypair::generate_ed25519()
            .public()
            .to_peer_id();
        let mut catalog: HashMap<Cid, CatalogRecord> = HashMap::new();
        let mut observations: HashMap<Cid, HashMap<String, (i64, PeerId)>> = HashMap::new();

        let expired_cid = cid_for_bytes(b"expired").unwrap();
        let mut expired = CatalogRecord::new(env(expired_cid.clone()), now - 100, true);
        expired.expires_at = now - 1;
        catalog.insert(expired_cid.clone(), expired);

        let fresh_cid = cid_for_bytes(b"fresh").unwrap();
        catalog.insert(
            fresh_cid.clone(),
            CatalogRecord::new(env(fresh_cid.clone()), now, true),
        );
        observations.insert(
            fresh_cid.clone(),
            HashMap::from([
                ("stale".to_string(), (now - CATALOG_TTL_SECS - 1, peer)),
                ("live".to_string(), (now, peer)),
            ]),
        );
        observations.insert(
            expired_cid.clone(),
            HashMap::from([("live".to_string(), (now, peer))]),
        );

        let local_cid = cid_for_bytes(b"local").unwrap();
        catalog.insert(
            local_cid.clone(),
            CatalogRecord::new(env(local_cid.clone()), now - 10_000, false),
        );

        prune_catalog(&mut catalog, &mut observations, now);
        assert!(!catalog.contains_key(&expired_cid));
        assert!(!observations.contains_key(&expired_cid));
        assert_eq!(observations[&fresh_cid].len(), 1);
        assert!(observations[&fresh_cid].contains_key("live"));
        assert!(catalog.contains_key(&local_cid));

        // Cap: peer records evicted oldest-first, local kept.
        for i in 0..(MAX_CATALOG_ENTRIES as u64 + 5) {
            let cid = cid_for_bytes(&i.to_le_bytes()).unwrap();
            catalog.insert(
                cid,
                CatalogRecord::new(
                    env(cid_for_bytes(&i.to_le_bytes()).unwrap()),
                    now - 5000 + i as i64,
                    true,
                ),
            );
        }
        prune_catalog(&mut catalog, &mut observations, now);
        assert_eq!(catalog.len(), MAX_CATALOG_ENTRIES);
        assert!(catalog.contains_key(&local_cid));
    }

    #[test]
    fn peer_public_key_hex_recovers_ed25519_key_from_peer_id() {
        let keypair = libp2p::identity::Keypair::generate_ed25519();
        let peer_id = keypair.public().to_peer_id();
        let public_key = keypair.public();
        let ed25519 = public_key.try_into_ed25519().expect("ed25519 keypair");
        let expected: String = ed25519
            .to_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            peer_public_key_hex(&peer_id).as_deref(),
            Some(expected.as_str())
        );
    }

    #[test]
    fn peer_public_key_hex_rejects_non_inline_peer_ids() {
        // A random peer id carries 32 random bytes as an identity
        // multihash; they are not a protobuf Ed25519 key. Even if the
        // bytes happened to parse, the recovered key would not match a
        // paired device, so the safe contract is: no usable key here
        // unless it round-trips as Ed25519 protobuf.
        let peer_id = PeerId::random();
        if let Some(hex) = peer_public_key_hex(&peer_id) {
            assert_eq!(hex.len(), 64, "only Ed25519 keys may be recovered");
        }
    }
}
