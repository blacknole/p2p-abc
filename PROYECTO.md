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

- **Red: el codec salta `validate()`** (`abc-network/src/codec.rs` deserializa
  CBOR directo): versión, caps de título/tracker y `MAX_SYNC_BYTES` no se
  exigen en recv; y la rama `Found` de Query inserta en catálogo/observaciones
  un envelope **sin `verify_envelope`** (`node.rs:1789`). Envenenado de
  catálogo y DoS por frames de 110 MB en sync.
- **mDNS no funciona en `main`**: el behaviour existe pero sus eventos nunca
  se manejan (sin dial ni seed a Kad). El arreglo está en la rama sin fusionar
  `agente/mdns-autoconnect` (a88f235, 44 commits por detrás): cherry-pick/rebase.
- **Doble identidad en escritorio**: el shell carga la identidad por keychain
  y `spawn_node` la recarga del fichero age (`load_or_create`): si divergen
  (keychain global no ligado al data-dir), manifiestos del shell y peer-id/
  sync del nodo usan semillas distintas y el sync emparejado se rechaza.
- **Bundle sin worker**: `tauri.conf.json` no empaqueta `pdf-inspector`
  (sin `externalBin`/`resources`): en la app instalada la extracción de
  metadatos falla en silencio y «Normalizar PDF» no puede funcionar.
- **DoS/memoria en el loop del nodo**: cada Query/QueryTitle entrante recomputa
  `local_envelopes` (todas las obras + una firma Ed25519 por asset, síncrono en
  el event loop, sin cooldown); `handle_transfer_request`/`handle_sync_request`
  leen/desencriptan en el mismo loop (age scrypt logN≤22 también para pushes de
  red → CPU/RAM por peticiones de cualquier peer). El relay demo guarda
  registros/títulos sin caps y escribe su clave privada con permisos por defecto.
- **Worker y trabajo en memoria sin techo real**: el lector de stdout del worker
  acumula sin límite (el cap se comprueba tras leer todo) y `zip_read_text`
  descomprime entradas EPUB sin límite (zip-bomb → OOM del worker). Sin sandbox
  de memoria (ADR-008 sigue Proposed).
- **Backup cifrado deja la BD en claro** en `/tmp` predecible
  (`backup_encrypted_to`, permisos por defecto, queda si el proceso muere);
  `restore_encrypted_from` trunca el destino antes de descifrar del todo.
- **Importación frágil**: pasos no transaccionales (objeto→obra→manifestación→
  asset) dejan obras fantasma si algo falla a mitad; `put_verified` se niega a
  sobrescribir un objeto corrupto existente (no se puede autocurar reimportando
  ni redescargando); la evacuación de preservación borra el asset pero deja la
  obra_received vacía en la biblioteca.
- **Frontend**: `import_bytes` hace `Array.from(Uint8Array)` (100 MiB → array de
  números JS, sin pre-check de `file.size`); sin tests ni lint; epubjs 0.3.93
  arrastra `@xmldom/xmldom` 0.7.13 con 15 advisories (npm audit: 1 high + 1
  moderate); `csp: null` + plugin `opener` sin uso en el webview que renderiza
  EPUBs descargados.
- **Deriva documental**: README (23 tests, «sin UI», crates no creados, ADRs
  Proposed), `workers/README` («nothing exists yet»), `SECURITY.md` (contacto
  TBD y «contenidos privados nunca expuestos», falso con la política ADR-012),
  esta ficha (roadmap M4–M5 y repo «privado») y `AGENTS.md` §14/§20 obsoletos
  frente a ADR-012. CI no corre los tests del shell ni auditoría de deps
  (cargo-audit/npm audit); faltan tests de migración desde esquema previo,
  del codec/connect-code y de todo el frontend. FTS se reconstruye entero en
  cada escritura de obra (O(N) por alta; O(N²) en importaciones masivas).
- **Passphrase de identidad por defecto en escritorio**
  (`p2p-abc-dev-passphrase` si falta `P2P_ABC_PASSPHRASE`, `lib.rs:777`):
  aceptable en dev, no en un binario repartido; sin UI de passphrase (ADR-014).

### Hechas

- TASK 001 — Repository Foundation (17/12/2026)
- TASK 002–005 — Dominio, SQLite/migraciones, servicios, búsqueda FTS5 (17/12/2026)
- TASK 006 — Importación CIDv1 + worker aislado de metadatos (17–18/12/2026)
- TASK 007 (provisional) — Lector PDF/EPUB, progreso, anotaciones (17–18/12/2026)
- TASK 008 — Export JSON/BibTeX/RIS/anotaciones + backup cifrado (17–18/12/2026)
- TASK 001b — Shell Tauri 2 + React/TS: biblioteca, metadatos, anotaciones (17–18/12/2026)
