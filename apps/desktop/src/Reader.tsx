import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getDocument, GlobalWorkerOptions } from "pdfjs-dist";
import type { PDFDocumentProxy } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";

GlobalWorkerOptions.workerSrc = workerUrl;

interface ReaderProps {
  assetId: string;
  format: string;
  initialPage: number;
  onPageChange: (page: number) => void;
}

/**
 * Minimal PDF reader (TASK 007 provisional engine, ADR-013 still Proposed):
 * renders pages with pdf.js in the webview, page navigation only — no
 * text layer, search or annotation drawing yet. Bytes come from the
 * backend object store via `read_asset_bytes`; rendering errors are
 * shown, never swallowed. EPUB rendering is pending.
 */
export default function Reader({
  assetId,
  format,
  initialPage,
  onPageChange,
}: ReaderProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(Math.max(1, initialPage));
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (format !== "pdf") {
      setDoc(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    void (async () => {
      try {
        const bytes = await invoke<number[]>("read_asset_bytes", { assetId });
        const loaded = await getDocument({
          data: new Uint8Array(bytes),
        }).promise;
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
  }, [assetId, format]);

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
        if (!cancelled) onPageChange(page);
      } catch (e) {
        if (!cancelled) setError(String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [doc, page, onPageChange]);

  if (format !== "pdf") {
    return (
      <p>
        Lector EPUB pendiente: el archivo está almacenado y verificado, pero
        aún no se renderiza en la app.
      </p>
    );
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
      {loading && <p role="status">Cargando documento…</p>}
      {error && <p role="alert">No se pudo abrir el PDF: {error}</p>}
      <canvas ref={canvasRef} className="page" aria-label="Página del PDF" />
    </div>
  );
}
