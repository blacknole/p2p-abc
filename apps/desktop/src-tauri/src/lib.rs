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
use abc_domain::{DigitalAsset, ReadingProgress, RightsStatus, WorkId, WorkType};
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, ServiceError};
use abc_storage::{FileObjectStore, SqliteLibrary};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;

type Service = LibraryService<SqliteLibrary, FileObjectStore>;

pub struct AppState {
    service: Arc<Service>,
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
    // Until metadata editing exists, the work title comes from the file
    // name (extension stripped); authors/identifiers stay empty.
    let title = std::path::Path::new(filename)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Sin título")
        .to_string();
    let outcome = service
        .import_document(ImportRequest {
            data,
            original_filename: filename.to_string(),
            work: CreateWorkRequest {
                title,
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
            app.manage(AppState {
                service: Arc::new(LibraryService::new(store, objects)),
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
            save_progress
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
}
