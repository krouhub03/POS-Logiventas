import { useEffect, useMemo, useState } from "react";
import { api } from "../../services/api";
import { formatCents } from "../../lib/money";
import { ModalRoot, ModalHeader, ModalBody, ModalFooter } from "../ui/modal";
import type { ProjectionItem, ProductSalesHistoryResponse } from "../../types";

interface ProductProjectionDetailModalProps {
  item: ProjectionItem | null;
  warehouseId: string;
  coverageDays: number;
  bufferPct: number;
  inCartUnits?: number;
  onClose: () => void;
  onAddToCart: (item: ProjectionItem, units: number) => void;
  onShelfLifeDaysSaved?: (sku: string, shelfLifeDays: number | null) => void;
}

type ChartType = "bar" | "line";

const PERIOD_PRESETS: Array<{ days: number; label: string; title: string }> = [
  { days: 1, label: "1d", title: "Último día" },
  { days: 7, label: "7d", title: "Última semana (7 días)" },
  { days: 14, label: "14d", title: "Últimos 14 días" },
  { days: 30, label: "30d", title: "Últimos 30 días" },
  { days: 60, label: "60d", title: "Últimos 60 días" },
];

const WEEKDAY_LABELS = ["Dom", "Lun", "Mar", "Mié", "Jue", "Vie", "Sáb"];

const SHELF_LIFE_PRESETS: Array<{ days: number | null; label: string }> = [
  { days: null, label: "Sin límite" },
  { days: 2, label: "2d" },
  { days: 5, label: "5d" },
  { days: 7, label: "7d" },
  { days: 15, label: "15d" },
  { days: 30, label: "1 mes" },
  { days: 60, label: "2 meses" },
];

function formatShortDate(ymd: string): string {
  const parts = ymd.split("-");
  if (parts.length !== 3) return ymd;
  const months = [
    "Ene", "Feb", "Mar", "Abr", "May", "Jun",
    "Jul", "Ago", "Sep", "Oct", "Nov", "Dic",
  ];
  const m = parseInt(parts[1], 10) - 1;
  return `${parts[2]} ${months[m] || parts[1]}`;
}

function formatQty(value: number): string {
  if (Number.isInteger(value)) return String(value);
  return String(Math.round(value * 100) / 100);
}

/**
 * Construye un path SVG suave (Catmull-Rom acotado) que nunca se hunde por debajo del eje 0.
 */
function buildSmoothLinePath(
  coords: Array<{ x: number; y: number }>,
  minY: number,
  maxY: number,
): string {
  if (coords.length === 0) return "";
  if (coords.length === 1) return `M ${coords[0].x} ${coords[0].y}`;

  const clampY = (val: number) => Math.max(minY, Math.min(maxY, val));
  let d = `M ${coords[0].x.toFixed(2)} ${coords[0].y.toFixed(2)}`;

  for (let i = 0; i < coords.length - 1; i++) {
    const p0 = coords[Math.max(0, i - 1)];
    const p1 = coords[i];
    const p2 = coords[i + 1];
    const p3 = coords[Math.min(coords.length - 1, i + 2)];

    const cp1x = p1.x + (p2.x - p0.x) / 6;
    const cp1y = clampY(p1.y + (p2.y - p0.y) / 6);
    const cp2x = p2.x - (p3.x - p1.x) / 6;
    const cp2y = clampY(p2.y - (p3.y - p1.y) / 6);

    d += ` C ${cp1x.toFixed(2)} ${cp1y.toFixed(2)}, ${cp2x.toFixed(2)} ${cp2y.toFixed(2)}, ${p2.x.toFixed(2)} ${p2.y.toFixed(2)}`;
  }

  return d;
}

const PRODUCT_HISTORY_CACHE = new Map<
  string,
  { ts: number; data: ProductSalesHistoryResponse }
>();
const HISTORY_CACHE_TTL_MS = 120_000;

export function ProductProjectionDetailModal({
  item,
  warehouseId,
  coverageDays,
  bufferPct,
  inCartUnits,
  onClose,
  onAddToCart,
  onShelfLifeDaysSaved,
}: ProductProjectionDetailModalProps) {
  const [history, setHistory] = useState<ProductSalesHistoryResponse | null>(null);
  const [loading, setLoading] = useState<boolean>(false);
  const [savingExp, setSavingExp] = useState<boolean>(false);
  const [chartWindow, setChartWindow] = useState<number>(30);
  const [customPeriodInput, setCustomPeriodInput] = useState<string>("");
  const [chartType, setChartType] = useState<ChartType>("bar");
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);

  // Duración / vida útil en días propia del producto (persistida en SQLite)
  const [shelfLifeDays, setShelfLifeDays] = useState<number | null>(null);
  const [customDaysInput, setCustomDaysInput] = useState<string>("");
  const [orderQty, setOrderQty] = useState<number>(1);
  const [qtyTouched, setQtyTouched] = useState<boolean>(false);

  useEffect(() => {
    if (!item) {
      setHistory(null);
      return;
    }
    const savedDays = item.shelfLifeDays ?? null;
    setShelfLifeDays(savedDays);
    setCustomDaysInput(savedDays !== null ? String(savedDays) : "");
    setHoveredIdx(null);
    setQtyTouched(inCartUnits !== undefined);
    setOrderQty(inCartUnits ?? Math.max(1, item.suggestedUnits || 1));

    const cacheKey = `${item.erpProductId || item.sku}:${warehouseId}:${coverageDays}:${bufferPct}`;
    const cached = PRODUCT_HISTORY_CACHE.get(cacheKey);
    if (cached && Date.now() - cached.ts < HISTORY_CACHE_TTL_MS) {
      setHistory(cached.data);
      if (inCartUnits === undefined) {
        setOrderQty(Math.max(1, cached.data.suggestedUnits || item.suggestedUnits || 1));
      }
      setLoading(false);
      return;
    }

    let cancelled = false;
    setLoading(true);
    api.orders
      .getProductHistory({
        localProductId: item.localProductId,
        erpProductId: item.erpProductId,
        sku: item.sku,
        warehouseId,
        coverageDays,
        bufferPct,
      })
      .then((res) => {
        if (!cancelled) {
          PRODUCT_HISTORY_CACHE.set(cacheKey, { ts: Date.now(), data: res });
          setHistory(res);
          if (inCartUnits === undefined) {
            setOrderQty(Math.max(1, res.suggestedUnits || item.suggestedUnits || 1));
          }
        }
      })
      .catch((err) => {
        console.error("Error cargando historial del producto:", err);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [item, warehouseId, coverageDays, bufferPct, inCartUnits]);

  const useItemFallbackMetrics =
    history?.source === "local_offline" &&
    (history.totalSold60d ?? 0) <= 0 &&
    (item?.soldInPeriod ?? 0) > 0;

  const effectiveStock =
    (history?.currentStock ?? item?.currentStock ?? 0) +
    (history?.inTransitUnits ?? item?.inTransitUnits ?? 0);

  const visiblePoints = useMemo(() => {
    const pts = history?.dailyPoints ?? [];
    return pts.slice(Math.max(0, pts.length - chartWindow));
  }, [history?.dailyPoints, chartWindow]);

  // Métricas filtradas dinámicamente según el período global (14d / 30d / 60d)
  const windowMetrics = useMemo(() => {
    const hasSeries = visiblePoints.length > 0 && !useItemFallbackMetrics;
    const fallbackDaily = useItemFallbackMetrics
      ? item?.dailySales ?? 0
      : history?.dailySales ?? item?.dailySales ?? 0;
    const fallbackSold =
      chartWindow === 60
        ? history?.totalSold60d ?? item?.soldInPeriod ?? 0
        : chartWindow === 30
        ? history?.totalSold30d ?? item?.soldInPeriod ?? 0
        : history?.totalSold7d ?? item?.soldInPeriod ?? 0;
    const fallbackTrend = useItemFallbackMetrics
      ? item?.trendPct ?? 0
      : history?.trendPct ?? item?.trendPct ?? 0;
    const fallbackConfidence = useItemFallbackMetrics
      ? item?.confidence ?? "baja"
      : history?.confidence ?? item?.confidence ?? "baja";

    if (!hasSeries) {
      const projectedBase = useItemFallbackMetrics
        ? item?.projectedBaseUnits ?? 0
        : history?.projectedBaseUnits ?? item?.projectedBaseUnits ?? 0;
      const bufferUnits = useItemFallbackMetrics
        ? item?.bufferUnits ?? 0
        : history?.bufferUnits ?? item?.bufferUnits ?? 0;
      const suggestedUnits = useItemFallbackMetrics
        ? item?.suggestedUnits ?? 0
        : history?.suggestedUnits ?? item?.suggestedUnits ?? 0;
      const daysOfStock =
        fallbackDaily > 0
          ? Math.min(99, effectiveStock / fallbackDaily)
          : item?.daysOfStock ?? (effectiveStock > 0 ? 99 : 0);

      return {
        dailySales: fallbackDaily,
        totalSold: fallbackSold,
        soldLast7d: history?.totalSold7d ?? 0,
        daysOfStock,
        trendPct: fallbackTrend,
        confidence: fallbackConfidence,
        projectedBase,
        bufferUnits,
        suggestedUnits,
        peakDate: history?.peakDate ?? null,
        peakUnits: history?.peakUnits ?? 0,
        peakIdx: -1,
      };
    }

    let totalSold = 0;
    let activeDays = 0;
    let peakUnits = 0;
    let peakDate: string | null = null;
    let peakIdx = -1;

    visiblePoints.forEach((pt, idx) => {
      totalSold += pt.unitsSold;
      if (pt.unitsSold > 0) activeDays += 1;
      if (pt.unitsSold > peakUnits) {
        peakUnits = pt.unitsSold;
        peakDate = pt.date;
        peakIdx = idx;
      }
    });

    const dailySales = visiblePoints.length > 0 ? totalSold / visiblePoints.length : 0;
    const allPts = history?.dailyPoints ?? visiblePoints;
    const soldLast7d = allPts
      .slice(Math.max(0, allPts.length - 7))
      .reduce((acc, p) => acc + p.unitsSold, 0);

    // Tendencia comparando mitad reciente vs mitad anterior del período elegido (o día actual vs día anterior si es 1d)
    const half = Math.floor(visiblePoints.length / 2);
    let trendPct = 0;
    if (half > 0) {
      const earlierSum = visiblePoints
        .slice(0, half)
        .reduce((acc, p) => acc + p.unitsSold, 0);
      const recentSum = visiblePoints
        .slice(visiblePoints.length - half)
        .reduce((acc, p) => acc + p.unitsSold, 0);
      if (earlierSum > 0) {
        trendPct = Math.max(
          -99,
          Math.min(999, Math.round(((recentSum - earlierSum) / earlierSum) * 100)),
        );
      } else if (recentSum > 0) {
        trendPct = 100;
      }
    } else if (allPts.length >= 2) {
      const prevDay = allPts[allPts.length - 2].unitsSold;
      const currDay = allPts[allPts.length - 1].unitsSold;
      if (prevDay > 0) {
        trendPct = Math.max(
          -99,
          Math.min(999, Math.round(((currDay - prevDay) / prevDay) * 100)),
        );
      } else if (currDay > 0) {
        trendPct = 100;
      }
    }

    const daysOfStock =
      dailySales > 0 ? Math.min(99, effectiveStock / dailySales) : effectiveStock > 0 ? 99 : 0;

    const projectedBase = Math.ceil(dailySales * coverageDays);
    const bufferUnits = Math.ceil(projectedBase * (bufferPct / 100));
    const suggestedUnits = Math.max(0, projectedBase + bufferUnits - Math.floor(effectiveStock));

    const activeRatio = visiblePoints.length > 0 ? activeDays / visiblePoints.length : 0;
    const confidence =
      activeRatio >= 0.45 && totalSold >= 10
        ? "alta"
        : activeRatio >= 0.15 && totalSold >= 3
        ? "media"
        : "baja";

    return {
      dailySales,
      totalSold,
      soldLast7d,
      daysOfStock,
      trendPct,
      confidence,
      projectedBase,
      bufferUnits,
      suggestedUnits,
      peakDate,
      peakUnits,
      peakIdx,
    };
  }, [
    visiblePoints,
    useItemFallbackMetrics,
    item,
    history,
    chartWindow,
    effectiveStock,
    coverageDays,
    bufferPct,
  ]);

  // Cálculo en tiempo real del tope anti-vencimiento cuando el usuario indica vida útil en días
  const expiryAnalysis = useMemo(() => {
    if (shelfLifeDays === null || shelfLifeDays < 0) {
      return {
        active: false,
        maxSellable: null as number | null,
        safeSuggested: windowMetrics.suggestedUnits,
        capped: false,
      };
    }

    const factors =
      history?.weekdayFactors && history.weekdayFactors.length === 7
        ? history.weekdayFactors
        : [1, 1, 1, 1, 1, 1, 1];
    const todayWd = new Date().getDay();
    let seasonalSum = 0;
    for (let d = 1; d <= shelfLifeDays; d++) {
      seasonalSum += factors[(todayWd + d) % 7];
    }

    const maxSellable = Math.max(0, Math.floor(windowMetrics.dailySales * seasonalSum));
    const maxSafeOrder = Math.max(0, maxSellable - Math.floor(effectiveStock));
    const safeSuggested = Math.min(windowMetrics.suggestedUnits, maxSafeOrder);
    return {
      active: true,
      maxSellable,
      safeSuggested,
      capped: safeSuggested < windowMetrics.suggestedUnits,
    };
  }, [
    shelfLifeDays,
    history?.weekdayFactors,
    windowMetrics.dailySales,
    effectiveStock,
    windowMetrics.suggestedUnits,
  ]);

  // Mantener la cantidad sugerida sincronizada al cambiar de período si el usuario no editó manualmente
  useEffect(() => {
    if (!qtyTouched && inCartUnits === undefined) {
      setOrderQty(Math.max(1, expiryAnalysis.safeSuggested || 1));
    }
  }, [expiryAnalysis.safeSuggested, qtyTouched, inCartUnits]);

  const persistShelfLifeDays = async (nextDays: number | null) => {
    if (!item) return;
    setSavingExp(true);
    try {
      const saved = await api.orders.setProductShelfLifeDays({
        localProductId: item.localProductId,
        erpProductId: item.erpProductId,
        sku: item.sku,
        shelfLifeDays: nextDays,
      });
      onShelfLifeDaysSaved?.(item.sku, saved);
    } catch (err) {
      console.error("Error guardando duración en días:", err);
    } finally {
      setSavingExp(false);
    }
  };

  const handleSelectShelfPreset = (days: number | null) => {
    setShelfLifeDays(days);
    setCustomDaysInput(days !== null ? String(days) : "");
    void persistShelfLifeDays(days);
  };

  const handleCustomDaysBlurOrApply = () => {
    const raw = customDaysInput.trim();
    if (!raw) {
      setShelfLifeDays(null);
      void persistShelfLifeDays(null);
      return;
    }
    const parsed = Math.floor(Number(raw));
    if (Number.isFinite(parsed) && parsed > 0) {
      const clamped = Math.min(3650, parsed);
      setShelfLifeDays(clamped);
      setCustomDaysInput(String(clamped));
      void persistShelfLifeDays(clamped);
    }
  };

  const maxUnits = useMemo(() => {
    let m = Math.max(windowMetrics.dailySales, 1);
    for (const p of visiblePoints) {
      if (p.unitsSold > m) m = p.unitsSold;
    }
    return m;
  }, [visiblePoints, windowMetrics.dailySales]);

  const chartW = 660;
  const chartH = 190;
  const padTop = 26;
  const padBottom = 26;
  const padLeft = 36;
  const padRight = 16;
  const plotW = chartW - padLeft - padRight;
  const plotH = chartH - padTop - padBottom;

  const avgY =
    padTop + plotH - (Math.min(windowMetrics.dailySales, maxUnits) / maxUnits) * plotH;

  // Coordenadas para modo Línea y Tooltip compartido
  const pointCoords = useMemo(() => {
    const len = visiblePoints.length;
    if (len === 0) return [];
    const slotW = plotW / len;
    return visiblePoints.map((pt, idx) => {
      const x =
        chartType === "line" && len > 1
          ? padLeft + (idx / (len - 1)) * plotW
          : padLeft + idx * slotW + slotW / 2;
      const y = padTop + plotH - (pt.unitsSold / maxUnits) * plotH;
      return { x, y, pt, idx };
    });
  }, [visiblePoints, chartType, plotW, plotH, maxUnits]);

  const smoothLinePath = useMemo(() => {
    if (chartType !== "line" || pointCoords.length === 0) return "";
    return buildSmoothLinePath(pointCoords, padTop, padTop + plotH);
  }, [chartType, pointCoords, plotH]);

  const smoothAreaPath = useMemo(() => {
    if (!smoothLinePath || pointCoords.length === 0) return "";
    const firstX = pointCoords[0].x.toFixed(2);
    const lastX = pointCoords[pointCoords.length - 1].x.toFixed(2);
    const baseY = (padTop + plotH).toFixed(2);
    return `${smoothLinePath} L ${lastX} ${baseY} L ${firstX} ${baseY} Z`;
  }, [smoothLinePath, pointCoords, plotH]);

  const activeTooltipIdx =
    hoveredIdx !== null
      ? hoveredIdx
      : windowMetrics.peakIdx >= 0 && windowMetrics.peakUnits > 0
      ? windowMetrics.peakIdx
      : null;
  const activeTooltipCoord =
    activeTooltipIdx !== null ? pointCoords[activeTooltipIdx] ?? null : null;

  if (!item) return null;

  const confidenceDotClass =
    windowMetrics.confidence === "alta"
      ? "bg-emerald-500"
      : windowMetrics.confidence === "media"
      ? "bg-amber-400"
      : "bg-slate-400";

  return (
    <ModalRoot isOpen={Boolean(item)} onClose={onClose} maxWidth="3xl">
      <ModalHeader
        icon={
          <span className="w-9 h-9 rounded-xl bg-emerald-100 dark:bg-emerald-950/70 text-emerald-700 dark:text-emerald-300 flex items-center justify-center text-base">
            📦
          </span>
        }
        title={item.name}
        subtitle={`SKU ${item.sku} · Costo ${formatCents(item.costCents)} · ${
          history?.source === "local_offline"
            ? "Datos locales (Offline)"
            : "Consolidado ERP"
        }`}
        rightContent={
          <div className="flex items-center gap-1 bg-slate-100 dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-full p-1 pl-2.5">
            <span className="text-[0.68rem] font-semibold text-slate-500 dark:text-slate-400 mr-0.5 hidden md:inline">
              Período:
            </span>
            {PERIOD_PRESETS.map((preset) => {
              const active = chartWindow === preset.days;
              return (
                <button
                  key={preset.days}
                  type="button"
                  title={preset.title}
                  onClick={() => {
                    setChartWindow(preset.days);
                    setCustomPeriodInput("");
                    setHoveredIdx(null);
                  }}
                  className={`px-2 py-1 rounded-full text-xs font-bold cursor-pointer transition ${
                    active
                      ? "bg-emerald-600 text-white shadow-xs"
                      : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                  }`}
                >
                  {preset.label}
                </button>
              );
            })}
            <div
              className={`flex items-center rounded-full border pl-2 pr-1.5 py-0.5 ml-0.5 transition ${
                !PERIOD_PRESETS.some((p) => p.days === chartWindow)
                  ? "bg-emerald-600 border-emerald-600 text-white"
                  : "bg-white dark:bg-slate-950 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300"
              }`}
              title="Días personalizados (1 a 60 días)"
            >
              <input
                type="number"
                min={1}
                max={60}
                step={1}
                value={
                  customPeriodInput !== ""
                    ? customPeriodInput
                    : !PERIOD_PRESETS.some((p) => p.days === chartWindow)
                    ? String(chartWindow)
                    : ""
                }
                onChange={(e) => {
                  const raw = e.target.value;
                  setCustomPeriodInput(raw);
                  const parsed = Math.floor(Number(raw));
                  if (Number.isFinite(parsed) && parsed >= 1) {
                    const clamped = Math.max(1, Math.min(60, parsed));
                    setChartWindow(clamped);
                    setHoveredIdx(null);
                  }
                }}
                onBlur={() => {
                  const raw = customPeriodInput.trim();
                  if (!raw) {
                    setCustomPeriodInput("");
                    return;
                  }
                  const parsed = Math.floor(Number(raw));
                  if (Number.isFinite(parsed) && parsed >= 1) {
                    const clamped = Math.max(1, Math.min(60, parsed));
                    setChartWindow(clamped);
                    setCustomPeriodInput(
                      PERIOD_PRESETS.some((p) => p.days === clamped) ? "" : String(clamped),
                    );
                  } else {
                    setCustomPeriodInput("");
                  }
                }}
                placeholder="Otro"
                className={`w-10 text-center font-mono tabular-nums text-xs font-bold bg-transparent focus:outline-none ${
                  !PERIOD_PRESETS.some((p) => p.days === chartWindow)
                    ? "text-white placeholder:text-emerald-100"
                    : "text-slate-700 dark:text-slate-200 placeholder:text-slate-400"
                }`}
              />
              <span
                className={`text-[0.68rem] font-bold ${
                  !PERIOD_PRESETS.some((p) => p.days === chartWindow)
                    ? "text-emerald-100"
                    : "text-slate-400"
                }`}
              >
                d
              </span>
            </div>
          </div>
        }
        onClose={onClose}
      />

      <ModalBody className="space-y-4">
        {/* 1. KPIs del producto (filtrados por el período global 14d / 30d / 60d) */}
        <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5">
          {/* Stock Actual */}
          <div className="rounded-xl bg-white dark:bg-slate-950/60 border border-slate-200 dark:border-slate-800 p-3 flex flex-col justify-between">
            <div className="text-[0.66rem] font-bold uppercase tracking-wide text-slate-400">
              Stock Actual
            </div>
            <div className="font-mono tabular-nums text-lg font-black text-slate-900 dark:text-white mt-0.5">
              {formatQty(history?.currentStock ?? item.currentStock)} {item.unit}
            </div>
            {(history?.inTransitUnits ?? item.inTransitUnits) > 0 ? (
              <div className="text-[0.68rem] font-semibold text-indigo-600 dark:text-indigo-400 mt-0.5">
                +{history?.inTransitUnits ?? item.inTransitUnits} en tránsito
              </div>
            ) : (
              <div className="text-[0.68rem] text-slate-400 mt-0.5">
                Stock disponible
              </div>
            )}
          </div>

          {/* Venta / Día (filtrado por período) */}
          <div className="rounded-xl bg-white dark:bg-slate-950/60 border border-slate-200 dark:border-slate-800 p-3 flex flex-col justify-between">
            <div className="text-[0.66rem] font-bold uppercase tracking-wide text-slate-400">
              Venta / Día ({chartWindow}d)
            </div>
            <div className="font-mono tabular-nums text-lg font-black text-slate-900 dark:text-white mt-0.5">
              {windowMetrics.dailySales.toFixed(2)}/d
            </div>
            <div className="mt-1">
              {Math.abs(windowMetrics.trendPct) >= 5 ? (
                <span
                  className={`inline-flex items-center text-[0.66rem] px-1.5 py-0.5 rounded-full font-bold ${
                    windowMetrics.trendPct > 0
                      ? "bg-emerald-100 dark:bg-emerald-950 text-emerald-700 dark:text-emerald-300"
                      : "bg-rose-100 dark:bg-rose-950 text-rose-700 dark:text-rose-300"
                  }`}
                >
                  {windowMetrics.trendPct > 0
                    ? `↗ +${windowMetrics.trendPct}%`
                    : `↘ ${windowMetrics.trendPct}%`}
                </span>
              ) : (
                <span className="text-[0.68rem] text-slate-400">Demanda estable</span>
              )}
            </div>
          </div>

          {/* Vendido en el período seleccionado */}
          <div className="rounded-xl bg-white dark:bg-slate-950/60 border border-slate-200 dark:border-slate-800 p-3 flex flex-col justify-between">
            <div className="text-[0.66rem] font-bold uppercase tracking-wide text-slate-400">
              Vendido ({chartWindow}d)
            </div>
            <div className="font-mono tabular-nums text-lg font-black text-slate-900 dark:text-white mt-0.5">
              {formatQty(windowMetrics.totalSold)} und
            </div>
            <div className="text-[0.68rem] text-slate-400 mt-0.5">
              {history ? `Últ. 7d: ${formatQty(windowMetrics.soldLast7d)} und` : "Calculando…"}
            </div>
          </div>

          {/* Cobertura */}
          <div className="rounded-xl bg-white dark:bg-slate-950/60 border border-slate-200 dark:border-slate-800 p-3 flex flex-col justify-between">
            <div className="text-[0.66rem] font-bold uppercase tracking-wide text-slate-400">
              Cobertura
            </div>
            <div className="font-mono tabular-nums text-lg font-black text-slate-900 dark:text-white mt-0.5">
              {windowMetrics.daysOfStock >= 99
                ? "+99 días"
                : `${windowMetrics.daysOfStock.toFixed(1)} días`}
            </div>
            <div className="text-[0.68rem] text-slate-500 dark:text-slate-400 mt-0.5 flex items-center gap-1.5 capitalize">
              <span className={`w-2 h-2 rounded-full ${confidenceDotClass}`} />
              <span>Confianza: {windowMetrics.confidence}</span>
            </div>
          </div>

          {/* Sugerido destacado */}
          <div className="rounded-xl bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-200 dark:border-emerald-800 p-3 flex flex-col justify-between">
            <div className="text-[0.66rem] font-bold uppercase tracking-wide text-emerald-700 dark:text-emerald-300">
              Sugerido ({coverageDays}d)
            </div>
            <div className="font-mono tabular-nums text-xl font-black text-emerald-700 dark:text-emerald-400 mt-0.5">
              {expiryAnalysis.safeSuggested} und
            </div>
            {expiryAnalysis.capped ? (
              <div className="text-[0.68rem] font-bold text-amber-700 dark:text-amber-300 mt-0.5">
                Tope (antes {windowMetrics.suggestedUnits})
              </div>
            ) : (
              <div className="text-[0.68rem] text-emerald-700/80 dark:text-emerald-300/80 mt-0.5">
                Para surtir {coverageDays} días
              </div>
            )}
          </div>
        </div>

        {/* 2. Gráfico Interactivo (Barras / Línea) */}
        <div className="rounded-2xl bg-white dark:bg-slate-950/50 border border-slate-200 dark:border-slate-800 p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 className="text-sm font-bold text-slate-800 dark:text-slate-100">
                Historial de Ventas Diarias{" "}
                <span className="font-normal text-slate-500 dark:text-slate-400">
                  ({chartWindow === 1 ? "Último día" : `Últimos ${chartWindow} días`})
                </span>
              </h3>
              <p className="text-[0.72rem] text-slate-500 dark:text-slate-400 mt-0.5">
                {activeTooltipCoord
                  ? `${WEEKDAY_LABELS[activeTooltipCoord.pt.weekday]} ${formatShortDate(
                      activeTooltipCoord.pt.date,
                    )}: ${formatQty(activeTooltipCoord.pt.unitsSold)} ${item.unit} · Promedio: ${windowMetrics.dailySales.toFixed(
                      2,
                    )}/día`
                  : windowMetrics.peakDate
                  ? `Pico máximo: ${formatQty(windowMetrics.peakUnits)} ${item.unit} (${formatShortDate(
                      windowMetrics.peakDate,
                    )}) · Promedio: ${windowMetrics.dailySales.toFixed(2)}/día (línea punteada)`
                  : "Pasa el cursor sobre el gráfico para ver el detalle diario."}
              </p>
            </div>

            {/* Selector 2 opciones: Barras | Línea */}
            <div className="inline-flex items-center bg-slate-100 dark:bg-slate-900 p-1 rounded-full border border-slate-200 dark:border-slate-800">
              <button
                type="button"
                onClick={() => setChartType("bar")}
                className={`inline-flex items-center gap-1.5 px-3 py-1 rounded-full text-xs font-bold cursor-pointer transition ${
                  chartType === "bar"
                    ? "bg-slate-900 dark:bg-emerald-600 text-white shadow-xs"
                    : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                }`}
              >
                <svg className="w-3.5 h-3.5" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
                  <rect x="2" y="8" width="3" height="6" rx="0.8" />
                  <rect x="6.5" y="4" width="3" height="10" rx="0.8" />
                  <rect x="11" y="6" width="3" height="8" rx="0.8" />
                </svg>
                Barras
              </button>
              <button
                type="button"
                onClick={() => setChartType("line")}
                className={`inline-flex items-center gap-1.5 px-3 py-1 rounded-full text-xs font-bold cursor-pointer transition ${
                  chartType === "line"
                    ? "bg-slate-900 dark:bg-emerald-600 text-white shadow-xs"
                    : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                }`}
              >
                <svg
                  className="w-3.5 h-3.5"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.8"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <polyline points="2,11 6,7 9.5,9.5 14,4" />
                </svg>
                Línea
              </button>
            </div>
          </div>

          {loading ? (
            <div className="h-[190px] flex items-center justify-center text-xs text-slate-400">
              Cargando serie histórica diaria…
            </div>
          ) : visiblePoints.length === 0 ? (
            <div className="h-[190px] flex items-center justify-center text-xs text-slate-400">
              Sin ventas registradas en este período.
            </div>
          ) : (
            <div className="w-full overflow-x-auto">
              <svg
                viewBox={`0 0 ${chartW} ${chartH}`}
                className="w-full h-[190px] overflow-visible select-none"
                onMouseLeave={() => setHoveredIdx(null)}
              >
                <defs>
                  <linearGradient id="salesAreaGrad" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor="#10b981" stopOpacity="0.28" />
                    <stop offset="100%" stopColor="#10b981" stopOpacity="0.02" />
                  </linearGradient>
                </defs>

                {/* Líneas guía horizontales */}
                {[0, 0.5, 1].map((ratio) => {
                  const y = padTop + plotH - ratio * plotH;
                  const val = Math.round(maxUnits * ratio * 10) / 10;
                  return (
                    <g key={ratio}>
                      <line
                        x1={padLeft}
                        x2={chartW - padRight}
                        y1={y}
                        y2={y}
                        className="stroke-slate-200 dark:stroke-slate-800"
                        strokeDasharray={ratio === 0 ? undefined : "3 3"}
                      />
                      <text
                        x={padLeft - 8}
                        y={y + 3.5}
                        textAnchor="end"
                        className="fill-slate-400 text-[10px] font-mono"
                      >
                        {val}
                      </text>
                    </g>
                  );
                })}

                {/* MODO BARRAS */}
                {chartType === "bar" &&
                  visiblePoints.map((pt, idx) => {
                    const slotW = plotW / visiblePoints.length;
                    const barW = Math.min(visiblePoints.length <= 3 ? 44 : 28, Math.max(4, slotW * 0.62));
                    const x = padLeft + idx * slotW + (slotW - barW) / 2;
                    const barH =
                      pt.unitsSold > 0 ? Math.max(3, (pt.unitsSold / maxUnits) * plotH) : 0;
                    const y = padTop + plotH - barH;
                    const isHovered = hoveredIdx === idx;
                    const isPeak = windowMetrics.peakIdx === idx && pt.unitsSold > 0;

                    return (
                      <g
                        key={pt.date}
                        onMouseEnter={() => setHoveredIdx(idx)}
                        className="cursor-pointer"
                      >
                        <rect
                          x={padLeft + idx * slotW}
                          y={padTop}
                          width={slotW}
                          height={plotH}
                          fill="transparent"
                        />
                        <rect
                          x={x}
                          y={barH > 0 ? y : padTop + plotH - 2}
                          width={barW}
                          height={barH > 0 ? barH : 2}
                          rx={Math.min(4, barW / 2)}
                          className={
                            isHovered
                              ? isPeak
                                ? "fill-amber-400"
                                : "fill-emerald-500"
                              : isPeak
                              ? "fill-amber-500"
                              : pt.unitsSold > 0
                              ? "fill-emerald-600/85 dark:fill-emerald-500/85"
                              : "fill-slate-200 dark:fill-slate-800"
                          }
                        />
                      </g>
                    );
                  })}

                {/* MODO LÍNEA + ÁREA */}
                {chartType === "line" && (
                  <g>
                    {smoothAreaPath && (
                      <path d={smoothAreaPath} fill="url(#salesAreaGrad)" />
                    )}
                    {smoothLinePath && (
                      <path
                        d={smoothLinePath}
                        fill="none"
                        className="stroke-emerald-600 dark:stroke-emerald-400"
                        strokeWidth={2.4}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    )}
                    {/* Guía vertical al pasar el cursor */}
                    {hoveredIdx !== null && pointCoords[hoveredIdx] && (
                      <line
                        x1={pointCoords[hoveredIdx].x}
                        x2={pointCoords[hoveredIdx].x}
                        y1={padTop}
                        y2={padTop + plotH}
                        className="stroke-slate-300 dark:stroke-slate-700"
                        strokeWidth={1}
                        strokeDasharray="3 3"
                      />
                    )}
                    {/* Puntos y zonas interactivas */}
                    {pointCoords.map(({ x, y, pt, idx }) => {
                      const isHovered = hoveredIdx === idx;
                      const isPeak = windowMetrics.peakIdx === idx && pt.unitsSold > 0;
                      const showDot =
                        isHovered ||
                        isPeak ||
                        chartWindow <= 14 ||
                        (chartWindow <= 30 && pt.unitsSold > 0);
                      const hitW =
                        pointCoords.length > 1 ? plotW / (pointCoords.length - 1) : plotW;

                      return (
                        <g
                          key={pt.date}
                          onMouseEnter={() => setHoveredIdx(idx)}
                          className="cursor-pointer"
                        >
                          <rect
                            x={x - hitW / 2}
                            y={padTop}
                            width={hitW}
                            height={plotH}
                            fill="transparent"
                          />
                          {showDot && (
                            <>
                              {(isPeak || isHovered) && (
                                <circle
                                  cx={x}
                                  cy={y}
                                  r={isPeak ? 7 : 6}
                                  className={
                                    isPeak
                                      ? "fill-amber-400/30"
                                      : "fill-emerald-500/25"
                                  }
                                />
                              )}
                              <circle
                                cx={x}
                                cy={y}
                                r={isHovered || isPeak ? 4 : 2.8}
                                className={
                                  isPeak
                                    ? "fill-emerald-600 stroke-amber-400"
                                    : isHovered
                                    ? "fill-emerald-600 stroke-white dark:stroke-slate-900"
                                    : "fill-white dark:fill-slate-900 stroke-emerald-600 dark:stroke-emerald-400"
                                }
                                strokeWidth={isPeak ? 2.2 : 1.8}
                              />
                            </>
                          )}
                        </g>
                      );
                    })}
                  </g>
                )}

                {/* Línea de promedio diario */}
                {windowMetrics.dailySales > 0 && (
                  <line
                    x1={padLeft}
                    x2={chartW - padRight}
                    y1={avgY}
                    y2={avgY}
                    className="stroke-indigo-500/80 dark:stroke-indigo-400/80"
                    strokeWidth={1.4}
                    strokeDasharray="5 4"
                  />
                )}

                {/* Etiquetas eje X */}
                {pointCoords.map(({ x, pt, idx }) => {
                  const step = Math.max(1, Math.floor(visiblePoints.length / 6));
                  const showLabel =
                    idx === 0 ||
                    idx === visiblePoints.length - 1 ||
                    (idx % step === 0 && visiblePoints.length - 1 - idx >= Math.ceil(step / 2));
                  if (!showLabel) return null;
                  return (
                    <text
                      key={`lbl-${pt.date}`}
                      x={x}
                      y={chartH - 6}
                      textAnchor="middle"
                      className="fill-slate-400 text-[9.5px] font-mono"
                    >
                      {formatShortDate(pt.date)}
                    </text>
                  );
                })}

                {/* Tooltip flotante oscuro (punto en hover o pico máximo) */}
                {activeTooltipCoord && activeTooltipCoord.pt.unitsSold > 0 && (() => {
                  const label = `${formatShortDate(activeTooltipCoord.pt.date)} · ${formatQty(
                    activeTooltipCoord.pt.unitsSold,
                  )} ${item.unit}`;
                  const pillW = Math.max(88, label.length * 6.2 + 16);
                  const pillH = 22;
                  const clampedX = Math.max(
                    padLeft + pillW / 2,
                    Math.min(chartW - padRight - pillW / 2, activeTooltipCoord.x),
                  );
                  const pillY = Math.max(2, activeTooltipCoord.y - pillH - 8);
                  return (
                    <g className="pointer-events-none">
                      <rect
                        x={clampedX - pillW / 2}
                        y={pillY}
                        width={pillW}
                        height={pillH}
                        rx={6}
                        className="fill-slate-900 dark:fill-slate-800"
                      />
                      <text
                        x={clampedX}
                        y={pillY + 14.5}
                        textAnchor="middle"
                        className="fill-white text-[10px] font-bold font-mono"
                      >
                        {label}
                      </text>
                    </g>
                  );
                })()}
              </svg>
            </div>
          )}
        </div>

        {/* 3. Barra compacta de Caducidad / Vida Útil en días */}
        <div className="rounded-2xl bg-amber-50/70 dark:bg-amber-950/20 border border-amber-200 dark:border-amber-900/60 px-3.5 py-2.5 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 text-xs font-extrabold text-amber-900 dark:text-amber-200 shrink-0">
              <span>⏳</span>
              <span>Caducidad / Vida útil:</span>
              {savingExp && (
                <span className="text-[0.68rem] font-semibold text-amber-700/80 dark:text-amber-300/80">
                  (Guardando…)
                </span>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
              {SHELF_LIFE_PRESETS.map((p) => {
                const active = shelfLifeDays === p.days;
                return (
                  <button
                    key={String(p.days)}
                    type="button"
                    onClick={() => handleSelectShelfPreset(p.days)}
                    className={`px-2.5 py-1 rounded-full text-xs font-bold border cursor-pointer transition ${
                      active
                        ? "bg-amber-500/20 dark:bg-amber-500/30 border-amber-500 text-amber-950 dark:text-amber-100"
                        : "bg-white dark:bg-slate-900 border-amber-200 dark:border-amber-800 text-slate-700 dark:text-slate-300 hover:bg-amber-100/70 dark:hover:bg-amber-950/60"
                    }`}
                  >
                    {p.label}
                  </button>
                );
              })}

              <div className="flex items-center gap-1 ml-1">
                <input
                  type="number"
                  min={1}
                  max={3650}
                  step={1}
                  value={customDaysInput}
                  onChange={(e) => setCustomDaysInput(e.target.value)}
                  onBlur={handleCustomDaysBlurOrApply}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      handleCustomDaysBlurOrApply();
                    }
                  }}
                  placeholder="Ej. 10"
                  className="w-16 px-2 py-1 rounded-lg bg-white dark:bg-slate-900 border border-amber-300 dark:border-amber-800 text-right font-mono tabular-nums text-xs font-bold text-slate-800 dark:text-white"
                />
                <span className="text-xs font-semibold text-amber-900 dark:text-amber-200">
                  días
                </span>
                {shelfLifeDays !== null && (
                  <button
                    type="button"
                    onClick={() => handleSelectShelfPreset(null)}
                    className="px-1.5 py-1 rounded-lg bg-white dark:bg-slate-900 border border-amber-300 dark:border-amber-800 text-xs font-bold text-rose-600 hover:bg-rose-50 cursor-pointer"
                    title="Quitar límite de días"
                  >
                    ✕
                  </button>
                )}
              </div>
            </div>
          </div>

          {expiryAnalysis.active && (
            <div
              className={`rounded-xl px-3 py-1.5 text-xs font-semibold flex flex-wrap items-center justify-between gap-2 ${
                expiryAnalysis.capped
                  ? "bg-rose-50 dark:bg-rose-950/50 border border-rose-200 dark:border-rose-800 text-rose-800 dark:text-rose-200"
                  : "bg-emerald-50 dark:bg-emerald-950/40 border border-emerald-200 dark:border-emerald-800 text-emerald-800 dark:text-emerald-200"
              }`}
            >
              <span>
                {expiryAnalysis.capped
                  ? `⚠️ Tope anti-vencimiento (${shelfLifeDays}d): máximo vendible ${expiryAnalysis.maxSellable} und. Pedido seguro: ${expiryAnalysis.safeSuggested} und (en vez de ${windowMetrics.suggestedUnits}).`
                  : `✓ Sin riesgo de vencimiento en ${shelfLifeDays}d (capacidad estimada: ${expiryAnalysis.maxSellable} und).`}
              </span>
              {expiryAnalysis.capped && (
                <button
                  type="button"
                  onClick={() => {
                    setQtyTouched(true);
                    setOrderQty(expiryAnalysis.safeSuggested);
                  }}
                  className="px-2.5 py-1 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold cursor-pointer shrink-0"
                >
                  Usar {expiryAnalysis.safeSuggested} und
                </button>
              )}
            </div>
          )}
        </div>
      </ModalBody>

      <ModalFooter className="justify-between flex-wrap gap-3">
        <div className="text-xs text-slate-500 dark:text-slate-400 font-mono">
          <span className="font-sans font-semibold text-slate-600 dark:text-slate-300">
            Fórmula:{" "}
          </span>
          ({windowMetrics.dailySales.toFixed(2)}/d × {coverageDays}d
          {windowMetrics.bufferUnits > 0 ? ` + ${windowMetrics.bufferUnits}` : ""}) −{" "}
          {formatQty(effectiveStock)} stock
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <div className="flex items-center gap-2">
            <label className="text-xs font-bold text-slate-600 dark:text-slate-300">
              Cantidad a pedir:
            </label>
            <div className="inline-flex items-center rounded-xl border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 overflow-hidden">
              <button
                type="button"
                onClick={() => {
                  setQtyTouched(true);
                  setOrderQty((q) => Math.max(1, q - 1));
                }}
                className="px-2.5 py-1.5 text-sm font-bold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                aria-label="Disminuir cantidad"
              >
                −
              </button>
              <input
                type="number"
                min={1}
                step={1}
                value={orderQty}
                onChange={(e) => {
                  setQtyTouched(true);
                  setOrderQty(Math.max(1, Math.ceil(Number(e.target.value) || 1)));
                }}
                className="w-14 py-1.5 text-center font-mono tabular-nums text-xs font-extrabold text-slate-900 dark:text-white bg-transparent focus:outline-none"
              />
              <button
                type="button"
                onClick={() => {
                  setQtyTouched(true);
                  setOrderQty((q) => q + 1);
                }}
                className="px-2.5 py-1.5 text-sm font-bold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 cursor-pointer"
                aria-label="Aumentar cantidad"
              >
                +
              </button>
            </div>
            <span className="text-xs font-mono text-slate-500 dark:text-slate-400">
              ({formatCents(Math.round(orderQty * item.costCents))})
            </span>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 rounded-xl text-xs font-bold bg-slate-100 hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 cursor-pointer transition"
          >
            Cerrar
          </button>
          <button
            type="button"
            onClick={() => {
              onAddToCart(item, orderQty);
              onClose();
            }}
            className="px-4 py-2 rounded-xl text-xs font-extrabold bg-emerald-600 hover:bg-emerald-500 text-white cursor-pointer transition shadow-xs"
          >
            {inCartUnits !== undefined ? "✓ Actualizar en Pedido" : "+ Agregar al Pedido"}
          </button>
        </div>
      </ModalFooter>
    </ModalRoot>
  );
}
