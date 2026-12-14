import { useState, useEffect, useRef } from "react";
import { api } from "../services/api";
import { formatCents, toCents } from "../lib/money";
import { resolvePaymentMethodVisual } from "../lib/paymentMethodVisuals";
import { hasPermission, isAdminUser } from "../lib/permissions";
import { playScanSuccess } from "../lib/sound";
import { AbonoSuccessOverlay, type AbonoSuccessData } from "./AbonoSuccessOverlay";
import type {
  CashierUser,
  Customer,
  CreateCustomerInput,
  RecordCustomerPaymentInput,
  PaymentMethod,
  CustomerCreditSale,
  CustomerPayment,
} from "../types";

interface CustomerModalProps {
  isOpen: boolean;
  currentCustomer?: Customer | null;
  currentUserId?: number;
  cashier?: CashierUser | null;
  canDirectCharge?: boolean;
  onClose: () => void;
  onSelect: (customer: Customer | null) => void;
  onConfirmCharge?: (customer: Customer) => void;
  onCustomerUpdated?: (customer: Customer) => void;
}

function parsePosDateMs(raw?: string | null): number {
  if (!raw) return 0;
  const trimmed = raw.trim();
  if (!trimmed) return 0;
  const normalized = trimmed.includes("T") ? trimmed : trimmed.replace(" ", "T");
  const ms = new Date(normalized).getTime();
  return Number.isFinite(ms) ? ms : 0;
}

function formatPosDateTime(raw?: string | null): string {
  if (!raw) return "";
  const trimmed = raw.trim();
  if (!trimmed) return "";
  // Si ya viene en formato local SQLite (YYYY-MM-DD HH:MM:SS), lo mostramos tal cual sin segundos extra innecesarios
  if (/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}(:\d{2})?$/.test(trimmed)) {
    return trimmed.slice(0, 16);
  }
  const ms = parsePosDateMs(trimmed);
  if (!ms) return trimmed;
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function CustomerModal({
  isOpen,
  currentCustomer,
  currentUserId,
  cashier,
  canDirectCharge = false,
  onClose,
  onSelect,
  onConfirmCharge,
  onCustomerUpdated,
}: CustomerModalProps) {
  const canManageCredit = cashier
    ? isAdminUser(cashier) ||
      hasPermission(cashier, "clientes:credito") ||
      hasPermission(cashier, "clientes:editar")
    : true;
  const [mode, setMode] = useState<"search" | "details" | "create" | "payment">("search");
  const [search, setSearch] = useState("");
  const [customers, setCustomers] = useState<Customer[]>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);

  // Estado de vista de detalles del cliente
  const [detailCustomer, setDetailCustomer] = useState<Customer | null>(null);
  const [activeTab, setActiveTab] = useState<"creditSales" | "payments" | "kardex">("creditSales");
  const [creditSales, setCreditSales] = useState<CustomerCreditSale[]>([]);
  const [loadingSales, setLoadingSales] = useState(false);
  const [expandedSaleId, setExpandedSaleId] = useState<number | null>(null);
  const [printingTicketId, setPrintingTicketId] = useState<number | null>(null);
  const [printingPaymentId, setPrintingPaymentId] = useState<number | null>(null);
  const [printingStatement, setPrintingStatement] = useState(false);
  const [customerPayments, setCustomerPayments] = useState<CustomerPayment[]>([]);
  const [loadingPayments, setLoadingPayments] = useState(false);

  // Formulario nuevo cliente
  const [newName, setNewName] = useState("");
  const [newTaxId, setNewTaxId] = useState("");
  const [newPhone, setNewPhone] = useState("");
  const [newEmail, setNewEmail] = useState("");
  const [newAddress, setNewAddress] = useState("");
  const [newCreditLimitStr, setNewCreditLimitStr] = useState("");
  const [newCreditDaysStr, setNewCreditDaysStr] = useState("30");
  const [editingCustomerId, setEditingCustomerId] = useState<number | null>(null);
  const [creating, setCreating] = useState(false);

  // Formulario de Abono a Cartera
  const [paymentCustomer, setPaymentCustomer] = useState<Customer | null>(null);
  const [paymentAmountStr, setPaymentAmountStr] = useState("");
  const [paymentReceivedStr, setPaymentReceivedStr] = useState("");
  const [paymentReceivedDirty, setPaymentReceivedDirty] = useState(false);
  const [autoPrintAbono, setAutoPrintAbono] = useState(false);
  const [abonoSuccessData, setAbonoSuccessData] = useState<AbonoSuccessData | null>(null);
  const [availableMethods, setAvailableMethods] = useState<PaymentMethod[]>([]);
  const [selectedMethodId, setSelectedMethodId] = useState<string>("");
  const [paymentRef, setPaymentRef] = useState("");
  const [paymentNotes, setPaymentNotes] = useState("");
  const [paymentSubmitting, setPaymentSubmitting] = useState(false);

  const searchInputRef = useRef<HTMLInputElement>(null);
  const newNameInputRef = useRef<HTMLInputElement>(null);
  const paymentAmountInputRef = useRef<HTMLInputElement>(null);
  const paymentReceivedInputRef = useRef<HTMLInputElement>(null);
  const paymentRefInputRef = useRef<HTMLInputElement>(null);
  const paymentNotesInputRef = useRef<HTMLInputElement>(null);
  const paymentGridRef = useRef<HTMLDivElement>(null);
  const isSubmittingPaymentRef = useRef(false);
  const paymentClientTxIdRef = useRef<{ key: string; txId: string } | null>(null);
  const customerRowRefs = useRef<Array<HTMLDivElement | null>>([]);
  const isKeyboardNavRef = useRef(false);
  const paymentReturnTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearPaymentReturnTimer = () => {
    if (paymentReturnTimerRef.current) {
      clearTimeout(paymentReturnTimerRef.current);
      paymentReturnTimerRef.current = null;
    }
  };

  const reloadCustomers = () => {
    setLoading(true);
    const query = search.trim();
    const fetchPromise = query ? api.customers.search(query) : api.customers.list();
    fetchPromise
      .then((res) => {
        setCustomers(res);
      })
      .catch((err) => {
        console.error("Error cargando clientes:", err);
      })
      .finally(() => setLoading(false));
  };

  const handleOpenDetails = (customer: Customer, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    setDetailCustomer(customer);
    setError(null);
    setSuccessMsg(null);
    setMode("details");
    setActiveTab("creditSales");
    setExpandedSaleId(null);

    // Cargar compras anotadas al crédito (locales + remotas multi-caja)
    setLoadingSales(true);
    setLoadingPayments(true);

    const localSalesPromise = api.customers.getCreditSales(customer.id).catch(() => [] as CustomerCreditSale[]);
    const localPaymentsPromise = api.customers.getPayments(customer.id).catch(() => [] as CustomerPayment[]);
    const remoteTarget = customer.erpId || `local:${customer.id}`;
    const remotePromise = api.customers.getRemoteMovements(remoteTarget).catch(() => null);

    Promise.all([localSalesPromise, localPaymentsPromise, remotePromise])
      .then(async ([localSales, localPayments, remote]) => {
        const mergedSales = [...localSales];
        if (remote?.creditSales?.length) {
          const indexByFolio = new Map<string, number>();
          mergedSales.forEach((s, idx) => indexByFolio.set(s.folio, idx));
          for (const rs of remote.creditSales) {
            const remoteItems = Array.isArray(rs.items) ? rs.items : [];
            const resolvedCashierName =
              rs.cashierName?.trim() || rs.cajaNombre?.trim() || "Otra Caja / ERP";
            const existingIdx = indexByFolio.get(rs.folio);
            if (existingIdx === undefined) {
              const nextIdx = mergedSales.length;
              mergedSales.push({
                id: -Math.abs(nextIdx + 1),
                folio: rs.folio,
                customerId: customer.id,
                cashierName: resolvedCashierName,
                subtotalCents: rs.totalCents,
                discountCents: 0,
                taxCents: 0,
                totalCents: rs.totalCents,
                creditAmountCents: rs.creditAmountCents,
                otherPaymentsCents: Math.max(0, rs.totalCents - rs.creditAmountCents),
                returnStatus: "none",
                returnedCents: 0,
                createdAt: rs.createdAt,
                itemsCount: rs.itemsCount ?? remoteItems.length,
                items: remoteItems,
              });
              indexByFolio.set(rs.folio, nextIdx);
            } else if (mergedSales[existingIdx].id < 0) {
              // Refrescar caché remota previa con los datos recién descargados del ERP (ej. cajero real)
              mergedSales[existingIdx] = {
                ...mergedSales[existingIdx],
                cashierName: resolvedCashierName,
                totalCents: rs.totalCents,
                creditAmountCents: rs.creditAmountCents,
                otherPaymentsCents: Math.max(0, rs.totalCents - rs.creditAmountCents),
                createdAt: rs.createdAt,
                itemsCount: rs.itemsCount ?? remoteItems.length,
                items: remoteItems,
              };
            }
          }
          mergedSales.sort((a, b) => parsePosDateMs(b.createdAt) - parsePosDateMs(a.createdAt));
        }
        setCreditSales(mergedSales);
        if (mergedSales.length > 0) {
          setExpandedSaleId(mergedSales[0].id);
        }

        const mergedPayments = [...localPayments];
        if (remote?.payments?.length) {
          const paymentIdxByFolio = new Map<string, number>();
          mergedPayments.forEach((p, idx) => paymentIdxByFolio.set(p.folio, idx));
          for (const rp of remote.payments) {
            const resolvedCashierName = rp.cashierName?.trim() || rp.cajaNombre?.trim() || null;
            const existingIdx = paymentIdxByFolio.get(rp.folio);
            if (existingIdx === undefined) {
              const nextIdx = mergedPayments.length;
              mergedPayments.push({
                id: -Math.abs(nextIdx + 1),
                folio: rp.folio,
                customerId: customer.id,
                customerName: customer.name,
                sessionId: null,
                userId: 0,
                cashierName: resolvedCashierName,
                paymentMethodId: null,
                method: rp.method,
                amountCents: rp.amountCents,
                previousBalanceCents: 0,
                newBalanceCents: 0,
                reference: "Sincronizado ERP",
                notes: rp.notes ?? null,
                createdAt: rp.createdAt,
              });
              paymentIdxByFolio.set(rp.folio, nextIdx);
            } else if (mergedPayments[existingIdx].id < 0) {
              mergedPayments[existingIdx] = {
                ...mergedPayments[existingIdx],
                cashierName: resolvedCashierName,
                method: rp.method,
                amountCents: rp.amountCents,
                notes: rp.notes ?? null,
                createdAt: rp.createdAt,
              };
            }
          }
          mergedPayments.sort((a, b) => parsePosDateMs(b.createdAt) - parsePosDateMs(a.createdAt));
        }
        setCustomerPayments(mergedPayments);

        // Leer el cliente ya reconciliado por Rust (`get_customer_remote_movements` actualiza `customers.current_balance_cents`
        // con la fórmula única: saldo_ERP + ventas_pendientes_outbox - abonos_pendientes_outbox).
        if (remote) {
          const freshCustomer = await api.customers.get(customer.id).catch(() => null);
          if (freshCustomer) {
            setDetailCustomer(freshCustomer);
            setPaymentCustomer((prev) => (prev?.id === customer.id ? freshCustomer : prev));
            setCustomers((prev) => prev.map((c) => (c.id === customer.id ? freshCustomer : c)));
            onCustomerUpdated?.(freshCustomer);
          }
        }
      })
      .finally(() => {
        setLoadingSales(false);
        setLoadingPayments(false);
      });
  };

  const handleReprintSaleTicket = async (saleId: number, e: React.MouseEvent) => {
    e.stopPropagation();
    setPrintingTicketId(saleId);
    setError(null);
    try {
      await api.printers.printSaleTicket(saleId, { openDrawer: false, isReprint: true });
      api.sales.reprintSale(saleId).catch(() => {});
      setSuccessMsg(`✓ Copia de ticket de compra fiada enviada con éxito a la impresora térmica.`);
    } catch (err: unknown) {
      setError(`Error reimprimiendo ticket: ${String(err)}`);
    } finally {
      setPrintingTicketId(null);
    }
  };

  const handleReprintPaymentTicket = async (paymentId: number, e: React.MouseEvent) => {
    e.stopPropagation();
    setPrintingPaymentId(paymentId);
    setError(null);
    try {
      await api.printers.printCustomerPaymentTicket(paymentId, false);
      setSuccessMsg(`✓ Comprobante de abono enviado con éxito a la impresora térmica.`);
    } catch (err: unknown) {
      setError(`Error reimprimiendo comprobante de abono: ${String(err)}`);
    } finally {
      setPrintingPaymentId(null);
    }
  };

  const handlePrintCustomerStatement = async () => {
    if (!detailCustomer) return;
    setPrintingStatement(true);
    setError(null);
    try {
      const res = await api.customers.printStatement(detailCustomer.id);
      setSuccessMsg(`✓ ${res}`);
    } catch (err: unknown) {
      setError(`Error imprimiendo estado de cuenta: ${String(err)}`);
    } finally {
      setPrintingStatement(false);
    }
  };

  useEffect(() => {
    if (!isOpen) {
      clearPaymentReturnTimer();
      return;
    }
    if (isOpen) {
      isSubmittingPaymentRef.current = false;
      setAbonoSuccessData(null);
      setAutoPrintAbono(false);
      setPaymentReceivedStr("");
      setPaymentReceivedDirty(false);
      setMode("search");
      setDetailCustomer(null);
      setCustomerPayments([]);
      setCreditSales([]);
      setExpandedSaleId(null);
      setActiveTab("creditSales");
      setSearch("");
      setError(null);
      setSuccessMsg(null);
      setSelectedIndex(0);
      setNewName("");
      setNewTaxId("");
      setNewPhone("");
      setNewEmail("");
      setNewAddress("");
      setNewCreditLimitStr("");
      setNewCreditDaysStr("30");
      setEditingCustomerId(null);

      setTimeout(() => searchInputRef.current?.focus(), 50);

      setLoading(true);
      api.customers
        .list()
        .then((res) => {
          setCustomers(res);
          setSelectedIndex(0);
        })
        .catch((err) => {
          console.error("Error al cargar clientes:", err);
          setError("No se pudieron cargar los clientes locales.");
        })
        .finally(() => setLoading(false));

      // Sincronizar clientes en segundo plano desde el ERP (y subir locales pendientes)
      api.sync
        .syncCustomers()
        .then(() => {
          reloadCustomers();
        })
        .catch(() => {});

      // Sincronizar medios de pago dinámicos desde la BD / ERP
      refreshPaymentMethods();
    }
  }, [isOpen]);

  const refreshPaymentMethods = async () => {
    try {
      const allMethods = await api.sync.getPaymentMethods();
      const enabled = allMethods.filter(
        (m) =>
          m.active === 1 &&
          m.terminalEnabled === 1 &&
          m.type !== "CREDITO" &&
          !m.code.toLowerCase().includes("credit") &&
          !m.code.toLowerCase().includes("fiar")
      );
      setAvailableMethods(enabled);

      const defaultMethod =
        enabled.find(
          (m) => m.type === "EFECTIVO" || m.code.toLowerCase().includes("cash")
        ) || enabled[0];

      if (defaultMethod) {
        setSelectedMethodId(defaultMethod.id);
      }
      return enabled;
    } catch (err) {
      console.error("Error cargando medios de pago:", err);
      return [];
    }
  };

  // Búsqueda con debounce
  useEffect(() => {
    if (!isOpen) return;
    if (mode === "payment") {
      refreshPaymentMethods();
    }
  }, [mode, isOpen]);

  useEffect(() => {
    if (!isOpen || mode !== "search") return;
    const t = setTimeout(() => {
      reloadCustomers();
    }, 150);

    return () => clearTimeout(t);
  }, [search, isOpen, mode]);

  // Auto-scroll al cliente seleccionado al navegar con ↑ / ↓
  useEffect(() => {
    if (!isOpen || mode !== "search") return;
    const row = customerRowRefs.current[selectedIndex];
    if (row) {
      row.scrollIntoView({ block: "nearest", behavior: "auto" });
    }
  }, [selectedIndex, mode, isOpen, customers.length]);

  const getPaymentGridCols = () => {
    if (paymentGridRef.current) {
      const template = window.getComputedStyle(paymentGridRef.current).gridTemplateColumns;
      if (template) {
        const parts = template.split(" ").filter((s) => s.trim().length > 0);
        if (parts.length > 0) return parts.length;
      }
    }
    return 4;
  };

  const selectPaymentMethodById = (methodId: string) => {
    setSelectedMethodId(methodId);
    setError(null);
    const pm = availableMethods.find((m) => m.id === methodId);
    const comb = `${pm?.code || ""} ${pm?.type || ""} ${pm?.name || ""}`.toLowerCase();
    const isCash =
      !pm || pm.type === "EFECTIVO" || comb.includes("cash") || comb.includes("efectivo");
    if (!isCash) {
      setPaymentReceivedDirty(false);
      setPaymentReceivedStr(paymentAmountStr);
    }
  };

  const handlePaymentArrowNav = (directionKey: string) => {
    const N = availableMethods.length;
    if (N === 0) return;
    let curIdx = availableMethods.findIndex((m) => m.id === selectedMethodId);
    if (curIdx === -1) curIdx = 0;

    const cols = getPaymentGridCols();
    let nextIdx = curIdx;

    if (directionKey === "ArrowRight") {
      nextIdx = (curIdx + 1) % N;
    } else if (directionKey === "ArrowLeft") {
      nextIdx = (curIdx - 1 + N) % N;
    } else if (directionKey === "ArrowDown") {
      if (curIdx + cols < N) {
        nextIdx = curIdx + cols;
      } else {
        const col = curIdx % cols;
        const totalRows = Math.ceil(N / cols);
        const currentRow = Math.floor(curIdx / cols);
        nextIdx = currentRow < totalRows - 1 ? N - 1 : col < N ? col : 0;
      }
    } else if (directionKey === "ArrowUp") {
      if (curIdx - cols >= 0) {
        nextIdx = curIdx - cols;
      } else {
        const col = curIdx % cols;
        const lastRow = Math.floor((N - 1) / cols);
        const candidate = lastRow * cols + col;
        nextIdx = candidate < N ? candidate : N - 1;
      }
    }

    if (nextIdx !== curIdx && availableMethods[nextIdx]) {
      selectPaymentMethodById(availableMethods[nextIdx].id);
    }
  };

  // Atajos de teclado globales para Escape, Flechas y Enter
  useEffect(() => {
    if (!isOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (abonoSuccessData) return;

      if (mode === "payment" && (e.ctrlKey || e.metaKey) && (e.key === "p" || e.key === "P")) {
        e.preventDefault();
        setAutoPrintAbono((prev) => !prev);
        return;
      }

      if (
        mode === "payment" &&
        ["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp"].includes(e.key)
      ) {
        const isEditingText =
          document.activeElement === paymentRefInputRef.current ||
          document.activeElement === paymentNotesInputRef.current;

        if (isEditingText) {
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            e.stopPropagation();
            handlePaymentArrowNav(e.key);
          }
          return;
        }

        e.preventDefault();
        e.stopPropagation();
        handlePaymentArrowNav(e.key);
        return;
      }

      if (e.key === "Escape") {
        e.preventDefault();
        if (mode === "payment" && detailCustomer) {
          setMode("details");
          setError(null);
        } else if (mode !== "search") {
          setMode("search");
          setTimeout(() => searchInputRef.current?.focus(), 50);
        } else {
          onClose();
        }
      } else if (e.key === "ArrowDown" && mode === "search") {
        if (customers.length > 0) {
          e.preventDefault();
          isKeyboardNavRef.current = true;
          setSelectedIndex((prev) => Math.min(prev + 1, customers.length - 1));
        }
      } else if (e.key === "ArrowUp" && mode === "search") {
        if (customers.length > 0) {
          e.preventDefault();
          isKeyboardNavRef.current = true;
          setSelectedIndex((prev) => Math.max(prev - 1, 0));
        }
      } else if (e.key === "Enter" && mode === "search") {
        if (customers[selectedIndex]) {
          e.preventDefault();
          handleOpenDetails(customers[selectedIndex]);
        }
      } else if (e.key === "Enter" && mode === "details" && detailCustomer) {
        e.preventDefault();
        onSelect(detailCustomer);
        onClose();
        if (canDirectCharge) {
          onConfirmCharge?.(detailCustomer);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    isOpen,
    mode,
    customers,
    selectedIndex,
    detailCustomer,
    canDirectCharge,
    abonoSuccessData,
    availableMethods,
    selectedMethodId,
    paymentAmountStr,
    onClose,
    onSelect,
    onConfirmCharge,
  ]);

  // Manejador de teclado en modo búsqueda (atajos locales adicionales)
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (mode === "search" && (e.key === "F2" || (e.ctrlKey && e.key.toLowerCase() === "n"))) {
      e.preventDefault();
      setMode("create");
      setTimeout(() => newNameInputRef.current?.focus(), 50);
    }
  };

  const handleOpenEdit = (customer: Customer) => {
    setError(null);
    setSuccessMsg(null);
    setEditingCustomerId(customer.id);
    setNewName(customer.name || "");
    setNewTaxId(customer.taxId || "");
    setNewPhone(customer.phone || "");
    setNewEmail(customer.email || "");
    setNewAddress(customer.address || "");
    setNewCreditLimitStr(
      customer.creditLimitCents > 0 ? String(customer.creditLimitCents / 100) : ""
    );
    setNewCreditDaysStr(String(customer.creditDays || 30));
    setMode("create");
    setTimeout(() => newNameInputRef.current?.focus(), 50);
  };

  const handleCreateCustomer = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);

    const name = newName.trim();
    if (!name) {
      setError("El nombre o razón social es obligatorio.");
      newNameInputRef.current?.focus();
      return;
    }

    const parsedCreditDays = parseInt(newCreditDaysStr, 10);
    if (!Number.isFinite(parsedCreditDays) || parsedCreditDays < 1) {
      setError("El plazo de pago debe ser de al menos 1 día.");
      return;
    }

    setCreating(true);
    try {
      const parsedLimitCents = newCreditLimitStr.trim() ? Math.max(0, toCents(newCreditLimitStr)) : 0;

      if (editingCustomerId !== null) {
        const existingEditing =
          detailCustomer?.id === editingCustomerId
            ? detailCustomer
            : customers.find((c) => c.id === editingCustomerId) || null;
        const effectiveLimitCents = canManageCredit
          ? parsedLimitCents
          : (existingEditing?.creditLimitCents ?? 0);
        const effectiveCreditDays = canManageCredit
          ? parsedCreditDays
          : (existingEditing?.creditDays ?? 30);

        const updated = await api.customers.update({
          id: editingCustomerId,
          name,
          taxId: newTaxId.trim() || null,
          phone: newPhone.trim() || null,
          email: newEmail.trim() || null,
          address: newAddress.trim() || null,
          creditLimitCents: effectiveLimitCents,
          creditDays: effectiveCreditDays,
        });
        api.sync.dispatchOutbox().catch(() => {});
        setDetailCustomer(updated);
        setCustomers((prev) => prev.map((c) => (c.id === updated.id ? updated : c)));
        if (currentCustomer?.id === updated.id) {
          onSelect(updated);
        }
        setEditingCustomerId(null);
        setSuccessMsg("✓ Cliente actualizado y encolado para sincronización.");
        setMode("details");
      } else {
        const input: CreateCustomerInput = {
          name,
          taxId: newTaxId.trim() || undefined,
          phone: newPhone.trim() || undefined,
          email: newEmail.trim() || undefined,
          address: newAddress.trim() || undefined,
          creditLimitCents: canManageCredit ? parsedLimitCents : 0,
          creditDays: canManageCredit ? parsedCreditDays : 30,
        };

        const created = await api.customers.create(input);
        // Empujar inmediatamente a la nube sin bloquear la caja
        api.sync.dispatchOutbox().catch(() => {});
        onSelect(created);
        onClose();
      }
    } catch (err: unknown) {
      setError(String(err));
    } finally {
      setCreating(false);
    }
  };

  const handleOpenPayment = (customer: Customer, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    clearPaymentReturnTimer();
    isSubmittingPaymentRef.current = false;
    paymentClientTxIdRef.current = null;
    setPaymentCustomer(customer);
    setPaymentAmountStr("");
    setPaymentReceivedStr("");
    setPaymentReceivedDirty(false);
    setAutoPrintAbono(false);
    setPaymentRef("");
    setPaymentNotes("");
    setError(null);
    setSuccessMsg(null);
    setMode("payment");
    refreshPaymentMethods();
    api.settings
      .getAll()
      .then((sets) => {
        setAutoPrintAbono(
          sets.printer_enabled !== "false" && sets.printer_auto_print === "true"
        );
      })
      .catch(() => {});
    setTimeout(() => paymentAmountInputRef.current?.focus(), 50);

    // Sincronizar en segundo plano movimientos remotos y leer el saldo ya reconciliado por Rust
    const remoteTarget = customer.erpId || `local:${customer.id}`;
    api.customers
      .getRemoteMovements(remoteTarget)
      .then(() => api.customers.get(customer.id))
      .then((freshCustomer) => {
        if (!freshCustomer) return;
        setPaymentCustomer((prev) => (prev?.id === customer.id ? freshCustomer : prev));
        setDetailCustomer((prev) => (prev?.id === customer.id ? freshCustomer : prev));
        setCustomers((prev) => prev.map((c) => (c.id === customer.id ? freshCustomer : c)));
        onCustomerUpdated?.(freshCustomer);
      })
      .catch(() => {});
  };

  const selectedPaymentMethodObj = availableMethods.find((m) => m.id === selectedMethodId);
  const combinedSelPaymentMethod = `${selectedPaymentMethodObj?.code || ""} ${selectedPaymentMethodObj?.type || ""} ${selectedPaymentMethodObj?.name || ""}`.toLowerCase();
  const isCashPaymentMethod =
    !selectedPaymentMethodObj ||
    selectedPaymentMethodObj.type === "EFECTIVO" ||
    combinedSelPaymentMethod.includes("cash") ||
    combinedSelPaymentMethod.includes("efectivo");

  const abonoAmountCents = toCents(paymentAmountStr || 0);
  const abonoReceivedCents = isCashPaymentMethod
    ? paymentReceivedDirty
      ? toCents(paymentReceivedStr || 0)
      : abonoAmountCents
    : abonoAmountCents;
  const abonoChangeCents = isCashPaymentMethod
    ? Math.max(0, abonoReceivedCents - abonoAmountCents)
    : 0;
  const abonoShortfallCents = isCashPaymentMethod
    ? Math.max(0, abonoAmountCents - abonoReceivedCents)
    : 0;

  const handleSubmitPayment = async (e?: React.FormEvent) => {
    if (e) e.preventDefault();
    if (!paymentCustomer || paymentSubmitting || isSubmittingPaymentRef.current) return;
    clearPaymentReturnTimer();

    if ((paymentCustomer.currentBalanceCents || 0) <= 0) {
      setError(`El cliente '${paymentCustomer.name}' no tiene saldo pendiente por cobrar.`);
      return;
    }

    const amountCents = toCents(paymentAmountStr);
    if (amountCents <= 0) {
      setError("El importe del abono debe ser mayor a cero.");
      paymentAmountInputRef.current?.focus();
      return;
    }

    if (amountCents > paymentCustomer.currentBalanceCents) {
      setError(
        `El abono (${formatCents(amountCents)}) no puede superar la deuda actual (${formatCents(paymentCustomer.currentBalanceCents)}).`
      );
      paymentAmountInputRef.current?.focus();
      return;
    }

    const effectiveReceivedCents = isCashPaymentMethod
      ? paymentReceivedDirty
        ? toCents(paymentReceivedStr || 0)
        : amountCents
      : amountCents;

    if (isCashPaymentMethod && effectiveReceivedCents < amountCents) {
      setError(
        `El billete entregado (${formatCents(effectiveReceivedCents)}) es menor al monto a abonar (${formatCents(amountCents)}).`
      );
      paymentReceivedInputRef.current?.focus();
      return;
    }

    const effectiveChangeCents = isCashPaymentMethod
      ? Math.max(0, effectiveReceivedCents - amountCents)
      : 0;
    const shouldPrint = autoPrintAbono;

    isSubmittingPaymentRef.current = true;
    setPaymentSubmitting(true);
    setError(null);

    const selectedMethodObj = availableMethods.find((m) => m.id === selectedMethodId);
    const paymentKey = `${paymentCustomer.id}|${amountCents}|${selectedMethodObj?.id || selectedMethodId || "cash"}|${paymentRef.trim()}`;
    if (!paymentClientTxIdRef.current || paymentClientTxIdRef.current.key !== paymentKey) {
      paymentClientTxIdRef.current = {
        key: paymentKey,
        txId: `abono-${currentUserId || 1}-${paymentCustomer.id}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
      };
    }

    try {
      const input: RecordCustomerPaymentInput = {
        customerId: paymentCustomer.id,
        userId: currentUserId || 1,
        paymentMethodId: selectedMethodObj?.id || selectedMethodId || undefined,
        method: selectedMethodObj?.name || "Efectivo",
        amountCents,
        reference: paymentRef.trim() || undefined,
        notes: paymentNotes.trim() || undefined,
        clientTxId: paymentClientTxIdRef.current.txId,
      };

      const receipt = await api.customers.recordPayment(input);
      paymentClientTxIdRef.current = null;
      playScanSuccess();

      const updatedCustomer: Customer = {
        ...paymentCustomer,
        currentBalanceCents: receipt.newBalanceCents,
      };
      setPaymentCustomer(updatedCustomer);
      setCustomers((prev) => prev.map((c) => (c.id === updatedCustomer.id ? updatedCustomer : c)));
      onCustomerUpdated?.(updatedCustomer);
      if (currentCustomer?.id === updatedCustomer.id) {
        onSelect(updatedCustomer);
      }

      const wasViewingOtherCustomer = detailCustomer?.id !== updatedCustomer.id;
      setDetailCustomer(updatedCustomer);
      setCustomerPayments((prev) => [receipt, ...prev.filter((p) => p.folio !== receipt.folio)]);
      setMode("details");

      // Mostrar ventana de confirmación Sello Heroico "¡Abono Registrado!" de inmediato
      setAbonoSuccessData({
        payment: receipt,
        paymentMethod: selectedMethodObj,
        receivedCents: effectiveReceivedCents,
        changeCents: effectiveChangeCents,
      });

      // Empujar primero el abono al ERP y, solo tras despachar el Outbox, hidratar movimientos sin condición de carrera
      api.sync
        .dispatchOutbox()
        .catch(() => {})
        .finally(() => {
          reloadCustomers();
          if (wasViewingOtherCustomer) {
            handleOpenDetails(updatedCustomer);
          }
        });

      // Impresión opcional de comprobante térmico y/o apertura de cajón monedero según openDrawer del medio de pago
      const methodOpensDrawer = selectedMethodObj
        ? selectedMethodObj.openDrawer === 1
        : isCashPaymentMethod;
      const shouldOpenDrawerForAbono = methodOpensDrawer || effectiveChangeCents > 0;

      api.settings
        .getAll()
        .then(async (sets) => {
          const printerEnabled = sets.printer_enabled !== "false";
          const drawerEnabled = sets.drawer_enabled !== "false";
          let ticketPrinted = false;

          if (shouldPrint && printerEnabled) {
            try {
              await api.printers.printCustomerPaymentTicket(receipt.id, shouldOpenDrawerForAbono);
              ticketPrinted = true;
            } catch (printErr) {
              console.warn("[Abono-Print] No se pudo imprimir comprobante automáticamente:", printErr);
              setError(
                `Abono registrado correctamente, pero no se pudo imprimir el comprobante: ${String(printErr)}`
              );
            }
          }

          if (!ticketPrinted && drawerEnabled && shouldOpenDrawerForAbono) {
            api.settings.testOpenDrawer().catch((drawerErr) => {
              console.warn("[Abono-Drawer] No se pudo enviar pulso al cajón:", drawerErr);
            });
          }
        })
        .catch(() => {});
    } catch (err: unknown) {
      setError(String(err));
    } finally {
      isSubmittingPaymentRef.current = false;
      setPaymentSubmitting(false);
    }
  };

  if (!isOpen) return null;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 dark:bg-black/85 backdrop-blur-sm flex items-center justify-center p-4 transition-colors"
      onKeyDown={handleKeyDown}
    >
      <div className="bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 w-full max-w-2xl max-h-[92vh] rounded-2xl shadow-2xl flex flex-col overflow-hidden animate-in fade-in zoom-in-95 duration-150 transition-colors">
        {/* HEADER */}
        <div className="shrink-0 bg-gradient-to-r from-emerald-600 to-teal-700 px-6 py-3.5 text-white flex items-center justify-between">
          <div className="flex items-center gap-2">
            <span className="bg-emerald-900/60 text-emerald-100 text-xs px-2.5 py-1 rounded font-mono font-bold">
              F2
            </span>
            <div>
              <h2 className="text-base font-bold flex items-center gap-2">
                <span>Gestión de Clientes y Cartera (CxC)</span>
                {currentCustomer && (
                  <span className="text-xs bg-emerald-500/30 text-emerald-100 px-2 py-0.5 rounded-full font-mono">
                    Actual: {currentCustomer.name}
                  </span>
                )}
              </h2>
              <p className="text-xs text-emerald-100/80">
                Selecciona titular para venta a crédito, consulta saldos y recibe abonos en mostrador
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {mode === "search" ? (
              <button
                type="button"
                onClick={() => {
                  setMode("create");
                  setError(null);
                  setTimeout(() => newNameInputRef.current?.focus(), 50);
                }}
                className="px-3 py-1.5 rounded-xl text-xs font-bold transition-all flex items-center gap-1.5 cursor-pointer border bg-white/10 hover:bg-white/20 border-white/20 text-white"
              >
                <span>+ Nuevo Cliente (Ctrl+N)</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={() => {
                  setMode("search");
                  setError(null);
                  setTimeout(() => searchInputRef.current?.focus(), 50);
                }}
                className="px-3 py-1.5 rounded-xl text-xs font-bold transition-all flex items-center gap-1.5 cursor-pointer border bg-white/10 hover:bg-white/20 border-white/20 text-white"
              >
                <span>🔍 Volver a Buscar</span>
              </button>
            )}
            <button
              onClick={onClose}
              className="text-white/80 hover:text-white text-lg font-bold px-2 py-1 cursor-pointer"
            >
              ✕
            </button>
          </div>
        </div>

        {/* FEEDBACK & ERRORES */}
        {error && (
          <div className="bg-rose-50 dark:bg-rose-950/60 border-b border-rose-200 dark:border-rose-900/50 px-6 py-2.5 text-xs text-rose-700 dark:text-rose-300 font-semibold flex items-center justify-between">
            <span>⚠️ {error}</span>
            <button onClick={() => setError(null)} className="text-rose-400 hover:text-rose-600">✕</button>
          </div>
        )}

        {successMsg && (
          <div className="bg-emerald-50 dark:bg-emerald-950/60 border-b border-emerald-200 dark:border-emerald-900/50 px-6 py-2.5 text-xs text-emerald-700 dark:text-emerald-300 font-semibold">
            {successMsg}
          </div>
        )}

        {/* CONTENIDO SEGÚN MODO */}
        {mode === "search" ? (
          <div className="flex-1 overflow-hidden flex flex-col p-4 sm:p-6 space-y-4">
            {/* INPUT DE BÚSQUEDA */}
            <div className="relative">
              <span className="absolute left-3.5 top-1/2 -translate-y-1/2 text-slate-400 text-sm">🔍</span>
              <input
                ref={searchInputRef}
                type="text"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Buscar por Nombre, Cédula/NIT o Teléfono..."
                className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl pl-10 pr-4 py-2.5 text-sm text-slate-900 dark:text-white placeholder:text-slate-400 focus:outline-none transition-colors"
              />
              {loading && (
                <span className="absolute right-3.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 animate-spin">
                  ⏳
                </span>
              )}
            </div>

            {/* LISTA DE CLIENTES */}
            <div
              onMouseMove={() => {
                isKeyboardNavRef.current = false;
              }}
              className="flex-1 overflow-y-auto space-y-2 pr-1 min-h-[16rem] max-h-[55vh]"
            >
              {customers.length === 0 && !loading ? (
                <div className="py-10 text-center space-y-3">
                  <p className="text-xs text-slate-500 dark:text-slate-400">
                    No se encontraron clientes con el término "{search}".
                  </p>
                  <button
                    type="button"
                    onClick={() => {
                      setMode("create");
                      setNewName(search);
                      setTimeout(() => newNameInputRef.current?.focus(), 50);
                    }}
                    className="px-4 py-2 bg-emerald-600 hover:bg-emerald-500 text-white rounded-xl text-xs font-bold transition-colors cursor-pointer"
                  >
                    + Registrar "{search || "Nuevo Cliente"}"
                  </button>
                </div>
              ) : (
                customers.map((c, idx) => {
                  const isSelected = selectedIndex === idx;
                  const isCurrent = currentCustomer?.id === c.id;
                  const hasDebt = (c.currentBalanceCents || 0) > 0;
                  const hasCreditLimit = (c.creditLimitCents || 0) > 0;

                  return (
                    <div
                      key={c.id}
                      ref={(el) => {
                        customerRowRefs.current[idx] = el;
                      }}
                      onClick={() => handleOpenDetails(c)}
                      onMouseEnter={() => {
                        if (!isKeyboardNavRef.current) {
                          setSelectedIndex(idx);
                        }
                      }}
                      className={`p-3 rounded-xl border flex items-center justify-between cursor-pointer transition-all ${
                        isSelected
                          ? "bg-emerald-50 dark:bg-emerald-950/50 border-emerald-400 dark:border-emerald-600 shadow-xs"
                          : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-800 hover:border-slate-300 dark:hover:border-slate-700"
                      }`}
                    >
                      <div className="flex items-center gap-3 min-w-0">
                        <div
                          className={`w-9 h-9 rounded-full shrink-0 flex items-center justify-center font-bold text-xs uppercase ${
                            isSelected
                              ? "bg-emerald-600 text-white"
                              : "bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300"
                          }`}
                        >
                          {c.name.substring(0, 2)}
                        </div>
                        <div className="min-w-0">
                          <div className="flex items-center gap-2 flex-wrap">
                            <span className="font-bold text-sm text-slate-900 dark:text-white truncate">
                              {c.name}
                            </span>
                            {hasDebt && (
                              <span className="text-[0.7rem] font-mono bg-amber-100 dark:bg-amber-950/80 text-amber-800 dark:text-amber-300 border border-amber-300 dark:border-amber-800 px-2 py-0.2 rounded font-bold">
                                Deuda: {formatCents(c.currentBalanceCents)}
                              </span>
                            )}
                            {hasCreditLimit && (
                              <span className="text-[0.7rem] font-mono bg-blue-50 dark:bg-blue-950/60 text-blue-700 dark:text-blue-300 border border-blue-200 dark:border-blue-900 px-1.5 py-0.2 rounded">
                                Cupo Disp: {formatCents(Math.max(0, c.creditLimitCents - (c.currentBalanceCents || 0)))}
                              </span>
                            )}
                          </div>
                          <div className="flex items-center gap-3 text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                            {c.taxId && <span>Doc: <span className="font-mono text-slate-700 dark:text-slate-300">{c.taxId}</span></span>}
                            {c.phone && <span>Tel: <span className="font-mono text-slate-700 dark:text-slate-300">{c.phone}</span></span>}
                            {c.address && <span className="truncate max-w-[140px]">{c.address}</span>}
                          </div>
                        </div>
                      </div>

                      <div className="flex items-center gap-1.5 shrink-0 ml-2">
                        {/* BOTÓN RÁPIDO PARA ABONAR A CUENTA */}
                        <button
                          type="button"
                          onClick={(e) => handleOpenPayment(c, e)}
                          title="Registrar abono de dinero a su cuenta de crédito"
                          className="px-2.5 py-1.5 rounded-lg text-xs font-bold bg-amber-500/10 hover:bg-amber-500/20 text-amber-700 dark:text-amber-400 border border-amber-300/60 dark:border-amber-700/60 transition-colors cursor-pointer flex items-center gap-1"
                        >
                          <span>💵</span>
                          <span>Abonar</span>
                        </button>

                        {/* BOTÓN PARA VER DETALLES (ENTER) */}
                        <button
                          type="button"
                          onClick={(e) => handleOpenDetails(c, e)}
                          title="Ver detalles completos y estado de cartera (Enter)"
                          className="px-2.5 py-1.5 rounded-lg text-xs font-semibold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 border border-slate-200 dark:border-slate-700 transition-colors cursor-pointer flex items-center gap-1"
                        >
                          <span>Detalles</span>
                          {isSelected && (
                            <span className="hidden sm:inline-block text-[0.65rem] font-mono font-bold text-emerald-700 dark:text-emerald-300 bg-emerald-100 dark:bg-emerald-900/60 px-1 py-0.2 rounded">
                              Enter
                            </span>
                          )}
                        </button>

                        {/* BOTÓN EXPLÍCITO DE SELECCIONAR / SELECCIONADO */}
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            onSelect(c);
                            onClose();
                          }}
                          title={
                            isCurrent
                              ? "Este cliente ya está seleccionado en el ticket actual"
                              : "Asignar este cliente al ticket actual"
                          }
                          className={`px-3 py-1.5 rounded-lg text-xs font-bold transition-colors cursor-pointer flex items-center gap-1 ${
                            isCurrent
                              ? "bg-emerald-100 dark:bg-emerald-900/70 text-emerald-800 dark:text-emerald-200 border border-emerald-400 dark:border-emerald-600 shadow-2xs"
                              : "bg-emerald-600 hover:bg-emerald-500 text-white shadow-2xs"
                          }`}
                        >
                          <span>✓</span>
                          <span>{isCurrent ? "Seleccionado" : "Seleccionar"}</span>
                        </button>
                      </div>
                    </div>
                  );
                })
              )}
            </div>

            {/* AYUDA / ATAJOS */}
            <div className="flex items-center justify-between text-xs text-slate-400 dark:text-slate-500 pt-1 border-t border-slate-100 dark:border-slate-800">
              <div className="flex gap-4">
                <span><kbd className="font-mono bg-slate-100 dark:bg-slate-800 px-1 py-0.5 rounded text-[0.7rem]">↑↓</kbd> Navegar</span>
                <span><kbd className="font-mono bg-slate-100 dark:bg-slate-800 px-1 py-0.5 rounded text-[0.7rem]">Enter</kbd> Ver Detalles</span>
                <span><kbd className="font-mono bg-slate-100 dark:bg-slate-800 px-1 py-0.5 rounded text-[0.7rem]">Esc</kbd> Cerrar</span>
              </div>
              <span className="font-mono">{customers.length} cliente(s)</span>
            </div>
          </div>
        ) : mode === "details" && detailCustomer ? (
          /* MODO DETALLES DEL CLIENTE Y ESTADO DE CARTERA */
          <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
            <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-3.5">
              {/* CABECERA DE FICHA DEL CLIENTE */}
            <div className="p-4 bg-slate-50 dark:bg-slate-950/60 rounded-2xl border border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-center gap-3.5">
                <div className="w-12 h-12 rounded-2xl bg-emerald-600 text-white flex items-center justify-center font-black text-base uppercase shadow-sm">
                  {detailCustomer.name.substring(0, 2)}
                </div>
                <div>
                  <div className="flex items-center gap-2 flex-wrap">
                    <h3 className="text-base font-black text-slate-900 dark:text-white">
                      {detailCustomer.name}
                    </h3>
                    {currentCustomer?.id === detailCustomer.id && (
                      <span className="text-[0.7rem] font-mono bg-emerald-100 dark:bg-emerald-900/60 text-emerald-800 dark:text-emerald-300 px-2 py-0.5 rounded-full font-bold">
                        ✓ Seleccionado en el Ticket
                      </span>
                    )}
                    {detailCustomer.isCreditBlocked ? (
                      <span className="text-[0.7rem] font-mono bg-rose-100 dark:bg-rose-950 text-rose-700 dark:text-rose-300 border border-rose-300 dark:border-rose-800 px-2 py-0.5 rounded-full font-bold">
                        🔒 Crédito Bloqueado
                      </span>
                    ) : (
                      <span className="text-[0.7rem] font-mono bg-sky-50 dark:bg-sky-950/60 text-sky-700 dark:text-sky-300 border border-sky-200 dark:border-sky-800 px-2 py-0.5 rounded-full font-semibold">
                        Crédito Activo
                      </span>
                    )}
                  </div>
                  <p className="text-xs text-slate-500 dark:text-slate-400 font-mono mt-0.5">
                    Cédula / NIT: <strong className="text-slate-800 dark:text-slate-200">{detailCustomer.taxId || "No registrado"}</strong>
                  </p>
                </div>
              </div>

              <div className="flex items-center gap-2 self-start sm:self-center">
                <button
                  type="button"
                  onClick={() => handleOpenEdit(detailCustomer)}
                  className="px-3.5 py-2 rounded-xl text-xs font-bold bg-slate-200/80 hover:bg-slate-300/80 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-800 dark:text-slate-200 border border-slate-300 dark:border-slate-700 transition-colors cursor-pointer flex items-center justify-center gap-1.5"
                >
                  <span>✏️</span>
                  <span>Editar</span>
                </button>
                <button
                  type="button"
                  onClick={(e) => handleOpenPayment(detailCustomer, e)}
                  className="px-3.5 py-2 rounded-xl text-xs font-bold bg-amber-500/15 hover:bg-amber-500/25 text-amber-800 dark:text-amber-300 border border-amber-300 dark:border-amber-700/70 transition-colors cursor-pointer flex items-center justify-center gap-1.5"
                >
                  <span>💵</span>
                  <span>Registrar Abono</span>
                </button>
              </div>
            </div>

            {/* KPIs FINANCIEROS DE CARTERA */}
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
              <div className="p-3 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase tracking-wider font-bold text-slate-400 block">
                  Saldo Deudor
                </span>
                <span
                  className={`text-sm font-mono font-black mt-0.5 block ${
                    (detailCustomer.currentBalanceCents || 0) > 0
                      ? "text-amber-600 dark:text-amber-400"
                      : "text-emerald-600 dark:text-emerald-400"
                  }`}
                >
                  {formatCents(detailCustomer.currentBalanceCents || 0)}
                </span>
              </div>

              <div className="p-3 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase tracking-wider font-bold text-slate-400 block">
                  Cupo Autorizado
                </span>
                <span className="text-sm font-mono font-bold text-slate-800 dark:text-slate-200 mt-0.5 block">
                  {(detailCustomer.creditLimitCents || 0) > 0
                    ? formatCents(detailCustomer.creditLimitCents)
                    : "Sin cupo ($0)"}
                </span>
              </div>

              <div className="p-3 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase tracking-wider font-bold text-slate-400 block">
                  Cupo Disponible
                </span>
                <span className="text-sm font-mono font-bold text-blue-600 dark:text-blue-400 mt-0.5 block">
                  {(detailCustomer.creditLimitCents || 0) > 0
                    ? formatCents(
                        Math.max(
                          0,
                          (detailCustomer.creditLimitCents || 0) -
                            (detailCustomer.currentBalanceCents || 0)
                        )
                      )
                    : "$0.00"}
                </span>
              </div>

              <div className="p-3 rounded-xl bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase tracking-wider font-bold text-slate-400 block">
                  Plazo Autorizado
                </span>
                <span className="text-sm font-mono font-bold text-slate-800 dark:text-slate-200 mt-0.5 block">
                  {detailCustomer.creditDays || 30} días
                </span>
              </div>
            </div>

            {/* DATOS DE CONTACTO Y UBICACIÓN */}
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-xs">
              <div className="p-3 rounded-xl bg-slate-50 dark:bg-slate-950/50 border border-slate-200/80 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase font-bold text-slate-400 block">
                  📞 Teléfono / WhatsApp
                </span>
                <span className="font-mono font-semibold text-slate-800 dark:text-slate-200 mt-0.5 block">
                  {detailCustomer.phone || "No registrado"}
                </span>
              </div>

              <div className="p-3 rounded-xl bg-slate-50 dark:bg-slate-950/50 border border-slate-200/80 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase font-bold text-slate-400 block">
                  ✉️ Correo Electrónico
                </span>
                <span className="font-medium text-slate-800 dark:text-slate-200 mt-0.5 block truncate">
                  {detailCustomer.email || "No registrado"}
                </span>
              </div>

              <div className="p-3 rounded-xl bg-slate-50 dark:bg-slate-950/50 border border-slate-200/80 dark:border-slate-800">
                <span className="text-[0.7rem] uppercase font-bold text-slate-400 block">
                  📍 Dirección
                </span>
                <span className="font-medium text-slate-800 dark:text-slate-200 mt-0.5 block truncate">
                  {detailCustomer.address || "No registrada"}
                </span>
              </div>
            </div>

            {/* TABS DE CONSULTA DE CARTERA */}
            <div className="flex border-b border-slate-200 dark:border-slate-800 gap-1 pt-1">
              <button
                type="button"
                onClick={() => setActiveTab("creditSales")}
                className={`px-3 py-2 text-xs font-bold transition-all border-b-2 flex items-center gap-1.5 cursor-pointer ${
                  activeTab === "creditSales"
                    ? "border-emerald-500 text-emerald-600 dark:text-emerald-400 bg-emerald-50/50 dark:bg-emerald-950/30"
                    : "border-transparent text-slate-500 hover:text-slate-700 dark:text-slate-400 dark:hover:text-slate-200"
                }`}
              >
                <span>🛍️ Compras Anotadas</span>
                <span className="text-[0.7rem] px-1.5 py-0.2 rounded-full font-mono bg-slate-200 dark:bg-slate-800 text-slate-700 dark:text-slate-300">
                  {creditSales.length}
                </span>
              </button>

              <button
                type="button"
                onClick={() => setActiveTab("payments")}
                className={`px-3 py-2 text-xs font-bold transition-all border-b-2 flex items-center gap-1.5 cursor-pointer ${
                  activeTab === "payments"
                    ? "border-emerald-500 text-emerald-600 dark:text-emerald-400 bg-emerald-50/50 dark:bg-emerald-950/30"
                    : "border-transparent text-slate-500 hover:text-slate-700 dark:text-slate-400 dark:hover:text-slate-200"
                }`}
              >
                <span>💵 Historial de Abonos</span>
                <span className="text-[0.7rem] px-1.5 py-0.2 rounded-full font-mono bg-slate-200 dark:bg-slate-800 text-slate-700 dark:text-slate-300">
                  {customerPayments.length}
                </span>
              </button>

              <button
                type="button"
                onClick={() => setActiveTab("kardex")}
                className={`px-3 py-2 text-xs font-bold transition-all border-b-2 flex items-center gap-1.5 cursor-pointer ${
                  activeTab === "kardex"
                    ? "border-emerald-500 text-emerald-600 dark:text-emerald-400 bg-emerald-50/50 dark:bg-emerald-950/30"
                    : "border-transparent text-slate-500 hover:text-slate-700 dark:text-slate-400 dark:hover:text-slate-200"
                }`}
              >
                <span>⚖️ Extracto Kardex</span>
              </button>
            </div>

            {/* CONTENIDO SEGÚN PESTAÑA */}
            {activeTab === "creditSales" ? (
              <div className="space-y-2">
                {loadingSales ? (
                  <div className="py-8 text-center text-xs text-slate-400">
                    Cargando compras anotadas al crédito...
                  </div>
                ) : creditSales.length === 0 ? (
                  <div className="py-8 text-center rounded-xl border border-dashed border-slate-200 dark:border-slate-800 p-4">
                    <span className="text-2xl block mb-1">🛒</span>
                    <p className="text-xs text-slate-500 dark:text-slate-400 font-medium">
                      El cliente no tiene compras anotadas al crédito registradas.
                    </p>
                  </div>
                ) : (
                  creditSales.map((sale) => {
                    const isExpanded = expandedSaleId === sale.id;
                    return (
                      <div
                        key={sale.id}
                        className="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 overflow-hidden shadow-2xs transition-all"
                      >
                        {/* CABECERA DE LA COMPRA */}
                        <div
                          onClick={() => setExpandedSaleId(isExpanded ? null : sale.id)}
                          className="px-3.5 py-2.5 flex items-center justify-between cursor-pointer hover:bg-slate-50 dark:hover:bg-slate-800/50 transition-colors"
                        >
                          <div className="flex items-center gap-2.5">
                            <span className="text-xs text-slate-400 font-mono">
                              {isExpanded ? "▼" : "►"}
                            </span>
                            <div>
                              <div className="flex items-center gap-2 flex-wrap">
                                <span className="font-mono font-bold text-xs text-slate-900 dark:text-white">
                                  {sale.folio}
                                </span>
                                <span className="text-xs text-slate-400">
                                  {formatPosDateTime(sale.createdAt)}
                                </span>
                                {sale.cashierName && (
                                  <span className="inline-flex items-center gap-1 text-[0.7rem] bg-sky-50 dark:bg-sky-950/60 text-sky-700 dark:text-sky-300 border border-sky-200/80 dark:border-sky-800/80 px-2 py-0.5 rounded-md font-medium">
                                    <span className="text-slate-400 dark:text-sky-400/80">Cajero:</span>
                                    <strong className="font-bold">{sale.cashierName}</strong>
                                  </span>
                                )}
                              </div>
                              <div className="text-xs text-slate-500 mt-0.5">
                                {sale.itemsCount} producto(s)
                                {sale.otherPaymentsCents > 0 && (
                                  <span className="ml-2 text-emerald-600 dark:text-emerald-400 font-mono">
                                    (Pagó {formatCents(sale.otherPaymentsCents)} de contado)
                                  </span>
                                )}
                              </div>
                            </div>
                          </div>

                          <div className="text-right">
                            <span className="text-xs font-mono font-black text-amber-600 dark:text-amber-400 block">
                              Fiado: {formatCents(sale.creditAmountCents)}
                            </span>
                            {sale.totalCents !== sale.creditAmountCents && (
                              <span className="text-[0.7rem] font-mono text-slate-400 block">
                                Total ticket: {formatCents(sale.totalCents)}
                              </span>
                            )}
                          </div>
                        </div>

                        {/* DETALLE EXPANDIBLE DE PRODUCTOS COMPRADOS */}
                        {isExpanded && (() => {
                          const itemsSumCents = sale.items.reduce((acc, it) => acc + it.totalCents, 0);
                          const diffCents = sale.totalCents - itemsSumCents;
                          return (
                            <div className="border-t border-slate-100 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 p-3 space-y-2">
                              <div className="overflow-x-auto">
                                <table className="w-full text-left text-xs">
                                  <thead>
                                    <tr className="text-slate-400 uppercase text-[0.65rem] border-b border-slate-200 dark:border-slate-800">
                                      <th className="pb-1 font-semibold">Cant.</th>
                                      <th className="pb-1 font-semibold">Descripción del Producto</th>
                                      <th className="pb-1 font-semibold text-right">P. Unit</th>
                                      <th className="pb-1 font-semibold text-right">Total</th>
                                    </tr>
                                  </thead>
                                  <tbody className="divide-y divide-slate-100 dark:divide-slate-800/60 font-mono">
                                    {sale.items.map((item) => (
                                      <tr key={item.id}>
                                        <td className="py-1 text-slate-600 dark:text-slate-300 font-bold">
                                          {item.quantity % 1 === 0 ? item.quantity : item.quantity.toFixed(2)} {item.unit || "und"}
                                        </td>
                                        <td className="py-1 text-slate-800 dark:text-slate-200 font-sans font-medium">
                                          {item.description}
                                        </td>
                                        <td className="py-1 text-right text-slate-500">
                                          {formatCents(item.unitPriceCents)}
                                        </td>
                                        <td className="py-1 text-right font-bold text-slate-900 dark:text-slate-100">
                                          {formatCents(item.totalCents)}
                                        </td>
                                      </tr>
                                    ))}
                                    {diffCents !== 0 && (
                                      <tr className="bg-amber-50/60 dark:bg-amber-950/20">
                                        <td className="py-1 text-amber-700 dark:text-amber-300 font-bold">
                                          1 und
                                        </td>
                                        <td className="py-1 text-amber-800 dark:text-amber-200 font-sans italic">
                                          {diffCents > 0
                                            ? "Otros ítems / venta libre / servicio (sin detalle en servidor)"
                                            : "Descuento / ajuste por precio histórico"}
                                        </td>
                                        <td className="py-1 text-right text-amber-700 dark:text-amber-300">
                                          {formatCents(diffCents)}
                                        </td>
                                        <td className="py-1 text-right font-bold text-amber-800 dark:text-amber-200">
                                          {formatCents(diffCents)}
                                        </td>
                                      </tr>
                                    )}
                                  </tbody>
                                  <tfoot className="border-t border-slate-200 dark:border-slate-700 font-mono">
                                    <tr>
                                      <td colSpan={3} className="pt-1.5 text-right text-[0.7rem] uppercase font-sans font-bold text-slate-500">
                                        Total Ticket:
                                      </td>
                                      <td className="pt-1.5 text-right font-black text-slate-900 dark:text-white">
                                        {formatCents(sale.totalCents)}
                                      </td>
                                    </tr>
                                    {sale.otherPaymentsCents > 0 && (
                                      <tr>
                                        <td colSpan={3} className="pt-0.5 text-right text-[0.7rem] uppercase font-sans font-bold text-emerald-600 dark:text-emerald-400">
                                          Abonado de contado en caja:
                                        </td>
                                        <td className="pt-0.5 text-right font-bold text-emerald-600 dark:text-emerald-400">
                                          -{formatCents(sale.otherPaymentsCents)}
                                        </td>
                                      </tr>
                                    )}
                                    <tr>
                                      <td colSpan={3} className="pt-0.5 text-right text-[0.7rem] uppercase font-sans font-black text-amber-700 dark:text-amber-400">
                                        Saldo Fiado:
                                      </td>
                                      <td className="pt-0.5 text-right font-black text-amber-700 dark:text-amber-400">
                                        {formatCents(sale.creditAmountCents)}
                                      </td>
                                    </tr>
                                  </tfoot>
                                </table>
                              </div>

                              <div className="flex items-center justify-between gap-2 flex-wrap pt-1 border-t border-slate-200 dark:border-slate-800 text-xs">
                                <div className="flex items-center gap-3 flex-wrap text-slate-500">
                                  <span>
                                    Folio Ticket: <strong className="font-mono text-slate-800 dark:text-slate-200">{sale.folio}</strong>
                                  </span>
                                  {sale.cashierName && (
                                    <span>
                                      Atendió: <strong className="text-slate-800 dark:text-slate-200">{sale.cashierName}</strong>
                                    </span>
                                  )}
                                </div>
                                {sale.id > 0 ? (
                                  <button
                                    type="button"
                                    onClick={(e) => handleReprintSaleTicket(sale.id, e)}
                                    disabled={printingTicketId === sale.id}
                                    className="px-2.5 py-1 rounded-lg text-xs font-bold bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 transition-colors cursor-pointer flex items-center gap-1.5 shadow-2xs"
                                  >
                                    <span>🖨️</span>
                                    <span>{printingTicketId === sale.id ? "Imprimiendo..." : "Reimprimir Ticket"}</span>
                                  </button>
                                ) : (
                                  <span className="text-[0.7rem] font-mono text-slate-400">
                                    Sincronizado de otra caja
                                  </span>
                                )}
                              </div>
                            </div>
                          );
                        })()}
                      </div>
                    );
                  })
                )}
              </div>
            ) : null}

            {activeTab === "payments" ? (
              <div className="rounded-xl border border-slate-200 dark:border-slate-800 overflow-hidden">
                <div className="max-h-56 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-800 text-xs">
                  {loadingPayments ? (
                    <div className="py-6 text-center text-slate-400">
                      Cargando historial de abonos...
                    </div>
                  ) : customerPayments.length === 0 ? (
                    <div className="py-6 text-center text-slate-400">
                      No hay abonos registrados para este cliente.
                    </div>
                  ) : (
                    customerPayments.map((pay) => (
                      <div
                        key={pay.id}
                        className="px-3.5 py-2.5 flex items-center justify-between bg-white dark:bg-slate-900 hover:bg-slate-50 dark:hover:bg-slate-800/40 transition-colors"
                      >
                        <div>
                          <div className="flex items-center gap-2 flex-wrap">
                            <span className="font-mono font-bold text-slate-800 dark:text-slate-200">
                              {pay.folio}
                            </span>
                            <span className="text-[0.7rem] bg-emerald-50 dark:bg-emerald-950/60 text-emerald-700 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800 px-1.5 py-0.2 rounded font-semibold">
                              {pay.method || "Efectivo"}
                            </span>
                            {pay.cashierName && (
                              <span className="text-[0.7rem] bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 px-1.5 py-0.2 rounded font-medium">
                                Cajero: {pay.cashierName}
                              </span>
                            )}
                          </div>
                          <span className="text-slate-400 text-xs block mt-0.5">
                            {formatPosDateTime(pay.createdAt)} {pay.reference ? `• Ref: ${pay.reference}` : ""} {pay.notes ? `• ${pay.notes}` : ""}
                          </span>
                        </div>
                        <div className="flex items-center gap-3">
                          <div className="text-right font-mono">
                            <span className="font-bold text-emerald-600 dark:text-emerald-400 block">
                              +{formatCents(pay.amountCents)}
                            </span>
                            <span className="text-[0.7rem] text-slate-400 block">
                              {pay.id > 0
                                ? `Saldo: ${formatCents(pay.newBalanceCents)}`
                                : "Sincronizado ERP"}
                            </span>
                          </div>
                          {pay.id > 0 && (
                            <button
                              type="button"
                              onClick={(e) => handleReprintPaymentTicket(pay.id, e)}
                              disabled={printingPaymentId === pay.id}
                              title="Reimprimir comprobante térmico de este abono"
                              className="px-2 py-1 rounded-lg text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 transition-colors cursor-pointer shrink-0"
                            >
                              {printingPaymentId === pay.id ? "⏳" : "🖨️"}
                            </button>
                          )}
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>
            ) : null}

            {activeTab === "kardex" ? (
              <div className="rounded-xl border border-slate-200 dark:border-slate-800 overflow-hidden">
                <div className="max-h-56 overflow-y-auto divide-y divide-slate-100 dark:divide-slate-800 text-xs">
                  {(() => {
                    const movements = [
                      ...creditSales.map((s) => ({
                        id: `sale-${s.id}`,
                        type: "DEBITO" as const,
                        folio: s.folio,
                        date: s.createdAt,
                        cashierName: s.cashierName ?? null,
                        description: `Compra a crédito (${s.itemsCount} productos)`,
                        amountCents: s.creditAmountCents,
                      })),
                      ...customerPayments.map((p) => ({
                        id: `pay-${p.id}`,
                        type: "CREDITO" as const,
                        folio: p.folio,
                        date: p.createdAt,
                        cashierName: p.cashierName ?? null,
                        description: `Abono en caja (${p.method || "Efectivo"})`,
                        amountCents: p.amountCents,
                      })),
                    ].sort((a, b) => parsePosDateMs(b.date) - parsePosDateMs(a.date));

                    if (movements.length === 0) {
                      return (
                        <div className="py-6 text-center text-slate-400">
                          No hay movimientos registrados en la cuenta del cliente.
                        </div>
                      );
                    }

                    return movements.map((mov) => (
                      <div
                        key={mov.id}
                        className="px-3.5 py-2.5 flex items-center justify-between bg-white dark:bg-slate-900"
                      >
                        <div className="flex items-center gap-2.5">
                          <span
                            className={`w-6 h-6 rounded-lg flex items-center justify-center text-xs font-bold ${
                              mov.type === "DEBITO"
                                ? "bg-amber-100 text-amber-700 dark:bg-amber-950 dark:text-amber-300"
                                : "bg-emerald-100 text-emerald-700 dark:bg-emerald-950 dark:text-emerald-300"
                            }`}
                          >
                            {mov.type === "DEBITO" ? "+" : "-"}
                          </span>
                          <div>
                            <div className="flex items-center gap-2 flex-wrap">
                              <span className="font-mono font-bold text-slate-800 dark:text-slate-200">
                                {mov.folio}
                              </span>
                              <span className="text-xs text-slate-500 font-sans">
                                {mov.description}
                              </span>
                              {mov.cashierName && (
                                <span className="text-[0.7rem] bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300 px-1.5 py-0.2 rounded font-medium">
                                  Cajero: {mov.cashierName}
                                </span>
                              )}
                            </div>
                            <span className="text-[0.7rem] text-slate-400 font-mono">
                              {formatPosDateTime(mov.date)}
                            </span>
                          </div>
                        </div>

                        <div className="text-right font-mono font-bold">
                          <span
                            className={
                              mov.type === "DEBITO"
                                ? "text-amber-600 dark:text-amber-400"
                                : "text-emerald-600 dark:text-emerald-400"
                            }
                          >
                            {mov.type === "DEBITO" ? "+" : "-"}
                            {formatCents(mov.amountCents)}
                          </span>
                        </div>
                      </div>
                    ));
                  })()}
                </div>
              </div>
            ) : null}
            </div>

            {/* BOTONES DE ACCIÓN EN EL PIE DE DETALLES */}
            <div className="shrink-0 px-6 py-3.5 bg-slate-50 dark:bg-slate-950/80 border-t border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => {
                    setMode("search");
                    setTimeout(() => searchInputRef.current?.focus(), 50);
                  }}
                  className="py-2.5 px-3.5 rounded-xl border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 font-semibold text-xs transition-colors cursor-pointer"
                >
                  ← Volver (Esc)
                </button>

                <button
                  type="button"
                  onClick={handlePrintCustomerStatement}
                  disabled={printingStatement}
                  title="Imprimir extracto térmico de estado de cuenta para el cliente"
                  className="py-2.5 px-3.5 rounded-xl border border-slate-300 dark:border-slate-700 hover:bg-slate-100 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-200 font-semibold text-xs transition-colors cursor-pointer flex items-center gap-1.5"
                >
                  <span>🖨️</span>
                  <span>{printingStatement ? "Imprimiendo..." : "Imprimir Extracto"}</span>
                </button>
              </div>

              <div className="flex items-center gap-2 flex-1 max-w-md">
                <button
                  type="button"
                  onClick={(e) => handleOpenPayment(detailCustomer, e)}
                  className="py-2.5 px-4 rounded-xl text-xs font-bold bg-amber-500/15 hover:bg-amber-500/25 text-amber-800 dark:text-amber-300 border border-amber-300 dark:border-amber-700/70 transition-colors cursor-pointer flex items-center justify-center gap-1.5"
                >
                  <span>💵</span>
                  <span>Abonar</span>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    onSelect(detailCustomer);
                    onClose();
                    if (canDirectCharge) {
                      onConfirmCharge?.(detailCustomer);
                    }
                  }}
                  className="flex-1 py-2.5 px-5 rounded-xl font-bold text-xs uppercase tracking-wide shadow-sm transition-colors cursor-pointer flex items-center justify-center gap-2 bg-emerald-600 hover:bg-emerald-500 text-white"
                >
                  <span>{canDirectCharge ? "✓ Cobrar" : "✓ Seleccionar Cliente"}</span>
                  <kbd className="px-1.5 py-0.5 rounded text-[0.7rem] font-mono bg-emerald-800/60 text-emerald-100">
                    Enter
                  </kbd>
                </button>
              </div>
            </div>
          </div>
        ) : mode === "payment" && paymentCustomer ? (
          /* MODO ABONO A CUENTA / CARTERA (HOMOLOGADO CON COBROMODAL Y LOGOS ERP) */
          <form onSubmit={handleSubmitPayment} className="flex-1 min-h-0 flex flex-col overflow-hidden">
            {/* CINTA SUPERIOR DE CLIENTE Y DEUDA */}
            <div className="shrink-0 px-6 py-3 bg-slate-100/90 dark:bg-slate-950/70 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="min-w-0">
                <span className="text-slate-500 dark:text-slate-400 font-medium">Cliente Titular: </span>
                <strong className="text-sm font-extrabold text-slate-900 dark:text-white">
                  {paymentCustomer.name}
                </strong>
                {paymentCustomer.taxId && (
                  <span className="text-slate-500 dark:text-slate-400 font-mono ml-1.5">
                    ({paymentCustomer.taxId})
                  </span>
                )}
              </div>
              <div className="text-right">
                <span className="text-slate-500 dark:text-slate-400 font-semibold">Saldo Deudor Actual: </span>
                <span className="text-base font-mono font-black text-rose-600 dark:text-rose-400">
                  {formatCents(paymentCustomer.currentBalanceCents || 0)}
                </span>
              </div>
            </div>

            <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-4">
              {/* CUADRÍCULA DE MEDIOS DE PAGO CON LOGOS OFICIALES DEL ERP */}
              <div>
                <div className="text-[11px] font-bold text-slate-500 dark:text-slate-400 uppercase tracking-wider mb-2 flex items-center justify-between">
                  <span>Método de Pago (Sincronizado con ERP)</span>
                  <span className="text-[10px] font-mono text-slate-400 dark:text-slate-500">
                    [← ↑ → ↓] Navegar medios
                  </span>
                </div>

                {availableMethods.length === 0 ? (
                  <div className="p-3 bg-slate-100 dark:bg-slate-800 rounded-xl text-xs text-slate-500 text-center animate-pulse">
                    Sincronizando medios de pago desde el ERP...
                  </div>
                ) : (
                  <div
                    ref={paymentGridRef}
                    className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-5 gap-2"
                  >
                    {availableMethods.map((pm) => {
                      const isSelected = selectedMethodId === pm.id;
                      const visual = resolvePaymentMethodVisual({
                        code: pm.code,
                        erpCode: pm.erpCode,
                        name: pm.name,
                        type: pm.type,
                        color: pm.color,
                        imageUrl: pm.imageUrl,
                      });
                      return (
                        <button
                          key={pm.id}
                          type="button"
                          onClick={() => selectPaymentMethodById(pm.id)}
                          style={
                            isSelected
                              ? {
                                  backgroundColor: visual.color,
                                  borderColor: visual.color,
                                  boxShadow: `0 6px 18px -6px ${visual.color}`,
                                }
                              : undefined
                          }
                          className={`py-2.5 px-2.5 rounded-xl text-xs font-bold transition-all flex flex-col items-center justify-center gap-1.5 border cursor-pointer ${
                            isSelected
                              ? "text-white scale-[1.02] ring-2 ring-white/40"
                              : "bg-slate-50 hover:bg-slate-100 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 border-slate-200 dark:border-slate-700"
                          }`}
                        >
                          <span
                            className={`w-8 h-8 rounded-lg flex items-center justify-center overflow-hidden ${
                              isSelected ? "bg-white/95 p-0.5 shadow-2xs" : "bg-white dark:bg-slate-900/70 p-0.5"
                            }`}
                          >
                            <img
                              src={visual.logoSrc}
                              alt={pm.name}
                              onError={(e) => {
                                const target = e.currentTarget;
                                if (target.src !== visual.fallbackLogoSrc) {
                                  target.src = visual.fallbackLogoSrc;
                                }
                              }}
                              className="w-full h-full object-contain rounded-md"
                            />
                          </span>
                          <span className="truncate max-w-[120px] text-center">{pm.name}</span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* CINTA UNIFICADA: BALANCE DE ABONO */}
              <div className="bg-slate-100 dark:bg-slate-900/90 rounded-2xl p-3.5 border border-slate-200 dark:border-slate-800">
                <div className="grid grid-cols-3 divide-x divide-slate-200 dark:divide-slate-800 text-center">
                  <div className="px-2">
                    <span className="text-[11px] uppercase font-bold text-slate-500 dark:text-slate-400 block">
                      Monto a Abonar
                    </span>
                    <span className="text-xl font-black text-slate-900 dark:text-white font-mono tabular-nums block mt-0.5">
                      {formatCents(abonoAmountCents)}
                    </span>
                  </div>

                  <div className="px-2">
                    <span className="text-[11px] uppercase font-bold text-slate-500 dark:text-slate-400 block">
                      {isCashPaymentMethod ? "Dinero Recibido" : "Cobro Exacto"}
                    </span>
                    <span
                      className={`text-xl font-black font-mono tabular-nums block mt-0.5 ${
                        abonoShortfallCents > 0
                          ? "text-amber-600 dark:text-amber-400"
                          : "text-emerald-600 dark:text-emerald-400"
                      }`}
                    >
                      {formatCents(abonoReceivedCents)}
                    </span>
                  </div>

                  <div className="px-2">
                    <span className="text-[11px] uppercase font-bold text-slate-500 dark:text-slate-400 block">
                      {isCashPaymentMethod ? "Cambio (Vuelto)" : "Nuevo Saldo"}
                    </span>
                    <span
                      className={`text-xl font-black font-mono tabular-nums block mt-0.5 ${
                        isCashPaymentMethod
                          ? abonoChangeCents > 0
                            ? "text-emerald-600 dark:text-emerald-400"
                            : "text-slate-400 dark:text-slate-500"
                          : "text-amber-600 dark:text-amber-400"
                      }`}
                    >
                      {isCashPaymentMethod
                        ? formatCents(abonoChangeCents)
                        : formatCents(
                            Math.max(0, (paymentCustomer.currentBalanceCents || 0) - abonoAmountCents)
                          )}
                    </span>
                  </div>
                </div>
              </div>

              {/* INPUTS DE IMPORTE A ABONAR Y BILLETE ENTREGADO */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                <div>
                  <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                    Importe a Abonar ($) <span className="text-rose-500">*</span>
                  </label>
                  <div className="relative">
                    <span className="absolute left-3.5 top-1/2 -translate-y-1/2 text-slate-400 font-bold">$</span>
                    <input
                      ref={paymentAmountInputRef}
                      type="number"
                      step="any"
                      min="0.01"
                      required
                      disabled={(paymentCustomer.currentBalanceCents || 0) <= 0}
                      value={paymentAmountStr}
                      onChange={(e) => {
                        const nextVal = e.target.value;
                        setPaymentAmountStr(nextVal);
                        if (!paymentReceivedDirty) {
                          setPaymentReceivedStr(nextVal);
                        }
                      }}
                      placeholder="0"
                      className="w-full bg-white dark:bg-slate-900 border-2 border-emerald-500/80 focus:border-emerald-500 rounded-xl pl-8 pr-4 py-2 text-lg font-mono font-black text-slate-900 dark:text-white focus:outline-none disabled:opacity-50"
                    />
                  </div>
                  {(paymentCustomer.currentBalanceCents || 0) <= 0 && (
                    <p className="mt-1.5 text-xs text-amber-600 dark:text-amber-400 font-semibold">
                      Este cliente no tiene deuda pendiente por cobrar ($0.00).
                    </p>
                  )}
                </div>

                <div>
                  <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                    {isCashPaymentMethod ? "Billete Entregado ($)" : "Importe Exacto Recibido ($)"}
                  </label>
                  <div className="relative">
                    <span className="absolute left-3.5 top-1/2 -translate-y-1/2 text-slate-400 font-bold">$</span>
                    <input
                      ref={paymentReceivedInputRef}
                      type="number"
                      step="any"
                      readOnly={!isCashPaymentMethod}
                      disabled={(paymentCustomer.currentBalanceCents || 0) <= 0}
                      value={
                        isCashPaymentMethod
                          ? paymentReceivedDirty
                            ? paymentReceivedStr
                            : paymentAmountStr
                          : paymentAmountStr
                      }
                      onChange={(e) => {
                        if (isCashPaymentMethod) {
                          setPaymentReceivedDirty(true);
                          setPaymentReceivedStr(e.target.value);
                        }
                      }}
                      placeholder="0"
                      className={`w-full border rounded-xl pl-8 pr-4 py-2 text-lg font-mono font-extrabold focus:outline-none ${
                        isCashPaymentMethod
                          ? "bg-white dark:bg-slate-900 border-slate-300 dark:border-slate-700 focus:border-emerald-500 text-slate-900 dark:text-white"
                          : "bg-slate-100 dark:bg-slate-800/80 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-400 cursor-not-allowed"
                      }`}
                    />
                  </div>
                </div>
              </div>

              {/* CHIPS RÁPIDOS DE MONTO */}
              <div className="flex flex-wrap gap-2">
                {paymentCustomer.currentBalanceCents > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      const fullStr = (paymentCustomer.currentBalanceCents / 100).toString();
                      setPaymentAmountStr(fullStr);
                      if (!paymentReceivedDirty) setPaymentReceivedStr(fullStr);
                    }}
                    className="px-3 py-1 rounded-lg text-xs font-bold bg-emerald-100 dark:bg-emerald-950 text-emerald-800 dark:text-emerald-300 border border-emerald-300 dark:border-emerald-800 hover:bg-emerald-200 cursor-pointer"
                  >
                    Pagar Total ({formatCents(paymentCustomer.currentBalanceCents)})
                  </button>
                )}
                {paymentCustomer.currentBalanceCents > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      const halfStr = (Math.round(paymentCustomer.currentBalanceCents / 2) / 100).toString();
                      setPaymentAmountStr(halfStr);
                      if (!paymentReceivedDirty) setPaymentReceivedStr(halfStr);
                    }}
                    className="px-3 py-1 rounded-lg text-xs font-bold bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-300 border border-slate-200 dark:border-slate-700 hover:bg-slate-200 cursor-pointer"
                  >
                    50% ({formatCents(Math.round(paymentCustomer.currentBalanceCents / 2))})
                  </button>
                )}
                {[20000, 50000, 100000]
                  .filter((val) => val * 100 <= paymentCustomer.currentBalanceCents || isCashPaymentMethod)
                  .map((quickVal) => (
                    <button
                      key={quickVal}
                      type="button"
                      onClick={() => {
                        if (quickVal * 100 <= paymentCustomer.currentBalanceCents) {
                          setPaymentAmountStr(quickVal.toString());
                          if (!paymentReceivedDirty) setPaymentReceivedStr(quickVal.toString());
                        } else if (isCashPaymentMethod) {
                          setPaymentReceivedDirty(true);
                          setPaymentReceivedStr(quickVal.toString());
                        }
                      }}
                      className="px-2.5 py-1 rounded-lg text-xs font-mono font-bold bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-400 border border-slate-200 dark:border-slate-700 hover:bg-slate-200 cursor-pointer"
                    >
                      {formatCents(quickVal * 100)}
                    </button>
                  ))}
              </div>

              {/* REFERENCIA Y NOTAS */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                    N° Comprobante / Referencia (Opcional)
                  </label>
                  <input
                    ref={paymentRefInputRef}
                    type="text"
                    value={paymentRef}
                    onChange={(e) => setPaymentRef(e.target.value)}
                    placeholder="Ej: M12345 / Aprobación #4829"
                    className="w-full bg-white dark:bg-slate-900 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-xs text-slate-900 dark:text-white font-mono focus:outline-none"
                  />
                </div>

                <div>
                  <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                    Notas u Observaciones del Abono
                  </label>
                  <input
                    ref={paymentNotesInputRef}
                    type="text"
                    value={paymentNotes}
                    onChange={(e) => setPaymentNotes(e.target.value)}
                    placeholder="Ej: Abono quincenal de cartera"
                    className="w-full bg-white dark:bg-slate-900 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-xs text-slate-900 dark:text-white focus:outline-none"
                  />
                </div>
              </div>
            </div>

            {/* FOOTER DE ACCIONES HOMOLOGADO CON COBROMODAL */}
            <div className="shrink-0 px-6 py-3.5 bg-slate-50 dark:bg-slate-950/80 border-t border-slate-200 dark:border-slate-800 flex items-center justify-between gap-3">
              <button
                type="button"
                onClick={() => {
                  clearPaymentReturnTimer();
                  setError(null);
                  setMode(detailCustomer ? "details" : "search");
                }}
                className="py-2.5 px-4 rounded-xl border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 font-semibold text-xs transition-colors cursor-pointer"
              >
                [Esc] Volver
              </button>

              <div className="flex items-center gap-2.5">
                <button
                  type="button"
                  onClick={() => setAutoPrintAbono((prev) => !prev)}
                  className={`py-2 px-3.5 rounded-xl border text-xs font-bold transition-all flex items-center gap-2 cursor-pointer ${
                    autoPrintAbono
                      ? "bg-emerald-50 dark:bg-emerald-950/60 text-emerald-700 dark:text-emerald-300 border-emerald-300 dark:border-emerald-800 shadow-xs"
                      : "bg-slate-100 dark:bg-slate-800 text-slate-500 dark:text-slate-400 border-slate-300 dark:border-slate-700"
                  }`}
                  title="Activar o desactivar la impresión física del comprobante [Ctrl+P]"
                >
                  <span>🖨️</span>
                  <span>
                    Ticket: <strong className="font-mono uppercase">{autoPrintAbono ? "Sí" : "No"}</strong> [Ctrl+P]
                  </span>
                </button>

                <button
                  type="submit"
                  disabled={
                    paymentSubmitting ||
                    (paymentCustomer.currentBalanceCents || 0) <= 0 ||
                    abonoAmountCents <= 0 ||
                    abonoShortfallCents > 0
                  }
                  className="py-2.5 px-5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white font-bold text-xs uppercase tracking-wide transition-colors cursor-pointer disabled:opacity-40 disabled:pointer-events-none flex items-center justify-center gap-2 shadow-sm"
                >
                  <span>
                    {paymentSubmitting
                      ? "Registrando Abono…"
                      : autoPrintAbono
                        ? "✓ Confirmar e Imprimir (Enter)"
                        : "✓ Confirmar Abono (Enter)"}
                  </span>
                </button>
              </div>
            </div>
          </form>
        ) : (
          /* MODO FORMULARIO: REGISTRAR NUEVO CLIENTE */
          <form onSubmit={handleCreateCustomer} className="flex-1 min-h-0 flex flex-col overflow-hidden">
            <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-3.5">
              <div className="space-y-3">
                <div>
                  <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                    Nombre Completo o Razón Social <span className="text-rose-500">*</span>
                  </label>
                  <input
                    ref={newNameInputRef}
                    type="text"
                    required
                    value={newName}
                    onChange={(e) => setNewName(e.target.value)}
                    placeholder="Ej: Carlos Alberto Restrepo / Tienda La 45"
                    className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white focus:outline-none"
                  />
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                      Cédula / NIT / Identificación
                    </label>
                    <input
                      type="text"
                      value={newTaxId}
                      onChange={(e) => setNewTaxId(e.target.value)}
                      placeholder="Ej: 1020304050"
                      className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white font-mono focus:outline-none"
                    />
                  </div>

                  <div>
                    <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                      Teléfono / WhatsApp
                    </label>
                    <input
                      type="tel"
                      value={newPhone}
                      onChange={(e) => setNewPhone(e.target.value)}
                      placeholder="Ej: 3001234567"
                      className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white font-mono focus:outline-none"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label className="text-xs font-bold text-slate-700 dark:text-slate-300 flex items-center justify-between mb-1">
                      <span>Cupo de Crédito Autorizado ($ COP)</span>
                      {!canManageCredit && (
                        <span className="text-[0.65rem] font-semibold text-amber-600 dark:text-amber-400">
                          🔒 Solo Admin / Crédito
                        </span>
                      )}
                    </label>
                    <input
                      type="number"
                      step="1000"
                      min="0"
                      value={newCreditLimitStr}
                      onChange={(e) => setNewCreditLimitStr(e.target.value)}
                      disabled={!canManageCredit}
                      placeholder={canManageCredit ? "0 (Sin cupo)" : "Sin permiso para modificar cupo"}
                      className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white font-mono focus:outline-none disabled:opacity-60 disabled:cursor-not-allowed"
                    />
                  </div>

                  <div>
                    <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                      Plazo de Pago (Días)
                    </label>
                    <input
                      type="number"
                      min="1"
                      value={newCreditDaysStr}
                      onChange={(e) => setNewCreditDaysStr(e.target.value)}
                      disabled={!canManageCredit}
                      placeholder="30"
                      className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white font-mono focus:outline-none disabled:opacity-60 disabled:cursor-not-allowed"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                      Correo Electrónico (Opcional)
                    </label>
                    <input
                      type="email"
                      value={newEmail}
                      onChange={(e) => setNewEmail(e.target.value)}
                      placeholder="cliente@ejemplo.com"
                      className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white focus:outline-none"
                    />
                  </div>

                  <div>
                    <label className="text-xs font-bold text-slate-700 dark:text-slate-300 block mb-1">
                      Dirección (Opcional)
                    </label>
                    <input
                      type="text"
                      value={newAddress}
                      onChange={(e) => setNewAddress(e.target.value)}
                      placeholder="Carrera 10 # 20 - 30"
                      className="w-full bg-slate-50 dark:bg-slate-950 border border-slate-300 dark:border-slate-700 focus:border-emerald-500 rounded-xl py-2 px-3 text-sm text-slate-900 dark:text-white focus:outline-none"
                    />
                  </div>
                </div>
              </div>

              <div className="p-3 bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-200 dark:border-emerald-800/60 rounded-xl text-xs text-emerald-800 dark:text-emerald-300 flex items-center gap-2">
                <span>💡</span>
                <span>
                  El cliente se guardará de forma local inmediatamente y se sincronizará con Megalider ERP en segundo plano.
                </span>
              </div>
            </div>

            <div className="shrink-0 px-6 py-3.5 bg-slate-50 dark:bg-slate-950/80 border-t border-slate-200 dark:border-slate-800 flex gap-3">
              <button
                type="button"
                onClick={() => setMode("search")}
                className="flex-1 py-2.5 px-4 rounded-xl border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 font-semibold text-xs transition-colors cursor-pointer"
              >
                Cancelar (Esc)
              </button>
              <button
                type="submit"
                disabled={creating || !newName.trim()}
                className="flex-2 py-2.5 px-4 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white font-bold text-xs uppercase tracking-wide transition-colors cursor-pointer disabled:opacity-50 shadow-sm"
              >
                {creating
                  ? "Guardando…"
                  : editingCustomerId !== null
                    ? "Guardar Cambios (Enter)"
                    : "Guardar y Asignar Cliente (Enter)"}
              </button>
            </div>
          </form>
        )}
      </div>

      {/* VENTANA DE CONFIRMACIÓN HEROICA DE ABONO (HOMOLOGADA CON VENTA) */}
      <AbonoSuccessOverlay
        data={abonoSuccessData}
        onDismiss={() => setAbonoSuccessData(null)}
      />
    </div>
  );
}
