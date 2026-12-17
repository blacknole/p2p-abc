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
- [ ] **v0.1.0** — Milestone 1: biblioteca local offline (TASK 002–008)
  Modelo de dominio → SQLite/migraciones → servicios → búsqueda FTS5 →
  importación PDF/EPUB → lector → exportación/backup.
- [ ] **v0.2.0** — Milestone 2–3: lector endurecido, manifiestos y content blocks
- [ ] **v0.3.0** — Milestone 4–5: red P2P (libp2p) y catálogo distribuido
- [ ] **v0.4.0** — Milestones 6–7: motor de preservación y colecciones comunitarias
- [ ] **v0.5.0** — Milestone 8: sincronización privada cifrada
- [ ] **v1.0.0** — Milestone 9: móvil

## Tareas

### En curso

### Pendientes

- TASK 002 — Domain Model (`abc-domain`)
- TASK 001b — Desktop shell Tauri 2 + React/TS (versiones a verificar)
- TASK 003 — Database and Migrations (SQLite, handbook §12)
- TASK 004 — Local Library services
- TASK 005 — Search (FTS5)
- TASK 006 — Document Import (PDF/EPUB, CIDv1)
- TASK 007 — Reader · TASK 008 — Export and Backup
- Decidir licencia (ADR-011) y crear repo remoto en GitHub

### Hechas

- TASK 001 — Repository Foundation (17/12/2026)
