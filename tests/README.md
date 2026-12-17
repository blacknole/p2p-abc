# tests — workspace-level test suites

Home for cross-crate integration, network, security suites and fixtures
(handbook §10). Crate-local unit tests live in each crate's `src/` (and
`tests/` where needed) from the task that introduces the code.

Test obligations by area (AGENTS.md §16): critical domain operations,
security negative tests, network disconnection/malformed-message tests,
storage integrity/recovery, migration tests. A failing test is never
deleted to make CI pass.
