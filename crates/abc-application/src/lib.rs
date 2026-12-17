//! Application layer of P2P Academic & Book Commons (P2P ABC).
//!
//! Handbook §9: the frontend talks to the system only through explicit
//! application commands and typed events. Repository ports (traits) live on
//! this side of the boundary; infrastructure adapters (e.g. SQLite
//! repositories) implement them.
//!
//! TASK 001 created this crate as an empty, compiling skeleton only.
//! Application commands and ports land with TASK 003/004 — see DEVELOPMENT_TASKS.md.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    /// Skeleton smoke test: proves the crate compiles and links.
    /// Replaced by real application service tests in TASK 004.
    #[test]
    fn skeleton_compiles() {
        assert_eq!(1 + 1, 2);
    }
}
