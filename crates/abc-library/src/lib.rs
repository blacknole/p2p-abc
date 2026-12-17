//! Local library layer of P2P Academic & Book Commons (P2P ABC).
//!
//! Handbook §8/§7 (F-001): personal library, collections, tags, reading
//! progress, annotations and history — fully offline. Duplicate candidates
//! are only ever reported, never merged automatically (handbook §13);
//! merges are explicit, audited and reversible via `work_merges` (C5).
//!
//! TASK 001 created this crate as an empty, compiling skeleton only.
//! Library services are implemented in TASK 004 — see DEVELOPMENT_TASKS.md.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    /// Skeleton smoke test: proves the crate compiles and links.
    /// Replaced by real library service tests in TASK 004.
    #[test]
    fn skeleton_compiles() {
        assert_eq!(1 + 1, 2);
    }
}
