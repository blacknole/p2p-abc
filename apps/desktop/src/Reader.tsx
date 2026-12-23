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

/** A highlight annotation as persisted (anchor_data carries the drawn geometry). */
export interface ReaderHighlight {
  id: string;
  annotation_type: string;
  page_number: number | null;
  anchor_data: string | null;
  content: string | null;
}

/** Current in-reader text selection, reported to the host app so its
 *  "Resaltar selección" action can persist it with drawn geometry. */
export interface SelectionCapture {
  text: string;
  anchorData: string | null;
  page: number | null;
}

interface ReaderProps {
  assetId: string;
  format: string;
  initialPage: number;
  initialCfi?: string;
  highlights?: ReaderHighlight[];
  onLocation: (loc: ReaderLocation) => void;
  onSelectionCapture?: (sel: SelectionCapture | null) => void;
}

interface PdfRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

function parsePdfRects(anchorData: string | null): PdfRect[] | null {
  if (!anchorData) return null;
  try {
    const parsed = JSON.parse(anchorData) as { kind?: string; rects?: PdfRect[] };
    if (parsed.kind !== "pdf-rects" || !Array.isArray(parsed.rects)) return null;
    const rects = parsed.rects.filter(
      (r) =>
        typeof r?.x === "number" &&
        typeof r?.y === "number" &&
        typeof r?.w === "number" &&
        typeof r?.h === "number" &&
        r.x >= 0 && r.y >= 0 && r.w > 0 && r.h > 0 &&
        r.x + r.w <= 1.000001 && r.y + r.h <= 1.000001,
    );
    return rects.length > 0 ? rects : null;
  } catch {
    return null;
  }
}

function parseEpubCfiRange(anchorData: string | null): string | null {
  if (!anchorData) return null;
  try {
    const parsed = JSON.parse(anchorData) as { kind?: string; cfiRange?: string };
    if (parsed.kind !== "epub-cfi" || typeof parsed.cfiRange !== "string") return null;
    return parsed.cfiRange.startsWith("epub-cfi(") ? parsed.cfiRange : null;
  } catch {
    return null;
  }
}

export async function fetchAssetBytes(assetId: string): Promise<Uint8Array> {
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
function PdfReader({ assetId, initialPage, highlights = [], onLocation, onSelectionCapture }: Omit<ReaderProps, "format" | "initialCfi">) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const textRef = useRef<HTMLDivElement | null>(null);
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(Math.max(1, initialPage));
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [paneSize, setPaneSize] = useState({ w: 0, h: 0 });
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

  // Observe the reader pane size: pages are fitted to it (width AND
  // height), including landscape pages, and re-fitted on resize.
  useEffect(() => {
    const pane = canvasRef.current?.closest(".reader-pane") as HTMLElement | null;
    if (!pane) return;
    const update = () => {
      const next = { w: pane.clientWidth, h: pane.clientHeight };
      setPaneSize((prev) =>
        Math.abs(prev.w - next.w) < 4 && Math.abs(prev.h - next.h) < 4
          ? prev
          : next,
      );
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(pane);
    return () => observer.disconnect();
  }, [doc]);

  // Serialize canvas renders: pdf.js forbids two simultaneous
  // render() calls on the same canvas (rapid page flips or effect
  // re-runs otherwise crash with "Cannot use the same canvas during
  // multiple render() operations"). Each new page cancels the
  // previous task and waits for it to settle before rendering.
  const renderTaskRef = useRef<{ cancel: () => void } | null>(null);
  const renderSeqRef = useRef(0);
  const renderChainRef = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    if (!doc || !canvasRef.current) return;
    let cancelled = false;
    const seq = ++renderSeqRef.current;
    const previous = renderChainRef.current;
    let release: () => void = () => {};
    const mine = new Promise<void>((resolve) => {
      release = resolve;
    });
    renderChainRef.current = previous.then(() => mine);
    void (async () => {
      await previous.catch(() => undefined);
      const stale = () => cancelled || seq !== renderSeqRef.current;
      if (stale()) {
        release();
        return;
      }
      try {
        try {
          renderTaskRef.current?.cancel();
        } catch {
          // No previous task to cancel.
        }
        const pdfPage = await doc.getPage(page);
        const canvas = canvasRef.current;
        if (!canvas || stale()) {
          release();
          return;
        }
        // Fit the page into the reader pane (full available height),
        // whatever its orientation. Pane padding is 1rem per side;
        // reserve ~170px for toolbar/search rows above the page.
        const base = pdfPage.getViewport({ scale: 1 });
        const pane = canvas.closest(".reader-pane") as HTMLElement | null;
        const paneW = pane?.clientWidth ?? paneSize.w;
        const paneH = pane?.clientHeight ?? paneSize.h;
        const availW = Math.max(320, paneW - 40);
        const availH = Math.max(
          420,
          paneH >= 600 ? paneH - 170 : window.innerHeight * 0.74,
        );
        const fit = Math.min(availW / base.width, availH / base.height);
        const scale = Math.min(3, Math.max(0.4, Number.isFinite(fit) ? fit : 1.5));
        const viewport = pdfPage.getViewport({ scale });
        canvas.width = Math.floor(viewport.width);
        canvas.height = Math.floor(viewport.height);
        canvas.style.width = `${Math.floor(viewport.width)}px`;
        canvas.style.height = `${Math.floor(viewport.height)}px`;
        const task = pdfPage.render({ canvas, viewport });
        renderTaskRef.current = task;
        await task.promise;
        if (stale()) {
          release();
          return;
        }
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
        if (!stale()) {
          setError(null);
          onLocation({ page });
        }
      } catch (e) {
        const name = (e as { name?: string })?.name ?? "";
        const message = e instanceof Error ? e.message : String(e);
        const isCancel =
          name === "RenderingCancelledException" || /cancel/i.test(message);
        if (!stale() && !isCancel) setError(String(e));
      } finally {
        release();
      }
    })();
    return () => {
      cancelled = true;
      try {
        renderTaskRef.current?.cancel();
      } catch {
        // Task already settled.
      }
    };
  }, [doc, page, onLocation, paneSize]);

  // Report selections made in the text layer (with page-relative rects
  // for drawn highlights) to the host app.
  useEffect(() => {
    if (!onSelectionCapture) return;
    const capture = onSelectionCapture;
    function onSelectionChange() {
      const textDiv = textRef.current;
      const selection = document.getSelection();
      if (!textDiv || !selection || selection.rangeCount === 0 || selection.isCollapsed) {
        capture(null);
        return;
      }
      const range = selection.getRangeAt(0);
      if (!textDiv.contains(range.commonAncestorContainer)) {
        capture(null);
        return;
      }
      const text = selection.toString().trim();
      if (!text) {
        capture(null);
        return;
      }
      const wrap = textDiv.parentElement;
      const wrapRect = wrap?.getBoundingClientRect();
      let anchorData: string | null = null;
      if (wrap && wrapRect && wrapRect.width > 0 && wrapRect.height > 0) {
        const rects: PdfRect[] = [];
        for (const rect of Array.from(range.getClientRects())) {
          if (rect.width <= 0 || rect.height <= 0) continue;
          const x = Math.min(1, Math.max(0, (rect.left - wrapRect.left) / wrapRect.width));
          const y = Math.min(1, Math.max(0, (rect.top - wrapRect.top) / wrapRect.height));
          const w = Math.min(1 - x, rect.width / wrapRect.width);
          const h = Math.min(1 - y, rect.height / wrapRect.height);
          if (w > 0 && h > 0) rects.push({ x, y, w, h });
        }
        if (rects.length > 0) {
          anchorData = JSON.stringify({ v: 1, kind: "pdf-rects", rects });
        }
      }
      capture({ text, anchorData, page });
    }
    document.addEventListener("selectionchange", onSelectionChange);
    return () => document.removeEventListener("selectionchange", onSelectionChange);
  }, [page, onSelectionCapture]);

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
        {highlights
          .filter((h) => h.page_number === page)
          .flatMap((h) =>
            (parsePdfRects(h.anchor_data) ?? []).map((rect, i) => (
              <div
                key={`${h.id}-${i}`}
                className="highlight-rect"
                title={h.content ?? undefined}
                style={{
                  left: `${rect.x * 100}%`,
                  top: `${rect.y * 100}%`,
                  width: `${rect.w * 100}%`,
                  height: `${rect.h * 100}%`,
                }}
              />
            )),
          )}
      </div>
    </div>
  );
}

/**
 * EPUB reader (TASK 007): epub.js renders the in-memory ZIP contents
 * (no network fetches for book resources), navigation via rendition
 * prev/next, TOC jump, in-book search over the spine sections, and
 * position reported as EPUB CFI for exact restore. Selected text is
 * reported to the host as a CFI-range anchor for drawn highlights.
 */
interface EpubTocEntry {
  label: string;
  href: string;
  depth: number;
}

interface EpubSearchResult {
  cfi: string;
  excerpt: string;
}

interface EpubSectionLike {
  contents?: unknown;
  load: (request?: (url: string) => Promise<unknown>) => Promise<unknown>;
  find: (query: string) => Array<{ cfi: string; excerpt: string }>;
  unload?: () => void;
}

interface EpubBookLike {
  spine?: { spineItems?: EpubSectionLike[] };
  request?: (url: string) => Promise<unknown>;
}

interface EpubRenditionLike {
  display: (target?: string) => Promise<unknown>;
  prev?: () => Promise<unknown>;
  next?: () => Promise<unknown>;
  destroy?: () => void;
  on: (event: string, cb: (...args: never[]) => void) => void;
  annotations?: {
    highlight: (cfiRange: string, data?: object) => void;
    remove: (cfiRange: string, type: string) => void;
  };
}

function flattenToc(
  items: Array<{ label?: string; href?: string; subitems?: unknown }>,
  depth: number,
  out: EpubTocEntry[],
): void {
  for (const item of items) {
    const label = typeof item.label === "string" ? item.label : "";
    const href = typeof item.href === "string" ? item.href : "";
    if (href) out.push({ label: label || href, href, depth });
    if (Array.isArray(item.subitems)) {
      flattenToc(
        item.subitems as Array<{ label?: string; href?: string; subitems?: unknown }>,
        depth + 1,
        out,
      );
    }
  }
}

function EpubReader({ assetId, initialCfi, highlights = [], onLocation, onSelectionCapture }: Omit<ReaderProps, "format" | "initialPage">) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const renditionRef = useRef<unknown>(null);
  const bookRef = useRef<EpubBookLike | null>(null);
  const appliedHighlightsRef = useRef<Set<string>>(new Set());
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [toc, setToc] = useState<EpubTocEntry[]>([]);
  const [searchText, setSearchText] = useState("");
  const [searching, setSearching] = useState(false);
  const [results, setResults] = useState<EpubSearchResult[]>([]);
  const [searchInfo, setSearchInfo] = useState<string | null>(null);

  useEffect(() => {
    if (!containerRef.current) return;
    let cancelled = false;
    let book: ReturnType<typeof ePub> | null = null;
    void (async () => {
      try {
        const bytes = await fetchAssetBytes(assetId);
        if (cancelled || !containerRef.current) return;
        book = ePub(bytes.buffer.slice(0) as ArrayBuffer);
        bookRef.current = book as unknown as EpubBookLike;
        const rendition = book.renderTo(containerRef.current, {
          width: "100%",
          height: "100%",
          spread: "none",
        });
        renditionRef.current = rendition;
        rendition.on("relocated", (loc: { start: { cfi: string; index: number } }) => {
          onLocation({ page: loc.start.index + 1, cfi: loc.start.cfi });
        });
        rendition.on("selected", ((cfiRange: string, contents: { window?: Window }) => {
          const text = contents.window?.getSelection()?.toString().trim() ?? "";
          if (text) {
            onSelectionCapture?.({
              text,
              anchorData: JSON.stringify({ v: 1, kind: "epub-cfi", cfiRange }),
              page: null,
            });
          }
        }) as (...args: never[]) => void);
        void (async () => {
          try {
            const nav = await book.loaded.navigation;
            const entries: EpubTocEntry[] = [];
            flattenToc(nav.toc as Array<{ label?: string; href?: string; subitems?: unknown }>, 0, entries);
            if (!cancelled) setToc(entries);
          } catch {
            // Books without a usable TOC simply show no index control.
          }
        })();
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
      bookRef.current = null;
      appliedHighlightsRef.current.clear();
    };
    // initialCfi is read once when the asset changes, by design.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assetId]);

  // Draw (and re-draw after deletion) persisted CFI highlights.
  useEffect(() => {
    const rendition = renditionRef.current as EpubRenditionLike | null;
    if (!rendition?.annotations || !ready) return;
    const applied = appliedHighlightsRef.current;
    for (const cfi of applied) {
      try {
        rendition.annotations.remove(cfi, "highlight");
      } catch {
        // Already detached from its section: nothing to remove.
      }
    }
    applied.clear();
    for (const highlight of highlights) {
      const cfiRange = parseEpubCfiRange(highlight.anchor_data);
      if (!cfiRange || applied.has(cfiRange)) continue;
      try {
        rendition.annotations.highlight(cfiRange, { id: highlight.id });
        applied.add(cfiRange);
      } catch {
        // A stale CFI (different rendering) must not break the reader.
      }
    }
  }, [highlights, ready]);

  function navigate(dir: "prev" | "next") {
    const rendition = renditionRef.current as EpubRenditionLike | null;
    if (!rendition) return;
    void (dir === "prev" ? rendition.prev?.() : rendition.next?.());
  }

  function goTo(target: string) {
    const rendition = renditionRef.current as EpubRenditionLike | null;
    if (!rendition || !target) return;
    void rendition.display(target);
  }

  async function searchEpub() {
    const book = bookRef.current;
    const query = searchText.trim();
    if (!book || !query || searching) return;
    setSearching(true);
    setResults([]);
    setSearchInfo(null);
    const found: EpubSearchResult[] = [];
    const sections = book.spine?.spineItems ?? [];
    for (const section of sections) {
      if (found.length >= 100) break;
      const wasLoaded = Boolean(section.contents);
      try {
        await section.load(book.request);
        for (const match of section.find(query)) {
          found.push({ cfi: match.cfi, excerpt: match.excerpt });
          if (found.length >= 100) break;
        }
      } catch {
        // Unreadable section (e.g. image-only): skip it, keep searching.
      }
      if (!wasLoaded) {
        try {
          section.unload?.();
        } catch {
          // Section was never attached to a view.
        }
      }
    }
    setSearching(false);
    setResults(found);
    setSearchInfo(
      found.length > 0
        ? `${found.length} coincidencia(s)${found.length >= 100 ? " (límite 100)" : ""}.`
        : "Sin coincidencias en el libro.",
    );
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
        {toc.length > 0 && (
          <label>
            Índice
            <select
              aria-label="Índice del libro"
              value=""
              onChange={(e) => goTo(e.currentTarget.value)}
            >
              <option value="">Ir al índice…</option>
              {toc.map((entry, i) => (
                <option key={`${entry.href}-${i}`} value={entry.href}>
                  {"  ".repeat(entry.depth)}
                  {entry.label}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      <div className="row">
        <label>
          Buscar en el libro
          <input
            type="search"
            value={searchText}
            onChange={(e) => setSearchText(e.currentTarget.value)}
            placeholder="Texto…"
          />
        </label>
        <button type="button" disabled={!ready || searching} onClick={() => void searchEpub()}>
          {searching ? "Buscando…" : "Buscar"}
        </button>
      </div>
      {searchInfo && <p role="status">{searchInfo}</p>}
      {results.length > 0 && (
        <ul className="epub-search-results">
          {results.map((result, i) => (
            <li key={`${result.cfi}-${i}`}>
              <button type="button" onClick={() => goTo(result.cfi)}>
                {result.excerpt}
              </button>
            </li>
          ))}
        </ul>
      )}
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
