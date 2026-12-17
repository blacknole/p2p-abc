import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

// Wire types mirror the serde output of abc-domain (snake_case enums).
interface Author {
  display_name: string;
}

interface AuthorEntry {
  author: Author;
}

interface Work {
  id: string;
  title: string;
  publication_year: number | null;
  work_type: string;
}

interface WorkBundle {
  work: Work;
  authors: AuthorEntry[];
}

interface DigitalAsset {
  id: string;
  cid: string;
  format: string;
  size_bytes: number;
}

interface ReadingProgress {
  position_data: string;
  percent: number | null;
}

interface ImportReport {
  duplicate: boolean;
  asset: DigitalAsset;
}

type LoadState =
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "error"; message: string };

/**
 * Minimal library screen (post-001b): list/search works, import a
 * PDF/EPUB picked in the UI, open a work and save reading progress.
 * Every backend call goes through a typed Tauri command backed by the
 * application/library services; there is no direct DB/filesystem access.
 */
function App() {
  const [works, setWorks] = useState<WorkBundle[]>([]);
  const [load, setLoad] = useState<LoadState>({ kind: "loading" });
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [assets, setAssets] = useState<DigitalAsset[]>([]);
  const [page, setPage] = useState("1");
  const [progressMsg, setProgressMsg] = useState<string | null>(null);
  const [importMsg, setImportMsg] = useState<string | null>(null);

  const refresh = useCallback(async (q: string) => {
    setLoad({ kind: "loading" });
    try {
      const bundles = await invoke<WorkBundle[]>("list_works", { query: q });
      setWorks(bundles);
      setLoad({ kind: "ready" });
    } catch (error) {
      setLoad({ kind: "error", message: String(error) });
    }
  }, []);

  useEffect(() => {
    void refresh("");
  }, [refresh]);

  async function selectWork(workId: string) {
    setSelectedId(workId);
    setProgressMsg(null);
    try {
      await invoke("open_work", { workId });
      const list = await invoke<DigitalAsset[]>("work_assets", { workId });
      setAssets(list);
      if (list.length > 0) {
        const saved = await invoke<ReadingProgress | null>("get_progress", {
          assetId: list[0].id,
        });
        setProgressMsg(
          saved ? `Posición guardada: ${saved.position_data}` : null,
        );
      }
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  async function importFile(file: File) {
    setImportMsg("Importando…");
    try {
      const buffer = await file.arrayBuffer();
      const data = Array.from(new Uint8Array(buffer));
      const report = await invoke<ImportReport>("import_bytes", {
        filename: file.name,
        data,
      });
      setImportMsg(
        report.duplicate
          ? `Duplicado detectado (CID ${report.asset.cid.slice(0, 12)}…): sin cambios.`
          : `Importado: ${file.name} (${report.asset.format}, CID ${report.asset.cid.slice(0, 12)}…)`,
      );
      await refresh(query);
    } catch (error) {
      setImportMsg(`Error al importar: ${String(error)}`);
    }
  }

  async function saveProgress() {
    const asset = assets[0];
    if (!asset) return;
    try {
      await invoke("save_progress", {
        assetId: asset.id,
        positionData: JSON.stringify({ page: Number(page) || 1 }),
        percent: null,
      });
      setProgressMsg(`Progreso guardado en la página ${page}.`);
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  return (
    <main className="container">
      <h1>P2P Academic &amp; Book Commons</h1>
      <p className="subtitle">Biblioteca local (offline)</p>

      <section aria-label="Buscar e importar">
        <div className="row">
          <label>
            Buscar
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.currentTarget.value)}
              placeholder="Título, autor…"
            />
          </label>
          <button type="button" onClick={() => void refresh(query)}>
            Buscar
          </button>
        </div>
        <div className="row">
          <label>
            Importar PDF/EPUB
            <input
              type="file"
              accept=".pdf,.epub,application/pdf,application/epub+zip"
              onChange={(e) => {
                const file = e.currentTarget.files?.[0];
                if (file) void importFile(file);
                e.currentTarget.value = "";
              }}
            />
          </label>
        </div>
        {importMsg && <p role="status">{importMsg}</p>}
      </section>

      <section aria-label="Obras">
        {load.kind === "loading" && <p role="status">Cargando biblioteca…</p>}
        {load.kind === "error" && (
          <p role="alert">No se pudo cargar la biblioteca: {load.message}</p>
        )}
        {load.kind === "ready" && works.length === 0 && (
          <p>Sin obras todavía. Importa un PDF o EPUB para empezar.</p>
        )}
        <ul className="works">
          {works.map((bundle) => (
            <li key={bundle.work.id}>
              <button
                type="button"
                className={bundle.work.id === selectedId ? "selected" : ""}
                onClick={() => void selectWork(bundle.work.id)}
              >
                <span className="title">{bundle.work.title}</span>{" "}
                <span className="meta">
                  {bundle.authors.map((a) => a.author.display_name).join(", ")}
                  {bundle.work.publication_year
                    ? ` · ${bundle.work.publication_year}`
                    : ""}
                  {` · ${bundle.work.work_type}`}
                </span>
              </button>
            </li>
          ))}
        </ul>
      </section>

      {selectedId && (
        <section aria-label="Lectura">
          <h2>Lectura</h2>
          {assets.length === 0 ? (
            <p>Esta obra no tiene archivos importados.</p>
          ) : (
            <>
              <p>
                Archivo: {assets[0].format} · {assets[0].size_bytes} bytes · CID{" "}
                {assets[0].cid.slice(0, 16)}…
              </p>
              <div className="row">
                <label>
                  Página
                  <input
                    type="number"
                    min="0"
                    value={page}
                    onChange={(e) => setPage(e.currentTarget.value)}
                  />
                </label>
                <button type="button" onClick={() => void saveProgress()}>
                  Guardar posición
                </button>
              </div>
            </>
          )}
          {progressMsg && <p role="status">{progressMsg}</p>}
        </section>
      )}
    </main>
  );
}

export default App;
