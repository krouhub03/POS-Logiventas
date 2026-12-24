import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../services/api";
import { formatCents } from "../lib/money";
import { useModals } from "../contexts/ModalContext";
import { resolvePaymentMethodVisual } from "../lib/paymentMethodVisuals";
import type {
  PaymentMethod,
  CashMovement,
  CashShift,
  CloseShiftPaymentInput,
  ShiftPaymentBreakdown,
  ShiftSummary,
} from "../types";

interface CloseShiftModalProps {
  onShiftClosed: (shift: CashShift) => void;
  onCancel: () => void;
}

const CASH_DENOMINATIONS = [
  { value: 100000, label: "$100.000" },
  { value: 50000, label: "$50.000" },
  { value: 20000, label: "$20.000" },
  { value: 10000, label: "$10.000" },
  { value: 5000, label: "$5.000" },
  { value: 2000, label: "$2.000" },
  { value: 1000, label: "$1.000" },
  { value: 500, label: "$500" },
  { value: 200, label: "$200" },
  { value: 100, label: "$100" },
  { value: 50, label: "$50" },
] as const;

interface PendingTicket {
  lines?: unknown[];
  discountCents?: number;
  customer?: unknown;
}

function isPendingTicket(ticket: unknown): ticket is PendingTicket {
  return typeof ticket === "object" && ticket !== null;
}

function parsePesosToCents(value: string): number | null {
  if (!value.trim()) return null;
  const pesos = Number(value.replace(",", "."));
  const cents = Math.round(pesos * 100);
  return Number.isFinite(pesos) && pesos >= 0 && Number.isSafeInteger(cents)
    ? cents
    : Number.NaN;
}

function isReconciliable(method: ShiftPaymentBreakdown): boolean {
  const type = method.paymentType.trim().toUpperCase();
  const code = method.code.trim().toLowerCase();
  return (
    type !== "EFECTIVO" &&
    type !== "CREDITO" &&
    !["cash", "efectivo", "credit", "credito", "fiado"].includes(code)
  );
}

function formatShortTime(dateStr?: string): string {
  if (!dateStr) return "";
  const normalized = dateStr.includes("T") ? dateStr : dateStr.replace(" ", "T");
  const dt = new Date(normalized);
  if (Number.isNaN(dt.getTime())) return dateStr;
  return dt.toLocaleTimeString("es-CO", { hour: "numeric", minute: "2-digit", hour12: true });
}

export function CloseShiftModal({ onShiftClosed, onCancel }: CloseShiftModalProps) {
  const { alert: modalAlert } = useModals();
  const [summary, setSummary] = useState<ShiftSummary | null>(null);
  const [cashMovements, setCashMovements] = useState<CashMovement[]>([]);
  const [showMovements, setShowMovements] = useState(false);
  const [movementLoadError, setMovementLoadError] = useState<string | null>(null);
  const [isBillCounterOpen, setIsBillCounterOpen] = useState(false);
  const [cashCounts, setCashCounts] = useState<Record<number, string>>({});
  const [declaredPesos, setDeclaredPesos] = useState("");
  const [paymentDeclarations, setPaymentDeclarations] = useState<Record<string, string>>({});
  const [paymentNotes, setPaymentNotes] = useState<Record<string, string>>({});
  const [notes, setNotes] = useState("");
  const [printReceipt, setPrintReceipt] = useState(true);
  const [loading, setLoading] = useState(false);
  const [loadingSummary, setLoadingSummary] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [pendingTicketsCount, setPendingTicketsCount] = useState(0);
  const [pendingItemsCount, setPendingItemsCount] = useState(0);
  const [ticketsPurged, setTicketsPurged] = useState(false);
  const [showMobileSummary, setShowMobileSummary] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const [methodCatalog, setMethodCatalog] = useState<PaymentMethod[]>([]);

  useEffect(() => {
    api.sync
      .getPaymentMethods()
      .then(setMethodCatalog)
      .catch((loadError: unknown) => console.warn("No se pudieron cargar los medios de pago:", loadError));
  }, []);

  const visualFor = (method: ShiftPaymentBreakdown) => {
    const key = method.code.trim().toLowerCase();
    const db = methodCatalog.find(
      (pm) => pm.code.toLowerCase() === key || pm.erpCode.toLowerCase() === key || pm.id === method.code
    );
    return resolvePaymentMethodVisual({
      code: db?.code ?? method.code,
      erpCode: db?.erpCode,
      name: db?.name ?? method.name,
      type: db?.type ?? method.paymentType,
      color: db?.color,
      imageUrl: db?.imageUrl,
    });
  };

  const checkPendingTickets = useCallback(() => {
    try {
      const raw = localStorage.getItem("pos_active_tickets");
      const parsed: unknown = raw ? JSON.parse(raw) : [];
      const tickets = Array.isArray(parsed) ? parsed.filter(isPendingTicket) : [];
      const withItems = tickets.filter(
        (ticket) =>
          (ticket.lines?.length ?? 0) > 0 ||
          Boolean(ticket.discountCents) ||
          Boolean(ticket.customer)
      );
      setPendingTicketsCount(withItems.length);
      setPendingItemsCount(
        withItems.reduce((total, ticket) => total + (ticket.lines?.length ?? 0), 0)
      );
      return withItems.length;
    } catch (loadError) {
      console.error("No se pudieron revisar las ventas pendientes:", loadError);
      setPendingTicketsCount(0);
      setPendingItemsCount(0);
      return 0;
    }
  }, []);

  const handlePurgeTickets = () => {
    try {
      localStorage.setItem(
        "pos_active_tickets",
        JSON.stringify([{ id: 1, name: "Ticket 1", lines: [] }])
      );
      localStorage.setItem("pos_active_ticket_id", "1");
      window.dispatchEvent(new CustomEvent("pos:reset-tickets"));
      setPendingTicketsCount(0);
      setPendingItemsCount(0);
      setTicketsPurged(true);
    } catch (purgeError) {
      console.error("No se pudieron borrar las ventas pendientes:", purgeError);
      setError(`No se pudieron borrar las ventas pendientes: ${String(purgeError)}`);
    }
  };

  useEffect(() => {
    checkPendingTickets();
    api.shifts
      .getShiftSummary()
      .then((data) => {
        setSummary(data);
        setLoadingSummary(false);
        setTimeout(() => inputRef.current?.focus(), 150);
      })
      .catch((loadError: unknown) => {
        setError(`No pudimos cargar el resumen del turno: ${String(loadError)}`);
        setLoadingSummary(false);
      });

    api.shifts
      .listCashMovements()
      .then(setCashMovements)
      .catch((loadError: unknown) => {
        console.error("No se pudieron cargar los movimientos de caja:", loadError);
        setMovementLoadError("No se pudieron cargar las entradas y salidas manuales.");
      });
  }, [checkPendingTickets]);

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !loading) {
        event.preventDefault();
        if (isBillCounterOpen) {
          setIsBillCounterOpen(false);
        } else {
          onCancel();
        }
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [onCancel, loading, isBillCounterOpen]);

  const countedCashCents = useMemo(
    () =>
      CASH_DENOMINATIONS.reduce(
        (total, denomination) =>
          total + denomination.value * (Number(cashCounts[denomination.value]) || 0) * 100,
        0
      ),
    [cashCounts]
  );

  const cashDeclaredCents = parsePesosToCents(declaredPesos);
  const expectedCashCents = summary?.expectedCashCents ?? 0;
  const cashDifferenceCents =
    cashDeclaredCents === null || Number.isNaN(cashDeclaredCents)
      ? null
      : cashDeclaredCents - expectedCashCents;

  const nonCashMethods = useMemo(() => {
    if (!summary) return [];
    const breakdown = summary.paymentBreakdown ?? [
      ...(summary.cardSalesCents > 0
        ? [
            {
              code: "card",
              name: "Tarjeta",
              paymentType: "TARJETA",
              amountCents: summary.cardSalesCents,
              txCount: 0,
            },
          ]
        : []),
      ...(summary.transferSalesCents > 0
        ? [
            {
              code: "transfer",
              name: "Transferencia",
              paymentType: "TRANSFERENCIA",
              amountCents: summary.transferSalesCents,
              txCount: 0,
            },
          ]
        : []),
      ...(summary.otherSalesCents > 0
        ? [
            {
              code: "other",
              name: "Otros medios",
              paymentType: "OTRO",
              amountCents: summary.otherSalesCents,
              txCount: 0,
            },
          ]
        : []),
    ];
    return breakdown.filter(isReconciliable);
  }, [summary]);

  const reconciliationRows = nonCashMethods.map((method) => {
    const rawDeclared = paymentDeclarations[method.code] ?? "";
    const declaredCents = parsePesosToCents(rawDeclared);
    const differenceCents =
      declaredCents === null || Number.isNaN(declaredCents)
        ? null
        : declaredCents - method.amountCents;
    return { method, rawDeclared, declaredCents, differenceCents };
  });

  const handleApplyBillCounter = () => {
    setDeclaredPesos(String(countedCashCents / 100));
    setError(null);
    setIsBillCounterOpen(false);
  };

  const handleClearBillCounter = () => {
    setCashCounts({});
  };

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!summary) return;

    if (cashDeclaredCents === null || Number.isNaN(cashDeclaredCents)) {
      setError("Escribe cuánto efectivo contaste en tu cajón (si está vacío, escribe 0).");
      return;
    }

    const paymentReconciliation: CloseShiftPaymentInput[] = [];
    for (const { method, rawDeclared, declaredCents, differenceCents } of reconciliationRows) {
      if (!rawDeclared.trim() && method.amountCents > 0) {
        setError(`Confirma el valor recibido en ${method.name}.`);
        return;
      }
      if (Number.isNaN(declaredCents)) {
        setError(`El valor escrito para ${method.name} no es válido.`);
        return;
      }
      if (declaredCents === null) continue;

      const reason = paymentNotes[method.code]?.trim();
      if (differenceCents !== 0 && !reason) {
        setError(`Cuéntanos brevemente por qué hay diferencia en ${method.name}.`);
        return;
      }
      paymentReconciliation.push({
        code: method.code,
        declaredCents,
        notes: reason || undefined,
      });
    }

    setError(null);
    setLoading(true);
    try {
      const closedShift = await api.shifts.closeShift({
        declaredCents: cashDeclaredCents,
        notes: notes.trim() || undefined,
        paymentReconciliation,
      });

      handlePurgeTickets();
      if (printReceipt) {
        try {
          await api.printers.printShiftTicket(closedShift.id, true);
        } catch (printError) {
          console.warn("No se pudo imprimir la tirilla de cierre:", printError);
          await modalAlert({
            title: "Caja cerrada — aviso de impresión",
            message: `La caja se cerró correctamente, pero no se pudo imprimir la tirilla:\n\n${String(printError)}`,
            confirmText: "Continuar",
            variant: "warning",
          });
        }
      }
      onShiftClosed(closedShift);
    } catch (closeError: unknown) {
      setError(String(closeError));
    } finally {
      setLoading(false);
    }
  };

  const visibleRows = reconciliationRows.filter(
    ({ method }) => method.amountCents > 0 || method.txCount > 0
  );
  const pendingDigital = visibleRows.filter(({ rawDeclared }) => !rawDeclared.trim()).length;
  const totalNonCashCents = visibleRows.reduce((acc, row) => acc + row.method.amountCents, 0);

  const markAsMatching = (code: string, amountCents: number) => {
    setPaymentDeclarations((current) => ({ ...current, [code]: String(amountCents / 100) }));
    setError(null);
  };
  const markAllMatching = () => {
    setPaymentDeclarations((current) => {
      const next = { ...current };
      for (const { method } of visibleRows) next[method.code] = String(method.amountCents / 100);
      return next;
    });
    setError(null);
  };

  const cashReady = cashDeclaredCents !== null && !Number.isNaN(cashDeclaredCents);
  const canClose = !loading && cashReady && pendingDigital === 0;
  const cashierSales = summary?.cashierSales ?? [];
  const openedTime = formatShortTime(summary?.openedAt);

  const statusTone = (diff: number | null) =>
    diff === null
      ? "border-slate-200 bg-slate-50 text-slate-500 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-400"
      : diff === 0
        ? "border-emerald-300 bg-emerald-50 text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-300"
        : diff > 0
          ? "border-amber-300 bg-amber-50 text-amber-800 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-300"
          : "border-rose-300 bg-rose-50 text-rose-800 dark:border-rose-800 dark:bg-rose-950/40 dark:text-rose-300";

  const statusText = (diff: number | null) =>
    diff === null
      ? "Escribe el efectivo contado"
      : diff === 0
        ? "✓ ¡Tu caja está cuadrada! ($ 0)"
        : diff < 0
          ? `Faltan ${formatCents(Math.abs(diff))}`
          : `Sobran ${formatCents(diff)}`;

  return (
    <div className="fixed inset-0 z-50 flex h-[100dvh] w-screen flex-col overflow-hidden bg-slate-100 dark:bg-[#0a0e18]">
      <div role="dialog" aria-modal="true" aria-labelledby="modal-headline" className="flex h-full w-full flex-col">
        {/* CABECERA COMPACTA */}
        <header className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-white px-4 py-2.5 sm:px-5 dark:border-white/10 dark:bg-[#101726]">
          <div className="flex items-center gap-3 min-w-0">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-emerald-100 text-sm font-black text-emerald-700 dark:bg-emerald-950 dark:text-emerald-300">
              ✓
            </div>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h1 id="modal-headline" className="text-base font-black text-slate-900 dark:text-white leading-tight">
                  Cerrar caja
                </h1>
                {summary && (
                  <span className="rounded-full bg-indigo-50 px-2.5 py-0.5 text-xs font-semibold text-indigo-700 dark:bg-indigo-950/70 dark:text-indigo-300">
                    Abrió: {summary.userName}{openedTime ? ` (${openedTime})` : ""}
                  </span>
                )}
              </div>
              {summary && (
                <p className="truncate text-xs text-slate-500 dark:text-slate-400">
                  {summary.salesCount} {summary.salesCount === 1 ? "venta" : "ventas"} en el turno · Total vendido:{" "}
                  <strong className="font-mono text-slate-800 dark:text-slate-200">{formatCents(summary.totalSalesCents)}</strong>
                </p>
              )}
            </div>
          </div>

          <div className="flex items-center gap-2">
            {summary && (
              <button
                type="button"
                onClick={() => setShowMobileSummary((prev) => !prev)}
                className="md:hidden rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-bold text-slate-700 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
              >
                {showMobileSummary ? "← Ver pasos" : "Ver resumen"}
              </button>
            )}
            <button
              type="button"
              onClick={onCancel}
              disabled={loading}
              className="rounded-lg border border-slate-200 px-3 py-1.5 text-xs font-bold text-slate-600 hover:bg-slate-100 disabled:opacity-50 dark:border-white/10 dark:text-slate-300 dark:hover:bg-slate-800 cursor-pointer"
            >
              ← Volver <kbd className="ml-1 font-mono text-[11px] opacity-75">Esc</kbd>
            </button>
          </div>
        </header>

        {error && (
          <div role="alert" className="mx-4 mt-2 shrink-0 rounded-xl border border-rose-300 bg-rose-50 px-3.5 py-2 text-xs font-semibold text-rose-800 dark:border-rose-800 dark:bg-rose-950/50 dark:text-rose-200">
            {error}
          </div>
        )}

        {loadingSummary ? (
          <div className="flex flex-1 items-center justify-center text-sm text-slate-500">Calculando el resumen del turno…</div>
        ) : summary ? (
          <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
            {pendingTicketsCount > 0 && !ticketsPurged && (
              <div className="mx-4 mt-2 flex shrink-0 items-center justify-between gap-3 rounded-xl border border-amber-300 bg-amber-50 px-3.5 py-1.5 text-xs text-amber-900 dark:border-amber-700 dark:bg-amber-950/30 dark:text-amber-200">
                <span>
                  Tienes {pendingTicketsCount} venta(s) sin cobrar ({pendingItemsCount} productos). Se borrarán al cerrar.
                </span>
                <button type="button" onClick={handlePurgeTickets} className="font-bold underline cursor-pointer shrink-0">
                  Borrar ahora
                </button>
              </div>
            )}

            {/* CUERPO 2 COLUMNAS FIJAS A PANTALLA COMPLETA (NUNCA EMPUJA EL RESUMEN ABAJO EN >= md) */}
            <div className="grid min-h-0 flex-1 grid-cols-1 gap-3.5 overflow-hidden p-3 sm:p-4 md:grid-cols-[1.25fr_0.95fr]">
              {/* COLUMNA IZQUIERDA: PASO 1 (EFECTIVO) + PASO 2 (TARJETAS Y TRANSFERENCIAS) */}
              <div className={`${showMobileSummary ? "hidden md:flex" : "flex"} min-h-0 flex-col gap-3 overflow-y-auto pr-0.5`}>
                {/* PASO 1: EFECTIVO */}
                <section className="shrink-0 rounded-2xl border border-slate-200 bg-white p-4 space-y-3 dark:border-white/10 dark:bg-[#101726]">
                  <div className="flex items-center gap-2.5">
                    <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-emerald-600 text-xs font-black text-white">1</span>
                    <div>
                      <h2 className="text-sm font-black text-slate-900 dark:text-white leading-tight">
                        Efectivo en tu cajón
                      </h2>
                      <p className="text-xs text-slate-500 dark:text-slate-400">
                        Escribe cuánto dinero en efectivo contaste o usa el contador.
                      </p>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                    <div className="flex flex-col justify-center rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2 dark:border-slate-800 dark:bg-slate-900">
                      <span className="text-xs text-slate-500 dark:text-slate-400">Debe haber en caja</span>
                      <strong className="font-mono text-lg font-black text-slate-900 dark:text-white tabular-nums">
                        {formatCents(expectedCashCents)}
                      </strong>
                    </div>

                    <div className="flex flex-col justify-center rounded-xl border-2 border-emerald-400 bg-white px-3 py-1.5 focus-within:ring-2 focus-within:ring-emerald-500/25 dark:border-emerald-700 dark:bg-slate-950">
                      <label htmlFor="cash-input" className="text-xs font-bold text-slate-600 dark:text-slate-300">
                        ¿Cuánto efectivo contaste?
                      </label>
                      <div className="flex items-center gap-1">
                        <span className="font-mono text-base font-black text-slate-400">$</span>
                        <input
                          id="cash-input"
                          ref={inputRef}
                          type="number"
                          min="0"
                          step="0.01"
                          inputMode="decimal"
                          required
                          value={declaredPesos}
                          onChange={(event) => {
                            setDeclaredPesos(event.target.value);
                            setError(null);
                          }}
                          placeholder="0"
                          className="w-full bg-transparent font-mono text-lg font-black text-slate-900 outline-none [appearance:textfield] dark:text-white [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                        />
                      </div>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() => {
                          setError(null);
                          setIsBillCounterOpen(true);
                        }}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-slate-50 px-3 py-1.5 text-xs font-bold text-slate-700 hover:border-emerald-500 hover:bg-emerald-50 hover:text-emerald-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:border-emerald-600 cursor-pointer transition-colors"
                      >
                        <span>💵</span>
                        <span>Contar billetes y monedas</span>
                      </button>
                      <span className="hidden text-xs text-slate-400 sm:inline">Abre calculadora</span>
                    </div>

                    <div className={`rounded-full border px-3 py-1 text-xs font-bold ${statusTone(cashDifferenceCents)}`}>
                      {statusText(cashDifferenceCents)}
                    </div>
                  </div>

                  {cashMovements.length > 0 && (
                    <div className="border-t border-slate-100 pt-2 dark:border-slate-800">
                      <button
                        type="button"
                        onClick={() => setShowMovements((visible) => !visible)}
                        className="text-xs font-semibold text-slate-500 hover:text-emerald-700 dark:text-slate-400 cursor-pointer"
                      >
                        {showMovements ? "Ocultar" : "Ver"} entradas y gastos del turno ({cashMovements.length})
                      </button>
                      {showMovements && (
                        <div className="mt-1.5 max-h-24 divide-y divide-slate-100 overflow-y-auto text-xs dark:divide-slate-800">
                          {cashMovements.map((movement) => (
                            <div key={movement.id} className="flex justify-between gap-2 py-1">
                              <span className="truncate text-slate-600 dark:text-slate-300">{movement.reason}</span>
                              <strong className="font-mono shrink-0">
                                {movement.kind === "IN" ? "+" : "−"}{formatCents(movement.amountCents)}
                              </strong>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                  {movementLoadError && <p className="text-xs text-amber-700">{movementLoadError}</p>}
                </section>

                {/* PASO 2: TARJETAS Y TRANSFERENCIAS */}
                <section className="flex min-h-0 flex-1 flex-col gap-2.5 rounded-2xl border border-slate-200 bg-white p-4 dark:border-white/10 dark:bg-[#101726]">
                  <div className="flex items-center justify-between gap-2 shrink-0">
                    <div className="flex items-center gap-2.5">
                      <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-sky-600 text-xs font-black text-white">2</span>
                      <div>
                        <h2 className="text-sm font-black text-slate-900 dark:text-white leading-tight">
                          Tarjetas y transferencias
                        </h2>
                        <p className="text-xs text-slate-500 dark:text-slate-400">
                          Revisa que coincidan con el datáfono y tu celular (Nequi, Daviplata, banco).
                        </p>
                      </div>
                    </div>
                    {visibleRows.length > 1 && pendingDigital > 0 && (
                      <button
                        type="button"
                        onClick={markAllMatching}
                        className="shrink-0 rounded-lg border border-sky-300 bg-sky-50 px-2.5 py-1 text-xs font-bold text-sky-700 hover:bg-sky-100 dark:border-sky-800 dark:bg-sky-950/50 dark:text-sky-300 cursor-pointer"
                      >
                        ✓ Todo coincide
                      </button>
                    )}
                  </div>

                  <div className="min-h-0 flex-1 space-y-2 overflow-y-auto pr-0.5">
                    {visibleRows.length === 0 ? (
                      <div className="flex h-full min-h-[96px] flex-col items-center justify-center rounded-xl bg-slate-50 p-4 text-center dark:bg-slate-900">
                        <p className="text-lg text-emerald-600 font-black">✓</p>
                        <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
                          En este turno no hubo pagos con tarjeta ni transferencias.
                        </p>
                      </div>
                    ) : (
                      visibleRows.map(({ method, rawDeclared, differenceCents }) => {
                        const visual = visualFor(method);
                        return (
                          <div
                            key={method.code}
                            className="rounded-xl border p-2.5"
                            style={{ borderColor: visual.borderTint, backgroundColor: visual.bgTint }}
                          >
                            <div className="flex flex-wrap items-center gap-2.5">
                              <span className="flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-white p-1 shadow-xs dark:bg-slate-900">
                                <img
                                  src={visual.logoSrc}
                                  alt={method.name}
                                  onError={(event) => {
                                    if (event.currentTarget.src !== visual.fallbackLogoSrc) {
                                      event.currentTarget.src = visual.fallbackLogoSrc;
                                    }
                                  }}
                                  className="h-full w-full object-contain"
                                />
                              </span>
                              <div className="min-w-0 flex-1">
                                <p className="truncate text-xs font-bold text-slate-900 dark:text-white">{method.name}</p>
                                <p className="text-xs text-slate-500 dark:text-slate-400">
                                  Registrado: <strong className="font-mono text-slate-800 dark:text-slate-200">{formatCents(method.amountCents)}</strong>
                                </p>
                              </div>
                              {rawDeclared.trim() === "" ? (
                                <button
                                  type="button"
                                  onClick={() => markAsMatching(method.code, method.amountCents)}
                                  className="rounded-lg bg-emerald-600 px-2.5 py-1.5 text-xs font-bold text-white hover:bg-emerald-700 cursor-pointer"
                                >
                                  ✓ Coincide
                                </button>
                              ) : (
                                <span className={`rounded-lg border px-2 py-1 text-xs font-bold ${statusTone(differenceCents)}`}>
                                  {differenceCents === 0 ? "✓ Coincide" : statusText(differenceCents)}
                                </span>
                              )}
                              <label className="sr-only" htmlFor={`payment-${method.code}`}>
                                Valor recibido en {method.name}
                              </label>
                              <input
                                id={`payment-${method.code}`}
                                type="number"
                                min="0"
                                step="0.01"
                                inputMode="decimal"
                                required={method.amountCents > 0}
                                value={rawDeclared}
                                onChange={(event) => {
                                  setPaymentDeclarations((current) => ({ ...current, [method.code]: event.target.value }));
                                  setError(null);
                                }}
                                placeholder="Otro valor"
                                className="w-28 rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-right font-mono text-xs font-bold text-slate-900 outline-none focus:border-emerald-500 dark:border-slate-700 dark:bg-slate-950 dark:text-white"
                              />
                            </div>
                            {differenceCents !== null && differenceCents !== 0 && (
                              <input
                                type="text"
                                maxLength={250}
                                required
                                value={paymentNotes[method.code] ?? ""}
                                onChange={(event) => {
                                  setPaymentNotes((current) => ({ ...current, [method.code]: event.target.value }));
                                  setError(null);
                                }}
                                placeholder="¿Por qué no coincide este valor?"
                                className="mt-2 w-full rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs text-slate-900 outline-none focus:border-rose-400 dark:border-rose-900 dark:bg-rose-950/30 dark:text-white"
                              />
                            )}
                          </div>
                        );
                      })
                    )}
                  </div>
                </section>
              </div>

              {/* COLUMNA DERECHA: RESUMEN DE TU TURNO (SIEMPRE VISIBLE A LA DERECHA) */}
              <aside className={`${showMobileSummary ? "flex" : "hidden md:flex"} min-h-0 flex-col overflow-hidden rounded-2xl border border-slate-200 border-t-4 border-t-amber-500 bg-white shadow-xs dark:border-slate-700 dark:border-t-amber-500 dark:bg-[#101726]`}>
                <div className="flex shrink-0 items-center justify-between border-b border-slate-200 px-4 py-2.5 dark:border-slate-800">
                  <div>
                    <p className="text-sm font-black text-slate-900 dark:text-white leading-tight">Resumen de tu turno</p>
                    <p className="text-[11px] text-slate-500 dark:text-slate-400">
                      {summary.folio}{openedTime ? ` · Inicio ${openedTime}` : ""}
                    </p>
                  </div>
                  <span className="rounded-md border border-slate-200 bg-slate-50 px-2 py-0.5 font-mono text-xs font-bold text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300">
                    {summary.salesCount} {summary.salesCount === 1 ? "venta" : "ventas"}
                  </span>
                </div>

                <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-4 py-3 text-xs text-slate-800 dark:text-slate-200">
                  {/* EQUIPO DEL TURNO */}
                  <div className="rounded-xl border border-slate-200 bg-slate-50/90 p-2.5 space-y-1.5 dark:border-slate-800 dark:bg-slate-900/70">
                    <p className="text-[10px] font-black uppercase tracking-wider text-slate-500 dark:text-slate-400">
                      Equipo en este turno
                    </p>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-slate-500 dark:text-slate-400">🔑 Abrió el turno:</span>
                      <strong className="truncate font-bold text-slate-900 dark:text-white">
                        {summary.userName}{openedTime ? ` · ${openedTime}` : ""}
                      </strong>
                    </div>
                    <div className="border-t border-slate-200/80 pt-1.5 space-y-1 dark:border-slate-800">
                      <span className="block text-slate-500 dark:text-slate-400">👥 Cajeros con ventas:</span>
                      {cashierSales.length === 0 ? (
                        <p className="text-[11px] italic text-slate-400">Aún sin ventas registradas en este turno.</p>
                      ) : (
                        cashierSales.map((cashier) => (
                          <div
                            key={`${cashier.userId ?? "anon"}-${cashier.userName}`}
                            className="flex items-center justify-between gap-2"
                          >
                            <span className="truncate font-semibold text-slate-800 dark:text-slate-200">
                              • {cashier.userName}{" "}
                              <span className="font-normal text-slate-500 dark:text-slate-400">
                                ({cashier.salesCount} {cashier.salesCount === 1 ? "venta" : "ventas"})
                              </span>
                            </span>
                            <span className="shrink-0 font-mono font-bold tabular-nums text-slate-900 dark:text-white">
                              {formatCents(cashier.totalSalesCents)}
                            </span>
                          </div>
                        ))
                      )}
                    </div>
                  </div>

                  {/* DINERO EN EFECTIVO */}
                  <LedgerGroup title="Dinero en efectivo">
                    <LedgerLine label="Dinero con el que abriste" cents={summary.openingCents} />
                    <LedgerLine label="+ Ventas en efectivo" cents={summary.cashSalesCents} />
                    <LedgerLine label="+ Pagos de fiado en efectivo" cents={summary.customerPaymentsCashCents} />
                    <LedgerLine label="+ Dinero que ingresó" cents={summary.cashInCents ?? 0} />
                    <LedgerLine label="− Dinero devuelto a clientes" cents={-(summary.cashReturnsCents ?? 0)} />
                    <LedgerLine label="− Gastos o retiros de caja" cents={-(summary.cashOutCents ?? 0)} />
                    <LedgerLine label="Total que debe haber" cents={expectedCashCents} total />
                    <LedgerLine label="Lo que contaste" cents={cashReady ? (cashDeclaredCents ?? 0) : null} />
                  </LedgerGroup>

                  <div className={`flex items-center justify-between rounded-xl border px-3 py-2 text-xs font-black ${statusTone(cashDifferenceCents)}`}>
                    <span>Resultado</span>
                    <span className="font-mono tabular-nums">
                      {cashDifferenceCents === null
                        ? "Pendiente"
                        : cashDifferenceCents === 0
                          ? "Cuadrada ($ 0)"
                          : cashDifferenceCents > 0
                            ? `Sobran ${formatCents(cashDifferenceCents)}`
                            : `Faltan ${formatCents(Math.abs(cashDifferenceCents))}`}
                    </span>
                  </div>

                  {(summary.manualDrawerOpens ?? 0) > 0 && (
                    <div
                      className={`flex items-center justify-between rounded-xl border px-3 py-2 text-xs font-bold ${
                        (summary.manualDrawerOpens ?? 0) >= 5
                          ? "bg-amber-50 border-amber-300 text-amber-800 dark:bg-amber-950/40 dark:border-amber-700 dark:text-amber-300"
                          : "bg-slate-50 border-slate-200 text-slate-700 dark:bg-slate-900 dark:border-slate-700 dark:text-slate-300"
                      }`}
                    >
                      <span>💵 Aperturas manuales de cajón (Shift+F8)</span>
                      <span className="font-mono font-black tabular-nums">
                        {summary.manualDrawerOpens}
                      </span>
                    </div>
                  )}

                  {/* OTROS MEDIOS Y FIADO */}
                  <LedgerGroup title="Otros pagos y fiado">
                    <LedgerLine label="Tarjetas y transferencias" cents={totalNonCashCents} />
                    {summary.customerPaymentsOtherCents > 0 && (
                      <LedgerLine label="Pagos de fiado (tarjeta/transf.)" cents={summary.customerPaymentsOtherCents} />
                    )}
                    <LedgerLine label="Fiado hoy (no entra a caja)" cents={summary.creditSalesCents ?? 0} />
                  </LedgerGroup>
                </div>

                <div className="flex shrink-0 items-center justify-between border-t border-slate-200 bg-slate-50 px-4 py-2.5 dark:border-slate-800 dark:bg-slate-950">
                  <span className="text-xs font-bold uppercase tracking-wide text-slate-600 dark:text-slate-300">Total vendido</span>
                  <strong className="font-mono text-lg font-black text-slate-900 dark:text-white tabular-nums">
                    {formatCents(summary.totalSalesCents)}
                  </strong>
                </div>
              </aside>
            </div>

            {/* FOOTER COMPACTO */}
            <footer className="flex shrink-0 flex-wrap items-center gap-3 border-t border-slate-200 bg-white px-4 py-2.5 sm:px-5 dark:border-white/10 dark:bg-[#101726]">
              <input
                type="text"
                maxLength={250}
                value={notes}
                onChange={(event) => setNotes(event.target.value)}
                placeholder="¿Alguna novedad en tu turno? (opcional)"
                aria-label="Novedad o comentario del turno"
                className="min-w-[13rem] flex-1 rounded-xl border border-slate-300 bg-slate-50 px-3 py-2 text-xs text-slate-900 outline-none focus:border-emerald-500 focus:bg-white dark:border-slate-700 dark:bg-slate-950 dark:text-white"
              />
              <label className="flex items-center gap-1.5 text-xs font-semibold text-slate-600 dark:text-slate-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={printReceipt}
                  onChange={(event) => setPrintReceipt(event.target.checked)}
                  className="h-4 w-4 accent-emerald-600"
                />
                Imprimir tirilla de cierre
              </label>
              <button
                type="submit"
                disabled={!canClose}
                className="rounded-xl bg-emerald-600 px-5 py-2 text-sm font-black text-white shadow-sm hover:bg-emerald-700 disabled:cursor-not-allowed disabled:opacity-50 cursor-pointer"
              >
                {loading
                  ? "Cerrando…"
                  : !cashReady
                    ? "Falta contar el efectivo"
                    : pendingDigital > 0
                      ? `Faltan ${pendingDigital} pago(s)`
                      : "✓ Confirmar y cerrar caja"}
              </button>
            </footer>
          </form>
        ) : null}
      </div>

      {/* MODAL CONTADOR DE BILLETES Y MONEDAS */}
      {isBillCounterOpen && (
        <div
          className="fixed inset-0 z-[60] flex items-center justify-center bg-slate-950/60 p-4 backdrop-blur-xs"
          onClick={() => setIsBillCounterOpen(false)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-label="Contar billetes y monedas"
            onClick={(event) => event.stopPropagation()}
            className="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-4 shadow-2xl space-y-3 dark:border-slate-700 dark:bg-slate-900"
          >
            <div className="flex items-center justify-between border-b border-slate-200 pb-2.5 dark:border-slate-800">
              <div>
                <h3 className="text-sm font-black text-slate-900 dark:text-white">
                  💵 Contar billetes y monedas
                </h3>
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  Escribe cuántos tienes de cada denominación
                </p>
              </div>
              <button
                type="button"
                onClick={() => setIsBillCounterOpen(false)}
                className="rounded-lg p-1 text-sm font-bold text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-slate-800 dark:hover:text-white cursor-pointer"
              >
                ✕
              </button>
            </div>

            <div className="grid max-h-[55vh] grid-cols-2 gap-2 overflow-y-auto pr-0.5">
              {CASH_DENOMINATIONS.map((denomination) => (
                <label
                  key={denomination.value}
                  className="flex items-center justify-between gap-2 rounded-xl border border-slate-200 bg-slate-50 px-2.5 py-1.5 dark:border-slate-700 dark:bg-slate-950"
                >
                  <span className="font-mono text-xs font-bold text-slate-700 dark:text-slate-200">
                    {denomination.label}
                  </span>
                  <input
                    type="number"
                    min="0"
                    step="1"
                    inputMode="numeric"
                    aria-label={`Cantidad de ${denomination.label}`}
                    value={cashCounts[denomination.value] ?? ""}
                    placeholder="0"
                    onKeyDown={(event) => {
                      if (event.key === "Enter") event.preventDefault();
                    }}
                    onChange={(event) => {
                      const count = event.target.value;
                      if (count === "" || (/^\d+$/.test(count) && Number(count) <= 999999)) {
                        setCashCounts((current) => ({ ...current, [denomination.value]: count }));
                      }
                    }}
                    className="w-16 rounded-lg border border-slate-300 bg-white px-2 py-1 text-right font-mono text-xs font-bold text-slate-900 outline-none [appearance:textfield] focus:border-emerald-500 dark:border-slate-700 dark:bg-slate-900 dark:text-white [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                  />
                </label>
              ))}
            </div>

            <div className="flex items-center justify-between gap-3 border-t border-slate-200 pt-3 dark:border-slate-800">
              <div>
                <span className="block text-[11px] text-slate-500 dark:text-slate-400">Total contado</span>
                <strong className="font-mono text-lg font-black text-emerald-600 dark:text-emerald-400 tabular-nums">
                  {formatCents(countedCashCents)}
                </strong>
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleClearBillCounter}
                  className="rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-bold text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800 cursor-pointer"
                >
                  Limpiar
                </button>
                <button
                  type="button"
                  onClick={handleApplyBillCounter}
                  className="rounded-lg bg-emerald-600 px-4 py-1.5 text-xs font-black text-white hover:bg-emerald-700 cursor-pointer"
                >
                  Usar este total
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function LedgerGroup({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div>
      <p className="mb-1 border-b border-slate-200 pb-0.5 text-[10px] font-black uppercase tracking-wider text-slate-500 dark:border-slate-800 dark:text-slate-400">
        {title}
      </p>
      <div className="space-y-0.5">{children}</div>
    </div>
  );
}

function LedgerLine({
  label,
  cents,
  total = false,
}: {
  label: string;
  cents: number | null;
  total?: boolean;
}) {
  const value =
    cents === null
      ? "—"
      : cents < 0
        ? `−${formatCents(Math.abs(cents))}`
        : formatCents(cents);
  return (
    <div
      className={`flex items-baseline justify-between gap-3 py-0.5 ${
        total ? "mt-1 border-t border-slate-300 pt-1 font-black text-slate-900 dark:border-slate-700 dark:text-white" : ""
      }`}
    >
      <span className={`truncate ${total ? "" : "text-slate-600 dark:text-slate-300"}`}>{label}</span>
      <span className={`shrink-0 font-mono tabular-nums ${cents !== null && cents < 0 ? "text-rose-600 dark:text-rose-400" : ""}`}>
        {value}
      </span>
    </div>
  );
}
