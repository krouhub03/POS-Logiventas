import { useEffect, useState } from "react";
import { formatCents } from "../lib/money";
import { playScanSuccess } from "../lib/sound";
import { useTheme } from "../contexts/ThemeContext";
import type { CashShift, CashierUser } from "../types";

export interface ShiftStartOverlayData {
  shift: CashShift;
  cashier: CashierUser;
  terminalCode?: string;
  businessName?: string;
}

interface ShiftStartOverlayProps {
  data: ShiftStartOverlayData | null;
  onDismiss: () => void;
  durationMs?: number;
}

export function ShiftStartOverlay({
  data,
  onDismiss,
  durationMs = 2200,
}: ShiftStartOverlayProps) {
  const { theme } = useTheme();
  const isDark = theme === "dark";
  const [stage, setStage] = useState<1 | 2 | 3>(1);
  const [fadingOut, setFadingOut] = useState(false);

  useEffect(() => {
    if (!data) return;

    setStage(1);
    setFadingOut(false);
    playScanSuccess();

    const stage2Timer = window.setTimeout(() => setStage(2), Math.round(durationMs * 0.34));
    const stage3Timer = window.setTimeout(() => setStage(3), Math.round(durationMs * 0.68));
    const fadeTimer = window.setTimeout(() => setFadingOut(true), Math.max(300, durationMs - 280));
    const doneTimer = window.setTimeout(() => onDismiss(), durationMs);

    const handleKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      onDismiss();
    };

    const attachTimer = window.setTimeout(() => {
      window.addEventListener("keydown", handleKeyDown, { capture: true });
    }, 120);

    return () => {
      window.clearTimeout(stage2Timer);
      window.clearTimeout(stage3Timer);
      window.clearTimeout(fadeTimer);
      window.clearTimeout(doneTimer);
      window.clearTimeout(attachTimer);
      window.removeEventListener("keydown", handleKeyDown, { capture: true });
    };
  }, [data, onDismiss, durationMs]);

  if (!data) return null;

  const { shift, cashier, terminalCode, businessName } = data;
  const operatorName = cashier.fullName || cashier.username || "Operador";

  return (
    <div
      onClick={(e) => {
        e.stopPropagation();
        onDismiss();
      }}
      role="status"
      aria-live="polite"
      className={`fixed inset-0 z-[100] flex flex-col items-center justify-center overflow-hidden select-none cursor-pointer transition-opacity duration-300 ${
        fadingOut ? "opacity-0" : "opacity-100"
      } ${isDark ? "bg-[#020617] text-white" : "bg-[#f8fafc] text-slate-900"}`}
      style={{
        background: isDark
          ? "radial-gradient(circle at 50% 45%, #0c1a30 0%, #050b18 55%, #020617 100%)"
          : "radial-gradient(circle at 50% 45%, #ffffff 0%, #f8fafc 60%, #f1f5f9 100%)",
      }}
    >
      <style>{`
        @keyframes posShiftFadeUp {
          0% { opacity: 0; transform: translateY(10px) scale(0.98); }
          100% { opacity: 1; transform: translateY(0) scale(1); }
        }
        @keyframes posShiftOrbit {
          0% { transform: rotate(0deg); }
          100% { transform: rotate(360deg); }
        }
        @keyframes posShiftBarFill {
          0% { width: 8%; }
          35% { width: 42%; }
          70% { width: 78%; }
          100% { width: 100%; }
        }
      `}</style>

      {/* Halos ambientales suaves en las esquinas */}
      <div
        className={`pointer-events-none fixed -top-24 -left-24 w-[420px] h-[420px] rounded-full blur-[110px] ${
          isDark ? "bg-emerald-500/20" : "bg-emerald-400/25"
        }`}
      />
      <div
        className={`pointer-events-none fixed -bottom-28 -right-24 w-[420px] h-[420px] rounded-full blur-[120px] ${
          isDark ? "bg-teal-500/20" : "bg-teal-400/25"
        }`}
      />

      {/* Contenido central */}
      <div
        className="relative z-10 w-full max-w-lg px-6 flex flex-col items-center text-center"
        style={{ animation: "posShiftFadeUp 340ms cubic-bezier(0.22, 1, 0.36, 1) forwards" }}
      >
        {/* Emblema central con anillo orbital giratorio */}
        <div className="relative w-32 h-32 flex items-center justify-center mb-7">
          {/* Halo sutil detrás del anillo */}
          <div
            className={`absolute inset-2 rounded-full blur-xl ${
              isDark ? "bg-emerald-500/25" : "bg-emerald-400/25"
            }`}
          />

          {/* Aro base + arco giratorio SVG */}
          <svg
            className="absolute inset-0 w-full h-full"
            viewBox="0 0 128 128"
            fill="none"
            style={{ animation: "posShiftOrbit 1.35s linear infinite" }}
          >
            <defs>
              <linearGradient id="shiftOrbitGrad" x1="0%" y1="0%" x2="100%" y2="100%">
                <stop offset="0%" stopColor="#059669" />
                <stop offset="60%" stopColor="#10b981" />
                <stop offset="100%" stopColor="#2dd4bf" stopOpacity="0.15" />
              </linearGradient>
            </defs>
            <circle
              cx="64"
              cy="64"
              r="56"
              stroke={isDark ? "rgba(148,163,184,0.16)" : "rgba(148,163,184,0.22)"}
              strokeWidth="5"
            />
            <circle
              cx="64"
              cy="64"
              r="56"
              stroke="url(#shiftOrbitGrad)"
              strokeWidth="5.5"
              strokeLinecap="round"
              strokeDasharray="245 110"
            />
          </svg>

          {/* Logo oficial Metahabi POS */}
          <div
            className={`relative w-20 h-20 rounded-full flex items-center justify-center ${
              isDark ? "bg-slate-900/80" : "bg-white/90"
            } shadow-sm`}
          >
            <img
              src="/metahabi-icon.png"
              alt="Metahabi POS"
              className="w-14 h-14 object-contain"
            />
          </div>
        </div>

        {/* Badge del turno y terminal */}
        <span
          className={`inline-flex items-center gap-2 px-3.5 py-1 rounded-full text-[11px] font-bold uppercase tracking-wider border mb-3.5 ${
            isDark
              ? "bg-emerald-500/15 text-emerald-300 border-emerald-500/30"
              : "bg-emerald-50 text-emerald-700 border-emerald-200/80"
          }`}
        >
          <span className="w-2 h-2 rounded-full bg-emerald-500 animate-pulse" />
          <span>
            {shift.folio}
            {terminalCode ? ` • ${terminalCode}` : ""}
          </span>
        </span>

        {/* Título y subtítulo */}
        <h2
          className={`text-3xl font-black tracking-tight ${
            isDark ? "text-white" : "text-slate-900"
          }`}
        >
          Iniciando tu Turno de Caja
        </h2>
        <p
          className={`text-sm mt-2 font-medium ${
            isDark ? "text-slate-400" : "text-slate-500"
          }`}
        >
          Bienvenido,{" "}
          <strong className={isDark ? "text-slate-200" : "text-slate-700"}>{operatorName}</strong>
          <span className="mx-2 opacity-50">•</span>
          Base inicial:{" "}
          <strong className="font-mono text-emerald-600 dark:text-emerald-400">
            {formatCents(shift.openingCents)}
          </strong>
        </p>

        {/* Barra de progreso horizontal fluida */}
        <div
          className={`w-full max-w-md h-2 rounded-full overflow-hidden mt-7 ${
            isDark ? "bg-slate-800/90" : "bg-slate-200/85"
          }`}
        >
          <div
            className="h-full rounded-full bg-gradient-to-r from-emerald-600 via-emerald-500 to-teal-400 shadow-[0_0_12px_rgba(16,185,129,0.5)]"
            style={{
              animation: `posShiftBarFill ${Math.max(600, durationMs - 200)}ms cubic-bezier(0.22, 1, 0.36, 1) forwards`,
            }}
          />
        </div>

        {/* 3 pasos de estado horizontales */}
        <div className="mt-4 flex flex-wrap items-center justify-center gap-x-5 gap-y-2 text-xs font-medium">
          <span className="inline-flex items-center gap-1.5 text-emerald-600 dark:text-emerald-400">
            <span>✓</span>
            <span>Turno abierto</span>
          </span>

          <span
            className={`inline-flex items-center gap-1.5 transition-colors duration-200 ${
              stage >= 2
                ? "text-emerald-600 dark:text-emerald-400"
                : isDark
                ? "text-slate-500"
                : "text-slate-400"
            }`}
          >
            <span>{stage >= 2 ? "✓" : "○"}</span>
            <span>Inventario listo</span>
          </span>

          <span
            className={`inline-flex items-center gap-1.5 transition-colors duration-200 ${
              stage >= 3
                ? "text-emerald-600 dark:text-emerald-400 font-semibold"
                : isDark
                ? "text-slate-200 font-semibold"
                : "text-slate-700 font-semibold"
            }`}
          >
            {stage >= 3 ? (
              <span>✓</span>
            ) : (
              <span className="w-2 h-2 rounded-full bg-emerald-500 animate-pulse shadow-[0_0_8px_#10b981]" />
            )}
            <span>{stage >= 3 ? "Estación lista" : "Cargando estación de ventas..."}</span>
          </span>
        </div>
      </div>

      {/* Firma minimalista inferior */}
      <div
        className={`fixed bottom-6 left-0 right-0 text-center text-xs font-medium tracking-wide ${
          isDark ? "text-slate-500" : "text-slate-400"
        }`}
      >
        METAHABI POS{businessName ? ` • ${businessName}` : ""}
      </div>
    </div>
  );
}
