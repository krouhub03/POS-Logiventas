import { useState, useRef, useEffect } from "react";
import { api } from "../services/api";
import { formatCents } from "../lib/money";
import { useTheme } from "../contexts/ThemeContext";
import type { CashShift, CashierUser, TodayShiftOpenContext } from "../types";

interface OpenShiftModalProps {
  cashier: CashierUser;
  onShiftOpened: (shift: CashShift) => void;
  onCancel?: () => void;
}

export function OpenShiftModal({ cashier, onShiftOpened, onCancel }: OpenShiftModalProps) {
  const { theme } = useTheme();
  const isDark = theme === "dark";
  const [openingPesos, setOpeningPesos] = useState<string>("0");
  const [notes, setNotes] = useState<string>("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [openContext, setOpenContext] = useState<TodayShiftOpenContext | null>(null);

  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    api.shifts
      .getTodayOpenContext()
      .then((ctx) => setOpenContext(ctx))
      .catch(() => null);
  }, []);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();

    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && onCancel) {
        e.preventDefault();
        onCancel();
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [onCancel]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setLoading(true);

    try {
      const parsedPesos = parseFloat(openingPesos) || 0;
      if (parsedPesos < 0) {
        setError("La base inicial no puede ser un valor negativo");
        setLoading(false);
        return;
      }

      const openingCents = Math.round(parsedPesos * 100);
      const shift = await api.shifts.openShift(cashier.id, {
        openingCents,
        notes: notes.trim() ? notes.trim() : undefined,
      });

      onShiftOpened(shift);
    } catch (err: unknown) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div
      className={`fixed inset-0 z-[9999] flex items-center justify-center p-4 backdrop-blur-sm transition-colors duration-200 ${
        isDark ? "bg-slate-950/85" : "bg-slate-900/35"
      }`}
    >
      <div
        className={`w-full max-w-md rounded-2xl border p-7 relative overflow-hidden transition-colors ${
          isDark
            ? "bg-slate-900 border-slate-800 shadow-2xl shadow-black/60 text-slate-100"
            : "bg-white border-slate-200/90 shadow-2xl shadow-slate-400/30 text-slate-900"
        }`}
      >
        {/* Acento superior de marca */}
        <div className="absolute top-0 left-0 right-0 h-1 bg-gradient-to-r from-emerald-500 via-teal-500 to-cyan-500" />

        {/* Encabezado */}
        <div className="text-center mb-6">
          <span
            className={`inline-flex items-center gap-1.5 px-3 py-1 rounded-full text-[11px] font-bold uppercase tracking-wider border mb-2.5 ${
              isDark
                ? "bg-emerald-500/15 text-emerald-400 border-emerald-500/30"
                : "bg-emerald-50 text-emerald-700 border-emerald-200"
            }`}
          >
            <span className="w-1.5 h-1.5 rounded-full bg-emerald-500" />
            Turno de Caja
          </span>
          <h2
            className={`text-2xl font-black tracking-tight ${
              isDark ? "text-white" : "text-slate-900"
            }`}
          >
            Apertura de Caja y Turno
          </h2>
          <p
            className={`text-xs mt-1 ${
              isDark ? "text-slate-400" : "text-slate-500"
            }`}
          >
            Responsable:{" "}
            <strong className={isDark ? "text-slate-200" : "text-slate-800"}>
              {cashier.fullName}
            </strong>{" "}
            ({cashier.profileName || cashier.role})
          </p>
        </div>

        {openContext && openContext.closedShiftsTodayCount > 0 && (
          <div
            className={`mb-4 px-3.5 py-2.5 rounded-xl border text-[11px] leading-relaxed ${
              isDark
                ? "bg-amber-500/10 border-amber-500/35 text-amber-200"
                : "bg-amber-50 border-amber-200 text-amber-900"
            }`}
          >
            <div className="font-extrabold uppercase tracking-wide mb-0.5 flex items-center gap-1.5">
              <span>⚠️</span>
              <span>
                Turno #{openContext.closedShiftsTodayCount + 1} del día
                {openContext.lastClosedFolio ? ` (anterior: ${openContext.lastClosedFolio})` : ""}
              </span>
            </div>
            <p className={isDark ? "text-amber-200/90" : "text-amber-800"}>
              Ingresa únicamente la <strong>base fija</strong> que permanece físicamente en la gaveta. No sumes el
              efectivo retirado del cierre anterior
              {typeof openContext.lastClosedDeclaredCents === "number"
                ? ` (${formatCents(openContext.lastClosedDeclaredCents)} declarados)`
                : ""}{" "}
              para evitar arrastrar saldos entre turnos.
            </p>
          </div>
        )}

        {error && (
          <div
            className={`mb-4 px-3.5 py-2.5 rounded-xl border text-xs font-semibold flex items-center gap-2 ${
              isDark
                ? "bg-rose-500/15 border-rose-500/40 text-rose-300"
                : "bg-rose-50 border-rose-200 text-rose-700"
            }`}
          >
            <span>⚠️</span>
            <span>{error}</span>
          </div>
        )}

        <form onSubmit={handleSubmit} className="space-y-4">
          {/* Base Inicial */}
          <div>
            <label
              className={`block text-[11px] font-bold uppercase tracking-wider mb-1.5 ${
                isDark ? "text-slate-300" : "text-slate-600"
              }`}
            >
              Base Inicial en Efectivo (Monedas y Billetes)
            </label>
            <div
              className={`flex items-center rounded-xl border-2 px-3.5 py-2 transition-colors focus-within:border-emerald-500 focus-within:ring-2 focus-within:ring-emerald-500/20 ${
                isDark
                  ? "bg-slate-950/80 border-slate-700"
                  : "bg-slate-50/70 border-slate-200"
              }`}
            >
              <span
                className={`text-xl font-bold font-mono mr-2 select-none ${
                  isDark ? "text-slate-400" : "text-slate-400"
                }`}
              >
                $
              </span>
              <input
                ref={inputRef}
                type="number"
                step="any"
                min="0"
                required
                value={openingPesos}
                onChange={(e) => setOpeningPesos(e.target.value)}
                placeholder="0"
                className={`w-full bg-transparent text-2xl font-black font-mono outline-none [appearance:textfield] [&::-webkit-outer-spin-button]:appearance-none [&::-webkit-inner-spin-button]:appearance-none ${
                  isDark ? "text-white placeholder:text-slate-600" : "text-slate-900 placeholder:text-slate-400"
                }`}
              />
            </div>
            <p className={`text-[11px] mt-1.5 ${isDark ? "text-slate-400" : "text-slate-500"}`}>
              Ingresa el saldo en efectivo con el que inicias operaciones en tu cajón.
            </p>
          </div>

          {/* Observaciones */}
          <div>
            <label
              className={`block text-[11px] font-bold uppercase tracking-wider mb-1.5 ${
                isDark ? "text-slate-300" : "text-slate-600"
              }`}
            >
              Observaciones de Apertura (Opcional)
            </label>
            <input
              type="text"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder="Ej. Recibido de supervisor turno mañana..."
              className={`w-full rounded-xl border px-3.5 py-2.5 text-xs font-medium outline-none transition-colors focus:border-emerald-500 focus:ring-2 focus:ring-emerald-500/20 ${
                isDark
                  ? "bg-slate-950/80 border-slate-700 text-slate-100 placeholder:text-slate-500"
                  : "bg-white border-slate-200 text-slate-800 placeholder:text-slate-400"
              }`}
            />
          </div>

          {/* Acciones */}
          <div className="flex items-center gap-3 pt-2">
            {onCancel && (
              <button
                type="button"
                onClick={onCancel}
                disabled={loading}
                className={`px-4 py-3 rounded-xl text-xs font-bold border transition-all cursor-pointer active:scale-95 disabled:opacity-50 ${
                  isDark
                    ? "bg-slate-800 hover:bg-slate-700 text-slate-200 border-slate-700"
                    : "bg-slate-100 hover:bg-slate-200 text-slate-700 border-slate-200"
                }`}
              >
                Cancelar
              </button>
            )}
            <button
              type="submit"
              disabled={loading}
              className="flex-1 py-3 px-4 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-xs font-extrabold tracking-wide shadow-md shadow-emerald-600/25 transition-all cursor-pointer active:scale-[0.98]"
            >
              {loading ? "Abriendo Turno..." : "Abrir Turno e Iniciar Ventas (Enter)"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
