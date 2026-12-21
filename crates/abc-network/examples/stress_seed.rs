//! TEMPORARY stress-test seeding harness (not shipped): imports a
//! list of PDF files into a fresh library data dir.
//! Usage: stress_seed <data-dir> <file.pdf> [file.pdf ...]
//! Prints `SEEDED <title> <cid>` per imported file.

use abc_domain::{RightsStatus, WorkType};
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_storage::{FileObjectStore, SqliteLibrary};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: stress_seed <data-dir> <file.pdf>...");
        std::process::exit(2);
    }
    let dir = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&dir).expect("create data dir");
    let service = LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects-store")).unwrap(),
    );
    let mut count = 0usize;
    for path in &args[2..] {
        let data = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let stem = std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("doc")
            .to_string();
        let outcome = service
            .import_document(ImportRequest {
                data,
                original_filename: format!("{stem}.pdf"),
                work: CreateWorkRequest {
                    title: stem.clone(),
                    subtitle: None,
                    abstract_text: Some("Stress corpus document.".to_string()),
                    publication_year: Some(2026),
                    language: Some("es".to_string()),
                    work_type: WorkType::Book,
                    authors: vec![NewAuthor {
                        display_name: "Stress Generator".to_string(),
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
            .unwrap_or_else(|e| panic!("import {path}: {e}"));
        let _ = service.set_distribution_consent(outcome.asset().id, true);
        println!("SEEDED {stem} {}", outcome.asset().cid);
        count += 1;
    }
    println!("SEEDED_TOTAL {count}");
}
