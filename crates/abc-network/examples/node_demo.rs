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

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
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
        .map(|value| value.parse().expect("--connect must be a multiaddr"))
        .collect();

    let mut node = spawn_node(NodeConfig {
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
        Some(addr) => println!(
            "READY peer_id={} listen={addr}/p2p/{}",
            node.peer_id, node.peer_id
        ),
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
