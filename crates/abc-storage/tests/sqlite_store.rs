//! TASK 003 acceptance: DB initializes from an empty directory, migrations
//! run, CRUD works, FK/CHECK constraints reject bad data, identifiers with
//! both/neither owner cannot exist (domain enforces it; SQL CHECK as backstop),
//! two editions can each hold their own ISBN, backup/restore round-trips.

use abc_application::{AuthorEntry, LibraryStore};
use abc_domain::*;
use abc_storage::SqliteLibrary;

fn sample_work() -> Work {
    Work {
        id: WorkId::new_v7(),
        title: "Operating Systems: Three Easy Pieces".to_string(),
        subtitle: None,
        abstract_text: Some("A free textbook on operating systems.".to_string()),
        publication_year: Some(2014),
        language: Some("en".to_string()),
        work_type: WorkType::Book,
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
    }
}

#[test]
fn init_from_empty_dir_and_crud_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.sqlite");
    let store = SqliteLibrary::open(&db_path).unwrap();

    let work = sample_work();
    let author = Author {
        id: AuthorId::new_v7(),
        display_name: "Remzi H. Arpaci-Dusseau".to_string(),
        given_name: Some("Remzi".to_string()),
        family_name: Some("Arpaci-Dusseau".to_string()),
        orcid: None,
    };
    store
        .create_work(
            &work,
            &[AuthorEntry {
                author,
                order: 0,
                role: "author".to_string(),
            }],
            &[],
        )
        .unwrap();

    let bundle = store.get_work(&work.id).unwrap().unwrap();
    assert_eq!(bundle.work, work);
    assert_eq!(bundle.authors.len(), 1);
    assert_eq!(
        bundle.authors[0].author.display_name,
        "Remzi H. Arpaci-Dusseau"
    );

    // Reopening the same file applies no migration twice and keeps the data.
    drop(store);
    let reopened = SqliteLibrary::open(&db_path).unwrap();
    assert_eq!(
        reopened.get_work(&work.id).unwrap().unwrap().work.title,
        "Operating Systems: Three Easy Pieces"
    );
}

#[test]
fn foreign_key_violation_is_rejected() {
    let store = SqliteLibrary::open_in_memory().unwrap();
    let orphan = Manifestation {
        id: ManifestationId::new_v7(),
        work_id: WorkId::new_v7(), // does not exist
        edition: None,
        version_label: None,
        publisher: None,
        publication_date: None,
        language: None,
        license: None,
        rights_status: RightsStatus::Unknown,
        created_at: 1_700_000_000,
    };
    assert!(store.create_manifestation(&orphan).is_err());
}

#[test]
fn two_editions_can_each_hold_their_own_isbn() {
    let store = SqliteLibrary::open_in_memory().unwrap();
    let work = sample_work();
    store.create_work(&work, &[], &[]).unwrap();

    let edition = |isbn13: &str| {
        let manifestation = Manifestation {
            id: ManifestationId::new_v7(),
            work_id: work.id,
            edition: None,
            version_label: None,
            publisher: None,
            publication_date: None,
            language: None,
            license: None,
            rights_status: RightsStatus::Unknown,
            created_at: 1_700_000_000,
        };
        let identifier = Identifier::new(
            IdentifierOwner::Manifestation(manifestation.id),
            IdentifierType::Isbn13,
            isbn13,
            None,
        )
        .unwrap();
        (manifestation, identifier)
    };

    let (first, first_isbn) = edition("978-0-13-468599-1");
    let (second, second_isbn) = edition("978-0-306-40615-7");
    store
        .create_manifestation_with_identifiers(&first, &[first_isbn])
        .unwrap();
    store
        .create_manifestation_with_identifiers(&second, &[second_isbn])
        .unwrap();

    assert_eq!(store.list_manifestations(&work.id).unwrap().len(), 2);
    let found = store
        .find_identifiers(IdentifierType::Isbn13, "9780134685991")
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].owner.manifestation_id(), Some(first.id));
}

#[test]
fn duplicate_identifier_for_same_owner_is_rejected() {
    let store = SqliteLibrary::open_in_memory().unwrap();
    let work = sample_work();
    let identifier = Identifier::new(
        IdentifierOwner::Work(work.id),
        IdentifierType::Doi,
        "10.1000/xyz123",
        None,
    )
    .unwrap();
    store
        .create_work(&work, &[], std::slice::from_ref(&identifier))
        .unwrap();
    assert!(store.add_identifier(&identifier).is_err());
}

#[test]
fn encrypted_backup_roundtrip_and_wrong_passphrase_fails() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteLibrary::open(dir.path().join("main.sqlite")).unwrap();
    let work = sample_work();
    store.create_work(&work, &[], &[]).unwrap();

    let encrypted = dir.path().join("backup.age");
    store
        .backup_encrypted_to(&encrypted, "correct horse battery staple")
        .unwrap();
    // The encrypted file must not contain the plaintext title.
    let bytes = std::fs::read(&encrypted).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Three Easy Pieces"));

    let restored_path = dir.path().join("restored.sqlite");
    let restored = SqliteLibrary::restore_encrypted_from(
        &encrypted,
        "correct horse battery staple",
        &restored_path,
    )
    .unwrap();
    assert_eq!(restored.get_work(&work.id).unwrap().unwrap().work, work);

    let bad_path = dir.path().join("bad.sqlite");
    std::fs::write(&bad_path, b"sentinel").unwrap();
    assert!(SqliteLibrary::restore_encrypted_from(&encrypted, "wrong", &bad_path).is_err());
    // A failed restore must never truncate the destination.
    assert_eq!(std::fs::read(&bad_path).unwrap(), b"sentinel");
}

#[test]
fn backup_and_restore_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteLibrary::open(dir.path().join("main.sqlite")).unwrap();
    let work = sample_work();
    store.create_work(&work, &[], &[]).unwrap();

    let backup_path = dir.path().join("backup.sqlite");
    store.backup_to(&backup_path).unwrap();

    let restored = SqliteLibrary::open(&backup_path).unwrap();
    let bundle = restored.get_work(&work.id).unwrap().unwrap();
    assert_eq!(bundle.work, work);
}
