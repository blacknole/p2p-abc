//! Milestone 4 acceptance (in-process): two independent nodes discover
//! (manual bootstrap), announce/query a signed manifest, transfer the
//! asset, verify CID+blocks, store it locally and recover it after a
//! restart. The same flow runs between two machines in the node demo.

use abc_application::{LibraryStore, Signer};
use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_metadata::verify_envelope;
use abc_network::{spawn_node, NodeConfig};
use abc_storage::{DeviceRegistry, FileObjectStore, LocalIdentity, SqliteLibrary};
use libp2p::Multiaddr;
use std::time::Duration;

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn seed_distributable(dir: &std::path::Path) -> Cid {
    let service = LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects-store")).unwrap(),
    );
    let outcome = service
        .import_document(ImportRequest {
            data: PDF.to_vec(),
            original_filename: "sistemas.pdf".to_string(),
            work: CreateWorkRequest {
                title: "Sistemas distribuidos".to_string(),
                subtitle: None,
                abstract_text: None,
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

fn config(dir: &std::path::Path) -> NodeConfig {
    NodeConfig {
        disable_mdns: true,
        data_dir: dir.to_path_buf(),
        passphrase: "test-passphrase-1234".to_string(),
        listen_addr: Some("/ip4/127.0.0.1/tcp/0".parse().unwrap()),
        bootstrap: Vec::new(),
        preservation_quota_bytes: None,
        preservation_interval_secs: None,
        sync_passphrase: None,
        auto_sync_on_connect: false,
        kad_republish_interval_secs: None,
    }
}

#[tokio::test]
async fn two_nodes_announce_query_transfer_and_restart() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    let mut node_b = spawn_node(config(dir_b.path())).await.unwrap();
    node_b.dial(addr_a_peer).await.unwrap();

    // Query until A answers (connection + catalog query round-trip).
    let mut envelope = None;
    for _ in 0..50 {
        if let Some(env) = node_b.query_catalog(&cid).await {
            envelope = Some(env);
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let envelope = envelope.expect("B must discover A's manifest via catalog query");
    assert_eq!(envelope.manifest.cid, cid);
    assert!(verify_envelope(&envelope), "manifest signature must verify");

    let asset_id = node_b.fetch_asset(&envelope).await.unwrap();
    assert_eq!(asset_id, envelope.manifest.asset_id);
    let local = node_b.find_local_asset(&cid).await.unwrap();
    assert_eq!(local.id, asset_id);
    assert!(
        local.distribution_consent,
        "received copies are distributable too (free-distribution policy)"
    );

    node_b.shutdown().await;

    // Restart B: the transferred asset is recovered from local storage.
    let mut node_b2 = spawn_node(config(dir_b.path())).await.unwrap();
    let recovered = node_b2.find_local_asset(&cid).await.unwrap();
    assert_eq!(recovered.cid, cid);
    node_b2.shutdown().await;
    node_a.shutdown().await;
}

fn config_with_quota(dir: &std::path::Path, quota: Option<u64>) -> NodeConfig {
    NodeConfig {
        disable_mdns: true,
        preservation_quota_bytes: quota,
        preservation_interval_secs: None,
        ..config(dir)
    }
}

#[tokio::test]
async fn preservation_pass_fetches_scarce_asset_and_respects_quota() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    // B with zero quota: the pass must consider but not fetch.
    let mut node_b = spawn_node(config_with_quota(dir_b.path(), Some(0)))
        .await
        .unwrap();
    node_b.dial(addr_a_peer.clone()).await.unwrap();
    for _ in 0..50 {
        if node_b.query_catalog(&cid).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let report = node_b.preservation_pass().await.unwrap();
    assert!(report.preserved.is_empty(), "zero quota must not preserve");
    // mDNS may also surface ambient LAN peers (e.g. a real install
    // on the dev machine) whose announcements count as additional
    // quota-skipped candidates — at least our scarce asset must skip.
    assert!(
        report.skipped_quota >= 1,
        "zero quota must skip at least the scarce asset"
    );
    assert!(node_b.find_local_asset(&cid).await.is_none());
    node_b.shutdown().await;

    // B with room: the same scarce asset is fetched and verified.
    let mut node_b2 = spawn_node(config(dir_b.path())).await.unwrap();
    node_b2.dial(addr_a_peer).await.unwrap();
    for _ in 0..50 {
        if node_b2.query_catalog(&cid).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let report = node_b2.preservation_pass().await.unwrap();
    assert!(
        report.preserved.contains(&cid.to_string()),
        "preserved must include the scarce asset: {:?}",
        report.preserved
    );
    let local = node_b2.find_local_asset(&cid).await.unwrap();
    assert_eq!(local.cid, cid);
    node_b2.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn dht_lookup_finds_provider_via_bootstrap_only() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_c = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    // C knows only A's bootstrap address: no catalog connection yet.
    let mut config_c = config(dir_c.path());
    config_c.bootstrap = vec![addr_a_peer];
    let mut node_c = spawn_node(config_c).await.unwrap();

    let mut found = Vec::new();
    for _ in 0..60 {
        found = node_c.dht_lookup(&cid).await;
        if found.contains(&node_a.peer_id) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(
        found.contains(&node_a.peer_id),
        "DHT lookup should find A as provider, got {found:?}"
    );

    node_c.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn preservation_autopass_fetches_without_manual_command() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    let mut config_b = config(dir_b.path());
    config_b.preservation_interval_secs = Some(2);
    let mut node_b = spawn_node(config_b).await.unwrap();
    node_b.dial(addr_a_peer).await.unwrap();

    let mut found = false;
    for _ in 0..60 {
        if node_b.find_local_asset(&cid).await.is_some() {
            found = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(
        found,
        "autopass should fetch the scarce asset without a manual command"
    );

    node_b.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn private_rights_asset_is_announced_and_served() {
    // Free-distribution policy (owner decision, ADR-012 addendum
    // 18/12/2026): neither the rights declaration nor consent gates
    // announcement/serving. A `Private`-rights asset is announced,
    // discovered by catalog query and fetched (verified) like any
    // other. (Pre-addendum this test asserted refusal.)
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let cid = {
        let service = LibraryService::new(
            SqliteLibrary::open(dir_a.path().join("library.sqlite")).unwrap(),
            FileObjectStore::new(dir_a.path().join("objects-store")).unwrap(),
        );
        let outcome = service
            .import_document(ImportRequest {
                data: PDF.to_vec(),
                original_filename: "privado.pdf".to_string(),
                work: CreateWorkRequest {
                    title: "Privado".to_string(),
                    subtitle: None,
                    abstract_text: None,
                    publication_year: None,
                    language: None,
                    work_type: WorkType::Book,
                    authors: Vec::new(),
                    identifiers: Vec::new(),
                },
                edition: None,
                publisher: None,
                publication_date: None,
                manifestation_language: None,
                rights_status: RightsStatus::Private,
            })
            .unwrap();
        outcome.asset().cid.clone()
    };

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();
    let mut node_b = spawn_node(config(dir_b.path())).await.unwrap();
    node_b.dial(addr_a_peer).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let mut envelope = None;
    for _ in 0..50 {
        if let Some(env) = node_b.query_catalog(&cid).await {
            envelope = Some(env);
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let envelope =
        envelope.expect("private-rights asset must be announced under free-distribution policy");
    assert_eq!(envelope.manifest.cid, cid);
    node_b.fetch_asset(&envelope).await.unwrap();
    let local = node_b.find_local_asset(&cid).await.unwrap();
    assert!(
        local.distribution_consent,
        "received copy also presumed consent"
    );

    node_b.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn live_sync_push_between_paired_devices() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let dir_c = tempfile::tempdir().unwrap();
    let _cid = seed_distributable(dir_a.path());
    let work_id = {
        let service = LibraryService::new(
            SqliteLibrary::open(dir_a.path().join("library.sqlite")).unwrap(),
            FileObjectStore::new(dir_a.path().join("objects-store")).unwrap(),
        );
        service.list_works().unwrap()[0].work.id
    };

    let sync_pass = Some("sync-pass-1234".to_string());
    let mut config_a = config(dir_a.path());
    config_a.sync_passphrase = sync_pass.clone();
    let mut node_a = spawn_node(config_a).await.unwrap();
    let pubkey_a =
        LocalIdentity::load_or_create(dir_a.path().join("identity.age"), "test-passphrase-1234")
            .unwrap()
            .public_key_hex();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    // B pairs A before starting; C does not pair anyone.
    let mut registry = DeviceRegistry::load(dir_b.path().join("devices.json")).unwrap();
    registry
        .pair(&pubkey_a, "device-a", abc_library::now_secs())
        .unwrap();
    drop(registry);

    let mut config_b = config(dir_b.path());
    config_b.sync_passphrase = sync_pass.clone();
    let mut node_b = spawn_node(config_b).await.unwrap();
    node_b.dial(addr_a_peer.clone()).await.unwrap();

    let mut config_c = config(dir_c.path());
    config_c.sync_passphrase = sync_pass.clone();
    let mut node_c = spawn_node(config_c).await.unwrap();
    node_c.dial(addr_a_peer).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Unpaired C is refused by B's trust policy (via A as sender it is
    // the reverse: push TO C must fail signature/trust at C).
    let refused = node_a.sync_push(node_c.peer_id).await;
    assert!(
        refused.is_err(),
        "unpaired device must be refused: {refused:?}"
    );

    let report = node_a.sync_push(node_b.peer_id).await.unwrap();
    assert!(report.works_added >= 1, "report: {report:?}");
    let db_b = SqliteLibrary::open(dir_b.path().join("library.sqlite")).unwrap();
    let imported = db_b.get_work(&work_id).unwrap().expect("work synced to B");
    assert_eq!(imported.work.title, "Sistemas distribuidos");

    node_c.shutdown().await;
    node_b.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn auto_sync_on_connect_pushes_to_paired_peer_only() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let dir_c = tempfile::tempdir().unwrap();
    let _cid = seed_distributable(dir_a.path());
    let work_id = {
        let service = LibraryService::new(
            SqliteLibrary::open(dir_a.path().join("library.sqlite")).unwrap(),
            FileObjectStore::new(dir_a.path().join("objects-store")).unwrap(),
        );
        service.list_works().unwrap()[0].work.id
    };

    // Identities exist before spawn so pairing can be mutual.
    let pubkey_a =
        LocalIdentity::load_or_create(dir_a.path().join("identity.age"), "test-passphrase-1234")
            .unwrap()
            .public_key_hex();
    let pubkey_b =
        LocalIdentity::load_or_create(dir_b.path().join("identity.age"), "test-passphrase-1234")
            .unwrap()
            .public_key_hex();
    for (dir, peer_key, name) in [
        (&dir_a, &pubkey_b, "device-b"),
        (&dir_b, &pubkey_a, "device-a"),
    ] {
        let mut registry = DeviceRegistry::load(dir.path().join("devices.json")).unwrap();
        registry
            .pair(peer_key, name, abc_library::now_secs())
            .unwrap();
    }

    let sync_pass = Some("sync-pass-1234".to_string());
    let mut config_a = config(dir_a.path());
    config_a.sync_passphrase = sync_pass.clone();
    config_a.auto_sync_on_connect = true;
    let mut node_a = spawn_node(config_a).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    let mut config_b = config(dir_b.path());
    config_b.sync_passphrase = sync_pass.clone();
    config_b.auto_sync_on_connect = true;
    let mut node_b = spawn_node(config_b).await.unwrap();
    node_b.dial(addr_a_peer.clone()).await.unwrap();

    // No manual sync_push anywhere: the work must arrive on B purely
    // from the connection-established auto-sync.
    let mut synced = false;
    for _ in 0..80 {
        let db_b = SqliteLibrary::open(dir_b.path().join("library.sqlite")).unwrap();
        if db_b.get_work(&work_id).unwrap().is_some() {
            synced = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert!(synced, "auto-sync on connect should deliver A's work to B");

    // Unpaired C (auto-sync on, but trusted by nobody) gets nothing.
    let mut config_c = config(dir_c.path());
    config_c.sync_passphrase = sync_pass.clone();
    config_c.auto_sync_on_connect = true;
    let mut node_c = spawn_node(config_c).await.unwrap();
    node_c.dial(addr_a_peer).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let db_c = SqliteLibrary::open(dir_c.path().join("library.sqlite")).unwrap();
    assert!(
        db_c.get_work(&work_id).unwrap().is_none(),
        "unpaired device must not receive auto-sync"
    );

    node_c.shutdown().await;
    node_b.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn dht_lookup_finds_provider_via_intermediate_node_three_nodes() {
    // Campaign topology: A (provider) <-> B (intermediate) <-> C (seeker).
    // C only bootstraps from B and never dials A directly; the DHT
    // lookup must still surface A as provider of the CID. A republishes
    // provider records every 2 s so B (joined after A's startup) holds
    // a fresh record.
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let dir_c = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut config_a = config(dir_a.path());
    config_a.kad_republish_interval_secs = Some(2);
    let mut node_a = spawn_node(config_a).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    let mut config_b = config(dir_b.path());
    config_b.bootstrap = vec![addr_a_peer];
    let mut node_b = spawn_node(config_b).await.unwrap();
    let addr_b = node_b.local_addr().await.expect("B listen addr");
    let addr_b_peer: Multiaddr = format!("{addr_b}/p2p/{}", node_b.peer_id).parse().unwrap();

    let mut config_c = config(dir_c.path());
    config_c.bootstrap = vec![addr_b_peer];
    let mut node_c = spawn_node(config_c).await.unwrap();

    // Let routing tables and the first republication settle. Lookups
    // are rate-limited per CID (10 s cooldown), so poll patiently.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let mut found = Vec::new();
    for _ in 0..45 {
        found = node_c.dht_lookup(&cid).await;
        if found.contains(&node_a.peer_id) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert!(
        found.contains(&node_a.peer_id),
        "C should find provider A via B without dialing A, got {found:?}"
    );

    node_c.shutdown().await;
    node_b.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn title_search_finds_announced_work_without_downloading() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    let mut node_b = spawn_node(config(dir_b.path())).await.unwrap();
    node_b.dial(addr_a_peer).await.unwrap();

    // Poll until B can search A's announcements by title text.
    let mut hits = Vec::new();
    for _ in 0..50 {
        hits = node_b.search_by_title("sistemas").await;
        if !hits.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(hits.len(), 1, "expected one title hit, got {hits:?}");
    assert_eq!(hits[0].cid, cid.to_string());
    assert!(
        hits[0].title.to_lowercase().contains("sistemas"),
        "hit title: {}",
        hits[0].title
    );
    // Discovery only: nothing was downloaded.
    assert!(node_b.find_local_asset(&cid).await.is_none());

    // Non-matching text and empty text yield no hits.
    assert!(node_b.search_by_title("zzz-inexistente").await.is_empty());
    assert!(node_b.search_by_title("   ").await.is_empty());
    assert!(node_b.find_local_asset(&cid).await.is_none());

    // Manual download of the hit (user-driven, with its announced
    // title): now the asset is present and the received work carries
    // the announced title instead of a generic label.
    let asset_id = node_b
        .fetch_asset_with_title(&hits[0].envelope, Some(&hits[0].title))
        .await
        .unwrap();
    let local = node_b.find_local_asset(&cid).await.unwrap();
    assert_eq!(local.id, asset_id);
    let db_b = SqliteLibrary::open(dir_b.path().join("library.sqlite")).unwrap();
    let received = db_b
        .get_work(&hits[0].envelope.manifest.work_id)
        .unwrap()
        .expect("downloaded work registered");
    assert_eq!(received.work.title, hits[0].title);

    node_b.shutdown().await;
    node_a.shutdown().await;
}

#[tokio::test]
async fn preservation_copy_evicted_when_copies_are_abundant_but_personal_kept() {
    // A seeds; B preserves a copy automatically (PRESERVATION class);
    // C and D download manually (PERSONAL class). Once B observes
    // >=3 other copies, its next pass evicts its surplus lending
    // copy — while C/D manual copies are never touched.
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let dir_c = tempfile::tempdir().unwrap();
    let dir_d = tempfile::tempdir().unwrap();
    let cid = seed_distributable(dir_a.path());

    let mut node_a = spawn_node(config(dir_a.path())).await.unwrap();
    let addr_a = node_a.local_addr().await.expect("A listen addr");
    let addr_a_peer: Multiaddr = format!("{addr_a}/p2p/{}", node_a.peer_id).parse().unwrap();

    // B preserves via passes.
    let mut node_b = spawn_node(config(dir_b.path())).await.unwrap();
    let addr_b = node_b.local_addr().await.expect("B listen addr");
    let addr_b_peer: Multiaddr = format!("{addr_b}/p2p/{}", node_b.peer_id).parse().unwrap();
    node_b.dial(addr_a_peer.clone()).await.unwrap();
    for _ in 0..50 {
        if node_b.query_catalog(&cid).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut preserved = false;
    for _ in 0..50 {
        let report = node_b.preservation_pass().await.unwrap();
        if report.preserved.contains(&cid.to_string())
            || node_b.find_local_asset(&cid).await.is_some()
        {
            preserved = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(preserved, "B should preserve a scarce copy first");

    // C and D download manually (PERSONAL copies). Keep them alive
    // until the end: shutting them down right after dialing B can
    // lose their announcements on slower runners (seen on Windows).
    let mut manual_nodes = Vec::new();
    for dir in [&dir_c, &dir_d] {
        let node = spawn_node(config(dir.path())).await.unwrap();
        node.dial(addr_a_peer.clone()).await.unwrap();
        let mut envelope = None;
        for _ in 0..50 {
            if let Some(env) = node.query_catalog(&cid).await {
                envelope = Some(env);
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let envelope = envelope.expect("manual fetcher must find the asset");
        node.fetch_asset(&envelope).await.unwrap();
        assert!(node.find_local_asset(&cid).await.is_some());
        // Announce to B so B observes this extra copy.
        node.dial(addr_b_peer.clone()).await.unwrap();
        manual_nodes.push(node);
    }
    tokio::time::sleep(Duration::from_secs(3)).await;

    // B's next passes must evict its surplus preservation copy and
    // NOT refetch it (3 other copies exist -> Monitor/Ignore).
    let mut evicted = false;
    for _ in 0..120 {
        let report = node_b.preservation_pass().await.unwrap();
        if report.evicted.contains(&cid.to_string()) {
            evicted = true;
        }
        if node_b.find_local_asset(&cid).await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    assert!(evicted, "B should evict its surplus preservation copy");
    assert!(node_b.find_local_asset(&cid).await.is_none());

    for mut node in manual_nodes {
        node.shutdown().await;
    }
    node_b.shutdown().await;
    node_a.shutdown().await;
}
