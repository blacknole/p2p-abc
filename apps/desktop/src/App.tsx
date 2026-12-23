import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./App.css";
import Reader from "./Reader";
import BookCover from "./Cover";
import type { ReaderLocation, SelectionCapture } from "./Reader";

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
  language: string | null;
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

interface LibraryItem {
  reading_status: string;
  is_favorite: boolean;
  is_pinned: boolean;
}

interface Annotation {
  id: string;
  annotation_type: string;
  page_number: number | null;
  anchor_data: string | null;
  content: string | null;
}

interface ImportReport {
  duplicate: boolean;
  asset: DigitalAsset;
}

interface Collection {
  id: string;
  name: string;
}

interface NetworkTitleHit {
  title: string;
  cid: string;
  format: string;
  size_bytes: number;
  signer_public_key: string;
  envelope: unknown;
}

interface PreservationSettings {
  quota_bytes: number | null;
  interval_secs: number | null;
  enabled: boolean;
  used_bytes: number;
}

interface NormalizationReport {
  asset_id: string;
  source_asset_id: string;
  normalized_cid: string;
  size_before: number;
  size_after: number;
  page_count: number | null;
}

interface SweepReport {
  verified: number;
  failed: number;
  missing: number;
}

interface ManifestEnvelope {
  manifest: { cid: string; blocks: unknown[] };
  signer_public_key: string;
  signature: string;
}

interface CollectionImportReport {
  added_works: number;
  skipped_unknown_cids: number;
}

interface SyncReport {
  works_added: number;
  works_updated: number;
  works_skipped: number;
}

interface DeviceRecord {
  pubkey_hex: string;
  name: string;
  revoked_at: number | null;
}

interface NodeStatus {
  peer_id: string;
  listen_addr: string | null;
  connect_code: string | null;
}

interface GcReport {
  scanned: number;
  removed: number;
  bytes_freed: number;
}

interface PreservationPassReport {
  considered: number;
  preserved: string[];
  skipped_quota: number;
}

type LoadState =
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "error"; message: string };

function parseSavedPosition(positionData: string): {
  page: number;
  cfi?: string;
} {
  try {
    const parsed: unknown = JSON.parse(positionData);
    if (typeof parsed === "object" && parsed !== null) {
      const record = parsed as { page?: unknown; cfi?: unknown };
      return {
        page:
          typeof record.page === "number" ? Math.max(1, record.page) : 1,
        cfi: typeof record.cfi === "string" ? record.cfi : undefined,
      };
    }
  } catch {
    // Non-JSON legacy position data: start at the beginning.
  }
  return { page: 1 };
}

/**
 * Minimal library screen: search/import/list works, edit core metadata,
 * reading status/favorite, PDF reader with progress, and annotations.
 * Every backend call goes through a typed Tauri command backed by the
 * application/library services; there is no direct DB/filesystem access.
 */
function App() {
  const [works, setWorks] = useState<WorkBundle[]>([]);
  const [load, setLoad] = useState<LoadState>({ kind: "loading" });
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<WorkBundle | null>(null);
  const [assets, setAssets] = useState<DigitalAsset[]>([]);
  const [readerPage, setReaderPage] = useState(1);
  const [epubCfi, setEpubCfi] = useState<string | undefined>(undefined);
  const [progressMsg, setProgressMsg] = useState<string | null>(null);
  const [importMsg, setImportMsg] = useState<string | null>(null);
  const [detailTitle, setDetailTitle] = useState("");
  const [detailAuthors, setDetailAuthors] = useState("");
  const [detailYear, setDetailYear] = useState("");
  const [detailMsg, setDetailMsg] = useState<string | null>(null);
  const [readingStatus, setReadingStatus] = useState("pending");
  const [isFavorite, setIsFavorite] = useState(false);
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [lastSelection, setLastSelection] = useState<SelectionCapture | null>(null);
  const [annType, setAnnType] = useState("note");
  const [annContent, setAnnContent] = useState("");
  const [sweepMsg, setSweepMsg] = useState<string | null>(null);
  const [manifestMsg, setManifestMsg] = useState<string | null>(null);
  const [normalizeMsg, setNormalizeMsg] = useState<string | null>(null);
  const [netQuery, setNetQuery] = useState("");
  const [netResults, setNetResults] = useState<NetworkTitleHit[]>([]);
  const [netMsg, setNetMsg] = useState<string | null>(null);
  const [netSearching, setNetSearching] = useState(false);
  const [downloadingCid, setDownloadingCid] = useState<string | null>(null);
  const [downloadedCids, setDownloadedCids] = useState<string[]>([]);
  const [view, setView] = useState<"biblioteca" | "red">("biblioteca");
  const [presQuotaMb, setPresQuotaMb] = useState("10240");
  const [presIntervalSecs, setPresIntervalSecs] = useState("60");
  const [presEnabled, setPresEnabled] = useState(true);
  const [presUsedBytes, setPresUsedBytes] = useState(0);
  const [presMsg, setPresMsg] = useState<string | null>(null);
  const [bootstrapAddr, setBootstrapAddr] = useState("");
  const [bootstrapMsg, setBootstrapMsg] = useState<string | null>(null);
  const [coverAssets, setCoverAssets] = useState<
    Record<string, DigitalAsset | undefined>
  >({});
  const readerPaneRef = useRef<HTMLDivElement | null>(null);
  const [readerFs, setReaderFs] = useState(false);
  const [collections, setCollections] = useState<Collection[]>([]);
  const [collectionName, setCollectionName] = useState("");
  const [collectionJson, setCollectionJson] = useState("");
  const [collectionsMsg, setCollectionsMsg] = useState<string | null>(null);
  const [devices, setDevices] = useState<DeviceRecord[]>([]);
  const [devicePubkey, setDevicePubkey] = useState("");
  const [deviceName, setDeviceName] = useState("");
  const [devicesMsg, setDevicesMsg] = useState<string | null>(null);
  const [nodeStatus, setNodeStatus] = useState<NodeStatus | null>(null);
  const [preservationMsg, setPreservationMsg] = useState<string | null>(null);
  const [dhtMsg, setDhtMsg] = useState<string | null>(null);
  const [ownPubkey, setOwnPubkey] = useState("");
  const [syncPeerId, setSyncPeerId] = useState("");
  const [syncPassphrase, setSyncPassphrase] = useState("");
  const [syncHex, setSyncHex] = useState("");
  const [syncMsg, setSyncMsg] = useState<string | null>(null);

  const loadCollections = useCallback(async () => {
    try {
      const list = await invoke<Collection[]>("list_collections");
      setCollections(list);
    } catch {
      setCollections([]);
    }
  }, []);

  useEffect(() => {
    void loadCollections();
  }, [loadCollections]);

  const loadDevices = useCallback(async () => {
    try {
      setDevices(await invoke<DeviceRecord[]>("list_devices"));
    } catch {
      setDevices([]);
    }
  }, []);

  useEffect(() => {
    void (async () => {
      try {
        setOwnPubkey(await invoke<string>("own_public_key"));
      } catch {
        setOwnPubkey("");
      }
    })();
    void loadDevices();
    void (async () => {
      try {
        setNodeStatus(await invoke<NodeStatus>("node_status"));
      } catch {
        setNodeStatus(null);
      }
    })();
  }, [loadDevices]);

  async function pairDevice() {
    try {
      await invoke("pair_device", {
        pubkeyHex: devicePubkey.trim(),
        name: deviceName.trim() || "sin nombre",
      });
      setDevicePubkey("");
      setDeviceName("");
      setDevicesMsg("Dispositivo emparejado.");
      await loadDevices();
    } catch (error) {
      setDevicesMsg(`Error: ${String(error)}`);
    }
  }

  async function revokeDevice(pubkeyHex: string) {
    try {
      await invoke("revoke_device", { pubkeyHex });
      setDevicesMsg("Dispositivo revocado.");
      await loadDevices();
    } catch (error) {
      setDevicesMsg(`Error: ${String(error)}`);
    }
  }

  async function dhtLookup() {
    const asset = assets[0];
    if (!asset) return;
    setDhtMsg("Buscando proveedores en la DHT…");
    try {
      const providers = await invoke<string[]>("dht_lookup", {
        cid: asset.cid,
      });
      setDhtMsg(
        providers.length > 0
          ? `Proveedores DHT: ${providers.map((p) => `${p.slice(0, 12)}…`).join(", ")}`
          : "Sin proveedores DHT conocidos para este CID.",
      );
    } catch (error) {
      setDhtMsg(`Error: ${String(error)}`);
    }
  }

  async function runPreservationPass() {
    setPreservationMsg("Evaluando catálogo…");
    try {
      const report = await invoke<PreservationPassReport>("preservation_pass");
      setPreservationMsg(
        `Preservación: ${report.considered} considerados, ${report.preserved.length} preservados, ${report.skipped_quota} omitidos por cuota.`,
      );
      await refresh(query);
    } catch (error) {
      setPreservationMsg(`Error: ${String(error)}`);
    }
  }

  async function runSweep() {
    setSweepMsg("Verificando objetos…");
    try {
      const report = await invoke<SweepReport>("verification_sweep");
      setSweepMsg(
        `Sweep: ${report.verified} verificados, ${report.failed} fallidos, ${report.missing} ausentes.`,
      );
    } catch (error) {
      setSweepMsg(`Error en el sweep: ${String(error)}`);
    }
  }

  async function createManifest() {
    if (!selected || !assets[0]) return;
    setManifestMsg(null);
    try {
      const envelope = await invoke<ManifestEnvelope>("create_manifest", {
        workId: selected.work.id,
        assetId: assets[0].id,
      });
      setManifestMsg(
        `Manifiesto firmado: ${envelope.manifest.blocks.length} bloque(s), firmante ${envelope.signer_public_key.slice(0, 12)}…`,
      );
    } catch (error) {
      setManifestMsg(`Error: ${String(error)}`);
    }
  }

  async function searchNetwork() {
    if (!netQuery.trim()) return;
    setNetSearching(true);
    setNetMsg(null);
    try {
      const hits = await invoke<NetworkTitleHit[]>("network_search_title", {
        text: netQuery.trim(),
      });
      setNetResults(hits);
      setNetMsg(
        hits.length > 0
          ? `${hits.length} anuncio(s) en la red (sin descargar).`
          : "Ningún nodo conectado anuncia ese título.",
      );
    } catch (error) {
      setNetResults([]);
      setNetMsg(`Error: ${String(error)}`);
    } finally {
      setNetSearching(false);
    }
  }

  useEffect(() => {
    void (async () => {
      try {
        const settings = await invoke<PreservationSettings>(
          "get_preservation_settings",
        );
        setPresQuotaMb(
          settings.quota_bytes !== null
            ? String(Math.round(settings.quota_bytes / 1048576))
            : "",
        );
        setPresIntervalSecs(
          settings.interval_secs !== null
            ? String(settings.interval_secs)
            : "60",
        );
        setPresEnabled(settings.enabled);
        setPresUsedBytes(settings.used_bytes);
      } catch {
        // Defaults remain until the shell responds.
      }
    })();
  }, []);

  async function savePreservationSettings() {
    const quotaMb = presQuotaMb.trim() === "" ? null : Number(presQuotaMb);
    const intervalSecs =
      presIntervalSecs.trim() === "" ? null : Number(presIntervalSecs);
    if (quotaMb !== null && (!Number.isFinite(quotaMb) || quotaMb < 0)) {
      setPresMsg("El espacio debe ser un número de MB válido (o vacío).");
      return;
    }
    if (
      intervalSecs !== null &&
      (!Number.isFinite(intervalSecs) || intervalSecs < 10 || intervalSecs > 86400)
    ) {
      setPresMsg("La revisión debe estar entre 10 y 86400 segundos.");
      return;
    }
    try {
      const saved = await invoke<PreservationSettings>(
        "set_preservation_settings",
        {
          quotaMb: quotaMb !== null ? Math.round(quotaMb) : null,
          intervalSecs:
            intervalSecs !== null ? Math.round(intervalSecs) : null,
          enabled: presEnabled,
        },
      );
      setPresUsedBytes(saved.used_bytes);
      setPresMsg("Guardado. Se aplica al instante y en próximos arranques.");
    } catch (error) {
      setPresMsg(`Error: ${String(error)}`);
    }
  }

  async function connectToNode() {
    if (!bootstrapAddr.trim()) return;
    setBootstrapMsg(null);
    try {
      const saved = await invoke<string>("connect_to_node", {
        address: bootstrapAddr.trim(),
      });
      setBootstrapMsg(
        `Conectando con ${saved}… Quedará guardado para los próximos arranques.`,
      );
    } catch (error) {
      setBootstrapMsg(`No se pudo conectar: ${String(error)}`);
    }
  }

  async function downloadHit(hit: NetworkTitleHit) {
    setDownloadingCid(hit.cid);
    setNetMsg(null);
    try {
      await invoke<string>("download_network_hit", {
        envelope: hit.envelope,
        title: hit.title,
      });
      setDownloadedCids((prev) =>
        prev.includes(hit.cid) ? prev : [...prev, hit.cid],
      );
      setNetMsg(
        `Descargado y verificado: «${hit.title}» ya está en tu biblioteca.`,
      );
      await refresh(query);
    } catch (error) {
      setNetMsg(`Error al descargar: ${String(error)}`);
    } finally {
      setDownloadingCid(null);
    }
  }

  async function normalizePdf() {
    if (!assets[0]) return;
    setNormalizeMsg(null);
    try {
      const report = await invoke<NormalizationReport>("normalize_pdf_asset", {
        assetId: assets[0].id,
      });
      setNormalizeMsg(
        report.asset_id === report.source_asset_id
          ? `El PDF ya estaba normalizado (${report.size_after} bytes).`
          : `PDF normalizado: ${report.size_before} → ${report.size_after} bytes` +
              `${report.page_count ? `, ${report.page_count} página(s)` : ""}. ` +
              `El original se conserva como archivo separado.`,
      );
    } catch (error) {
      setNormalizeMsg(`Error: ${String(error)}`);
    }
  }

  async function createCollection() {
    if (!collectionName.trim()) return;
    try {
      await invoke("create_collection", { name: collectionName.trim() });
      setCollectionName("");
      await loadCollections();
    } catch (error) {
      setCollectionsMsg(`Error: ${String(error)}`);
    }
  }

  async function addSelectedToCollection(collectionId: string) {
    if (!selected) return;
    try {
      await invoke("add_to_collection", {
        collectionId,
        workId: selected.work.id,
      });
      setCollectionsMsg("Obra añadida a la colección.");
    } catch (error) {
      setCollectionsMsg(`Error: ${String(error)}`);
    }
  }

  async function exportCollection(collectionId: string) {
    try {
      const json = await invoke<string>("export_signed_collection", {
        collectionId,
      });
      setCollectionJson(json);
      setCollectionsMsg("Colección firmada exportada (JSON abajo).");
    } catch (error) {
      setCollectionsMsg(`Error: ${String(error)}`);
    }
  }

  async function importCollection() {
    try {
      const report = await invoke<CollectionImportReport>(
        "import_signed_collection",
        { json: collectionJson },
      );
      setCollectionsMsg(
        `Colección importada: ${report.added_works} obra(s) añadidas, ${report.skipped_unknown_cids} CID desconocidos omitidos.`,
      );
      await loadCollections();
    } catch (error) {
      setCollectionsMsg(`Error: ${String(error)}`);
    }
  }

  async function exportSync() {
    try {
      const hex = await invoke<string>("export_sync_hex", {
        passphrase: syncPassphrase,
      });
      setSyncHex(hex);
      setSyncMsg("Bundle de sincronización cifrado generado (hex abajo).");
    } catch (error) {
      setSyncMsg(`Error: ${String(error)}`);
    }
  }

  async function pushSync() {
    if (!syncPeerId.trim()) return;
    setSyncMsg("Enviando sync al peer…");
    try {
      const report = await invoke<SyncReport>("sync_push", {
        peerId: syncPeerId.trim(),
      });
      setSyncMsg(
        `Sync enviado: ${report.works_added} añadidas, ${report.works_updated} actualizadas, ${report.works_skipped} omitidas.`,
      );
    } catch (error) {
      setSyncMsg(`Error: ${String(error)}`);
    }
  }

  async function importSync() {
    try {
      const report = await invoke<SyncReport>("import_sync_hex", {
        hex: syncHex,
        passphrase: syncPassphrase,
      });
      setSyncMsg(
        `Sync importado: ${report.works_added} añadidas, ${report.works_updated} actualizadas, ${report.works_skipped} omitidas.`,
      );
      await refresh(query);
    } catch (error) {
      setSyncMsg(`Error: ${String(error)}`);
    }
  }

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

  const loadAnnotations = useCallback(async (assetId: string) => {
    try {
      const list = await invoke<Annotation[]>("list_annotations", {
        assetId,
      });
      setAnnotations(list);
    } catch {
      setAnnotations([]);
    }
  }, []);

  // First asset per work, for grid thumbnails.
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      const entries = await Promise.all(
        works.map(async (bundle) => {
          try {
            const list = await invoke<DigitalAsset[]>("work_assets", {
              workId: bundle.work.id,
            });
            return [bundle.work.id, list[0]] as const;
          } catch {
            return [bundle.work.id, undefined] as const;
          }
        }),
      );
      if (!cancelled) {
        setCoverAssets(Object.fromEntries(entries.filter(([, a]) => a)));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [works]);

  // Keep the reader pane's fullscreen styling in sync with the
  // window state (Esc exits window fullscreen at WM level).
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const win = getCurrentWindow();
        const off = await win.onResized(async () => {
          try {
            if (!cancelled) setReaderFs(await win.isFullscreen());
          } catch {
            // Window API unavailable; ignore.
          }
        });
        if (cancelled) off();
        else unlisten = off;
      } catch {
        // Not running under Tauri (plain browser dev): no sync.
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  async function toggleReaderFullscreen() {
    try {
      const win = getCurrentWindow();
      const next = !(await win.isFullscreen().catch(() => readerFs));
      await win.setFullscreen(next);
      setReaderFs(next);
      return;
    } catch {
      // Fall through to element fullscreen (browser dev mode).
    }
    try {
      if (document.fullscreenElement) {
        await document.exitFullscreen();
      } else {
        await readerPaneRef.current?.requestFullscreen();
      }
      setReaderFs(Boolean(document.fullscreenElement));
    } catch {
      setReaderFs(false);
    }
  }

  async function selectWork(bundle: WorkBundle) {
    setSelected(bundle);
    setDetailTitle(bundle.work.title);
    setDetailAuthors(bundle.authors.map((a) => a.author.display_name).join(", "));
    setDetailYear(
      bundle.work.publication_year ? String(bundle.work.publication_year) : "",
    );
    setDetailMsg(null);
    setProgressMsg(null);
    setAnnotations([]);
    setLastSelection(null);
    try {
      await invoke("open_work", { workId: bundle.work.id });
      const item = await invoke<LibraryItem | null>("get_library_item", {
        workId: bundle.work.id,
      });
      if (item) {
        setReadingStatus(item.reading_status);
        setIsFavorite(item.is_favorite);
      }
      const list = await invoke<DigitalAsset[]>("work_assets", {
        workId: bundle.work.id,
      });
      setAssets(list);
      if (list.length > 0) {
        const saved = await invoke<ReadingProgress | null>("get_progress", {
          assetId: list[0].id,
        });
        const position = saved
          ? parseSavedPosition(saved.position_data)
          : { page: 1, cfi: undefined };
        setReaderPage(position.page);
        setEpubCfi(position.cfi);
        await loadAnnotations(list[0].id);
      } else {
        setReaderPage(1);
      }
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  async function importFile(file: File) {
    setImportMsg("Importando…");
    try {
      // Backend hard limit (MAX_IMPORT_BYTES in abc-library):
      // reject before materializing the whole file as a JS number
      // array in memory.
      if (file.size > 100 * 1024 * 1024) {
        setImportMsg(
          `Error al importar: el archivo supera el límite de 100 MiB (${(file.size / 1024 / 1024).toFixed(1)} MiB).`,
        );
        return;
      }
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

  async function saveMetadata() {
    if (!selected) return;
    setDetailMsg(null);
    try {
      const year = detailYear.trim() ? Number(detailYear) : null;
      const updated = await invoke<WorkBundle>("update_work_metadata", {
        workId: selected.work.id,
        title: detailTitle,
        subtitle: null,
        abstractText: null,
        publicationYear: year,
      });
      setSelected(updated);
      setDetailMsg("Metadatos guardados.");
      await refresh(query);
    } catch (error) {
      setDetailMsg(`Error: ${String(error)}`);
    }
  }

  async function saveAuthors() {
    if (!selected) return;
    try {
      const names = detailAuthors
        .split(",")
        .map((name) => name.trim())
        .filter((name) => name.length > 0);
      const updated = await invoke<WorkBundle>("update_work_authors", {
        workId: selected.work.id,
        names,
      });
      setSelected(updated);
      setDetailMsg("Autores guardados.");
      await refresh(query);
    } catch (error) {
      setDetailMsg(`Error: ${String(error)}`);
    }
  }

  async function runGc() {
    setSweepMsg("Buscando huérfanos…");
    try {
      const report = await invoke<GcReport>("gc_orphans");
      setSweepMsg(
        `GC: ${report.scanned} objetos revisados, ${report.removed} huérfanos eliminados (${report.bytes_freed} bytes).`,
      );
    } catch (error) {
      setSweepMsg(`Error: ${String(error)}`);
    }
  }

  async function changeReadingStatus(status: string) {
    if (!selected) return;
    setReadingStatus(status);
    try {
      await invoke("set_reading_status", {
        workId: selected.work.id,
        status,
      });
    } catch (error) {
      setDetailMsg(`Error: ${String(error)}`);
    }
  }

  async function changeFavorite(value: boolean) {
    if (!selected) return;
    setIsFavorite(value);
    try {
      await invoke("set_favorite", { workId: selected.work.id, value });
    } catch (error) {
      setDetailMsg(`Error: ${String(error)}`);
    }
  }

  async function addAnnotation() {
    const asset = assets[0];
    if (!asset) return;
    try {
      await invoke("add_annotation", {
        assetId: asset.id,
        annotationType: annType,
        pageNumber: readerPage,
        content: annContent.trim() ? annContent : null,
        anchorData: null,
      });
      setAnnContent("");
      await loadAnnotations(asset.id);
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  async function deleteAnnotation(id: string) {
    const asset = assets[0];
    try {
      await invoke("delete_annotation", { annotationId: id });
      if (asset) await loadAnnotations(asset.id);
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  async function saveProgress() {
    const asset = assets[0];
    if (!asset) return;
    try {
      const positionData =
        asset.format === "epub" && epubCfi
          ? JSON.stringify({ cfi: epubCfi })
          : JSON.stringify({ page: readerPage });
      await invoke("save_progress", {
        assetId: asset.id,
        positionData,
        percent: null,
      });
      setProgressMsg(
        asset.format === "epub"
          ? "Posición EPUB guardada (CFI)."
          : `Posición guardada en la página ${readerPage}.`,
      );
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  async function highlightSelection() {
    const asset = assets[0];
    // Preferred: the reader-reported selection (carries drawn geometry:
    // PDF rects or an EPUB CFI range). Fallback without geometry: the
    // plain window selection (e.g. text outside the reader panes).
    const captured =
      lastSelection && lastSelection.text ? lastSelection : null;
    const selected =
      captured?.text ?? window.getSelection()?.toString().trim() ?? "";
    if (!asset || !selected) return;
    try {
      await invoke("add_annotation", {
        assetId: asset.id,
        annotationType: "highlight",
        pageNumber: captured?.page ?? readerPage,
        content: selected.slice(0, 500),
        anchorData: captured?.anchorData ?? null,
      });
      await loadAnnotations(asset.id);
      setLastSelection(null);
      setProgressMsg(
        captured?.anchorData
          ? "Resaltado dibujado guardado."
          : "Resaltado guardado como anotación (sin geometría).",
      );
    } catch (error) {
      setProgressMsg(`Error: ${String(error)}`);
    }
  }

  const handleReaderLocation = useCallback((loc: ReaderLocation) => {
    setReaderPage(loc.page);
    if (loc.cfi) setEpubCfi(loc.cfi);
  }, []);

  const asset = assets[0];
  const localNeedle = query.trim().toLowerCase();
  const displayedWorks = localNeedle
    ? works.filter(
        (bundle) =>
          bundle.work.title.toLowerCase().includes(localNeedle) ||
          bundle.authors.some((a) =>
            a.author.display_name.toLowerCase().includes(localNeedle),
          ),
      )
    : works;

  return (
    <main className="container">
      {!selected && (
      <>
      <header className="topbar">
        <div className="brand">P2P ABC</div>
        <div className="top-search">
          <input
            type="search"
            aria-label="Buscar en mi biblioteca"
            value={query}
            onChange={(e) => setQuery(e.currentTarget.value)}
            placeholder="Escribe el título o el autor…"
          />
        </div>
        <label className="import-btn">
          ＋ Añadir libro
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
      </header>
      <p className="meta node-line" role="status">
        Tu biblioteca vive en este PC, sin necesitar internet.{" "}
        {nodeStatus ? "Red de intercambio activa." : "Iniciando la red…"}
      </p>
      {importMsg && <p role="status">{importMsg}</p>}
      <nav className="segmented" aria-label="Vistas principales">
        <button
          type="button"
          className={view === "biblioteca" ? "seg-btn active" : "seg-btn"}
          onClick={() => setView("biblioteca")}
        >
          Mi biblioteca
        </button>
        <button
          type="button"
          className={view === "red" ? "seg-btn active" : "seg-btn"}
          onClick={() => setView("red")}
        >
          Buscar en la red
        </button>
      </nav>

      {view === "red" && (
      <section aria-label="Buscar en la red">
        <h2>Buscar en otros nodos</h2>
        <p className="meta">
          Pregunta a los nodos conectados qué tienen anunciado con
          ese título. Buscar no descarga nada: para quedarte un
          archivo, pulsa «Descargar» en su resultado.
        </p>
        <div className="row">
          <label>
            Título o parte del título
            <input
              type="search"
              value={netQuery}
              onChange={(e) => setNetQuery(e.currentTarget.value)}
              placeholder="Ej.: preservacion"
            />
          </label>
          <button
            type="button"
            disabled={netSearching || !netQuery.trim()}
            onClick={() => void searchNetwork()}
          >
            {netSearching ? "Buscando…" : "Buscar en la red"}
          </button>
        </div>
        {netMsg && <p role="status">{netMsg}</p>}
        <ul className="net-results">
          {netResults.map((hit) => (
            <li key={hit.cid} className="net-item">
              <BookCover title={hit.title} format={hit.format} />
              <div className="net-item-meta">
                <strong>{hit.title}</strong>
                <span className="meta">
                  {hit.format.toUpperCase()} · {hit.size_bytes} bytes · CID{" "}
                  {hit.cid.slice(0, 16)}…
                </span>
              </div>
              {downloadedCids.includes(hit.cid) ? (
                <span className="meta">(ya está en tu biblioteca)</span>
              ) : (
                <button
                  type="button"
                  disabled={downloadingCid !== null}
                  onClick={() => void downloadHit(hit)}
                >
                  {downloadingCid === hit.cid ? "Descargando…" : "Descargar"}
                </button>
              )}
            </li>
          ))}
        </ul>
      </section>)}

      {view === "biblioteca" && (
      <section aria-label="Obras">
        <h2>Mi biblioteca</h2>
        <p className="meta">
          Estos son los archivos que tienes en tu PC. Haz clic en uno
          para leerlo y ver sus detalles.
        </p>
        {load.kind === "loading" && <p role="status">Cargando biblioteca…</p>}
        {load.kind === "error" && (
          <p role="alert">No se pudo cargar la biblioteca: {load.message}</p>
        )}
        {load.kind === "ready" && works.length === 0 && (
          <div className="empty-state">
            <p>
              <strong>Tu biblioteca está vacía</strong>
            </p>
            <p>
              Añade tu primer libro o artículo, o busca algo que ya
              tengan otros nodos de la red.
            </p>
            <div className="row">
              <label className="import-btn">
                ＋ Añadir libro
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
              <button type="button" onClick={() => setView("red")}>
                Buscar en la red
              </button>
            </div>
          </div>
        )}
        {load.kind === "ready" &&
          works.length > 0 &&
          displayedWorks.length === 0 && (
            <p>Sin coincidencias en tu biblioteca.</p>
          )}
        <div className="cover-grid">
          {displayedWorks.map((bundle) => {
            const coverAsset = coverAssets[bundle.work.id];
            const authors = bundle.authors
              .map((a) => a.author.display_name)
              .join(", ");
            return (
              <button
                key={bundle.work.id}
                type="button"
                className="book-card"
                onClick={() => {
                  void selectWork(bundle);
                  document
                    .getElementById("detalle")
                    ?.scrollIntoView({ behavior: "smooth" });
                }}
              >
                <BookCover
                  assetId={coverAsset?.id}
                  format={coverAsset?.format}
                  title={bundle.work.title}
                  author={authors}
                />
                <span className="book-title">{bundle.work.title}</span>
                <span className="book-meta">
                  {authors}
                  {bundle.work.publication_year
                    ? ` · ${bundle.work.publication_year}`
                    : ""}
                  {coverAsset ? ` · ${coverAsset.format.toUpperCase()}` : ""}
                </span>
              </button>
            );
          })}
        </div>
      </section>)}
      </>
      )}

      {selected && (
        <section id="detalle" className="reading-mode" aria-label="Lectura">
          <div className="reader-topbar">
            <button
            type="button"
            className="back-btn"
            onClick={() => setSelected(null)}
          >
            ← Volver a mi biblioteca
          </button>
            <span className="reader-title">{selected.work.title}</span>
            <button
              type="button"
              onClick={() => void toggleReaderFullscreen()}
            >
              {readerFs ? "⛶ Salir de pantalla completa" : "⛶ Pantalla completa"}
            </button>
          </div>
          {asset ? (
            <div className={readerFs ? "reader-pane fs-active" : "reader-pane"} ref={readerPaneRef}>
                
              <Reader
                assetId={asset.id}
                format={asset.format}
                initialPage={readerPage}
                initialCfi={epubCfi}
                highlights={annotations.filter(
                  (ann) => ann.annotation_type === "highlight",
                )}
                onSelectionCapture={setLastSelection}
                onLocation={handleReaderLocation}
              />
              <div className="row">
                <button type="button" onClick={() => void saveProgress()}>
                  Guardar posición (página {readerPage})
                </button>
              </div>
              {progressMsg && <p role="status">{progressMsg}</p>}
              </div>
          ) : (
            <p>Esta obra no tiene archivos importados.</p>
          )}
          <details className="work-details">
            <summary>Ficha del documento y anotaciones</summary>
            <h2>{selected.work.title}</h2>

          <div className="row">
            <label>
              Título
              <input
                type="text"
                value={detailTitle}
                onChange={(e) => setDetailTitle(e.currentTarget.value)}
              />
            </label>
            <label>
              Año
              <input
                type="number"
                value={detailYear}
                onChange={(e) => setDetailYear(e.currentTarget.value)}
              />
            </label>
            <button type="button" onClick={() => void saveMetadata()}>
              Guardar metadatos
            </button>
            <label>
              Autores (separados por comas)
              <input
                type="text"
                value={detailAuthors}
                onChange={(e) => setDetailAuthors(e.currentTarget.value)}
              />
            </label>
            <button type="button" onClick={() => void saveAuthors()}>
              Guardar autores
            </button>
          </div>

          <div className="row">
            <label>
              Estado de lectura
              <select
                value={readingStatus}
                onChange={(e) => void changeReadingStatus(e.currentTarget.value)}
              >
                <option value="pending">Pendiente</option>
                <option value="reading">Leyendo</option>
                <option value="read">Leído</option>
                <option value="abandoned">Abandonado</option>
              </select>
            </label>
            <label>
              Favorito
              <input
                type="checkbox"
                checked={isFavorite}
                onChange={(e) => void changeFavorite(e.currentTarget.checked)}
              />
            </label>
          </div>
          {detailMsg && <p role="status">{detailMsg}</p>}

          
            {asset && (
              <>
                
              <p>
                Archivo: {asset.format} · {asset.size_bytes} bytes
              </p>
              <p className="meta">
                Distribución en la red: siempre activada (política de
                circulación libre del propietario).
              </p>
              <details>
                <summary>Avanzado: manifiesto firmado y normalizar</summary>
                <div className="row">
                  <button type="button" onClick={() => void createManifest()}>
                    Crear manifiesto firmado
                  </button>
                  {asset.format === "pdf" && (
                    <button type="button" onClick={() => void normalizePdf()}>
                      Normalizar PDF
                    </button>
                  )}
                </div>
                {manifestMsg && <p role="status">{manifestMsg}</p>}
                {normalizeMsg && <p role="status">{normalizeMsg}</p>}
              </details>
              
                <h3>Anotaciones</h3>
              <div className="row">
                <label>
                  Tipo
                  <select
                    value={annType}
                    onChange={(e) => setAnnType(e.currentTarget.value)}
                  >
                    <option value="note">Nota</option>
                    <option value="highlight">Resaltado</option>
                    <option value="bookmark">Marcador</option>
                  </select>
                </label>
                <label>
                  Texto
                  <input
                    type="text"
                    value={annContent}
                    onChange={(e) => setAnnContent(e.currentTarget.value)}
                    placeholder="Contenido (opcional)"
                  />
                </label>
                <button type="button" onClick={() => void addAnnotation()}>
                  Añadir en página {readerPage}
                </button>
                <button
                  type="button"
                  onMouseDown={(e) => {
                    // Keep the text selection alive for the click handler.
                    e.preventDefault();
                    void highlightSelection();
                  }}
                >
                  Resaltar selección
                </button>
              </div>
              <ul>
                {annotations.map((ann) => (
                  <li key={ann.id}>
                    [{ann.annotation_type}]
                    {ann.page_number !== null ? ` p.${ann.page_number}` : ""}{" "}
                    {ann.content ?? ""}{" "}
                    <button
                      type="button"
                      onClick={() => void deleteAnnotation(ann.id)}
                    >
                      Borrar
                    </button>
                  </li>
                ))}
              </ul>
              </>
            )}
          </details>
        </section>
      )}
      <details className="advanced">
        <summary>Opciones avanzadas</summary>
        <p className="meta">
          Colecciones, mantenimiento, preservación automática,
          dispositivos y sincronización. No hacen falta para buscar
          ni para leer.
        </p>
      <section aria-label="Verificación">
        <h2>Mantenimiento</h2>
        <p className="meta">
          Comprobaciones de tus archivos locales. La copia automática
          de archivos escasos (preservación) queda para más adelante.
        </p>
        <div className="preservation-box">
          <label>
            <input
              type="checkbox"
              checked={presEnabled}
              onChange={(e) => setPresEnabled(e.currentTarget.checked)}
            />{" "}
            Descargar automáticamente archivos con pocas copias
          </label>
          <div className="row">
            <label>
              Espacio que prestas (MB)
              <input
                type="number"
                min={0}
                value={presQuotaMb}
                onChange={(e) => setPresQuotaMb(e.currentTarget.value)}
                placeholder="10240"
              />
            </label>
            <label>
              Revisar cada (segundos)
              <input
                type="number"
                min={10}
                max={86400}
                value={presIntervalSecs}
                onChange={(e) => setPresIntervalSecs(e.currentTarget.value)}
              />
            </label>
            <button type="button" onClick={() => void savePreservationSettings()}>
              Guardar espacio
            </button>
          </div>
          <p className="meta">
            En uso ahora: {(presUsedBytes / 1048576).toFixed(1)} MB de{" "}
            {presQuotaMb || "∞"} MB prestados. Si un archivo tiene ya
            suficientes copias en otros equipos, la tuya se borra sola;
            tus descargas personales nunca se borran.
          </p>
          {presMsg && <p role="status">{presMsg}</p>}
        </div>
        <button type="button" onClick={() => void runSweep()}>
          Ejecutar sweep de verificación
        </button>{" "}
        <button type="button" onClick={() => void runGc()}>
          Limpiar huérfanos
        </button>
        {sweepMsg && <p role="status">{sweepMsg}</p>}
        <details>
          <summary>Avanzado: preservación automática y DHT</summary>
          <p className="meta">
            Copias automáticas de archivos con pocas copias y
            búsqueda de proveedores DHT. Diferido por ahora.
          </p>
          <div className="row">
            <button type="button" onClick={() => void runPreservationPass()}>
              Pasada de preservación (red)
            </button>
            <button
              type="button"
              disabled={!asset}
              onClick={() => void dhtLookup()}
            >
              Buscar proveedores DHT (archivo seleccionado)
            </button>
          </div>
          {preservationMsg && <p role="status">{preservationMsg}</p>}
          {dhtMsg && <p role="status">{dhtMsg}</p>}
        </details>
      </section>

      <section aria-label="Colecciones">
        <h2>Colecciones</h2>
        <div className="row">
          <label>
            Nombre
            <input
              type="text"
              value={collectionName}
              onChange={(e) => setCollectionName(e.currentTarget.value)}
              placeholder="Nueva colección"
            />
          </label>
          <button type="button" onClick={() => void createCollection()}>
            Crear colección
          </button>
        </div>
        <ul>
          {collections.map((collection) => (
            <li key={collection.id}>
              {collection.name}{" "}
              <button
                type="button"
                disabled={!selected}
                onClick={() => void addSelectedToCollection(collection.id)}
              >
                Añadir obra seleccionada
              </button>{" "}
              <button
                type="button"
                onClick={() => void exportCollection(collection.id)}
              >
                Exportar firmada
              </button>
            </li>
          ))}
        </ul>
        <label>
          Colección firmada (JSON)
          <textarea
            value={collectionJson}
            onChange={(e) => setCollectionJson(e.currentTarget.value)}
            rows={5}
            cols={60}
          />
        </label>
        <div className="row">
          <button type="button" onClick={() => void importCollection()}>
            Importar colección firmada
          </button>
        </div>
        {collectionsMsg && <p role="status">{collectionsMsg}</p>}
      </section>

      <section aria-label="Dispositivos emparejados">
        <h2>Dispositivos emparejados</h2>
        {ownPubkey && (
          <p>
            Tu clave pública (para emparejar en otro dispositivo):{" "}
            <code>{ownPubkey}</code>
          </p>
        )}
        <p>
          Tu identificador en la red (Peer ID, para que otro equipo te
          lo pida al sincronizar):{" "}
          <code>{nodeStatus?.peer_id ?? "arrancando…"}</code>
        </p>
        <p>
          Tu dirección para conectar desde otro equipo (copia esto y
          pégalo en su app):{" "}
          <code>
            {nodeStatus
              ? `${(nodeStatus.listen_addr ?? "").replace(/\/p2p\/.*$/, "")}/p2p/${nodeStatus.peer_id}`
              : "arrancando…"}
          </code>
        </p>
        {nodeStatus?.connect_code && (
          <p>
            Tu código de conexión (más corto para copiar o dictar):{" "}
            <code>{nodeStatus.connect_code}</code>
          </p>
        )}
        <div className="row">
          <label>
            Conectar con otro nodo (pega su dirección o su código P2P-…)
            <input
              type="text"
              value={bootstrapAddr}
              onChange={(e) => setBootstrapAddr(e.currentTarget.value)}
              placeholder="P2P-… o /ip4/…/tcp/…/p2p/…"
            />
          </label>
          <button
            type="button"
            disabled={!bootstrapAddr.trim()}
            onClick={() => void connectToNode()}
          >
            Conectar
          </button>
        </div>
        {bootstrapMsg && <p role="status">{bootstrapMsg}</p>}
        <p className="meta">
          Si el otro equipo está en otra red, necesita una dirección
          alcanzable (misma red local, VPN tipo Tailscale o IP pública
          con el puerto accesible).
        </p>
        <div className="row">
          <label>
            Clave pública (hex)
            <input
              type="text"
              value={devicePubkey}
              onChange={(e) => setDevicePubkey(e.currentTarget.value)}
              placeholder="64 caracteres hex"
            />
          </label>
          <label>
            Nombre
            <input
              type="text"
              value={deviceName}
              onChange={(e) => setDeviceName(e.currentTarget.value)}
            />
          </label>
          <button type="button" onClick={() => void pairDevice()}>
            Emparejar
          </button>
        </div>
        <ul>
          {devices.map((device) => (
            <li key={device.pubkey_hex}>
              {device.name} · {device.pubkey_hex.slice(0, 12)}…{" "}
              {device.revoked_at ? "(revocado)" : "(activo)"}{" "}
              {!device.revoked_at && (
                <button
                  type="button"
                  onClick={() => void revokeDevice(device.pubkey_hex)}
                >
                  Revocar
                </button>
              )}
            </li>
          ))}
        </ul>
        {devicesMsg && <p role="status">{devicesMsg}</p>}
      </section>

      <section aria-label="Sincronización privada">
        <h2>Sincronización privada</h2>
        <div className="row">
          <label>
            Contraseña del bundle
            <input
              type="password"
              value={syncPassphrase}
              onChange={(e) => setSyncPassphrase(e.currentTarget.value)}
            />
          </label>
          <button type="button" onClick={() => void exportSync()}>
            Exportar bundle cifrado
          </button>
        </div>
        <label>
          Bundle (hex)
          <textarea
            value={syncHex}
            onChange={(e) => setSyncHex(e.currentTarget.value)}
            rows={4}
            cols={60}
          />
        </label>
        <div className="row">
          <button type="button" onClick={() => void importSync()}>
            Importar bundle
          </button>
        </div>
        <div className="row">
          <label>
            Peer ID del dispositivo emparejado
            <input
              type="text"
              value={syncPeerId}
              onChange={(e) => setSyncPeerId(e.currentTarget.value)}
              placeholder="12D3KooW…"
            />
          </label>
          <button type="button" onClick={() => void pushSync()}>
            Enviar sync en vivo al peer
          </button>
        </div>
        {syncMsg && <p role="status">{syncMsg}</p>}
      </section>
      </details>
    </main>
  );
}

export default App;
