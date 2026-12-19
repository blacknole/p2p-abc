import { useEffect, useRef, useState } from "react";
import { fetchAssetBytes } from "./Reader";

interface CoverProps {
  assetId?: string | null;
  format?: string;
  title: string;
  author?: string;
}

function hueFor(title: string): number {
  let h = 0;
  for (const ch of title) {
    h = (h * 31 + ch.charCodeAt(0)) % 360;
  }
  return h;
}

/**
 * Book cover thumbnail for library grids.
 *
 * Renders a real miniature lazily (first page of a PDF via pdf.js,
 * embedded cover of an EPUB via epub.js) once the card scrolls into
 * view; until then — and whenever rendering fails — a typographic
 * generated cover (deterministic hue from the title) is shown, so
 * the grid always looks like a shelf of books.
 */
export default function BookCover({ assetId, format, title, author }: CoverProps) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [src, setSrc] = useState<string | null>(null);

  useEffect(() => {
    const element = ref.current;
    if (!element || !assetId) return;
    const id = assetId;
    let cancelled = false;
    let objectUrl: string | null = null;
    let started = false;

    async function generate() {
      try {
        const bytes = await fetchAssetBytes(id);
        if (cancelled) return;
        if (format === "epub") {
          const epub = (await import("epubjs")).default;
          const book = epub(bytes.buffer.slice(0) as ArrayBuffer);
          try {
            await book.loaded.cover;
            const url = await book.coverUrl();
            if (url && !cancelled) {
              const response = await fetch(url);
              const blob = await response.blob();
              objectUrl = URL.createObjectURL(blob);
              setSrc(objectUrl);
            }
          } finally {
            try {
              book.destroy();
            } catch {
              // Already-closed book.
            }
          }
        } else {
          const pdfjs = await import("pdfjs-dist");
          const worker = (await import("pdfjs-dist/build/pdf.worker.min.mjs?url"))
            .default;
          pdfjs.GlobalWorkerOptions.workerSrc = worker;
          const doc = await pdfjs.getDocument({ data: bytes }).promise;
          try {
            const page = await doc.getPage(1);
            const base = page.getViewport({ scale: 1 });
            const viewport = page.getViewport({ scale: 360 / base.width });
            const canvas = document.createElement("canvas");
            canvas.width = Math.floor(viewport.width);
            canvas.height = Math.floor(viewport.height);
            const ctx = canvas.getContext("2d");
            if (ctx) {
              await page.render({ canvas, viewport }).promise;
              if (!cancelled) setSrc(canvas.toDataURL("image/jpeg", 0.82));
            }
          } finally {
            try {
              await (
                doc as unknown as { destroy?: () => Promise<void> }
              ).destroy?.();
            } catch {
              // Already-destroyed document.
            }
          }
        }
      } catch {
        // Generated cover remains as fallback.
      }
    }

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries[0]?.isIntersecting && !started) {
          started = true;
          observer.disconnect();
          void generate();
        }
      },
      { rootMargin: "240px" },
    );
    observer.observe(element);
    return () => {
      cancelled = true;
      observer.disconnect();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [assetId, format]);

  const hue = hueFor(title);
  return (
    <div ref={ref} className="cover-wrap" aria-hidden="true">
      <div
        className="cover-generated"
        style={{
          background: `linear-gradient(160deg, hsl(${hue} 42% 40%), hsl(${(hue + 45) % 360} 48% 26%))`,
        }}
      >
        <span className="cover-badge">{(format ?? "").toUpperCase()}</span>
        <span className="cover-title">{title}</span>
        {author && <span className="cover-author">{author}</span>}
      </div>
      {src && <img className="cover-img" src={src} alt="" />}
    </div>
  );
}
