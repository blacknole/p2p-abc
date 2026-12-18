import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import ePub from "epubjs";
import { getDocument, GlobalWorkerOptions, TextLayer } from "pdfjs-dist";
import type { PDFDocumentProxy } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";

GlobalWorkerOptions.workerSrc = workerUrl;

export interface ReaderLocation {
  page: number;
  cfi?: string;
}

interface ReaderProps {
  assetId: string;
  format: string;
  initialPage: number;
  initialCfi?: string;
  onLocation: (loc: ReaderLocation) => void;
}

async function fetchAssetBytes(assetId: string): Promise<Uint8Array> {
  // Preferred: Tauri asset protocol (streamed from the object store,
  // scoped in tauri.conf.json). Fallback: whole-file invoke, if the
  // asset protocol is unavailable for any reason.
  try {
    const { convertFileSrc } = await import("@tauri-apps/api/core");
    const path = await invoke<string>("asset_path", { assetId });
    const response = await fetch(convertFileSrc(path));
    if (!response.ok) {
      throw new Error(`asset fetch failed: ${response.status}`);
    }
    return new Uint8Array(await response.arrayBuffer());
  } catch {
    const bytes = await invoke<number[]>("read_asset_bytes", { assetId });
    return new Uint8Array(bytes);
  }
}

/**
 * PDF reader (TASK 007 provisional engine, ADR-013 still Proposed):
 * pdf.js canvas rendering + text layer (selectable text, browser find)
 * + in-document text search that jumps to the first match. Progress is
 * reported through onLocation so the app can persist it per asset.
 */
function PdfReader({ assetId, initialPage, onLocation }: Omit<ReaderProps, "format" | "initialCfi">) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const textRef = useRef<HTMLDivElement | null>(null);
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(Math.max(1, initialPage));
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [searchText, setSearchText] = useState("");
  const [searchInfo, setSearchInfo] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    void (async () => {
      try {
        const bytes = await fetchAssetBytes(assetId);
        const loaded = await getDocument({ data: bytes }).promise;
        if (!cancelled) {
          setDoc(loaded);
          setPage(Math.min(Math.max(1, initialPage), loaded.numPages));
        }
      } catch (e) {
        if (!cancelled) setError(String(e));
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
    // initialPage is read once when the asset changes, by design.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assetId]);

  useEffect(() => {
    if (!doc || !canvasRef.current) return;
    let cancelled = false;
    void (async () => {
      try {
        const pdfPage = await doc.getPage(page);
        const canvas = canvasRef.current;
        if (!canvas || cancelled) return;
        const viewport = pdfPage.getViewport({ scale: 1.5 });
        canvas.width = Math.floor(viewport.width);
        canvas.height = Math.floor(viewport.height);
        await pdfPage.render({ canvas, viewport }).promise;
        if (cancelled) return;
        const textDiv = textRef.current;
        if (textDiv) {
          textDiv.textContent = "";
          const layer = new TextLayer({
            textContentSource: pdfPage.streamTextContent(),
            container: textDiv,
            viewport,
          });
          await layer.render();
        }
        if (!cancelled) onLocation({ page });
      } catch (e) {
        if (!cancelled) setError(String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [doc, page, onLocation]);

  async function search() {
    if (!doc || !searchText.trim()) return;
    const needle = searchText.trim().toLowerCase();
    let hits = 0;
    let firstPage: number | null = null;
    for (let p = 1; p <= doc.numPages; p += 1) {
      const pageProxy = await doc.getPage(p);
      const content = await pageProxy.getTextContent();
      const text = content.items
        .map((item) => ("str" in item ? item.str : ""))
        .join(" ")
        .toLowerCase();
      const occurrences = text.split(needle).length - 1;
      if (occurrences > 0) {
        hits += occurrences;
        if (firstPage === null) firstPage = p;
      }
    }
    setSearchInfo(
      hits > 0
        ? `${hits} coincidencia(s); primera en la página ${firstPage}.`
        : "Sin coincidencias en el documento.",
    );
    if (firstPage !== null) setPage(firstPage);
  }

  return (
    <div className="reader">
      <div className="row">
        <button
          type="button"
          disabled={!doc || page <= 1}
          onClick={() => setPage((p) => Math.max(1, p - 1))}
        >
          Anterior
        </button>
        <span aria-live="polite">
          {doc ? `Página ${page} de ${doc.numPages}` : "Sin documento"}
        </span>
        <button
          type="button"
          disabled={!doc || page >= doc.numPages}
          onClick={() => setPage((p) => (doc ? Math.min(doc.numPages, p + 1) : p))}
        >
          Siguiente
        </button>
      </div>
      <div className="row">
        <label>
          Buscar en el documento
          <input
            type="search"
            value={searchText}
            onChange={(e) => setSearchText(e.currentTarget.value)}
            placeholder="Texto…"
          />
        </label>
        <button type="button" disabled={!doc} onClick={() => void search()}>
          Buscar
        </button>
      </div>
      {searchInfo && <p role="status">{searchInfo}</p>}
      {loading && <p role="status">Cargando documento…</p>}
      {error && <p role="alert">No se pudo abrir el PDF: {error}</p>}
      <div className="page-wrap">
        <canvas ref={canvasRef} className="page" aria-label="Página del PDF" />
        <div ref={textRef} className="textLayer" aria-hidden="true" />
      </div>
    </div>
  );
}

/**
 * EPUB reader (TASK 007): epub.js renders the in-memory ZIP contents
 * (no network fetches for book resources), navigation via rendition
 * prev/next, position reported as EPUB CFI for exact restore.
 */
function EpubReader({ assetId, initialCfi, onLocation }: Omit<ReaderProps, "format" | "initialPage">) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const renditionRef = useRef<unknown>(null);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!containerRef.current) return;
    let cancelled = false;
    let book: ReturnType<typeof ePub> | null = null;
    void (async () => {
      try {
        const bytes = await fetchAssetBytes(assetId);
        if (cancelled || !containerRef.current) return;
        book = ePub(bytes.buffer.slice(0) as ArrayBuffer);
        const rendition = book.renderTo(containerRef.current, {
          width: "100%",
          height: "100%",
          spread: "none",
        });
        renditionRef.current = rendition;
        rendition.on("relocated", (loc: { start: { cfi: string; index: number } }) => {
          onLocation({ page: loc.start.index + 1, cfi: loc.start.cfi });
        });
        await rendition.display(initialCfi);
        if (!cancelled) setReady(true);
      } catch (e) {
        if (!cancelled) setError(String(e));
      }
    })();
    return () => {
      cancelled = true;
      try {
        const current = renditionRef.current as { destroy?: () => void } | null;
        current?.destroy?.();
        book?.destroy();
      } catch {
        // Teardown errors on an already-closed book are harmless.
      }
      renditionRef.current = null;
    };
    // initialCfi is read once when the asset changes, by design.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assetId]);

  function navigate(dir: "prev" | "next") {
    const rendition = renditionRef.current as
      | { prev?: () => Promise<unknown>; next?: () => Promise<unknown> }
      | null;
    if (!rendition) return;
    void (dir === "prev" ? rendition.prev?.() : rendition.next?.());
  }

  return (
    <div className="reader">
      <div className="row">
        <button type="button" onClick={() => navigate("prev")}>
          Anterior
        </button>
        <button type="button" onClick={() => navigate("next")}>
          Siguiente
        </button>
      </div>
      {error && <p role="alert">No se pudo abrir el EPUB: {error}</p>}
      {!ready && !error && <p role="status">Cargando EPUB…</p>}
      <div ref={containerRef} className="epub-view" aria-label="Libro EPUB" />
    </div>
  );
}

export default function Reader(props: ReaderProps) {
  if (props.format === "epub") {
    return <EpubReader {...props} />;
  }
  if (props.format === "pdf") {
    return <PdfReader {...props} />;
  }
  return <p>Formato no soportado por el lector todavía: {props.format}</p>;
}
