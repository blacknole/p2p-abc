//! Desktop shell of P2P Academic & Book Commons (TASK 001b + library UI).
//!
//! Thin presentation adapter (handbook §9): the frontend talks only to
//! Tauri commands, and every command delegates to `abc-library` services
//! over `abc-application` ports backed by SQLite + the CID object store
//! under the OS app-data directory. The shell never touches SQL or files
//! directly, except reading the bytes of a file the user picked in the UI
//! (handed to the import service, which validates and stores them).

#![forbid(unsafe_code)]

use abc_application::Signer;
use abc_application::{LibraryStore, SearchFilters, WorkBundle};
use abc_domain::{
    Annotation, AnnotationType, DigitalAsset, LibraryItem, ReadingProgress, ReadingStatus,
    RightsStatus, WorkId, WorkType,
};
use abc_library::{
    CollectionImportReport, CreateWorkRequest, ImportRequest, LibraryService, NormalizationReport,
    ServiceError, SweepReport, SyncReport,
};
use abc_metadata::{CollectionEnvelope, ManifestEnvelope};
use abc_network::{NodeConfig, NodeHandle, PreservationPassReport};
use abc_storage::{DeviceRecord, DeviceRegistry, FileObjectStore, LocalIdentity, SqliteLibrary};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;

type Service = LibraryService<SqliteLibrary, FileObjectStore>;

pub struct AppState {
    service: Arc<Service>,
    identity: Arc<LocalIdentity>,
    objects_root: std::path::PathBuf,
    devices: Arc<std::sync::Mutex<DeviceRegistry>>,
    /// Embedded P2P node, filled asynchronously shortly after startup.
    node: Arc<std::sync::Mutex<Option<Arc<NodeHandle>>>>,
}

fn node_handle(state: &AppState) -> Option<Arc<NodeHandle>> {
    state.node.lock().ok().and_then(|guard| guard.clone())
}

/// Lent-space settings shown in the UI (Avanzado > Mantenimiento).
#[derive(Clone, Debug, serde::Serialize)]
pub struct PreservationSettings {
    pub quota_bytes: Option<u64>,
    pub interval_secs: Option<u64>,
    pub enabled: bool,
    pub used_bytes: u64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct PersistedPreservation {
    quota_bytes: Option<u64>,
    interval_secs: Option<u64>,
    enabled: bool,
}

fn preservation_defaults() -> PersistedPreservation {
    PersistedPreservation {
        quota_bytes: Some(10 * 1024 * 1024 * 1024),
        interval_secs: Some(60),
        enabled: true,
    }
}

fn load_preservation_settings(root: &std::path::Path) -> PersistedPreservation {
    std::fs::read_to_string(root.join("preservation-config.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(preservation_defaults)
}

fn preservation_path(state: &AppState) -> Result<PathBuf, String> {
    state
        .objects_root
        .parent()
        .map(|root| root.join("preservation-config.json"))
        .ok_or_else(|| "app data path unavailable".to_string())
}

async fn wait_node(state: &AppState) -> Result<Arc<NodeHandle>, String> {
    for _ in 0..50 {
        if let Some(handle) = node_handle(state) {
            return Ok(handle);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err("P2P node is still starting".to_string())
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct NodeStatus {
    pub peer_id: String,
    pub listen_addr: Option<String>,
    pub connect_code: Option<String>,
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("hex payload has odd length".to_string());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(text.len() / 2);
    let mut index = 0;
    while index < bytes.len() {
        let hi = char::from(bytes[index]).to_digit(16).ok_or("invalid hex")? as u8;
        let lo = char::from(bytes[index + 1])
            .to_digit(16)
            .ok_or("invalid hex")? as u8;
        out.push((hi << 4) | lo);
        index += 2;
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ImportReport {
    pub duplicate: bool,
    pub asset: DigitalAsset,
}

fn err(error: ServiceError) -> String {
    error.to_string()
}

fn bundles(service: &Service, query: &str) -> Result<Vec<WorkBundle>, String> {
    if query.trim().is_empty() {
        service.list_works().map_err(err)
    } else {
        service.search(query, SearchFilters::default()).map_err(err)
    }
}

fn assets_for_work(service: &Service, work_id: WorkId) -> Result<Vec<DigitalAsset>, String> {
    let mut assets = Vec::new();
    for manifestation in service.list_manifestations(work_id).map_err(err)? {
        assets.extend(
            service
                .store()
                .list_assets_for_manifestation(&manifestation.id)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(assets)
}

fn import_into(service: &Service, filename: &str, data: Vec<u8>) -> Result<ImportReport, String> {
    // Title left empty on purpose: the import service fills it from the
    // isolated inspector (PDF/EPUB metadata) and falls back to the file
    // stem. Authors/identifiers stay empty until metadata editing lands.
    let outcome = service
        .import_document(ImportRequest {
            data,
            original_filename: filename.to_string(),
            work: CreateWorkRequest {
                title: String::new(),
                subtitle: None,
                abstract_text: None,
                publication_year: None,
                language: None,
                work_type: WorkType::Other,
                authors: Vec::new(),
                identifiers: Vec::new(),
            },
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::Unknown,
        })
        .map_err(err)?;
    Ok(ImportReport {
        duplicate: outcome.is_duplicate(),
        asset: outcome.asset().clone(),
    })
}

fn parse_id<T>(raw: &str, what: &str) -> Result<T, String>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    raw.parse::<T>()
        .map_err(|e| format!("invalid {what} id '{raw}': {e}"))
}

/// Liveness probe: resolves in the application layer (`abc_application::ping`).
#[tauri::command]
fn ping() -> String {
    abc_application::ping().to_string()
}

#[tauri::command]
fn list_works(state: tauri::State<'_, AppState>, query: String) -> Result<Vec<WorkBundle>, String> {
    bundles(&state.service, &query)
}

#[tauri::command]
fn work_assets(
    state: tauri::State<'_, AppState>,
    work_id: String,
) -> Result<Vec<DigitalAsset>, String> {
    assets_for_work(&state.service, parse_id(&work_id, "work")?)
}

#[tauri::command]
fn import_bytes(
    state: tauri::State<'_, AppState>,
    filename: String,
    data: Vec<u8>,
) -> Result<ImportReport, String> {
    import_into(&state.service, &filename, data)
}

#[tauri::command]
fn open_work(state: tauri::State<'_, AppState>, work_id: String) -> Result<(), String> {
    state
        .service
        .open_work(parse_id(&work_id, "work")?)
        .map_err(err)
}

#[tauri::command]
fn get_progress(
    state: tauri::State<'_, AppState>,
    asset_id: String,
) -> Result<Option<ReadingProgress>, String> {
    state
        .service
        .get_progress(parse_id(&asset_id, "asset")?)
        .map_err(err)
}

/// Absolute object-store path for the Tauri asset protocol (streaming
/// reads in the webview); scoped in tauri.conf.json to the objects dir.
#[tauri::command]
fn asset_path(state: tauri::State<'_, AppState>, asset_id: String) -> Result<String, String> {
    let asset = state
        .service
        .get_asset(parse_id(&asset_id, "asset")?)
        .map_err(err)?;
    let object = state
        .service
        .store()
        .get_storage_object(&asset.cid)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("storage object {} not found", asset.cid))?;
    Ok(state
        .objects_root
        .join(&object.file_path)
        .to_string_lossy()
        .to_string())
}

#[tauri::command]
fn read_asset_bytes(
    state: tauri::State<'_, AppState>,
    asset_id: String,
) -> Result<Vec<u8>, String> {
    state
        .service
        .read_asset_bytes(parse_id(&asset_id, "asset")?)
        .map_err(err)
}

#[tauri::command]
fn update_work_metadata(
    state: tauri::State<'_, AppState>,
    work_id: String,
    title: Option<String>,
    subtitle: Option<String>,
    abstract_text: Option<String>,
    publication_year: Option<i32>,
) -> Result<WorkBundle, String> {
    state
        .service
        .update_work_metadata(
            parse_id(&work_id, "work")?,
            title,
            subtitle,
            abstract_text,
            publication_year,
        )
        .map_err(err)
}

#[tauri::command]
fn get_library_item(
    state: tauri::State<'_, AppState>,
    work_id: String,
) -> Result<Option<LibraryItem>, String> {
    state
        .service
        .store()
        .get_library_item(&parse_id(&work_id, "work")?)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_reading_status(
    state: tauri::State<'_, AppState>,
    work_id: String,
    status: String,
) -> Result<(), String> {
    let status = match status.as_str() {
        "pending" => ReadingStatus::Pending,
        "reading" => ReadingStatus::Reading,
        "read" => ReadingStatus::Read,
        "abandoned" => ReadingStatus::Abandoned,
        other => return Err(format!("unknown reading status: {other}")),
    };
    state
        .service
        .set_reading_status(parse_id(&work_id, "work")?, status)
        .map_err(err)
}

#[tauri::command]
fn set_favorite(
    state: tauri::State<'_, AppState>,
    work_id: String,
    value: bool,
) -> Result<(), String> {
    state
        .service
        .set_favorite(parse_id(&work_id, "work")?, value)
        .map_err(err)
}

#[tauri::command]
fn add_annotation(
    state: tauri::State<'_, AppState>,
    asset_id: String,
    annotation_type: String,
    page_number: Option<i64>,
    content: Option<String>,
    anchor_data: Option<String>,
) -> Result<Annotation, String> {
    let annotation_type = match annotation_type.as_str() {
        "highlight" => AnnotationType::Highlight,
        "note" => AnnotationType::Note,
        "bookmark" => AnnotationType::Bookmark,
        other => return Err(format!("unknown annotation type: {other}")),
    };
    state
        .service
        .add_annotation(
            parse_id(&asset_id, "asset")?,
            annotation_type,
            page_number,
            content,
            None,
            anchor_data,
        )
        .map_err(err)
}

#[tauri::command]
fn list_annotations(
    state: tauri::State<'_, AppState>,
    asset_id: String,
) -> Result<Vec<Annotation>, String> {
    state
        .service
        .list_annotations(parse_id(&asset_id, "asset")?)
        .map_err(err)
}

#[tauri::command]
fn delete_annotation(
    state: tauri::State<'_, AppState>,
    annotation_id: String,
) -> Result<(), String> {
    state
        .service
        .delete_annotation(parse_id(&annotation_id, "annotation")?)
        .map_err(err)
}

#[tauri::command]
fn list_collections(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<abc_domain::Collection>, String> {
    state
        .service
        .store()
        .list_collections()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_collection(
    state: tauri::State<'_, AppState>,
    name: String,
) -> Result<abc_domain::Collection, String> {
    state.service.create_collection(name, None).map_err(err)
}

#[tauri::command]
fn add_to_collection(
    state: tauri::State<'_, AppState>,
    collection_id: String,
    work_id: String,
) -> Result<(), String> {
    state
        .service
        .add_to_collection(
            parse_id(&collection_id, "collection")?,
            parse_id(&work_id, "work")?,
        )
        .map_err(err)
}

#[tauri::command]
fn gc_orphans(state: tauri::State<'_, AppState>) -> Result<abc_library::GcReport, String> {
    state.service.gc_orphans().map_err(err)
}

#[tauri::command]
fn update_work_authors(
    state: tauri::State<'_, AppState>,
    work_id: String,
    names: Vec<String>,
) -> Result<WorkBundle, String> {
    let authors = names
        .iter()
        .map(|name| {
            let trimmed = name.trim();
            let (given, family) = match trimmed.rsplit_once(' ') {
                Some((given, family)) => (Some(given.to_string()), Some(family.to_string())),
                None => (None, None),
            };
            abc_library::NewAuthor {
                display_name: trimmed.to_string(),
                given_name: given,
                family_name: family,
                orcid: None,
            }
        })
        .collect();
    state
        .service
        .update_work_authors(parse_id(&work_id, "work")?, authors)
        .map_err(err)
}

#[tauri::command]
fn create_manifest(
    state: tauri::State<'_, AppState>,
    work_id: String,
    asset_id: String,
) -> Result<ManifestEnvelope, String> {
    state
        .service
        .create_signed_manifest(
            &*state.identity,
            parse_id(&work_id, "work")?,
            parse_id(&asset_id, "asset")?,
        )
        .map_err(err)
}

#[tauri::command]
fn normalize_pdf_asset(
    state: tauri::State<'_, AppState>,
    asset_id: String,
) -> Result<NormalizationReport, String> {
    state
        .service
        .normalize_pdf_asset(parse_id(&asset_id, "asset")?)
        .map_err(err)
}

#[tauri::command]
fn verification_sweep(state: tauri::State<'_, AppState>) -> Result<SweepReport, String> {
    state.service.verification_sweep().map_err(err)
}

#[tauri::command]
fn export_signed_collection(
    state: tauri::State<'_, AppState>,
    collection_id: String,
) -> Result<String, String> {
    let envelope = state
        .service
        .create_signed_collection(&*state.identity, parse_id(&collection_id, "collection")?)
        .map_err(err)?;
    serde_json::to_string_pretty(&envelope).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_signed_collection(
    state: tauri::State<'_, AppState>,
    json: String,
) -> Result<CollectionImportReport, String> {
    let envelope: CollectionEnvelope =
        serde_json::from_str(&json).map_err(|e| format!("bad collection JSON: {e}"))?;
    state
        .service
        .import_signed_collection(&envelope)
        .map_err(err)
}

#[tauri::command]
fn export_sync_hex(
    state: tauri::State<'_, AppState>,
    passphrase: String,
) -> Result<String, String> {
    let ciphertext = state
        .service
        .export_sync_encrypted(&passphrase, &*state.identity)
        .map_err(err)?;
    Ok(hex_encode(&ciphertext))
}

#[tauri::command]
fn import_sync_hex(
    state: tauri::State<'_, AppState>,
    hex: String,
    passphrase: String,
) -> Result<SyncReport, String> {
    let ciphertext = hex_decode(hex.trim()).map_err(|e| e.to_string())?;
    let mut trusted = state
        .devices
        .lock()
        .map_err(|_| "devices lock poisoned".to_string())?
        .trusted_pubkeys();
    trusted.push(state.identity.public_key_hex());
    state
        .service
        .import_sync_encrypted(&ciphertext, &passphrase, &trusted)
        .map_err(err)
}

#[tauri::command]
fn list_devices(state: tauri::State<'_, AppState>) -> Result<Vec<DeviceRecord>, String> {
    let registry = state
        .devices
        .lock()
        .map_err(|_| "devices lock poisoned".to_string())?;
    Ok(registry.list().to_vec())
}

#[tauri::command]
fn pair_device(
    state: tauri::State<'_, AppState>,
    pubkey_hex: String,
    name: String,
) -> Result<(), String> {
    let mut registry = state
        .devices
        .lock()
        .map_err(|_| "devices lock poisoned".to_string())?;
    registry
        .pair(&pubkey_hex, &name, abc_library::now_secs())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn revoke_device(state: tauri::State<'_, AppState>, pubkey_hex: String) -> Result<(), String> {
    let mut registry = state
        .devices
        .lock()
        .map_err(|_| "devices lock poisoned".to_string())?;
    registry
        .revoke(&pubkey_hex, abc_library::now_secs())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn node_status(state: tauri::State<'_, AppState>) -> Result<NodeStatus, String> {
    let handle = wait_node(&state).await?;
    let listen = handle.local_addr().await.map(|addr| addr.to_string());
    let connect_code = listen
        .as_deref()
        .and_then(|addr| addr.parse::<abc_network::Multiaddr>().ok())
        .map(|addr| abc_network::encode_connect_code(&addr));
    Ok(NodeStatus {
        peer_id: handle.peer_id.to_string(),
        listen_addr: listen,
        connect_code,
    })
}

#[tauri::command]
async fn dht_lookup(state: tauri::State<'_, AppState>, cid: String) -> Result<Vec<String>, String> {
    let handle = wait_node(&state).await?;
    let cid = abc_domain::Cid::new(cid).map_err(|e| e.to_string())?;
    Ok(handle
        .dht_lookup(&cid)
        .await
        .into_iter()
        .map(|peer| peer.to_string())
        .collect())
}

/// Discovery-only title search over connected peers (no downloads).
#[tauri::command]
async fn network_search_title(
    state: tauri::State<'_, AppState>,
    text: String,
) -> Result<Vec<abc_network::NetworkTitleHit>, String> {
    let handle = wait_node(&state).await?;
    Ok(handle.search_by_title(&text).await)
}

/// Downloads (verified) the asset of one title-search hit into the
/// local library, under the hit's announced title.
#[tauri::command]
async fn download_network_hit(
    state: tauri::State<'_, AppState>,
    envelope: ManifestEnvelope,
    title: Option<String>,
) -> Result<String, String> {
    let handle = wait_node(&state).await?;
    Ok(handle
        .fetch_asset_with_title(&envelope, title.as_deref())
        .await?
        .to_string())
}

/// Connects to another node by its full multiaddr or its short
/// `P2P-…` connect code (from that node's Avanzado panel), dials it
/// now, and persists the canonical multiaddr in bootstrap.txt so
/// future launches reconnect automatically.
#[tauri::command]
async fn connect_to_node(
    state: tauri::State<'_, AppState>,
    address: String,
) -> Result<String, String> {
    use std::io::Write as _;
    let trimmed = address.trim();
    let addr = abc_network::parse_node_address(trimmed)
        .map_err(|e| format!("dirección o código inválido: {e}"))?;
    let canonical = addr.to_string();
    let root = state
        .objects_root
        .parent()
        .ok_or_else(|| "app data path unavailable".to_string())?
        .to_path_buf();
    let path = root.join("bootstrap.txt");
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    if !existing.lines().any(|line| line.trim() == canonical) {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        writeln!(file, "{canonical}").map_err(|e| e.to_string())?;
    }
    let handle = wait_node(&state).await?;
    handle.dial(addr).await?;
    Ok(canonical)
}

#[tauri::command]
fn own_public_key(state: tauri::State<'_, AppState>) -> String {
    state.identity.public_key_hex()
}

#[tauri::command]
async fn sync_push(
    state: tauri::State<'_, AppState>,
    peer_id: String,
) -> Result<SyncReport, String> {
    let handle = wait_node(&state).await?;
    let peer: abc_network::PeerId = peer_id
        .trim()
        .parse()
        .map_err(|e| format!("invalid peer id: {e}"))?;
    handle.sync_push(peer).await
}

#[tauri::command]
async fn preservation_pass(
    state: tauri::State<'_, AppState>,
) -> Result<PreservationPassReport, String> {
    let handle = wait_node(&state).await?;
    handle.preservation_pass().await
}

#[tauri::command]
fn get_preservation_settings(
    state: tauri::State<'_, AppState>,
) -> Result<PreservationSettings, String> {
    let root = state
        .objects_root
        .parent()
        .ok_or_else(|| "app data path unavailable".to_string())?;
    let cfg = load_preservation_settings(root);
    Ok(PreservationSettings {
        quota_bytes: cfg.quota_bytes,
        interval_secs: cfg.interval_secs,
        enabled: cfg.enabled,
        used_bytes: state.service.preservation_used_bytes().map_err(err)?,
    })
}

#[tauri::command]
async fn set_preservation_settings(
    state: tauri::State<'_, AppState>,
    quota_mb: Option<u64>,
    interval_secs: Option<u64>,
    enabled: bool,
) -> Result<PreservationSettings, String> {
    if let Some(mb) = quota_mb
        && mb > 1024 * 1024
    {
        return Err("quota is unreasonably large (max 1 TB)".to_string());
    }
    if let Some(secs) = interval_secs
        && !(10..=86400).contains(&secs)
    {
        return Err("interval must be between 10 and 86400 seconds".to_string());
    }
    let cfg = PersistedPreservation {
        quota_bytes: quota_mb.map(|mb| mb * 1024 * 1024),
        interval_secs,
        enabled,
    };
    std::fs::write(
        preservation_path(&state)?,
        serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if let Some(handle) = node_handle(&state) {
        let _ = handle.set_preservation_quota(cfg.quota_bytes).await;
        let _ = handle
            .set_preservation_interval(if enabled { cfg.interval_secs } else { None })
            .await;
    }
    Ok(PreservationSettings {
        quota_bytes: cfg.quota_bytes,
        interval_secs: cfg.interval_secs,
        enabled: cfg.enabled,
        used_bytes: state.service.preservation_used_bytes().map_err(err)?,
    })
}

#[tauri::command]
fn save_progress(
    state: tauri::State<'_, AppState>,
    asset_id: String,
    position_data: String,
    percent: Option<f64>,
) -> Result<(), String> {
    state
        .service
        .save_progress(parse_id(&asset_id, "asset")?, position_data, percent)
        .map_err(err)
}

fn library_root(app_data_dir: PathBuf) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let root = app_data_dir.join("p2p-abc");
    std::fs::create_dir_all(&root)?;
    Ok(root)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let root = library_root(app.path().app_data_dir()?)?;
            let store = SqliteLibrary::open(root.join("library.sqlite"))
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let objects = FileObjectStore::new(root.join("objects-store"))
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            // Interim custody (ADR-014 pending a passphrase UI):
            // passphrase from the environment if set; otherwise a
            // per-install random passphrase persisted 0600 next to
            // the identity (legacy dev-default age files migrate
            // automatically — see abc-storage identity module).
            let passphrase = match std::env::var("P2P_ABC_PASSPHRASE") {
                Ok(value) if !value.is_empty() => value,
                _ => abc_storage::load_or_create_install_passphrase(
                    root.join("identity-passphrase.txt"),
                    root.join("identity.age"),
                )
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?,
            };
            let identity =
                LocalIdentity::load_or_create_keychain(root.join("identity.age"), &passphrase)
                    .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let devices = DeviceRegistry::load(root.join("devices.json"))
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let node_cell: Arc<std::sync::Mutex<Option<Arc<NodeHandle>>>> =
                Arc::new(std::sync::Mutex::new(None));
            let mut bootstrap: Vec<_> = std::env::var("P2P_ABC_BOOTSTRAP")
                .unwrap_or_default()
                .split(',')
                .filter(|part| !part.trim().is_empty())
                .filter_map(|part| part.trim().parse().ok())
                .collect();
            // Persisted bootstrap addresses (saved from the UI) are
            // dialed on every launch too.
            if let Ok(saved) = std::fs::read_to_string(root.join("bootstrap.txt")) {
                for line in saved.lines() {
                    if let Ok(addr) = abc_network::parse_node_address(line) {
                        bootstrap.push(addr);
                    }
                }
            }
            let pres_persisted = load_preservation_settings(&root);
            let quota_mb: Option<u64> = std::env::var("P2P_ABC_PRESERVATION_QUOTA_MB")
                .ok()
                .and_then(|value| value.parse().ok());
            // Fixed port 4001 so this node's address (and its
            // connect code) stays stable across launches; fall back
            // to an ephemeral port when 4001 is already taken.
            let listen_port = if std::net::TcpListener::bind("0.0.0.0:4001").is_ok() {
                4001
            } else {
                0
            };
            let node_config = NodeConfig {
        disable_mdns: false,
                data_dir: root.clone(),
                passphrase: passphrase.clone(),
                listen_addr: Some(
                    format!("/ip4/0.0.0.0/tcp/{listen_port}")
                        .parse()
                        .map_err(|e| {
                            Box::<dyn std::error::Error>::from(format!("bad listen addr: {e}"))
                        })?,
                ),
                bootstrap,
                preservation_quota_bytes: quota_mb
                    .map(|mb| mb * 1024 * 1024)
                    .or(pres_persisted.quota_bytes),
                preservation_interval_secs: std::env::var("P2P_ABC_PRESERVATION_INTERVAL_SECS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .or(if pres_persisted.enabled {
                        pres_persisted.interval_secs
                    } else {
                        None
                    }),
                sync_passphrase: std::env::var("P2P_ABC_SYNC_PASSPHRASE").ok(),
                kad_republish_interval_secs: std::env::var("P2P_ABC_KAD_REPUBLISH_SECS")
                    .ok()
                    .and_then(|v| v.parse().ok()),
                auto_sync_on_connect: matches!(
                    std::env::var("P2P_ABC_AUTO_SYNC")
                        .unwrap_or_default()
                        .to_lowercase()
                        .as_str(),
                    "1" | "true" | "on"
                ),
            };
            let cell = node_cell.clone();
            tauri::async_runtime::spawn(async move {
                match abc_network::spawn_node(node_config).await {
                    Ok(handle) => {
                        if let Ok(mut guard) = cell.lock() {
                            *guard = Some(Arc::new(handle));
                        }
                    }
                    Err(error) => eprintln!("abc-node: embedded node failed to start: {error}"),
                }
            });
            app.manage(AppState {
                service: Arc::new(LibraryService::new(store, objects)),
                identity: Arc::new(identity),
                objects_root: root.join("objects-store"),
                devices: Arc::new(std::sync::Mutex::new(devices)),
                node: node_cell,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ping,
            list_works,
            work_assets,
            import_bytes,
            open_work,
            get_progress,
            save_progress,
            asset_path,
            read_asset_bytes,
            update_work_metadata,
            get_library_item,
            set_reading_status,
            set_favorite,
            add_annotation,
            list_annotations,
            delete_annotation,
            list_collections,
            create_collection,
            add_to_collection,
            gc_orphans,
            update_work_authors,
            create_manifest,
            normalize_pdf_asset,
            verification_sweep,
            export_signed_collection,
            import_signed_collection,
            export_sync_hex,
            import_sync_hex,
            list_devices,
            pair_device,
            revoke_device,
            node_status,
            preservation_pass,
            get_preservation_settings,
            set_preservation_settings,
            dht_lookup,
            network_search_title,
            connect_to_node,
            download_network_hit,
            own_public_key,
            sync_push
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_service(dir: &std::path::Path) -> Service {
        let store = SqliteLibrary::open(dir.join("test.sqlite")).unwrap();
        let objects = FileObjectStore::new(dir.join("objects")).unwrap();
        LibraryService::new(store, objects)
    }

    #[test]
    fn import_list_search_and_progress_flow() {
        let dir = tempfile::tempdir().unwrap();
        let service = test_service(dir.path());
        let data = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n".to_vec();
        let report = import_into(&service, "sistemas-distribuidos.pdf", data).unwrap();
        assert!(!report.duplicate);

        let all = bundles(&service, "").unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].work.title, "sistemas-distribuidos");

        let hits = bundles(&service, "sist").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].work.id, all[0].work.id);

        let assets = assets_for_work(&service, all[0].work.id).unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, report.asset.id);

        service
            .save_progress(assets[0].id, "{\"page\":2}".to_string(), Some(10.0))
            .unwrap();
        let progress = service.get_progress(assets[0].id).unwrap().unwrap();
        assert_eq!(progress.percent, Some(10.0));

        // Same bytes again: duplicate, still one work.
        let again = import_into(
            &service,
            "copia.pdf",
            b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n".to_vec(),
        )
        .unwrap();
        assert!(again.duplicate);
        assert_eq!(bundles(&service, "").unwrap().len(), 1);
    }

    #[test]
    fn metadata_and_annotations_flow() {
        let dir = tempfile::tempdir().unwrap();
        let service = test_service(dir.path());
        let report = import_into(
            &service,
            "apuntes.pdf",
            b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n".to_vec(),
        )
        .unwrap();
        let work_id = bundles(&service, "").unwrap()[0].work.id;

        // Same service calls the Tauri commands wrap (update_work_metadata /
        // add_annotation), exercised here over a tempdir-backed service.
        let renamed = service
            .update_work_metadata(
                work_id,
                Some("Apuntes de clase".to_string()),
                None,
                None,
                Some(2024),
            )
            .unwrap();
        assert_eq!(renamed.work.title, "Apuntes de clase");
        assert_eq!(renamed.work.publication_year, Some(2024));

        let note = service
            .add_annotation(
                report.asset.id,
                AnnotationType::Note,
                Some(2),
                Some("repasar el capítulo".to_string()),
                None,
                None,
            )
            .unwrap();
        assert_eq!(note.annotation_type, AnnotationType::Note);
        let notes = service.list_annotations(report.asset.id).unwrap();
        assert_eq!(notes.len(), 1);
        service.delete_annotation(note.id).unwrap();
        assert!(
            service
                .list_annotations(report.asset.id)
                .unwrap()
                .is_empty()
        );
    }
}
