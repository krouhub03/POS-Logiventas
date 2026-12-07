import { useEffect, useState, useCallback } from "react";
import { api } from "../services/api";
import type { CashierUser, TerminalStatus } from "../types";
import { SupportAccessModal } from "./SupportAccessModal";
import { CloseShiftModal } from "./CloseShiftModal";
import { ForgotPinModal } from "./ForgotPinModal";
import { useModals } from "../contexts/ModalContext";
import { useTheme } from "../contexts/ThemeContext";
import { useUpdater } from "../contexts/UpdaterContext";

interface CashierLockScreenProps {
  status: TerminalStatus;
  onUnlocked: (cashier: CashierUser) => void;
  onUnpaired?: () => void;
}

// Helper puro para identificar cuentas con rol de soporte técnico (SUPERADMINSAAS)
export const isSuperAdminUser = (c: CashierUser) => {
  const roleUpper = (c.role || "").toUpperCase();
  const erpRoleUpper = (c.erpRoleCode || "").toUpperCase();
  const profileUpper = (c.profileName || "").toUpperCase();
  const usernameUpper = (c.username || "").toUpperCase();
  return (
    erpRoleUpper === "SUPERADMINSAAS" ||
    roleUpper === "SUPERADMINSAAS" ||
    roleUpper === "SUPERADMIN" ||
    profileUpper.includes("SUPERADMIN") ||
    profileUpper.includes("SOPORTE") ||
    usernameUpper.includes("SOPORTE")
  );
};

// Helper puro para validar si un usuario es un cajero/operador legítimo de la empresa vinculada
export const isCompanyCashier = (c: CashierUser) => {
  const roleUpper = (c.role || "").toUpperCase();
  const profileUpper = (c.profileName || "").toUpperCase();
  const isLegacySeedAdmin = !c.erpUserId && (c.username === "admin" || c.fullName === "Administrador");

  return (
    !isLegacySeedAdmin &&
    Boolean(c.erpUserId) &&
    !isSuperAdminUser(c) &&
    roleUpper !== "CLIENTE" &&
    roleUpper !== "CUSTOMER" &&
    !profileUpper.includes("CLIENTE")
  );
};

export function CashierLockScreen({
  status,
  onUnlocked,
  onUnpaired,
}: CashierLockScreenProps) {
  const { theme } = useTheme();
  const { confirm, alert } = useModals();
  const {
    currentVersion,
    status: updateStatus,
    newVersion,
    checkForUpdates,
    restartAndApply,
  } = useUpdater();
  const [cashiers, setCashiers] = useState<CashierUser[]>([]);
  const [selectedCashier, setSelectedCashier] = useState<CashierUser | null>(null);
  const [showSupportModal, setShowSupportModal] = useState(false);
  const [showForgotPinModal, setShowForgotPinModal] = useState(false);
  const [showCloseShiftModal, setShowCloseShiftModal] = useState(false);
  const [pendingActionAfterCloseShift, setPendingActionAfterCloseShift] = useState<"shutdown" | "disconnect" | null>(null);
  const [pin, setPin] = useState("");
  const [loading, setLoading] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [syncSuccessMsg, setSyncSuccessMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [clockStr, setClockStr] = useState(() =>
    new Date().toLocaleTimeString("es-CO", {
      hour: "numeric",
      minute: "2-digit",
      hour12: true,
    })
  );

  useEffect(() => {
    const tick = () =>
      setClockStr(
        new Date().toLocaleTimeString("es-CO", {
          hour: "numeric",
          minute: "2-digit",
          hour12: true,
        })
      );
    const id = setInterval(tick, 15000);
    return () => clearInterval(id);
  }, []);

  const cargarCajeros = useCallback(async () => {
    try {
      // 1. Carga inmediata desde base local para latencia cero (<5ms)
      const list = await api.auth.listCashiers();
      setCashiers(list);
      const regular = list.filter(isCompanyCashier);
      if (regular.length > 0) {
        setSelectedCashier((curr) => curr ?? regular[0]);
      }

      // 2. Refresco automático en segundo plano desde el ERP (si hay red)
      api.auth
        .syncUsers()
        .then((freshList) => {
          setCashiers(freshList);
          const freshRegular = freshList.filter(isCompanyCashier);
          if (freshRegular.length > 0) {
            setSelectedCashier((curr) => curr ?? freshRegular[0]);
          }
        })
        .catch(() => {
          // Modo Offline-First: opera transparentemente con la lista local
        });
    } catch (e) {
      console.error("Error al listar cajeros locales:", e);
    }
  }, []);

  useEffect(() => {
    cargarCajeros();

    // Auto-refresco en segundo plano periódico (cada 8s) y al volver a enfocar la ventana
    const interval = setInterval(() => {
      if (!pin) {
        cargarCajeros();
      }
    }, 8000);

    const onFocus = () => {
      if (!pin) {
        cargarCajeros();
      }
    };
    window.addEventListener("focus", onFocus);

    return () => {
      clearInterval(interval);
      window.removeEventListener("focus", onFocus);
    };
  }, [cargarCajeros, pin]);

  const handleSelectCashier = (cashier: CashierUser) => {
    setSelectedCashier(cashier);
    setPin("");
    setError(null);
  };

  const handleBackToSelect = () => {
    setSelectedCashier(null);
    setPin("");
    setError(null);
  };

  // Obtener mapa de frecuencias de login en esta terminal local
  const getFrequencyMap = (): Record<number, number> => {
    try {
      const raw = localStorage.getItem("pos_cashier_frequency");
      return raw ? JSON.parse(raw) : {};
    } catch {
      return {};
    }
  };

  const recordLoginFrequency = (userId: number) => {
    try {
      const freq = getFrequencyMap();
      freq[userId] = (freq[userId] || 0) + 1;
      localStorage.setItem("pos_cashier_frequency", JSON.stringify(freq));
    } catch (e) {
      console.warn("No se pudo registrar frecuencia:", e);
    }
  };

  // Filtrar exclusivamente cajeros legítimos de la empresa vinculada
  const regularCashiers = cashiers.filter(isCompanyCashier);

  const frequencyMap = getFrequencyMap();
  const sortedCashiers = [...regularCashiers].sort((a, b) => {
    const freqA = frequencyMap[a.id] || 0;
    const freqB = frequencyMap[b.id] || 0;
    return freqB - freqA;
  });

  // Los cajeros operativos más frecuentes se muestran con tarjetas y figuras de avatar (hasta 3)
  const frequentCashiers = sortedCashiers.slice(0, Math.min(3, sortedCashiers.length));

  const handlePinSubmit = useCallback(
    async (pinToTest: string) => {
      if (!selectedCashier) return;
      if (!pinToTest || pinToTest.length < 4) return;
      setLoading(true);
      setError(null);
      try {
        const cashier = await api.auth.loginUserPin(selectedCashier.id, pinToTest);
        recordLoginFrequency(cashier.id);
        onUnlocked(cashier);
      } catch (err: unknown) {
        setError(String(err));
        setPin("");
      } finally {
        setLoading(false);
      }
    },
    [selectedCashier, onUnlocked]
  );

  const handleKeyPress = useCallback((digit: string) => {
    setPin((prev) => {
      if (prev.length >= 6) return prev;
      return prev + digit;
    });
  }, []);

  const handleBackspace = useCallback(() => {
    setPin((prev) => prev.slice(0, -1));
  }, []);

  const handleClear = useCallback(() => {
    setPin("");
    setError(null);
  }, []);

  // Soporte de teclado físico
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (showSupportModal) {
        if (e.key === "Escape") {
          setShowSupportModal(false);
        }
        return;
      }

      if (!selectedCashier) {
        // En vista de selección: Teclas numéricas 1..3 seleccionan los cajeros más frecuentes
        const num = parseInt(e.key, 10);
        if (!isNaN(num) && num >= 1 && num <= frequentCashiers.length) {
          handleSelectCashier(frequentCashiers[num - 1]);
        }
      } else {
        // En vista de PIN: 0-9 para PIN, Backspace para borrar, Enter para verificar, Esc para volver
        if (e.key >= "0" && e.key <= "9") {
          handleKeyPress(e.key);
        } else if (e.key === "Backspace") {
          handleBackspace();
        } else if (e.key === "Enter") {
          handlePinSubmit(pin);
        } else if (e.key === "Escape") {
          handleBackToSelect();
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [selectedCashier, frequentCashiers, pin, showSupportModal, handleKeyPress, handleBackspace, handlePinSubmit]);

  const handleSyncUsers = async () => {
    setSyncing(true);
    setError(null);
    setSyncSuccessMsg(null);
    try {
      const updated = await api.auth.syncUsers();
      setCashiers(updated);
      const regular = updated.filter(isCompanyCashier);
      if (regular.length === 1) {
        setSelectedCashier((curr) => curr ?? regular[0]);
      }
      setSyncSuccessMsg(
        `✓ Sincronización exitosa: ${regular.length} operador(es) de caja disponible(s)`
      );
      setTimeout(() => setSyncSuccessMsg(null), 4000);
    } catch (err: unknown) {
      setError(`Error al sincronizar usuarios con ERP: ${err}`);
    } finally {
      setSyncing(false);
    }
  };

  const handleCloseApp = async () => {
    try {
      const activeShift = await api.shifts.getActiveShift().catch(() => null);
      if (activeShift) {
        await alert({
          title: "⛔ Turno de Caja Abierto",
          message: `El turno ${activeShift.folio} (${activeShift.userName || "Cajero"}) sigue activo con dinero en custodia. Debes realizar el arqueo y cierre de turno antes de poder apagar el sistema.`,
          variant: "warning",
        });
        setPendingActionAfterCloseShift("shutdown");
        setShowCloseShiftModal(true);
        return;
      }

      const ok = await confirm({
        title: "¿Apagar o Salir del POS?",
        message: "¿Deseas cerrar y apagar la aplicación de Punto de Venta?",
        confirmText: "Apagar Caja",
        cancelText: "Cancelar",
        variant: "danger",
      });
      if (!ok) return;

      await api.system.closeApp(false);
    } catch (err) {
      console.error("Error al salir de la aplicación:", err);
    }
  };

  const handleUnpairTerminal = async () => {
    try {
      const ok = await confirm({
        title: "Desvincular Terminal",
        message:
          "¿Deseas desvincular esta terminal (" +
          (status.cajaCodigo || "CAJA") +
          ") y volver a la pantalla de vinculación para ingresar un nuevo código?",
        confirmText: "Sí, Desvincular",
        cancelText: "Cancelar",
        variant: "danger",
      });
      if (ok) {
        await api.auth.unpair();
        localStorage.removeItem("pos_active_tickets");
        localStorage.removeItem("pos_active_ticket_id");
        localStorage.removeItem("pos_active_cashier");
        if (onUnpaired) onUnpaired();
      }
    } catch (e) {
      alert({
        title: "Error al desvincular",
        message: String(e),
        variant: "error",
      });
    }
  };

  interface RoleTheme {
    category: "support" | "admin" | "accountant" | "manager" | "cashier" | "staff";
    color: string;
    bg: string;
    border: string;
    label: string;
  }

  const getRoleTheme = (c: CashierUser): RoleTheme => {
    const role = (c.role || "").toLowerCase();
    const erpRole = (c.erpRoleCode || "").toLowerCase();
    const profile = (c.profileName || "").toLowerCase();
    const isDark = theme === "dark";

    if (
      erpRole === "superadminsaas" ||
      role === "superadminsaas" ||
      role === "superadmin" ||
      profile.includes("soporte")
    ) {
      return {
        category: "support",
        color: isDark ? "#38bdf8" : "#0284c7",
        bg: isDark ? "rgba(56, 189, 248, 0.14)" : "#f0f9ff",
        border: isDark ? "rgba(56, 189, 248, 0.4)" : "#bae6fd",
        label: "Soporte",
      };
    }

    if (
      erpRole === "admin_empresa" ||
      role === "admin" ||
      role === "admin_empresa" ||
      profile.includes("admin")
    ) {
      return {
        category: "admin",
        color: isDark ? "#f59e0b" : "#b45309",
        bg: isDark ? "rgba(245, 158, 11, 0.14)" : "#fffbeb",
        border: isDark ? "rgba(245, 158, 11, 0.4)" : "#fde68a",
        label: c.profileName?.trim() || "Administrador",
      };
    }

    if (
      profile.includes("contad") ||
      profile.includes("fiscal") ||
      profile.includes("auditor") ||
      role.includes("contad")
    ) {
      return {
        category: "accountant",
        color: isDark ? "#10b981" : "#047857",
        bg: isDark ? "rgba(16, 185, 129, 0.14)" : "#ecfdf5",
        border: isDark ? "rgba(16, 185, 129, 0.4)" : "#a7f3d0",
        label: c.profileName?.trim() || "Contador",
      };
    }

    if (
      role === "manager" ||
      profile.includes("gerent") ||
      profile.includes("supervis") ||
      profile.includes("encargad")
    ) {
      return {
        category: "manager",
        color: isDark ? "#8b5cf6" : "#6d28d9",
        bg: isDark ? "rgba(139, 92, 246, 0.14)" : "#f5f3ff",
        border: isDark ? "rgba(139, 92, 246, 0.4)" : "#ddd6fe",
        label: c.profileName?.trim() || "Supervisor",
      };
    }

    if (
      profile.includes("cajer") ||
      profile.includes("vendedor") ||
      profile.includes("pos") ||
      role === "cashier"
    ) {
      return {
        category: "cashier",
        color: isDark ? "#0ea5e9" : "#0369a1",
        bg: isDark ? "rgba(14, 165, 233, 0.14)" : "#f0f9ff",
        border: isDark ? "rgba(14, 165, 233, 0.4)" : "#bae6fd",
        label: c.profileName?.trim() || "Cajero / Ventas",
      };
    }

    return {
      category: "staff",
      color: isDark ? "#94a3b8" : "#475569",
      bg: isDark ? "rgba(148, 163, 184, 0.14)" : "#f8fafc",
      border: isDark ? "rgba(148, 163, 184, 0.4)" : "#e2e8f0",
      label: c.profileName?.trim() || "Operador",
    };
  };

  const isDark = theme === "dark";

  return (
    <div
      className={`w-screen h-screen font-sans select-none overflow-hidden flex flex-col justify-between transition-colors duration-200 ${
        isDark ? "bg-[#020617] text-slate-100" : "bg-[#f8fafc] text-slate-800"
      }`}
      style={{
        background: isDark
          ? "radial-gradient(circle at 50% 18%, #132247 0%, #080f24 45%, #020617 100%)"
          : "radial-gradient(circle at 50% 15%, #ffffff 0%, #f1f5f9 45%, #e2e8f0 100%)",
      }}
    >
      {/* Luces sutiles de fondo */}
      {isDark ? (
        <>
          <div className="fixed top-[-10%] left-[20%] w-[600px] h-[300px] bg-blue-600/10 rounded-full blur-[140px] pointer-events-none" />
          <div className="fixed bottom-[-10%] right-[20%] w-[500px] h-[280px] bg-emerald-500/10 rounded-full blur-[130px] pointer-events-none" />
        </>
      ) : (
        <>
          <div className="fixed top-[-10%] left-[20%] w-[600px] h-[300px] bg-emerald-500/5 rounded-full blur-[120px] pointer-events-none" />
          <div className="fixed bottom-[-10%] right-[20%] w-[500px] h-[280px] bg-blue-500/5 rounded-full blur-[120px] pointer-events-none" />
        </>
      )}

      {/* ================= BARRA SUPERIOR DE SISTEMA ================= */}
      <header
        className={`w-full px-7 py-3 border-b backdrop-blur-md flex items-center justify-between z-20 shrink-0 transition-colors ${
          isDark
            ? "bg-slate-950/70 border-slate-800/80 text-white"
            : "bg-white/90 border-slate-200/90 text-slate-900 shadow-xs"
        }`}
      >
        {/* Izquierda: Marca y Datos de Terminal */}
        <div className="flex items-center gap-3.5">
          <img
            src="/metahabi-icon.png"
            alt="Metahabi POS"
            className="w-9 h-9 rounded-xl object-contain shadow-md shadow-emerald-500/20"
          />
          <div>
            <div className="flex items-center gap-2">
              <span className={`text-base font-extrabold tracking-tight ${isDark ? "text-white" : "text-slate-900"}`}>
                METAHABI <span className="text-emerald-600 font-black">POS</span>
              </span>
              <span
                className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10px] font-semibold border ${
                  isDark
                    ? "bg-emerald-500/15 text-emerald-400 border-emerald-500/30"
                    : "bg-emerald-50 text-emerald-700 border-emerald-200"
                }`}
              >
                <span className="w-2 h-2 rounded-full bg-emerald-500 animate-pulse shadow-[0_0_8px_#10b981]" />
                En Línea
              </span>
            </div>
            <div
              className={`text-[11px] font-medium flex items-center gap-1.5 mt-0.5 ${
                isDark ? "text-slate-400" : "text-slate-500"
              }`}
            >
              <span>{status.empresaNombre || "Empresa"} {status.empresaNit ? `(${status.empresaNit})` : ""}</span>
              <span className={isDark ? "text-slate-600" : "text-slate-300"}>•</span>
              <span>
                Terminal: <strong className={isDark ? "text-slate-200" : "text-slate-800"}>{status.cajaCodigo || "CAJA"}</strong> — {status.cajaNombre || "Caja Principal"}
              </span>
            </div>
          </div>
        </div>

        {/* Derecha: Reloj y Botones de Acción de Sistema */}
        <div className="flex items-center gap-3">
          <span
            className={`text-sm font-bold tabular-nums tracking-tight ${
              isDark ? "text-slate-200" : "text-slate-700"
            }`}
          >
            {clockStr}
          </span>

          {/* Botón Sincronizar */}
          <button
            type="button"
            onClick={handleSyncUsers}
            disabled={syncing}
            className={`w-9 h-9 rounded-xl border flex items-center justify-center transition-all active:scale-95 disabled:opacity-50 cursor-pointer ${
              isDark
                ? "bg-sky-500/15 hover:bg-sky-500/25 text-sky-300 border-sky-500/30 shadow-xs"
                : "bg-sky-50 hover:bg-sky-100 text-sky-600 border-sky-200 shadow-xs"
            }`}
            title={syncing ? "Sincronizando usuarios y catálogo con el ERP…" : "Sincronizar usuarios y catálogo con el ERP"}
            aria-label="Sincronizar con el ERP"
          >
            <span className={`text-sm ${syncing ? "animate-spin" : ""}`}>🔄</span>
          </button>

          {/* Botón Apagar */}
          <button
            type="button"
            onClick={handleCloseApp}
            className={`flex items-center gap-1.5 px-3.5 py-2 rounded-xl text-xs font-semibold border transition-all active:scale-95 cursor-pointer shadow-xs ${
              isDark
                ? "bg-rose-500/15 hover:bg-rose-500/25 text-rose-300 hover:text-rose-100 border-rose-500/40 hover:border-rose-400"
                : "bg-rose-50 hover:bg-rose-100 text-rose-700 border-rose-200 hover:border-rose-300"
            }`}
            title="Cerrar y apagar la aplicación de Punto de Venta"
          >
            <span>⏻</span>
            <span>Apagar</span>
          </button>
        </div>
      </header>

      {/* ================= CONTENEDOR CENTRAL COMPACTO (SIN SCROLL, SIN CANDADO) ================= */}
      <main className="w-full flex-1 flex items-center justify-center px-8 py-4 z-10 overflow-hidden">
        <div className="w-full max-w-5xl">
          {syncSuccessMsg && (
            <div
              className={`mb-3.5 px-3.5 py-2 rounded-xl border text-xs font-semibold text-center flex items-center justify-center gap-2 animate-in fade-in slide-in-from-top-1 ${
                isDark
                  ? "bg-emerald-500/15 border-emerald-500/40 text-emerald-300"
                  : "bg-emerald-50 border-emerald-200 text-emerald-800"
              }`}
            >
              <span>✓</span>
              <span>{syncSuccessMsg}</span>
            </div>
          )}

          {error && (
            <div
              className={`mb-3.5 px-3.5 py-2 rounded-xl border text-xs font-semibold text-center flex items-center justify-center gap-2 ${
                isDark
                  ? "bg-rose-500/15 border-rose-500/40 text-rose-300"
                  : "bg-rose-50 border-rose-200 text-rose-700"
              }`}
            >
              <span>⚠️</span>
              <span>{error}</span>
            </div>
          )}

          {regularCashiers.length === 0 ? (
            <div
              className={`max-w-lg mx-auto p-8 text-center border border-dashed rounded-2xl ${
                isDark
                  ? "border-slate-800 bg-slate-900/60 text-slate-400"
                  : "border-slate-300 bg-white/90 text-slate-600 shadow-sm"
              }`}
            >
              <div
                className={`w-12 h-12 mx-auto mb-3 rounded-2xl border flex items-center justify-center text-xl ${
                  isDark
                    ? "bg-amber-500/10 border-amber-500/20 text-amber-400"
                    : "bg-amber-50 border-amber-200 text-amber-700"
                }`}
              >
                👤
              </div>
              <p className={`text-sm font-bold mb-1 ${isDark ? "text-slate-200" : "text-slate-800"}`}>
                No hay operadores de caja autorizados detectados
              </p>
              <p className={`text-xs mb-4 max-w-md mx-auto ${isDark ? "text-slate-400" : "text-slate-500"}`}>
                Asegúrate de que el usuario tenga un <strong>PIN de Caja POS (4 a 6 dígitos)</strong> configurado en el ERP y presiona el botón inferior para sincronizarlo.
              </p>
              <button
                type="button"
                onClick={handleSyncUsers}
                disabled={syncing}
                className="px-5 py-2.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white font-bold text-xs transition-colors cursor-pointer inline-flex items-center gap-2 shadow-lg shadow-emerald-600/20"
              >
                <span className={syncing ? "animate-spin" : ""}>🔄</span>
                <span>{syncing ? "Sincronizando…" : "Sincronizar Usuarios del ERP"}</span>
              </button>
              <div className="mt-4 pt-3 border-t border-slate-200/70 dark:border-slate-800">
                <button
                  type="button"
                  onClick={() => setShowSupportModal(true)}
                  className={`text-xs font-semibold inline-flex items-center gap-1.5 transition-colors cursor-pointer ${
                    isDark
                      ? "text-slate-400 hover:text-slate-200"
                      : "text-slate-500 hover:text-slate-800"
                  }`}
                >
                  <span>🛠️</span>
                  <span>Acceso de Soporte Técnico (PIN Maestro)</span>
                </button>
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-12 gap-8 items-center">
              {/* Columna Izquierda: Título + Operadores Frecuentes + Buscador (7 columnas) */}
              <div className="col-span-12 lg:col-span-7 space-y-3.5">
                <div className="flex items-end justify-between gap-4 pb-1">
                  <div>
                    <h2
                      className={`text-2xl font-black tracking-tight leading-tight ${
                        isDark ? "text-white" : "text-slate-900"
                      }`}
                    >
                      Selecciona tu Usuario
                    </h2>
                    <p className={`text-xs mt-0.5 ${isDark ? "text-slate-400" : "text-slate-500"}`}>
                      Elige tu perfil para ingresar a caja
                    </p>
                  </div>
                  <span
                    className={`px-3 py-1 rounded-full text-[11px] font-semibold border shrink-0 ${
                      isDark
                        ? "bg-slate-800/80 text-slate-300 border-slate-700"
                        : "bg-slate-200/70 text-slate-600 border-slate-200"
                    }`}
                  >
                    {regularCashiers.length} autorizados
                  </span>
                </div>

                {/* Tarjetas de Frecuentes */}
                <div className="grid grid-cols-1 gap-2.5">
                  {frequentCashiers.map((c, idx) => {
                    const rTheme = getRoleTheme(c);
                    const isSelected = selectedCashier?.id === c.id;
                    return (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() => handleSelectCashier(c)}
                        className={`w-full text-left px-4 py-3 rounded-2xl border transition-all duration-150 flex items-center justify-between cursor-pointer group ${
                          isSelected
                            ? isDark
                              ? "bg-emerald-950/50 border-emerald-500 ring-1 ring-emerald-500/40 shadow-lg shadow-emerald-950/40"
                              : "bg-emerald-50/75 border-emerald-500 ring-1 ring-emerald-500/20 shadow-md shadow-emerald-500/10"
                            : isDark
                            ? "bg-slate-900/70 hover:bg-slate-800/70 border-slate-800 hover:border-slate-700 shadow-xs"
                            : "bg-white hover:bg-slate-50/90 border-slate-200/90 hover:border-slate-300 shadow-xs"
                        }`}
                      >
                        <div className="flex items-center gap-3.5 min-w-0">
                          {/* Avatar */}
                          <div
                            className={`w-11 h-11 rounded-xl flex items-center justify-center font-extrabold text-sm tracking-wide shrink-0 transition-colors ${
                              isSelected
                                ? "bg-emerald-600 text-white shadow-sm shadow-emerald-600/30"
                                : "border"
                            }`}
                            style={
                              isSelected
                                ? undefined
                                : {
                                    backgroundColor: rTheme.bg,
                                    borderColor: rTheme.border,
                                    color: rTheme.color,
                                  }
                            }
                          >
                            {c.fullName.slice(0, 2).toUpperCase()}
                          </div>

                          <div className="min-w-0">
                            <div className="flex items-center gap-2 flex-wrap">
                              <span
                                className={`font-bold text-sm truncate transition-colors ${
                                  isSelected
                                    ? isDark
                                      ? "text-emerald-200"
                                      : "text-slate-900"
                                    : isDark
                                    ? "text-white group-hover:text-slate-100"
                                    : "text-slate-800 group-hover:text-slate-900"
                                }`}
                              >
                                {c.fullName}
                              </span>
                              <span
                                className="px-2 py-0.5 rounded-md text-[10px] font-bold border shrink-0"
                                style={{
                                  backgroundColor: rTheme.bg,
                                  borderColor: rTheme.border,
                                  color: rTheme.color,
                                }}
                              >
                                {rTheme.label}
                              </span>
                            </div>
                            <p
                              className={`text-xs truncate mt-0.5 ${
                                isDark ? "text-slate-400" : "text-slate-500"
                              }`}
                            >
                              {c.email || `@${c.username}`}
                            </p>
                          </div>
                        </div>

                        <span
                          className={`text-[11px] font-mono font-bold px-2.5 py-1 rounded-lg border shrink-0 ${
                            isSelected
                              ? isDark
                                ? "bg-emerald-900/50 text-emerald-300 border-emerald-700/60"
                                : "bg-white/90 text-emerald-700 border-emerald-200"
                              : isDark
                              ? "bg-slate-800/80 text-slate-400 border-slate-700/60"
                              : "bg-slate-100 text-slate-500 border-slate-200"
                          }`}
                        >
                          #{idx + 1}
                        </span>
                      </button>
                    );
                  })}
                </div>

                {/* Dropdown de lista completa */}
                <div className="pt-1">
                  <div className="relative">
                    <span className="pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-slate-400 text-xs">
                      🔍
                    </span>
                    <select
                      value={selectedCashier?.id || ""}
                      onChange={(e) => {
                        const id = Number(e.target.value);
                        const found = regularCashiers.find((c) => c.id === id);
                        if (found) handleSelectCashier(found);
                      }}
                      aria-label="Buscar en lista completa de operadores"
                      className={`w-full rounded-xl pl-9 pr-4 py-2.5 text-xs font-medium focus:outline-none focus:border-emerald-500 focus:ring-2 focus:ring-emerald-500/20 transition-colors border cursor-pointer ${
                        isDark
                          ? "bg-slate-900/80 border-slate-700/80 text-slate-200"
                          : "bg-white border-slate-200/90 text-slate-700 shadow-xs"
                      }`}
                    >
                      <option value="">
                        Buscar en lista completa de operadores ({regularCashiers.length})...
                      </option>
                      {regularCashiers.map((c) => {
                        const rTheme = getRoleTheme(c);
                        return (
                          <option key={c.id} value={c.id}>
                            {c.fullName} ({c.email || `@${c.username}`}) — [{rTheme.label}]
                          </option>
                        );
                      })}
                    </select>
                  </div>
                </div>

                {/* Acceso de Soporte */}
                <div className="pt-0.5 flex items-center justify-between">
                  <button
                    type="button"
                    onClick={() => setShowSupportModal(true)}
                    className={`text-xs font-medium flex items-center gap-1.5 transition-colors cursor-pointer ${
                      isDark
                        ? "text-slate-400 hover:text-slate-200"
                        : "text-slate-500 hover:text-slate-800"
                    }`}
                  >
                    <span>🛠️</span>
                    <span>Acceso de Soporte Técnico (PIN Maestro)</span>
                  </button>
                </div>
              </div>

              {/* Columna Derecha: Tarjeta Elevada de PIN Pad (5 columnas) */}
              <div
                className={`col-span-12 lg:col-span-5 lg:border-l lg:pl-8 flex justify-center ${
                  isDark ? "lg:border-slate-800/80" : "lg:border-slate-200/90"
                }`}
              >
                <div
                  className={`w-full max-w-[320px] border rounded-2xl p-5 transition-colors ${
                    isDark
                      ? "bg-slate-900/90 border-slate-800 shadow-2xl shadow-black/40"
                      : "bg-white border-slate-200/90 shadow-xl shadow-slate-300/50"
                  }`}
                >
                  {selectedCashier ? (
                    <div>
                      {/* Encabezado del usuario seleccionado */}
                      <div className="flex items-center gap-3 mb-4">
                        <div className="w-11 h-11 rounded-xl bg-emerald-600 text-white flex items-center justify-center font-extrabold text-sm tracking-wide shrink-0 shadow-sm shadow-emerald-600/30">
                          {selectedCashier.fullName.slice(0, 2).toUpperCase()}
                        </div>
                        <div className="min-w-0 flex-1">
                          <div
                            className={`text-sm font-bold truncate ${
                              isDark ? "text-white" : "text-slate-900"
                            }`}
                          >
                            {selectedCashier.fullName}
                          </div>
                          <div
                            className={`text-xs ${
                              isDark ? "text-slate-400" : "text-slate-500"
                            }`}
                          >
                            Ingresa tu PIN de 4 dígitos
                          </div>
                        </div>
                      </div>

                      {/* 4 Recuadros de PIN */}
                      <div className="grid grid-cols-4 gap-2.5 mb-4">
                        {[0, 1, 2, 3].map((idx) => {
                          const isFilled = pin.length > idx;
                          const isCurrent = pin.length === idx;
                          return (
                            <div
                              key={idx}
                              className={`h-12 rounded-xl border-2 flex items-center justify-center transition-all duration-150 ${
                                isFilled
                                  ? isDark
                                    ? "bg-emerald-950/60 border-emerald-500"
                                    : "bg-emerald-50/70 border-emerald-500"
                                  : isCurrent
                                  ? isDark
                                    ? "bg-slate-800/80 border-emerald-500/60"
                                    : "bg-white border-emerald-400/70"
                                  : isDark
                                  ? "bg-slate-950/60 border-slate-700/80"
                                  : "bg-white border-slate-200"
                              }`}
                            >
                              {isFilled && (
                                <span
                                  className={`w-3 h-3 rounded-full transition-transform scale-100 ${
                                    isDark
                                      ? "bg-emerald-400 shadow-[0_0_10px_#10b981]"
                                      : "bg-emerald-600"
                                  }`}
                                />
                              )}
                            </div>
                          );
                        })}
                      </div>

                      {/* Keypad numérico 3x4 */}
                      <div className="grid grid-cols-3 gap-2">
                        {["1", "2", "3", "4", "5", "6", "7", "8", "9"].map((digit) => (
                          <button
                            key={digit}
                            type="button"
                            onClick={() => handleKeyPress(digit)}
                            className={`h-12 rounded-xl font-semibold text-lg border shadow-2xs transition-all cursor-pointer active:scale-95 ${
                              isDark
                                ? "bg-slate-800/80 hover:bg-slate-700 text-white border-slate-700/70"
                                : "bg-slate-50/90 hover:bg-slate-100 text-slate-800 border-slate-200/90"
                            }`}
                          >
                            {digit}
                          </button>
                        ))}
                        <button
                          type="button"
                          onClick={handleBackspace}
                          className={`h-12 rounded-xl font-bold text-base border transition-all cursor-pointer active:scale-95 ${
                            isDark
                              ? "bg-slate-800/50 hover:bg-slate-700/70 text-slate-300 hover:text-white border-slate-700/70"
                              : "bg-slate-100/90 hover:bg-slate-200/80 text-slate-700 border-slate-200/90"
                          }`}
                          title="Borrar dígito"
                        >
                          ⌫
                        </button>
                        <button
                          type="button"
                          onClick={() => handleKeyPress("0")}
                          className={`h-12 rounded-xl font-semibold text-lg border shadow-2xs transition-all cursor-pointer active:scale-95 ${
                            isDark
                              ? "bg-slate-800/80 hover:bg-slate-700 text-white border-slate-700/70"
                              : "bg-slate-50/90 hover:bg-slate-100 text-slate-800 border-slate-200/90"
                          }`}
                        >
                          0
                        </button>
                        <button
                          type="button"
                          disabled={loading || pin.length < 4}
                          onClick={() => handlePinSubmit(pin)}
                          className="h-12 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-45 text-white font-bold text-sm shadow-md shadow-emerald-600/25 flex items-center justify-center transition-all active:scale-95 cursor-pointer"
                          title="Iniciar sesión (Enter)"
                        >
                          {loading ? "…" : "Entrar"}
                        </button>
                      </div>

                      {/* Pie discreto del panel PIN */}
                      <div className="flex items-center justify-between mt-3 pt-2.5 border-t border-slate-100 dark:border-slate-800/80">
                        <button
                          type="button"
                          onClick={() => setShowForgotPinModal(true)}
                          className={`text-[11px] transition-colors cursor-pointer font-medium inline-flex items-center gap-1 ${
                            isDark
                              ? "text-emerald-400/90 hover:text-emerald-300 hover:underline"
                              : "text-emerald-700 hover:text-emerald-900 hover:underline"
                          }`}
                        >
                          <span>¿Olvidaste tu PIN?</span>
                        </button>
                        {pin.length > 0 ? (
                          <button
                            type="button"
                            onClick={handleClear}
                            className={`text-[11px] font-medium cursor-pointer transition-colors ${
                              isDark
                                ? "text-slate-400 hover:text-rose-400"
                                : "text-slate-400 hover:text-rose-600"
                            }`}
                          >
                            Limpiar
                          </button>
                        ) : (
                          <button
                            type="button"
                            onClick={handleBackToSelect}
                            className={`text-[11px] font-medium cursor-pointer transition-colors ${
                              isDark
                                ? "text-slate-500 hover:text-slate-300"
                                : "text-slate-400 hover:text-slate-700"
                            }`}
                          >
                            Deseleccionar
                          </button>
                        )}
                      </div>
                    </div>
                  ) : (
                    <div className="py-12 flex flex-col items-center justify-center text-center px-4">
                      <div
                        className={`w-12 h-12 rounded-2xl flex items-center justify-center text-2xl mb-3 ${
                          isDark ? "bg-slate-800 text-emerald-400" : "bg-emerald-50 text-emerald-600"
                        }`}
                      >
                        👈
                      </div>
                      <p className={`text-sm font-bold ${isDark ? "text-slate-200" : "text-slate-800"}`}>
                        Selecciona tu usuario
                      </p>
                      <p className={`text-xs mt-1 ${isDark ? "text-slate-400" : "text-slate-500"}`}>
                        Elige tu perfil a la izquierda para ingresar tu PIN de 4 dígitos.
                      </p>
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>
      </main>

      {/* ================= FOOTER DEL SISTEMA ================= */}
      <footer
        className={`w-full py-2.5 px-7 border-t flex items-center justify-between text-[11px] z-10 shrink-0 transition-colors ${
          isDark
            ? "border-slate-900 bg-slate-950/40 text-slate-500"
            : "border-slate-200/80 bg-white/90 text-slate-500 shadow-xs"
        }`}
      >
        <div className="flex items-center gap-2">
          <span className="w-1.5 h-1.5 rounded-full bg-emerald-500" />
          <span>Metahabi POS • Estación de Caja Activa</span>
        </div>
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={handleUnpairTerminal}
            className="hover:text-rose-500 hover:underline transition-colors cursor-pointer"
            title="Desvincular esta terminal y volver a la pantalla de vinculación"
          >
            Desvincular
          </button>
          <span>•</span>
          {updateStatus === "ready" ? (
            <button
              type="button"
              onClick={() => restartAndApply()}
              className="px-2.5 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white font-bold text-[11px] flex items-center gap-1.5 cursor-pointer transition-colors"
            >
              <span>🔄</span>
              <span>Reiniciar y aplicar v{newVersion}</span>
            </button>
          ) : (
            <button
              type="button"
              onClick={() => checkForUpdates(true)}
              disabled={updateStatus === "checking" || updateStatus === "downloading"}
              className="hover:text-emerald-500 transition-colors cursor-pointer disabled:opacity-50"
              title="Buscar actualizaciones de Metahabi POS"
            >
              {updateStatus === "checking"
                ? "Buscando actualizaciones…"
                : updateStatus === "downloading"
                ? "Descargando actualización…"
                : "Buscar actualización"}
            </button>
          )}
          <span>•</span>
          <span>Versión {currentVersion || "0.1.6"} Oficial</span>
        </div>
      </footer>

      {/* Modal de Acceso de Soporte */}
      <SupportAccessModal
        isOpen={showSupportModal}
        onClose={() => setShowSupportModal(false)}
        onSuccess={(supportUser: CashierUser) => {
          setShowSupportModal(false);
          onUnlocked(supportUser);
        }}
        availableCashiers={cashiers}
        onCashiersUpdated={(updated) => setCashiers(updated)}
      />

      {/* Modal de Ayuda: ¿Olvidaste tu PIN? */}
      <ForgotPinModal
        isOpen={showForgotPinModal}
        onClose={() => setShowForgotPinModal(false)}
        selectedCashier={selectedCashier}
        onSyncComplete={(updated) => {
          setCashiers(updated);
          const current = updated.find((c) => c.id === selectedCashier?.id);
          if (current) setSelectedCashier(current);
        }}
      />

      {/* Modal de Cierre y Arqueo de Turno Requerido */}
      {showCloseShiftModal && (
        <CloseShiftModal
          onShiftClosed={async () => {
            // Asegurar que no quede ningún ticket abierto en memoria ni en localStorage
            localStorage.setItem("pos_active_tickets", JSON.stringify([{ id: 1, name: "Ticket 1", lines: [] }]));
            localStorage.setItem("pos_active_ticket_id", "1");
            window.dispatchEvent(new CustomEvent("pos:reset-tickets"));

            setShowCloseShiftModal(false);
            if (pendingActionAfterCloseShift === "shutdown") {
              await api.system.closeApp(true);
            } else if (pendingActionAfterCloseShift === "disconnect") {
              await api.auth.disconnectTemporarily();
              if (onUnpaired) onUnpaired();
            }
            setPendingActionAfterCloseShift(null);
          }}
          onCancel={() => {
            setShowCloseShiftModal(false);
            setPendingActionAfterCloseShift(null);
          }}
        />
      )}
    </div>
  );
}
