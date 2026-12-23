use abc_storage::{load_or_create_install_passphrase, LocalIdentity, LEGACY_DEV_PASSPHRASE};

#[test]
fn install_passphrase_migrates_legacy_age_file() {
    let dir = tempfile::tempdir().unwrap();
    let age = dir.path().join("identity.age");
    let pass_file = dir.path().join("identity-passphrase.txt");
    // Legacy install: age encrypted with the dev default.
    let legacy = LocalIdentity::load_or_create(&age, LEGACY_DEV_PASSPHRASE).unwrap();
    let generated = load_or_create_install_passphrase(&pass_file, &age).unwrap();
    assert_ne!(generated, LEGACY_DEV_PASSPHRASE);
    // Same identity now decrypts under the generated passphrase.
    let migrated = LocalIdentity::load_or_create(&age, &generated).unwrap();
    assert_eq!(migrated.seed_bytes(), legacy.seed_bytes());
    // Persisted: second call returns the same passphrase.
    assert_eq!(
        load_or_create_install_passphrase(&pass_file, &age).unwrap(),
        generated
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&pass_file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
