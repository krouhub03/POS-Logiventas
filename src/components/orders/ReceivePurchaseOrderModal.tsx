import { useEffect, useMemo, useState } from "react";
import { api } from "../../services/api";
import { formatCents, toCents } from "../../lib/money";
import { ModalRoot, ModalHeader, ModalBody, ModalFooter } from "../ui/modal";
import type {
  ProjectionItem,
  PurchaseOrder,
  ReceiveOrderItemInput,
} from "../../types";

interface ReceivePurchaseOrderModalProps {
  order: PurchaseOrder | null;
  catalogItems: ProjectionItem[];
  onClose: () => void;
  onReceived: (updated: PurchaseOrder) => void;
}

interface ReceiveRow {
  key: string;
  orderItemId: number | null;
  productId: number | null;
  erpProductId: string | null;
  sku: string;
  name: string;
  orderedUnits: number;
  prevReceivedUnits: number;
  receivedNow: number;
  unitCostCents: number;
  isExtra: boolean;
  isCommon: boolean;
}

function normalizeText(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}

export function ReceivePurchaseOrderModal({
  order,
  catalogItems,
  onClose,
  onReceived,
}: ReceivePurchaseOrderModalProps) {
  const [rows, setRows] = useState<ReceiveRow[]>([]);
  const [extraSearch, setExtraSearch] = useState<string>("");
  const [showCommonForm, setShowCommonForm] = useState<boolean>(false);
  const [commonName, setCommonName] = useState<string>("");
  const [commonQty, setCommonQty] = useState<string>("1");
  const [commonCost, setCommonCost] = useState<string>("");
  const [closeMode, setCloseMode] = useState<"close" | "partial">("close");
  const [submitting, setSubmitting] = useState<boolean>(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!order) {
      setRows([]);
      return;
    }
    const initialRows: ReceiveRow[] = order.items.map((it) => {
      const pending = Math.max(0, Math.round((it.orderedUnits - it.receivedUnits) * 100) / 100);
      return {
        key: `oi-${it.id}`,
        orderItemId: it.id,
        productId: it.productId,
        erpProductId: it.erpProductId,
        sku: it.sku,
        name: it.name,
        orderedUnits: it.orderedUnits,
        prevReceivedUnits: it.receivedUnits,
        receivedNow: pending,
        unitCostCents: it.unitCostCents,
        isExtra: it.orderedUnits <= 0,
        isCommon: it.sku.startsWith("COMUN-"),
      };
    });
    setRows(initialRows);
    setExtraSearch("");
    setShowCommonForm(false);
    setCommonName("");
    setCommonQty("1");
    setCommonCost("");
    setCloseMode("close");
    setErrorMsg(null);
  }, [order]);

  const indexedCatalog = useMemo(
    () =>
      catalogItems.map((it) => ({
        item: it,
        haystack: normalizeText(`${it.name} ${it.sku} ${it.barcode || ""}`),
        normSku: normalizeText(it.sku),
        normBarcode: it.barcode ? normalizeText(it.barcode) : "",
      })),
    [catalogItems]
  );

  const extraMatches = useMemo(() => {
    const q = normalizeText(extraSearch.trim());
    if (!q) return [];
    const out: ProjectionItem[] = [];
    for (const entry of indexedCatalog) {
      if (entry.haystack.includes(q)) {
        out.push(entry.item);
        if (out.length >= 6) break;
      }
    }
    return out;
  }, [extraSearch, indexedCatalog]);

  const summary = useMemo(() => {
    let totalOrdered = 0;
    let totalVerifiedNow = 0;
    let totalMissing = 0;
    let totalVerifiedCostCents = 0;

    for (const r of rows) {
      const pendingBefore = Math.max(0, r.orderedUnits - r.prevReceivedUnits);
      totalOrdered += pendingBefore;
      totalVerifiedNow += r.receivedNow;
      if (!r.isExtra && r.receivedNow < pendingBefore) {
        totalMissing += pendingBefore - r.receivedNow;
      }
      totalVerifiedCostCents += Math.round(r.receivedNow * r.unitCostCents);
    }

    return {
      totalOrdered: Math.round(totalOrdered * 100) / 100,
      totalVerifiedNow: Math.round(totalVerifiedNow * 100) / 100,
      totalMissing: Math.round(totalMissing * 100) / 100,
      totalVerifiedCostCents,
    };
  }, [rows]);

  const updateRowQty = (key: string, nextVal: number) => {
    const safe = Math.max(0, Math.floor(Number.isFinite(nextVal) ? nextVal : 0));
    setRows((prev) => prev.map((r) => (r.key === key ? { ...r, receivedNow: safe } : r)));
  };

  const removeExtraRow = (key: string) => {
    setRows((prev) => prev.filter((r) => r.key !== key));
  };

  const handleMarkAll = () => {
    setRows((prev) =>
      prev.map((r) => {
        if (r.isExtra) return r;
        const pending = Math.max(0, r.orderedUnits - r.prevReceivedUnits);
        return { ...r, receivedNow: pending };
      })
    );
  };

  const handleResetAllZero = () => {
    setRows((prev) => prev.map((r) => ({ ...r, receivedNow: 0 })));
  };

  const handleAddCatalogExtra = (prod: ProjectionItem) => {
    setRows((prev) => {
      const existingIdx = prev.findIndex((r) => r.sku === prod.sku);
      if (existingIdx >= 0) {
        return prev.map((r, idx) =>
          idx === existingIdx ? { ...r, receivedNow: r.receivedNow + 1 } : r
        );
      }
      return [
        ...prev,
        {
          key: `extra-${prod.sku}-${Date.now()}`,
          orderItemId: null,
          productId: prod.localProductId,
          erpProductId: prod.erpProductId,
          sku: prod.sku,
          name: prod.name,
          orderedUnits: 0,
          prevReceivedUnits: 0,
          receivedNow: 1,
          unitCostCents: prod.costCents,
          isExtra: true,
          isCommon: false,
        },
      ];
    });
    setExtraSearch("");
  };

  const handleExtraSearchKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    const q = normalizeText(extraSearch.trim());
    if (!q) return;

    const exact = indexedCatalog.find(
      (entry) => entry.normBarcode === q || entry.normSku === q
    );
    if (exact) {
      handleAddCatalogExtra(exact.item);
      return;
    }
    if (extraMatches.length === 1) {
      handleAddCatalogExtra(extraMatches[0]);
      return;
    }
    if (extraMatches.length === 0) {
      setCommonName(extraSearch.trim());
      setCommonQty("1");
      setCommonCost("");
      setShowCommonForm(true);
    }
  };

  const handleAddCommonExtra = () => {
    const trimmed = commonName.trim();
    if (!trimmed) return;
    const qty = Math.max(1, Math.floor(Number(commonQty) || 1));
    const costCents = Math.max(0, toCents(commonCost.trim() || "0"));
    const sku = `COMUN-EXTRA-${Date.now()}`;
    setRows((prev) => [
      ...prev,
      {
        key: `extra-common-${Date.now()}`,
        orderItemId: null,
        productId: null,
        erpProductId: null,
        sku,
        name: trimmed,
        orderedUnits: 0,
        prevReceivedUnits: 0,
        receivedNow: qty,
        unitCostCents: costCents,
        isExtra: true,
        isCommon: true,
      },
    ]);
    setCommonName("");
    setCommonQty("1");
    setCommonCost("");
    setShowCommonForm(false);
    setExtraSearch("");
  };

  const handleConfirmReceive = async () => {
    if (!order) return;
    setSubmitting(true);
    setErrorMsg(null);
    try {
      const payloadItems: ReceiveOrderItemInput[] = rows
        .filter((r) => r.orderItemId !== null || r.receivedNow > 0)
        .map((r) => ({
          orderItemId: r.orderItemId,
          productId: r.productId,
          erpProductId: r.erpProductId,
          sku: r.sku,
          name: r.name,
          receivedUnits: r.receivedNow,
          unitCostCents: r.unitCostCents,
        }));

      const shouldClose = summary.totalMissing <= 0 || closeMode === "close";

      const updated = await api.orders.receive({
        orderId: order.id,
        items: payloadItems,
        closeOrder: shouldClose,
      });

      onReceived(updated);
      onClose();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  if (!order) return null;

  return (
    <ModalRoot isOpen={Boolean(order)} onClose={onClose} maxWidth="3xl">
      <ModalHeader
        icon={
          <span className="w-9 h-9 rounded-xl bg-emerald-600 text-white flex items-center justify-center text-base shadow-xs">
            📦
          </span>
        }
        title={`Recepción de Mercancía · ${order.folio}`}
        subtitle={`${order.supplierName} · ${order.warehouseName || "Todas las bodegas"} · ${rows.length} referencia(s)`}
        onClose={onClose}
      />

      <ModalBody className="space-y-3.5">
        {/* 1. Resumen KPI y acciones rápidas */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="px-3 py-1 rounded-full text-xs font-bold bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-200 border border-slate-200 dark:border-slate-700">
              Pendiente: {summary.totalOrdered} und
            </span>
            <span className="px-3 py-1 rounded-full text-xs font-bold bg-emerald-100 dark:bg-emerald-950/70 text-emerald-800 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800">
              Verificado: {summary.totalVerifiedNow} und
            </span>
            {summary.totalMissing > 0 && (
              <span className="px-3 py-1 rounded-full text-xs font-bold bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-200 border border-amber-200 dark:border-amber-800">
                Faltantes: {summary.totalMissing} und
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={handleMarkAll}
              className="px-2.5 py-1.5 rounded-lg text-xs font-bold bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer transition"
            >
              ✓ Marcar todo
            </button>
            <button
              type="button"
              onClick={handleResetAllZero}
              className="px-2.5 py-1.5 rounded-lg text-xs font-bold bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer transition"
            >
              ↺ Poner en 0
            </button>
          </div>
        </div>

        {/* 2. Barra para escanear/buscar producto extra o agregar extra común */}
        <div className="space-y-2">
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative flex-1 min-w-[220px]">
              <input
                type="text"
                value={extraSearch}
                onChange={(e) => setExtraSearch(e.target.value)}
                onKeyDown={handleExtraSearchKeyDown}
                placeholder="🔍 Escanear código de barras o buscar producto adicional que llegó..."
                className="w-full px-3.5 py-2 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-700 text-xs font-medium text-slate-800 dark:text-slate-100 focus:outline-none focus:border-emerald-500"
              />
              {extraSearch.trim().length > 0 && (
                <div className="absolute left-0 right-0 top-full mt-1 z-20 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 shadow-lg overflow-hidden">
                  {extraMatches.length > 0 ? (
                    extraMatches.map((prod) => (
                      <button
                        key={prod.sku}
                        type="button"
                        onClick={() => handleAddCatalogExtra(prod)}
                        className="w-full text-left px-3 py-2 text-xs hover:bg-emerald-50 dark:hover:bg-emerald-950/50 flex items-center justify-between gap-2 border-b last:border-b-0 border-slate-100 dark:border-slate-800 cursor-pointer"
                      >
                        <div className="min-w-0">
                          <div className="font-bold text-slate-800 dark:text-slate-100 truncate">
                            {prod.name}
                          </div>
                          <div className="text-[0.68rem] font-mono text-slate-400">
                            {prod.sku} · {formatCents(prod.costCents)}
                          </div>
                        </div>
                        <span className="px-2 py-0.5 rounded-md bg-indigo-50 dark:bg-indigo-950 text-indigo-700 dark:text-indigo-300 font-bold text-[0.68rem] shrink-0">
                          + Agregar
                        </span>
                      </button>
                    ))
                  ) : (
                    <button
                      type="button"
                      onClick={() => {
                        setCommonName(extraSearch.trim());
                        setCommonQty("1");
                        setCommonCost("");
                        setShowCommonForm(true);
                      }}
                      className="w-full text-left px-3 py-2.5 text-xs font-bold text-indigo-700 dark:text-indigo-300 hover:bg-indigo-50 dark:hover:bg-indigo-950/50 cursor-pointer"
                    >
                      + Agregar &ldquo;{extraSearch.trim()}&rdquo; como extra común
                    </button>
                  )}
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={() => {
                setCommonName(extraSearch.trim());
                setShowCommonForm((v) => !v);
              }}
              className="px-3.5 py-2 rounded-xl text-xs font-bold bg-indigo-600 hover:bg-indigo-500 text-white cursor-pointer transition shrink-0"
            >
              + Extra común
            </button>
          </div>

          {/* Formulario compacto inline para Extra Común */}
          {showCommonForm && (
            <div className="rounded-xl bg-indigo-50/70 dark:bg-indigo-950/30 border border-indigo-200 dark:border-indigo-800 p-3 flex flex-wrap items-end gap-2">
              <div className="flex-1 min-w-[180px]">
                <label className="block text-[0.68rem] font-bold text-indigo-900 dark:text-indigo-200 mb-1">
                  Nombre del producto extra común *
                </label>
                <input
                  type="text"
                  autoFocus
                  value={commonName}
                  onChange={(e) => setCommonName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && commonName.trim()) {
                      e.preventDefault();
                      handleAddCommonExtra();
                    }
                  }}
                  placeholder="Ej. Bebida nueva sin registrar"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-white dark:bg-slate-900 border border-indigo-200 dark:border-indigo-800 text-xs font-semibold text-slate-900 dark:text-white"
                />
              </div>
              <div className="w-24">
                <label className="block text-[0.68rem] font-bold text-indigo-900 dark:text-indigo-200 mb-1">
                  Recibido *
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
                      handleAddCommonExtra();
                    }
                  }}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-white dark:bg-slate-900 border border-indigo-200 dark:border-indigo-800 text-right font-mono text-xs font-bold text-slate-900 dark:text-white"
                />
              </div>
              <div className="w-28">
                <label className="block text-[0.68rem] font-bold text-indigo-900 dark:text-indigo-200 mb-1">
                  Costo c/u (opc.)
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
                      handleAddCommonExtra();
                    }
                  }}
                  placeholder="0.00"
                  className="w-full px-2.5 py-1.5 rounded-lg bg-white dark:bg-slate-900 border border-indigo-200 dark:border-indigo-800 text-right font-mono text-xs font-bold text-slate-900 dark:text-white"
                />
              </div>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={handleAddCommonExtra}
                  disabled={!commonName.trim()}
                  className="px-3 py-1.5 rounded-lg text-xs font-bold bg-indigo-600 hover:bg-indigo-500 text-white cursor-pointer disabled:opacity-40"
                >
                  Agregar
                </button>
                <button
                  type="button"
                  onClick={() => setShowCommonForm(false)}
                  className="px-2.5 py-1.5 rounded-lg text-xs font-bold bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 cursor-pointer"
                >
                  ✕
                </button>
              </div>
            </div>
          )}
        </div>

        {/* 3. Tabla de verificación ítem por ítem */}
        <div className="rounded-2xl border border-slate-200 dark:border-slate-800 overflow-hidden bg-white dark:bg-slate-950/50">
          <div className="max-h-[300px] overflow-y-auto">
            <table className="w-full text-left border-collapse text-xs">
              <thead className="sticky top-0 z-10 bg-slate-50 dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 text-[0.68rem] uppercase font-bold text-slate-500">
                <tr>
                  <th className="py-2.5 px-3.5">Producto</th>
                  <th className="py-2.5 px-3 text-center">Pedido</th>
                  <th className="py-2.5 px-3 text-center">Recibido (Real)</th>
                  <th className="py-2.5 px-3.5 text-right">Estado</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                {rows.map((r) => {
                  const pending = Math.max(0, r.orderedUnits - r.prevReceivedUnits);
                  const diff = r.receivedNow - pending;
                  const rowTint = r.isExtra
                    ? "bg-indigo-50/40 dark:bg-indigo-950/20"
                    : r.receivedNow === 0 && pending > 0
                    ? "bg-rose-50/50 dark:bg-rose-950/20"
                    : diff < 0
                    ? "bg-amber-50/50 dark:bg-amber-950/20"
                    : "";

                  return (
                    <tr key={r.key} className={rowTint}>
                      <td className="py-2.5 px-3.5">
                        <div className="font-bold text-slate-900 dark:text-white flex items-center gap-1.5 flex-wrap">
                          <span>{r.name}</span>
                          {r.isExtra && (
                            <span className="px-1.5 py-0.5 rounded-md text-[0.62rem] font-bold bg-indigo-100 dark:bg-indigo-950 text-indigo-700 dark:text-indigo-300">
                              {r.isCommon ? "Extra común" : "Extra"}
                            </span>
                          )}
                          {!r.isExtra && r.isCommon && (
                            <span className="px-1.5 py-0.5 rounded-md text-[0.62rem] font-bold bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300">
                              Común
                            </span>
                          )}
                        </div>
                        <div className="text-[0.68rem] font-mono text-slate-400">
                          {r.sku} · {formatCents(r.unitCostCents)} c/u
                          {r.prevReceivedUnits > 0 ? ` · Ya recibido: ${r.prevReceivedUnits}` : ""}
                        </div>
                      </td>

                      <td className="py-2.5 px-3 text-center font-mono tabular-nums font-bold text-slate-700 dark:text-slate-300">
                        {pending}
                      </td>

                      <td className="py-2.5 px-3 text-center">
                        <div className="inline-flex items-center rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 overflow-hidden">
                          <button
                            type="button"
                            onClick={() => updateRowQty(r.key, r.receivedNow - 1)}
                            className="px-2 py-1 text-xs font-bold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                          >
                            −
                          </button>
                          <input
                            type="number"
                            min={0}
                            step={1}
                            value={r.receivedNow}
                            onChange={(e) => updateRowQty(r.key, Number(e.target.value))}
                            className="w-12 py-1 text-center font-mono tabular-nums text-xs font-extrabold text-slate-900 dark:text-white bg-transparent focus:outline-none"
                          />
                          <button
                            type="button"
                            onClick={() => updateRowQty(r.key, r.receivedNow + 1)}
                            className="px-2 py-1 text-xs font-bold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                          >
                            +
                          </button>
                        </div>
                      </td>

                      <td className="py-2.5 px-3.5 text-right">
                        <div className="inline-flex items-center gap-1.5">
                          {r.isExtra ? (
                            <span className="px-2.5 py-1 rounded-full text-[0.68rem] font-bold bg-indigo-100 dark:bg-indigo-950/70 text-indigo-700 dark:text-indigo-300">
                              + Extra
                            </span>
                          ) : r.receivedNow === 0 && pending > 0 ? (
                            <span className="px-2.5 py-1 rounded-full text-[0.68rem] font-bold bg-rose-100 dark:bg-rose-950/70 text-rose-700 dark:text-rose-300">
                              ✕ No llegó
                            </span>
                          ) : diff < 0 ? (
                            <span className="px-2.5 py-1 rounded-full text-[0.68rem] font-bold bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-200">
                              ⚠ Faltan {Math.abs(diff)}
                            </span>
                          ) : diff > 0 ? (
                            <span className="px-2.5 py-1 rounded-full text-[0.68rem] font-bold bg-indigo-100 dark:bg-indigo-950/70 text-indigo-700 dark:text-indigo-300">
                              +{diff} extra
                            </span>
                          ) : (
                            <span className="px-2.5 py-1 rounded-full text-[0.68rem] font-bold bg-emerald-100 dark:bg-emerald-950/70 text-emerald-700 dark:text-emerald-300">
                              ✓ Completo
                            </span>
                          )}

                          {r.orderItemId === null && (
                            <button
                              type="button"
                              onClick={() => removeExtraRow(r.key)}
                              className="text-slate-400 hover:text-rose-600 font-bold text-xs px-1 cursor-pointer"
                              title="Quitar extra"
                            >
                              ✕
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>

        {/* 4. Aviso de solo recepción (sin tocar stock) + control de faltantes */}
        <div className="rounded-xl bg-slate-50 dark:bg-slate-900/70 border border-slate-200 dark:border-slate-800 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
            <span className="text-base">📋</span>
            <div>
              <div className="font-bold text-slate-800 dark:text-slate-100">
                Solo registro de recepción (no modifica el stock)
              </div>
              <div className="text-[0.68rem] text-slate-500 dark:text-slate-400">
                Se guardan las cantidades reales recibidas y extras sin alterar el inventario actual.
              </div>
            </div>
          </div>

          {summary.totalMissing > 0 && (
            <div className="inline-flex items-center bg-white dark:bg-slate-950 p-1 rounded-xl border border-slate-200 dark:border-slate-700">
              <button
                type="button"
                onClick={() => setCloseMode("close")}
                className={`px-2.5 py-1 rounded-lg text-xs font-bold cursor-pointer transition ${
                  closeMode === "close"
                    ? "bg-slate-900 dark:bg-emerald-600 text-white"
                    : "text-slate-600 dark:text-slate-300"
                }`}
              >
                Cerrar con faltantes
              </button>
              <button
                type="button"
                onClick={() => setCloseMode("partial")}
                className={`px-2.5 py-1 rounded-lg text-xs font-bold cursor-pointer transition ${
                  closeMode === "partial"
                    ? "bg-slate-900 dark:bg-emerald-600 text-white"
                    : "text-slate-600 dark:text-slate-300"
                }`}
              >
                Dejar parcial abierto
              </button>
            </div>
          )}
        </div>

        {errorMsg && (
          <div className="rounded-xl bg-rose-50 dark:bg-rose-950/60 border border-rose-200 dark:border-rose-800 px-3 py-2 text-xs font-semibold text-rose-700 dark:text-rose-200">
            {errorMsg}
          </div>
        )}
      </ModalBody>

      <ModalFooter className="justify-between flex-wrap gap-2">
        <div className="text-sm font-bold text-slate-700 dark:text-slate-200">
          Total verificado:{" "}
          <span className="font-mono tabular-nums font-black text-emerald-700 dark:text-emerald-400">
            {formatCents(summary.totalVerifiedCostCents)}
          </span>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer"
          >
            Cancelar
          </button>
          <button
            type="button"
            onClick={handleConfirmReceive}
            disabled={submitting}
            className="px-4 py-2 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer disabled:opacity-40 transition"
          >
            {submitting ? "Guardando…" : "✓ Confirmar Recepción"}
          </button>
        </div>
      </ModalFooter>
    </ModalRoot>
  );
}
