import { useState, useEffect, useMemo, useRef, useCallback } from "react";
import { api } from "../services/api";
import { formatCents, toCents } from "../lib/money";
import { useModals } from "../contexts/ModalContext";
import { ModalRoot, ModalHeader, ModalBody, ModalFooter } from "../components/ui/modal";
import { ProductProjectionDetailModal } from "../components/orders/ProductProjectionDetailModal";
import { ReceivePurchaseOrderModal } from "../components/orders/ReceivePurchaseOrderModal";
import type {
  CashierUser,
  Supplier,
  Warehouse,
  ProjectionItem,
  PurchaseOrder,
  PurchaseOrderItemInput,
} from "../types";

interface OrdersPageProps {
  cashier: CashierUser;
  onBackToSales?: () => void;
}

interface OrderCartEntry {
  item: ProjectionItem;
  orderedUnits: number;
}

const PERIOD_OPTIONS = [
  { days: 7, label: "1 sem (7d)" },
  { days: 14, label: "2 sem (14d)" },
  { days: 21, label: "3 sem (21d)" },
  { days: 30, label: "1 mes (30d)" },
];

const AUTO_HISTORY_DAYS = 60;
const AUTO_BUFFER_PCT = 10;

function getLocalYmd(offsetDays = 0): string {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() + offsetDays);
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd}`;
}

function getScheduleUrgency(ymd: string | null): {
  label: string;
  tone: "overdue" | "today" | "soon" | "future";
  diffDays: number;
} | null {
  if (!ymd) return null;
  const parts = ymd.split("-").map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return null;
  const target = new Date(parts[0], parts[1] - 1, parts[2]);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const diffDays = Math.round((target.getTime() - today.getTime()) / 86_400_000);

  if (diffDays < 0) {
    return {
      label: `Vencido (${Math.abs(diffDays)}d)`,
      tone: "overdue",
      diffDays,
    };
  }
  if (diffDays === 0) {
    return { label: "Hoy", tone: "today", diffDays };
  }
  if (diffDays === 1) {
    return { label: "Mañana", tone: "soon", diffDays };
  }
  if (diffDays <= 3) {
    return { label: `En ${diffDays} días`, tone: "soon", diffDays };
  }
  return { label: `En ${diffDays} días`, tone: "future", diffDays };
}

function formatYmdFriendly(ymd: string | null): string {
  if (!ymd) return "—";
  const parts = ymd.split("-");
  if (parts.length !== 3) return ymd;
  const months = ["Ene", "Feb", "Mar", "Abr", "May", "Jun", "Jul", "Ago", "Sep", "Oct", "Nov", "Dic"];
  const m = parseInt(parts[1], 10) - 1;
  return `${parts[2]} ${months[m] || parts[1]} ${parts[0]}`;
}

export function OrdersPage({ onBackToSales }: OrdersPageProps) {
  const { alert, confirm } = useModals();

  const [subTab, setSubTab] = useState<"projection" | "saved" | "waiting" | "history">("projection");
  const [waitingFilter, setWaitingFilter] = useState<"all" | "scheduled" | "in_transit">("all");
  const [realizeTarget, setRealizeTarget] = useState<
    | { kind: "draft"; order: PurchaseOrder }
    | { kind: "cart"; supplier: Supplier | null }
    | null
  >(null);
  const [receivingOrder, setReceivingOrder] = useState<PurchaseOrder | null>(null);
  const [scheduleDateInput, setScheduleDateInput] = useState<string>("");
  const [schedulingOrder, setSchedulingOrder] = useState<boolean>(false);
  const [commonModalOpen, setCommonModalOpen] = useState<boolean>(false);
  const [commonName, setCommonName] = useState<string>("");
  const [commonQty, setCommonQty] = useState<string>("1");
  const [commonCost, setCommonCost] = useState<string>("");
  const [suppliers, setSuppliers] = useState<Supplier[]>([]);
  const [warehouses, setWarehouses] = useState<Warehouse[]>([]);
  const [orders, setOrders] = useState<PurchaseOrder[]>([]);

  const [selectedSupplierId, setSelectedSupplierId] = useState<string>("");
  const [selectedWarehouseId, setSelectedWarehouseId] = useState<string>("all");
  const [coverageDays, setCoverageDays] = useState<number>(14);
  const [detailItem, setDetailItem] = useState<ProjectionItem | null>(null);

  const [items, setItems] = useState<ProjectionItem[]>([]);
  const [loadingProjection, setLoadingProjection] = useState<boolean>(false);
  const [savingOrder, setSavingOrder] = useState<boolean>(false);

  const [search, setSearch] = useState<string>("");
  const [filterMode, setFilterMode] = useState<"suggested" | "critical" | "all">("suggested");
  const [visibleCount, setVisibleCount] = useState<number>(80);
  const [onlySelectedSupplier, setOnlySelectedSupplier] = useState<boolean>(false);
  const [linkingProductId, setLinkingProductId] = useState<string | null>(null);
  const [selectedRowKey, setSelectedRowKey] = useState<string | null>(null);
  const [cart, setCart] = useState<Record<string, OrderCartEntry>>({});
  const [notes, setNotes] = useState<string>("");
  const [editingDraftId, setEditingDraftId] = useState<number | null>(null);
  const [editingDraftFolio, setEditingDraftFolio] = useState<string | null>(null);
  const [supplierPickerTarget, setSupplierPickerTarget] = useState<"BORRADOR" | "ENVIADO" | null>(null);
  const [modalSupplierId, setModalSupplierId] = useState<string>("");
  const [toastMsg, setToastMsg] = useState<string | null>(null);

  const rowRefs = useRef<Record<string, HTMLTableRowElement | null>>({});
  const searchInputRef = useRef<HTMLInputElement>(null);

  const showToast = useCallback((msg: string) => {
    setToastMsg(msg);
    window.setTimeout(() => {
      setToastMsg((prev) => (prev === msg ? null : prev));
    }, 3500);
  }, []);

  const loadMasterData = useCallback(async () => {
    try {
      // 1. Cargar de inmediato desde SQLite local (<5ms) sin bloquear por red
      const [supsLocal, whsLocal, ordsLocal] = await Promise.all([
        api.orders.listSuppliers().catch(() => []),
        api.products.listWarehouses().catch(() => []),
        api.orders.list().catch(() => []),
      ]);
      setSuppliers(supsLocal);
      setWarehouses(whsLocal);
      setOrders(ordsLocal);

      // 2. Sincronizar en paralelo en segundo plano y refrescar si hubo cambios
      await Promise.allSettled([
        api.orders.syncSuppliers(),
        api.sync.syncWarehouses(),
      ]);
      const [supsFresh, whsFresh] = await Promise.all([
        api.orders.listSuppliers().catch(() => supsLocal),
        api.products.listWarehouses().catch(() => whsLocal),
      ]);
      setSuppliers(supsFresh);
      setWarehouses(whsFresh);
    } catch (err) {
      console.error("Error cargando proveedores/bodegas:", err);
    }
  }, []);

  const loadProjection = useCallback(async () => {
    setLoadingProjection(true);
    try {
      const res = await api.orders.getProjection({
        warehouseId: selectedWarehouseId,
        historyDays: AUTO_HISTORY_DAYS,
        coverageDays,
        bufferPct: AUTO_BUFFER_PCT,
      });
      setItems(res.items || []);
    } catch (err) {
      console.error("Error calculando proyección de compras:", err);
      showToast("Error al calcular proyección de compras");
    } finally {
      setLoadingProjection(false);
    }
  }, [selectedWarehouseId, coverageDays, showToast]);

  useEffect(() => {
    loadMasterData();
  }, [loadMasterData]);

  useEffect(() => {
    loadProjection();
  }, [loadProjection]);

  const kpis = useMemo(() => {
    let critical = 0;
    let soon = 0;
    let totalSuggested = 0;
    for (const it of items) {
      if (it.daysOfStock <= 2) critical++;
      else if (it.daysOfStock <= 5) soon++;
      totalSuggested += it.suggestedUnits;
    }
    return { critical, soon, totalSuggested };
  }, [items]);

  const linkedCountForSupplier = useMemo(() => {
    if (!selectedSupplierId) return 0;
    return items.filter((it) => it.supplierIds?.includes(selectedSupplierId)).length;
  }, [items, selectedSupplierId]);

  useEffect(() => {
    if (!selectedSupplierId) {
      setOnlySelectedSupplier(false);
      return;
    }
    setOnlySelectedSupplier(linkedCountForSupplier > 0);
  }, [selectedSupplierId, linkedCountForSupplier > 0]);

  const handleToggleLinkSupplier = async (it: ProjectionItem) => {
    if (!selectedSupplierId || !it.erpProductId) return;
    const current = it.supplierIds ?? [];
    const isLinked = current.includes(selectedSupplierId);
    const nextIds = isLinked
      ? current.filter((id) => id !== selectedSupplierId)
      : [...current, selectedSupplierId];
    setLinkingProductId(it.erpProductId);
    try {
      const saved = await api.orders.setProductSuppliers({
        productErpId: it.erpProductId,
        supplierErpIds: nextIds,
      });
      setItems((prev) =>
        prev.map((row) =>
          row.erpProductId === it.erpProductId ? { ...row, supplierIds: saved } : row
        )
      );
      showToast(
        isLinked
          ? `Se desvinculó "${it.name}" de este proveedor.`
          : `✓ "${it.name}" vinculado a este proveedor.`
      );
    } catch (err) {
      await alert({
        title: "No se pudo actualizar proveedor",
        message: String(err),
        variant: "error",
      });
    } finally {
      setLinkingProductId(null);
    }
  };

  const normalizeSearch = (str: string) =>
    str
      .toLowerCase()
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "");

  const indexedItems = useMemo(
    () =>
      items.map((it) => ({
        item: it,
        searchBlob: normalizeSearch(`${it.name} ${it.sku} ${it.barcode ?? ""}`),
      })),
    [items]
  );

  const filteredItems = useMemo(() => {
    const q = normalizeSearch(search.trim());
    const result: ProjectionItem[] = [];
    for (const { item: it, searchBlob } of indexedItems) {
      if (onlySelectedSupplier && selectedSupplierId) {
        if (!it.supplierIds?.includes(selectedSupplierId)) continue;
      }
      if (q) {
        if (searchBlob.includes(q)) {
          result.push(it);
        }
        continue;
      }
      if (filterMode === "suggested" && it.suggestedUnits <= 0) continue;
      if (filterMode === "critical" && it.daysOfStock > 2) continue;
      result.push(it);
    }
    return result;
  }, [indexedItems, search, filterMode, onlySelectedSupplier, selectedSupplierId]);

  useEffect(() => {
    setVisibleCount(80);
  }, [search, filterMode, onlySelectedSupplier, selectedSupplierId, items]);

  const visibleItems = useMemo(
    () => filteredItems.slice(0, visibleCount),
    [filteredItems, visibleCount]
  );

  useEffect(() => {
    if (selectedRowKey) {
      rowRefs.current[selectedRowKey]?.scrollIntoView({ block: "nearest", behavior: "auto" });
    }
  }, [selectedRowKey]);

  const suppliersById = useMemo(() => {
    const map = new Map<string, Supplier>();
    for (const s of suppliers) {
      map.set(s.id, s);
    }
    return map;
  }, [suppliers]);

  const handleSelectOrderSupplier = useCallback(
    (nextSupplierId: string, itemToAdd?: ProjectionItem) => {
      if (!nextSupplierId) {
        setSelectedSupplierId("");
        return;
      }

      const currentEntries = Object.values(cart);
      if (selectedSupplierId && selectedSupplierId !== nextSupplierId && currentEntries.length > 0) {
        // Solo permitir cambiar el proveedor si TODOS los ítems actuales del carrito pertenecen también al nuevo proveedor (o no tienen proveedor asignado)
        const incompatible = currentEntries.find(
          (e) => e.item.supplierIds?.length > 0 && !e.item.supplierIds.includes(nextSupplierId)
        );
        if (incompatible) {
          const currentName = suppliersById.get(selectedSupplierId)?.name || "el proveedor actual";
          showToast(
            `No puedes seleccionar más de un proveedor en el mismo pedido (actual: ${currentName}). Guarda o vacía el pedido para cambiar.`
          );
          return;
        }
      }

      setSelectedSupplierId(nextSupplierId);
      if (itemToAdd) {
        setCart((prev) => {
          if (prev[itemToAdd.sku]) return prev;
          return {
            ...prev,
            [itemToAdd.sku]: {
              item: itemToAdd,
              orderedUnits: Math.max(1, itemToAdd.suggestedUnits || 1),
            },
          };
        });
      }
    },
    [cart, selectedSupplierId, suppliersById, showToast]
  );

  const addOrUpdateCart = useCallback(
    (it: ProjectionItem, qty?: number) => {
      if (
        selectedSupplierId &&
        it.supplierIds &&
        it.supplierIds.length > 0 &&
        !it.supplierIds.includes(selectedSupplierId)
      ) {
        const currentName = suppliersById.get(selectedSupplierId)?.name || "el proveedor seleccionado";
        showToast(
          `Este pedido es para ${currentName}. No puedes mezclar productos de otro proveedor en el mismo pedido.`
        );
        return;
      }

      const units = qty !== undefined ? qty : Math.max(1, it.suggestedUnits || 1);
      setCart((prev) => ({
        ...prev,
        [it.sku]: {
          item: it,
          orderedUnits: units,
        },
      }));

      // Si no había proveedor seleccionado y el producto tiene exactamente 1 proveedor, asignarlo como único proveedor del pedido
      if (!selectedSupplierId && it.supplierIds?.length === 1 && suppliersById.has(it.supplierIds[0])) {
        setSelectedSupplierId(it.supplierIds[0]);
      }
    },
    [selectedSupplierId, suppliersById, showToast]
  );

  const updateCartQty = (sku: string, rawVal: string) => {
    const n = parseFloat(rawVal);
    if (!Number.isFinite(n) || n <= 0) {
      setCart((prev) => {
        const next = { ...prev };
        delete next[sku];
        return next;
      });
      return;
    }
    setCart((prev) => {
      const existing = prev[sku];
      if (!existing) return prev;
      return {
        ...prev,
        [sku]: { ...existing, orderedUnits: Math.ceil(n) },
      };
    });
  };

  const handleLoadAllSuggested = () => {
    const next: Record<string, OrderCartEntry> = { ...cart };
    let added = 0;
    let skippedBySupplier = 0;
    for (const it of filteredItems) {
      if (it.suggestedUnits > 0) {
        if (
          selectedSupplierId &&
          it.supplierIds &&
          it.supplierIds.length > 0 &&
          !it.supplierIds.includes(selectedSupplierId)
        ) {
          skippedBySupplier++;
          continue;
        }
        next[it.sku] = { item: it, orderedUnits: it.suggestedUnits };
        added++;
      }
    }
    setCart(next);
    showToast(
      skippedBySupplier > 0
        ? `Se cargaron ${added} producto(s) sugeridos (${skippedBySupplier} omitidos por pertenecer a otro proveedor).`
        : `Se cargaron ${added} producto(s) sugeridos al pedido.`
    );
  };

  // Navegación por teclado (Esc, ↑/↓, Enter, Delete)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (supplierPickerTarget) {
          setSupplierPickerTarget(null);
          return;
        }
        if (search.length > 0) {
          setSearch("");
          return;
        }
        onBackToSales?.();
        return;
      }

      if (subTab !== "projection") return;

      if (e.key === "Delete" && search.length > 0 && document.activeElement === searchInputRef.current) {
        e.preventDefault();
        setSearch("");
        return;
      }

      if ((e.key === "ArrowDown" || e.key === "ArrowUp") && filteredItems.length > 0) {
        if (document.activeElement?.tagName === "INPUT" && (document.activeElement as HTMLInputElement).type === "number") {
          return;
        }
        e.preventDefault();
        const delta = e.key === "ArrowDown" ? 1 : -1;
        const idx = filteredItems.findIndex((x) => x.sku === selectedRowKey);
        const nextIdx =
          idx === -1
            ? delta > 0
              ? 0
              : filteredItems.length - 1
            : Math.max(0, Math.min(filteredItems.length - 1, idx + delta));
        setSelectedRowKey(filteredItems[nextIdx].sku);
      } else if (e.key === "Enter" && selectedRowKey && document.activeElement?.tagName !== "INPUT") {
        const found = filteredItems.find((x) => x.sku === selectedRowKey);
        if (found) {
          e.preventDefault();
          addOrUpdateCart(found);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [subTab, filteredItems, selectedRowKey, search, supplierPickerTarget, onBackToSales, addOrUpdateCart]);

  const savedOrders = useMemo(
    () => orders.filter((o) => o.status === "BORRADOR"),
    [orders]
  );

  const scheduledOrders = useMemo(
    () =>
      orders
        .filter((o) => o.status === "PROGRAMADO")
        .sort((a, b) => (a.scheduledOrderDate || "9999-99-99").localeCompare(b.scheduledOrderDate || "9999-99-99")),
    [orders]
  );

  const inTransitOrders = useMemo(
    () => orders.filter((o) => o.status === "ENVIADO" || o.status === "PARCIAL"),
    [orders]
  );

  const waitingOrders = useMemo(() => {
    if (waitingFilter === "scheduled") return scheduledOrders;
    if (waitingFilter === "in_transit") return inTransitOrders;
    return [...scheduledOrders, ...inTransitOrders];
  }, [waitingFilter, scheduledOrders, inTransitOrders]);

  const totalWaitingCount = scheduledOrders.length + inTransitOrders.length;

  const dueScheduledCount = useMemo(() => {
    const today = getLocalYmd(0);
    return scheduledOrders.filter((o) => Boolean(o.scheduledOrderDate && o.scheduledOrderDate <= today)).length;
  }, [scheduledOrders]);

  const historyOrders = useMemo(
    () => orders.filter((o) => o.status === "RECIBIDO" || o.status === "CANCELADO"),
    [orders]
  );

  const cartEntries = useMemo(() => Object.values(cart), [cart]);
  const cartSummary = useMemo(() => {
    let totalUnits = 0;
    let totalCostCents = 0;
    for (const entry of cartEntries) {
      totalUnits += entry.orderedUnits;
      totalCostCents += Math.round(entry.orderedUnits * entry.item.costCents);
    }
    return { count: cartEntries.length, totalUnits, totalCostCents };
  }, [cartEntries]);

  const cartCandidateSuppliers = useMemo(() => {
    const ids = new Set<string>();
    for (const entry of cartEntries) {
      for (const sid of entry.item.supplierIds ?? []) {
        if (suppliersById.has(sid)) {
          ids.add(sid);
        }
      }
    }
    return Array.from(ids)
      .map((id) => suppliersById.get(id)!)
      .sort((a, b) => a.name.localeCompare(b.name));
  }, [cartEntries, suppliersById]);

  const selectedSupplier = suppliers.find((s) => s.id === selectedSupplierId) || null;
  const selectedWarehouse =
    selectedWarehouseId === "all"
      ? null
      : warehouses.find((w) => w.id === selectedWarehouseId) || null;

  const persistOrderWithSupplier = async (
    targetStatus: "BORRADOR" | "ENVIADO",
    resolvedSupplier: Supplier | null,
    scheduleFutureDate?: string | null
  ) => {
    setSavingOrder(true);
    try {
      const orderItems: PurchaseOrderItemInput[] = cartEntries.map((e) => ({
        productId: e.item.localProductId,
        erpProductId: e.item.erpProductId,
        sku: e.item.sku,
        name: e.item.name,
        stockAtOrder: e.item.currentStock,
        dailySales: e.item.dailySales,
        suggestedUnits: e.item.suggestedUnits,
        orderedUnits: e.orderedUnits,
        unitCostCents: e.item.costCents,
      }));

      const payload = {
        supplierId: resolvedSupplier?.id || null,
        supplierName: resolvedSupplier?.name || "Proveedor General",
        warehouseId: selectedWarehouse?.id || null,
        warehouseName: selectedWarehouse?.name || "Todas las bodegas",
        status: targetStatus,
        historyDays: AUTO_HISTORY_DAYS,
        coverageDays,
        bufferPct: AUTO_BUFFER_PCT,
        notes: notes.trim() || null,
        items: orderItems,
      };

      let saved =
        editingDraftId !== null
          ? await api.orders.updateDraft(editingDraftId, payload)
          : await api.orders.create(payload);

      if (targetStatus === "BORRADOR" && scheduleFutureDate) {
        saved = await api.orders.schedule(saved.id, scheduleFutureDate);
      }

      setOrders((prev) => {
        const exists = prev.some((o) => o.id === saved.id);
        return exists ? prev.map((o) => (o.id === saved.id ? saved : o)) : [saved, ...prev];
      });
      setCart({});
      setNotes("");
      setEditingDraftId(null);
      setEditingDraftFolio(null);
      setSupplierPickerTarget(null);

      if (targetStatus === "BORRADOR" && scheduleFutureDate) {
        showToast(
          `📅 Pedido ${saved.folio} programado para el ${formatYmdFriendly(saved.scheduledOrderDate)} (en En Espera).`
        );
      } else if (targetStatus === "BORRADOR") {
        showToast(`📝 Pedido ${saved.folio} guardado en Borrador.`);
      } else {
        showToast(
          saved.synced
            ? `☁️ Pedido ${saved.folio} realizado y sincronizado con el ERP.`
            : `✓ Pedido ${saved.folio} realizado localmente (pendiente de sincronización).`
        );
      }
      loadProjection();
    } catch (err) {
      await alert({
        title: targetStatus === "BORRADOR" ? "Error al guardar borrador" : "Error al realizar pedido",
        message: String(err),
        variant: "error",
      });
    } finally {
      setSavingOrder(false);
    }
  };

  const handleSubmitOrder = async (targetStatus: "BORRADOR" | "ENVIADO") => {
    if (cartEntries.length === 0) {
      await alert({
        title: "Pedido vacío",
        message: "Agrega al menos un producto antes de continuar.",
        variant: "warning",
      });
      return;
    }

    if (selectedSupplier) {
      if (targetStatus === "ENVIADO") {
        setScheduleDateInput("");
        setRealizeTarget({ kind: "cart", supplier: selectedSupplier });
      } else {
        await persistOrderWithSupplier(targetStatus, selectedSupplier);
      }
      return;
    }

    // Si los ítems del pedido tienen múltiples proveedores y aún no se eligió uno, abrir modal estándar
    if (cartCandidateSuppliers.length > 1) {
      setModalSupplierId(cartCandidateSuppliers[0].id);
      setSupplierPickerTarget(targetStatus);
      return;
    }

    const singleCandidate = cartCandidateSuppliers.length === 1 ? cartCandidateSuppliers[0] : null;
    if (targetStatus === "ENVIADO") {
      setScheduleDateInput("");
      setRealizeTarget({ kind: "cart", supplier: singleCandidate });
    } else {
      await persistOrderWithSupplier(targetStatus, singleCandidate);
    }
  };

  const handleConfirmModalSupplier = async () => {
    if (!supplierPickerTarget) return;
    const chosen = suppliersById.get(modalSupplierId) || null;
    if (chosen) {
      setSelectedSupplierId(chosen.id);
    }
    const target = supplierPickerTarget;
    setSupplierPickerTarget(null);
    if (target === "ENVIADO") {
      setScheduleDateInput("");
      setRealizeTarget({ kind: "cart", supplier: chosen });
    } else {
      await persistOrderWithSupplier(target, chosen);
    }
  };

  const handleEditDraft = (order: PurchaseOrder) => {
    const itemsBySku = new Map(items.map((it) => [it.sku, it]));
    const nextCart: Record<string, OrderCartEntry> = {};
    for (const oi of order.items) {
      const existing = itemsBySku.get(oi.sku);
      const projItem: ProjectionItem = existing ?? {
        localProductId: oi.productId,
        erpProductId: oi.erpProductId,
        sku: oi.sku,
        barcode: null,
        name: oi.name,
        unit: "und",
        costCents: oi.unitCostCents,
        currentStock: oi.stockAtOrder,
        inTransitUnits: 0,
        soldInPeriod: oi.dailySales * order.historyDays,
        dailySales: oi.dailySales,
        projectedBaseUnits: Math.ceil(oi.dailySales * order.coverageDays),
        bufferUnits: 0,
        suggestedUnits: Math.ceil(oi.suggestedUnits),
        daysOfStock: oi.dailySales > 0 ? oi.stockAtOrder / oi.dailySales : 999,
        supplierIds: order.supplierId ? [order.supplierId] : [],
      };
      nextCart[oi.sku] = {
        item: projItem,
        orderedUnits: Math.ceil(oi.orderedUnits),
      };
    }

    setCart(nextCart);
    setSelectedSupplierId(order.supplierId || "");
    setSelectedWarehouseId(order.warehouseId || "all");
    setCoverageDays(order.coverageDays || 14);
    setNotes(order.notes || "");
    setEditingDraftId(order.id);
    setEditingDraftFolio(order.folio);
    setSubTab("projection");
    showToast(`✏️ Editando borrador ${order.folio}.`);
  };

  const handleSendDraftOrder = async (order: PurchaseOrder) => {
    const ok = await confirm({
      title: `¿Realizar pedido ${order.folio}?`,
      message: `El pedido para "${order.supplierName}" (${order.totalUnits} und · ${formatCents(order.totalEstimatedCents)}) pasará a estado ENVIADO y se sincronizará con el ERP.`,
      confirmText: "Realizar Pedido",
      cancelText: "Cancelar",
    });
    if (!ok) return;

    try {
      const updated = await api.orders.updateStatus(order.id, "ENVIADO", false);
      setOrders((prev) => prev.map((o) => (o.id === updated.id ? updated : o)));
      if (editingDraftId === order.id) {
        setEditingDraftId(null);
        setEditingDraftFolio(null);
        setCart({});
        setNotes("");
      }
      showToast(
        updated.synced
          ? `☁️ Pedido ${updated.folio} realizado y sincronizado con el ERP.`
          : `✓ Pedido ${updated.folio} realizado (pendiente de sincronización).`
      );
      loadProjection();
    } catch (err) {
      await alert({
        title: "Error al realizar pedido",
        message: String(err),
        variant: "error",
      });
    }
  };

  const handleDeleteDraft = async (order: PurchaseOrder) => {
    const ok = await confirm({
      title: `¿Eliminar borrador ${order.folio}?`,
      message: `Esta acción eliminará permanentemente el borrador "${order.folio}" (${order.totalUnits} unidades).`,
      confirmText: "Eliminar",
      cancelText: "Cancelar",
    });
    if (!ok) return;

    try {
      await api.orders.deleteDraft(order.id);
      setOrders((prev) => prev.filter((o) => o.id !== order.id));
      if (editingDraftId === order.id) {
        setEditingDraftId(null);
        setEditingDraftFolio(null);
        setCart({});
        setNotes("");
      }
      showToast(`🗑️ Borrador ${order.folio} eliminado.`);
    } catch (err) {
      await alert({
        title: "Error al eliminar pedido",
        message: String(err),
        variant: "error",
      });
    }
  };

  const openScheduleModal = (order: PurchaseOrder) => {
    setRealizeTarget({ kind: "draft", order });
    setScheduleDateInput(order.scheduledOrderDate || "");
  };

  const openCommonItemModal = (prefillName = "") => {
    setCommonName(prefillName);
    setCommonQty("1");
    setCommonCost("");
    setCommonModalOpen(true);
  };

  const handleAddCommonItem = () => {
    const trimmedName = commonName.trim();
    if (!trimmedName) return;
    const qty = Math.max(1, Math.ceil(Number(commonQty) || 1));
    const costCents = Math.max(0, toCents(commonCost.trim() || "0"));
    const sku = `COMUN-${Date.now()}`;
    const manualItem: ProjectionItem = {
      localProductId: null,
      erpProductId: null,
      sku,
      barcode: null,
      name: trimmedName,
      unit: "und",
      costCents,
      currentStock: 0,
      inTransitUnits: 0,
      soldInPeriod: 0,
      dailySales: 0,
      projectedBaseUnits: 0,
      bufferUnits: 0,
      suggestedUnits: 0,
      daysOfStock: 0,
      supplierIds: selectedSupplierId ? [selectedSupplierId] : [],
    };
    setCart((prev) => ({
      ...prev,
      [sku]: { item: manualItem, orderedUnits: qty },
    }));
    setCommonModalOpen(false);
    showToast(`✓ Producto común "${trimmedName}" (${qty} und) agregado al pedido.`);
  };

  const handleConfirmRealizeOrSchedule = async () => {
    if (!realizeTarget) return;
    const chosenDate = scheduleDateInput.trim();
    const today = getLocalYmd(0);
    const isFutureSchedule = Boolean(chosenDate && chosenDate > today);

    setSchedulingOrder(true);
    try {
      if (realizeTarget.kind === "cart") {
        const sup = realizeTarget.supplier;
        setRealizeTarget(null);
        if (isFutureSchedule) {
          await persistOrderWithSupplier("BORRADOR", sup, chosenDate);
        } else {
          await persistOrderWithSupplier("ENVIADO", sup);
        }
        return;
      }

      const order = realizeTarget.order;
      if (isFutureSchedule) {
        const updated = await api.orders.schedule(order.id, chosenDate);
        setOrders((prev) => prev.map((o) => (o.id === updated.id ? updated : o)));
        setRealizeTarget(null);
        showToast(
          `📅 Pedido ${updated.folio} programado para el ${formatYmdFriendly(updated.scheduledOrderDate)} (en En Espera).`
        );
      } else {
        if (chosenDate) {
          await api.orders.schedule(order.id, chosenDate);
        }
        const updated = await api.orders.updateStatus(order.id, "ENVIADO", false);
        setOrders((prev) => prev.map((o) => (o.id === updated.id ? updated : o)));
        if (editingDraftId === order.id) {
          setEditingDraftId(null);
          setEditingDraftFolio(null);
          setCart({});
          setNotes("");
        }
        setRealizeTarget(null);
        showToast(
          updated.synced
            ? `☁️ Pedido ${updated.folio} realizado y sincronizado con el ERP.`
            : `✓ Pedido ${updated.folio} realizado (en En Espera).`
        );
        loadProjection();
      }
    } catch (err) {
      await alert({
        title: "Error al procesar pedido",
        message: String(err),
        variant: "error",
      });
    } finally {
      setSchedulingOrder(false);
    }
  };

  const handleUnscheduleOrder = async (order: PurchaseOrder) => {
    try {
      const updated = await api.orders.schedule(order.id, null);
      setOrders((prev) => prev.map((o) => (o.id === updated.id ? updated : o)));
      showToast(`↩ Pedido ${updated.folio} devuelto a Borrador.`);
    } catch (err) {
      await alert({
        title: "Error al devolver a borrador",
        message: String(err),
        variant: "error",
      });
    }
  };

  const handleCancelOrder = async (order: PurchaseOrder) => {
    const ok = await confirm({
      title: `¿Cancelar pedido ${order.folio}?`,
      message: `El pedido para "${order.supplierName}" pasará a estado CANCELADO en el historial.`,
      confirmText: "Cancelar Pedido",
      cancelText: "Volver",
    });
    if (!ok) return;

    try {
      const updated = await api.orders.updateStatus(order.id, "CANCELADO", false);
      setOrders((prev) => prev.map((o) => (o.id === updated.id ? updated : o)));
      showToast(`✕ Pedido ${updated.folio} cancelado.`);
      loadProjection();
    } catch (err) {
      await alert({
        title: "Error al cancelar pedido",
        message: String(err),
        variant: "error",
      });
    }
  };

  const handleReceiveOrder = (order: PurchaseOrder) => {
    setReceivingOrder(order);
  };

  return (
    <div className="flex flex-col h-full min-h-0 w-full bg-slate-100 dark:bg-slate-950 text-slate-800 dark:text-slate-100 font-sans overflow-hidden select-none">
      {/* 1. BARRA SUPERIOR */}
      <header className="h-14 bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 px-4 flex items-center justify-between gap-3 shrink-0 shadow-xs">
        <div className="flex items-center gap-3">
          {onBackToSales && (
            <button
              type="button"
              onClick={onBackToSales}
              className="flex items-center gap-2 px-3.5 py-1.5 rounded-xl bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 font-bold text-xs border border-slate-200 dark:border-slate-700 transition cursor-pointer"
            >
              <span>← Volver a Ventas</span>
              <kbd className="px-1.5 py-0.5 rounded bg-white dark:bg-slate-900 text-[0.7rem] font-mono border border-slate-200 dark:border-slate-700">
                F1
              </kbd>
            </button>
          )}
          <div className="flex items-center gap-1 bg-slate-100 dark:bg-slate-800 p-1 rounded-xl border border-slate-200 dark:border-slate-700">
            <button
              type="button"
              onClick={() => setSubTab("projection")}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-bold transition cursor-pointer ${
                subTab === "projection"
                  ? "bg-white dark:bg-slate-900 text-emerald-700 dark:text-emerald-400 shadow-2xs"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              📦 Proyección y Pedido
            </button>
            <button
              type="button"
              onClick={() => setSubTab("saved")}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-bold transition cursor-pointer ${
                subTab === "saved"
                  ? "bg-white dark:bg-slate-900 text-emerald-700 dark:text-emerald-400 shadow-2xs"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              📝 Borrador ({savedOrders.length})
            </button>
            <button
              type="button"
              onClick={() => setSubTab("waiting")}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-bold transition cursor-pointer inline-flex items-center gap-1.5 ${
                subTab === "waiting"
                  ? "bg-white dark:bg-slate-900 text-emerald-700 dark:text-emerald-400 shadow-2xs"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              <span>⏳ En Espera ({totalWaitingCount})</span>
              {dueScheduledCount > 0 && (
                <span
                  className="px-1.5 py-0.2 rounded-full text-[0.65rem] font-black bg-rose-500 text-white"
                  title={`${dueScheduledCount} pedido(s) programado(s) para hoy o vencido(s)`}
                >
                  {dueScheduledCount}
                </span>
              )}
            </button>
            <button
              type="button"
              onClick={() => setSubTab("history")}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-bold transition cursor-pointer ${
                subTab === "history"
                  ? "bg-white dark:bg-slate-900 text-emerald-700 dark:text-emerald-400 shadow-2xs"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              📋 Historial ({historyOrders.length})
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              loadMasterData();
              loadProjection();
            }}
            className="px-3 py-1.5 rounded-xl bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-xs font-bold text-slate-700 dark:text-slate-200 border border-slate-200 dark:border-slate-700 cursor-pointer"
          >
            ↻ Actualizar
          </button>
        </div>
      </header>

      {toastMsg && (
        <div className="px-4 py-2 bg-emerald-50 dark:bg-emerald-950/80 border-b border-emerald-200 dark:border-emerald-800 text-xs font-bold text-emerald-800 dark:text-emerald-200 flex items-center justify-between">
          <span>{toastMsg}</span>
          <button type="button" onClick={() => setToastMsg(null)} className="cursor-pointer opacity-70 hover:opacity-100">
            ✕
          </button>
        </div>
      )}

      {subTab === "projection" ? (
        <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
          {/* 2. BARRA DE CONTROLES DE PROYECCIÓN */}
          <div className="shrink-0 px-4 py-3 bg-slate-50 dark:bg-slate-900/70 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-end gap-3">
            {/* Proveedor */}
            <div className="min-w-[210px] flex-1">
              <label className="block text-xs font-bold text-slate-500 dark:text-slate-400 uppercase tracking-wide mb-1">
                Proveedor (ERP)
              </label>
              <select
                value={selectedSupplierId}
                onChange={(e) => handleSelectOrderSupplier(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-white dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-xs font-bold text-slate-800 dark:text-white focus:outline-none focus:border-emerald-500"
              >
                <option value="">— Sin proveedor seleccionado —</option>
                {suppliers.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </select>
            </div>

            {/* Bodega */}
            <div className="min-w-[175px]">
              <label className="block text-xs font-bold text-slate-500 dark:text-slate-400 uppercase tracking-wide mb-1">
                Bodega / Inventario
              </label>
              <select
                value={selectedWarehouseId}
                onChange={(e) => setSelectedWarehouseId(e.target.value)}
                className="w-full px-3 py-2 rounded-xl bg-white dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-xs font-bold text-slate-800 dark:text-white focus:outline-none focus:border-emerald-500"
              >
                <option value="all">Todas las bodegas ({warehouses.length})</option>
                {warehouses.map((w) => (
                  <option key={w.id} value={w.id}>
                    {w.name}
                  </option>
                ))}
              </select>
            </div>

            {/* Período a proyectar */}
            <div>
              <label className="block text-xs font-bold text-slate-500 dark:text-slate-400 uppercase tracking-wide mb-1">
                Surtir para (Período)
              </label>
              <div className="flex items-center gap-1 bg-white dark:bg-slate-950 p-1 rounded-xl border border-slate-300 dark:border-slate-700">
                {PERIOD_OPTIONS.map((opt) => (
                  <button
                    key={opt.days}
                    type="button"
                    onClick={() => setCoverageDays(opt.days)}
                    className={`px-2.5 py-1 rounded-lg text-xs font-bold cursor-pointer transition ${
                      coverageDays === opt.days
                        ? "bg-emerald-600 text-white"
                        : "text-slate-600 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* 3. CUERPO 2 PANELES */}
          <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-12 overflow-hidden">
            {/* PANEL IZQUIERDO: PROYECCIÓN */}
            <div className="lg:col-span-8 flex flex-col min-h-0 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900">
              {/* Buscador + Filtros */}
              <div className="shrink-0 px-4 py-3 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2 flex-1 min-w-[220px]">
                  <input
                    ref={searchInputRef}
                    type="text"
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    placeholder="Buscar producto, SKU o código de barras..."
                    className="flex-1 min-w-[180px] px-3.5 py-2 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-xs font-semibold text-slate-800 dark:text-white placeholder-slate-400 focus:outline-none focus:border-emerald-500"
                  />
                  <div className="flex items-center gap-1">
                    {(
                      [
                        { id: "suggested", label: "Solo a comprar" },
                        { id: "critical", label: "🔴 Críticos" },
                        { id: "all", label: "Todos" },
                      ] as const
                    ).map((f) => (
                      <button
                        key={f.id}
                        type="button"
                        onClick={() => setFilterMode(f.id)}
                        className={`px-2.5 py-1.5 rounded-xl text-xs font-bold border cursor-pointer transition ${
                          filterMode === f.id
                            ? "bg-emerald-50 dark:bg-emerald-950/60 border-emerald-400 text-emerald-700 dark:text-emerald-300"
                            : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-400"
                        }`}
                      >
                        {f.label}
                      </button>
                    ))}
                    {selectedSupplierId && (
                      <button
                        type="button"
                        onClick={() => setOnlySelectedSupplier((v) => !v)}
                        title="Filtrar solo productos asociados a este proveedor"
                        className={`px-2.5 py-1.5 rounded-xl text-xs font-bold border cursor-pointer transition ${
                          onlySelectedSupplier
                            ? "bg-indigo-50 dark:bg-indigo-950/60 border-indigo-400 text-indigo-700 dark:text-indigo-300"
                            : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-400"
                        }`}
                      >
                        🏷️ Del proveedor ({linkedCountForSupplier})
                      </button>
                    )}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={handleLoadAllSuggested}
                  className="px-3.5 py-2 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white shadow-xs transition cursor-pointer shrink-0"
                >
                  ⚡ Cargar sugeridos al pedido
                </button>
              </div>

              {/* KPIs */}
              <div className="shrink-0 grid grid-cols-3 gap-2.5 px-4 py-2.5 bg-slate-50/70 dark:bg-slate-950/40 border-b border-slate-200 dark:border-slate-800">
                <div className="bg-white dark:bg-slate-900 rounded-xl border border-rose-200 dark:border-rose-900/60 px-3 py-2 flex items-center justify-between">
                  <span className="text-xs font-bold text-rose-700 dark:text-rose-400">🔴 Críticos (&lt; 2 días)</span>
                  <span className="font-mono tabular-nums text-base font-black text-rose-700 dark:text-rose-400">
                    {kpis.critical}
                  </span>
                </div>
                <div className="bg-white dark:bg-slate-900 rounded-xl border border-amber-200 dark:border-amber-900/60 px-3 py-2 flex items-center justify-between">
                  <span className="text-xs font-bold text-amber-700 dark:text-amber-400">🟡 Pedir pronto</span>
                  <span className="font-mono tabular-nums text-base font-black text-amber-700 dark:text-amber-400">
                    {kpis.soon}
                  </span>
                </div>
                <div className="bg-white dark:bg-slate-900 rounded-xl border border-emerald-200 dark:border-emerald-900/60 px-3 py-2 flex items-center justify-between">
                  <span className="text-xs font-bold text-emerald-700 dark:text-emerald-400">📦 Sugerido total</span>
                  <span className="font-mono tabular-nums text-base font-black text-emerald-700 dark:text-emerald-400">
                    {kpis.totalSuggested} und
                  </span>
                </div>
              </div>

              {/* Tabla scrollable con renderizado incremental */}
              <div
                className="flex-1 min-h-0 overflow-y-auto"
                onScroll={(e) => {
                  const el = e.currentTarget;
                  if (
                    visibleCount < filteredItems.length &&
                    el.scrollHeight - el.scrollTop - el.clientHeight < 320
                  ) {
                    setVisibleCount((prev) => Math.min(filteredItems.length, prev + 80));
                  }
                }}
              >
                <table className="w-full text-left border-collapse">
                  <thead className="sticky top-0 z-10 bg-slate-50 dark:bg-slate-950 border-b border-slate-200 dark:border-slate-800 text-xs font-bold text-slate-500 uppercase">
                    <tr>
                      <th className="py-2.5 px-4">Producto</th>
                      <th className="py-2.5 px-3 text-right">Stock</th>
                      <th className="py-2.5 px-3 text-right">Venta/Día</th>
                      <th className="py-2.5 px-3 text-center">Cobertura</th>
                      <th className="py-2.5 px-3 text-right">Proy. {coverageDays}d</th>
                      <th className="py-2.5 px-3 text-right">Sugerido (und)</th>
                      <th className="py-2.5 px-4 text-right">Acción</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-100 dark:divide-slate-800 text-xs">
                    {loadingProjection ? (
                      <tr>
                        <td colSpan={7} className="py-12 text-center text-slate-400">
                          Calculando proyección de unidades netas…
                        </td>
                      </tr>
                    ) : filteredItems.length === 0 ? (
                      <tr>
                        <td colSpan={7} className="py-10 text-center text-slate-400 space-y-2.5">
                          <div>No hay productos para mostrar con este filtro.</div>
                          {search.trim().length > 0 && (
                            <button
                              type="button"
                              onClick={() => openCommonItemModal(search.trim())}
                              className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl text-xs font-bold bg-indigo-50 hover:bg-indigo-100 dark:bg-indigo-950/60 dark:hover:bg-indigo-900/70 text-indigo-700 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800 cursor-pointer transition"
                            >
                              + Agregar &ldquo;{search.trim()}&rdquo; como producto común
                            </button>
                          )}
                        </td>
                      </tr>
                    ) : (
                      visibleItems.map((it) => {
                        const inCart = cart[it.sku];
                        const isSelected = selectedRowKey === it.sku;
                        return (
                          <tr
                            key={it.sku}
                            ref={(el) => {
                              rowRefs.current[it.sku] = el;
                            }}
                            onClick={() => {
                              setSelectedRowKey(it.sku);
                              setDetailItem(it);
                            }}
                            onDoubleClick={() => addOrUpdateCart(it)}
                            className={`transition cursor-pointer ${
                              isSelected
                                ? "bg-emerald-50/90 dark:bg-emerald-950/50 ring-1 ring-inset ring-emerald-400/70"
                                : inCart
                                ? "bg-emerald-50/40 dark:bg-emerald-950/20"
                                : "hover:bg-slate-50 dark:hover:bg-slate-800/50"
                            }`}
                          >
                            <td className="py-2.5 px-4">
                              <div className="flex items-center gap-2 flex-wrap">
                                <span className="font-bold text-slate-900 dark:text-white">{it.name}</span>
                                {selectedSupplierId && it.erpProductId && (
                                  <button
                                    type="button"
                                    disabled={linkingProductId === it.erpProductId}
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      handleToggleLinkSupplier(it);
                                    }}
                                    title={
                                      it.supplierIds?.includes(selectedSupplierId)
                                        ? "Quitar asociación con este proveedor"
                                        : "Asociar este producto al proveedor seleccionado"
                                    }
                                    className={`px-1.5 py-0.5 rounded-md text-[0.68rem] font-bold border transition cursor-pointer ${
                                      it.supplierIds?.includes(selectedSupplierId)
                                        ? "bg-indigo-50 dark:bg-indigo-950/60 border-indigo-300 dark:border-indigo-700 text-indigo-700 dark:text-indigo-300 hover:bg-rose-50 hover:border-rose-300 hover:text-rose-600"
                                        : "bg-slate-50 dark:bg-slate-800 border-slate-200 dark:border-slate-700 text-slate-500 hover:border-indigo-400 hover:text-indigo-600"
                                    }`}
                                  >
                                    {it.supplierIds?.includes(selectedSupplierId) ? "✓ Proveedor" : "+ Vincular"}
                                  </button>
                                )}
                                {it.supplierIds && it.supplierIds.length > 1 && (
                                  <select
                                    value={
                                      selectedSupplierId && it.supplierIds.includes(selectedSupplierId)
                                        ? selectedSupplierId
                                        : ""
                                    }
                                    onClick={(e) => e.stopPropagation()}
                                    onChange={(e) => {
                                      e.stopPropagation();
                                      handleSelectOrderSupplier(e.target.value, it);
                                    }}
                                    title="Este producto tiene varios proveedores. Elige un único proveedor para el pedido."
                                    className="px-1.5 py-0.5 rounded-md text-[0.68rem] font-bold bg-amber-50 dark:bg-amber-950/60 border border-amber-300 dark:border-amber-700 text-amber-800 dark:text-amber-200 focus:outline-none"
                                  >
                                    <option value="">Elegir proveedor ({it.supplierIds.length})…</option>
                                    {it.supplierIds.map((sid) => {
                                      const sup = suppliersById.get(sid);
                                      return (
                                        <option key={sid} value={sid}>
                                          {sup ? sup.name : sid}
                                        </option>
                                      );
                                    })}
                                  </select>
                                )}
                              </div>
                              <div className="text-xs font-mono text-slate-400 flex items-center gap-2 flex-wrap">
                                <span>
                                  {it.sku} · Costo {formatCents(it.costCents)}
                                  {it.inTransitUnits > 0 ? ` · En tránsito: ${it.inTransitUnits}` : ""}
                                </span>
                                {it.shelfLifeDays && it.shelfLifeDays > 0 && (
                                  <span className="px-1.5 py-0.5 rounded-md bg-amber-50 dark:bg-amber-950/60 border border-amber-200 dark:border-amber-800 text-amber-800 dark:text-amber-300 text-[0.65rem] font-bold">
                                    ⏳ Caduca en {it.shelfLifeDays === 30 ? "1 mes" : `${it.shelfLifeDays}d`}
                                  </span>
                                )}
                              </div>
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono tabular-nums font-bold text-slate-800 dark:text-slate-200">
                              {it.currentStock} {it.unit}
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono tabular-nums text-slate-600 dark:text-slate-400">
                              <div>{it.dailySales.toFixed(1)}/d</div>
                              {it.trendPct !== undefined && Math.abs(it.trendPct) >= 15 && (
                                <div
                                  className={`text-[0.65rem] font-bold ${
                                    it.trendPct > 0
                                      ? "text-emerald-600 dark:text-emerald-400"
                                      : "text-rose-500 dark:text-rose-400"
                                  }`}
                                >
                                  {it.trendPct > 0 ? `↗ +${it.trendPct}%` : `↘ ${it.trendPct}%`}
                                </div>
                              )}
                            </td>
                            <td className="py-2.5 px-3 text-center">
                              {it.daysOfStock <= 2 ? (
                                <span className="px-2 py-0.5 rounded-full font-bold bg-rose-100 dark:bg-rose-950/70 text-rose-700 dark:text-rose-300">
                                  🔴 {it.daysOfStock.toFixed(1)}d
                                </span>
                              ) : it.daysOfStock <= 5 ? (
                                <span className="px-2 py-0.5 rounded-full font-bold bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-300">
                                  🟡 {it.daysOfStock.toFixed(1)}d
                                </span>
                              ) : (
                                <span className="px-2 py-0.5 rounded-full font-bold bg-emerald-100 dark:bg-emerald-950/70 text-emerald-700 dark:text-emerald-300">
                                  🟢 {it.daysOfStock >= 99 ? "+99d" : `${it.daysOfStock.toFixed(0)}d`}
                                </span>
                              )}
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono tabular-nums text-slate-600 dark:text-slate-400">
                              {it.projectedBaseUnits}{" "}
                              {it.bufferUnits > 0 && (
                                <span className="text-emerald-700 dark:text-emerald-400 font-bold">
                                  +{it.bufferUnits}
                                </span>
                              )}
                            </td>
                            <td
                              className={`py-2.5 px-3 text-right font-mono tabular-nums font-black text-base ${
                                it.suggestedUnits > 0
                                  ? "text-emerald-700 dark:text-emerald-400"
                                  : "text-slate-400"
                              }`}
                            >
                              {it.suggestedUnits} und
                            </td>
                            <td className="py-2.5 px-4 text-right">
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  addOrUpdateCart(it);
                                }}
                                className={`px-3 py-1.5 rounded-lg text-xs font-bold cursor-pointer transition ${
                                  inCart
                                    ? "bg-emerald-100 dark:bg-emerald-900/60 text-emerald-800 dark:text-emerald-200 border border-emerald-300 dark:border-emerald-700"
                                    : "bg-emerald-600 hover:bg-emerald-500 text-white"
                                }`}
                              >
                                {inCart ? `✓ ${inCart.orderedUnits} und` : "+ Pedir"}
                              </button>
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
                {visibleCount < filteredItems.length && (
                  <div className="py-3 text-center border-t border-slate-100 dark:border-slate-800">
                    <button
                      type="button"
                      onClick={() => setVisibleCount((prev) => Math.min(filteredItems.length, prev + 100))}
                      className="px-4 py-1.5 rounded-lg text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer"
                    >
                      Mostrar más ({visibleItems.length} de {filteredItems.length})
                    </button>
                  </div>
                )}
              </div>

              <div className="shrink-0 px-4 py-2 bg-slate-50 dark:bg-slate-950/60 border-t border-slate-200 dark:border-slate-800 text-xs text-slate-500 flex items-center justify-between">
                <span>
                  Proyección adaptativa <strong>({coverageDays}d)</strong> con tope por fecha de caducidad propia de cada producto
                </span>
                <span className="font-mono text-slate-400">Clic: Detalle y Caducidad · ↑↓ Navegar</span>
              </div>
            </div>

            {/* PANEL DERECHO: HOJA DE PEDIDO */}
            <div className="lg:col-span-4 flex flex-col min-h-0 bg-slate-50/70 dark:bg-slate-950/40">
              <div className="shrink-0 px-4 py-3 bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <h2 className="text-sm font-extrabold text-slate-900 dark:text-white">Hoja de Pedido</h2>
                      {editingDraftFolio && (
                        <span className="px-2 py-0.5 rounded-full text-[0.68rem] font-bold bg-indigo-100 dark:bg-indigo-950/70 text-indigo-700 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800">
                          Editando {editingDraftFolio}
                        </span>
                      )}
                    </div>
                    <p className="text-xs text-slate-500 truncate">
                      {selectedSupplier ? selectedSupplier.name : "Sin proveedor seleccionado"} ·{" "}
                      {selectedWarehouse ? selectedWarehouse.name : "Todas las bodegas"}
                    </p>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={() => openCommonItemModal("")}
                      className="px-2.5 py-1 rounded-lg text-[0.72rem] font-bold bg-indigo-50 hover:bg-indigo-100 dark:bg-indigo-950/60 dark:hover:bg-indigo-900/70 text-indigo-700 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800 cursor-pointer transition"
                      title="Agregar un producto que aún no existe en el catálogo"
                    >
                      + Común
                    </button>
                    {(cartEntries.length > 0 || editingDraftId !== null) && (
                      <button
                        type="button"
                        onClick={() => {
                          setCart({});
                          setNotes("");
                          setEditingDraftId(null);
                          setEditingDraftFolio(null);
                        }}
                        className="text-xs font-bold text-rose-600 hover:underline cursor-pointer shrink-0"
                      >
                        {editingDraftId !== null ? "Cancelar edición" : "Vaciar"}
                      </button>
                    )}
                  </div>
                </div>

                {(cartCandidateSuppliers.length > 1 || (cartEntries.length > 0 && !selectedSupplierId && suppliers.length > 1)) && (
                  <div>
                    <label className="block text-[0.68rem] font-bold text-slate-500 dark:text-slate-400 uppercase mb-1">
                      Proveedor del pedido {cartCandidateSuppliers.length > 1 ? `(${cartCandidateSuppliers.length} opciones en ítems)` : ""}
                    </label>
                    <select
                      value={selectedSupplierId}
                      onChange={(e) => handleSelectOrderSupplier(e.target.value)}
                      className="w-full px-2.5 py-1.5 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-xs font-bold text-slate-800 dark:text-white focus:outline-none focus:border-emerald-500"
                    >
                      <option value="">— Elegir proveedor para este pedido —</option>
                      {(cartCandidateSuppliers.length > 1 ? cartCandidateSuppliers : suppliers).map((s) => (
                        <option key={s.id} value={s.id}>
                          {s.name}
                        </option>
                      ))}
                    </select>
                  </div>
                )}
              </div>

              <div className="flex-1 min-h-0 overflow-y-auto p-3.5 space-y-2.5">
                {cartEntries.length === 0 ? (
                  <div className="py-12 text-center text-xs text-slate-400 px-4">
                    Haz clic en <strong>+ Pedir</strong> o en <strong>⚡ Cargar sugeridos al pedido</strong> para armar tu hoja de compra en unidades netas.
                  </div>
                ) : (
                  cartEntries.map(({ item, orderedUnits }) => {
                    const subtotalCents = Math.round(orderedUnits * item.costCents);
                    const hasMultipleSuppliers = (item.supplierIds?.length ?? 0) > 1;
                    return (
                      <div
                        key={item.sku}
                        className="bg-white dark:bg-slate-900 rounded-xl border border-slate-200 dark:border-slate-800 p-3 space-y-2 shadow-2xs"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div className="min-w-0">
                            <div className="text-xs font-bold text-slate-900 dark:text-white truncate flex items-center gap-1.5">
                              <span className="truncate">{item.name}</span>
                              {item.sku.startsWith("COMUN-") && (
                                <span className="px-1.5 py-0.5 rounded-md text-[0.62rem] font-bold bg-indigo-50 dark:bg-indigo-950/70 text-indigo-700 dark:text-indigo-300 border border-indigo-200 dark:border-indigo-800 shrink-0">
                                  Común
                                </span>
                              )}
                            </div>
                            <div className="text-xs font-mono text-slate-500 mt-0.5">
                              {formatCents(item.costCents)} c/u ·{" "}
                              <strong className="text-slate-800 dark:text-slate-200">
                                {formatCents(subtotalCents)}
                              </strong>
                            </div>
                          </div>
                          <div className="flex items-center gap-1.5 shrink-0">
                            <input
                              type="number"
                              min={0}
                              step={1}
                              value={orderedUnits}
                              onChange={(e) => updateCartQty(item.sku, e.target.value)}
                              className="w-16 px-2 py-1 rounded-lg bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-right font-mono tabular-nums text-xs font-extrabold text-slate-900 dark:text-white"
                            />
                            <span className="text-xs text-slate-400 font-semibold">und</span>
                          </div>
                        </div>

                        {hasMultipleSuppliers && !selectedSupplierId && (
                          <div className="flex items-center gap-2">
                            <span className="text-[0.68rem] font-bold text-amber-700 dark:text-amber-300 shrink-0">
                              Proveedor:
                            </span>
                            <select
                              value={selectedSupplierId}
                              onChange={(e) => handleSelectOrderSupplier(e.target.value)}
                              className="flex-1 px-2 py-1 rounded-lg bg-amber-50/70 dark:bg-amber-950/40 border border-amber-300 dark:border-amber-800 text-[0.72rem] font-bold text-slate-800 dark:text-slate-100 focus:outline-none"
                            >
                              <option value="">Seleccionar proveedor único…</option>
                              {item.supplierIds.map((sid) => {
                                const sup = suppliersById.get(sid);
                                return (
                                  <option key={sid} value={sid}>
                                    {sup ? sup.name : sid}
                                  </option>
                                );
                              })}
                            </select>
                          </div>
                        )}
                      </div>
                    );
                  })
                )}
              </div>

              <div className="shrink-0 p-4 bg-white dark:bg-slate-900 border-t border-slate-200 dark:border-slate-800 space-y-3">
                <input
                  type="text"
                  value={notes}
                  onChange={(e) => setNotes(e.target.value)}
                  placeholder="Nota opcional para el proveedor (ej. entregar antes de las 2pm)..."
                  className="w-full px-3 py-2 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-700 text-xs text-slate-800 dark:text-white placeholder-slate-400"
                />

                <div className="flex items-center justify-between text-xs text-slate-500">
                  <span className="font-semibold">
                    {cartSummary.count} referencia(s) · {cartSummary.totalUnits} unidades
                  </span>
                  <span className="font-semibold">Costo estimado</span>
                </div>

                <div className="flex items-baseline justify-between">
                  <span className="text-xs font-bold uppercase tracking-wide text-slate-500">
                    Presupuesto Total
                  </span>
                  <span className="font-mono tabular-nums text-2xl font-black text-emerald-700 dark:text-emerald-400">
                    {formatCents(cartSummary.totalCostCents)}
                  </span>
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <button
                    type="button"
                    onClick={() => handleSubmitOrder("BORRADOR")}
                    disabled={savingOrder || cartEntries.length === 0}
                    className="py-2.5 px-3 rounded-xl text-xs font-extrabold bg-slate-700 hover:bg-slate-600 dark:bg-slate-800 dark:hover:bg-slate-700 text-white transition cursor-pointer disabled:opacity-40"
                  >
                    {savingOrder ? "Guardando…" : "📝 Guardar Pedido"}
                  </button>
                  <button
                    type="button"
                    onClick={() => handleSubmitOrder("ENVIADO")}
                    disabled={savingOrder || cartEntries.length === 0}
                    className="py-2.5 px-3 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white transition cursor-pointer disabled:opacity-40"
                  >
                    {savingOrder ? "Procesando…" : "✓ Realizar Pedido"}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      ) : subTab === "saved" ? (
        /* SUB-PESTAÑA 2: PEDIDOS GUARDADOS (BORRADOR) */
        <div className="flex-1 min-h-0 overflow-y-auto p-5">
          <div className="max-w-6xl mx-auto bg-white dark:bg-slate-900 rounded-2xl border border-slate-200 dark:border-slate-800 shadow-xs overflow-hidden">
            <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800">
              <h2 className="text-base font-extrabold text-slate-900 dark:text-white">
                Borrador
              </h2>
              <p className="text-xs text-slate-500 mt-0.5">
                Los borradores permanecen locales sin enviarse al ERP. Al hacer clic en{" "}
                <strong>Programar</strong> podrás elegir una fecha para el pedido o enviarlo de inmediato.
              </p>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse text-xs">
                <thead className="bg-slate-50 dark:bg-slate-950 border-b border-slate-200 dark:border-slate-800 text-slate-500 uppercase font-bold">
                  <tr>
                    <th className="py-3 px-4">Folio</th>
                    <th className="py-3 px-4">Creado</th>
                    <th className="py-3 px-4">Proveedor</th>
                    <th className="py-3 px-4">Bodega</th>
                    <th className="py-3 px-4 text-right">Unidades</th>
                    <th className="py-3 px-4 text-right">Presupuesto</th>
                    <th className="py-3 px-4 text-right">Acciones</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                  {savedOrders.length === 0 ? (
                    <tr>
                      <td colSpan={7} className="py-12 text-center text-slate-400">
                        No tienes borradores guardados.
                      </td>
                    </tr>
                  ) : (
                    savedOrders.map((o) => (
                      <tr key={o.id} className="hover:bg-slate-50 dark:hover:bg-slate-800/50">
                        <td className="py-3 px-4 font-mono font-bold text-slate-900 dark:text-white">
                          {o.folio}
                        </td>
                        <td className="py-3 px-4 text-slate-500">{o.createdAt}</td>
                        <td className="py-3 px-4 font-bold text-slate-800 dark:text-slate-200">
                          {o.supplierName}
                        </td>
                        <td className="py-3 px-4 text-slate-500">
                          {o.warehouseName || "Todas las bodegas"}
                        </td>
                        <td className="py-3 px-4 text-right font-mono tabular-nums font-bold">
                          {o.totalUnits} und
                        </td>
                        <td className="py-3 px-4 text-right font-mono tabular-nums font-extrabold text-slate-900 dark:text-white">
                          {formatCents(o.totalEstimatedCents)}
                        </td>
                        <td className="py-3 px-4 text-right">
                          <div className="inline-flex items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => handleEditDraft(o)}
                              className="px-2.5 py-1.5 rounded-lg font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 border border-slate-200 dark:border-slate-700 cursor-pointer"
                            >
                              ✏️ Editar
                            </button>
                            <button
                              type="button"
                              onClick={() => openScheduleModal(o)}
                              className="px-2.5 py-1.5 rounded-lg font-bold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer"
                            >
                              📅 Programar
                            </button>
                            <button
                              type="button"
                              onClick={() => handleDeleteDraft(o)}
                              className="px-2.5 py-1.5 rounded-lg font-bold bg-rose-50 hover:bg-rose-100 dark:bg-rose-950/60 dark:hover:bg-rose-900/70 text-rose-700 dark:text-rose-300 border border-rose-200 dark:border-rose-800 cursor-pointer"
                              title="Eliminar borrador"
                            >
                              🗑️
                            </button>
                          </div>
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      ) : subTab === "waiting" ? (
        /* SUB-PESTAÑA 3: PEDIDOS EN ESPERA (PROGRAMADOS POR FECHA + EN TRÁNSITO) */
        <div className="flex-1 min-h-0 overflow-y-auto p-5">
          <div className="max-w-6xl mx-auto bg-white dark:bg-slate-900 rounded-2xl border border-slate-200 dark:border-slate-800 shadow-xs overflow-hidden">
            <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-base font-extrabold text-slate-900 dark:text-white">
                  Pedidos en Espera
                </h2>
                <p className="text-xs text-slate-500 mt-0.5">
                  Controla los borradores <strong>programados por fecha</strong> para realizar el pedido y los pedidos <strong>en tránsito</strong> esperando recepción en bodega.
                </p>
              </div>
              <div className="inline-flex items-center gap-1 bg-slate-100 dark:bg-slate-800 p-1 rounded-xl border border-slate-200 dark:border-slate-700">
                <button
                  type="button"
                  onClick={() => setWaitingFilter("all")}
                  className={`px-3 py-1 rounded-lg text-xs font-bold cursor-pointer transition ${
                    waitingFilter === "all"
                      ? "bg-white dark:bg-slate-900 text-slate-900 dark:text-white shadow-2xs"
                      : "text-slate-600 dark:text-slate-300"
                  }`}
                >
                  Todos ({totalWaitingCount})
                </button>
                <button
                  type="button"
                  onClick={() => setWaitingFilter("scheduled")}
                  className={`px-3 py-1 rounded-lg text-xs font-bold cursor-pointer transition ${
                    waitingFilter === "scheduled"
                      ? "bg-white dark:bg-slate-900 text-amber-700 dark:text-amber-300 shadow-2xs"
                      : "text-slate-600 dark:text-slate-300"
                  }`}
                >
                  📅 Por realizar ({scheduledOrders.length})
                </button>
                <button
                  type="button"
                  onClick={() => setWaitingFilter("in_transit")}
                  className={`px-3 py-1 rounded-lg text-xs font-bold cursor-pointer transition ${
                    waitingFilter === "in_transit"
                      ? "bg-white dark:bg-slate-900 text-indigo-700 dark:text-indigo-300 shadow-2xs"
                      : "text-slate-600 dark:text-slate-300"
                  }`}
                >
                  🚚 En tránsito ({inTransitOrders.length})
                </button>
              </div>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse text-xs">
                <thead className="bg-slate-50 dark:bg-slate-950 border-b border-slate-200 dark:border-slate-800 text-slate-500 uppercase font-bold">
                  <tr>
                    <th className="py-3 px-4">Folio</th>
                    <th className="py-3 px-4">Proveedor</th>
                    <th className="py-3 px-4">Fecha programada / Creación</th>
                    <th className="py-3 px-4 text-right">Unidades</th>
                    <th className="py-3 px-4 text-right">Presupuesto</th>
                    <th className="py-3 px-4 text-center">Estado</th>
                    <th className="py-3 px-4 text-right">Acciones</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                  {waitingOrders.length === 0 ? (
                    <tr>
                      <td colSpan={7} className="py-12 text-center text-slate-400">
                        No tienes pedidos en espera. Programa una fecha desde la pestaña <strong>Borrador</strong> o realiza un pedido.
                      </td>
                    </tr>
                  ) : (
                    waitingOrders.map((o) => {
                      const isScheduled = o.status === "PROGRAMADO";
                      const urgency = isScheduled ? getScheduleUrgency(o.scheduledOrderDate) : null;
                      return (
                        <tr key={o.id} className="hover:bg-slate-50 dark:hover:bg-slate-800/50">
                          <td className="py-3 px-4 font-mono font-bold text-slate-900 dark:text-white">
                            {o.folio}
                          </td>
                          <td className="py-3 px-4">
                            <div className="font-bold text-slate-800 dark:text-slate-200">
                              {o.supplierName}
                            </div>
                            <div className="text-[0.68rem] text-slate-400">
                              {o.warehouseName || "Todas las bodegas"}
                            </div>
                          </td>
                          <td className="py-3 px-4">
                            {isScheduled ? (
                              <div className="flex flex-wrap items-center gap-1.5">
                                <span className="font-mono font-bold text-slate-800 dark:text-slate-200">
                                  📅 {formatYmdFriendly(o.scheduledOrderDate)}
                                </span>
                                {urgency && (
                                  <span
                                    className={`px-2 py-0.5 rounded-full text-[0.68rem] font-extrabold ${
                                      urgency.tone === "overdue" || urgency.tone === "today"
                                        ? "bg-rose-100 dark:bg-rose-950 text-rose-700 dark:text-rose-300"
                                        : urgency.tone === "soon"
                                        ? "bg-amber-100 dark:bg-amber-950 text-amber-800 dark:text-amber-200"
                                        : "bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300"
                                    }`}
                                  >
                                    {urgency.label}
                                  </span>
                                )}
                              </div>
                            ) : (
                              <span className="text-slate-500">{o.createdAt}</span>
                            )}
                          </td>
                          <td className="py-3 px-4 text-right font-mono tabular-nums font-bold">
                            {o.totalUnits} und
                          </td>
                          <td className="py-3 px-4 text-right font-mono tabular-nums font-extrabold text-slate-900 dark:text-white">
                            {formatCents(o.totalEstimatedCents)}
                          </td>
                          <td className="py-3 px-4 text-center">
                            {isScheduled ? (
                              <span className="px-2.5 py-1 rounded-full font-bold border bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-300 border-amber-200 dark:border-amber-800">
                                PROGRAMADO
                              </span>
                            ) : o.status === "PARCIAL" ? (
                              <span className="px-2.5 py-1 rounded-full font-bold border bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-200 border-amber-300 dark:border-amber-700">
                                PARCIAL
                              </span>
                            ) : (
                              <span className="px-2.5 py-1 rounded-full font-bold border bg-indigo-100 dark:bg-indigo-950/70 text-indigo-800 dark:text-indigo-300 border-indigo-200 dark:border-indigo-800">
                                EN TRÁNSITO
                              </span>
                            )}
                          </td>
                          <td className="py-3 px-4 text-right">
                            {isScheduled ? (
                              <div className="inline-flex items-center gap-1.5">
                                <button
                                  type="button"
                                  onClick={() => handleSendDraftOrder(o)}
                                  className="px-2.5 py-1.5 rounded-lg font-bold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer"
                                >
                                  ✓ Realizar Pedido
                                </button>
                                <button
                                  type="button"
                                  onClick={() => openScheduleModal(o)}
                                  className="px-2.5 py-1.5 rounded-lg font-bold bg-amber-50 hover:bg-amber-100 dark:bg-amber-950/60 dark:hover:bg-amber-900/70 text-amber-800 dark:text-amber-200 border border-amber-200 dark:border-amber-800 cursor-pointer"
                                  title="Cambiar fecha programada"
                                >
                                  📅
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleEditDraft(o)}
                                  className="px-2.5 py-1.5 rounded-lg font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 border border-slate-200 dark:border-slate-700 cursor-pointer"
                                  title="Editar productos"
                                >
                                  ✏️
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleUnscheduleOrder(o)}
                                  className="px-2.5 py-1.5 rounded-lg font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-600 dark:text-slate-300 border border-slate-200 dark:border-slate-700 cursor-pointer"
                                  title="Devolver a Borrador"
                                >
                                  ↩
                                </button>
                              </div>
                            ) : (
                              <div className="inline-flex items-center gap-1.5">
                                <button
                                  type="button"
                                  onClick={() => handleReceiveOrder(o)}
                                  className="px-3 py-1.5 rounded-lg font-bold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer"
                                >
                                  {o.status === "PARCIAL" ? "✓ Recibir resto" : "✓ Recibir"}
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleCancelOrder(o)}
                                  className="px-2.5 py-1.5 rounded-lg font-bold bg-rose-50 hover:bg-rose-100 dark:bg-rose-950/60 dark:hover:bg-rose-900/70 text-rose-700 dark:text-rose-300 border border-rose-200 dark:border-rose-800 cursor-pointer"
                                  title="Cancelar pedido"
                                >
                                  ✕
                                </button>
                              </div>
                            )}
                          </td>
                        </tr>
                      );
                    })
                  )}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      ) : (
        /* SUB-PESTAÑA 4: HISTORIAL DE PEDIDOS (RECIBIDOS / CANCELADOS) */
        <div className="flex-1 min-h-0 overflow-y-auto p-5">
          <div className="max-w-6xl mx-auto bg-white dark:bg-slate-900 rounded-2xl border border-slate-200 dark:border-slate-800 shadow-xs overflow-hidden">
            <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800">
              <h2 className="text-base font-extrabold text-slate-900 dark:text-white">
                Historial de Pedidos Cerrados
              </h2>
              <p className="text-xs text-slate-500 mt-0.5">
                Registro histórico de pedidos ya <strong>recibidos en inventario</strong> o <strong>cancelados</strong>.
              </p>
            </div>
            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse text-xs">
                <thead className="bg-slate-50 dark:bg-slate-950 border-b border-slate-200 dark:border-slate-800 text-slate-500 uppercase font-bold">
                  <tr>
                    <th className="py-3 px-4">Folio</th>
                    <th className="py-3 px-4">Fecha</th>
                    <th className="py-3 px-4">Proveedor</th>
                    <th className="py-3 px-4">Bodega</th>
                    <th className="py-3 px-4 text-right">Unidades</th>
                    <th className="py-3 px-4 text-right">Presupuesto</th>
                    <th className="py-3 px-4 text-center">Estado</th>
                    <th className="py-3 px-4 text-right">Acciones</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                  {historyOrders.length === 0 ? (
                    <tr>
                      <td colSpan={8} className="py-12 text-center text-slate-400">
                        Aún no has realizado pedidos a proveedores.
                      </td>
                    </tr>
                  ) : (
                    historyOrders.map((o) => (
                      <tr key={o.id} className="hover:bg-slate-50 dark:hover:bg-slate-800/50">
                        <td className="py-3 px-4 font-mono font-bold text-slate-900 dark:text-white">
                          {o.folio}
                        </td>
                        <td className="py-3 px-4 text-slate-500">{o.createdAt}</td>
                        <td className="py-3 px-4 font-bold text-slate-800 dark:text-slate-200">
                          {o.supplierName}
                        </td>
                        <td className="py-3 px-4 text-slate-500">
                          {o.warehouseName || "Todas las bodegas"}
                        </td>
                        <td className="py-3 px-4 text-right font-mono tabular-nums font-bold">
                          {o.totalUnits} und
                        </td>
                        <td className="py-3 px-4 text-right font-mono tabular-nums font-extrabold text-slate-900 dark:text-white">
                          {formatCents(o.totalEstimatedCents)}
                        </td>
                        <td className="py-3 px-4 text-center">
                          <span
                            className={`px-2.5 py-1 rounded-full font-bold border ${
                              o.status === "RECIBIDO"
                                ? "bg-emerald-100 dark:bg-emerald-950/70 text-emerald-800 dark:text-emerald-300 border-emerald-200 dark:border-emerald-800"
                                : o.status === "CANCELADO"
                                ? "bg-rose-100 dark:bg-rose-950/70 text-rose-700 dark:text-rose-300 border-rose-200 dark:border-rose-800"
                                : "bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-300 border-amber-200 dark:border-amber-800"
                            }`}
                          >
                            {o.status}
                          </span>
                        </td>
                        <td className="py-3 px-4 text-right">
                          {o.status !== "RECIBIDO" && o.status !== "CANCELADO" && (
                            <button
                              type="button"
                              onClick={() => handleReceiveOrder(o)}
                              className="px-3 py-1.5 rounded-lg font-bold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer"
                            >
                              ✓ Recibir
                            </button>
                          )}
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* MODAL DE RECEPCIÓN VERIFICADA ÍTEM POR ÍTEM (SOLO RECEPCIÓN, SIN TOCAR STOCK) */}
      <ReceivePurchaseOrderModal
        order={receivingOrder}
        catalogItems={items}
        onClose={() => setReceivingOrder(null)}
        onReceived={(updated) => {
          setOrders((prev) => prev.map((o) => (o.id === updated.id ? updated : o)));
          showToast(
            updated.status === "PARCIAL"
              ? `📦 Recepción parcial guardada para ${updated.folio} (sin modificar stock).`
              : `✓ Recepción de ${updated.folio} confirmada (sin modificar stock).`
          );
          loadProjection();
        }}
      />

      {/* MODAL DE DETALLE DE PRODUCTO CON GRÁFICO Y CADUCIDAD PROPIA */}
      <ProductProjectionDetailModal
        item={detailItem}
        warehouseId={selectedWarehouseId}
        coverageDays={coverageDays}
        bufferPct={AUTO_BUFFER_PCT}
        inCartUnits={detailItem ? cart[detailItem.sku]?.orderedUnits : undefined}
        onClose={() => setDetailItem(null)}
        onAddToCart={(it, units) => addOrUpdateCart(it, units)}
        onShelfLifeDaysSaved={(sku, days) => {
          setItems((prev) =>
            prev.map((row) => (row.sku === sku ? { ...row, shelfLifeDays: days } : row))
          );
          setDetailItem((prev) => (prev && prev.sku === sku ? { ...prev, shelfLifeDays: days } : prev));
          showToast(
            days
              ? `⏳ Duración (${days === 30 ? "1 mes" : `${days} días`}) guardada para este producto.`
              : "Límite de caducidad eliminado para este producto."
          );
          loadProjection();
        }}
      />

      {/* MODAL ESTÁNDAR PARA AGREGAR PRODUCTO COMÚN (NO CATALOGADO) */}
      <ModalRoot
        isOpen={commonModalOpen}
        onClose={() => setCommonModalOpen(false)}
        maxWidth="md"
      >
        <ModalHeader
          icon="📝"
          title="Agregar Producto Común al Pedido"
          subtitle="Registra un producto que aún no existe en el catálogo para incluirlo en este pedido."
          onClose={() => setCommonModalOpen(false)}
        />
        <ModalBody className="space-y-3.5">
          <div className="space-y-1">
            <label className="text-xs font-bold text-slate-700 dark:text-slate-200 block">
              Nombre del producto *
            </label>
            <input
              type="text"
              autoFocus
              value={commonName}
              onChange={(e) => setCommonName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && commonName.trim()) {
                  e.preventDefault();
                  handleAddCommonItem();
                }
              }}
              placeholder="Ej. Gaseosa Manzana 3L (Nuevo)"
              className="w-full px-3.5 py-2 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-sm font-semibold text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-emerald-500"
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <label className="text-xs font-bold text-slate-700 dark:text-slate-200 block">
                Cantidad a pedir *
              </label>
              <input
                type="number"
                min={1}
                step={1}
                value={commonQty}
                onChange={(e) => setCommonQty(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && commonName.trim()) {
                    e.preventDefault();
                    handleAddCommonItem();
                  }
                }}
                className="w-full px-3.5 py-2 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-right font-mono tabular-nums text-sm font-bold text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-emerald-500"
              />
            </div>

            <div className="space-y-1">
              <label className="text-xs font-bold text-slate-700 dark:text-slate-200 block">
                Costo unitario estimado (opcional)
              </label>
              <input
                type="number"
                min={0}
                step="0.01"
                value={commonCost}
                onChange={(e) => setCommonCost(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && commonName.trim()) {
                    e.preventDefault();
                    handleAddCommonItem();
                  }
                }}
                placeholder="0.00"
                className="w-full px-3.5 py-2 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-right font-mono tabular-nums text-sm font-bold text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-emerald-500"
              />
            </div>
          </div>
        </ModalBody>
        <ModalFooter>
          <button
            type="button"
            onClick={() => setCommonModalOpen(false)}
            className="px-4 py-2 rounded-xl text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer"
          >
            Cancelar
          </button>
          <button
            type="button"
            onClick={handleAddCommonItem}
            disabled={!commonName.trim()}
            className="px-4 py-2 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer disabled:opacity-40"
          >
            + Agregar al Pedido
          </button>
        </ModalFooter>
      </ModalRoot>

      {/* MODAL ESTÁNDAR PARA REALIZAR O PROGRAMAR FECHA DEL PEDIDO */}
      <ModalRoot
        isOpen={realizeTarget !== null}
        onClose={() => setRealizeTarget(null)}
        maxWidth="md"
      >
        <ModalHeader
          icon="📅"
          title={
            realizeTarget?.kind === "draft"
              ? realizeTarget.order.status === "PROGRAMADO"
                ? `Reprogramar Pedido ${realizeTarget.order.folio}`
                : `Realizar Pedido ${realizeTarget.order.folio}`
              : "Realizar Pedido"
          }
          subtitle={
            realizeTarget?.kind === "draft"
              ? `${realizeTarget.order.supplierName} · ${realizeTarget.order.totalUnits} und · ${formatCents(realizeTarget.order.totalEstimatedCents)}`
              : realizeTarget?.kind === "cart"
              ? `${realizeTarget.supplier?.name || "Proveedor General"} · ${cartSummary.totalUnits} und · ${formatCents(cartSummary.totalCostCents)}`
              : undefined
          }
          onClose={() => setRealizeTarget(null)}
        />
        <ModalBody className="space-y-4">
          <p className="text-xs text-slate-600 dark:text-slate-300">
            Elige una fecha para <strong>programar el pedido</strong> en <strong>⏳ En Espera</strong>, o déjalo sin fecha / en <strong>Hoy</strong> para realizarlo de inmediato.
          </p>

          <div className="space-y-2">
            <div className="text-[0.7rem] font-bold uppercase tracking-wide text-slate-400">
              Accesos rápidos
            </div>
            <div className="flex flex-wrap gap-1.5">
              {[
                { label: "Hoy", offset: 0 },
                { label: "Mañana", offset: 1 },
                { label: "En 3 días", offset: 3 },
                { label: "En 1 semana", offset: 7 },
              ].map((preset) => {
                const targetYmd = getLocalYmd(preset.offset);
                const active = scheduleDateInput === targetYmd;
                return (
                  <button
                    key={preset.offset}
                    type="button"
                    onClick={() => setScheduleDateInput(targetYmd)}
                    className={`px-3 py-1.5 rounded-xl text-xs font-bold border cursor-pointer transition ${
                      active
                        ? "bg-emerald-600 border-emerald-600 text-white"
                        : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:border-emerald-400"
                    }`}
                  >
                    {preset.label}
                  </button>
                );
              })}
              {scheduleDateInput && (
                <button
                  type="button"
                  onClick={() => setScheduleDateInput("")}
                  className="px-2.5 py-1.5 rounded-xl text-xs font-bold text-slate-500 hover:text-rose-600 cursor-pointer"
                >
                  Limpiar
                </button>
              )}
            </div>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-bold text-slate-700 dark:text-slate-200 block">
              Fecha para realizar el pedido (opcional):
            </label>
            <input
              type="date"
              value={scheduleDateInput}
              onChange={(e) => setScheduleDateInput(e.target.value)}
              className="w-full px-3.5 py-2.5 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-sm font-mono font-bold text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-emerald-500"
            />
          </div>
        </ModalBody>
        <ModalFooter>
          <button
            type="button"
            onClick={() => setRealizeTarget(null)}
            className="px-4 py-2 rounded-xl text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer"
          >
            Cancelar
          </button>
          <button
            type="button"
            onClick={handleConfirmRealizeOrSchedule}
            disabled={schedulingOrder || savingOrder}
            className="px-4 py-2 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer disabled:opacity-40"
          >
            {schedulingOrder || savingOrder
              ? "Procesando…"
              : scheduleDateInput && scheduleDateInput > getLocalYmd(0)
              ? "📅 Programar Pedido"
              : "✓ Realizar Ahora"}
          </button>
        </ModalFooter>
      </ModalRoot>

      {/* MODAL ESTÁNDAR DE SELECCIÓN DE PROVEEDOR CUANDO HAY MÚLTIPLES PROVEEDORES */}
      <ModalRoot
        isOpen={supplierPickerTarget !== null}
        onClose={() => setSupplierPickerTarget(null)}
        maxWidth="md"
      >
        <ModalHeader
          icon="🏷️"
          title="Seleccionar Proveedor del Pedido"
          subtitle="Los productos de este pedido están asociados a múltiples proveedores. Elige a cuál deseas asignarlo."
          onClose={() => setSupplierPickerTarget(null)}
        />
        <ModalBody className="space-y-3">
          <div className="space-y-2">
            {cartCandidateSuppliers.map((sup) => {
              const isSelected = modalSupplierId === sup.id;
              return (
                <button
                  key={sup.id}
                  type="button"
                  onClick={() => setModalSupplierId(sup.id)}
                  className={`w-full text-left px-4 py-3 rounded-xl border transition cursor-pointer flex items-center justify-between ${
                    isSelected
                      ? "bg-emerald-50 dark:bg-emerald-950/60 border-emerald-500 text-emerald-900 dark:text-emerald-100"
                      : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:border-emerald-400"
                  }`}
                >
                  <div>
                    <div className="font-bold text-sm">{sup.name}</div>
                    {sup.nit && <div className="text-xs font-mono text-slate-400">NIT: {sup.nit}</div>}
                  </div>
                  <span
                    className={`w-4 h-4 rounded-full border-2 flex items-center justify-center ${
                      isSelected ? "border-emerald-600 bg-emerald-600" : "border-slate-300 dark:border-slate-600"
                    }`}
                  >
                    {isSelected && <span className="w-1.5 h-1.5 rounded-full bg-white" />}
                  </span>
                </button>
              );
            })}
          </div>
        </ModalBody>
        <ModalFooter>
          <button
            type="button"
            onClick={() => setSupplierPickerTarget(null)}
            className="px-4 py-2 rounded-xl text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer"
          >
            Cancelar
          </button>
          <button
            type="button"
            onClick={handleConfirmModalSupplier}
            disabled={!modalSupplierId || savingOrder}
            className="px-4 py-2 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer disabled:opacity-40"
          >
            {supplierPickerTarget === "BORRADOR" ? "Guardar Pedido" : "Realizar Pedido"}
          </button>
        </ModalFooter>
      </ModalRoot>
    </div>
  );
}
