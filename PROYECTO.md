# P2P Academic & Book Commons (P2P ABC)

> Ficha del proyecto: propósito, roadmap y tareas. La editan el panel y los agentes.
> La fuente de verdad técnica es `MASTER_PROJECT_HANDBOOK.md` v1.1.0; el estado
> detallado vive en `STATUS.md` (esta ficha es el resumen para el panel).

## Propósito

Biblioteca digital local-first y P2P para libros, papers, revistas y tesis:
funciona 100 % sin conexión ni cuenta, con almacenamiento direccionado por
contenido (SHA-256/CIDv1), y capas opcionales posteriores de catálogo
distribuido, preservación comunitaria y sincronización privada cifrada.
Núcleo Rust + escritorio Tauri 2/React/TS + SQLite/FTS5. Sin blockchain,
sin incentivos financieros, sin nube obligatoria.

## Roadmap

- [x] **v0.0.1** — Milestone 0 / TASK 001: fundación del repositorio (17/12/2026)
  Workspace Rust con 4 crates esqueleto (domain, storage, library, application),
  docs + ADR-001…015 *Proposed*, CI fmt/clippy/test. Sin funcionalidad aún.
- [x] **v0.1.0** — Milestone 1 núcleo: biblioteca local offline (17/12/2026)
  Dominio (TASK 002) → SQLite/migraciones 0001–0003 (TASK 003) → servicios
  (TASK 004) → búsqueda FTS5 (TASK 005) → importación PDF/EPUB por magic
  bytes con CIDv1 (TASK 006 core) → export JSON/BibTeX/RIS + backup
  (TASK 008 parcial). Ejemplo ejecutable `minimal_library`; 23 tests.
  Pendiente: shell Tauri (001b), lector UI (007), extracción en worker (ADR-008).
- [ ] **v0.2.0** — Milestone 2–3: lector endurecido, manifiestos y content blocks
- [ ] **v0.3.0** — Milestone 4–5: red P2P (libp2p) y catálogo distribuido
- [ ] **v0.4.0** — Milestones 6–7: motor de preservación y colecciones comunitarias
- [ ] **v0.5.0** — Milestone 8: sincronización privada cifrada
- [ ] **v1.0.0** — Milestone 9: móvil

## Tareas

### En curso

### Pendientes

- TASK 007 resto — lector EPUB, capa de texto/búsqueda; ADR-013 sigue
  *Proposed* (lector PDF provisional con pdf.js ya funcional)
- TASK 006 resto — extracción de metadatos en worker aislado (ADR-008)
- Edición de metadatos, estado/favorito y anotaciones en el shell (17/12/2026)
- Lector PDF provisional (pdf.js): navegación por páginas + progreso (17/12/2026)
- CI de escritorio para macOS/Windows (Linux verificado; ADR-0016)
- TASK 006 resto — extracción de metadatos en worker aislado (ADR-008)
- TASK 008 resto — export de anotaciones y backup cifrado opcional
- Decidir licencia (ADR-011) y pasar el repo a público
  (repo creado: `blacknole/p2p-abc` privado, ramas subidas 17/12/2026;
  topología de pruebas PC↔NAS por Tailscale verificada)

### Hechas

- TASK 001 — Repository Foundation (17/12/2026)
- TASK 002 — Domain Model · TASK 003 — Migrations+SQLite · TASK 004 — Library services
- TASK 005 — Search · TASK 006 core — Import · TASK 008 parcial — Export/Backup (17/12/2026)
- TASK 001b — Shell Tauri 2 + React/TS con comando `ping` probado: frontend
  compila, la app arranca, CI Linux (17/12/2026; ADR-0016)
- UI de biblioteca en el shell: buscar/importar/listar/progreso sobre
  SQLite+CID reales en app-data (17/12/2026)
