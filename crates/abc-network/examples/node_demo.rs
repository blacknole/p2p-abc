//! Two-node demo binary (Milestone 4 manual test, incl. PC↔NAS over
//! Tailscale). Run one instance per machine:
//!
//!   node A (seeder):
//!     cargo run --example node_demo -p abc-network -- \
//!       --data-dir /tmp/node-a --import-demo --secs 120
//!   node B (fetcher, uses CID printed by A):
//!     cargo run --example node_demo -p abc-network -- \
//!       --data-dir /tmp/node-b --connect /ip4/<A-addr>/tcp/<port>/p2p/<A-peer> \
//!       --fetch-cid <cid> --secs 30
//!
//! Prints `READY peer_id=... listen=...` and `CID=...` lines for scripting.

use abc_domain::{Cid, RightsStatus, WorkType};
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_network::{spawn_node, NodeConfig};
use abc_storage::{FileObjectStore, SqliteLibrary};
use libp2p::Multiaddr;
use std::io::Write;
use std::time::Duration;

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

fn arg_values(args: &[String], name: &str) -> Vec<String> {
    args.windows(2)
        .filter(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
        .collect()
}

fn seed_demo(dir: &std::path::Path) -> Cid {
    std::fs::create_dir_all(dir).expect("create demo data dir");
    let service = LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects-store")).unwrap(),
    );
    let outcome = service
        .import_document(ImportRequest {
            data: PDF.to_vec(),
            original_filename: "sistemas.pdf".to_string(),
            work: CreateWorkRequest {
                title: "Sistemas distribuidos (demo)".to_string(),
                subtitle: None,
                abstract_text: Some("Demo asset for two-node transfer.".to_string()),
                publication_year: Some(2021),
                language: Some("es".to_string()),
                work_type: WorkType::Book,
                authors: vec![NewAuthor {
                    display_name: "Ada Lovelace".to_string(),
                    given_name: None,
                    family_name: None,
                    orcid: None,
                }],
                identifiers: Vec::new(),
            },
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::PublicDomain,
        })
        .unwrap();
    service
        .set_distribution_consent(outcome.asset().id, true)
        .unwrap();
    outcome.asset().cid.clone()
}

#[derive(libp2p::swarm::NetworkBehaviour)]
#[behaviour(prelude = "libp2p::swarm::derive_prelude")]
#[allow(unreachable_code)]
struct RelayServerBehaviour {
    relay: libp2p::relay::Behaviour,
    identify: libp2p::identify::Behaviour,
    kad: libp2p::kad::Behaviour<libp2p::kad::store::MemoryStore>,
    tracker: libp2p::request_response::Behaviour<
        abc_network::codec::CborCodec<abc_protocol::TrackerRequest, abc_protocol::TrackerResponse>,
    >,
}

/// Rendezvous/relay server mode: a reachable node that strangers
/// can bootstrap from and relay through (NAT traversal). Usage:
///   node_demo --relay-server --listen /ip4/0.0.0.0/tcp/4003 --secs 600
/// Prints READY with the address others should use as bootstrap.
async fn run_relay_server(args: &[String]) {
    use futures::StreamExt as _;
    use std::io::Write as _;
    let listen: Multiaddr = arg_value(args, "--listen")
        .unwrap_or_else(|| "/ip4/0.0.0.0/tcp/4003".to_string())
        .parse()
        .expect("--listen must be a multiaddr");
    let secs: u64 = arg_value(args, "--secs")
        .and_then(|v| v.parse().ok())
        .unwrap_or(3600);
    // Optional persistent identity: with --data-dir, the relay
    // keypair is loaded from (or saved to)
    // <data-dir>/relay-identity.key so the PeerId — and therefore
    // every bootstrap address/code clients persisted — stays stable
    // across restarts. The file holds the private key; keep its
    // permissions tight and the volume/disk trusted (demo relay).
    let keypair = match arg_value(args, "--data-dir") {
        Some(dir) => {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).expect("create relay data dir");
            let path = dir.join("relay-identity.key");
            match std::fs::read(&path) {
                Ok(bytes) => libp2p::identity::Keypair::from_protobuf_encoding(&bytes)
                    .expect("relay identity file must contain a valid keypair"),
                Err(_) => {
                    let keypair = libp2p::identity::Keypair::generate_ed25519();
                    let encoded = keypair
                        .to_protobuf_encoding()
                        .expect("encode relay identity");
                    // The file holds the relay private key: create
                    // it 0600 on Unix instead of default perms.
                    let mut options = std::fs::OpenOptions::new();
                    options.write(true).create_new(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    let mut identity_file =
                        options.open(&path).expect("create relay identity file");
                    use std::io::Write as _;
                    identity_file
                        .write_all(&encoded)
                        .expect("write relay identity file");
                    keypair
                }
            }
        }
        None => libp2p::identity::Keypair::generate_ed25519(),
    };
    let peer_id = keypair.public().to_peer_id();
    let mut swarm = libp2p::SwarmBuilder::with_existing_identity(keypair)
        .with_tokio()
        .with_tcp(
            Default::default(),
            (libp2p::tls::Config::new, libp2p::noise::Config::new),
            libp2p::yamux::Config::default,
        )
        .expect("tcp transport")
        .with_behaviour(|key| {
            let peer_id = key.public().to_peer_id();
            let mut kad_config =
                libp2p::kad::Config::new(libp2p::StreamProtocol::new("/abc/kad/1.0.0"));
            kad_config.set_query_timeout(Duration::from_secs(10));
            let mut kad = libp2p::kad::Behaviour::with_config(
                peer_id,
                libp2p::kad::store::MemoryStore::new(peer_id),
                kad_config,
            );
            kad.set_mode(Some(libp2p::kad::Mode::Server));
            RelayServerBehaviour {
                relay: libp2p::relay::Behaviour::new(
                    peer_id,
                    // Default max_reservations is 128 — far too small
                    // for a rendezvous relay serving many nodes (the
                    // 80-seeder stress run starved at exactly
                    // 80 seeders + 48 seekers = 128 reservations).
                    libp2p::relay::Config {
                        max_reservations: 4096,
                        max_reservations_per_peer: 16,
                        // Default per-circuit caps (128 KiB / short
                        // duration) assume hole-punching circuits; a
                        // rendezvous relay also carrying real asset
                        // transfers needs far more headroom.
                        max_circuit_bytes: 1 << 32,
                        max_circuit_duration: Duration::from_secs(3600),
                        ..Default::default()
                    },
                ),
                tracker: libp2p::request_response::Behaviour::new(
                    [(
                        libp2p::StreamProtocol::new(abc_protocol::TRACKER_PROTOCOL),
                        libp2p::request_response::ProtocolSupport::Full,
                    )],
                    libp2p::request_response::Config::default()
                        .with_request_timeout(Duration::from_secs(10)),
                ),
                identify: libp2p::identify::Behaviour::new(libp2p::identify::Config::new(
                    "/abc/1.0.0".to_string(),
                    key.public(),
                )),
                kad,
            }
        })
        .expect("relay server behaviour")
        .with_swarm_config(|cfg| cfg)
        .build();
    swarm.listen_on(listen).expect("listen on relay addr");
    // Public addresses to advertise (e.g. behind a cloud proxy such
    // as Fly.io ingress, where the machine only sees private listen
    // IPs): relay reservations are built from the relay's external
    // addresses, so without this the relayed circuit addresses
    // handed to clients point at unroutable private IPs.
    for addr in arg_values(args, "--external-addr") {
        let addr: Multiaddr = addr.parse().expect("--external-addr must be a multiaddr");
        swarm.add_external_address(addr);
    }
    let _ = swarm.behaviour_mut().kad.bootstrap();
    let _ = swarm
        .behaviour_mut()
        .kad
        .start_providing(libp2p::kad::RecordKey::new(
            &abc_network::node::RENDEZVOUS_KEY.to_vec(),
        ));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    // Tracker registrations: peer -> (addrs, titles, last seen).
    let mut registrations: std::collections::HashMap<
        libp2p::PeerId,
        (Vec<String>, Vec<String>, tokio::time::Instant),
    > = std::collections::HashMap::new();
    loop {
        tokio::select! {
            event = swarm.select_next_some() => {
                match event {
                    libp2p::swarm::SwarmEvent::NewListenAddr { address, .. } => {
                        println!("READY peer_id={peer_id} listen={address}/p2p/{peer_id}");
                        let full: Multiaddr = format!("{address}/p2p/{peer_id}")
                            .parse()
                            .expect("listen address must be a multiaddr");
                        println!("CONNECT_CODE={}", abc_network::encode_connect_code(&full));
                        let _ = std::io::stdout().flush();
                    }
                    libp2p::swarm::SwarmEvent::Behaviour(
                        RelayServerBehaviourEvent::Tracker(ev),
                    ) => {
                        use libp2p::request_response::Message;
                        if let libp2p::request_response::Event::Message {
                            peer,
                            message,
                            ..
                        } = ev
                        {
                            match message {
                                Message::Request {
                                    request,
                                    channel,
                                    ..
                                } => {
                                    let response = match request.kind {
                                        abc_protocol::TrackerRequestKind::Register {
                                            addrs,
                                            titles,
                                        } => {
                                            eprintln!(
                                                "tracker: register peer={peer} addrs={addrs:?} titles={titles:?}"
                                            );
                                            let now = tokio::time::Instant::now();
                                            match registrations.get_mut(&peer) {
                                                Some((_, old_titles, at))
                                                    if titles.is_empty() && !old_titles.is_empty() =>
                                                {
                                                    // Never let a title-less
                                                    // refresh erase a good entry.
                                                    *at = now;
                                                }
                                                _ => {
                                                    registrations.insert(peer, (addrs, titles, now));
                                                }
                                            }
                                            // Bound registration growth
                                            // (demo relay hardening): expire
                                            // stale entries and cap total size.
                                            registrations.retain(|_, (_, _, at)| {
                                                at.elapsed() < Duration::from_secs(900)
                                            });
                                            while registrations.len() > 10_000 {
                                                let oldest = registrations
                                                    .iter()
                                                    .min_by_key(|(_, (_, _, at))| *at)
                                                    .map(|(peer_id, _)| *peer_id);
                                                match oldest {
                                                    Some(oldest_peer) => {
                                                        registrations.remove(&oldest_peer);
                                                    }
                                                    None => break,
                                                }
                                            }
                                            abc_protocol::TrackerResponse::ack()
                                        }
                                        abc_protocol::TrackerRequestKind::Query { text } => {
                                            registrations.retain(|_, (_, _, at)| {
                                                at.elapsed() < Duration::from_secs(900)
                                            });
                                            let needle = text.to_lowercase();
                                            let hits: Vec<abc_protocol::TrackerHit> = registrations
                                                .iter()
                                                .filter(|(_, (_, titles, _))| {
                                                    titles
                                                        .iter()
                                                        .any(|title| title.to_lowercase().contains(&needle))
                                                })
                                                .take(abc_protocol::MAX_TRACKER_HITS)
                                                .map(|(peer_id, (addrs, titles, _))| {
                                                    abc_protocol::TrackerHit {
                                                        peer_id: peer_id.to_string(),
                                                        addrs: addrs.clone(),
                                                        titles: titles.clone(),
                                                    }
                                                })
                                                .collect();
                                            eprintln!(
                                                "tracker: query text={text:?} hits={}",
                                                hits.len()
                                            );
                                            abc_protocol::TrackerResponse::hits(hits)
                                        }
                                    };
                                    let _ = swarm
                                        .behaviour_mut()
                                        .tracker
                                        .send_response(channel, response);
                                }
                                Message::Response { .. } => {}
                            }
                        }
                    }
                    libp2p::swarm::SwarmEvent::Behaviour(ev) => {
                        eprintln!("relay-server event: {ev:?}");
                    }
                    _ => {}
                }
            }
            _ = tokio::time::sleep_until(deadline) => break,
        }
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--relay-server") {
        run_relay_server(&args).await;
        return;
    }
    let data_dir =
        std::path::PathBuf::from(arg_value(&args, "--data-dir").expect("--data-dir required"));
    let passphrase =
        arg_value(&args, "--passphrase").unwrap_or_else(|| "demo-passphrase".to_string());
    if arg_value(&args, "--passphrase").is_none() {
        eprintln!("WARNING: using default demo passphrase; pass --passphrase outside tests");
    }
    let secs: u64 = arg_value(&args, "--secs")
        .and_then(|value| value.parse().ok())
        .unwrap_or(3600);

    if args.iter().any(|arg| arg == "--import-demo") {
        let cid = seed_demo(&data_dir);
        println!("CID={cid}");
        let _ = std::io::stdout().flush();
    }

    let listen_addr: Option<Multiaddr> = arg_value(&args, "--listen")
        .map(|value| value.parse().expect("--listen must be a multiaddr"));
    let bootstrap: Vec<Multiaddr> = arg_values(&args, "--connect")
        .iter()
        .map(|value| {
            abc_network::parse_node_address(value)
                .expect("--connect must be a multiaddr or P2P code")
        })
        .collect();

    let mut node = spawn_node(NodeConfig {
        disable_mdns: false,
        data_dir,
        passphrase,
        listen_addr,
        bootstrap,
        preservation_quota_bytes: None,
        preservation_interval_secs: None,
        sync_passphrase: std::env::var("P2P_ABC_SYNC_PASSPHRASE").ok(),
        kad_republish_interval_secs: std::env::var("P2P_ABC_KAD_REPUBLISH_SECS")
            .ok()
            .and_then(|v| v.parse().ok()),
        auto_sync_on_connect: args.iter().any(|arg| arg == "--auto-sync")
            || matches!(
                std::env::var("P2P_ABC_AUTO_SYNC").as_deref(),
                Ok("1") | Ok("true") | Ok("on")
            ),
    })
    .await
    .expect("spawn node");
    let local = node.local_addr().await;
    match &local {
        Some(addr) => {
            println!(
                "READY peer_id={} listen={addr}/p2p/{}",
                node.peer_id, node.peer_id
            );
            let full: Multiaddr = format!("{addr}/p2p/{}", node.peer_id)
                .parse()
                .expect("local address must be a multiaddr");
            println!("CONNECT_CODE={}", abc_network::encode_connect_code(&full));
        }
        None => println!("READY peer_id={} listen=unknown", node.peer_id),
    }
    let _ = std::io::stdout().flush();

    if args.iter().any(|arg| arg == "--dht") {
        let cid_text = arg_value(&args, "--fetch-cid").expect("--dht needs --fetch-cid <cid>");
        let cid = Cid::new(cid_text).expect("--fetch-cid must be a CIDv1");
        let mut providers = Vec::new();
        for _ in 0..40 {
            providers = node.dht_lookup(&cid).await;
            if !providers.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        println!("DHT_PROVIDERS={providers:?}");
        let _ = std::io::stdout().flush();
    }

    if let Some(text) = arg_value(&args, "--search-title") {
        // Discovery only: list announced hits, download nothing.
        // Poll until the bootstrap connection is established.
        let mut hits = Vec::new();
        for _ in 0..50 {
            hits = node.search_by_title(&text).await;
            if !hits.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        println!("NETWORK_HITS count={}", hits.len());
        for hit in &hits {
            println!(
                "HIT title={:?} cid={} format={:?} size={}",
                hit.title, hit.cid, hit.format, hit.size_bytes
            );
        }
        let _ = std::io::stdout().flush();
        if args.iter().any(|arg| arg == "--download-first-hit") {
            if let Some(first) = hits.first() {
                let asset_id = node
                    .fetch_asset_with_title(&first.envelope, Some(&first.title))
                    .await
                    .expect("download first hit");
                println!("DOWNLOADED asset_id={asset_id} title={:?}", first.title);
                let _ = std::io::stdout().flush();
            } else {
                println!("DOWNLOADED none");
            }
        }
    }

    if args.iter().any(|arg| arg == "--preservation") {
        // Wait until the peer's announcement lands in our catalog.
        let mut snapshot = node.catalog_snapshot().await;
        for _ in 0..50 {
            if !snapshot.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
            snapshot = node.catalog_snapshot().await;
        }
        println!("CATALOG entries={} views={snapshot:?}", snapshot.len());
        let _ = std::io::stdout().flush();
        let report = node.preservation_pass().await.expect("preservation pass");
        println!(
            "PRESERVATION considered={} preserved={:?} skipped_quota={}",
            report.considered, report.preserved, report.skipped_quota
        );
        let _ = std::io::stdout().flush();
    }

    if let Some(cid_text) = arg_value(&args, "--fetch-cid") {
        let cid = Cid::new(cid_text).expect("--fetch-cid must be a CIDv1");
        let mut envelope = None;
        for _ in 0..50 {
            if let Some(env) = node.query_catalog(&cid).await {
                envelope = Some(env);
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let envelope = envelope.expect("catalog query must find the asset");
        let asset_id = node.fetch_asset(&envelope).await.expect("fetch asset");
        println!("FETCHED asset_id={asset_id} cid={}", envelope.manifest.cid);
        let _ = std::io::stdout().flush();
    }

    tokio::time::sleep(Duration::from_secs(secs)).await;
    node.shutdown().await;
}
