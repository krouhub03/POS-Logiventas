import { useState, useEffect, useRef, useMemo, useCallback } from "react";
import { api, onTaxonomyChanged } from "../services/api";
import { formatCents } from "../lib/money";
import { calcProductPvpCents } from "../lib/pricing";
import { parseTags } from "../lib/tags";
import { resolveProductImageSrc, getDefaultProductImage } from "../lib/images";
import type {
  Product,
  ProductTag,
  ContextualTagFacet,
  PinnedFilter,
  CategoryDetailed,
} from "../types";

interface SearchProductModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSelect: (product: Product) => void;
}

const STORAGE_PINNED_KEY = "pos_pinned_search_filters";
const STORAGE_VIEW_MODE_KEY = "pos_search_view_mode";
const STORAGE_HIDE_OUT_OF_STOCK_KEY = "pos_search_hide_out_of_stock";

const DEFAULT_PINNED_FILTERS: PinnedFilter[] = [];

const ViewCardsIcon = () => (
  <svg className="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="7" height="7" x="3" y="3" rx="1.5" />
    <rect width="7" height="7" x="14" y="3" rx="1.5" />
    <rect width="7" height="7" x="14" y="14" rx="1.5" />
    <rect width="7" height="7" x="3" y="14" rx="1.5" />
  </svg>
);

const ViewTableIcon = () => (
  <svg className="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
    <line x1="8" y1="6" x2="21" y2="6" />
    <line x1="8" y1="12" x2="21" y2="12" />
    <line x1="8" y1="18" x2="21" y2="18" />
    <line x1="3" y1="6" x2="3.01" y2="6" strokeWidth="3" />
    <line x1="3" y1="12" x2="3.01" y2="12" strokeWidth="3" />
    <line x1="3" y1="18" x2="3.01" y2="18" strokeWidth="3" />
  </svg>
);

const PinIcon = ({ filled }: { filled: boolean }) => (
  <svg
    className={`w-3.5 h-3.5 transition-transform ${filled ? "rotate-0" : "rotate-45"}`}
    viewBox="0 0 24 24"
    fill={filled ? "currentColor" : "none"}
    stroke="currentColor"
    strokeWidth={filled ? "2" : "1.8"}
    strokeLinecap="round"
    strokeLinejoin="round"
  >
    <path d="M12 17v5" />
    <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
  </svg>
);

const SidebarToggleIcon = () => (
  <svg className="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
    <rect width="18" height="18" x="3" y="3" rx="2" />
    <path d="M9 3v18" />
  </svg>
);

export function SearchProductModal({
  isOpen,
  onClose,
  onSelect,
}: SearchProductModalProps) {
  const [search, setSearch] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const [products, setProducts] = useState<Product[]>([]);
  const [totalCount, setTotalCount] = useState(0);
  const [productsCount, setProductsCount] = useState(0);
  const [servicesCount, setServicesCount] = useState(0);
  const [bundlesCount, setBundlesCount] = useState(0);
  const [outOfStockCount, setOutOfStockCount] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);

  const [dbTags, setDbTags] = useState<ProductTag[]>([]);
  const [contextualTags, setContextualTags] = useState<ContextualTagFacet[]>([]);
  const [categoriesDetailed, setCategoriesDetailed] = useState<CategoryDetailed[]>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);

  // Filtros activos
  const [typeFilter, setTypeFilter] = useState<"all" | "products" | "services" | "bundles">("all");
  const [selectedCategory, setSelectedCategory] = useState<string | null>(null);
  const [selectedTag, setSelectedTag] = useState<string | null>(null);

  // Panel lateral adaptable de Favoritos y Categorías en acordeón
  const [isSidebarOpen, setIsSidebarOpen] = useState(true);
  const [expandedRootName, setExpandedRootName] = useState<string | null>(null);
  const [isTagDropdownOpen, setIsTagDropdownOpen] = useState(false);

  // Filtros frecuentes anclados
  const [pinnedFilters, setPinnedFilters] = useState<PinnedFilter[]>(() => {
    try {
      const saved = localStorage.getItem(STORAGE_PINNED_KEY);
      if (saved) return JSON.parse(saved);
    } catch {
      // fallback
    }
    return DEFAULT_PINNED_FILTERS;
  });

  // Modo de visualización: Tarjetas POS (cards) vs Tabla de filas (table)
  const [viewMode, setViewMode] = useState<"cards" | "table">(() => {
    try {
      const saved = localStorage.getItem(STORAGE_VIEW_MODE_KEY);
      return saved === "table" ? "table" : "cards";
    } catch {
      return "cards";
    }
  });

  const handleSetViewMode = useCallback((mode: "cards" | "table") => {
    setViewMode(mode);
    try {
      localStorage.setItem(STORAGE_VIEW_MODE_KEY, mode);
    } catch {
      // ignore
    }
    inputRef.current?.focus();
  }, []);

  const handleToggleViewMode = useCallback(() => {
    setViewMode((prev) => {
      const next = prev === "cards" ? "table" : "cards";
      try {
        localStorage.setItem(STORAGE_VIEW_MODE_KEY, next);
      } catch {
        // ignore
      }
      return next;
    });
    inputRef.current?.focus();
  }, []);

  // Preferencia persistente: ocultar productos agotados
  const [hideOutOfStock, setHideOutOfStock] = useState<boolean>(() => {
    try {
      return localStorage.getItem(STORAGE_HIDE_OUT_OF_STOCK_KEY) === "true";
    } catch {
      return false;
    }
  });

  const handleSetHideOutOfStock = useCallback((value: boolean) => {
    setHideOutOfStock(value);
    try {
      localStorage.setItem(STORAGE_HIDE_OUT_OF_STOCK_KEY, String(value));
    } catch {
      // ignore
    }
    inputRef.current?.focus();
  }, []);

  const handleToggleHideOutOfStock = useCallback(() => {
    setHideOutOfStock((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(STORAGE_HIDE_OUT_OF_STOCK_KEY, String(next));
      } catch {
        // ignore
      }
      return next;
    });
    inputRef.current?.focus();
  }, []);

  const inputRef = useRef<HTMLInputElement>(null);
  const tableContainerRef = useRef<HTMLDivElement>(null);
  const cardsGridRef = useRef<HTMLDivElement>(null);
  const sentinelRef = useRef<HTMLDivElement>(null);
  const tagMenuRef = useRef<HTMLDivElement>(null);
  const latestRequestId = useRef(0);
  const latestTagsRequestId = useRef(0);
  const loadPageRef = useRef<(offset: number, isReset: boolean) => Promise<void>>(async () => {});
  const isOpenRef = useRef(isOpen);
  isOpenRef.current = isOpen;

  // Guardar filtros anclados en localStorage
  const savePinnedFilters = (newPinned: PinnedFilter[]) => {
    setPinnedFilters(newPinned);
    try {
      localStorage.setItem(STORAGE_PINNED_KEY, JSON.stringify(newPinned));
    } catch {
      // ignore
    }
  };

  // Debounce para el texto de búsqueda (150ms para respuesta inmediata)
  useEffect(() => {
    const timer = setTimeout(() => {
      setDebouncedSearch(search);
    }, 150);
    return () => clearTimeout(timer);
  }, [search]);

  // Cargar página de productos desde SQLite vía IPC
  const loadPage = useCallback(
    async (offset: number, isReset: boolean) => {
      if (!isOpen) return;

      const currentReq = ++latestRequestId.current;
      if (isReset) {
        setLoading(true);
      } else {
        setLoadingMore(true);
      }

      try {
        const res = await api.products.searchPaged({
          query: debouncedSearch.trim() || undefined,
          typeFilter,
          category: selectedCategory || undefined,
          tag: selectedTag || undefined,
          hideOutOfStock,
          limit: 30,
          offset,
        });

        if (currentReq === latestRequestId.current) {
          if (isReset) {
            setProducts(res.items);
            setSelectedIndex(0);
            if (tableContainerRef.current) {
              tableContainerRef.current.scrollTop = 0;
            }
          } else {
            setProducts((prev) => [...prev, ...res.items]);
          }
          setTotalCount(res.totalCount);
          setProductsCount(res.productsCount);
          setServicesCount(res.servicesCount);
          setBundlesCount(res.bundlesCount || 0);
          setOutOfStockCount(res.outOfStockCount ?? 0);
          setHasMore(res.hasMore);
        }
      } catch (err) {
        console.error("Error al buscar productos paginados:", err);
      } finally {
        if (currentReq === latestRequestId.current) {
          setLoading(false);
          setLoadingMore(false);
        }
      }
    },
    [isOpen, debouncedSearch, typeFilter, selectedCategory, selectedTag, hideOutOfStock]
  );

  loadPageRef.current = loadPage;

  // Cargar siguiente lote de ítems
  const loadNextPage = useCallback(() => {
    if (hasMore && !loading && !loadingMore) {
      loadPage(products.length, false);
    }
  }, [hasMore, loading, loadingMore, products.length, loadPage]);

  // Observador de intersección para scroll infinito fluido
  useEffect(() => {
    const sentinel = sentinelRef.current;
    if (!sentinel || !hasMore || loading || loadingMore) return;

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries[0]?.isIntersecting) {
          loadNextPage();
        }
      },
      {
        root: tableContainerRef.current,
        rootMargin: "250px",
      }
    );

    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMore, loading, loadingMore, loadNextPage]);

  // Disparar carga cuando cambian los filtros o la búsqueda
  useEffect(() => {
    if (isOpen) {
      loadPage(0, true);
    }
  }, [isOpen, debouncedSearch, typeFilter, selectedCategory, selectedTag, hideOutOfStock, loadPage]);

  // Recargar categorías y etiquetas maestras desde SQLite
  const reloadTaxonomy = useCallback(async () => {
    try {
      const [tags, catsDetailed] = await Promise.all([
        api.tags.list().catch(() => [] as ProductTag[]),
        api.categories.listDetailed().catch(() => [] as CategoryDetailed[]),
      ]);
      setDbTags(tags);
      const activeCats = catsDetailed.filter((c) => c.active);
      setCategoriesDetailed(activeCats);

      setPinnedFilters((prev) => {
        const valid = prev.filter((f) => {
          if (f.type === "category") {
            return activeCats.some((c) => c.name.toLowerCase() === f.value.toLowerCase());
          }
          if (f.type === "tag") {
            return tags.some((t) => t.name.toLowerCase() === f.value.toLowerCase());
          }
          return false;
        });

        try {
          localStorage.setItem(STORAGE_PINNED_KEY, JSON.stringify(valid));
        } catch {
          // ignore
        }
        return valid;
      });
    } catch (err) {
      console.error("Error al recargar taxonomía:", err);
    }
  }, []);

  // Reset limpio al abrir el modal
  useEffect(() => {
    if (isOpen) {
      setSearch("");
      setDebouncedSearch("");
      setSelectedIndex(0);
      setTypeFilter("all");
      setSelectedCategory(null);
      setSelectedTag(null);
      setExpandedRootName(null);
      setIsTagDropdownOpen(false);
      // Abrir sidebar automáticamente en pantallas medianas/grandes para principiantes
      setIsSidebarOpen(typeof window === "undefined" ? true : window.innerWidth >= 768);

      reloadTaxonomy().finally(() => {
        setTimeout(() => inputRef.current?.focus(), 50);
      });
    }
  }, [isOpen, reloadTaxonomy]);

  // Escuchar cambios dinámicos de categorías/etiquetas locales o sincronizados desde el ERP
  useEffect(() => {
    let disposed = false;
    const refreshAll = () => {
      if (disposed) return;
      reloadTaxonomy();
      if (isOpenRef.current) {
        loadPageRef.current(0, true);
      }
    };
    const offLocal = onTaxonomyChanged(refreshAll);
    let offSync: (() => void) | null = null;
    api.sync
      .onCatalogUpdated(refreshAll)
      .then((unlisten) => {
        if (disposed) {
          unlisten();
        } else {
          offSync = unlisten;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      offLocal();
      if (offSync) offSync();
    };
  }, [reloadTaxonomy]);

  // Cerrar desplegable de etiquetas al hacer clic fuera
  useEffect(() => {
    function handleClickOutside(e: MouseEvent) {
      const target = e.target as Node;
      if (tagMenuRef.current && !tagMenuRef.current.contains(target)) {
        setIsTagDropdownOpen(false);
      }
    }
    document.addEventListener("mousedown", handleClickOutside);
    return () => document.removeEventListener("mousedown", handleClickOutside);
  }, []);

  // Mapa de colores de tags
  const tagColorMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const t of dbTags) {
      map.set(t.name.toLowerCase().trim(), t.colorHex);
    }
    return map;
  }, [dbTags]);

  // Estructura jerárquica de Categorías (Nivel 1) y Subcategorías (Nivel 2),
  // filtrada dinámicamente según el tipo seleccionado (Productos / Servicios / Productos Compuestos).
  const rootCategories = useMemo(() => {
    const countForType = (c: CategoryDetailed): number => {
      if (typeFilter === "products") return c.productsCount ?? c.productCount;
      if (typeFilter === "services") return c.servicesCount ?? 0;
      if (typeFilter === "bundles") return c.bundlesCount ?? 0;
      return c.productCount;
    };

    const roots = categoriesDetailed
      .filter((c) => !c.parentId)
      .sort((a, b) => a.name.localeCompare(b.name, "es"));
    const subsByParent = new Map<number, CategoryDetailed[]>();
    for (const c of categoriesDetailed) {
      if (!c.parentId) continue;
      const list = subsByParent.get(c.parentId) ?? [];
      list.push(c);
      subsByParent.set(c.parentId, list);
    }

    const mapped = roots.map((r) => {
      const allSubs = (subsByParent.get(r.id) ?? [])
        .sort((a, b) => a.name.localeCompare(b.name, "es"))
        .map((s) => ({ ...s, typeCount: countForType(s) }));
      const subs =
        typeFilter === "all" ? allSubs : allSubs.filter((s) => s.typeCount > 0);
      const directCount = countForType(r);
      const totalProducts = directCount + subs.reduce((acc, s) => acc + s.typeCount, 0);
      return { ...r, subs, totalProducts };
    });

    return typeFilter === "all"
      ? mapped
      : mapped.filter((r) => r.totalProducts > 0);
  }, [categoriesDetailed, typeFilter]);

  // Al cambiar entre Productos / Servicios / Productos Compuestos, limpiar la categoría activa
  // si ya no corresponde a ítems de ese tipo.
  useEffect(() => {
    if (typeFilter === "all" || !selectedCategory || categoriesDetailed.length === 0) {
      return;
    }
    const lowerSel = selectedCategory.toLowerCase().trim();
    const stillValid = rootCategories.some(
      (r) =>
        r.name.toLowerCase().trim() === lowerSel ||
        r.subs.some((s) => s.name.toLowerCase().trim() === lowerSel)
    );
    if (!stillValid) {
      setSelectedCategory(null);
      setExpandedRootName(null);
    }
  }, [typeFilter, rootCategories, selectedCategory, categoriesDetailed.length]);

  const categoryParentNameMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const c of categoriesDetailed) {
      if (c.parentName) {
        map.set(c.name.toLowerCase().trim(), c.parentName);
      }
    }
    return map;
  }, [categoriesDetailed]);

  // Cargar facetas de etiquetas contextuales según categoría, tipo y búsqueda activos
  useEffect(() => {
    if (!isOpen) return;
    const reqId = ++latestTagsRequestId.current;
    api.tags
      .listContextual({
        query: debouncedSearch.trim() || undefined,
        typeFilter,
        category: selectedCategory || undefined,
      })
      .then((facets) => {
        if (reqId !== latestTagsRequestId.current) return;
        setContextualTags(facets);
        setSelectedTag((prev) => {
          if (!prev) return null;
          const stillExists = facets.some(
            (f) => f.name.toLowerCase() === prev.toLowerCase()
          );
          return stillExists ? prev : null;
        });
      })
      .catch((err) => {
        console.error("Error al cargar etiquetas contextuales:", err);
      });
  }, [isOpen, debouncedSearch, typeFilter, selectedCategory]);

  // Etiquetas dinámicas combinadas para el desplegable
  const dropdownTagFacets = useMemo<ContextualTagFacet[]>(() => {
    const merged: ContextualTagFacet[] = [...contextualTags];
    const seen = new Set(contextualTags.map((f) => f.name.toLowerCase().trim()));
    if (!selectedCategory && typeFilter === "all") {
      for (const t of dbTags) {
        const key = t.name.toLowerCase().trim();
        if (!key || seen.has(key)) continue;
        seen.add(key);
        merged.push({
          name: t.name,
          colorHex: t.colorHex,
          count: 0,
        });
      }
    }
    return merged;
  }, [contextualTags, dbTags, selectedCategory, typeFilter]);

  // Filtros frecuentes visibles según el tipo activo
  const visiblePinnedFilters = useMemo(() => {
    if (typeFilter === "all") return pinnedFilters;
    return pinnedFilters.filter((f) => {
      const lowerVal = f.value.toLowerCase().trim();
      if (f.type === "category") {
        return rootCategories.some(
          (r) =>
            r.name.toLowerCase().trim() === lowerVal ||
            r.subs.some((s) => s.name.toLowerCase().trim() === lowerVal)
        );
      }
      if (f.type === "tag") {
        return contextualTags.some((t) => t.name.toLowerCase().trim() === lowerVal);
      }
      return false;
    });
  }, [pinnedFilters, typeFilter, rootCategories, contextualTags]);

  // Conteo de productos por tipo
  const counts = useMemo(() => {
    return {
      all: typeFilter === "all" ? totalCount : productsCount + servicesCount + bundlesCount,
      products: productsCount,
      services: servicesCount,
      bundles: bundlesCount,
    };
  }, [typeFilter, totalCount, productsCount, servicesCount, bundlesCount]);

  // Total de ítems para el botón "Todas las categorías" según el tipo activo
  const typeTotalForAllCategories = useMemo(() => {
    if (typeFilter === "products") return counts.products;
    if (typeFilter === "services") return counts.services;
    if (typeFilter === "bundles") return counts.bundles;
    return counts.all;
  }, [typeFilter, counts]);

  // Mantener scroll visible en la tarjeta o fila activa
  useEffect(() => {
    const el = document.getElementById(`search-row-${selectedIndex}`);
    if (el) {
      el.scrollIntoView({ block: "nearest" });
    }
  }, [selectedIndex]);

  // Alternar fijación de un filtro en Favoritos
  const togglePinFilter = (type: "category" | "tag", value: string) => {
    const exists = pinnedFilters.some(
      (f) => f.type === type && f.value.toLowerCase() === value.toLowerCase()
    );
    if (exists) {
      savePinnedFilters(
        pinnedFilters.filter(
          (f) => !(f.type === type && f.value.toLowerCase() === value.toLowerCase())
        )
      );
    } else {
      const icon =
        type === "category"
          ? "📁"
          : value.toLowerCase().includes("oferta")
          ? "⚡"
          : value.toLowerCase().includes("frío")
          ? "❄️"
          : "🏷️";
      const color =
        type === "tag" ? tagColorMap.get(value.toLowerCase()) || "#3b82f6" : "#f59e0b";
      const newPin: PinnedFilter = {
        id: `${type}-${value}-${Date.now()}`,
        type,
        value,
        icon,
        color,
      };
      savePinnedFilters([...pinnedFilters, newPin]);
    }
  };

  // Alternar filtro de favorito
  const handleTogglePinned = (f: PinnedFilter) => {
    if (f.type === "category") {
      const isSame = selectedCategory?.toLowerCase() === f.value.toLowerCase();
      if (isSame) {
        setSelectedCategory(null);
        setExpandedRootName(null);
      } else {
        setSelectedCategory(f.value);
        // Solo expandir el acordeón si el favorito es una categoría principal con subcategorías
        const matchedRoot = rootCategories.find(
          (r) => r.name.toLowerCase() === f.value.toLowerCase() && r.subs.length > 0
        );
        setExpandedRootName(matchedRoot ? matchedRoot.name : null);
      }
    } else {
      setSelectedTag((prev) => (prev === f.value ? null : f.value));
    }
    inputRef.current?.focus();
  };

  // Limpiar todos los filtros
  const handleClearFilters = useCallback(() => {
    setSearch("");
    setDebouncedSearch("");
    setTypeFilter("all");
    setSelectedCategory(null);
    setSelectedTag(null);
    setExpandedRootName(null);
    inputRef.current?.focus();
  }, []);

  const hasActiveFilters = Boolean(
    search || typeFilter !== "all" || selectedCategory || selectedTag
  );

  // Manejo de selección con validación de existencias
  const handleSelectProduct = useCallback(
    (p: Product) => {
      onSelect(p);
      if (p.isService || p.stock > 0) {
        onClose();
      }
    },
    [onSelect, onClose]
  );

  // Detectar dinámicamente columnas reales del grid para navegación ↑/↓ exacta
  const getGridColumnCount = useCallback(() => {
    const grid = cardsGridRef.current;
    if (!grid) return isSidebarOpen ? 3 : 4;
    const cols = getComputedStyle(grid).gridTemplateColumns.split(" ").filter(Boolean).length;
    return Math.max(1, cols);
  }, [isSidebarOpen]);

  // Atajos de teclado globales
  useEffect(() => {
    if (!isOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "F2") {
        e.preventDefault();
        e.stopPropagation();
        setIsSidebarOpen((prev) => !prev);
        inputRef.current?.focus();
        return;
      }

      if (e.altKey && !e.ctrlKey && !e.metaKey && e.key.toLowerCase() === "a") {
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) {
          handleToggleHideOutOfStock();
        }
        return;
      }

      if (
        (e.code === "Space" || e.key === " ") &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.shiftKey &&
        !isTagDropdownOpen
      ) {
        const isInputFocused = document.activeElement === inputRef.current;
        if (!isInputFocused || search.length === 0) {
          e.preventDefault();
          e.stopPropagation();
          if (!e.repeat) {
            handleToggleViewMode();
          }
          return;
        }
      }

      if (e.key === "Escape") {
        e.preventDefault();
        if (isTagDropdownOpen) {
          setIsTagDropdownOpen(false);
          inputRef.current?.focus();
        } else if (hasActiveFilters) {
          handleClearFilters();
        } else {
          onClose();
        }
      } else if (e.key === "Enter") {
        if (products[selectedIndex]) {
          e.preventDefault();
          handleSelectProduct(products[selectedIndex]);
        }
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [
    isOpen,
    isTagDropdownOpen,
    hasActiveFilters,
    products,
    selectedIndex,
    search,
    onClose,
    handleToggleViewMode,
    handleToggleHideOutOfStock,
    handleClearFilters,
    handleSelectProduct,
  ]);

  // Manejo de atajos de navegación dentro del modal
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (viewMode === "cards") {
      const colCount = getGridColumnCount();
      if (e.key === "ArrowRight") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          const next = Math.min(prev + 1, products.length - 1);
          if (next >= products.length - 8) loadNextPage();
          return next;
        });
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(prev - 1, 0));
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          const next = Math.min(prev + colCount, products.length - 1);
          if (next >= products.length - 8) loadNextPage();
          return next;
        });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(prev - colCount, 0));
      }
    } else {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          const next = Math.min(prev + 1, products.length - 1);
          if (next >= products.length - 6) loadNextPage();
          return next;
        });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(prev - 1, 0));
      }
    }

    if (e.key === "Tab") {
      e.preventDefault();
      setTypeFilter((prev) =>
        prev === "all"
          ? "products"
          : prev === "products"
          ? "services"
          : prev === "services"
          ? "bundles"
          : "all"
      );
    } else if (e.altKey && e.key >= "1" && e.key <= "9") {
      const idx = parseInt(e.key, 10) - 1;
      if (visiblePinnedFilters[idx]) {
        e.preventDefault();
        handleTogglePinned(visiblePinnedFilters[idx]);
      }
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  };

  // Manejador de scroll infinito
  const handleScroll = (e: React.UIEvent<HTMLDivElement>) => {
    const { scrollTop, scrollHeight, clientHeight } = e.currentTarget;
    if (scrollHeight - scrollTop - clientHeight < 250) {
      loadNextPage();
    }
  };

  if (!isOpen) return null;

  const selectedParentName = selectedCategory
    ? categoryParentNameMap.get(selectedCategory.toLowerCase().trim()) ?? null
    : null;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 dark:bg-black/80 backdrop-blur-sm flex items-center justify-center p-2 sm:p-4 transition-colors"
      onKeyDown={handleKeyDown}
    >
      <div className="bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 w-full max-w-6xl h-[92vh] sm:h-[90vh] rounded-3xl shadow-2xl flex flex-col overflow-hidden animate-in fade-in zoom-in-95 duration-150 transition-colors">
        {/* ====================================================================
            1. CABECERA UNIFICADA (BUSCADOR PROTAGONISTA + TIPO + VISTAS)
            Compacta 3 barras en 1 para maximizar el espacio de productos.
            ==================================================================== */}
        <header className="shrink-0 px-4 py-3 bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center gap-2.5 sm:gap-3">
          {/* Botón de panel lateral + título del buscador */}
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => {
                setIsSidebarOpen((prev) => !prev);
                inputRef.current?.focus();
              }}
              className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl border text-xs font-bold transition-colors cursor-pointer ${
                isSidebarOpen
                  ? "bg-sky-50 dark:bg-sky-950/60 border-sky-300 dark:border-sky-800 text-sky-700 dark:text-sky-300"
                  : "bg-slate-100 dark:bg-slate-800 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-200/70 dark:hover:bg-slate-700"
              }`}
              title={isSidebarOpen ? "Ocultar panel de categorías (F2)" : "Mostrar panel de categorías (F2)"}
            >
              <SidebarToggleIcon />
              <span className="hidden sm:inline">Categorías</span>
              <kbd className="px-1.5 py-0.5 rounded bg-white/80 dark:bg-slate-900/70 border border-current/20 font-mono text-xs">
                F2
              </kbd>
            </button>

            <div className="hidden lg:block leading-tight">
              <h2 className="text-sm font-extrabold text-slate-900 dark:text-white">
                Buscar Producto
              </h2>
              <p className="text-xs text-slate-500 dark:text-slate-400 font-medium">
                {totalCount} resultado{totalCount === 1 ? "" : "s"}
              </p>
            </div>
          </div>

          {/* Buscador Protagonista */}
          <div className="relative flex-1 min-w-[200px] flex items-center">
            <span className="absolute left-3.5 text-sky-500 text-base pointer-events-none">
              🔍
            </span>
            <input
              ref={inputRef}
              type="text"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              className="w-full bg-slate-50/70 dark:bg-slate-950 border-2 border-sky-400 dark:border-sky-500/80 rounded-2xl pl-10 pr-20 py-2 text-slate-900 dark:text-white font-medium text-sm focus:outline-none focus:bg-white dark:focus:bg-slate-950 focus:ring-4 focus:ring-sky-500/20 shadow-xs placeholder:text-slate-400 dark:placeholder:text-slate-500 transition-all"
              placeholder="Busca por nombre, código de barras o etiqueta..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <div className="absolute right-3 flex items-center gap-1.5">
              {search && (
                <button
                  type="button"
                  onClick={() => {
                    setSearch("");
                    inputRef.current?.focus();
                  }}
                  className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 text-xs font-bold p-1 cursor-pointer"
                  title="Limpiar texto"
                >
                  ✕
                </button>
              )}
              <kbd className="hidden sm:inline px-1.5 py-0.5 bg-white dark:bg-slate-800 text-slate-400 dark:text-slate-500 border border-slate-200 dark:border-slate-700 rounded-md text-xs font-mono font-bold">
                Ctrl+K
              </kbd>
            </div>
          </div>

          {/* Selector de Tipo + Modo Vista + Cerrar */}
          <div className="flex items-center gap-2 flex-wrap">
            <div className="flex items-center gap-0.5 bg-slate-100 dark:bg-slate-800/80 p-1 rounded-xl border border-slate-200/80 dark:border-slate-700/80 text-xs">
              <button
                type="button"
                onClick={() => {
                  setTypeFilter("all");
                  inputRef.current?.focus();
                }}
                className={`px-2.5 py-1 rounded-lg font-bold transition-all cursor-pointer ${
                  typeFilter === "all"
                    ? "bg-white dark:bg-slate-900 text-slate-900 dark:text-white shadow-xs"
                    : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                }`}
              >
                Todos <span className="font-mono text-xs opacity-75">({counts.all})</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setTypeFilter("products");
                  inputRef.current?.focus();
                }}
                className={`px-2.5 py-1 rounded-lg font-bold transition-all cursor-pointer ${
                  typeFilter === "products"
                    ? "bg-white dark:bg-slate-900 text-sky-700 dark:text-sky-400 shadow-xs"
                    : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                }`}
              >
                📦 <span className="hidden xl:inline">Productos </span>
                <span className="font-mono text-xs opacity-75">({counts.products})</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setTypeFilter("services");
                  inputRef.current?.focus();
                }}
                className={`px-2.5 py-1 rounded-lg font-bold transition-all cursor-pointer ${
                  typeFilter === "services"
                    ? "bg-white dark:bg-slate-900 text-purple-600 dark:text-purple-400 shadow-xs"
                    : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                }`}
              >
                🛠️ <span className="hidden xl:inline">Servicios </span>
                <span className="font-mono text-xs opacity-75">({counts.services})</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setTypeFilter("bundles");
                  inputRef.current?.focus();
                }}
                className={`px-2.5 py-1 rounded-lg font-bold transition-all cursor-pointer ${
                  typeFilter === "bundles"
                    ? "bg-white dark:bg-slate-900 text-amber-600 dark:text-amber-400 shadow-xs"
                    : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
                }`}
              >
                🎁 <span className="hidden xl:inline">Compuestos </span>
                <span className="font-mono text-xs opacity-75">({counts.bundles})</span>
              </button>
            </div>

            {/* Selector Tarjetas vs Tabla */}
            <div className="flex items-center bg-slate-100 dark:bg-slate-800 p-0.5 rounded-xl border border-slate-200 dark:border-slate-700">
              <button
                type="button"
                onClick={() => handleSetViewMode("cards")}
                className={`p-1.5 rounded-lg transition-colors cursor-pointer ${
                  viewMode === "cards"
                    ? "bg-white dark:bg-slate-900 text-sky-600 dark:text-sky-400 shadow-2xs font-bold"
                    : "text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                }`}
                title="Modo Tarjetas POS (Espacio)"
              >
                <ViewCardsIcon />
              </button>
              <button
                type="button"
                onClick={() => handleSetViewMode("table")}
                className={`p-1.5 rounded-lg transition-colors cursor-pointer ${
                  viewMode === "table"
                    ? "bg-white dark:bg-slate-900 text-sky-600 dark:text-sky-400 shadow-2xs font-bold"
                    : "text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                }`}
                title="Modo Tabla / Filas (Espacio)"
              >
                <ViewTableIcon />
              </button>
            </div>

            <button
              type="button"
              onClick={onClose}
              className="w-8 h-8 rounded-xl flex items-center justify-center text-slate-400 hover:text-slate-700 dark:hover:text-white hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors text-sm font-bold cursor-pointer"
              title="Cerrar (Esc)"
            >
              ✕
            </button>
          </div>
        </header>

        {/* ====================================================================
            2. CUERPO DE 2 PANELES: SIDEBAR DE CATEGORÍAS + CATÁLOGO DE PRODUCTOS
            ==================================================================== */}
        <div className="flex-1 min-h-0 flex overflow-hidden relative">
          {/* PANEL IZQUIERDO: ÁRBOL DE CATEGORÍAS EN ACORDEÓN */}
          {isSidebarOpen && (
            <aside className="w-64 lg:w-72 shrink-0 bg-slate-50/80 dark:bg-slate-950/70 border-r border-slate-200 dark:border-slate-800 flex flex-col overflow-hidden">
              {/* Árbol de Categorías y Subcategorías (1 clic) */}
              <div className="flex-1 min-h-0 flex flex-col p-3 overflow-hidden">
                <div className="flex items-center justify-between px-1 mb-2 shrink-0">
                  <span className="text-xs font-extrabold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    Categorías
                  </span>
                  <span className="text-xs font-mono text-slate-400 dark:text-slate-500">
                    {rootCategories.length}
                  </span>
                </div>

                <div className="flex-1 overflow-y-auto space-y-1 pr-0.5">
                  {/* Opción: Todas las categorías */}
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedCategory(null);
                      setExpandedRootName(null);
                      inputRef.current?.focus();
                    }}
                    className={`w-full flex items-center justify-between px-2.5 py-2 rounded-xl text-sm font-bold transition-colors cursor-pointer ${
                      !selectedCategory
                        ? "bg-sky-600 text-white shadow-xs"
                        : "text-slate-700 dark:text-slate-200 hover:bg-white dark:hover:bg-slate-900"
                    }`}
                  >
                    <span className="truncate">Todas las categorías</span>
                    <span className={`font-mono text-xs ${!selectedCategory ? "text-sky-100" : "text-slate-400"}`}>
                      {typeTotalForAllCategories}
                    </span>
                  </button>

                  {rootCategories.length === 0 ? (
                    <div className="text-slate-400 dark:text-slate-500 text-xs italic px-2 py-6 text-center">
                      {typeFilter === "services"
                        ? "Sin categorías con servicios"
                        : typeFilter === "bundles"
                        ? "Sin categorías con productos compuestos"
                        : typeFilter === "products"
                        ? "Sin categorías con productos"
                        : "Sin categorías registradas"}
                    </div>
                  ) : (
                    rootCategories.map((root) => {
                      const isRootSelected =
                        selectedCategory?.toLowerCase().trim() === root.name.toLowerCase().trim();
                      const hasSelectedSub = root.subs.some(
                        (s) => s.name.toLowerCase().trim() === selectedCategory?.toLowerCase().trim()
                      );
                      const isExpanded =
                        root.subs.length > 0 &&
                        (expandedRootName?.toLowerCase().trim() === root.name.toLowerCase().trim() ||
                          isRootSelected);
                      const isPinned = pinnedFilters.some(
                        (f) =>
                          f.type === "category" &&
                          f.value.toLowerCase() === root.name.toLowerCase()
                      );

                      return (
                        <div key={root.id}>
                          <div
                            className={`flex items-center gap-1 rounded-xl px-2 py-1.5 text-sm transition-colors ${
                              isRootSelected
                                ? "bg-amber-500 text-white font-bold shadow-xs"
                                : hasSelectedSub
                                ? "bg-amber-50 dark:bg-amber-950/50 text-amber-900 dark:text-amber-200 border border-amber-200 dark:border-amber-800/70 font-bold"
                                : "text-slate-700 dark:text-slate-200 hover:bg-white dark:hover:bg-slate-900 font-medium"
                            }`}
                          >
                            <button
                              type="button"
                              onClick={() => {
                                if (isRootSelected) {
                                  // Si ya estaba seleccionada y tiene subcategorías, alterna el acordeón; si no, limpia
                                  if (root.subs.length > 0) {
                                    setExpandedRootName((prev) =>
                                      prev?.toLowerCase() === root.name.toLowerCase() ? null : root.name
                                    );
                                  } else {
                                    setSelectedCategory(null);
                                  }
                                } else {
                                  setSelectedCategory(root.name);
                                  setExpandedRootName(root.subs.length > 0 ? root.name : null);
                                }
                                inputRef.current?.focus();
                              }}
                              className="flex-1 min-w-0 flex items-center justify-between gap-1.5 text-left cursor-pointer"
                            >
                              <span className="flex items-center gap-1.5 min-w-0">
                                <span
                                  className={`text-xs w-3 text-center shrink-0 ${
                                    isRootSelected ? "text-amber-100" : "text-slate-400"
                                  }`}
                                >
                                  {root.subs.length > 0 ? (isExpanded ? "▾" : "▸") : "•"}
                                </span>
                                <span className="truncate">{root.name}</span>
                              </span>
                              <span
                                className={`font-mono text-xs shrink-0 ${
                                  isRootSelected ? "text-amber-100" : "text-slate-400 dark:text-slate-500"
                                }`}
                              >
                                {root.totalProducts}
                              </span>
                            </button>

                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                togglePinFilter("category", root.name);
                              }}
                              aria-pressed={isPinned}
                              className={`p-1 rounded-md border transition-colors cursor-pointer shrink-0 ${
                                isPinned
                                  ? isRootSelected
                                    ? "bg-white/20 text-white border-white/30"
                                    : "bg-rose-100 dark:bg-rose-950/80 text-rose-600 dark:text-rose-400 border-rose-300 dark:border-rose-800"
                                  : isRootSelected
                                  ? "border-transparent text-amber-100/70 hover:text-white hover:bg-white/15"
                                  : "border-transparent text-slate-300 dark:text-slate-600 hover:text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/40"
                              }`}
                              title={isPinned ? "Quitar de favoritos" : "Fijar en favoritos"}
                            >
                              <PinIcon filled={isPinned} />
                            </button>
                          </div>

                          {/* Subcategorías en acordeón debajo de la categoría principal */}
                          {isExpanded && (
                            <div className="mt-1 ml-3 pl-2.5 border-l-2 border-amber-300/80 dark:border-amber-800/70 space-y-0.5">
                              {root.subs.map((sub) => {
                                const isSubSelected =
                                  selectedCategory?.toLowerCase().trim() === sub.name.toLowerCase().trim();
                                const isSubPinned = pinnedFilters.some(
                                  (f) =>
                                    f.type === "category" &&
                                    f.value.toLowerCase() === sub.name.toLowerCase()
                                );

                                return (
                                  <div
                                    key={sub.id}
                                    className={`flex items-center gap-1 rounded-lg px-2 py-1 text-xs transition-colors ${
                                      isSubSelected
                                        ? "bg-amber-100 dark:bg-amber-900/60 text-amber-950 dark:text-amber-100 font-bold"
                                        : "text-slate-600 dark:text-slate-400 hover:bg-white dark:hover:bg-slate-900 hover:text-slate-900 dark:hover:text-slate-200 font-medium"
                                    }`}
                                  >
                                    <button
                                      type="button"
                                      onClick={() => {
                                        setSelectedCategory(isSubSelected ? root.name : sub.name);
                                        setExpandedRootName(root.name);
                                        inputRef.current?.focus();
                                      }}
                                      className="flex-1 min-w-0 flex items-center justify-between gap-1 text-left cursor-pointer"
                                    >
                                      <span className="truncate">{sub.name}</span>
                                      <span className="font-mono text-xs text-slate-400 dark:text-slate-500 shrink-0">
                                        {sub.typeCount}
                                      </span>
                                    </button>
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        togglePinFilter("category", sub.name);
                                      }}
                                      aria-pressed={isSubPinned}
                                      className={`p-1 rounded-md border transition-colors cursor-pointer shrink-0 ${
                                        isSubPinned
                                          ? "bg-rose-100 dark:bg-rose-950/80 text-rose-600 dark:text-rose-400 border-rose-300 dark:border-rose-800"
                                          : "border-transparent text-slate-300 dark:text-slate-600 hover:text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/40"
                                      }`}
                                      title={isSubPinned ? "Quitar de favoritos" : "Fijar en favoritos"}
                                    >
                                      <PinIcon filled={isSubPinned} />
                                    </button>
                                  </div>
                                );
                              })}
                            </div>
                          )}
                        </div>
                      );
                    })
                  )}
                </div>
              </div>
            </aside>
          )}

          {/* PANEL DERECHO: BARRA CONTEXTUAL (RUTA + FAVORITOS + ETIQUETAS) + RESULTADOS */}
          <div className="flex-1 min-w-0 flex flex-col overflow-hidden">
            <div className="shrink-0 px-4 py-2.5 bg-white dark:bg-slate-900 border-b border-slate-200/80 dark:border-slate-800 space-y-2 text-sm">
              {/* Fila 1: Breadcrumb / Contexto actual + Limpiar */}
              <div className="flex items-center justify-between gap-2 flex-wrap">
                <div className="flex items-center gap-1.5 flex-wrap min-w-0">
                  {selectedCategory ? (
                    <>
                      <button
                        type="button"
                        onClick={() => {
                          setSelectedCategory(null);
                          setExpandedRootName(null);
                          inputRef.current?.focus();
                        }}
                        className="text-slate-400 hover:text-sky-600 dark:hover:text-sky-400 font-medium cursor-pointer"
                      >
                        Catálogo
                      </button>
                      <span className="text-slate-300 dark:text-slate-600">›</span>
                      {selectedParentName && (
                        <>
                          <button
                            type="button"
                            onClick={() => {
                              setSelectedCategory(selectedParentName);
                              setExpandedRootName(selectedParentName);
                              inputRef.current?.focus();
                            }}
                            className="text-slate-500 dark:text-slate-400 hover:text-amber-600 dark:hover:text-amber-400 font-semibold cursor-pointer"
                          >
                            {selectedParentName}
                          </button>
                          <span className="text-slate-300 dark:text-slate-600">›</span>
                        </>
                      )}
                      <span className="font-extrabold text-slate-900 dark:text-white">
                        {selectedCategory}
                      </span>
                      <span className="text-slate-400 dark:text-slate-500 font-mono text-xs">
                        ({totalCount})
                      </span>
                    </>
                  ) : (
                    <span className="font-bold text-slate-700 dark:text-slate-200">
                      {typeFilter === "products"
                        ? "Todos los Productos"
                        : typeFilter === "services"
                        ? "Todos los Servicios"
                        : typeFilter === "bundles"
                        ? "Todos los Productos Compuestos"
                        : "Todo el Catálogo"}{" "}
                      <span className="font-mono font-normal text-xs text-slate-400 dark:text-slate-500">
                        ({totalCount})
                      </span>
                    </span>
                  )}

                  {hasActiveFilters && (
                    <button
                      type="button"
                      onClick={handleClearFilters}
                      className="ml-2 px-2.5 py-0.5 rounded-lg text-xs font-bold text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/50 transition-colors cursor-pointer"
                    >
                      ✕ Limpiar filtros
                    </button>
                  )}
                </div>

                {/* Toggle compacto: Ocultar / Mostrar productos agotados */}
                <button
                  type="button"
                  role="switch"
                  aria-checked={hideOutOfStock}
                  onClick={handleToggleHideOutOfStock}
                  title={
                    hideOutOfStock
                      ? "Mostrando solo artículos disponibles (servicios y sin control de stock siempre visibles). Pulsa Alt+A para mostrar agotados."
                      : "Ocultar productos con existencia en cero (servicios y sin control de stock siempre visibles). Atajo: Alt+A."
                  }
                  className={`inline-flex items-center gap-2 px-2.5 py-1 rounded-full border text-xs font-bold transition-all cursor-pointer shrink-0 ${
                    hideOutOfStock
                      ? "bg-emerald-50 dark:bg-emerald-950/50 border-emerald-300 dark:border-emerald-700/80 text-emerald-700 dark:text-emerald-300 shadow-2xs"
                      : "bg-slate-50 dark:bg-slate-800/80 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
                  }`}
                >
                  <span
                    aria-hidden="true"
                    className={`relative inline-flex h-4 w-7 shrink-0 items-center rounded-full transition-colors ${
                      hideOutOfStock
                        ? "bg-emerald-500 dark:bg-emerald-500"
                        : "bg-slate-300 dark:bg-slate-600"
                    }`}
                  >
                    <span
                      className={`inline-block h-3 w-3 rounded-full bg-white shadow-xs transition-transform ${
                        hideOutOfStock ? "translate-x-3.5" : "translate-x-0.5"
                      }`}
                    />
                  </span>
                  <span>Ocultar agotados</span>
                  {hideOutOfStock && outOfStockCount > 0 && (
                    <span className="px-1.5 py-0.5 rounded-full bg-amber-100 dark:bg-amber-950/70 border border-amber-200 dark:border-amber-800/80 text-amber-700 dark:text-amber-300 font-mono text-[11px] leading-none">
                      {outOfStockCount} oculto{outOfStockCount === 1 ? "" : "s"}
                    </span>
                  )}
                  <kbd
                    className={`px-1.5 py-0.5 rounded border font-mono text-[11px] leading-none ${
                      hideOutOfStock
                        ? "bg-white/90 dark:bg-slate-900/70 border-emerald-200 dark:border-emerald-800 text-emerald-700 dark:text-emerald-300"
                        : "bg-white dark:bg-slate-900/70 border-slate-200 dark:border-slate-700 text-slate-500 dark:text-slate-400"
                    }`}
                  >
                    Alt+A
                  </kbd>
                </button>
              </div>

              {/* Fila 2: Favoritos y Etiquetas juntos con el mismo estilo de chips amplios */}
              {(visiblePinnedFilters.length > 0 || dropdownTagFacets.length > 0) && (
                <div className="flex items-center flex-wrap gap-2">
                  {/* Favoritos rápidos */}
                  {visiblePinnedFilters.length > 0 && (
                    <div className="flex items-center gap-1.5 flex-wrap">
                      <span
                        className="inline-flex items-center gap-1 text-rose-500 dark:text-rose-400 font-bold text-xs shrink-0 mr-0.5"
                        title="Favoritos rápidos (Alt+1..9)"
                      >
                        <PinIcon filled={true} />
                        <span className="text-slate-500 dark:text-slate-400">Favoritos:</span>
                      </span>

                      {visiblePinnedFilters.map((f, idx) => {
                        const isActive =
                          (f.type === "category" &&
                            selectedCategory?.toLowerCase() === f.value.toLowerCase()) ||
                          (f.type === "tag" &&
                            selectedTag?.toLowerCase() === f.value.toLowerCase());
                        const shortcut = idx < 3 ? `Alt+${idx + 1}` : null;

                        return (
                          <button
                            key={f.id}
                            type="button"
                            onClick={() => handleTogglePinned(f)}
                            className={`flex items-center gap-1.5 px-3 py-1 rounded-full border text-sm transition-all cursor-pointer ${
                              isActive
                                ? f.type === "tag"
                                  ? "bg-cyan-600 text-white border-cyan-600 font-bold shadow-xs"
                                  : "bg-amber-500 text-white border-amber-500 font-bold shadow-xs"
                                : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:border-amber-400 dark:hover:border-amber-500 font-semibold"
                            }`}
                          >
                            <span
                              className={`w-2 h-2 rounded-full shrink-0 ${
                                isActive
                                  ? "bg-white"
                                  : f.type === "tag"
                                  ? "bg-cyan-500"
                                  : "bg-amber-400"
                              }`}
                            />
                            <span>
                              {f.type === "tag" && !f.value.startsWith("#") ? `#${f.value}` : f.value}
                            </span>
                            {shortcut && (
                              <span
                                className={`font-mono text-xs ${
                                  isActive ? "opacity-90" : "text-slate-400 dark:text-slate-500"
                                }`}
                              >
                                {shortcut}
                              </span>
                            )}
                          </button>
                        );
                      })}
                    </div>
                  )}

                  {/* Separador visual cuando hay Favoritos y Etiquetas al mismo tiempo */}
                  {visiblePinnedFilters.length > 0 && dropdownTagFacets.length > 0 && (
                    <span className="hidden sm:inline-block h-5 w-px bg-slate-200 dark:bg-slate-700 mx-1 shrink-0" />
                  )}

                  {/* Etiquetas contextuales junto a Favoritos */}
                  {dropdownTagFacets.length > 0 && (
                    <div className="flex items-center gap-1.5 flex-wrap" ref={tagMenuRef}>
                      <span className="inline-flex items-center gap-1 text-slate-500 dark:text-slate-400 font-bold text-xs shrink-0 mr-0.5">
                        <span>🏷️</span>
                        <span>Etiquetas:</span>
                      </span>

                      <button
                        type="button"
                        onClick={() => {
                          setSelectedTag(null);
                          inputRef.current?.focus();
                        }}
                        className={`px-3 py-1 rounded-full border text-sm font-semibold transition-all cursor-pointer ${
                          !selectedTag
                            ? "bg-cyan-600 text-white border-cyan-600 font-bold shadow-xs"
                            : "bg-slate-50 dark:bg-slate-800 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:border-cyan-400"
                        }`}
                      >
                        Todas
                      </button>

                      {contextualTags.slice(0, 5).map((facet) => {
                        const isSelected = selectedTag?.toLowerCase() === facet.name.toLowerCase();
                        const chipColor =
                          facet.colorHex || tagColorMap.get(facet.name.toLowerCase()) || "#0891b2";
                        return (
                          <button
                            key={facet.name}
                            type="button"
                            onClick={() => {
                              setSelectedTag(isSelected ? null : facet.name);
                              inputRef.current?.focus();
                            }}
                            style={{
                              backgroundColor: isSelected ? `${chipColor}22` : undefined,
                              borderColor: isSelected ? chipColor : undefined,
                            }}
                            className={`flex items-center gap-1.5 px-3 py-1 rounded-full border text-sm transition-all cursor-pointer ${
                              isSelected
                                ? "ring-2 font-bold text-slate-900 dark:text-white shadow-xs"
                                : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:border-cyan-400 font-semibold"
                            }`}
                          >
                            <span
                              className="w-2.5 h-2.5 rounded-full shrink-0"
                              style={{ backgroundColor: chipColor }}
                            />
                            <span>{facet.name}</span>
                            <span className="text-xs text-slate-400 font-mono">({facet.count})</span>
                          </button>
                        );
                      })}

                      {/* Botón desplegable para ver todas las etiquetas y fijarlas */}
                      {(dropdownTagFacets.length > 5 || contextualTags.length === 0) && (
                        <div className="relative">
                          <button
                            type="button"
                            onClick={() => setIsTagDropdownOpen((prev) => !prev)}
                            className="px-3 py-1 rounded-full border border-dashed border-cyan-400/80 text-cyan-700 dark:text-cyan-300 hover:bg-cyan-50 dark:hover:bg-cyan-950/50 text-sm font-bold cursor-pointer transition-colors"
                          >
                            {contextualTags.length > 5
                              ? `+${dropdownTagFacets.length - 5} más ▾`
                              : `Etiquetas (${dropdownTagFacets.length}) ▾`}
                          </button>

                          {isTagDropdownOpen && (
                            <div className="absolute right-0 top-full mt-1.5 w-72 bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-xl z-40 p-2.5 animate-in fade-in zoom-in-95">
                              <div className="text-xs font-extrabold text-slate-400 uppercase tracking-wider px-2 py-1 border-b border-slate-100 dark:border-slate-800 mb-1 flex items-center justify-between gap-2">
                                <span className="truncate">
                                  {selectedCategory
                                    ? `Etiquetas en ${selectedCategory}`
                                    : "Etiquetas disponibles"}
                                </span>
                                <span className="font-mono">{dropdownTagFacets.length}</span>
                              </div>
                              <div className="max-h-60 overflow-y-auto space-y-0.5">
                                {dropdownTagFacets.map((facet) => {
                                  const isPinned = pinnedFilters.some(
                                    (f) =>
                                      f.type === "tag" &&
                                      f.value.toLowerCase() === facet.name.toLowerCase()
                                  );
                                  const isSelected =
                                    selectedTag?.toLowerCase() === facet.name.toLowerCase();
                                  const tagColor =
                                    facet.colorHex ||
                                    tagColorMap.get(facet.name.toLowerCase()) ||
                                    "#3b82f6";
                                  return (
                                    <div
                                      key={facet.name}
                                      className={`flex items-center justify-between px-2.5 py-2 rounded-xl text-sm font-semibold cursor-pointer transition-colors ${
                                        isSelected
                                          ? "bg-cyan-50 dark:bg-cyan-950/70 text-cyan-900 dark:text-cyan-200 font-bold"
                                          : "hover:bg-slate-50 dark:hover:bg-slate-800/60 text-slate-700 dark:text-slate-300"
                                      }`}
                                    >
                                      <div
                                        className="flex items-center gap-2 flex-1 min-w-0"
                                        onClick={() => {
                                          setSelectedTag(isSelected ? null : facet.name);
                                          setIsTagDropdownOpen(false);
                                          inputRef.current?.focus();
                                        }}
                                      >
                                        <span
                                          className="w-2.5 h-2.5 rounded-full shrink-0"
                                          style={{ backgroundColor: tagColor }}
                                        />
                                        <span className="truncate">{facet.name}</span>
                                        <span className="text-xs text-slate-400 font-mono shrink-0">
                                          ({facet.count})
                                        </span>
                                      </div>
                                      <button
                                        type="button"
                                        onClick={(e) => {
                                          e.stopPropagation();
                                          togglePinFilter("tag", facet.name);
                                        }}
                                        aria-pressed={isPinned}
                                        className={`p-1 rounded-md border transition-colors cursor-pointer shrink-0 ${
                                          isPinned
                                            ? "bg-cyan-100 dark:bg-cyan-950/80 text-cyan-600 dark:text-cyan-400 border-cyan-300 dark:border-cyan-800"
                                            : "border-transparent text-slate-300 dark:text-slate-600 hover:text-cyan-500 hover:bg-cyan-50 dark:hover:bg-cyan-950/40"
                                        }`}
                                        title={isPinned ? "Quitar de favoritos" : "Fijar en favoritos"}
                                      >
                                        <PinIcon filled={isPinned} />
                                      </button>
                                    </div>
                                  );
                                })}
                              </div>
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>

            {/* RESULTADOS DE PRODUCTOS (MODO TARJETAS O TABLA) */}
            <div
              ref={tableContainerRef}
              onScroll={handleScroll}
              className={`flex-1 overflow-y-auto ${
                viewMode === "cards"
                  ? "p-4 bg-slate-50/70 dark:bg-slate-900/60"
                  : "bg-white dark:bg-slate-900/60"
              }`}
            >
              {products.length === 0 ? (
                <div className="py-20 text-center text-slate-400 dark:text-slate-500 font-sans">
                  <div className="text-4xl mb-3">
                    {!loading && hideOutOfStock && outOfStockCount > 0 ? "📦" : "🔍"}
                  </div>
                  <p className="font-bold text-base text-slate-700 dark:text-slate-300">
                    {loading
                      ? "Buscando productos…"
                      : hideOutOfStock && outOfStockCount > 0
                      ? "No hay productos disponibles con existencia"
                      : "No se encontraron productos coincidentes"}
                  </p>
                  <p className="text-xs text-slate-400 mt-1 max-w-sm mx-auto">
                    {!loading && hideOutOfStock && outOfStockCount > 0
                      ? `Hay ${outOfStockCount} producto${outOfStockCount === 1 ? "" : "s"} agotado${outOfStockCount === 1 ? "" : "s"} oculto${outOfStockCount === 1 ? "" : "s"} por el filtro actual.`
                      : "Prueba ajustando el término de búsqueda o cambiando los filtros seleccionados."}
                  </p>
                  <div className="mt-4 flex items-center justify-center gap-2.5 flex-wrap">
                    {!loading && hideOutOfStock && outOfStockCount > 0 && (
                      <button
                        type="button"
                        onClick={() => handleSetHideOutOfStock(false)}
                        className="px-4 py-2 rounded-xl bg-emerald-50 dark:bg-emerald-950/70 text-emerald-700 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800 text-xs font-bold hover:bg-emerald-100 dark:hover:bg-emerald-900/60 transition-colors cursor-pointer shadow-xs"
                      >
                        Mostrar agotados ({outOfStockCount})
                      </button>
                    )}
                    {hasActiveFilters && (
                      <button
                        type="button"
                        onClick={handleClearFilters}
                        className="px-4 py-2 rounded-xl bg-sky-50 dark:bg-sky-950 text-sky-600 dark:text-sky-400 border border-sky-200 dark:border-sky-800 text-xs font-bold hover:bg-sky-100 transition-colors cursor-pointer shadow-xs"
                      >
                        Limpiar filtros aplicados
                      </button>
                    )}
                  </div>
                </div>
              ) : viewMode === "cards" ? (
                <>
                  <div
                    ref={cardsGridRef}
                    className={`grid gap-3.5 ${
                      isSidebarOpen
                        ? "grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
                        : "grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5"
                    }`}
                  >
                    {products.map((p, idx) => {
                      const isSelected = idx === selectedIndex;
                      const itemTags = parseTags(p.tags, dbTags);
                      const isOutOfStock = !p.isService && p.controlsStock && p.stock <= 0;
                      const isLowStock = !isOutOfStock && p.controlsStock && p.stock <= p.minStock;
                      const kind = p.isBundle ? "bundle" : p.isService ? "service" : "product";
                      const hasRealImage = Boolean(p.imageLocalPath?.trim() || p.imageUrl?.trim());
                      const imgSrc = hasRealImage
                        ? resolveProductImageSrc(p.imageLocalPath, p.imageUrl, kind)
                        : null;
                      const pvpCents = calcProductPvpCents(p.priceCents, p.taxRateBp, p.taxFixedCents);
                      const hasTax = p.taxRateBp > 0 || (p.taxFixedCents ?? 0) > 0;

                      return (
                        <div
                          key={`${p.id}-${idx}`}
                          id={`search-row-${idx}`}
                          onClick={() => handleSelectProduct(p)}
                          className={`group relative rounded-2xl border overflow-hidden transition-all cursor-pointer flex flex-col select-none ${
                            isSelected
                              ? "bg-white dark:bg-slate-900 border-sky-500 dark:border-sky-400 ring-2 ring-sky-500/35 dark:ring-sky-400/35 shadow-lg shadow-sky-500/15 scale-[1.01]"
                              : isOutOfStock
                              ? "bg-white/90 dark:bg-slate-900/80 border-slate-200/80 dark:border-slate-800/80 opacity-80 hover:opacity-100 hover:border-slate-300 dark:hover:border-slate-700"
                              : "bg-white dark:bg-slate-900 border-slate-200/90 dark:border-slate-800 hover:border-sky-300 dark:hover:border-slate-700 hover:shadow-md"
                          }`}
                        >
                          {/* ZONA VISUAL: FOTO REAL O PLACEHOLDER SUAVE ADAPTABLE */}
                          <div
                            className={`relative w-full h-36 sm:h-40 overflow-hidden flex items-center justify-center shrink-0 border-b border-slate-200/70 dark:border-slate-800/80 ${
                              hasRealImage
                                ? isSelected
                                  ? "bg-gradient-to-b from-sky-50 via-white to-slate-50 dark:from-slate-100 dark:via-white dark:to-slate-200"
                                  : "bg-white dark:bg-slate-100"
                                : isSelected
                                ? "bg-sky-50/70 dark:bg-sky-950/30"
                                : "bg-slate-100/80 dark:bg-slate-800/60"
                            }`}
                          >
                            {imgSrc ? (
                              <img
                                src={imgSrc}
                                alt={p.name}
                                className={`w-full h-full object-contain p-2 group-hover:scale-105 transition-transform duration-200 ${
                                  isOutOfStock && !isSelected ? "grayscale-[25%] opacity-85" : ""
                                }`}
                                onError={(e) => {
                                  (e.currentTarget as HTMLImageElement).src = getDefaultProductImage(kind);
                                }}
                              />
                            ) : (
                              <div className="flex flex-col items-center justify-center gap-1.5 text-slate-400 dark:text-slate-500">
                                <div className="w-14 h-14 rounded-2xl bg-white dark:bg-slate-900 border border-slate-200/80 dark:border-slate-700 flex items-center justify-center text-2xl shadow-2xs group-hover:scale-105 transition-transform">
                                  {p.isBundle ? "🎁" : p.isService ? "🛠️" : "📦"}
                                </div>
                                <span className="text-xs font-semibold uppercase tracking-wider opacity-70">
                                  {p.isBundle ? "Compuesto" : p.isService ? "Servicio" : "Sin foto"}
                                </span>
                              </div>
                            )}

                            {/* Badge flotante superior izquierdo: Tipo o Categoría */}
                            {p.isBundle ? (
                              <span className="absolute top-2 left-2 bg-amber-500 text-white text-xs font-black px-2.5 py-0.5 rounded-full shadow-xs">
                                🎁 COMPUESTO
                              </span>
                            ) : p.isService ? (
                              <span className="absolute top-2 left-2 bg-purple-600 text-white text-xs font-black px-2.5 py-0.5 rounded-full shadow-xs">
                                🛠️ SERVICIO
                              </span>
                            ) : p.categoryName ? (
                              <span
                                className="absolute top-2 left-2 bg-white/95 dark:bg-slate-900/90 text-slate-700 dark:text-slate-200 border border-slate-200/80 dark:border-slate-700 text-xs font-bold px-2.5 py-0.5 rounded-full shadow-2xs max-w-[80%] truncate"
                                title={p.categoryName}
                              >
                                {p.categoryName}
                              </span>
                            ) : null}

                            {/* Botón flotante Agregar en tarjeta activa */}
                            {isSelected && (
                              <span className="absolute bottom-2 right-2 bg-sky-600 text-white text-xs font-bold pl-1.5 pr-2.5 py-1 rounded-lg shadow-md flex items-center gap-1.5 animate-in fade-in">
                                <kbd className="px-1.5 py-0.5 rounded bg-sky-700 border border-sky-400/50 font-mono text-xs font-bold leading-none">
                                  Enter
                                </kbd>
                                <span>+ Agregar</span>
                              </span>
                            )}
                          </div>

                          {/* CUERPO DE DATOS DEL PRODUCTO */}
                          <div className="p-3 flex-1 flex flex-col justify-between gap-2">
                            <div className="min-w-0">
                              <h3
                                className={`font-bold text-sm leading-snug line-clamp-2 min-h-[2.4rem] ${
                                  isOutOfStock && !isSelected
                                    ? "text-slate-500 dark:text-slate-400"
                                    : "text-slate-900 dark:text-white"
                                }`}
                                title={p.name}
                              >
                                {p.name}
                              </h3>

                              <div className="flex items-center flex-wrap gap-1.5 mt-1.5">
                                <span
                                  className="text-xs font-mono text-slate-400 dark:text-slate-500 truncate max-w-[160px]"
                                  title={p.barcode || p.sku}
                                >
                                  {p.barcode || p.sku}
                                </span>

                                {itemTags.slice(0, 2).map((tag) => {
                                  const tagColor = tagColorMap.get(tag.toLowerCase().trim()) || "#3b82f6";
                                  return (
                                    <span
                                      key={tag}
                                      style={{
                                        backgroundColor: `${tagColor}18`,
                                        borderColor: `${tagColor}40`,
                                        color: tagColor,
                                      }}
                                      className="text-xs font-semibold px-2 py-0.5 rounded-full border truncate max-w-[160px]"
                                    >
                                      #{tag}
                                    </span>
                                  );
                                })}
                              </div>
                            </div>

                            {/* PIE: PRECIO PVP Y STOCK */}
                            <div className="pt-2 border-t border-slate-100 dark:border-slate-800/90 flex items-center justify-between gap-2">
                              <div
                                className="min-w-0 flex items-baseline gap-1.5 flex-wrap"
                                title={
                                  hasTax
                                    ? `PVP con impuestos: ${formatCents(pvpCents)} (Base: ${formatCents(p.priceCents)}${p.taxRateBp > 0 ? ` + IVA ${Number((p.taxRateBp / 100).toFixed(2))}%` : ""}${(p.taxFixedCents ?? 0) > 0 ? ` + Imp. fijo ${formatCents(p.taxFixedCents ?? 0)}` : ""})`
                                    : undefined
                                }
                              >
                                <span
                                  className={`font-black text-base font-mono tracking-tight leading-none ${
                                    isOutOfStock
                                      ? "text-slate-400 dark:text-slate-500"
                                      : "text-emerald-600 dark:text-emerald-400"
                                  }`}
                                >
                                  {formatCents(pvpCents)}
                                </span>
                                {hasTax && (
                                  <span className="text-xs font-medium text-slate-400 dark:text-slate-500 whitespace-nowrap">
                                    {p.taxRateBp > 0
                                      ? `IVA ${Number((p.taxRateBp / 100).toFixed(2))}%`
                                      : "Imp. incl."}
                                  </span>
                                )}
                              </div>

                              <div className="shrink-0">
                                {p.isService || !p.controlsStock ? (
                                  <span className="inline-flex items-center text-xs font-semibold px-2.5 py-0.5 rounded-full bg-purple-50 dark:bg-purple-950/60 text-purple-700 dark:text-purple-300 border border-purple-200 dark:border-purple-800/60">
                                    Servicio
                                  </span>
                                ) : isOutOfStock ? (
                                  <span className="inline-flex items-center text-xs font-extrabold px-2.5 py-0.5 rounded-full bg-rose-50 dark:bg-rose-950/80 text-rose-600 dark:text-rose-300 border border-rose-200 dark:border-rose-800/70 uppercase tracking-wider">
                                    Agotado
                                  </span>
                                ) : isLowStock ? (
                                  <span className="inline-flex items-center gap-1 text-xs font-mono font-bold px-2.5 py-0.5 rounded-full bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-300 border border-amber-300 dark:border-amber-700/60">
                                    <span aria-hidden="true">⚠</span>
                                    <span>
                                      {p.stock} {p.unit}
                                    </span>
                                  </span>
                                ) : (
                                  <span className="inline-flex items-center gap-1 text-xs font-mono font-bold px-2.5 py-0.5 rounded-full bg-emerald-50 dark:bg-emerald-950/60 text-emerald-700 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800/60">
                                    <span className="w-1.5 h-1.5 rounded-full bg-emerald-500 dark:bg-emerald-400 shrink-0" />
                                    <span>
                                      {p.stock} {p.unit}
                                    </span>
                                  </span>
                                )}
                              </div>
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>

                  {hasMore && <div ref={sentinelRef} className="h-4 w-full" />}

                  {loadingMore && (
                    <div className="py-4 text-center text-xs text-sky-600 dark:text-sky-400 font-semibold flex items-center justify-center gap-2">
                      <span className="inline-block animate-spin">🔄</span>
                      Cargando más productos...
                    </div>
                  )}

                  {!hasMore && products.length >= 30 && (
                    <div className="py-3 text-center text-xs text-slate-400 dark:text-slate-500 font-medium">
                      Has llegado al final de los {totalCount} resultados
                    </div>
                  )}
                </>
              ) : (
                <>
                  {/* VISTA EN MODO TABLA / FILAS */}
                  <table className="w-full text-left border-collapse text-sm">
                    <thead>
                      <tr className="border-b border-slate-200 dark:border-slate-800 text-xs uppercase tracking-wider text-slate-400 dark:text-slate-500 font-bold bg-white dark:bg-slate-900 sticky top-0 z-10">
                        <th className="py-2.5 px-4 w-14 text-center">Tipo</th>
                        <th className="py-2.5 px-4 w-36">SKU / Código</th>
                        <th className="py-2.5 px-4">Descripción</th>
                        <th className="py-2.5 px-4 w-40">Etiquetas</th>
                        <th className="py-2.5 px-4 w-36">Categoría</th>
                        <th className="py-2.5 px-4 text-right w-32">Precio Venta</th>
                        <th className="py-2.5 px-4 text-right w-28">Existencia</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-100 dark:divide-slate-800/60">
                      {products.map((p, idx) => {
                        const isSelected = idx === selectedIndex;
                        const itemTags = parseTags(p.tags, dbTags);
                        const isLowStock = p.controlsStock && p.stock <= p.minStock;
                        const kind = p.isBundle ? "bundle" : p.isService ? "service" : "product";
                        const hasRealImage = Boolean(p.imageLocalPath?.trim() || p.imageUrl?.trim());
                        const imgSrc = hasRealImage
                          ? resolveProductImageSrc(p.imageLocalPath, p.imageUrl, kind)
                          : null;
                        const pvpCents = calcProductPvpCents(p.priceCents, p.taxRateBp, p.taxFixedCents);
                        const hasTax = p.taxRateBp > 0 || (p.taxFixedCents ?? 0) > 0;

                        return (
                          <tr
                            key={`${p.id}-${idx}`}
                            id={`search-row-${idx}`}
                            onClick={() => handleSelectProduct(p)}
                            className={`cursor-pointer transition-colors ${
                              isSelected
                                ? "bg-sky-100/80 dark:bg-sky-950/40 text-slate-950 dark:text-white border-l-4 border-l-sky-600 font-semibold"
                                : "hover:bg-slate-100/80 dark:hover:bg-slate-800/40 text-slate-700 dark:text-slate-300"
                            }`}
                          >
                            <td className="py-2.5 px-4 text-center">
                              {imgSrc ? (
                                <div className="w-9 h-9 rounded-xl bg-slate-100 dark:bg-slate-800 border border-slate-200 dark:border-slate-700 overflow-hidden mx-auto flex items-center justify-center shadow-2xs">
                                  <img
                                    src={imgSrc}
                                    alt={p.name}
                                    className="w-full h-full object-contain p-1"
                                    onError={(e) => {
                                      (e.currentTarget as HTMLImageElement).src = getDefaultProductImage(kind);
                                    }}
                                  />
                                </div>
                              ) : (
                                <div className="w-8 h-8 rounded-xl bg-slate-100 dark:bg-slate-800 border border-slate-200 dark:border-slate-700 flex items-center justify-center text-xs mx-auto">
                                  {p.isBundle ? "🎁" : p.isService ? "🛠️" : "📦"}
                                </div>
                              )}
                            </td>

                            <td className="py-2.5 px-4 font-mono font-bold">
                              <span
                                className={
                                  p.isService
                                    ? "text-slate-600 dark:text-slate-400"
                                    : "text-sky-600 dark:text-sky-400"
                                }
                              >
                                {p.barcode || p.sku}
                              </span>
                            </td>

                            <td className="py-2.5 px-4">
                              <div className="font-bold text-slate-900 dark:text-white text-sm">
                                {p.name}
                              </div>
                              <div className="text-xs text-slate-400 dark:text-slate-500 font-normal">
                                {p.unit ? `Unidad: ${p.unit}` : ""}{" "}
                                {p.isBundle ? "• Producto Compuesto" : ""}
                              </div>
                            </td>

                            <td className="py-2.5 px-4">
                              {itemTags.length > 0 ? (
                                <div className="flex flex-wrap gap-1.5">
                                  {itemTags.map((tag) => {
                                    const tagColor =
                                      tagColorMap.get(tag.toLowerCase().trim()) || "#3b82f6";
                                    return (
                                      <span
                                        key={tag}
                                        style={{
                                          backgroundColor: `${tagColor}18`,
                                          borderColor: `${tagColor}40`,
                                          color: tagColor,
                                        }}
                                        className="text-xs font-mono font-bold px-2 py-0.5 rounded-md border"
                                      >
                                        #{tag}
                                      </span>
                                    );
                                  })}
                                </div>
                              ) : (
                                <span className="text-slate-300 dark:text-slate-600 font-mono">—</span>
                              )}
                            </td>

                            <td className="py-2.5 px-4 text-slate-600 dark:text-slate-400 font-medium text-xs">
                              {p.categoryName ? (
                                (() => {
                                  const parent = categoryParentNameMap.get(
                                    p.categoryName.toLowerCase().trim()
                                  );
                                  return parent ? (
                                    <div className="leading-tight">
                                      <div className="text-xs text-slate-400 dark:text-slate-500 truncate max-w-[160px]">
                                        {parent} ›
                                      </div>
                                      <div className="font-bold text-slate-800 dark:text-slate-200 truncate max-w-[160px]">
                                        {p.categoryName}
                                      </div>
                                    </div>
                                  ) : (
                                    <span>{p.categoryName}</span>
                                  );
                                })()
                              ) : (
                                "General"
                              )}
                            </td>

                            <td className="py-2.5 px-4 text-right font-mono">
                              <div className="font-black text-sm text-emerald-600 dark:text-emerald-400">
                                {formatCents(pvpCents)}
                              </div>
                              {hasTax && (
                                <div className="text-xs font-normal text-slate-400 dark:text-slate-500">
                                  Base {formatCents(p.priceCents)}
                                  {p.taxRateBp > 0
                                    ? ` · IVA ${Number((p.taxRateBp / 100).toFixed(2))}%`
                                    : ""}
                                </div>
                              )}
                            </td>

                            <td className="py-2.5 px-4 text-right font-mono font-bold text-xs">
                              {p.isService || !p.controlsStock ? (
                                <span className="text-slate-400 dark:text-slate-500 font-sans italic text-xs">
                                  Servicio
                                </span>
                              ) : p.stock <= 0 ? (
                                <span className="inline-flex items-center gap-1 text-xs font-sans font-bold text-rose-700 dark:text-rose-300 bg-rose-50 dark:bg-rose-950/80 px-2 py-0.5 rounded-md border border-rose-200 dark:border-rose-900/50 uppercase tracking-wide">
                                  <span>Agotado</span>
                                </span>
                              ) : (
                                <span
                                  className={
                                    isLowStock
                                      ? "text-amber-600 dark:text-amber-400 font-black"
                                      : "text-emerald-700 dark:text-emerald-400"
                                  }
                                >
                                  {p.stock} {p.unit}
                                </span>
                              )}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>

                  {hasMore && <div ref={sentinelRef} className="h-4 w-full" />}

                  {loadingMore && (
                    <div className="py-3.5 text-center text-xs text-sky-600 dark:text-sky-400 bg-sky-50/50 dark:bg-sky-950/30 font-semibold flex items-center justify-center gap-2">
                      <span className="inline-block animate-spin">🔄</span>
                      Cargando más productos...
                    </div>
                  )}

                  {!hasMore && products.length >= 30 && (
                    <div className="py-2.5 text-center text-xs text-slate-400 dark:text-slate-500 bg-slate-50/50 dark:bg-slate-900/40 font-medium">
                      Has llegado al final de los {totalCount} resultados
                    </div>
                  )}
                </>
              )}
            </div>
          </div>
        </div>

        {/* ====================================================================
            3. FOOTER COMPACTO DE ATAJOS Y CIERRE
            ==================================================================== */}
        <footer className="shrink-0 bg-slate-50 dark:bg-slate-950 px-5 py-2.5 border-t border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3 text-xs text-slate-500 dark:text-slate-400">
          <div className="flex items-center gap-3 flex-wrap">
            <span className="flex items-center gap-1.5">
              <kbd className="px-1.5 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                {viewMode === "cards" ? "↑ ↓ ← →" : "↑ ↓"}
              </kbd>
              <span>Navegar</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-emerald-50 dark:bg-emerald-950 border border-emerald-300 dark:border-emerald-700 text-emerald-700 dark:text-emerald-300 rounded text-xs font-mono font-bold shadow-2xs">
                Enter
              </kbd>
              <span className="text-emerald-700 dark:text-emerald-300 font-semibold">
                Agregar
              </span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                F2
              </kbd>
              <span>Panel Categorías</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Tab
              </kbd>
              <span>Tipo</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Espacio
              </kbd>
              <span>{viewMode === "cards" ? "Tabla" : "Tarjetas"}</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-1.5 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Alt+1..9
              </kbd>
              <span>Favoritos</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-1.5 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Alt+A
              </kbd>
              <span>Agotados</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-xs font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Esc
              </kbd>
              <span>{hasActiveFilters ? "Limpiar" : "Salir"}</span>
            </span>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="px-4 py-1.5 rounded-xl border border-slate-300 dark:border-slate-700 hover:bg-slate-200 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-300 font-bold transition-colors cursor-pointer text-sm"
          >
            Cerrar
          </button>
        </footer>
      </div>
    </div>
  );
}
