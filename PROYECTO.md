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

- [x] **v0.0.1** — Milestone 0: fundación (17/12/2026)
  Workspace Rust, docs, ADR-001…015, CI; shell Tauri 2 + React/TS (001b, ADR-0016).
- [x] **v0.1.0** — Milestone 1: biblioteca local offline completa (18/12/2026)
  Dominio → SQLite/migraciones → servicios → búsqueda FTS5 → importación
  PDF/EPUB con CIDv1 + worker aislado de metadatos → export (JSON/BibTeX/RIS/
  anotaciones) y backup (incl. cifrado) → UI de biblioteca en el shell.
- [~] **v0.2.0** — Milestone 2: lector endurecido (en curso)
  PDF con capa de texto/búsqueda y resaltados por selección; EPUB con
  progreso CFI. Motores provisionales (ADR-013 *Proposed*).
- [x] **v0.3.0** — Milestone 3: manifiestos firmados, content blocks, sweeps (18/12/2026)
- [ ] **v0.4.0** — Milestones 4–5: red P2P (libp2p) y catálogo distribuido
- [ ] **v0.5.0** — Milestones 6–7: motor de preservación y colecciones comunitarias
- [ ] **v0.6.0** — Milestone 8: sincronización privada cifrada
- [ ] **v1.0.0** — Milestone 9: móvil

## Tareas

### En curso

- Milestone 2: endurecer el lector (streaming de bytes, highlights con rectángulos)

### Pendientes

- Decidir ADR-013 (motor PDF: pdf.js provisional vs PDFium) y endurecer sandbox del worker (ADR-008)
- Milestone 4: protocolo CBOR + libp2p, transferencia PC↔NAS (requiere ADR-006)
- CI de escritorio para macOS/Windows (Linux verificado; ADR-0016)
- Publicar el repo cuando el dueño lo ordene (licencia AGPL-3.0 decidida
  e implementada ADR-011; repo `blacknole/p2p-abc` privado por decisión expresa)

#### Auditoría de cero (23/12/2026) — hallazgos sin corregir aún

### Hechas

- TASK 001 — Repository Foundation (17/12/2026)
- TASK 002–005 — Dominio, SQLite/migraciones, servicios, búsqueda FTS5 (17/12/2026)
- TASK 006 — Importación CIDv1 + worker aislado de metadatos (17–18/12/2026)
- TASK 007 (provisional) — Lector PDF/EPUB, progreso, anotaciones (17–18/12/2026)
- TASK 008 — Export JSON/BibTeX/RIS/anotaciones + backup cifrado (17–18/12/2026)
- TASK 001b — Shell Tauri 2 + React/TS: biblioteca, metadatos, anotaciones (17–18/12/2026)
