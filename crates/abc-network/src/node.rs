//! libp2p node (Milestone 4): identity derived from the local Ed25519
//! identity, catalog announcements/queries and verified asset transfer.
//!
//! Trust model (handbook §15–§18, AGENTS.md §11): peer messages are
//! validated by `abc-protocol`, manifest envelopes must pass signature
//! verification before entering the catalog, assets are served only
//! when `distribution_consent = 1` **and** the manifestation rights
//! permit distribution, and received bytes must hash back to the CID
//! (and block digests) before storage. Bootstrap addresses are runtime
//! configuration (tests use Tailscale IPs) — never hardcoded here.

// The NetworkBehaviour derive emits unreachable handler arms for this
// behaviour composition; scoped to this module only.
#![allow(unreachable_code)]

use crate::codec::CborCodec;
use abc_application::{LibraryStore, ObjectStore};
use abc_domain::{
    AssetId, Cid, DigitalAsset, Manifestation, ProcessingStatus, RightsStatus, StorageClass,
    StorageObject, VerificationStatus, Work, WorkType,
};
use abc_library::LibraryService;
use abc_metadata::{verify_envelope, ManifestEnvelope};
use abc_protocol::{
    CatalogRequest, CatalogResponse, TransferRequest, TransferResponse, CATALOG_PROTOCOL,
    TRANSFER_PROTOCOL,
};
use abc_storage::{cid_for_bytes, sha256_hex, FileObjectStore, LocalIdentity, SqliteLibrary};
use futures::StreamExt;
use libp2p::request_response::{self, OutboundRequestId, ProtocolSupport};
use libp2p::swarm::NetworkBehaviour;
use libp2p::{Multiaddr, PeerId, StreamProtocol, SwarmBuilder};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};

type Service = LibraryService<SqliteLibrary, FileObjectStore>;

/// Catalog announcement lifetime (24 h, handbook §17 availability is
/// time-dependent: an expired announcement is no longer evidence).
pub const CATALOG_TTL_SECS: i64 = 24 * 60 * 60;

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
}

enum NodeCommand {
    Dial(Multiaddr),
    AnnounceAll,
    Query {
        cid: Cid,
        reply: oneshot::Sender<Option<ManifestEnvelope>>,
    },
    Fetch {
        envelope: ManifestEnvelope,
        reply: oneshot::Sender<Result<AssetId, String>>,
    },
    LocalAsset {
        cid: Cid,
        reply: oneshot::Sender<Option<DigitalAsset>>,
    },
    CatalogSnapshot {
        reply: oneshot::Sender<Vec<CatalogView>>,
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

    pub async fn fetch_asset(&self, envelope: &ManifestEnvelope) -> Result<AssetId, String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(NodeCommand::Fetch {
                envelope: envelope.clone(),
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
    mdns: libp2p::mdns::tokio::Behaviour,
    catalog: request_response::Behaviour<CborCodec<CatalogRequest, CatalogResponse>>,
    transfer: request_response::Behaviour<CborCodec<TransferRequest, TransferResponse>>,
}

impl AbcBehaviour {
    fn new(
        peer_id: PeerId,
        public_key: libp2p::identity::PublicKey,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self {
            identify: libp2p::identify::Behaviour::new(libp2p::identify::Config::new(
                "/abc/1.0.0".to_string(),
                public_key,
            )),
            mdns: libp2p::mdns::tokio::Behaviour::new(libp2p::mdns::Config::default(), peer_id)?,
            catalog: request_response::Behaviour::new(
                [(StreamProtocol::new(CATALOG_PROTOCOL), ProtocolSupport::Full)],
                request_response::Config::default().with_request_timeout(Duration::from_secs(10)),
            ),
            transfer: request_response::Behaviour::new(
                [(
                    StreamProtocol::new(TRANSFER_PROTOCOL),
                    ProtocolSupport::Full,
                )],
                request_response::Config::default().with_request_timeout(Duration::from_secs(60)),
            ),
        })
    }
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
    reply: oneshot::Sender<Result<AssetId, String>>,
}

/// Manifests of locally distributable assets (consent + permitting rights).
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
            if !manifestation.rights_status.permits_distribution() {
                continue;
            }
            let assets = match service
                .store()
                .list_assets_for_manifestation(&manifestation.id)
            {
                Ok(list) => list,
                Err(_) => continue,
            };
            for asset in assets {
                if !asset.distribution_consent {
                    continue;
                }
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

fn register_fetched(
    service: &Service,
    envelope: &ManifestEnvelope,
    data: &[u8],
    stored: &abc_application::StoredObject,
) -> Result<AssetId, String> {
    if let Some(existing) = service
        .store()
        .find_asset_by_cid(&envelope.manifest.cid)
        .map_err(|e| e.to_string())?
    {
        return Ok(existing.id);
    }
    let now = abc_library::now_secs();
    let work = Work {
        id: envelope.manifest.work_id,
        title: format!("(recibido) {}", &envelope.manifest.cid.to_string()[..12]),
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
        distribution_consent: false,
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
        .create_asset(&asset, &object, &[StorageClass::Personal])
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
    let identity = Arc::new(LocalIdentity::load_or_create(
        config.data_dir.join("identity.age"),
        &config.passphrase,
    )?);
    let store = SqliteLibrary::open(config.data_dir.join("library.sqlite"))?;
    let objects = FileObjectStore::new(config.data_dir.join("objects-store"))?;
    let service = Arc::new(LibraryService::new(store, objects));

    let keypair = libp2p_keypair(&identity)?;
    let peer_id = keypair.public().to_peer_id();
    let behaviour = AbcBehaviour::new(peer_id, keypair.public())?;
    let mut swarm = SwarmBuilder::with_existing_identity(keypair)
        .with_tokio()
        .with_tcp(
            Default::default(),
            (libp2p::tls::Config::new, libp2p::noise::Config::new),
            libp2p::yamux::Config::default,
        )?
        .with_behaviour(|_| behaviour)?
        .with_swarm_config(|cfg| cfg)
        .build();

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
    let task = tokio::spawn(async move {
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
        let mut pending_fetches: HashMap<OutboundRequestId, PendingFetch> = HashMap::new();

        loop {
            tokio::select! {
                biased;
                maybe_command = cmd_rx.recv() => {
                    let Some(command) = maybe_command else { break };
                    match command {
                        NodeCommand::Shutdown => break,
                        NodeCommand::Dial(addr) => {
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
                        NodeCommand::Fetch { envelope, reply } => {
                            let first_peer = swarm.connected_peers().next().cloned();
                            match first_peer {
                                Some(peer) => {
                                    let id = swarm.behaviour_mut().transfer.send_request(&peer, TransferRequest::get_asset(&envelope.manifest.cid));
                                    pending_fetches.insert(id, PendingFetch { envelope, reply });
                                }
                                None => { let _ = reply.send(Err("not connected to any peer".to_string())); }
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
                event = swarm.select_next_some() => {
                    match event {
                        libp2p::swarm::SwarmEvent::NewListenAddr { address, .. } => {
                            let _ = addr_tx.send(Some(address));
                        }
                        libp2p::swarm::SwarmEvent::ConnectionEstablished { peer_id, .. } => {
                            for env in local_envelopes(&node_service, &node_identity) {
                                catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), false));
                                swarm.behaviour_mut().catalog.send_request(&peer_id, CatalogRequest::announce(env));
                            }
                        }
                        libp2p::swarm::SwarmEvent::Behaviour(AbcBehaviourEvent::Catalog(ev)) => {
                            use request_response::Message;
                            match ev {
                                request_response::Event::Message { peer, message, .. } => match message {
                                    Message::Request { request, channel, .. } => {
                                        handle_catalog_request(&node_service, &node_identity, &mut catalog, request, channel, swarm.behaviour_mut());
                                        let _ = peer;
                                    }
                                    Message::Response { request_id, response } => {
                                        if let Some(reply) = pending_queries.remove(&request_id) {
                                            let found = match response.kind {
                                                abc_protocol::CatalogResponseKind::Found { envelope } => Some(envelope),
                                                _ => None,
                                            };
                                            if let Some(env) = &found {
                                                catalog.insert(env.manifest.cid.clone(), CatalogRecord::new(env.clone(), abc_library::now_secs(), true));
                                            }
                                            let _ = reply.send(found);
                                        }
                                    }
                                },
                                request_response::Event::OutboundFailure { request_id, .. } => {
                                    if let Some(reply) = pending_queries.remove(&request_id) {
                                        let _ = reply.send(None);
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
                                            let result = complete_fetch(&node_service, &pending.envelope, &response);
                                            let _ = pending.reply.send(result);
                                        }
                                    }
                                },
                                request_response::Event::OutboundFailure { request_id, .. } => {
                                    if let Some(pending) = pending_fetches.remove(&request_id) {
                                        let _ = pending.reply.send(Err("transfer request failed".to_string()));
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

fn handle_catalog_request(
    service: &Service,
    identity: &LocalIdentity,
    catalog: &mut HashMap<Cid, CatalogRecord>,
    request: CatalogRequest,
    channel: request_response::ResponseChannel<CatalogResponse>,
    behaviour: &mut AbcBehaviour,
) {
    use abc_protocol::CatalogRequestKind;
    let response = match request.kind {
        CatalogRequestKind::Announce { envelope } => {
            if verify_envelope(&envelope) {
                catalog.insert(
                    envelope.manifest.cid.clone(),
                    CatalogRecord::new(envelope, abc_library::now_secs(), true),
                );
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
    if !asset.distribution_consent {
        return TransferResponse::error("asset not available for distribution");
    }
    let manifestation = match service.store().get_manifestation(&asset.manifestation_id) {
        Ok(Some(manifestation)) => manifestation,
        _ => return TransferResponse::error("asset not available"),
    };
    if !manifestation.rights_status.permits_distribution() {
        return TransferResponse::error("asset not available for distribution");
    }
    match service.objects().read(&asset.cid) {
        Ok(data) => TransferResponse::asset(&asset.cid, data),
        Err(_) => TransferResponse::error("asset bytes unavailable"),
    }
}

fn complete_fetch(
    service: &Service,
    envelope: &ManifestEnvelope,
    response: &TransferResponse,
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
    register_fetched(service, envelope, &data, &stored)
}
