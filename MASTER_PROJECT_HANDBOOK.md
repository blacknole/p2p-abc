# P2P ACADEMIC & BOOK COMMONS — MASTER PROJECT HANDBOOK

Documento maestro para agentes de desarrollo

- **Versión:** 1.1.0 (corrige 1.0.0; ver `CHANGELOG.md` y sección "Correcciones respecto a 1.0.0")
- **Fecha:** diciembre de 2026
- **Estado:** especificación inicial de desarrollo
- **Tipo:** proyecto open source
- **Arquitectura:** local-first / P2P híbrida
- **Backend central obligatorio:** ninguno
- **Plataformas objetivo:** Windows, Linux, macOS y, más adelante, Android/iOS
- **Idioma:** inglés en el código; español/inglés en la interfaz

---

## Correcciones respecto a 1.0.0

| # | Problema en 1.0.0 | Corrección en 1.1.0 |
|---|---|---|
| C1 | `identifiers` colgaba solo de `works` con `UNIQUE(type, value)`: un ISBN (que identifica una *edición*) no podía convivir con otro ISBN de otra edición de la misma obra, y dos obras con el mismo DOI erróneo eran imposibles de registrar. Contradecía F-002. | Los identificadores pueden colgar de una obra **o** de una manifestación (`CHECK` de exactamente un propietario). La unicidad es **por propietario**; las coincidencias globales se detectan como *candidatos a duplicado*, nunca se fusionan solas. |
| C2 | `abc-protocol` aparecía en el árbol del repositorio pero no en la sección de módulos. | Añadido a la sección 8. |
| C3 | Tres lugares con `verification_status` (assets, storage_objects, preservación) sin fuente de verdad. | Fuente de verdad única de integridad: `storage_objects.verification_status`. `digital_assets` no duplica el estado. Los recibos de preservación son entidades distintas que referencian una verificación. |
| C4 | `storage_objects` tenía una sola `storage_class`, incompatible con "clases independientes" (un CID puede ser PERSONAL y PINNED a la vez). | Nueva tabla `storage_object_classes` (CID + clase). El borrado solo es posible si no queda ninguna clase protectora. |
| C5 | `works.canonical_id` sin definición. | Eliminado. La fusión de obras se modela explícitamente con `work_merges` (reversible, auditada). |
| C6 | Etiquetas, progreso de lectura y marcadores aparecían en hitos/UI pero no en el modelo. | Añadidas `tags`, `work_tags`, `reading_progress`; los marcadores son `annotations` con `annotation_type = 'bookmark'`. |
| C7 | `ContentBlock` aparecía en AGENTS.md sin definición. | Definido en la sección 12.1; tabla diferida al Milestone 3. |
| C8 | Formato de CID sin especificar. | CIDv1, codec `raw`, multihash `sha2-256` (ver ADR-005). |
| C9 | Tipo de timestamp ambiguo. | `INTEGER` = segundos Unix UTC. |
| C10 | `library_items` permitía varias filas por obra. | `UNIQUE(work_id)`. |
| C11 | Estados sin `CHECK` en el SQL de ejemplo pese a exigirlos. | Añadidos `CHECK` en el esquema. |
| C12 | Faltaban riesgos técnicos conocidos (sandboxing multiplataforma, motor de PDF, almacenamiento de claves). | Nueva sección 13 (riesgos) y ADR adicionales 013–015. |
| C13 | La sección de documentación externa contenía restos de pies de imagen. | Sustituida por lista limpia (sección 40). |

---

# PARTE I. INSTRUCCIONES GENERALES

## 1. Qué estamos construyendo

P2P Academic & Book Commons es una aplicación de biblioteca digital universal que combina: gestor bibliográfico, lector de documentos, catálogo bibliográfico, red P2P, almacenamiento distribuido, preservación documental, colecciones comunitarias y sincronización privada.

El propósito es una biblioteca digital que funcione sin servidores centrales y cuya conservación dependa de la colaboración voluntaria de sus participantes. Cada instalación es una biblioteca autónoma y, opcionalmente, un nodo de la red. **La aplicación debe seguir siendo útil aunque el usuario no participe en la red P2P.**

## 2. Decisiones de producto inamovibles

El agente respetará estas decisiones salvo autorización expresa del propietario.

| Decisión | Valor |
|---|---|
| Alcance | Libros, papers, revistas, tesis, documentos |
| Arquitectura | Local-first |
| Red | P2P híbrida |
| Preservación | Automática y comunitaria (voluntaria) |
| Núcleo | Rust |
| Escritorio | Tauri 2 + React + TypeScript |
| Base de datos | SQLite |
| Búsqueda | SQLite FTS5 |
| P2P | rust-libp2p |
| Identidad de nodo | Ed25519 |
| Hash documental | SHA-256 |
| Identificador de contenido | CIDv1 (raw + sha2-256) |
| Serialización de protocolos | CBOR determinista (RFC 8949 §4.2) |
| Servicios centrales | Opcionales |
| Privacidad | Por defecto |
| Sincronización | Privada y cifrada de extremo a extremo |
| Incentivos financieros | No |
| Blockchain | No |
| Dependencia obligatoria de nube | No |

## 3. Principios de ingeniería

1. No implementar una funcionalidad sin definición verificable.
2. No introducir dependencias innecesarias ni duplicar lo que ya hacen bibliotecas maduras.
3. No mezclar lógica de negocio con interfaz.
4. El frontend no accede directamente al sistema de archivos ni a SQLite.
5. No exponer información privada en los protocolos P2P.
6. No confiar en archivos ni metadatos de terceros.
7. Un archivo no está disponible hasta comprobar su integridad.
8. No eliminar automáticamente contenido fijado por el usuario.
9. No afirmar que una réplica está preservada sin evidencia verificable.
10. No simular funcionalidades no implementadas.
11. Toda operación que modifique o borre documentos es transaccional y recuperable.
12. Las migraciones nunca destruyen información existente.

## 4. Protocolo de trabajo del agente

Ciclo: inspeccionar repositorio → leer documentación pertinente → identificar tareas → proponer plan pequeño → implementar → ejecutar pruebas → revisar errores y seguridad → actualizar documentación → resumir → esperar aprobación si hay cambio arquitectónico. **Que compile no significa que esté terminado.**

## 5. Restricciones

El agente no puede: introducir telemetría obligatoria; incorporar publicidad; enviar historiales de lectura a servicios externos; subir automáticamente archivos privados; compartir documentos sin permiso de distribución confirmado; ejecutar documentos importados; procesar PDFs no confiables con acceso libre al sistema de archivos; guardar claves privadas en texto plano; introducir secretos en el repositorio; depender de APIs propietarias de forma indispensable; sustituir componentes arquitectónicos sin documentar el motivo.

---

# PARTE II. PRD

## 6. Usuarios objetivo

- **A. Lector individual:** importación, lectura, colecciones, notas, búsqueda, exportación. No necesita P2P.
- **B. Investigador:** DOI, ISBN, BibTeX, RIS, metadatos, anotaciones, comparación de versiones, búsqueda bibliográfica.
- **C. Colaborador de red:** cuotas, caché, preservación, estado de peers, control de tráfico, estadísticas.
- **D. Archivista comunitario:** crear colecciones, firmar manifiestos, publicar prioridades, supervisar réplicas, auditar integridad.

## 7. Funcionalidades obligatorias

**F-001 Biblioteca local.** Importación sin conexión; metadatos editables; documentos accesibles tras reiniciar; los errores de importación no corrompen la biblioteca.

**F-002 Identidad documental.** Obras, manifestaciones y archivos por separado. Una obra tiene varias ediciones; una edición varios archivos; cada archivo un CID verificable; las coincidencias bibliográficas **no fusionan** versiones automáticamente.

**F-003 Visor.** PDF y EPUB: navegación, búsqueda, marcadores, resaltados, notas, restauración de posición, sin ejecución de scripts ni acciones externas.

**F-004 Catálogo.** Búsqueda por título, autor, DOI, ISBN y texto indexado; offline; resultados agrupados por obra; distinción local/remoto; disponibilidad con fecha de observación; sin cifras inventadas.

**F-005 Transferencias P2P.** Integridad verificada, reanudables, control de ancho de banda, cancelación, gestión de errores, sin servidor central de almacenamiento.

**F-006 Preservación.** Identificar documentos escasos y priorizar su almacenamiento; fijados nunca expulsados; tareas con estados; copias verificadas ≠ anunciadas; compromisos con caducidad; cuotas respetadas.

**F-007 Colecciones comunitarias.** Colecciones firmadas, versionadas, verificables, rechazables; sin permisos sobre la biblioteca privada.

**F-008 Sincronización privada.** Emparejamiento, revocación, E2E, resolución de conflictos, exportación de recuperación.

**F-009 Exportación.** Bibliografía abierta, anotaciones, colecciones, backup de base de datos, backup cifrado opcional, restauración comprobable.

---

# PARTE III. ARQUITECTURA

## 8. Módulos (crates)

| Crate | Responsabilidad |
|---|---|
| `abc-domain` | Entidades, value objects, identificadores, reglas, estados. Sin SQLite, Tauri ni libp2p. |
| `abc-library` | Biblioteca personal, colecciones, etiquetas, lecturas, anotaciones, historial. |
| `abc-storage` | Almacenamiento por contenido, objetos, cuotas, recuperación, integridad. |
| `abc-document` | Importación, inspección, extracción, procesamiento, validación, conversión. |
| `abc-metadata` | Modelos bibliográficos, identificadores externos, normalización, deduplicación, manifiestos. |
| `abc-search` | Índices, búsqueda, ranking local, consultas distribuidas, adaptadores bibliográficos. |
| `abc-network` | libp2p, identidad de peer, DHT, conectividad, transferencias, descubrimiento. |
| `abc-protocol` | **Tipos de mensaje, esquemas CBOR, versionado y validación de protocolos** (independiente de libp2p). |
| `abc-preservation` | Riesgo de pérdida, políticas, tareas, reservas, verificaciones, expulsión. |
| `abc-identity` | Identidades criptográficas, firmas, claves, revocaciones. |
| `abc-sync` | Dispositivos autorizados, eventos, cifrado, resolución de conflictos. |
| `abc-application` | Casos de uso, coordinación, permisos, eventos, interfaces entre módulos. |

Los crates de red/preservación/sync **no se crean** hasta su hito (principio: sin abstracciones especulativas). En TASK 001 solo se crean los necesarios para el Milestone 1.

## 9. Reglas de dependencia

```
Frontend → Application → Domain ← Ports (traits) ← Infrastructure adapters
```

La infraestructura implementa traits definidos por capas superiores (p. ej. `WorkRepository`: `SqliteWorkRepository`, `InMemoryWorkRepository`). El dominio no sabe cuál se usa.

## 10. Organización del repositorio

```
p2p-abc/
├── AGENTS.md  README.md  CONTRIBUTING.md  SECURITY.md  LICENSE  CHANGELOG.md  STATUS.md
├── Cargo.toml  Cargo.lock  rust-toolchain.toml  rustfmt.toml  clippy.toml
├── apps/desktop/            # Tauri 2 (src-tauri) + frontend React/TS
│   └── mobile/              # Milestone 9
├── crates/                  # ver sección 8
├── workers/                 # pdf-inspector, pdf-rebuilder, epub-validator (proceso aislado)
├── protocols/               # especificaciones de protocolo (texto + CDDL)
├── database/migrations/     # SQL numerado
├── docs/                    # PRODUCT, ARCHITECTURE, DATABASE, SECURITY, NETWORK,
│                            # PRESERVATION, DOCUMENT_PROCESSING, SYNC, UX, ROADMAP, ADR/, runbooks/
├── tests/                   # integration, network, security, fixtures
└── scripts/
```

> Nota: se elimina el directorio `frontend/` separado de 1.0.0; el frontend vive en `apps/desktop/` para evitar duplicidad con Tauri.

## 11. Convenciones de base de datos

SQLite; `PRAGMA foreign_keys = ON` en cada conexión; WAL cuando proceda; migraciones numeradas (`NNNN_nombre.sql`); timestamps `INTEGER` en segundos Unix UTC; UUID v7 (texto) para entidades locales; CID (texto multibase base32) para contenido; transacciones en operaciones compuestas; `CHECK` para estados y categorías; PDFs/EPUBs **nunca** como BLOB en la base principal (solo referencias).

## 12. Modelo de datos mínimo del MVP (corregido)

```sql
CREATE TABLE works (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL CHECK(length(title) > 0),
    subtitle TEXT,
    abstract TEXT,
    publication_year INTEGER CHECK(publication_year IS NULL OR publication_year BETWEEN -3000 AND 3000),
    language TEXT,                       -- BCP 47
    work_type TEXT NOT NULL CHECK(work_type IN
        ('book','article','journal','thesis','report','chapter','other')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE work_merges (               -- fusión explícita, auditada y reversible (C5)
    id TEXT PRIMARY KEY,
    source_work_id TEXT NOT NULL REFERENCES works(id),
    target_work_id TEXT NOT NULL REFERENCES works(id),
    reason TEXT NOT NULL,
    merged_at INTEGER NOT NULL,
    reverted_at INTEGER,
    CHECK(source_work_id <> target_work_id)
);

CREATE TABLE authors (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    given_name TEXT,
    family_name TEXT,
    orcid TEXT
);

CREATE TABLE work_authors (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    author_id TEXT NOT NULL REFERENCES authors(id),
    author_order INTEGER NOT NULL CHECK(author_order >= 0),
    role TEXT NOT NULL DEFAULT 'author',
    PRIMARY KEY (work_id, author_id, role)
);

CREATE TABLE manifestations (
    id TEXT PRIMARY KEY,
    work_id TEXT NOT NULL REFERENCES works(id),
    edition TEXT,
    version_label TEXT,
    publisher TEXT,
    publication_date TEXT,               -- ISO 8601 parcial (YYYY, YYYY-MM, YYYY-MM-DD)
    language TEXT,
    license TEXT,                        -- SPDX o texto libre
    rights_status TEXT NOT NULL DEFAULT 'unknown' CHECK(rights_status IN
        ('private','public_domain','open_license','authorized_distribution','unknown','restricted')),
    created_at INTEGER NOT NULL
);

-- C1: el identificador pertenece a una obra O a una manifestación.
CREATE TABLE identifiers (
    id TEXT PRIMARY KEY,
    work_id TEXT REFERENCES works(id) ON DELETE CASCADE,
    manifestation_id TEXT REFERENCES manifestations(id) ON DELETE CASCADE,
    identifier_type TEXT NOT NULL CHECK(identifier_type IN
        ('doi','isbn10','isbn13','issn','arxiv','pmid','orcid','oclc','url','other')),
    identifier_value TEXT NOT NULL,      -- normalizado (p. ej. ISBN-13 sin guiones, DOI en minúsculas)
    source TEXT,
    verified_status TEXT NOT NULL DEFAULT 'unverified' CHECK(verified_status IN
        ('unverified','format_valid','source_confirmed','conflicting')),
    CHECK((work_id IS NULL) <> (manifestation_id IS NULL))   -- exactamente un propietario
);
CREATE UNIQUE INDEX ux_identifiers_work ON identifiers(work_id, identifier_type, identifier_value)
    WHERE work_id IS NOT NULL;
CREATE UNIQUE INDEX ux_identifiers_manifestation ON identifiers(manifestation_id, identifier_type, identifier_value)
    WHERE manifestation_id IS NOT NULL;
CREATE INDEX ix_identifiers_lookup ON identifiers(identifier_type, identifier_value);  -- detección de duplicados

CREATE TABLE digital_assets (
    id TEXT PRIMARY KEY,
    manifestation_id TEXT NOT NULL REFERENCES manifestations(id),
    cid TEXT NOT NULL REFERENCES storage_objects(cid),
    format TEXT NOT NULL CHECK(format IN ('pdf','epub')),
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    original_filename TEXT,              -- informativo, nunca identidad
    original_hash TEXT,                  -- SHA-256 del archivo tal como se importó
    processing_status TEXT NOT NULL CHECK(processing_status IN
        ('imported','inspected','processed','rejected')),
    distribution_consent INTEGER NOT NULL DEFAULT 0 CHECK(distribution_consent IN (0,1)),
    created_at INTEGER NOT NULL,
    UNIQUE(manifestation_id, cid)
);
-- C3: sin verification_status aquí; la integridad vive en storage_objects.

CREATE TABLE storage_objects (
    cid TEXT PRIMARY KEY,
    file_path TEXT NOT NULL,             -- relativa a la raíz del almacén; nunca absoluta
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    verification_status TEXT NOT NULL CHECK(verification_status IN
        ('pending','verified','failed','missing')),
    last_verified_at INTEGER,
    created_at INTEGER NOT NULL
);

-- C4: clases independientes; un CID puede tener varias.
CREATE TABLE storage_object_classes (
    cid TEXT NOT NULL REFERENCES storage_objects(cid),
    storage_class TEXT NOT NULL CHECK(storage_class IN
        ('PERSONAL','PINNED','PRESERVATION','CACHE','TEMPORARY')),
    assigned_at INTEGER NOT NULL,
    PRIMARY KEY (cid, storage_class)
);

CREATE TABLE library_items (
    id TEXT PRIMARY KEY,
    work_id TEXT NOT NULL UNIQUE REFERENCES works(id),   -- C10
    reading_status TEXT NOT NULL DEFAULT 'pending' CHECK(reading_status IN
        ('pending','reading','read','abandoned')),
    is_favorite INTEGER NOT NULL DEFAULT 0 CHECK(is_favorite IN (0,1)),
    is_pinned INTEGER NOT NULL DEFAULT 0 CHECK(is_pinned IN (0,1)),
    date_added INTEGER NOT NULL,
    last_opened_at INTEGER
);

CREATE TABLE reading_progress (          -- C6
    asset_id TEXT PRIMARY KEY REFERENCES digital_assets(id) ON DELETE CASCADE,
    position_data TEXT NOT NULL,         -- JSON: página / CFI EPUB
    percent REAL CHECK(percent IS NULL OR (percent >= 0 AND percent <= 100)),
    updated_at INTEGER NOT NULL
);

CREATE TABLE collections (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) > 0),
    description TEXT,
    visibility TEXT NOT NULL DEFAULT 'private' CHECK(visibility IN ('private','shared','public')),
    created_at INTEGER NOT NULL
);

CREATE TABLE collection_items (
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    work_id TEXT NOT NULL REFERENCES works(id),
    position INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(collection_id, work_id)
);

CREATE TABLE tags (                      -- C6
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE work_tags (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (work_id, tag_id)
);

CREATE TABLE annotations (
    id TEXT PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES digital_assets(id) ON DELETE CASCADE,
    page_number INTEGER CHECK(page_number IS NULL OR page_number >= 0),
    anchor_data TEXT,
    annotation_type TEXT NOT NULL CHECK(annotation_type IN ('highlight','note','bookmark')),
    content TEXT,
    color TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE transfer_jobs (
    id TEXT PRIMARY KEY,
    asset_cid TEXT NOT NULL,
    direction TEXT NOT NULL CHECK(direction IN ('download','upload')),
    status TEXT NOT NULL CHECK(status IN
        ('pending','running','paused','verifying','completed','cancelled','failed')),
    bytes_transferred INTEGER NOT NULL DEFAULT 0 CHECK(bytes_transferred >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
```

Además: una tabla virtual FTS5 (`works_fts`) sobre título, subtítulo, abstract y autores, reconstruible desde las tablas base (TASK 005). `transfer_jobs` y `storage_object_classes` se pueblan a partir de los Milestones 3–4.

### 12.1 Content block (definición, C7)

Un *content block* es un fragmento direccionable por contenido de un asset (chunk de longitud fija o definido por contenido) usado para transferencia reanudable y verificación parcial. Se modela con una tabla `content_blocks(asset_cid, index, block_hash, offset, length)` en el Milestone 3/4. No se crea antes.

## 13. Reglas de integridad y riesgos conocidos

Índices de identificadores, búsqueda y estados; claves foráneas; unicidades; validación de tamaños; migraciones reversibles cuando sea viable; pruebas de migración desde cada versión publicada. **La deduplicación nunca se basa solo en títulos**: usa identificadores normalizados, CID y similitud con revisión humana.

Riesgos técnicos que exigen un ADR antes de implementar:

1. **Sandboxing multiplataforma** (ADR-008): Linux (seccomp/landlock/namespaces), macOS (sandbox profiles), Windows (AppContainer / job objects). El requisito "sin red ni sistema de archivos general" no es trivial en las tres; definir el modelo mínimo por plataforma.
2. **Motor PDF** (ADR-013): pdf.js en el webview vs. PDFium en proceso aislado. Afecta a seguridad y a anotaciones.
3. **Almacenamiento de claves** (ADR-014): keychain del sistema vs. cifrado con passphrase.
4. **Privacidad en DHT** (ADR-006): las consultas DHT revelan intereses; evaluar anuncios por CID sin metadatos y límites de correlación.
5. **Anti-Sybil / diversidad de réplicas** (ADR-009): "diversidad estimada de nodos" necesita una definición operativa.
6. **Derechos y distribución** (ADR-012): el sistema no determina licencias; solo registra declaraciones del usuario o de fuentes.
7. **Licencia** (ADR-011): decidir antes de aceptar contribuciones externas.

---

# PARTE V. PROTOCOLOS P2P

## 14. Protocolos

| Protocolo | Identificador |
|---|---|
| Identity | `/abc/identity/1.0.0` |
| Catalog | `/abc/catalog/1.0.0` |
| Transfer | `/abc/transfer/1.0.0` |
| Preservation | `/abc/preservation/1.0.0` |
| Collections | `/abc/collections/1.0.0` |
| Sync | `/abc/sync/1.0.0` |

## 15. Reglas de mensaje

Todo mensaje: versión, tipo, id cuando proceda, payload tipado, límites de tamaño, validación de campos, caducidad cuando corresponda, firma cuando sea necesaria. Sin rutas locales, secretos ni historiales. Independientes de la UI. Los esquemas se definen en CDDL en `protocols/`.

## 16. Identidad de nodo

Peer ID, clave pública, capacidades, versión de protocolo, direcciones observadas, estado de conectividad. La clave privada nunca se comparte.

## 17. Catálogo distribuido

Referencias públicas que los nodos deciden anunciar; no es copia de la biblioteca personal. Estados: `unknown, announced, observed, available, partial, unavailable, expired`. Las señales llevan timestamp y vencimiento.

## 18. Transferencias

Inicio, progreso, pausa, reanudación, cancelación, verificación, finalización, error. Nada entra en almacenamiento permanente sin verificación. Sujetas a permisos y políticas de distribución.

## 19. Estados de preservación

`proposed, queued, accepted, storing, verified, expired, released, failed`. Reserva aceptada ≠ copia preservada. La confirmación se basa en contenido verificado.

---

# PARTE VI. MOTOR DE PRESERVACIÓN

## 20–23. Objetivo, variables, reglas y algoritmo

Asignar almacenamiento voluntario a documentos con disponibilidad estimada insuficiente, combinando riesgo automático, prioridades comunitarias y preferencias personales.

Variables: copias verificadas, peers observados, antigüedad de observaciones, diversidad de nodos, tamaño, dificultad de recuperación, prioridad comunitaria y personal. Las señales no verificadas nunca cuentan como réplicas.

Reglas: nunca expulsar fijados; no superar cuotas; no descargar contenido no autorizado; respetar límite de tamaño; **dos dispositivos de la misma instalación/identidad no son dos réplicas independientes**; registrar el motivo de cada decisión; contribución desactivable; sin penalizar desconexiones; sin obligaciones económicas.

Algoritmo inicial: determinista y explicable, sin IA. Evalúa necesidad de réplicas, confianza de señales, cuota, coste, prioridad comunitaria y preferencias, y emite un registro explicativo por decisión:

```
Documento: <cid>
Estado: vulnerable
Motivos: dos copias verificadas · observaciones recientes insuficientes · diversidad baja · colección prioritaria
Acción: añadir a cola de preservación
Resultado: pendiente de capacidad disponible
```

---

# PARTE VII. SEGURIDAD

## 24–26. Aislamiento y pipeline

Los documentos importados son entradas no confiables; ningún PDF/EPUB se ejecuta con privilegios del usuario.

```
Import → Identify Format → Inspect → Sandboxed Processing → Rebuild/Normalize → Validate → Hash → Manifest → Publish if Authorized
```

Requisitos: sin red durante el procesamiento; sin acceso general al sistema de archivos; límites de memoria y tiempo; aislamiento por proceso; validación independiente del resultado; temporales seguros; protección contra bombas de descompresión y agotamiento de disco; entradas malformadas; visor con capacidades activas deshabilitadas.

**Aclaración (C-nueva):** el hash que identifica el archivo (CID) es el del contenido *final almacenado*. Si el paso "Rebuild/Normalize" altera el archivo, se conserva también `original_hash`; el original sigue recuperable mientras el usuario no lo descarte.

## 27. Derechos documentales

`private, public_domain, open_license, authorized_distribution, unknown, restricted`. `unknown` nunca es permiso de distribución. Importar y distribuir son operaciones distintas; la publicación requiere `distribution_consent = 1` explícito **y** un `rights_status` que la permita.

---

# PARTE VIII. INTERFAZ

## 28–34

Cinco secciones: Inicio, Buscar, Biblioteca, Red, Ajustes.

- **Inicio:** continuar leyendo, recientes, pendientes, colecciones favoritas, transferencias activas, alertas de preservación.
- **Buscar:** filtros por tipo, autor, año, idioma, DOI, ISBN, disponibilidad, verificación, licencia; resultados etiquetados como referencia / archivo local / documento remoto.
- **Biblioteca:** Todos, Leyendo, Pendientes, Leídos, Favoritos, Colecciones, Etiquetas.
- **Lector:** PDF, EPUB, marcadores, resaltados, notas, índice, búsqueda, modo oscuro, restauración de posición.
- **Red:** estado del nodo, conectividad, transferencias, cuota cedida, almacenamiento usado, preservados, tareas. Sin exceso técnico. Sin cifras inventadas.
- **Ajustes:** General, Biblioteca, Almacenamiento, Privacidad, Red, Preservación, Sincronización, Identidad, Exportación.

---

# PARTE IX. PLAN DE DESARROLLO

## 35. Hitos

0 Project Foundation · 1 Local Library · 2 Reader · 3 Document Identity · 4 P2P Foundation · 5 Distributed Catalog · 6 Preservation Engine · 7 Community Preservation · 8 Private Sync · 9 Mobile.

Contenido por hito idéntico a 1.0.0, con estas precisiones: el hito 1 incluye CIDs y verificación local básica (necesarios para `digital_assets`), el hito 3 añade manifiestos y content blocks.

---

# PARTE X. CALIDAD

## 36. Definition of Done

Código implementado; pruebas relevantes; errores tratados; documentación actualizada; sin secretos; sin regresiones conocidas; interfaces estables; logs adecuados; comportamiento verificable; revisión de seguridad proporcional.

## 37. Calidad de código

Rust: `rustfmt`, Clippy (`-D warnings`), errores tipados, sin `unwrap` injustificado en rutas críticas, `#![forbid(unsafe_code)]` salvo justificación en ADR, dependencias justificadas. TypeScript: strict, tipos compartidos, validación de entradas, errores explícitos, accesibilidad. BD: migraciones probadas, FKs, integridad, backups, pruebas de restauración.

## 38. Pruebas mínimas

Importar PDF/EPUB válidos; rechazar formatos no admitidos; detectar corruptos; hash; duplicados; persistencia tras reinicio; restauración de anotaciones; migraciones; transferencia entre dos nodos; interrupción y reanudación; verificación de contenido; cuotas; expulsión sin afectar fijados; revocación de dispositivos.

---

# PARTE XI. DOCUMENTACIÓN

## 39. Archivos obligatorios

`README`, `AGENTS`, `PRODUCT`, `ARCHITECTURE`, `DATABASE`, `NETWORK`, `PRESERVATION`, `SECURITY`, `DOCUMENT_PROCESSING`, `SYNC`, `UX`, `ROADMAP`, `CHANGELOG`, `CONTRIBUTING`, `STATUS`, `ADR/`.

## 40. ADR

Plantilla en `docs/ADR/0000-template.md`. ADR iniciales: 001 local-first · 002 Rust · 003 SQLite · 004 identidad en tres niveles · 005 SHA-256/CIDv1 · 006 libp2p · 007 protocolo de manifiestos · 008 procesamiento aislado · 009 modelo de preservación · 010 sync privada · 011 licencia · 012 derechos documentales · **013 motor PDF · 014 almacenamiento de claves · 015 identificadores polimórficos (C1)**.

Referencias externas (verificar versiones vigentes antes de elegir dependencias): Rust (rust-lang.org), Tauri 2 (tauri.app), React (react.dev), rust-libp2p (docs.rs/libp2p), SQLite y FTS5 (sqlite.org), CBOR RFC 8949 (rfc-editor.org/rfc/rfc8949), multiformats/CID (multiformats.io), PDFium (pdfium.googlesource.com), IPFS (docs.ipfs.tech).

---

# PARTE XII. RESULTADO ESPERADO

## 41. MVP terminado

Un usuario puede: instalar; abrir sin cuenta; importar libros y papers; consultar y modificar metadatos; leer PDF y EPUB; crear colecciones; anotar; buscar; exportar; verificar archivos almacenados. La red P2P no es requisito.

## 42. Primera red P2P terminada

Dos instalaciones independientes pueden: generar identidades, descubrirse, conectarse, anunciar un manifiesto autorizado, descubrir una referencia, solicitar un archivo, transferirlo, verificarlo, almacenarlo y recuperarlo tras reiniciar.

## 43. Preservación terminada

El sistema puede: identificar un documento escaso, estimar riesgo, generar tarea, encontrar capacidad voluntaria, almacenar copia, verificarla, registrar evidencia, actualizar estado, recuperar desde otro nodo, y mantener las preferencias de almacenamiento del usuario.

---

*FIN DEL MASTER PROJECT HANDBOOK. Las decisiones nuevas se registran como ADR; los cambios de requisitos se documentan y aprueban.*
