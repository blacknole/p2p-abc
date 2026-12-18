# apps/desktop — Tauri 2 + React + TypeScript shell (TASK 001b)

Desktop presentation layer of P2P ABC. It is a thin adapter: the frontend
talks only to Tauri commands, and commands delegate to the application
layer (`abc-application`, later `abc-library` services) — never to SQLite
or the filesystem directly (handbook §9).

Current state: shell + minimal library screen + provisional PDF reader.
Commands: `ping`, `list_works` (optional search query), `work_assets`,
`import_bytes` (PDF/EPUB picked in the UI; title from file name for now),
`open_work`, `get_progress`, `save_progress`, `read_asset_bytes`,
`update_work_metadata`, `get_library_item`, `set_reading_status`,
`set_favorite`, `add_annotation`, `list_annotations`, `delete_annotation`.
The library lives under the OS app-data dir
(`<app_data>/p2p-abc/library.sqlite` + `objects-store/`). Explicit
loading/empty/error states throughout. The reader renders PDF with
pdf.js (`pdfjs-dist` 6.5.438; ADR-013 still *Proposed* — provisional
engine) including a text layer, in-document search and
selection-to-highlight annotations; EPUB renders with epub.js 0.3.93 and
CFI-based progress.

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
npm run tauri build --debug   # standalone bundles (.deb/.rpm/AppImage escape
                              # the dev-server dependency of plain cargo builds)
```

The Rust workspace root (`crates/…`) builds independently with
`cargo test --workspace` from the repository root.
