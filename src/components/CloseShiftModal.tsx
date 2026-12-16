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


export function CloseShiftModal({ onShiftClosed, onCancel }: CloseShiftModalProps) {
  const { alert: modalAlert } = useModals();
  const [summary, setSummary] = useState<ShiftSummary | null>(null);
  const [cashMovements, setCashMovements] = useState<CashMovement[]>([]);
  const [showMovements, setShowMovements] = useState(false);
  const [movementLoadError, setMovementLoadError] = useState<string | null>(null);
  const [cashCountEnabled, setCashCountEnabled] = useState(false);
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
        setError(`Error al cargar resumen del turno: ${String(loadError)}`);
        setLoadingSummary(false);
      });

    api.shifts
      .listCashMovements()
      .then(setCashMovements)
      .catch((loadError: unknown) => {
        console.error("No se pudieron cargar los movimientos de caja:", loadError);
        setMovementLoadError("No se pudieron cargar los movimientos manuales.");
      });
  }, [checkPendingTickets]);

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !loading) {
        event.preventDefault();
        onCancel();
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [onCancel, loading]);

  const countedCashCents = useMemo(
    () =>
      CASH_DENOMINATIONS.reduce(
        (total, denomination) =>
          total + denomination.value * (Number(cashCounts[denomination.value]) || 0) * 100,
        0
      ),
    [cashCounts]
  );
  const hasCashCountEntry = CASH_DENOMINATIONS.some(({ value }) =>
    Boolean(cashCounts[value]?.trim())
  );
  const cashDeclaredCents = cashCountEnabled
    ? hasCashCountEntry
      ? countedCashCents
      : null
    : parsePesosToCents(declaredPesos);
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

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!summary) return;

    if (cashCountEnabled && !hasCashCountEntry) {
      setError("Ingresa la cantidad de al menos una denominación; si no tienes efectivo, escribe 0.");
      return;
    }
    if (cashDeclaredCents === null || Number.isNaN(cashDeclaredCents)) {
      setError("Ingresa un valor de efectivo válido y no negativo.");
      return;
    }

    const paymentReconciliation: CloseShiftPaymentInput[] = [];
    for (const { method, rawDeclared, declaredCents, differenceCents } of reconciliationRows) {
      if (!rawDeclared.trim() && method.amountCents > 0) {
        setError(`Ingresa el valor verificado para ${method.name}.`);
        return;
      }
      if (Number.isNaN(declaredCents)) {
        setError(`El valor verificado para ${method.name} no es válido.`);
        return;
      }
      if (declaredCents === null) continue;

      const reason = paymentNotes[method.code]?.trim();
      if (differenceCents !== 0 && !reason) {
        setError(`Justifica la diferencia reportada para ${method.name}.`);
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
          console.warn("No se pudo imprimir el comprobante Z de cierre:", printError);
          await modalAlert({
            title: "Turno cerrado — aviso de impresión",
            message: `El turno se cerró correctamente, pero no se pudo imprimir el comprobante Z:\n\n${String(printError)}`,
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

  const statusTone = (diff: number | null) =>
    diff === null
      ? "border-slate-200 bg-slate-50 text-slate-500 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-400"
      : diff === 0
        ? "border-emerald-300 bg-emerald-50 text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-300"
        : "border-rose-300 bg-rose-50 text-rose-800 dark:border-rose-800 dark:bg-rose-950/40 dark:text-rose-300";

  const statusText = (diff: number | null) =>
    diff === null
      ? "Pendiente"
      : diff === 0
        ? "✓ Cuadra"
        : diff < 0
          ? `Falta ${formatCents(Math.abs(diff))}`
          : `Sobra ${formatCents(diff)}`;

  return (
    <div className="fixed inset-0 z-50 flex h-[100dvh] flex-col overflow-hidden bg-slate-100 dark:bg-[#0a0e18]">
      <div role="dialog" aria-modal="true" aria-labelledby="modal-headline" className="flex h-full w-full flex-col">
        <header className="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 bg-white px-6 py-3 dark:border-white/10 dark:bg-[#101726]">
          <div className="min-w-0">
            <h1 id="modal-headline" className="text-xl font-black text-slate-900 dark:text-white">
              Cerrar caja
            </h1>
            {summary && (
              <p className="truncate text-sm text-slate-500 dark:text-slate-400">
                {summary.userName} · {summary.salesCount} ventas · Total vendido{" "}
                <strong className="text-slate-700 dark:text-slate-200">{formatCents(summary.totalSalesCents)}</strong>
              </p>
            )}
          </div>
          <button
            type="button"
            onClick={onCancel}
            disabled={loading}
            className="rounded-xl border border-slate-200 px-4 py-2 text-sm font-semibold text-slate-600 hover:bg-slate-100 disabled:opacity-50 dark:border-white/10 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            Volver <kbd className="ml-1 font-mono text-xs">Esc</kbd>
          </button>
        </header>

        {error && (
          <div role="alert" className="mx-6 mt-3 rounded-xl border border-rose-300 bg-rose-50 px-4 py-2.5 text-sm font-medium text-rose-800 dark:border-rose-800 dark:bg-rose-950/50 dark:text-rose-200">
            {error}
          </div>
        )}

        {loadingSummary ? (
          <div className="flex flex-1 items-center justify-center text-slate-500">Calculando el turno…</div>
        ) : summary ? (
          <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
            {pendingTicketsCount > 0 && !ticketsPurged && (
              <div className="mx-6 mt-3 flex items-center justify-between gap-3 rounded-xl border border-amber-300 bg-amber-50 px-4 py-2 text-sm text-amber-900 dark:border-amber-700 dark:bg-amber-950/30 dark:text-amber-200">
                <span>
                  Tienes {pendingTicketsCount} venta(s) sin cobrar ({pendingItemsCount} productos). Se borrarán al cerrar.
                </span>
                <button type="button" onClick={handlePurgeTickets} className="font-bold underline">
                  Borrar ahora
                </button>
              </div>
            )}

            <div className="grid min-h-0 flex-1 grid-cols-1 gap-4 overflow-y-auto p-6 lg:grid-cols-2 xl:grid-cols-[1fr_1fr_0.85fr]">
              {/* PASO 1: EFECTIVO */}
              <section className="flex flex-col gap-4 rounded-2xl border border-slate-200 bg-white p-5 dark:border-white/10 dark:bg-[#101726]">
                <div className="flex items-center gap-3">
                  <span className="flex h-8 w-8 items-center justify-center rounded-full bg-emerald-600 text-sm font-black text-white">1</span>
                  <div>
                    <h2 className="text-lg font-bold text-slate-900 dark:text-white">Cuenta el efectivo del cajón</h2>
                    <p className="text-sm text-slate-500 dark:text-slate-400">Escribe cuánto dinero hay en total.</p>
                  </div>
                </div>

                <div className="flex items-center justify-between rounded-xl bg-slate-50 px-4 py-3 dark:bg-slate-900">
                  <span className="text-sm text-slate-600 dark:text-slate-300">Debería haber</span>
                  <strong className="font-mono text-2xl font-black text-slate-900 dark:text-white">
                    {formatCents(expectedCashCents)}
                  </strong>
                </div>

                <label htmlFor="cash-input" className="text-sm font-semibold text-slate-700 dark:text-slate-200">
                  ¿Cuánto contaste?
                </label>
                <div className="flex items-center rounded-xl border-2 border-emerald-400 bg-white px-4 py-2 focus-within:ring-4 focus-within:ring-emerald-500/20 dark:border-emerald-700 dark:bg-slate-950">
                  <span className="mr-2 font-mono text-3xl font-bold text-slate-400">$</span>
                  <input
                    id="cash-input"
                    ref={inputRef}
                    type="number"
                    min="0"
                    step="0.01"
                    inputMode="decimal"
                    required={!cashCountEnabled}
                    readOnly={cashCountEnabled}
                    value={cashCountEnabled ? (hasCashCountEntry ? String(countedCashCents / 100) : "") : declaredPesos}
                    onChange={(event) => {
                      setDeclaredPesos(event.target.value);
                      setError(null);
                    }}
                    placeholder="0"
                    className="w-full bg-transparent font-mono text-3xl font-black text-slate-900 outline-none [appearance:textfield] dark:text-white [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                  />
                </div>

                <button
                  type="button"
                  aria-pressed={cashCountEnabled}
                  onClick={() => {
                    setError(null);
                    setCashCountEnabled((enabled) => !enabled);
                  }}
                  className="self-start text-sm font-semibold text-emerald-700 hover:underline dark:text-emerald-300"
                >
                  {cashCountEnabled ? "← Escribir el total directamente" : "Prefiero contar billete por billete →"}
                </button>

                {cashCountEnabled && (
                  <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                    {CASH_DENOMINATIONS.map((denomination) => (
                      <label key={denomination.value} className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 px-3 py-1.5 dark:border-slate-700">
                        <span className="text-sm font-semibold text-slate-600 dark:text-slate-300">{denomination.label}</span>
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
                              setError(null);
                            }
                          }}
                          className="w-20 rounded-md border border-slate-300 bg-slate-50 px-2 py-1.5 text-right font-mono text-base font-bold text-slate-900 outline-none [appearance:textfield] focus:border-emerald-500 dark:border-slate-700 dark:bg-slate-950 dark:text-white [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                        />
                      </label>
                    ))}
                  </div>
                )}

                <div className={`rounded-xl border px-4 py-3 text-center text-lg font-bold ${statusTone(cashDifferenceCents)}`}>
                  {cashDifferenceCents === null ? "Escribe el valor contado" : statusText(cashDifferenceCents)}
                </div>

                {cashMovements.length > 0 && (
                  <div>
                    <button
                      type="button"
                      onClick={() => setShowMovements((visible) => !visible)}
                      className="text-sm text-slate-500 hover:text-emerald-700 dark:text-slate-400"
                    >
                      {showMovements ? "Ocultar" : "Ver"} entradas y salidas de dinero ({cashMovements.length})
                    </button>
                    {showMovements && (
                      <div className="mt-2 max-h-28 divide-y divide-slate-100 overflow-y-auto text-sm dark:divide-slate-800">
                        {cashMovements.map((movement) => (
                          <div key={movement.id} className="flex justify-between gap-2 py-1">
                            <span className="truncate text-slate-600 dark:text-slate-300">{movement.reason}</span>
                            <strong className="font-mono">
                              {movement.kind === "IN" ? "+" : "-"}{formatCents(movement.amountCents)}
                            </strong>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                )}
                {movementLoadError && <p className="text-xs text-amber-700">{movementLoadError}</p>}
              </section>

              {/* PASO 2: OTROS PAGOS */}
              <section className="flex min-h-0 flex-col gap-3 rounded-2xl border border-slate-200 bg-white p-5 dark:border-white/10 dark:bg-[#101726]">
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-3">
                    <span className="flex h-8 w-8 items-center justify-center rounded-full bg-sky-600 text-sm font-black text-white">2</span>
                    <div>
                      <h2 className="text-lg font-bold text-slate-900 dark:text-white">Revisa los otros pagos</h2>
                      <p className="text-sm text-slate-500 dark:text-slate-400">Compara con el datáfono o la app del banco.</p>
                    </div>
                  </div>
                  {visibleRows.length > 1 && pendingDigital > 0 && (
                    <button
                      type="button"
                      onClick={markAllMatching}
                      className="shrink-0 rounded-lg border border-sky-300 px-3 py-1.5 text-sm font-semibold text-sky-700 hover:bg-sky-50 dark:border-sky-800 dark:text-sky-300 dark:hover:bg-sky-950"
                    >
                      Todo coincide
                    </button>
                  )}
                </div>

                <div className="min-h-0 flex-1 space-y-2 overflow-y-auto">
                  {visibleRows.length === 0 ? (
                    <div className="flex h-full flex-col items-center justify-center rounded-xl bg-slate-50 p-6 text-center dark:bg-slate-900">
                      <p className="text-3xl">✓</p>
                      <p className="mt-1 text-sm text-slate-500">Hoy no hubo pagos con tarjeta ni transferencias.</p>
                    </div>
                  ) : (
                    visibleRows.map(({ method, rawDeclared, differenceCents }) => {
                      const visual = visualFor(method);
                      return (
                      <div key={method.code} className="rounded-xl border p-3" style={{ borderColor: visual.borderTint, backgroundColor: visual.bgTint }}>
                        <div className="flex items-center gap-3">
                          <span className="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-xl bg-white p-1 shadow-sm dark:bg-slate-900">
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
                            <p className="truncate font-semibold text-slate-900 dark:text-white">{method.name}</p>
                            <p className="text-sm text-slate-500 dark:text-slate-400">
                              Sistema: <strong className="font-mono">{formatCents(method.amountCents)}</strong>
                            </p>
                          </div>
                          {rawDeclared.trim() === "" ? (
                            <button
                              type="button"
                              onClick={() => markAsMatching(method.code, method.amountCents)}
                              className="rounded-lg bg-emerald-600 px-3 py-2 text-sm font-bold text-white hover:bg-emerald-700"
                            >
                              ✓ Coincide
                            </button>
                          ) : (
                            <span className={`rounded-lg border px-2.5 py-1 text-sm font-bold ${statusTone(differenceCents)}`}>
                              {statusText(differenceCents)}
                            </span>
                          )}
                          <label className="sr-only" htmlFor={`payment-${method.code}`}>
                            Valor real de {method.name}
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
                            className="w-32 rounded-lg border border-slate-300 bg-slate-50 px-2 py-2 text-right font-mono text-sm text-slate-900 outline-none focus:border-emerald-500 dark:border-slate-700 dark:bg-slate-950 dark:text-white"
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
                            placeholder="¿Por qué no cuadra?"
                            className="mt-2 w-full rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-slate-900 outline-none focus:border-rose-400 dark:border-rose-900 dark:bg-rose-950/30 dark:text-white"
                          />
                        )}
                      </div>
                    );
                    })
                  )}
                </div>

                <div className="hidden shrink-0 rounded-xl border border-amber-200 bg-amber-50/60 p-3 dark:border-amber-900 dark:bg-amber-950/20">
                  <p className="mb-2 text-sm font-bold text-amber-900 dark:text-amber-200">Créditos de clientes</p>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                    <div className="rounded-lg bg-white px-3 py-2 dark:bg-slate-900">
                      <p className="text-xs text-slate-500 dark:text-slate-400">Fiado hoy</p>
                      <p className="font-mono text-lg font-black text-slate-900 dark:text-white">
                        {formatCents(summary.creditSalesCents ?? 0)}
                      </p>
                      <p className="text-[11px] text-slate-500">No entra a caja</p>
                    </div>
                    <div className="rounded-lg bg-white px-3 py-2 dark:bg-slate-900">
                      <p className="text-xs text-slate-500 dark:text-slate-400">Abonos en efectivo</p>
                      <p className="font-mono text-lg font-black text-emerald-700 dark:text-emerald-300">
                        {formatCents(summary.customerPaymentsCashCents)}
                      </p>
                      <p className="text-[11px] text-slate-500">Ya sumado al cajón</p>
                    </div>
                    <div className="rounded-lg bg-white px-3 py-2 dark:bg-slate-900">
                      <p className="text-xs text-slate-500 dark:text-slate-400">Abonos otros medios</p>
                      <p className="font-mono text-lg font-black text-sky-700 dark:text-sky-300">
                        {formatCents(summary.customerPaymentsOtherCents)}
                      </p>
                      <p className="text-[11px] text-slate-500">Tarjeta / transferencia</p>
                    </div>
                  </div>
                </div>
              </section>

              {/* HOJA DE CUADRE */}
              <aside className="flex min-h-0 flex-col overflow-hidden rounded-2xl border border-slate-300 bg-[#fffdf7] font-mono text-sm shadow-sm dark:border-slate-700 dark:bg-slate-900">
                <div className="border-b-2 border-slate-800 px-5 py-3 text-center dark:border-slate-300">
                  <p className="font-sans text-base font-black uppercase tracking-wide text-slate-900 dark:text-white">Hoja de cuadre</p>
                  <p className="font-sans text-xs text-slate-500">{summary.folio} · {summary.userName}</p>
                </div>
                <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4 text-slate-800 dark:text-slate-200">
                  <LedgerGroup title="Efectivo">
                    <LedgerLine label="Base inicial" cents={summary.openingCents} />
                    <LedgerLine label="+ Ventas en efectivo" cents={summary.cashSalesCents} />
                    <LedgerLine label="+ Abonos de clientes" cents={summary.customerPaymentsCashCents} />
                    <LedgerLine label="+ Entradas de dinero" cents={summary.cashInCents ?? 0} />
                    <LedgerLine label="− Devoluciones" cents={-(summary.cashReturnsCents ?? 0)} />
                    <LedgerLine label="− Salidas de dinero" cents={-(summary.cashOutCents ?? 0)} />
                    <LedgerLine label="Debería haber" cents={expectedCashCents} total />
                    <LedgerLine label="Contado" cents={cashReady ? (cashDeclaredCents ?? 0) : null} />
                    <LedgerLine label="Diferencia" cents={cashDifferenceCents} highlight />
                  </LedgerGroup>

                  <LedgerGroup title="Otros medios">
                    {visibleRows.length === 0 ? (
                      <p className="text-xs text-slate-400">Sin movimientos</p>
                    ) : (
                      visibleRows.map(({ method }) => (
                        <LedgerLine key={method.code} label={method.name} cents={method.amountCents} />
                      ))
                    )}
                    <LedgerLine label="Abonos otros medios" cents={summary.customerPaymentsOtherCents} />
                  </LedgerGroup>

                  <LedgerGroup title="Créditos de clientes">
                    <LedgerLine label="Fiado (no entra a caja)" cents={summary.creditSalesCents ?? 0} />
                  </LedgerGroup>
                </div>
                <div className="flex items-center justify-between border-t-4 border-double border-slate-800 bg-slate-50 px-5 py-3 dark:border-slate-300 dark:bg-slate-950">
                  <span className="font-sans text-sm font-bold uppercase">Total vendido</span>
                  <strong className="text-xl font-black">{formatCents(summary.totalSalesCents)}</strong>
                </div>
              </aside>
            </div>

            <footer className="flex shrink-0 flex-wrap items-center gap-3 border-t border-slate-200 bg-white px-6 py-3 dark:border-white/10 dark:bg-[#101726]">
              <input
                type="text"
                maxLength={250}
                value={notes}
                onChange={(event) => setNotes(event.target.value)}
                placeholder="¿Algo que el administrador deba saber?"
                aria-label="Comentario para el administrador"
                className="min-w-[14rem] flex-1 rounded-xl border border-slate-300 bg-white px-3 py-2.5 text-sm text-slate-900 outline-none focus:border-emerald-500 dark:border-slate-700 dark:bg-slate-950 dark:text-white"
              />
              <label className="flex items-center gap-2 text-sm text-slate-600 dark:text-slate-300">
                <input
                  type="checkbox"
                  checked={printReceipt}
                  onChange={(event) => setPrintReceipt(event.target.checked)}
                  className="h-4 w-4 accent-emerald-600"
                />
                Imprimir comprobante
              </label>
              <button
                type="submit"
                disabled={!canClose}
                className="rounded-xl bg-emerald-600 px-6 py-3 text-base font-black text-white shadow-md shadow-emerald-600/25 hover:bg-emerald-700 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {loading
                  ? "Cerrando…"
                  : !cashReady
                    ? "Falta contar el efectivo"
                    : pendingDigital > 0
                      ? `Faltan ${pendingDigital} pago(s) por revisar`
                      : "Cerrar caja"}
              </button>
            </footer>
          </form>
        ) : null}
      </div>
    </div>
  );
}

function LedgerGroup({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div>
      <p className="mb-1 border-b border-slate-300 pb-1 font-sans text-xs font-bold uppercase tracking-wider text-slate-500 dark:border-slate-700">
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
  highlight = false,
}: {
  label: string;
  cents: number | null;
  total?: boolean;
  highlight?: boolean;
}) {
  const tone =
    highlight && cents !== null
      ? cents === 0
        ? "text-emerald-700 dark:text-emerald-300"
        : "text-rose-700 dark:text-rose-300"
      : "";
  const value =
    cents === null
      ? "—"
      : highlight && cents !== 0
        ? `${cents > 0 ? "+" : "−"}${formatCents(Math.abs(cents))}`
        : cents < 0
          ? `(${formatCents(Math.abs(cents))})`
          : formatCents(cents);
  return (
    <div
      className={`flex items-baseline justify-between gap-3 py-0.5 ${
        total ? "mt-1 border-t border-slate-800 pt-1 font-black dark:border-slate-300" : ""
      } ${highlight ? "font-black" : ""} ${tone}`}
    >
      <span className="truncate font-sans">{label}</span>
      <span className="shrink-0 tabular-nums">{value}</span>
    </div>
  );
}
