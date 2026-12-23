//! Infrastructure adapters of P2P Academic & Book Commons (P2P ABC).
//!
//! Implements the ports defined in `abc-application`:
//! - [`sqlite::SqliteLibrary`] — SQLite repositories + migrations + FTS5 search.
//! - [`memory::InMemoryLibrary`] — in-memory repositories (tests/dev).
//! - [`store::FileObjectStore`] — content-addressed file object store.
//! - [`store::InMemoryObjectStore`] — in-memory object store (tests/dev).
//!
//! The library itself is never stored in SQLite: documents live in the
//! object store, SQLite keeps references (handbook §11). Integrity truth
//! lives in `storage_objects.verification_status` (C3).

#![forbid(unsafe_code)]

pub mod identity;
pub mod memory;
pub mod sqlite;
pub mod store;

pub use identity::{
    load_or_create_install_passphrase, DeviceRecord, DeviceRegistry, LocalIdentity,
    LEGACY_DEV_PASSPHRASE,
};
pub use memory::InMemoryLibrary;
pub use sqlite::SqliteLibrary;
pub use store::{cid_for_bytes, sha256_hex, FileObjectStore, InMemoryObjectStore};
