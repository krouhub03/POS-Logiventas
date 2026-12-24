import { useState, useEffect, useRef } from "react";
import { ModalRoot, ModalHeader, ModalBody, ModalFooter } from "./ui/modal";
import { api } from "../services/api";
import type { DrawerOpenEvent, DrawerSecurityMode } from "../types";

interface OpenDrawerModalProps {
  isOpen: boolean;
  cashierUserId: number;
  cashierName: string;
  sessionId?: number | null;
  onClose: () => void;
  onOpened: (event: DrawerOpenEvent) => void;
}

const QUICK_REASONS = [
  { key: "1", label: "Cambio / Sencillo", icon: "🪙" },
  { key: "2", label: "Revisión / Arqueo parcial", icon: "🔎" },
  { key: "3", label: "Guardar comprobante / voucher", icon: "🧾" },
  { key: "4", label: "Otro motivo", icon: "✏️" },
] as const;

export function OpenDrawerModal({
  isOpen,
  cashierUserId,
  cashierName,
  sessionId,
  onClose,
  onOpened,
}: OpenDrawerModalProps) {
  const [authMode, setAuthMode] = useState<DrawerSecurityMode>("active_cashier_pin");
  const [selectedReason, setSelectedReason] = useState<string>(QUICK_REASONS[0].label);
  const [customReason, setCustomReason] = useState("");
  const [pin, setPin] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pinInputRef = useRef<HTMLInputElement>(null);
  const customReasonRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!isOpen) return;
    let active = true;
    setSelectedReason(QUICK_REASONS[0].label);
    setCustomReason("");
    setPin("");
    setError(null);
    setLoading(false);

    api.settings
      .getAll()
      .then((all) => {
        if (!active) return;
        const raw = (all.drawer_security_mode || "active_cashier_pin").trim();
        if (raw === "supervisor_pin" || raw === "reason_only" || raw === "active_cashier_pin") {
          setAuthMode(raw);
        } else {
          setAuthMode("active_cashier_pin");
        }
      })
      .catch(() => {
        if (active) setAuthMode("active_cashier_pin");
      });

    const t = setTimeout(() => {
      pinInputRef.current?.focus();
    }, 60);

    return () => {
      active = false;
      clearTimeout(t);
    };
  }, [isOpen]);

  const isOtherReason = selectedReason === "Otro motivo";
  const finalReason = isOtherReason ? customReason.trim() : selectedReason;
  const requiresPin = authMode !== "reason_only";

  const handleSubmit = async (e?: React.FormEvent, overridePin?: string) => {
    e?.preventDefault();
    if (loading) return;

    if (!finalReason) {
      setError("Escribe el motivo de apertura del cajón.");
      customReasonRef.current?.focus();
      return;
    }

    const pinToUse = (overridePin ?? pin).trim();
    if (requiresPin && pinToUse.length < 4) {
      setError("Ingresa el PIN de 4 dígitos para abrir el cajón.");
      pinInputRef.current?.focus();
      return;
    }

    setLoading(true);
    setError(null);
    try {
      const event = await api.settings.openDrawerAuthorized({
        cashierUserId,
        cashierName,
        sessionId: sessionId ?? null,
        pin: requiresPin ? pinToUse : null,
        reason: finalReason,
      });
      onOpened(event);
      onClose();
    } catch (err: unknown) {
      setError(String(err));
      setPin("");
      setTimeout(() => pinInputRef.current?.focus(), 40);
    } finally {
      setLoading(false);
    }
  };

  const handleSelectReason = (label: string) => {
    setSelectedReason(label);
    setError(null);
    if (label === "Otro motivo") {
      setTimeout(() => customReasonRef.current?.focus(), 40);
    } else if (requiresPin) {
      setTimeout(() => pinInputRef.current?.focus(), 40);
    }
  };

  return (
    <ModalRoot isOpen={isOpen} onClose={onClose} maxWidth="md">
      <ModalHeader
        title="Abrir Cajón Monedero"
        subtitle={
          authMode === "active_cashier_pin"
            ? `Re-confirmación de seguridad · Cajero: ${cashierName}`
            : authMode === "supervisor_pin"
            ? "Requiere autorización con PIN de Administrador / Supervisor"
            : "Registro auditado de apertura manual de cajón"
        }
        icon={
          <span className="w-9 h-9 rounded-xl bg-amber-100 dark:bg-amber-950/60 border border-amber-300 dark:border-amber-700/60 flex items-center justify-center text-lg">
            💵
          </span>
        }
        onClose={onClose}
      />

      <ModalBody>
        <form id="open-drawer-form" onSubmit={handleSubmit} className="space-y-4">
          {error && (
            <div className="p-3 rounded-xl bg-rose-50 dark:bg-rose-950/50 border border-rose-300 dark:border-rose-800 text-rose-700 dark:text-rose-300 text-xs font-bold">
              ⚠️ {error}
            </div>
          )}

          {/* Motivo rápido */}
          <div>
            <label className="block text-xs font-bold text-slate-700 dark:text-slate-300 mb-2">
              Motivo de apertura
            </label>
            <div className="grid grid-cols-2 gap-2">
              {QUICK_REASONS.map((r) => {
                const active = selectedReason === r.label;
                return (
                  <button
                    key={r.key}
                    type="button"
                    onClick={() => handleSelectReason(r.label)}
                    className={`px-3 py-2.5 rounded-xl border text-left text-xs font-bold transition flex items-center gap-2 cursor-pointer ${
                      active
                        ? "bg-amber-50 dark:bg-amber-950/50 border-amber-500 text-amber-900 dark:text-amber-200 ring-2 ring-amber-400/30"
                        : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800"
                    }`}
                  >
                    <span>{r.icon}</span>
                    <span className="leading-tight">{r.label}</span>
                  </button>
                );
              })}
            </div>

            {isOtherReason && (
              <input
                ref={customReasonRef}
                type="text"
                maxLength={180}
                value={customReason}
                onChange={(e) => setCustomReason(e.target.value)}
                placeholder="Describe brevemente el motivo..."
                className="mt-2 w-full px-3 py-2 rounded-xl bg-white dark:bg-slate-950 border border-slate-300 dark:border-slate-700 text-slate-900 dark:text-white text-xs font-medium focus:outline-none focus:ring-2 focus:ring-amber-500"
              />
            )}
          </div>

          {/* Campo PIN de seguridad */}
          {requiresPin && (
            <div className="p-3.5 rounded-xl bg-slate-50 dark:bg-slate-900/70 border border-slate-200 dark:border-slate-800 space-y-2">
              <label
                htmlFor="open-drawer-pin"
                className="block text-xs font-bold text-slate-700 dark:text-slate-200"
              >
                {authMode === "supervisor_pin"
                  ? "🔒 PIN de Administrador / Supervisor (4 dígitos)"
                  : `🔒 Confirma tu PIN (${cashierName})`}
              </label>
              <input
                ref={pinInputRef}
                id="open-drawer-pin"
                type="password"
                inputMode="numeric"
                autoComplete="off"
                maxLength={6}
                value={pin}
                onChange={(e) => {
                  const digits = e.target.value.replace(/\D/g, "");
                  setPin(digits);
                  setError(null);
                  if (digits.length === 4 && !isOtherReason) {
                    void handleSubmit(undefined, digits);
                  }
                }}
                placeholder="••••"
                className="w-full px-4 py-3 rounded-xl bg-white dark:bg-slate-950 border-2 border-amber-400 dark:border-amber-600 text-center text-2xl font-mono font-black tracking-[0.5em] text-slate-900 dark:text-white focus:outline-none focus:ring-2 focus:ring-amber-500"
              />
              <p className="text-[11px] text-slate-500 dark:text-slate-400 text-center">
                Esta apertura quedará registrada en la auditoría y el corte de caja (Z-Report).
              </p>
            </div>
          )}
        </form>
      </ModalBody>

      <ModalFooter>
        <button
          type="button"
          onClick={onClose}
          className="px-4 py-2 rounded-xl border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 text-xs font-bold hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors cursor-pointer"
        >
          Cancelar (Esc)
        </button>
        <button
          type="submit"
          form="open-drawer-form"
          disabled={loading}
          className="px-5 py-2 rounded-xl bg-amber-600 hover:bg-amber-700 text-white text-xs font-black shadow-sm transition-colors disabled:opacity-50 cursor-pointer"
        >
          {loading ? "Abriendo…" : "💵 Abrir Cajón"}
        </button>
      </ModalFooter>
    </ModalRoot>
  );
}
