import { useState, useEffect, useCallback, useRef, useMemo } from "react";
import { formatCents } from "../lib/money";
import { api } from "../services/api";
import { hasPermission } from "../lib/permissions";
import type { CashierUser, SaleReceipt, SaleReturnDto, SaleSummaryItem } from "../types";
import { ReceiptModal } from "./ReceiptModal";
import { SaleReturnModal } from "./SaleReturnModal";

interface RecentSalesModalProps {
  isOpen: boolean;
  cashier?: CashierUser | null;
  currentUserId?: number;
  terminalCode?: string;
  businessName?: string;
  businessNit?: string;
  businessAddress?: string;
  businessPhone?: string;
  businessCity?: string;
  businessRegimen?: string;
  businessLogo?: string;
  onClose: () => void;
  onSaleReturned?: (ret: SaleReturnDto) => void;
}

type StatusFilter = "all" | "none" | "partial" | "full";

const STATUS_FILTERS: Array<{ id: StatusFilter; label: string }> = [
  { id: "all", label: "Todos" },
  { id: "none", label: "Completadas" },
  { id: "partial", label: "Dev. Parcial" },
  { id: "full", label: "Dev. Total" },
];

function formatSaleDate(raw?: string | null): string {
  if (!raw) return "-";
  try {
    const normalized = raw.includes("T") || raw.endsWith("Z") ? raw : raw.replace(" ", "T");
    const d = new Date(normalized);
    if (isNaN(d.getTime())) return raw;
    return d.toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return raw;
  }
}

function buildRemoteFallbackReceipt(s: SaleSummaryItem): SaleReceipt {
  return {
    id: s.id,
    folio: s.folio,
    customerId: s.customerId,
    customerName: s.customerName,
    customerTaxId: s.customerTaxId,
    cashierName: s.cashierName,
    subtotalCents: s.subtotalCents,
    discountCents: s.discountCents,
    taxCents: s.taxCents,
    totalCents: s.totalCents,
    paidCents: s.paidCents,
    changeCents: s.changeCents,
    reprintCount: s.reprintCount,
    lastReprintedAt: null,
    returnStatus: s.returnStatus,
    returnedCents: s.returnedCents,
    createdAt: s.createdAt,
    itemsCount: s.itemsCount,
    items: [],
    payments: [
      {
        id: 1,
        method: s.paymentSummary,
        methodName: s.paymentSummary,
        amountCents: s.paidCents,
      },
    ],
    returns: [],
  };
}

function StatusBadge({ status }: { status: string }) {
  if (status === "full") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold bg-rose-100 text-rose-800 dark:bg-rose-950/80 dark:text-rose-300 border border-rose-200 dark:border-rose-800/70">
        <span className="w-1.5 h-1.5 rounded-full bg-rose-500" />
        Devuelto
      </span>
    );
  }
  if (status === "partial") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-100 text-amber-800 dark:bg-amber-950/80 dark:text-amber-300 border border-amber-200 dark:border-amber-800/70">
        <span className="w-1.5 h-1.5 rounded-full bg-amber-500" />
        Dev. Parcial
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-100 text-emerald-800 dark:bg-emerald-950/80 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800/70">
      <span className="w-1.5 h-1.5 rounded-full bg-emerald-500" />
      Completada
    </span>
  );
}

export function RecentSalesModal({
  isOpen,
  cashier = null,
  currentUserId,
  terminalCode,
  businessName,
  businessNit,
  businessAddress,
  businessPhone,
  businessCity,
  businessRegimen,
  businessLogo,
  onClose,
  onSaleReturned,
}: RecentSalesModalProps) {
  const [sales, setSales] = useState<SaleSummaryItem[]>([]);
  const [searchQuery, setSearchQuery] = useState("");
  const [debouncedRemoteQuery, setDebouncedRemoteQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [scope, setScope] = useState<"local" | "remote">("local");
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [hasMoreRemote, setHasMoreRemote] = useState(false);
  const [nextRemoteOffset, setNextRemoteOffset] = useState<number | null>(null);
  const [selectedSaleId, setSelectedSaleId] = useState<number | null>(null);
  const [selectedAction, setSelectedAction] = useState<"view" | "return">("view");

  // Estado de acceso Cloud (consultado al abrir el modal)
  const [cloudAccess, setCloudAccess] = useState<{
    checked: boolean;
    allowed: boolean;
    isPaired: boolean;
  }>({ checked: false, allowed: false, isPaired: false });
  const [remoteError, setRemoteError] = useState<{
    kind: "cloud_required" | "unpaired" | "offline" | "error";
    message: string;
  } | null>(null);

  // Vista previa en vivo del panel derecho (solo en memoria RAM, nunca en SQLite)
  const [previewDetail, setPreviewDetail] = useState<SaleReceipt | null>(null);
  const [loadingPreview, setLoadingPreview] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const detailCacheRef = useRef<Map<number, SaleReceipt>>(new Map());
  const remoteDetailCacheRef = useRef<Map<string, SaleReceipt>>(new Map());
  const requestSeqRef = useRef(0);

  // Submodales
  const [viewingReceipt, setViewingReceipt] = useState<SaleReceipt | null>(null);
  const [returningSale, setReturningSale] = useState<SaleReceipt | null>(null);

  const searchInputRef = useRef<HTMLInputElement>(null);
  const rowRefs = useRef<Map<number, HTMLButtonElement>>(new Map());

  const canProcessReturns = hasPermission(cashier, "pos:anular");

  const classifyRemoteError = useCallback((err: unknown) => {
    const raw = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
    if (raw.includes("CLOUD_REQUIRED")) {
      setCloudAccess((prev) => ({ ...prev, checked: true, allowed: false }));
      return {
        kind: "cloud_required" as const,
        message: raw.replace(/^.*CLOUD_REQUIRED:\s*/, ""),
      };
    }
    if (raw.includes("UNPAIRED")) {
      setCloudAccess((prev) => ({ ...prev, checked: true, allowed: false, isPaired: false }));
      return {
        kind: "unpaired" as const,
        message: raw.replace(/^.*UNPAIRED:\s*/, ""),
      };
    }
    if (raw.includes("OFFLINE")) {
      return {
        kind: "offline" as const,
        message: raw.replace(/^.*OFFLINE:\s*/, ""),
      };
    }
    return {
      kind: "error" as const,
      message: raw.replace(/^.*CLOUD_ERROR:\s*/, "") || "No se pudo consultar el historial en la nube.",
    };
  }, []);

  // Debounce de búsqueda únicamente para consultas Cloud (en local es instantáneo)
  useEffect(() => {
    if (scope !== "remote") {
      setDebouncedRemoteQuery(searchQuery);
      return;
    }
    const timer = setTimeout(() => {
      setDebouncedRemoteQuery(searchQuery);
    }, 300);
    return () => clearTimeout(timer);
  }, [searchQuery, scope]);

  // Verificar acceso Cloud al abrir el modal y limpiar cachés efímeras al cerrar
  useEffect(() => {
    if (!isOpen) {
      detailCacheRef.current.clear();
      remoteDetailCacheRef.current.clear();
      return;
    }
    let cancelled = false;
    api.licensing
      .getPlanInfo()
      .then((info) => {
        if (!cancelled) {
          setCloudAccess({
            checked: true,
            allowed: Boolean(info.permite_sync_cloud),
            isPaired: Boolean(info.is_paired),
          });
        }
      })
      .catch(() => {
        if (!cancelled) {
          setCloudAccess({ checked: true, allowed: false, isPaired: false });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [isOpen]);

  const activeQuery = scope === "remote" ? debouncedRemoteQuery : searchQuery;

  const fetchSales = useCallback(async () => {
    const reqId = ++requestSeqRef.current;
    setRemoteError(null);

    if (scope === "remote") {
      if (!cloudAccess.checked) return;
      if (!cloudAccess.allowed) {
        setSales([]);
        setHasMoreRemote(false);
        setNextRemoteOffset(null);
        setSelectedSaleId(null);
        setPreviewDetail(null);
        setRemoteError({
          kind: cloudAccess.isPaired ? "cloud_required" : "unpaired",
          message: cloudAccess.isPaired
            ? "El historial de ventas de todas las cajas requiere un plan con acceso a la nube."
            : "Vincula esta terminal a tu cuenta Cloud para consultar ventas de otras cajas.",
        });
        return;
      }
    }

    setLoading(true);
    try {
      let data: SaleSummaryItem[] = [];
      if (scope === "remote") {
        const page = await api.sales.listRemote({
          query: activeQuery.trim() || undefined,
          limit: 30,
          offset: 0,
        });
        if (reqId !== requestSeqRef.current) return;
        data = page.items;
        setHasMoreRemote(page.hasMore);
        setNextRemoteOffset(page.nextOffset ?? null);
      } else {
        data = await api.sales.listRecent({
          query: activeQuery.trim() || undefined,
          statusFilter: statusFilter !== "all" ? statusFilter : undefined,
          limit: 100,
        });
        if (reqId !== requestSeqRef.current) return;
        setHasMoreRemote(false);
        setNextRemoteOffset(null);
      }
      setSales(data);
      if (data.length > 0) {
        setSelectedSaleId((prev) =>
          prev !== null && data.some((d) => d.id === prev) ? prev : data[0].id
        );
      } else {
        setSelectedSaleId(null);
        setPreviewDetail(null);
      }
    } catch (err) {
      if (reqId !== requestSeqRef.current) return;
      if (scope === "remote") {
        setSales([]);
        setHasMoreRemote(false);
        setNextRemoteOffset(null);
        setSelectedSaleId(null);
        setPreviewDetail(null);
        setRemoteError(classifyRemoteError(err));
      } else {
        console.error("Error al cargar historial de ventas:", err);
      }
    } finally {
      if (reqId === requestSeqRef.current) {
        setLoading(false);
      }
    }
  }, [activeQuery, statusFilter, scope, cloudAccess, classifyRemoteError]);

  const handleLoadMoreRemote = useCallback(async () => {
    if (scope !== "remote" || !hasMoreRemote || nextRemoteOffset === null || loadingMore) return;
    setLoadingMore(true);
    try {
      const page = await api.sales.listRemote({
        query: activeQuery.trim() || undefined,
        limit: 30,
        offset: nextRemoteOffset,
      });
      setSales((prev) => [...prev, ...page.items]);
      setHasMoreRemote(page.hasMore);
      setNextRemoteOffset(page.nextOffset ?? null);
    } catch (err) {
      setRemoteError(classifyRemoteError(err));
    } finally {
      setLoadingMore(false);
    }
  }, [scope, hasMoreRemote, nextRemoteOffset, loadingMore, activeQuery, classifyRemoteError]);

  useEffect(() => {
    if (isOpen) {
      fetchSales();
    }
  }, [isOpen, fetchSales]);

  useEffect(() => {
    if (isOpen) {
      setTimeout(() => searchInputRef.current?.focus(), 80);
    }
  }, [isOpen]);

  const selectedIndex = useMemo(
    () => sales.findIndex((s) => s.id === selectedSaleId),
    [sales, selectedSaleId]
  );

  const selectedSale = selectedIndex >= 0 ? sales[selectedIndex] : null;
  const isRemoteSelected = Boolean(
    selectedSale && (Boolean(selectedSale.remoteId) || selectedSale.id >= 900_000_000)
  );
  const canReturnSelected = Boolean(
    selectedSale &&
      !isRemoteSelected &&
      canProcessReturns &&
      selectedSale.returnStatus !== "full"
  );

  // Cargar vista previa de la venta seleccionada (local desde SQLite o remota on-demand vía API Cloud)
  useEffect(() => {
    if (!isOpen || !selectedSale) {
      setPreviewDetail(null);
      setLoadingPreview(false);
      setPreviewError(null);
      return;
    }

    setPreviewError(null);

    if (isRemoteSelected) {
      const remoteId = selectedSale.remoteId;
      if (!remoteId) {
        setPreviewDetail(buildRemoteFallbackReceipt(selectedSale));
        setLoadingPreview(false);
        return;
      }

      const cachedRemote = remoteDetailCacheRef.current.get(remoteId);
      if (cachedRemote) {
        setPreviewDetail(cachedRemote);
        setLoadingPreview(false);
        return;
      }

      let cancelled = false;
      setLoadingPreview(true);
      const timer = setTimeout(async () => {
        try {
          const detail = await api.sales.getRemoteDetail(remoteId);
          if (!cancelled) {
            remoteDetailCacheRef.current.set(remoteId, detail);
            setPreviewDetail(detail);
          }
        } catch (err) {
          if (!cancelled) {
            console.error("Error al cargar detalle remoto de venta:", err);
            setPreviewError("No se pudo cargar el detalle de productos desde la nube.");
            setPreviewDetail(buildRemoteFallbackReceipt(selectedSale));
          }
        } finally {
          if (!cancelled) setLoadingPreview(false);
        }
      }, 150);

      return () => {
        cancelled = true;
        clearTimeout(timer);
      };
    }

    const cached = detailCacheRef.current.get(selectedSale.id);
    if (cached) {
      setPreviewDetail(cached);
      setLoadingPreview(false);
      return;
    }

    let cancelled = false;
    setLoadingPreview(true);
    const timer = setTimeout(async () => {
      try {
        const detail = await api.sales.getDetail(selectedSale.id);
        if (!cancelled) {
          detailCacheRef.current.set(selectedSale.id, detail);
          setPreviewDetail(detail);
        }
      } catch (err) {
        if (!cancelled) {
          console.error("Error al cargar vista previa de venta:", err);
          setPreviewDetail(null);
        }
      } finally {
        if (!cancelled) setLoadingPreview(false);
      }
    }, 90);

    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [isOpen, selectedSale, isRemoteSelected]);

  // Mantener visible la fila seleccionada al navegar con teclado
  useEffect(() => {
    if (selectedSaleId === null) return;
    const row = rowRefs.current.get(selectedSaleId);
    row?.scrollIntoView({ block: "nearest" });

    if (!canReturnSelected) {
      setSelectedAction("view");
    }
  }, [selectedSaleId, canReturnSelected]);

  const resolveSaleDetail = useCallback(
    async (saleId: number): Promise<SaleReceipt | null> => {
      const s = sales.find((x) => x.id === saleId);
      if (s && (s.remoteId || saleId >= 900_000_000)) {
        if (s.remoteId) {
          const cachedRemote = remoteDetailCacheRef.current.get(s.remoteId);
          if (cachedRemote) return cachedRemote;
          try {
            const detail = await api.sales.getRemoteDetail(s.remoteId);
            remoteDetailCacheRef.current.set(s.remoteId, detail);
            return detail;
          } catch {
            return buildRemoteFallbackReceipt(s);
          }
        }
        return buildRemoteFallbackReceipt(s);
      }
      const cached = detailCacheRef.current.get(saleId);
      if (cached) return cached;
      const detail = await api.sales.getDetail(saleId);
      detailCacheRef.current.set(saleId, detail);
      return detail;
    },
    [sales]
  );

  const handleOpenReceipt = useCallback(
    async (saleId: number) => {
      try {
        const detail = await resolveSaleDetail(saleId);
        if (detail) setViewingReceipt(detail);
      } catch (err) {
        console.error("Error al obtener detalle de venta:", err);
      }
    },
    [resolveSaleDetail]
  );

  const handleOpenReturn = useCallback(
    async (saleId: number) => {
      if (!canProcessReturns || saleId >= 900_000_000) return;
      try {
        const detail = await resolveSaleDetail(saleId);
        if (detail) setReturningSale(detail);
      } catch (err) {
        console.error("Error al preparar devolución:", err);
      }
    },
    [canProcessReturns, resolveSaleDetail]
  );

  // Navegación completa por teclado
  useEffect(() => {
    if (!isOpen) return;
    const handleKey = (e: KeyboardEvent) => {
      if (viewingReceipt) return;
      if (returningSale) {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          setReturningSale(null);
        }
        return;
      }

      const isSearchFocused = document.activeElement === searchInputRef.current;

      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        if (isSearchFocused && searchQuery.trim().length > 0) {
          setSearchQuery("");
        } else {
          onClose();
        }
        return;
      }

      if (e.key === "ArrowDown") {
        e.preventDefault();
        if (isSearchFocused) searchInputRef.current?.blur();
        if (sales.length === 0) return;
        const nextIdx = selectedIndex < 0 ? 0 : Math.min(selectedIndex + 1, sales.length - 1);
        setSelectedSaleId(sales[nextIdx].id);
        return;
      }

      if (e.key === "ArrowUp") {
        e.preventDefault();
        if (isSearchFocused) searchInputRef.current?.blur();
        if (sales.length === 0) return;
        const prevIdx = selectedIndex < 0 ? 0 : Math.max(selectedIndex - 1, 0);
        setSelectedSaleId(sales[prevIdx].id);
        return;
      }

      if (e.key === "PageDown") {
        e.preventDefault();
        if (isSearchFocused) searchInputRef.current?.blur();
        if (sales.length === 0) return;
        const nextIdx = selectedIndex < 0 ? 0 : Math.min(selectedIndex + 8, sales.length - 1);
        setSelectedSaleId(sales[nextIdx].id);
        return;
      }

      if (e.key === "PageUp") {
        e.preventDefault();
        if (isSearchFocused) searchInputRef.current?.blur();
        if (sales.length === 0) return;
        const prevIdx = selectedIndex < 0 ? 0 : Math.max(selectedIndex - 8, 0);
        setSelectedSaleId(sales[prevIdx].id);
        return;
      }

      if (!isSearchFocused && e.key === "Home" && sales.length > 0) {
        e.preventDefault();
        setSelectedSaleId(sales[0].id);
        return;
      }

      if (!isSearchFocused && e.key === "End" && sales.length > 0) {
        e.preventDefault();
        setSelectedSaleId(sales[sales.length - 1].id);
        return;
      }

      if (!isSearchFocused && e.key === "ArrowRight") {
        e.preventDefault();
        if (canReturnSelected) {
          setSelectedAction("return");
        }
        return;
      }

      if (!isSearchFocused && e.key === "ArrowLeft") {
        e.preventDefault();
        setSelectedAction("view");
        return;
      }

      if (e.key === "Enter" && selectedSale) {
        e.preventDefault();
        e.stopPropagation();
        if (selectedAction === "return" && canReturnSelected) {
          handleOpenReturn(selectedSale.id);
        } else {
          handleOpenReceipt(selectedSale.id);
        }
        return;
      }

      if (e.key === "F2") {
        e.preventDefault();
        e.stopPropagation();
        setScope((prev) => (prev === "local" ? "remote" : "local"));
        return;
      }

      if (e.key === "F3") {
        e.preventDefault();
        e.stopPropagation();
        setStatusFilter((prev) => {
          const i = STATUS_FILTERS.findIndex((f) => f.id === prev);
          return STATUS_FILTERS[(i + 1) % STATUS_FILTERS.length].id;
        });
        return;
      }

      if (e.key === "F4" || (!isSearchFocused && (e.key === "r" || e.key === "R") && !e.ctrlKey && !e.altKey)) {
        e.preventDefault();
        e.stopPropagation();
        if (canReturnSelected && selectedSale) {
          handleOpenReturn(selectedSale.id);
        }
        return;
      }

      if ((e.key === "/" && !isSearchFocused) || (e.ctrlKey && e.key.toLowerCase() === "f")) {
        e.preventDefault();
        e.stopPropagation();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
    };
    window.addEventListener("keydown", handleKey, { capture: true });
    return () => window.removeEventListener("keydown", handleKey, { capture: true });
  }, [
    isOpen,
    viewingReceipt,
    returningSale,
    sales,
    selectedIndex,
    selectedSale,
    selectedAction,
    canReturnSelected,
    searchQuery,
    onClose,
    handleOpenReceipt,
    handleOpenReturn,
  ]);

  const handleReturnSuccess = (ret: SaleReturnDto) => {
    detailCacheRef.current.clear();
    fetchSales();
    onSaleReturned?.(ret);
  };

  if (!isOpen) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/65 backdrop-blur-xs p-3 sm:p-5 animate-in fade-in duration-150 select-none"
      onClick={(e) => {
        if (e.target === e.currentTarget && !viewingReceipt && !returningSale) {
          onClose();
        }
      }}
    >
      <div className="bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-2xl max-w-6xl w-full flex flex-col h-[88vh] overflow-hidden">
        {/* Cabecera */}
        <div className="shrink-0 px-5 py-3.5 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3 bg-slate-50/90 dark:bg-slate-950/60">
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-10 h-10 rounded-xl bg-emerald-100 dark:bg-emerald-950/80 border border-emerald-200/80 dark:border-emerald-800/60 flex items-center justify-center text-lg text-emerald-700 dark:text-emerald-400 shrink-0">
              🕒
            </div>
            <div className="min-w-0">
              <h2 className="text-base font-bold text-slate-900 dark:text-white leading-tight truncate">
                Historial de Ventas
              </h2>
              <p className="text-xs text-slate-500 dark:text-slate-400 truncate">
                Elige una venta con <span className="font-mono font-semibold text-slate-700 dark:text-slate-300">↑ ↓</span> para ver sus productos al instante
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2.5">
            {/* Switch Ámbito Local / Nube */}
            <div className="flex items-center bg-slate-200/70 dark:bg-slate-800 p-1 rounded-xl text-xs font-semibold">
              <button
                type="button"
                onClick={() => setScope("local")}
                className={`px-3 py-1.5 rounded-lg transition-all cursor-pointer flex items-center gap-1.5 ${
                  scope === "local"
                    ? "bg-white dark:bg-slate-900 text-slate-900 dark:text-white shadow-xs"
                    : "text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                }`}
                title="Ventas realizadas en esta caja física (F2)"
              >
                <span>💻</span>
                <span>Esta Caja</span>
              </button>
              <button
                type="button"
                onClick={() => setScope("remote")}
                className={`px-3 py-1.5 rounded-lg transition-all cursor-pointer flex items-center gap-1.5 ${
                  scope === "remote"
                    ? cloudAccess.allowed
                      ? "bg-emerald-600 text-white shadow-xs"
                      : "bg-amber-600 text-white shadow-xs"
                    : "text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                }`}
                title={
                  cloudAccess.allowed
                    ? "Consulta en vivo en la nube de todas las cajas de la empresa (F2)"
                    : "Requiere acceso a la nube (F2)"
                }
              >
                <span>{cloudAccess.allowed || !cloudAccess.checked ? "☁️" : "🔒"}</span>
                <span>Todas las Cajas</span>
              </button>
              <span className="px-1.5 text-[10px] font-mono text-slate-400 dark:text-slate-500">F2</span>
            </div>

            <button
              type="button"
              onClick={onClose}
              className="w-8 h-8 rounded-lg flex items-center justify-center text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-slate-200/80 dark:hover:bg-slate-800 transition-colors cursor-pointer font-bold"
              title="Cerrar (Esc)"
            >
              ✕
            </button>
          </div>
        </div>

        {/* Barra de Búsqueda y Filtros */}
        <div className="shrink-0 px-5 py-3 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center gap-3 bg-white dark:bg-slate-900">
          <div className="relative flex-1 min-w-[240px]">
            <span className="absolute left-3.5 top-1/2 -translate-y-1/2 text-slate-400 text-sm">🔍</span>
            <input
              ref={searchInputRef}
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Buscar por folio, cliente, documento o producto..."
              className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-700 rounded-xl pl-10 pr-14 py-2 text-xs text-slate-900 dark:text-white placeholder:text-slate-400 outline-none focus:border-emerald-500 focus:ring-2 focus:ring-emerald-500/20 transition-all"
            />
            {searchQuery ? (
              <button
                type="button"
                onClick={() => {
                  setSearchQuery("");
                  searchInputRef.current?.focus();
                }}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 px-1.5 py-0.5 rounded-md text-[11px] font-bold text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-800 cursor-pointer"
                title="Limpiar búsqueda"
              >
                ✕
              </button>
            ) : (
              <kbd className="absolute right-2.5 top-1/2 -translate-y-1/2 px-1.5 py-0.5 rounded bg-slate-200/70 dark:bg-slate-800 text-[10px] font-mono text-slate-500 dark:text-slate-400">
                /
              </kbd>
            )}
          </div>

          {scope === "local" && (
            <div className="flex items-center gap-1.5 text-xs">
              {STATUS_FILTERS.map((f) => {
                const active = statusFilter === f.id;
                const activeStyles: Record<StatusFilter, string> = {
                  all: "bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900 shadow-xs",
                  none: "bg-emerald-600 text-white shadow-xs",
                  partial: "bg-amber-500 text-white shadow-xs",
                  full: "bg-rose-600 text-white shadow-xs",
                };
                return (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => setStatusFilter(f.id)}
                    className={`px-3 py-1.5 rounded-lg font-semibold transition-all cursor-pointer ${
                      active
                        ? activeStyles[f.id]
                        : "bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                    }`}
                  >
                    {f.label}
                  </button>
                );
              })}
              <span className="text-[10px] font-mono text-slate-400 dark:text-slate-500 ml-0.5">F3</span>
            </div>
          )}
        </div>

        {/* Cuerpo Maestro-Detalle */}
        <div className="flex-1 min-h-0 flex flex-col md:flex-row overflow-hidden">
          {/* PANEL IZQUIERDO: Lista limpia de ventas */}
          <div className="w-full md:w-[56%] lg:w-[58%] border-b md:border-b-0 md:border-r border-slate-200 dark:border-slate-800 overflow-y-auto bg-white dark:bg-slate-900">
            {loading ? (
              <div className="p-10 text-center text-xs text-slate-400 flex flex-col items-center gap-2">
                <span className="text-2xl animate-pulse">{scope === "remote" ? "☁️" : "🧾"}</span>
                <span>
                  {scope === "remote"
                    ? "Consultando ventas en la nube..."
                    : "Cargando historial de ventas..."}
                </span>
              </div>
            ) : scope === "remote" && remoteError ? (
              <div className="p-10 text-center text-slate-500 flex flex-col items-center">
                <div className="w-14 h-14 rounded-2xl bg-amber-100/80 dark:bg-amber-950/60 border border-amber-200 dark:border-amber-800/60 flex items-center justify-center text-2xl mb-3">
                  {remoteError.kind === "offline"
                    ? "📡"
                    : remoteError.kind === "cloud_required" || remoteError.kind === "unpaired"
                      ? "🔒"
                      : "⚠️"}
                </div>
                <div className="text-sm font-bold text-slate-800 dark:text-slate-100">
                  {remoteError.kind === "offline"
                    ? "Sin conexión a la nube"
                    : remoteError.kind === "unpaired"
                      ? "Terminal sin vincular a Cloud"
                      : remoteError.kind === "cloud_required"
                        ? "Función exclusiva con acceso Cloud"
                        : "Error al consultar la nube"}
                </div>
                <div className="text-xs text-slate-500 dark:text-slate-400 mt-1.5 max-w-sm leading-relaxed">
                  {remoteError.message}
                </div>
                <div className="mt-4 flex items-center gap-2">
                  {(remoteError.kind === "offline" || remoteError.kind === "error") && (
                    <button
                      type="button"
                      onClick={() => fetchSales()}
                      className="px-3.5 py-1.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold transition-colors cursor-pointer"
                    >
                      Reintentar
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setScope("local")}
                    className="px-3.5 py-1.5 rounded-xl bg-slate-200 hover:bg-slate-300 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 text-xs font-semibold transition-colors cursor-pointer"
                  >
                    Ver Esta Caja (F2)
                  </button>
                </div>
              </div>
            ) : sales.length === 0 ? (
              <div className="p-12 text-center text-slate-500 flex flex-col items-center">
                <div className="w-14 h-14 rounded-2xl bg-slate-100 dark:bg-slate-800 flex items-center justify-center text-2xl mb-3">
                  🧾
                </div>
                <div className="text-sm font-bold text-slate-700 dark:text-slate-200">
                  No se encontraron ventas
                </div>
                <div className="text-xs text-slate-400 mt-1 max-w-xs">
                  Prueba con otro folio, cliente o cambia el filtro de estado con F3.
                </div>
              </div>
            ) : (
              <div className="divide-y divide-slate-100 dark:divide-slate-800/70">
                {sales.map((s) => {
                  const isSelected = selectedSaleId === s.id;
                  return (
                    <button
                      key={s.id}
                      type="button"
                      ref={(el) => {
                        if (el) rowRefs.current.set(s.id, el);
                        else rowRefs.current.delete(s.id);
                      }}
                      onClick={() => setSelectedSaleId(s.id)}
                      onDoubleClick={() => handleOpenReceipt(s.id)}
                      className={`w-full text-left px-4 py-3 transition-all cursor-pointer flex items-center justify-between gap-3 border-l-4 ${
                        isSelected
                          ? "border-l-emerald-500 bg-emerald-50/80 dark:bg-emerald-950/35"
                          : "border-l-transparent hover:bg-slate-50 dark:hover:bg-slate-800/40"
                      }`}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="font-mono font-bold text-xs text-slate-900 dark:text-white">
                            {s.folio}
                          </span>
                          <StatusBadge status={s.returnStatus} />
                          {s.reprintCount > 0 && (
                            <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-slate-100 dark:bg-slate-800 text-slate-500 dark:text-slate-400">
                              Copia ×{s.reprintCount}
                            </span>
                          )}
                        </div>
                        <div className="mt-1 flex items-center gap-2 text-[11px] text-slate-500 dark:text-slate-400 truncate">
                          <span className="font-medium text-slate-700 dark:text-slate-300 truncate max-w-[170px]">
                            {s.customerName || "Consumidor Final"}
                          </span>
                          <span>·</span>
                          <span className="shrink-0">{formatSaleDate(s.createdAt)}</span>
                          <span>·</span>
                          <span className="truncate">{s.paymentSummary}</span>
                        </div>
                      </div>

                      <div className="flex items-center gap-2.5 shrink-0">
                        <div className="text-right">
                          <div className="font-mono font-black text-sm text-slate-900 dark:text-white">
                            {formatCents(s.totalCents)}
                          </div>
                          {s.returnedCents > 0 ? (
                            <div className="font-mono text-[10px] font-bold text-rose-600 dark:text-rose-400">
                              -{formatCents(s.returnedCents)} dev.
                            </div>
                          ) : (
                            <div className="text-[10px] text-slate-400">
                              {s.itemsCount} {s.itemsCount === 1 ? "ítem" : "ítems"}
                            </div>
                          )}
                        </div>
                        <span
                          className={`text-sm font-bold transition-transform ${
                            isSelected
                              ? "text-emerald-600 dark:text-emerald-400 translate-x-0.5"
                              : "text-slate-300 dark:text-slate-700"
                          }`}
                        >
                          ›
                        </span>
                      </div>
                    </button>
                  );
                })}

                {scope === "remote" && hasMoreRemote && (
                  <div className="p-3 flex justify-center bg-slate-50/70 dark:bg-slate-950/30">
                    <button
                      type="button"
                      disabled={loadingMore}
                      onClick={handleLoadMoreRemote}
                      className="px-4 py-2 rounded-xl bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-xs font-semibold text-slate-700 dark:text-slate-200 transition-colors cursor-pointer disabled:opacity-50"
                    >
                      {loadingMore ? "Cargando más..." : "Cargar más ventas de la nube"}
                    </button>
                  </div>
                )}
              </div>
            )}
          </div>

          {/* PANEL DERECHO: Vista previa instantánea y acciones claras */}
          <div className="w-full md:w-[44%] lg:w-[42%] flex flex-col bg-slate-50/70 dark:bg-slate-950/40 overflow-hidden">
            {!selectedSale ? (
              <div className="flex-1 flex flex-col items-center justify-center p-8 text-center text-slate-400">
                <span className="text-3xl mb-2 opacity-60">👈</span>
                <p className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                  Selecciona una venta para ver su detalle
                </p>
              </div>
            ) : (
              <>
                {/* Cabecera del Resumen */}
                <div className="shrink-0 px-5 py-4 border-b border-slate-200/80 dark:border-slate-800 bg-white/80 dark:bg-slate-900/60">
                  <div className="flex items-start justify-between gap-2">
                    <div>
                      <div className="flex items-center gap-2">
                        <span className="font-mono text-sm font-black text-slate-900 dark:text-white">
                          {selectedSale.folio}
                        </span>
                        <StatusBadge status={selectedSale.returnStatus} />
                      </div>
                      <div className="text-[11px] text-slate-500 dark:text-slate-400 mt-1">
                        {formatSaleDate(selectedSale.createdAt)} · Cajero:{" "}
                        <span className="font-semibold text-slate-700 dark:text-slate-300">
                          {selectedSale.cashierName || "—"}
                        </span>
                      </div>
                    </div>
                    <div className="text-right">
                      <div className="text-[10px] uppercase tracking-wider font-bold text-slate-400">
                        Total
                      </div>
                      <div className="font-mono text-lg font-black text-emerald-700 dark:text-emerald-400 leading-tight">
                        {formatCents(selectedSale.totalCents)}
                      </div>
                    </div>
                  </div>

                  {/* Tarjeta de Cliente */}
                  <div className="mt-3 px-3 py-2 rounded-xl bg-slate-100/80 dark:bg-slate-800/60 flex items-center justify-between gap-2 text-xs">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="text-slate-400">👤</span>
                      <span className="font-semibold text-slate-800 dark:text-slate-200 truncate">
                        {selectedSale.customerName || "Consumidor Final"}
                      </span>
                    </div>
                    {selectedSale.customerTaxId && (
                      <span className="font-mono text-[11px] text-slate-500 dark:text-slate-400 shrink-0">
                        {selectedSale.customerTaxId}
                      </span>
                    )}
                  </div>
                </div>

                {/* Productos de la Venta */}
                <div className="flex-1 overflow-y-auto px-5 py-3 space-y-3">
                  <div>
                    <div className="text-[10px] font-bold uppercase tracking-wider text-slate-400 mb-2 flex items-center justify-between">
                      <span>Productos Vendidos</span>
                      <span>
                        {previewDetail?.items.length ?? selectedSale.itemsCount}{" "}
                        {(previewDetail?.items.length ?? selectedSale.itemsCount) === 1
                          ? "artículo"
                          : "artículos"}
                      </span>
                    </div>

                    {loadingPreview ? (
                      <div className="py-6 text-center text-xs text-slate-400 animate-pulse">
                        {isRemoteSelected
                          ? "Consultando productos en la nube..."
                          : "Cargando productos..."}
                      </div>
                    ) : previewDetail && previewDetail.items.length > 0 ? (
                      <div className="bg-white dark:bg-slate-900 border border-slate-200/80 dark:border-slate-800 rounded-xl divide-y divide-slate-100 dark:divide-slate-800/70">
                        {previewDetail.items.map((item) => (
                          <div
                            key={item.id}
                            className="px-3 py-2 flex items-center justify-between gap-2 text-xs"
                          >
                            <div className="min-w-0 flex-1">
                              <div className="font-semibold text-slate-800 dark:text-slate-200 truncate">
                                <span className="font-mono text-emerald-700 dark:text-emerald-400 mr-1.5">
                                  {item.quantity}×
                                </span>
                                {item.description}
                              </div>
                              <div className="text-[10px] text-slate-400 font-mono mt-0.5">
                                {formatCents(item.unitPriceCents)} c/u
                                {item.returnedQuantity > 0 && (
                                  <span className="ml-2 text-rose-500 font-bold">
                                    ({item.returnedQuantity} devuelto)
                                  </span>
                                )}
                              </div>
                            </div>
                            <div className="font-mono font-bold text-slate-800 dark:text-slate-200 shrink-0">
                              {formatCents(item.totalCents)}
                            </div>
                          </div>
                        ))}
                      </div>
                    ) : previewError ? (
                      <div className="p-3.5 rounded-xl bg-amber-50/70 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800/60 text-xs text-amber-800 dark:text-amber-300">
                        {previewError}
                      </div>
                    ) : (
                      <div className="py-4 text-center text-xs text-slate-400">
                        Sin detalle de ítems disponible.
                      </div>
                    )}
                  </div>

                  {/* Resumen de Pagos y Totales */}
                  <div className="bg-white dark:bg-slate-900 border border-slate-200/80 dark:border-slate-800 rounded-xl p-3 space-y-1.5 text-xs">
                    <div className="flex justify-between text-slate-500 dark:text-slate-400">
                      <span>Subtotal</span>
                      <span className="font-mono">{formatCents(selectedSale.subtotalCents)}</span>
                    </div>
                    {selectedSale.discountCents > 0 && (
                      <div className="flex justify-between text-emerald-600 dark:text-emerald-400">
                        <span>Descuento</span>
                        <span className="font-mono">-{formatCents(selectedSale.discountCents)}</span>
                      </div>
                    )}
                    {selectedSale.taxCents > 0 && (
                      <div className="flex justify-between text-slate-500 dark:text-slate-400">
                        <span>Impuestos</span>
                        <span className="font-mono">{formatCents(selectedSale.taxCents)}</span>
                      </div>
                    )}
                    <div className="pt-1.5 border-t border-slate-100 dark:border-slate-800 flex justify-between font-bold text-slate-900 dark:text-white">
                      <span>Pago ({selectedSale.paymentSummary})</span>
                      <span className="font-mono">{formatCents(selectedSale.paidCents)}</span>
                    </div>
                    {selectedSale.changeCents > 0 && (
                      <div className="flex justify-between text-slate-500 dark:text-slate-400">
                        <span>Cambio entregado</span>
                        <span className="font-mono">{formatCents(selectedSale.changeCents)}</span>
                      </div>
                    )}
                    {selectedSale.returnedCents > 0 && (
                      <div className="pt-1.5 border-t border-rose-100 dark:border-rose-900/40 flex justify-between font-bold text-rose-600 dark:text-rose-400">
                        <span>Total devuelto</span>
                        <span className="font-mono">-{formatCents(selectedSale.returnedCents)}</span>
                      </div>
                    )}
                  </div>
                </div>

                {/* Botones de Acción Principales (Navegables con ← → y Enter) */}
                <div className="shrink-0 p-4 border-t border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 space-y-2">
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                    <button
                      type="button"
                      onClick={() => {
                        setSelectedAction("view");
                        handleOpenReceipt(selectedSale.id);
                      }}
                      className={`w-full py-2.5 px-3.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold flex items-center justify-center gap-2 transition-all cursor-pointer shadow-xs ${
                        selectedAction === "view"
                          ? "ring-2 ring-emerald-400 ring-offset-2 dark:ring-offset-slate-900"
                          : "opacity-85 hover:opacity-100"
                      } ${!canReturnSelected ? "sm:col-span-2" : ""}`}
                    >
                      <span>🖨️</span>
                      <span>Ver / Reimprimir</span>
                      {selectedAction === "view" && (
                        <kbd className="px-1.5 py-0.5 rounded bg-emerald-700/80 text-[10px] font-mono">
                          Enter
                        </kbd>
                      )}
                    </button>

                    {canReturnSelected && (
                      <button
                        type="button"
                        onClick={() => {
                          setSelectedAction("return");
                          handleOpenReturn(selectedSale.id);
                        }}
                        className={`w-full py-2.5 px-3.5 rounded-xl bg-amber-100 hover:bg-amber-200 dark:bg-amber-950/70 dark:hover:bg-amber-900/80 text-amber-900 dark:text-amber-200 border border-amber-300 dark:border-amber-700/70 text-xs font-bold flex items-center justify-center gap-2 transition-all cursor-pointer shadow-xs ${
                          selectedAction === "return"
                            ? "ring-2 ring-amber-500 ring-offset-2 dark:ring-offset-slate-900"
                            : "opacity-85 hover:opacity-100"
                        }`}
                      >
                        <span>↩️</span>
                        <span>Devolución</span>
                        <kbd className="px-1.5 py-0.5 rounded bg-amber-200/80 dark:bg-amber-900 text-[10px] font-mono">
                          {selectedAction === "return" ? "Enter" : "F4"}
                        </kbd>
                      </button>
                    )}
                  </div>
                </div>
              </>
            )}
          </div>
        </div>

        {/* Footer con Guía Visual de Teclado */}
        <div className="shrink-0 px-5 py-2.5 border-t border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-2 text-xs bg-slate-50 dark:bg-slate-950/60">
          <div className="flex flex-wrap items-center gap-3 text-slate-500 dark:text-slate-400">
            <span className="font-medium">
              {sales.length > 0 && selectedIndex >= 0 ? (
                <>
                  Venta <span className="font-bold text-slate-800 dark:text-slate-200">{selectedIndex + 1}</span> de{" "}
                  <span className="font-bold text-slate-800 dark:text-slate-200">{sales.length}</span>
                </>
              ) : (
                <>
                  <span className="font-bold text-slate-800 dark:text-slate-200">{sales.length}</span> ventas
                </>
              )}
            </span>

            <div className="hidden lg:flex items-center gap-2 text-[11px] text-slate-400 dark:text-slate-500">
              <span className="inline-flex items-center gap-1">
                <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">↑↓</kbd>
                Elegir
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">←→</kbd>
                Acción
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">Enter</kbd>
                Abrir
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">F2</kbd>
                Caja/Nube
              </span>
              <span className="inline-flex items-center gap-1">
                <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">F3</kbd>
                Filtro
              </span>
              {canProcessReturns && (
                <span className="inline-flex items-center gap-1">
                  <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">F4</kbd>
                  Devolver
                </span>
              )}
              <span className="inline-flex items-center gap-1">
                <kbd className="px-1.5 py-0.5 rounded bg-slate-200/80 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-mono text-[10px]">/</kbd>
                Buscar
              </span>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="px-3.5 py-1.5 rounded-xl bg-slate-200 hover:bg-slate-300 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 font-semibold transition-colors cursor-pointer"
          >
            Cerrar (Esc)
          </button>
        </div>
      </div>

      {/* Visor de Ticket Térmico / Reimpresión */}
      <ReceiptModal
        receipt={viewingReceipt}
        isOpen={viewingReceipt !== null}
        onClose={() => setViewingReceipt(null)}
        onRequestReturn={canProcessReturns ? (r) => handleOpenReturn(r.id) : undefined}
        businessName={businessName}
        businessNit={businessNit}
        businessAddress={businessAddress}
        businessPhone={businessPhone}
        businessCity={businessCity}
        businessRegimen={businessRegimen}
        businessLogo={businessLogo}
        terminalCode={terminalCode}
      />

      {/* Asistente de Devolución */}
      <SaleReturnModal
        sale={returningSale}
        isOpen={returningSale !== null}
        currentUserId={currentUserId}
        onClose={() => setReturningSale(null)}
        onSuccess={handleReturnSuccess}
      />
    </div>
  );
}
