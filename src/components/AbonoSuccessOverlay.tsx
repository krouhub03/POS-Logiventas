import { useEffect } from "react";
import { formatCents } from "../lib/money";
import { resolvePaymentMethodVisual } from "../lib/paymentMethodVisuals";
import type { CustomerPayment, PaymentMethod } from "../types";

export interface AbonoSuccessData {
  payment: CustomerPayment;
  paymentMethod?: PaymentMethod;
  receivedCents?: number;
  changeCents?: number;
}

interface AbonoSuccessOverlayProps {
  data: AbonoSuccessData | null;
  onDismiss: () => void;
  durationMs?: number;
}

export function AbonoSuccessOverlay({
  data,
  onDismiss,
  durationMs = 3000,
}: AbonoSuccessOverlayProps) {
  useEffect(() => {
    if (!data) return;

    const timer = window.setTimeout(() => {
      onDismiss();
    }, durationMs);

    const handleKeyDown = (e: KeyboardEvent) => {
      // Detener propagación inmediata para no disparar Escape/Enter en CustomerModal ni CobroModal debajo
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      onDismiss();
    };

    // Pequeño retardo (80ms) para ignorar el Enter residual con el que se confirmó el formulario de abono
    const attachTimer = window.setTimeout(() => {
      window.addEventListener("keydown", handleKeyDown, { capture: true });
    }, 80);

    return () => {
      window.clearTimeout(timer);
      window.clearTimeout(attachTimer);
      window.removeEventListener("keydown", handleKeyDown, { capture: true });
    };
  }, [data, onDismiss, durationMs]);

  if (!data) return null;

  const { payment, paymentMethod } = data;
  const methodLabel = paymentMethod?.name || payment.method || "Efectivo";

  const visual = resolvePaymentMethodVisual({
    code: paymentMethod?.code || payment.paymentMethodId,
    erpCode: paymentMethod?.erpCode,
    name: methodLabel,
    type: paymentMethod?.type,
    color: paymentMethod?.color,
    imageUrl: paymentMethod?.imageUrl,
  });

  const combinedMethod = `${paymentMethod?.code || ""} ${paymentMethod?.type || ""} ${methodLabel}`.toLowerCase();
  const isCash =
    paymentMethod?.type === "EFECTIVO" ||
    combinedMethod.includes("cash") ||
    combinedMethod.includes("efectivo");

  const effectiveReceivedCents =
    data.receivedCents && data.receivedCents >= payment.amountCents
      ? data.receivedCents
      : payment.amountCents;
  const effectiveChangeCents = isCash
    ? Math.max(0, data.changeCents ?? effectiveReceivedCents - payment.amountCents)
    : 0;

  let pillTitle = `PAGADO CON ${methodLabel.toUpperCase()}`;
  let pillSubline: string | null = null;
  let pillValue = formatCents(payment.amountCents);

  if (isCash) {
    if (effectiveChangeCents > 0) {
      pillTitle = "CAMBIO (VUELTO) · RECIBIDO";
      pillSubline = formatCents(effectiveReceivedCents);
      pillValue = formatCents(effectiveChangeCents);
    } else {
      pillTitle = "PAGO EXACTO EN EFECTIVO";
      pillValue = formatCents(0);
    }
  } else if (payment.reference && payment.reference.trim().length > 0) {
    pillTitle = `${methodLabel.toUpperCase()} · REF ${payment.reference.trim()}`;
    pillValue = formatCents(payment.amountCents);
  }

  const isDebtCleared = payment.newBalanceCents <= 0;

  return (
    <div
      onClick={(e) => {
        e.stopPropagation();
        onDismiss();
      }}
      role="status"
      aria-live="polite"
      className="fixed inset-0 z-[95] flex items-center justify-center p-4 bg-slate-900/25 backdrop-blur-[2px] cursor-pointer"
    >
      <style>{`
        @keyframes posHeroPopIn {
          0% { opacity: 0; transform: scale(0.92) translateY(0.5rem); }
          100% { opacity: 1; transform: scale(1) translateY(0); }
        }
        @keyframes posHeroCheck {
          0% { transform: scale(0.5); opacity: 0; }
          70% { transform: scale(1.08); opacity: 1; }
          100% { transform: scale(1); opacity: 1; }
        }
        @keyframes posHeroDrain {
          0% { width: 100%; }
          100% { width: 0%; }
        }
      `}</style>

      <div
        className="w-full max-w-[27rem] bg-white dark:bg-slate-900 rounded-3xl shadow-2xl border border-slate-200 dark:border-slate-700 overflow-hidden text-center"
        style={{ animation: "posHeroPopIn 220ms cubic-bezier(0.16, 1, 0.3, 1) forwards" }}
      >
        <div className="px-6 pt-6 pb-5 flex flex-col items-center">
          {/* Sello circular de éxito */}
          <div
            className="w-14 h-14 rounded-full flex items-center justify-center mb-3 bg-emerald-600"
            style={{
              boxShadow: "0 0 0 0.5rem rgba(5, 150, 105, 0.14)",
              animation: "posHeroCheck 360ms cubic-bezier(0.16, 1, 0.3, 1) forwards",
            }}
          >
            <svg
              className="w-8 h-8 text-white"
              fill="none"
              stroke="currentColor"
              strokeWidth={3}
              viewBox="0 0 24 24"
            >
              <path strokeLinecap="round" strokeLinejoin="round" d="M5 13l4 4L19 7" />
            </svg>
          </div>

          <h3 className="text-xl font-extrabold text-slate-900 dark:text-white tracking-tight">
            ¡Abono Registrado!
          </h3>
          <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5 font-medium">
            Recibo #{payment.folio} · {methodLabel}
          </p>

          <div className="font-mono tabular-nums text-3xl font-black text-slate-900 dark:text-white mt-3 tracking-tight">
            {formatCents(payment.amountCents)}
          </div>

          {/* Resumen de evolución de cartera (Deuda anterior -> Nuevo Saldo) */}
          <div className="mt-3.5 w-full rounded-2xl px-4 py-2.5 bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700/80 flex items-center justify-between gap-3 text-xs">
            <div className="text-left min-w-0">
              <span className="font-bold text-slate-800 dark:text-slate-100 truncate block">
                Cliente: {payment.customerName}
              </span>
              <span className="text-slate-500 dark:text-slate-400 font-medium block mt-0.5 font-mono tabular-nums">
                Deuda anterior: {formatCents(payment.previousBalanceCents)}
              </span>
            </div>

            <div className="w-px self-stretch bg-slate-200 dark:bg-slate-700 shrink-0" />

            <div className="text-right shrink-0">
              <span className="text-slate-500 dark:text-slate-400 font-semibold block">
                Nuevo Saldo
              </span>
              <span
                className={`font-mono tabular-nums text-base font-extrabold block mt-0.5 ${
                  isDebtCleared
                    ? "text-emerald-600 dark:text-emerald-400"
                    : "text-amber-600 dark:text-amber-400"
                }`}
              >
                {formatCents(payment.newBalanceCents)}
              </span>
            </div>
          </div>

          {/* Píldora inferior sincronizada con el color del medio de pago del ERP */}
          <div
            className="mt-3 w-full rounded-2xl px-4 py-2.5 flex items-center justify-between gap-2 text-xs font-bold border"
            style={{
              backgroundColor: visual.bgTint,
              borderColor: visual.borderTint,
              color: visual.color,
            }}
          >
            <div className="text-left min-w-0">
              <span className="truncate block">{pillTitle}</span>
              {pillSubline && (
                <span className="font-mono tabular-nums text-sm font-extrabold block mt-0.5 text-slate-900 dark:text-white">
                  {pillSubline}
                </span>
              )}
            </div>
            <span className="font-mono tabular-nums text-lg font-extrabold shrink-0">
              {pillValue}
            </span>
          </div>

          <p className="text-xs text-slate-400 dark:text-slate-500 mt-3">
            Continúa operando o presiona cualquier tecla
          </p>
        </div>

        {/* Barra de progreso de auto-cierre sincronizada con el color del medio */}
        <div className="h-1.5 w-full bg-slate-100 dark:bg-slate-800">
          <div
            className="h-full"
            style={{
              backgroundColor: visual.color,
              animation: `posHeroDrain ${durationMs}ms linear forwards`,
            }}
          />
        </div>
      </div>
    </div>
  );
}
