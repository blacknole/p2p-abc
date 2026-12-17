//! Domain layer of P2P Academic & Book Commons (P2P ABC).
//!
//! Handbook §8: entities, value objects, identifiers, rules and states.
//! This crate must never depend on SQLite, Tauri, React, libp2p or filesystem APIs.
//!
//! TASK 001 created this crate as an empty, compiling skeleton only.
//! The domain model itself (Work, Manifestation, DigitalAsset, Identifier,
//! ContentBlock type, Collection, Tag, Annotation and their value objects)
//! is implemented in TASK 002 — see DEVELOPMENT_TASKS.md.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    /// Skeleton smoke test: proves the crate compiles and links.
    /// Replaced by real domain validation tests in TASK 002.
    #[test]
    fn skeleton_compiles() {
        assert_eq!(1 + 1, 2);
    }
}
