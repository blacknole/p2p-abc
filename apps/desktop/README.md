# apps/desktop — Tauri 2 + React + TypeScript shell (TASK 001b)

Desktop presentation layer of P2P ABC. It is a thin adapter: the frontend
talks only to Tauri commands, and commands delegate to the application
layer (`abc-application`, later `abc-library` services) — never to SQLite
or the filesystem directly (handbook §9).

Current state: **shell only**. One command exists — `ping` — proving the
frontend → application-command path, with explicit idle/loading/error UI
states. Library screens arrive with the reader milestone (TASK 007).

Versions are pinned in `package-lock.json` /
`src-tauri/Cargo.lock` and recorded in `docs/ADR/0016-tauri-shell-versions.md`.

## Develop

System prerequisites (Ubuntu 24.04 example): `libwebkit2gtk-4.1-dev`,
`libgtk-3-dev`, `libsoup-3.0-dev`, `librsvg2-dev`,
`libayatana-appindicator3-dev`, plus Node ≥ 20 and the repo-pinned Rust
toolchain.

```bash
npm install
npm run tauri dev     # hot-reload desktop app
npm run build         # tsc (strict) + vite production frontend build
cargo build --manifest-path src-tauri/Cargo.toml   # backend only
```

The Rust workspace root (`crates/…`) builds independently with
`cargo test --workspace` from the repository root.
