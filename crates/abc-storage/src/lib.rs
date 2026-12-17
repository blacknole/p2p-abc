//! Infrastructure storage layer of P2P Academic & Book Commons (P2P ABC).
//!
//! Handbook §8/§10: content-addressed object storage — objects, quotas,
//! recovery and integrity. The library itself is never stored in SQLite;
//! PDFs/EPUBs live in this store and SQLite only keeps references (handbook §11).
//! Integrity truth lives in `storage_objects.verification_status` (handbook §12, C3).
//!
//! TASK 001 created this crate as an empty, compiling skeleton only.
//! Ports, the object store and SQLite persistence adapters land in TASK 003
//! and TASK 006 — see DEVELOPMENT_TASKS.md.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    /// Skeleton smoke test: proves the crate compiles and links.
    /// Replaced by real storage integrity/recovery tests in TASK 003/006.
    #[test]
    fn skeleton_compiles() {
        assert_eq!(1 + 1, 2);
    }
}
