//! Desktop shell of P2P Academic & Book Commons (TASK 001b + library UI).
//!
//! Thin presentation adapter (handbook §9): the frontend talks only to
//! Tauri commands, and every command delegates to `abc-library` services
//! over `abc-application` ports backed by SQLite + the CID object store
//! under the OS app-data directory. The shell never touches SQL or files
//! directly, except reading the bytes of a file the user picked in the UI
//! (handed to the import service, which validates and stores them).

#![forbid(unsafe_code)]

use abc_application::{LibraryStore, SearchFilters, WorkBundle};
use abc_domain::{
    Annotation, AnnotationType, DigitalAsset, LibraryItem, ReadingProgress, ReadingStatus,
    RightsStatus, WorkId, WorkType,
};
use abc_library::{
    CollectionImportReport, CreateWorkRequest, ImportRequest, LibraryService, ServiceError,
    SweepReport, SyncReport,
};
use abc_metadata::{CollectionEnvelope, ManifestEnvelope};
use abc_storage::{FileObjectStore, LocalIdentity, SqliteLibrary};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;

type Service = LibraryService<SqliteLibrary, FileObjectStore>;

pub struct AppState {
    service: Arc<Service>,
    identity: Arc<LocalIdentity>,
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
        .export_sync_encrypted(&passphrase)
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
    state
        .service
        .import_sync_encrypted(&ciphertext, &passphrase)
        .map_err(err)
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
            // Interim custody (ADR-014 pending a keychain/passphrase UI):
            // passphrase from the environment, dev default with a warning.
            let passphrase = std::env::var("P2P_ABC_PASSPHRASE")
                .unwrap_or_else(|_| "p2p-abc-dev-passphrase".to_string());
            if std::env::var("P2P_ABC_PASSPHRASE").is_err() {
                eprintln!(
                    "WARNING: P2P_ABC_PASSPHRASE not set; using the dev default identity passphrase"
                );
            }
            let identity = LocalIdentity::load_or_create(root.join("identity.age"), &passphrase)
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            app.manage(AppState {
                service: Arc::new(LibraryService::new(store, objects)),
                identity: Arc::new(identity),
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
            create_manifest,
            verification_sweep,
            export_signed_collection,
            import_signed_collection,
            export_sync_hex,
            import_sync_hex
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
