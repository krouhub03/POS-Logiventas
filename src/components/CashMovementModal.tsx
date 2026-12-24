import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "../services/api";
import { formatCents, toCents } from "../lib/money";
import { ModalRoot, ModalHeader, ModalBody, ModalFooter } from "./ui/modal";
import type {
  CashMovement,
  CashMovementCategory,
  CashMovementKind,
  ShiftSummary,
} from "../types";

interface CashMovementModalProps {
  isOpen: boolean;
  currentUserId: number;
  currentCashierName: string;
  onClose: () => void;
  onMovementRecorded?: (msg: string) => void;
}

const CATEGORIES_BY_KIND: Record<
  CashMovementKind,
  Array<{ id: CashMovementCategory; label: string; hint: string; badge?: string }>
> = {
  IN: [
    {
      id: "REFUERZO_BASE",
      label: "Refuerzo de base / Sencillo",
      hint: "Cambio o monedas ingresadas desde caja fuerte o principal",
    },
    {
      id: "DEPOSITO_ENVASE",
      label: "Depósito / Fianza de envase",
      hint: "Fianza dejada por cliente por envase o canasta retornable",
    },
    {
      id: "OTRO_INGRESO",
      label: "Otro ingreso a caja",
      hint: "Ingreso manual de efectivo al cajón de turno",
    },
  ],
  OUT: [
    {
      id: "PAGO_PROVEEDOR",
      label: "Pago a Proveedor",
      hint: "Pedidos y facturas de mercancía en efectivo",
      badge: "Para pedidos",
    },
    {
      id: "GASTO_MENOR",
      label: "Gasto Menor",
      hint: "Bolsas, aseo, cafetería, domicilios, papelería",
    },
    {
      id: "SANGRIA",
      label: "Sangría / Retiro",
      hint: "Traslado de efectivo a caja fuerte o banco",
    },
    {
      id: "DEVOLUCION_ENVASE",
      label: "Devolución de Envase",
      hint: "Fianza de envase al cliente ($500–$5.000)",
    },
  ],
};

// Umbral en centavos enteros ($20.000 COP) para alertar posible error en devolución de envase
const ENVASE_WARNING_THRESHOLD_CENTS = 2_000_000;
const SUPPLIER_KEYWORD_REGEX =
  /\b(pedido|proveedor|provedor|factura|compra|leche|huevos|queso|licor|galleta|gaseosa|postobon|bavaria|alqueria|colanta|quala|kikes|altipal)\b/i;

function getCategoryLabel(category: string): string {
  for (const list of Object.values(CATEGORIES_BY_KIND)) {
    const found = list.find((c) => c.id === category);
    if (found) return found.label;
  }
  return category;
}

export function CashMovementModal({
  isOpen,
  currentUserId,
  currentCashierName,
  onClose,
  onMovementRecorded,
}: CashMovementModalProps) {
  const [kind, setKind] = useState<CashMovementKind>("OUT");
  const [category, setCategory] = useState<CashMovementCategory>("PAGO_PROVEEDOR");
  const [amountInput, setAmountInput] = useState<string>("");
  const [reason, setReason] = useState<string>("");
  const [thirdParty, setThirdParty] = useState<string>("");
  const [reference, setReference] = useState<string>("");
  const [printTicketAndDrawer, setPrintTicketAndDrawer] = useState<boolean>(true);
  const [allowOverdraw, setAllowOverdraw] = useState<boolean>(false);

  const [summary, setSummary] = useState<ShiftSummary | null>(null);
  const [movements, setMovements] = useState<CashMovement[]>([]);
  const [loading, setLoading] = useState<boolean>(false);
  const [submitting, setSubmitting] = useState<boolean>(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [statusNotice, setStatusNotice] = useState<string | null>(null);

  // Estado para anulación trazable inline
  const [voidingId, setVoidingId] = useState<number | null>(null);
  const [voidReason, setVoidReason] = useState<string>("");
  const [voidSubmitting, setVoidSubmitting] = useState<boolean>(false);

  const loadData = useCallback(async () => {
    setLoading(true);
    try {
      const [sum, list] = await Promise.all([
        api.shifts.getShiftSummary(),
        api.shifts.listCashMovements(),
      ]);
      setSummary(sum);
      setMovements(list);
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    setErrorMsg(null);
    setStatusNotice(null);
    setVoidingId(null);
    setVoidReason("");
    setAllowOverdraw(false);
    loadData();
  }, [isOpen, loadData]);

  const handleKindChange = (nextKind: CashMovementKind) => {
    setKind(nextKind);
    setCategory(CATEGORIES_BY_KIND[nextKind][0].id);
    setAllowOverdraw(false);
    setErrorMsg(null);
  };

  const amountCents = useMemo(() => toCents(amountInput), [amountInput]);
  const expectedCashCents = summary?.expectedCashCents ?? 0;
  const isOverdrawn = kind === "OUT" && amountCents > expectedCashCents;

  const combinedText = `${reason} ${thirdParty}`;
  const looksLikeSupplierPayment = SUPPLIER_KEYWORD_REGEX.test(combinedText);
  const showEnvaseWarning =
    kind === "OUT" &&
    category === "DEVOLUCION_ENVASE" &&
    (amountCents > ENVASE_WARNING_THRESHOLD_CENTS || looksLikeSupplierPayment);
  const showSangriaSupplierWarning =
    kind === "OUT" && category === "SANGRIA" && looksLikeSupplierPayment;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setStatusNotice(null);

    if (amountCents <= 0) {
      setErrorMsg("Ingresa un monto válido mayor a $0.");
      return;
    }
    if (reason.trim().length < 3) {
      setErrorMsg("Ingresa un motivo o concepto descriptivo (mínimo 3 caracteres).");
      return;
    }
    if (isOverdrawn && !allowOverdraw) {
      setErrorMsg(
        `El retiro (${formatCents(amountCents)}) supera el efectivo disponible (${formatCents(
          expectedCashCents
        )}). Verifica si digitaste un cero de más o confirma si deseas permitir saldo teórico negativo.`
      );
      return;
    }

    setSubmitting(true);
    try {
      const created = await api.shifts.recordCashMovement({
        userId: currentUserId,
        kind,
        category,
        amountCents,
        reason: reason.trim(),
        thirdParty: thirdParty.trim() || null,
        reference: reference.trim() || null,
        allowOverdraw,
      });

      let printWarning = "";
      if (printTicketAndDrawer) {
        try {
          await api.printers.printCashMovementTicket(created.id, true);
        } catch (printErr) {
          printWarning = ` (Vale guardado sin imprimir: ${String(printErr)})`;
        }
      }

      setAmountInput("");
      setReason("");
      setThirdParty("");
      setReference("");
      setAllowOverdraw(false);

      const label = kind === "IN" ? "Entrada" : "Salida";
      const msg = `✓ ${label} ${created.folio} por ${formatCents(created.amountCents)} registrada por ${created.cashierName}${printWarning}`;
      setStatusNotice(msg);
      onMovementRecorded?.(msg);
      await loadData();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleConfirmVoid = async (movementId: number) => {
    if (voidReason.trim().length < 3) {
      setErrorMsg("Debes indicar el motivo de la anulación (mínimo 3 caracteres).");
      return;
    }
    setVoidSubmitting(true);
    setErrorMsg(null);
    try {
      const voided = await api.shifts.voidCashMovement({
        movementId,
        userId: currentUserId,
        reason: voidReason.trim(),
      });
      setVoidingId(null);
      setVoidReason("");
      const msg = `⚠️ Movimiento ${voided.folio} anulado por ${voided.voidedByName || currentCashierName}`;
      setStatusNotice(msg);
      onMovementRecorded?.(msg);
      await loadData();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setVoidSubmitting(false);
    }
  };

  const handleReprint = async (movementId: number) => {
    try {
      const res = await api.printers.printCashMovementTicket(movementId, false);
      setStatusNotice(`🖨️ ${res}`);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  return (
    <ModalRoot isOpen={isOpen} onClose={onClose} maxWidth="3xl">
      <ModalHeader
        icon="💸"
        title="Entradas y Salidas de Efectivo en Caja"
        subtitle={`Operador activo: ${currentCashierName}${
          summary ? ` · Turno ${summary.folio}` : ""
        }`}
        rightContent={
          summary ? (
            <div className="text-right px-3 py-1 rounded-xl bg-emerald-50 dark:bg-emerald-950/60 border border-emerald-200 dark:border-emerald-800">
              <div className="text-[10px] font-bold uppercase text-emerald-700 dark:text-emerald-300">
                Efectivo en Cajón
              </div>
              <div className="font-mono text-sm font-black text-emerald-700 dark:text-emerald-400">
                {formatCents(expectedCashCents)}
              </div>
            </div>
          ) : null
        }
        onClose={onClose}
      />

      <ModalBody className="space-y-4">
        <form id="cash-movement-form" onSubmit={handleSubmit} className="space-y-4">
          {/* 1. Selector Grande Entrada vs Salida */}
          <div className="grid grid-cols-2 gap-2.5">
            <button
              type="button"
              onClick={() => handleKindChange("IN")}
              className={`p-3 rounded-xl border text-left transition cursor-pointer flex items-center gap-3 ${
                kind === "IN"
                  ? "bg-emerald-50 dark:bg-emerald-950/50 border-emerald-500 ring-2 ring-emerald-500/20"
                  : "bg-slate-50 dark:bg-slate-900 border-slate-200 dark:border-slate-800 hover:border-slate-300"
              }`}
            >
              <span className="w-9 h-9 rounded-lg bg-emerald-600 text-white flex items-center justify-center text-lg font-black shrink-0">
                +
              </span>
              <div>
                <div className="text-sm font-extrabold text-slate-900 dark:text-white">
                  Entrada de Efectivo
                </div>
                <div className="text-[11px] text-slate-500 dark:text-slate-400">
                  Sencillo, refuerzo de base o ingreso
                </div>
              </div>
            </button>

            <button
              type="button"
              onClick={() => handleKindChange("OUT")}
              className={`p-3 rounded-xl border text-left transition cursor-pointer flex items-center gap-3 ${
                kind === "OUT"
                  ? "bg-rose-50 dark:bg-rose-950/40 border-rose-500 ring-2 ring-rose-500/20"
                  : "bg-slate-50 dark:bg-slate-900 border-slate-200 dark:border-slate-800 hover:border-slate-300"
              }`}
            >
              <span className="w-9 h-9 rounded-lg bg-rose-600 text-white flex items-center justify-center text-lg font-black shrink-0">
                −
              </span>
              <div>
                <div className="text-sm font-extrabold text-slate-900 dark:text-white">
                  Salida / Retiro
                </div>
                <div className="text-[11px] text-slate-500 dark:text-slate-400">
                  Sangría, gasto menor o pago proveedor
                </div>
              </div>
            </button>
          </div>

          {/* 2. Categoría Amigable (Contabilidad Invisible) */}
          <div className="space-y-2">
            <label className="text-xs font-bold text-slate-600 dark:text-slate-300 block">
              Motivo / Categoría operativa:
            </label>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              {CATEGORIES_BY_KIND[kind].map((cat) => {
                const active = category === cat.id;
                const isEnvaseWarnActive = active && showEnvaseWarning;
                return (
                  <button
                    key={cat.id}
                    type="button"
                    onClick={() => setCategory(cat.id)}
                    className={`p-2.5 rounded-xl border text-left transition cursor-pointer flex flex-col gap-0.5 ${
                      isEnvaseWarnActive
                        ? "bg-amber-50 dark:bg-amber-950/50 border-amber-500 ring-2 ring-amber-400/30"
                        : active
                        ? kind === "IN"
                          ? "bg-emerald-50 dark:bg-emerald-950/50 border-emerald-600 ring-2 ring-emerald-500/20"
                          : "bg-rose-50 dark:bg-rose-950/40 border-rose-600 ring-2 ring-rose-500/20"
                        : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 hover:border-slate-400"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span
                        className={`text-xs font-extrabold ${
                          isEnvaseWarnActive
                            ? "text-amber-900 dark:text-amber-200"
                            : active
                            ? kind === "IN"
                              ? "text-emerald-800 dark:text-emerald-300"
                              : "text-rose-800 dark:text-rose-200"
                            : "text-slate-800 dark:text-slate-100"
                        }`}
                      >
                        {cat.label}
                      </span>
                      {cat.badge && (
                        <span className="text-[10px] font-bold px-2 py-0.5 rounded-full bg-emerald-100 dark:bg-emerald-900/60 text-emerald-700 dark:text-emerald-300 shrink-0">
                          {cat.badge}
                        </span>
                      )}
                    </div>
                    <span className="text-[11px] text-slate-500 dark:text-slate-400 leading-snug">
                      {cat.hint}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* 3. Monto y Datos Forenses */}
          <div className="grid grid-cols-1 sm:grid-cols-12 gap-3">
            <div className="sm:col-span-4 space-y-1">
              <label className="text-xs font-bold text-slate-700 dark:text-slate-200 block">
                Monto ($) *
              </label>
              <input
                type="number"
                min={1}
                step="1"
                autoFocus
                value={amountInput}
                onChange={(e) => {
                  setAmountInput(e.target.value);
                  setAllowOverdraw(false);
                }}
                placeholder="Ej. 20000"
                className="w-full px-3.5 py-2.5 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-right font-mono tabular-nums text-base font-black text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-emerald-500"
              />
            </div>

            <div className="sm:col-span-8 space-y-1">
              <label className="text-xs font-bold text-slate-700 dark:text-slate-200 block">
                Concepto / Descripción detallada *
              </label>
              <input
                type="text"
                value={reason}
                onChange={(e) => setReason(e.target.value)}
                placeholder={
                  kind === "IN"
                    ? "Ej. Monedas de $500 y billetes de $2.000 para cambio"
                    : "Ej. Retiro de billetes grandes por seguridad / Compra bolsas"
                }
                className="w-full px-3.5 py-2.5 rounded-xl bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-xs font-semibold text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-emerald-500"
              />
            </div>

            <div className="sm:col-span-6 space-y-1">
              <label className="text-xs font-semibold text-slate-600 dark:text-slate-300 block">
                {kind === "IN"
                  ? "¿Quién entrega el dinero? (opcional)"
                  : "¿A quién se entrega? / Proveedor (opcional)"}
              </label>
              <input
                type="text"
                value={thirdParty}
                onChange={(e) => setThirdParty(e.target.value)}
                placeholder={
                  kind === "IN" ? "Ej. Caja principal / Admin" : "Ej. Supervisor / Hielo Polar"
                }
                className="w-full px-3 py-2 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-xs text-slate-800 dark:text-slate-100"
              />
            </div>

            <div className="sm:col-span-6 space-y-1">
              <label className="text-xs font-semibold text-slate-600 dark:text-slate-300 block">
                N.° Vale o Referencia (opcional)
              </label>
              <input
                type="text"
                value={reference}
                onChange={(e) => setReference(e.target.value)}
                placeholder="Ej. Recibo #104"
                className="w-full px-3 py-2 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-xs font-mono text-slate-800 dark:text-slate-100"
              />
            </div>
          </div>

          {/* Alerta preventiva: evitar registrar pagos a proveedores como devolución de envase o sangría */}
          {(showEnvaseWarning || showSangriaSupplierWarning) && (
            <div className="rounded-xl bg-amber-50 dark:bg-amber-950/50 border border-amber-400 dark:border-amber-700 p-3 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="space-y-0.5">
                <div className="text-xs font-extrabold text-amber-900 dark:text-amber-200">
                  ⚠️{" "}
                  {showEnvaseWarning
                    ? "¿Es realmente una Devolución de Envase?"
                    : "¿Este retiro es un Pago a Proveedor?"}
                </div>
                <div className="text-[11px] text-amber-800 dark:text-amber-300 leading-snug">
                  {showEnvaseWarning
                    ? `El monto (${amountCents > 0 ? formatCents(amountCents) : "ingresado"}) o descripción parece un pago de pedido o mercancía. Si estás pagando a un proveedor, cámbialo para evitar descuadres.`
                    : "El concepto o tercero parece corresponder a un pedido o pago a proveedor en lugar de un traslado a caja fuerte."}
                </div>
              </div>
              <button
                type="button"
                onClick={() => setCategory("PAGO_PROVEEDOR")}
                className="px-3.5 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-700 text-white text-xs font-bold shadow-sm transition cursor-pointer shrink-0"
              >
                Cambiar a Pago a Proveedor
              </button>
            </div>
          )}

          {/* Escudo anti-error de dedo cuando supera efectivo disponible */}
          {isOverdrawn && (
            <div className="rounded-xl bg-amber-50 dark:bg-amber-950/50 border border-amber-300 dark:border-amber-700 p-3 space-y-2">
              <div className="text-xs font-bold text-amber-900 dark:text-amber-200">
                ⚠️ El retiro ({formatCents(amountCents)}) supera el efectivo esperado actual en cajón (
                {formatCents(expectedCashCents)}). Verifica que no hayas digitado un cero de más.
              </div>
              <label className="inline-flex items-center gap-2 text-xs font-semibold text-amber-800 dark:text-amber-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={allowOverdraw}
                  onChange={(e) => setAllowOverdraw(e.target.checked)}
                  className="rounded border-amber-400"
                />
                Confirmar monto bajo mi responsabilidad (permitir saldo teórico negativo)
              </label>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <label className="inline-flex items-center gap-2 text-xs font-semibold text-slate-600 dark:text-slate-300 cursor-pointer">
              <input
                type="checkbox"
                checked={printTicketAndDrawer}
                onChange={(e) => setPrintTicketAndDrawer(e.target.checked)}
                className="rounded border-slate-300"
              />
              Imprimir vale con firma y abrir cajón al guardar
            </label>
            <span className="text-[11px] text-slate-400">
              Quedará registrado a nombre de <strong>{currentCashierName}</strong>
            </span>
          </div>
        </form>

        {errorMsg && (
          <div className="rounded-xl bg-rose-50 dark:bg-rose-950/60 border border-rose-200 dark:border-rose-800 px-3 py-2 text-xs font-semibold text-rose-700 dark:text-rose-200">
            {errorMsg}
          </div>
        )}

        {statusNotice && (
          <div className="rounded-xl bg-emerald-50 dark:bg-emerald-950/50 border border-emerald-200 dark:border-emerald-800 px-3 py-2 text-xs font-semibold text-emerald-800 dark:text-emerald-200">
            {statusNotice}
          </div>
        )}

        {/* 4. Libro Inmutable del Turno Actual */}
        <div className="rounded-2xl border border-slate-200 dark:border-slate-800 overflow-hidden bg-slate-50/50 dark:bg-slate-950/40">
          <div className="px-4 py-2.5 bg-slate-100/80 dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs font-extrabold text-slate-700 dark:text-slate-200 uppercase tracking-wide">
              Historial del Turno Actual ({movements.length})
            </div>
            {summary && (
              <div className="flex items-center gap-3 text-xs font-mono">
                <span className="text-emerald-700 dark:text-emerald-400 font-bold">
                  +Entradas: {formatCents(summary.cashInCents ?? 0)}
                </span>
                <span className="text-rose-700 dark:text-rose-400 font-bold">
                  −Salidas: {formatCents(summary.cashOutCents ?? 0)}
                </span>
              </div>
            )}
          </div>

          <div className="max-h-[220px] overflow-y-auto divide-y divide-slate-200/70 dark:divide-slate-800">
            {loading ? (
              <div className="py-6 text-center text-xs text-slate-400">Cargando movimientos…</div>
            ) : movements.length === 0 ? (
              <div className="py-6 text-center text-xs text-slate-400">
                No se han registrado entradas ni salidas manuales en este turno.
              </div>
            ) : (
              movements.map((m) => {
                const isVoided = m.status === "VOIDED";
                const isIn = m.kind === "IN";
                return (
                  <div
                    key={m.id}
                    className={`p-3 text-xs space-y-2 ${
                      isVoided ? "opacity-65 bg-slate-100/70 dark:bg-slate-900/60" : "bg-white dark:bg-slate-900/30"
                    }`}
                  >
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className={`px-2 py-0.5 rounded-full text-[10px] font-black ${
                              isVoided
                                ? "bg-slate-200 dark:bg-slate-800 text-slate-600 dark:text-slate-300"
                                : isIn
                                ? "bg-emerald-100 dark:bg-emerald-950 text-emerald-700 dark:text-emerald-300"
                                : "bg-rose-100 dark:bg-rose-950 text-rose-700 dark:text-rose-300"
                            }`}
                          >
                            {isVoided ? "ANULADO" : isIn ? "+ ENTRADA" : "− SALIDA"}
                          </span>
                          <span className="font-mono font-bold text-slate-500">{m.folio}</span>
                          <span className="font-bold text-slate-800 dark:text-slate-200">
                            {getCategoryLabel(m.category)}
                          </span>
                          <span className="text-[11px] text-slate-400">· {m.createdAt}</span>
                        </div>
                        <div className={`font-semibold text-slate-700 dark:text-slate-200 ${isVoided ? "line-through" : ""}`}>
                          {m.reason}
                        </div>
                        <div className="text-[11px] text-slate-500 dark:text-slate-400 flex flex-wrap items-center gap-x-3 gap-y-0.5">
                          <span>
                            Registró: <strong className="text-slate-700 dark:text-slate-200">{m.cashierName}</strong>
                          </span>
                          {m.thirdParty && (
                            <span>
                              {isIn ? "Entregó:" : "Recibió:"} <strong>{m.thirdParty}</strong>
                            </span>
                          )}
                          {m.reference && <span>Ref: {m.reference}</span>}
                          <span>{m.synced ? "☁️ Sincronizado" : "⏳ Pendiente ERP"}</span>
                        </div>
                        {isVoided && (
                          <div className="text-[11px] text-rose-600 dark:text-rose-400 font-semibold">
                            Anulado por {m.voidedByName || "Operador"}: {m.voidedReason}
                          </div>
                        )}
                      </div>

                      <div className="text-right shrink-0 space-y-1">
                        <div
                          className={`font-mono tabular-nums text-sm font-black ${
                            isVoided
                              ? "line-through text-slate-400"
                              : isIn
                              ? "text-emerald-600 dark:text-emerald-400"
                              : "text-rose-600 dark:text-rose-400"
                          }`}
                        >
                          {isIn ? "+" : "−"}
                          {formatCents(m.amountCents)}
                        </div>
                        <div className="flex items-center justify-end gap-1">
                          <button
                            type="button"
                            onClick={() => handleReprint(m.id)}
                            className="px-2 py-1 rounded-lg bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-[11px] font-bold text-slate-700 dark:text-slate-200 cursor-pointer"
                            title="Reimprimir vale térmico"
                          >
                            🖨️ Vale
                          </button>
                          {!isVoided && (
                            <button
                              type="button"
                              onClick={() => {
                                setVoidingId(voidingId === m.id ? null : m.id);
                                setVoidReason("");
                              }}
                              className="px-2 py-1 rounded-lg bg-rose-50 hover:bg-rose-100 dark:bg-rose-950/60 dark:hover:bg-rose-900/70 text-[11px] font-bold text-rose-700 dark:text-rose-300 cursor-pointer"
                            >
                              Anular
                            </button>
                          )}
                        </div>
                      </div>
                    </div>

                    {voidingId === m.id && !isVoided && (
                      <div className="pt-2 border-t border-slate-200 dark:border-slate-700 flex flex-wrap items-center gap-2">
                        <input
                          type="text"
                          value={voidReason}
                          onChange={(e) => setVoidReason(e.target.value)}
                          placeholder="Motivo de anulación (obligatorio, mín. 3 caracteres)..."
                          className="flex-1 min-w-[200px] px-2.5 py-1.5 rounded-lg bg-white dark:bg-slate-900 border border-rose-300 dark:border-rose-700 text-xs text-slate-900 dark:text-white"
                        />
                        <button
                          type="button"
                          disabled={voidSubmitting}
                          onClick={() => handleConfirmVoid(m.id)}
                          className="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold cursor-pointer disabled:opacity-40"
                        >
                          {voidSubmitting ? "Anulando…" : "Confirmar Anulación"}
                        </button>
                        <button
                          type="button"
                          onClick={() => setVoidingId(null)}
                          className="px-2.5 py-1.5 rounded-lg bg-slate-200 dark:bg-slate-800 text-xs font-bold text-slate-700 dark:text-slate-300 cursor-pointer"
                        >
                          Cancelar
                        </button>
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      </ModalBody>

      <ModalFooter>
        <button
          type="button"
          onClick={onClose}
          className="px-4 py-2 rounded-xl text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer"
        >
          Cerrar
        </button>
        <button
          type="submit"
          form="cash-movement-form"
          disabled={submitting}
          className={`px-4 py-2 rounded-xl text-xs font-extrabold text-white cursor-pointer disabled:opacity-40 transition ${
            kind === "IN"
              ? "bg-emerald-600 hover:bg-emerald-500"
              : "bg-rose-600 hover:bg-rose-500"
          }`}
        >
          {submitting
            ? "Registrando…"
            : kind === "IN"
            ? "+ Registrar Entrada"
            : "− Registrar Salida"}
        </button>
      </ModalFooter>
    </ModalRoot>
  );
}
