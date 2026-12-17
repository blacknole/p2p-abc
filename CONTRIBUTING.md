# Contributing

P2P ABC is built task by task (`DEVELOPMENT_TASKS.md`). The master handbook
(`MASTER_PROJECT_HANDBOOK.md` v1.1.0) and `AGENTS.md` are binding.

## Workflow

1. Execute tasks **sequentially**; do not start a task while an earlier one
   has failing critical tests.
2. Work on a branch named `agente/<short-slug>`; never commit straight to `main`.
3. Make the smallest complete change; describe intended changes, affected
   modules and risks before implementing (AGENTS.md §7).
4. Before finishing, all of these must pass:

   ```bash
   cargo fmt --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

5. Update docs in the same change (`STATUS.md`, `CHANGELOG.md`, module docs).
   Architecture changes require an ADR (`docs/ADR/0000-template.md`).
6. End with the completion report: **Summary · Changed files · Tests
   (commands + results) · Security · Limitations · Next steps** (AGENTS.md §19).

## Hard rules

- No fake functionality, no hardcoded sample data presented as real.
- No networking before the local foundation passes its acceptance tests.
- No secrets in the repository (see `SECURITY.md`).
- Dependency versions are verified against the registry — never invented
  (AGENTS.md §5). No unmaintained packages without approval.
- Never delete a failing test to pass CI (AGENTS.md §16).
