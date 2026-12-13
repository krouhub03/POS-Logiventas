import { useState, useEffect } from "react";
import { formatCents } from "../lib/money";
import { api } from "../services/api";
import { useModals } from "../contexts/ModalContext";
import type { SaleReceipt, SaleReturnDto } from "../types";

interface SaleReturnModalProps {
  sale: SaleReceipt | null;
  isOpen: boolean;
  currentUserId?: number;
  onClose: () => void;
  onSuccess: (result: SaleReturnDto) => void;
}

interface ReturnLineState {
  saleItemId: number;
  description: string;
  originalQty: number;
  alreadyReturnedQty: number;
  availableQty: number;
  unitPriceCents: number;
  origDiscountCents: number;
  origTaxCents: number;
  origTotalCents: number;
  quantityToReturn: number;
  disposition: "restock" | "merma";
}

function buildInitialLines(sale: SaleReceipt | null): ReturnLineState[] {
  if (!sale) return [];
  return sale.items
    .map((it) => {
      const alreadyReturned = it.returnedQuantity || 0;
      const available = Math.max(0, it.quantity - alreadyReturned);
      return {
        saleItemId: it.id,
        description: it.description,
        originalQty: it.quantity,
        alreadyReturnedQty: alreadyReturned,
        availableQty: available,
        unitPriceCents: it.unitPriceCents,
        origDiscountCents: it.discountCents || 0,
        origTaxCents: it.taxCents || 0,
        origTotalCents: it.totalCents,
        quantityToReturn: 0,
        disposition: "restock" as const,
      };
    })
    .filter((l) => l.availableQty > 0);
}

function resolveDefaultRefundMethod(sale: SaleReceipt | null): "cash" | "credit_balance" | "transfer" {
  if (!sale?.customerId) return "cash";
  const hasCreditPayment = sale.payments?.some((p) => {
    const m = `${p.method || ""} ${p.methodName || ""}`.toLowerCase();
    return (
      m.includes("credit") ||
      m.includes("crédit") ||
      m.includes("credito") ||
      m.includes("fiar") ||
      m.includes("cartera")
    );
  });
  return hasCreditPayment ? "credit_balance" : "cash";
}

export function SaleReturnModal({
  sale,
  isOpen,
  currentUserId,
  onClose,
  onSuccess,
}: SaleReturnModalProps) {
  const { confirm, alert } = useModals();

  const [lines, setLines] = useState<ReturnLineState[]>(() => buildInitialLines(sale));
  const [reason, setReason] = useState("");
  const [refundMethod, setRefundMethod] = useState<"cash" | "credit_balance" | "transfer">(() =>
    resolveDefaultRefundMethod(sale)
  );
  const [notes, setNotes] = useState("");
  const [printReturnTicket, setPrintReturnTicket] = useState(true);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (isOpen && sale) {
      setLines(buildInitialLines(sale));
      setReason("");
      setRefundMethod(resolveDefaultRefundMethod(sale));
      setNotes("");
      setError(null);
      api.settings
        .getAll()
        .then((sets) => {
          setPrintReturnTicket(sets.printer_enabled !== "false");
        })
        .catch(() => setPrintReturnTicket(true));
    }
  }, [isOpen, sale]);

  if (!isOpen || !sale) return null;

  // Calcular montos proporcionales exactos (espejo de create_sale_return_in_conn en Rust)
  const totalRefundCents = lines.reduce((acc, l) => {
    if (l.quantityToReturn <= 0 || l.originalQty <= 0) return acc;
    const isFullLine =
      Math.abs(l.quantityToReturn - l.originalQty) < 1e-6 && l.alreadyReturnedQty < 1e-6;
    if (isFullLine) {
      return acc + l.origTotalCents;
    }
    const ratio = l.quantityToReturn / l.originalQty;
    const lineSub = Math.round(l.quantityToReturn * l.unitPriceCents);
    const lineDisc = Math.round(l.origDiscountCents * ratio);
    const lineTax = Math.round(l.origTaxCents * ratio);
    return acc + (lineSub + lineTax - lineDisc);
  }, 0);

  const totalItemsReturning = lines.reduce((acc, l) => acc + (l.quantityToReturn > 0 ? 1 : 0), 0);

  const handleSetAllMax = () => {
    setLines((prev) =>
      prev.map((l) => ({
        ...l,
        quantityToReturn: l.availableQty,
      }))
    );
  };

  const handleClearAll = () => {
    setLines((prev) =>
      prev.map((l) => ({
        ...l,
        quantityToReturn: 0,
      }))
    );
  };

  const handleUpdateLineQty = (saleItemId: number, qty: number) => {
    setLines((prev) =>
      prev.map((l) => {
        if (l.saleItemId !== saleItemId) return l;
        const valid = Math.max(0, Math.min(l.availableQty, qty));
        return { ...l, quantityToReturn: valid };
      })
    );
  };

  const handleUpdateLineDisposition = (saleItemId: number, disposition: "restock" | "merma") => {
    setLines((prev) =>
      prev.map((l) => (l.saleItemId === saleItemId ? { ...l, disposition } : l))
    );
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);

    const activeLines = lines.filter((l) => l.quantityToReturn > 0);
    if (activeLines.length === 0) {
      setError("Debe especificar al menos una cantidad mayor a cero para devolver.");
      return;
    }

    if (!reason.trim()) {
      setError("El motivo de la devolución es obligatorio por normativa fiscal y contable.");
      return;
    }

    if (refundMethod === "credit_balance" && !sale.customerId) {
      setError("Esta venta no tiene un cliente asignado para aplicar cruce de cartera.");
      return;
    }

    const refundMethodLabel =
      refundMethod === "cash"
        ? "Efectivo de Caja"
        : refundMethod === "credit_balance"
        ? "Cruce de Cartera (CxC)"
        : "Transferencia Bancaria";

    const totalUnits = activeLines.reduce((acc, l) => acc + l.quantityToReturn, 0);

    const confirmed = await confirm({
      title: "¿Confirmar Devolución / Nota Crédito?",
      message: (
        <div className="space-y-2.5 text-xs">
          <p className="text-slate-600 dark:text-slate-300">
            ¿Está seguro de emitir la devolución para el ticket{" "}
            <strong className="font-mono text-slate-900 dark:text-white">{sale.folio}</strong>?
          </p>
          <div className="p-3 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700 space-y-1.5">
            <div className="flex justify-between">
              <span className="text-slate-500">Artículos / Unidades:</span>
              <span className="font-bold text-slate-800 dark:text-slate-200">
                {activeLines.length} ítem(s) ({totalUnits} und)
              </span>
            </div>
            <div className="flex justify-between">
              <span className="text-slate-500">Medio de Reembolso:</span>
              <span className="font-bold text-slate-800 dark:text-slate-200">
                {refundMethodLabel}
              </span>
            </div>
            <div className="flex justify-between">
              <span className="text-slate-500">Motivo:</span>
              <span className="font-semibold text-slate-700 dark:text-slate-300 text-right max-w-[200px] truncate">
                {reason.trim()}
              </span>
            </div>
            <div className="pt-1.5 border-t border-slate-200 dark:border-slate-700 flex justify-between items-center">
              <span className="font-bold text-slate-700 dark:text-slate-300">Total a Reembolsar:</span>
              <span className="font-mono font-black text-sm text-rose-600 dark:text-rose-400">
                {formatCents(totalRefundCents)}
              </span>
            </div>
          </div>
        </div>
      ),
      confirmText: "Sí, Confirmar Devolución",
      cancelText: "No, Cancelar",
      variant: "danger",
    });

    if (!confirmed) {
      return;
    }

    setLoading(true);
    try {
      const result = await api.sales.createReturn({
        saleId: sale.id,
        userId: currentUserId || null,
        reason: reason.trim(),
        refundMethod,
        notes: notes.trim() || null,
        items: activeLines.map((l) => ({
          saleItemId: l.saleItemId,
          quantity: l.quantityToReturn,
          inventoryDisposition: l.disposition,
        })),
      });

      let printWarning: string | null = null;
      try {
        const sets = await api.settings.getAll().catch(() => ({} as Record<string, string>));
        const printerEnabled = sets.printer_enabled !== "false";
        const drawerEnabled = sets.drawer_enabled !== "false";
        const wantsCashDrawer = refundMethod === "cash";
        let ticketPrinted = false;

        if (printReturnTicket && printerEnabled) {
          try {
            await api.printers.printSaleReturnTicket(result.id, wantsCashDrawer);
            ticketPrinted = true;
          } catch (printErr) {
            console.warn("[Return-Print] No se pudo imprimir comprobante de devolución:", printErr);
            printWarning = String(printErr);
          }
        }

        if (!ticketPrinted && wantsCashDrawer && drawerEnabled) {
          api.settings.testOpenDrawer().catch((drawerErr) => {
            console.warn("[Return-Drawer] No se pudo abrir el cajón:", drawerErr);
          });
        }
      } catch {
        // Nunca bloquear el flujo de devolución ya confirmada en BD
      }

      onSuccess(result);
      onClose();

      await alert({
        title: "Devolución Procesada Exitosamente",
        message: (
          <div className="space-y-2 text-xs">
            <p className="text-slate-600 dark:text-slate-300">
              La Nota Crédito / Devolución ha sido registrada correctamente en caja e inventario.
            </p>
            <div className="p-3 rounded-xl bg-emerald-50/70 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-800/60 space-y-1">
              <div className="flex justify-between">
                <span className="text-slate-500">Folio Devolución:</span>
                <span className="font-mono font-bold text-emerald-700 dark:text-emerald-300">
                  {result.folio}
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-slate-500">Ticket Original:</span>
                <span className="font-mono font-semibold text-slate-700 dark:text-slate-300">
                  {sale.folio}
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-slate-500">Reembolso ({refundMethodLabel}):</span>
                <span className="font-mono font-black text-emerald-700 dark:text-emerald-400">
                  {formatCents(result.totalCents)}
                </span>
              </div>
            </div>
            {printWarning && (
              <div className="p-2.5 rounded-xl bg-amber-50 dark:bg-amber-950/40 border border-amber-200 dark:border-amber-800 text-amber-800 dark:text-amber-300">
                ⚠️ La devolución se guardó, pero no se pudo imprimir el comprobante: {printWarning}
              </div>
            )}
          </div>
        ),
        confirmText: "Aceptar",
        variant: printWarning ? "warning" : "success",
      });
    } catch (err: unknown) {
      console.error("Error al procesar devolución:", err);
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      await alert({
        title: "No se pudo realizar la devolución",
        message: msg,
        confirmText: "Entendido",
        variant: "error",
      });
    } finally {
      setLoading(false);
    }
  };

  const reasonPresets = [
    "Defecto de fábrica / Garantía",
    "Error en cobro o digitación",
    "Producto vencido o dañado",
    "Cliente cambió de opinión",
  ];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-xs p-4 animate-in fade-in duration-150">
      <div className="bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-2xl max-w-2xl w-full flex flex-col max-h-[92vh] overflow-hidden">
        {/* Cabecera */}
        <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between bg-amber-500/10">
          <div className="flex items-center gap-3">
            <span className="w-10 h-10 rounded-xl bg-amber-100 dark:bg-amber-950 flex items-center justify-center text-xl text-amber-700 dark:text-amber-400">
              ↩️
            </span>
            <div>
              <h2 className="text-base font-bold text-slate-800 dark:text-white">
                Devolución / Nota Crédito POS
              </h2>
              <div className="text-xs text-slate-500 dark:text-slate-400">
                Ticket Original: <span className="font-mono font-bold">{sale.folio}</span>
                {sale.customerName && ` • Cliente: ${sale.customerName}`}
              </div>
            </div>
          </div>
          <button
            onClick={onClose}
            className="w-8 h-8 rounded-lg flex items-center justify-center text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700 transition-colors"
          >
            ✕
          </button>
        </div>

        {/* Formulario */}
        <form onSubmit={handleSubmit} className="flex-1 overflow-y-auto p-5 space-y-4">
          {error && (
            <div className="p-3 bg-rose-50 dark:bg-rose-950/60 border border-rose-300 dark:border-rose-800 rounded-xl text-rose-800 dark:text-rose-200 text-xs font-semibold flex items-center gap-2">
              <span>⚠️</span>
              <span>{error}</span>
            </div>
          )}

          {/* Tabla de Artículos a Devolver */}
          <div>
            <div className="flex items-center justify-between mb-2">
              <label className="text-xs font-bold uppercase tracking-wider text-slate-600 dark:text-slate-400">
                Seleccione Artículos y Cantidades
              </label>
              <div className="flex gap-2">
                <button
                  type="button"
                  onClick={handleSetAllMax}
                  className="text-xs text-emerald-600 dark:text-emerald-400 hover:underline font-semibold"
                >
                  Devolver Todo
                </button>
                <span className="text-slate-300">•</span>
                <button
                  type="button"
                  onClick={handleClearAll}
                  className="text-xs text-slate-500 hover:underline"
                >
                  Limpiar
                </button>
              </div>
            </div>

            <div className="border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden divide-y divide-slate-100 dark:divide-slate-800">
              {lines.map((line) => (
                <div
                  key={line.saleItemId}
                  className={`p-3 text-xs flex flex-col sm:flex-row sm:items-center justify-between gap-3 transition-colors ${
                    line.quantityToReturn > 0
                      ? "bg-amber-50/50 dark:bg-amber-950/20"
                      : "bg-white dark:bg-slate-900"
                  }`}
                >
                  <div className="flex-1 min-w-[200px]">
                    <div className="font-semibold text-slate-800 dark:text-slate-200">
                      {line.description}
                    </div>
                    <div className="text-[11px] text-slate-500 flex gap-2 mt-0.5">
                      <span>Precio: {formatCents(line.unitPriceCents)}</span>
                      <span>•</span>
                      <span>
                        Disponible: <span className="font-bold">{line.availableQty}</span> (de {line.originalQty})
                      </span>
                    </div>
                  </div>

                  {/* Selector de Destino de Inventario */}
                  <div className="flex items-center gap-2 shrink-0">
                    <select
                      value={line.disposition}
                      onChange={(e) =>
                        handleUpdateLineDisposition(
                          line.saleItemId,
                          e.target.value as "restock" | "merma"
                        )
                      }
                      className="px-2 py-1 bg-slate-50 dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded-lg text-xs font-medium text-slate-700 dark:text-slate-300"
                      title="Destino de las existencias físicas"
                    >
                      <option value="restock">📦 Reingreso (Sano)</option>
                      <option value="merma">⚠️ Merma (Avería)</option>
                    </select>

                    {/* Stepper de Cantidad */}
                    <div className="flex items-center border border-slate-200 dark:border-slate-700 rounded-lg bg-white dark:bg-slate-950 overflow-hidden">
                      <button
                        type="button"
                        onClick={() =>
                          handleUpdateLineQty(line.saleItemId, line.quantityToReturn - 1)
                        }
                        disabled={line.quantityToReturn <= 0}
                        className="px-2.5 py-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-40"
                      >
                        -
                      </button>
                      <input
                        type="number"
                        step="any"
                        min="0"
                        max={line.availableQty}
                        value={line.quantityToReturn}
                        onChange={(e) =>
                          handleUpdateLineQty(
                            line.saleItemId,
                            parseFloat(e.target.value) || 0
                          )
                        }
                        className="w-14 text-center font-bold font-mono text-xs bg-transparent outline-none text-slate-800 dark:text-white"
                      />
                      <button
                        type="button"
                        onClick={() =>
                          handleUpdateLineQty(line.saleItemId, line.quantityToReturn + 1)
                        }
                        disabled={line.quantityToReturn >= line.availableQty}
                        className="px-2.5 py-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800 disabled:opacity-40"
                      >
                        +
                      </button>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          </div>

          {/* Método de Reembolso */}
          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-slate-600 dark:text-slate-400 block mb-1.5">
              Método de Reembolso al Cliente
            </label>
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
              <label
                className={`p-3 rounded-xl border flex items-center gap-2 cursor-pointer transition-all ${
                  refundMethod === "cash"
                    ? "border-emerald-500 bg-emerald-50 dark:bg-emerald-950/40 text-emerald-900 dark:text-emerald-200 font-bold"
                    : "border-slate-200 dark:border-slate-800 hover:bg-slate-50 dark:hover:bg-slate-800/40 text-slate-700 dark:text-slate-300"
                }`}
              >
                <input
                  type="radio"
                  name="refundMethod"
                  value="cash"
                  checked={refundMethod === "cash"}
                  onChange={() => setRefundMethod("cash")}
                  className="sr-only"
                />
                <span className="text-base">💵</span>
                <div className="text-xs">
                  <div>Efectivo de Caja</div>
                  <div className="text-[10px] text-slate-500 font-normal">Resta del arqueo</div>
                </div>
              </label>

              <label
                className={`p-3 rounded-xl border flex items-center gap-2 cursor-pointer transition-all ${
                  !sale.customerId ? "opacity-50 pointer-events-none" : ""
                } ${
                  refundMethod === "credit_balance"
                    ? "border-emerald-500 bg-emerald-50 dark:bg-emerald-950/40 text-emerald-900 dark:text-emerald-200 font-bold"
                    : "border-slate-200 dark:border-slate-800 hover:bg-slate-50 dark:hover:bg-slate-800/40 text-slate-700 dark:text-slate-300"
                }`}
              >
                <input
                  type="radio"
                  name="refundMethod"
                  value="credit_balance"
                  checked={refundMethod === "credit_balance"}
                  onChange={() => setRefundMethod("credit_balance")}
                  disabled={!sale.customerId}
                  className="sr-only"
                />
                <span className="text-base">💳</span>
                <div className="text-xs">
                  <div>Cruce Cartera</div>
                  <div className="text-[10px] text-slate-500 font-normal">
                    {sale.customerId ? "Descuenta deuda CxC" : "Requiere cliente"}
                  </div>
                </div>
              </label>

              <label
                className={`p-3 rounded-xl border flex items-center gap-2 cursor-pointer transition-all ${
                  refundMethod === "transfer"
                    ? "border-emerald-500 bg-emerald-50 dark:bg-emerald-950/40 text-emerald-900 dark:text-emerald-200 font-bold"
                    : "border-slate-200 dark:border-slate-800 hover:bg-slate-50 dark:hover:bg-slate-800/40 text-slate-700 dark:text-slate-300"
                }`}
              >
                <input
                  type="radio"
                  name="refundMethod"
                  value="transfer"
                  checked={refundMethod === "transfer"}
                  onChange={() => setRefundMethod("transfer")}
                  className="sr-only"
                />
                <span className="text-base">🏦</span>
                <div className="text-xs">
                  <div>Transferencia</div>
                  <div className="text-[10px] text-slate-500 font-normal">Tesorería / Banco</div>
                </div>
              </label>
            </div>
          </div>

          {/* Motivo de la Devolución */}
          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-slate-600 dark:text-slate-400 block mb-1">
              Motivo de la Devolución *
            </label>
            <div className="flex flex-wrap gap-1.5 mb-2">
              {reasonPresets.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => setReason(preset)}
                  className={`px-2.5 py-1 rounded-lg text-xs border transition-colors ${
                    reason === preset
                      ? "bg-amber-100 dark:bg-amber-900/60 border-amber-300 text-amber-900 dark:text-amber-200 font-semibold"
                      : "bg-slate-50 dark:bg-slate-800 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-400 hover:bg-slate-100"
                  }`}
                >
                  {preset}
                </button>
              ))}
            </div>
            <textarea
              rows={2}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              placeholder="Escriba o seleccione el motivo justificado de la devolución..."
              required
              className="w-full p-2.5 bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-700 rounded-xl text-xs text-slate-900 dark:text-white outline-none focus:border-amber-500"
            />
          </div>

          {/* Observaciones adicionales */}
          <div>
            <label className="text-xs font-bold text-slate-500 dark:text-slate-400 block mb-1">
              Observaciones Adicionales (Opcional)
            </label>
            <input
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Detalles sobre el estado del producto o soporte..."
              className="w-full px-3 py-2 bg-slate-50 dark:bg-slate-950 border border-slate-200 dark:border-slate-700 rounded-xl text-xs text-slate-900 dark:text-white outline-none"
            />
          </div>

          {/* Opción de impresión de comprobante */}
          <label className="flex items-center gap-2.5 p-3 rounded-xl bg-slate-50 dark:bg-slate-800/60 border border-slate-200 dark:border-slate-700 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={printReturnTicket}
              onChange={(e) => setPrintReturnTicket(e.target.checked)}
              className="w-4 h-4 accent-emerald-600 rounded cursor-pointer"
            />
            <span className="text-xs font-semibold text-slate-700 dark:text-slate-200">
              🖨️ Imprimir comprobante de devolución (Nota Crédito térmica)
            </span>
          </label>
        </form>

        {/* Footer con Resumen y Confirmación */}
        <div className="px-5 py-3.5 border-t border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3 bg-slate-50 dark:bg-slate-800/60">
          <div>
            <div className="text-[11px] text-slate-500">
              Artículos a devolver: <span className="font-bold">{totalItemsReturning}</span>
            </div>
            <div className="text-base font-black text-rose-600 dark:text-rose-400 font-mono">
              Total a Reembolsar: {formatCents(totalRefundCents)}
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onClose}
              disabled={loading}
              className="px-4 py-2 rounded-xl bg-slate-200 hover:bg-slate-300 dark:bg-slate-700 dark:hover:bg-slate-600 text-slate-700 dark:text-slate-200 text-xs font-semibold transition-colors cursor-pointer"
            >
              Cancelar
            </button>
            <button
              type="button"
              onClick={handleSubmit}
              disabled={loading || totalRefundCents <= 0 || !reason.trim()}
              className="px-5 py-2 rounded-xl bg-rose-600 hover:bg-rose-700 text-white text-xs font-bold transition-all shadow-md active:scale-98 cursor-pointer disabled:opacity-40 disabled:pointer-events-none"
            >
              {loading ? "Procesando..." : "Confirmar Devolución"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
