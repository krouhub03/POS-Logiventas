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

  // Mostrar siempre imágenes de productos
  const showProductImages = true;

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

  // Desplegables y estado de navegación 100% por teclado en Categorías / Subcategorías
  const [isCategoryDropdownOpen, setIsCategoryDropdownOpen] = useState(false);
  const [catNavColumn, setCatNavColumn] = useState<"root" | "sub">("root");
  const [catRootIdx, setCatRootIdx] = useState(0);
  const [catSubIdx, setCatSubIdx] = useState(0);
  const [isTagDropdownOpen, setIsTagDropdownOpen] = useState(false);

  const inputRef = useRef<HTMLInputElement>(null);
  const tableContainerRef = useRef<HTMLDivElement>(null);
  const sentinelRef = useRef<HTMLDivElement>(null);
  const categoryMenuRef = useRef<HTMLDivElement>(null);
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
          limit: 30,
          offset,
        });

        // Validar que la respuesta corresponda a la última petición realizada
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
    [isOpen, debouncedSearch, typeFilter, selectedCategory, selectedTag]
  );

  loadPageRef.current = loadPage;

  // Cargar siguiente lote de ítems
  const loadNextPage = useCallback(() => {
    if (hasMore && !loading && !loadingMore) {
      loadPage(products.length, false);
    }
  }, [hasMore, loading, loadingMore, products.length, loadPage]);

  // Observador de intersección para scroll infinito fluido y automático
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
  }, [isOpen, debouncedSearch, typeFilter, selectedCategory, selectedTag, loadPage]);

  // Recargar categorías y etiquetas maestras de forma dinámica desde SQLite
  const reloadTaxonomy = useCallback(async () => {
    try {
      const [tags, catsDetailed] = await Promise.all([
        api.tags.list().catch(() => [] as ProductTag[]),
        api.categories.listDetailed().catch(() => [] as CategoryDetailed[]),
      ]);
      setDbTags(tags);
      const activeCats = catsDetailed.filter((c) => c.active);
      setCategoriesDetailed(activeCats);

      // Filtrar estrictamente los filtros frecuentes para que SOLO permanezcan categorías/etiquetas vigentes en BD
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

  // Cargar tags y categorías al abrir el modal
  useEffect(() => {
    if (isOpen) {
      setSearch("");
      setDebouncedSearch("");
      setSelectedIndex(0);
      setTypeFilter("all");
      setSelectedCategory(null);
      setSelectedTag(null);
      setIsCategoryDropdownOpen(false);
      setIsTagDropdownOpen(false);

      reloadTaxonomy().finally(() => {
        setTimeout(() => inputRef.current?.focus(), 50);
      });
    }
  }, [isOpen, reloadTaxonomy]);

  // Escuchar cambios dinámicos de categorías/etiquetas locales o sincronizados desde el ERP
  // Usa refs + bandera `disposed` para no fugar listeners asíncronos ni perder el filtro/búsqueda activos.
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

  // Cerrar menús desplegables al hacer clic fuera
  useEffect(() => {
    function handleClickOutside(e: MouseEvent) {
      const target = e.target as Node;
      if (categoryMenuRef.current && !categoryMenuRef.current.contains(target)) {
        setIsCategoryDropdownOpen(false);
      }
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

  // Estructura jerárquica de Categorías (Nivel 1) y Subcategorías (Nivel 2)
  const rootCategories = useMemo(() => {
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
    return roots.map((r) => {
      const subs = (subsByParent.get(r.id) ?? []).sort((a, b) => a.name.localeCompare(b.name, "es"));
      const totalProducts = r.productCount + subs.reduce((acc, s) => acc + s.productCount, 0);
      return { ...r, subs, totalProducts };
    });
  }, [categoriesDetailed]);

  const categoryParentNameMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const c of categoriesDetailed) {
      if (c.parentName) {
        map.set(c.name.toLowerCase().trim(), c.parentName);
      }
    }
    return map;
  }, [categoriesDetailed]);

  const activeRootCategory = rootCategories[catRootIdx] ?? null;

  const openCategoryMenu = useCallback(() => {
    setIsTagDropdownOpen(false);
    setIsCategoryDropdownOpen(true);
    setCatNavColumn("root");
    if (selectedCategory && rootCategories.length > 0) {
      const lowerSel = selectedCategory.toLowerCase();
      const rootMatchIdx = rootCategories.findIndex(
        (r) =>
          r.name.toLowerCase() === lowerSel ||
          r.subs.some((s) => s.name.toLowerCase() === lowerSel)
      );
      if (rootMatchIdx >= 0) {
        setCatRootIdx(rootMatchIdx);
        const subIdx = rootCategories[rootMatchIdx].subs.findIndex(
          (s) => s.name.toLowerCase() === lowerSel
        );
        if (subIdx >= 0) {
          setCatNavColumn("sub");
          setCatSubIdx(subIdx + 1);
          return;
        }
      }
    }
    setCatSubIdx(0);
  }, [selectedCategory, rootCategories]);

  useEffect(() => {
    if (!isCategoryDropdownOpen) return;
    const id = catNavColumn === "root" ? `cat-root-${catRootIdx}` : `cat-sub-${catSubIdx}`;
    document.getElementById(id)?.scrollIntoView({ block: "nearest" });
  }, [isCategoryDropdownOpen, catNavColumn, catRootIdx, catSubIdx]);

  // Cargar facetas de etiquetas contextuales según la categoría, tipo y búsqueda activos
  // (solo muestra las etiquetas presentes en los productos disponibles en el contexto actual)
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
        // Si la etiqueta activa ya no existe en la categoría/contexto actual, limpiarla automáticamente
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

  // Etiquetas dinámicas combinadas para el desplegable:
  // incluye las contextuales (con productos en el filtro) + etiquetas maestras recién creadas
  const dropdownTagFacets = useMemo<ContextualTagFacet[]>(() => {
    const merged: ContextualTagFacet[] = [...contextualTags];
    const seen = new Set(contextualTags.map((f) => f.name.toLowerCase().trim()));
    if (!selectedCategory) {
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
  }, [contextualTags, dbTags, selectedCategory]);

  // Conteo de productos por tipo
  const counts = useMemo(() => {
    return {
      all: typeFilter === "all" ? totalCount : productsCount + servicesCount + bundlesCount,
      products: productsCount,
      services: servicesCount,
      bundles: bundlesCount,
    };
  }, [typeFilter, totalCount, productsCount, servicesCount, bundlesCount]);

  // Mantener scroll visible en la fila activa
  useEffect(() => {
    const el = document.getElementById(`search-row-${selectedIndex}`);
    if (el) {
      el.scrollIntoView({ block: "nearest" });
    }
  }, [selectedIndex]);

  // Alternar fijación de un filtro anclado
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

  // Alternar filtro de frecuente
  const handleTogglePinned = (f: PinnedFilter) => {
    if (f.type === "category") {
      setSelectedCategory((prev) => (prev === f.value ? null : f.value));
    } else {
      setSelectedTag((prev) => (prev === f.value ? null : f.value));
    }
    inputRef.current?.focus();
  };

  // Limpiar todos los filtros
  const handleClearFilters = () => {
    setSearch("");
    setDebouncedSearch("");
    setTypeFilter("all");
    setSelectedCategory(null);
    setSelectedTag(null);
    inputRef.current?.focus();
  };

  const hasActiveFilters = Boolean(
    search || typeFilter !== "all" || selectedCategory || selectedTag
  );

  // Manejo de selección con validación de existencias
  const handleSelectProduct = (p: Product) => {
    onSelect(p);
    if (p.isService || p.stock > 0) {
      onClose();
    }
  };

  // Atajos de teclado globales (F2 abre categorías; Escape y Enter respetan el panel de categorías abierto)
  useEffect(() => {
    if (!isOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "F2") {
        e.preventDefault();
        e.stopPropagation();
        if (isCategoryDropdownOpen) {
          setIsCategoryDropdownOpen(false);
          inputRef.current?.focus();
        } else {
          openCategoryMenu();
        }
        return;
      }

      // Navegación 100% por teclado dentro del panel de Categorías / Subcategorías
      if (isCategoryDropdownOpen) {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          setIsCategoryDropdownOpen(false);
          inputRef.current?.focus();
          return;
        }
        if (rootCategories.length === 0) return;

        if (e.key === "ArrowDown") {
          e.preventDefault();
          e.stopPropagation();
          if (catNavColumn === "root") {
            setCatRootIdx((prev) => (prev + 1) % rootCategories.length);
            setCatSubIdx(0);
          } else {
            const subTotal = (activeRootCategory?.subs.length ?? 0) + 1;
            setCatSubIdx((prev) => (prev + 1) % subTotal);
          }
          return;
        }
        if (e.key === "ArrowUp") {
          e.preventDefault();
          e.stopPropagation();
          if (catNavColumn === "root") {
            setCatRootIdx((prev) => (prev - 1 + rootCategories.length) % rootCategories.length);
            setCatSubIdx(0);
          } else {
            const subTotal = (activeRootCategory?.subs.length ?? 0) + 1;
            setCatSubIdx((prev) => (prev - 1 + subTotal) % subTotal);
          }
          return;
        }
        if (e.key === "ArrowRight") {
          if (catNavColumn === "root" && activeRootCategory && activeRootCategory.subs.length > 0) {
            e.preventDefault();
            e.stopPropagation();
            setCatNavColumn("sub");
            setCatSubIdx(0);
          }
          return;
        }
        if (e.key === "ArrowLeft") {
          if (catNavColumn === "sub") {
            e.preventDefault();
            e.stopPropagation();
            setCatNavColumn("root");
          }
          return;
        }
        if (e.key === "Enter") {
          e.preventDefault();
          e.stopPropagation();
          if (activeRootCategory) {
            const targetName =
              catNavColumn === "sub" && catSubIdx > 0
                ? activeRootCategory.subs[catSubIdx - 1]?.name ?? activeRootCategory.name
                : activeRootCategory.name;
            setSelectedCategory((prev) =>
              prev?.toLowerCase() === targetName.toLowerCase() ? null : targetName
            );
            setIsCategoryDropdownOpen(false);
            inputRef.current?.focus();
          }
          return;
        }
        if (e.key.toLowerCase() === "p" && !e.ctrlKey && !e.metaKey && !e.altKey) {
          if (activeRootCategory) {
            e.preventDefault();
            e.stopPropagation();
            const targetName =
              catNavColumn === "sub" && catSubIdx > 0
                ? activeRootCategory.subs[catSubIdx - 1]?.name ?? activeRootCategory.name
                : activeRootCategory.name;
            togglePinFilter("category", targetName);
          }
          return;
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
        if (hasActiveFilters) {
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
    isCategoryDropdownOpen,
    isTagDropdownOpen,
    catNavColumn,
    catRootIdx,
    catSubIdx,
    rootCategories,
    activeRootCategory,
    hasActiveFilters,
    products,
    selectedIndex,
    search,
    onClose,
    openCategoryMenu,
    handleToggleViewMode,
  ]);

  // Manejo de atajos de teclado
  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (isCategoryDropdownOpen) return;
    if (viewMode === "cards") {
      if (e.key === "ArrowRight") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          const next = Math.min(prev + 1, products.length - 1);
          if (next >= products.length - 8) {
            loadNextPage();
          }
          return next;
        });
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(prev - 1, 0));
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          const next = Math.min(prev + 4, products.length - 1);
          if (next >= products.length - 8) {
            loadNextPage();
          }
          return next;
        });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(prev - 4, 0));
      }
    } else {
      // Navegación en modo tabla (1 dimensión vertical)
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((prev) => {
          const next = Math.min(prev + 1, products.length - 1);
          if (next >= products.length - 6) {
            loadNextPage();
          }
          return next;
        });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(prev - 1, 0));
      }
    }

    if (e.key === "Enter") {
      e.preventDefault();
      if (products[selectedIndex]) {
        handleSelectProduct(products[selectedIndex]);
      }
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (hasActiveFilters) {
        handleClearFilters();
      } else {
        onClose();
      }
    } else if (e.key === "Tab") {
      e.preventDefault();
      setTypeFilter((prev) =>
        prev === "all" ? "products" : prev === "products" ? "services" : prev === "services" ? "bundles" : "all"
      );
    } else if (e.altKey && e.key >= "1" && e.key <= "9") {
      const idx = parseInt(e.key, 10) - 1;
      if (pinnedFilters[idx]) {
        e.preventDefault();
        handleTogglePinned(pinnedFilters[idx]);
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

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 dark:bg-black/80 backdrop-blur-sm flex items-center justify-center p-4 transition-colors"
      onKeyDown={handleKeyDown}
    >
      <div className="bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 w-full max-w-5xl max-h-[90vh] rounded-3xl shadow-2xl flex flex-col overflow-hidden animate-in fade-in zoom-in-95 duration-150 transition-colors">
        {/* ====================================================================
            1. HEADER MODAL
            ==================================================================== */}
        <header className="px-6 py-3.5 bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between">
          <div className="flex items-center gap-3">
            <span className="bg-sky-100 dark:bg-sky-950/80 text-sky-700 dark:text-sky-300 border border-sky-300 dark:border-sky-800 text-xs px-2.5 py-0.5 rounded-lg font-mono font-black shadow-xs">
              F10
            </span>
            <h2 className="text-base font-extrabold text-slate-900 dark:text-white flex items-center gap-2">
              <span>Búsqueda de Productos</span>
              <span className="text-xs px-2.5 py-0.5 rounded-full bg-slate-100 dark:bg-slate-800 text-slate-500 dark:text-slate-400 font-medium font-sans">
                {counts.all} ítems registrados
              </span>
            </h2>
          </div>

          <div className="flex items-center gap-2.5">
            {/* Selector de modo de vista: Tarjetas POS vs Tabla de filas */}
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

            <div className="flex items-center gap-1.5 text-xs text-slate-400 dark:text-slate-500 font-semibold">
              <span>Atajo:</span>
              <kbd className="px-2 py-0.5 bg-slate-100 dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded-md font-mono text-[11px] font-bold text-slate-700 dark:text-slate-300 shadow-xs">
                Esc
              </kbd>
            </div>
            <button
              type="button"
              onClick={onClose}
              className="w-7 h-7 rounded-full flex items-center justify-center text-slate-400 hover:text-slate-700 dark:hover:text-white hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors text-sm font-bold cursor-pointer"
            >
              ✕
            </button>
          </div>
        </header>

        {/* ====================================================================
            2. INPUT DE BÚSQUEDA
            ==================================================================== */}
        <div className="p-4 bg-white dark:bg-slate-900 border-b border-slate-100 dark:border-slate-800/80">
          <div className="relative flex items-center">
            <span className="absolute left-4 text-sky-500 text-lg pointer-events-none">
              🔍
            </span>
            <input
              ref={inputRef}
              type="text"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              className="w-full bg-white dark:bg-slate-950 border-2 border-sky-400 dark:border-sky-500/80 rounded-2xl pl-11 pr-24 py-2.5 text-slate-900 dark:text-white font-medium text-sm focus:outline-none focus:ring-4 focus:ring-sky-500/20 shadow-xs placeholder:text-slate-400 dark:placeholder:text-slate-500 transition-all"
              placeholder="Escribe nombre, SKU, código de barras o etiqueta... (Usa ↑ ↓ para navegar)"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <div className="absolute right-3.5 flex items-center gap-2">
              {search && (
                <button
                  type="button"
                  onClick={() => setSearch("")}
                  className="text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 text-xs font-bold p-1 cursor-pointer"
                  title="Limpiar texto"
                >
                  ✕
                </button>
              )}
              <kbd className="px-2 py-0.5 bg-slate-100 dark:bg-slate-800 text-slate-400 dark:text-slate-500 border border-slate-200 dark:border-slate-700 rounded-md text-[10px] font-mono font-bold tracking-wider">
                Ctrl+K
              </kbd>
            </div>
          </div>
        </div>

        {/* ====================================================================
            3. BARRA DE FILTROS SUPERIOR (TIPO + CATEGORÍAS + ETIQUETAS)
            ==================================================================== */}
        <div className="px-4 py-2.5 bg-slate-50/80 dark:bg-slate-950/60 border-b border-slate-200 dark:border-slate-800/80 flex flex-wrap items-center justify-between gap-3 text-xs">
          {/* Selector de Tipo (Segmentado) */}
          <div className="flex items-center gap-1 bg-slate-200/70 dark:bg-slate-800/70 p-1 rounded-xl">
            <button
              type="button"
              onClick={() => {
                setTypeFilter("all");
                inputRef.current?.focus();
              }}
              className={`px-3 py-1.5 rounded-lg font-bold transition-all cursor-pointer ${
                typeFilter === "all"
                  ? "bg-white dark:bg-slate-900 text-slate-900 dark:text-white shadow-xs"
                  : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
              }`}
            >
              Todos ({counts.all})
            </button>
            <button
              type="button"
              onClick={() => {
                setTypeFilter("products");
                inputRef.current?.focus();
              }}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-bold transition-all cursor-pointer ${
                typeFilter === "products"
                  ? "bg-white dark:bg-slate-900 text-indigo-600 dark:text-indigo-400 shadow-xs"
                  : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
              }`}
            >
              <span>📦</span>
              <span>Productos ({counts.products})</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setTypeFilter("services");
                inputRef.current?.focus();
              }}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-bold transition-all cursor-pointer ${
                typeFilter === "services"
                  ? "bg-white dark:bg-slate-900 text-purple-600 dark:text-purple-400 shadow-xs"
                  : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
              }`}
            >
              <span>🛠️</span>
              <span>Servicios ({counts.services})</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setTypeFilter("bundles");
                inputRef.current?.focus();
              }}
              className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-bold transition-all cursor-pointer ${
                typeFilter === "bundles"
                  ? "bg-white dark:bg-slate-900 text-amber-600 dark:text-amber-400 shadow-xs"
                  : "text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white"
              }`}
            >
              <span>🎁</span>
              <span>Productos Compuestos ({counts.bundles})</span>
            </button>
          </div>

          {/* Botones de Categoría, Etiqueta y Limpiar */}
          <div className="flex items-center gap-2">
            {/* Desplegable jerárquico de Categorías y Subcategorías (100% navegable por teclado con F2) */}
            <div className="relative" ref={categoryMenuRef}>
              <button
                type="button"
                onClick={() => {
                  if (isCategoryDropdownOpen) {
                    setIsCategoryDropdownOpen(false);
                    inputRef.current?.focus();
                  } else {
                    openCategoryMenu();
                  }
                }}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl border text-xs font-bold transition-all shadow-xs cursor-pointer ${
                  selectedCategory
                    ? "bg-amber-50 dark:bg-amber-950/70 border-amber-300 dark:border-amber-700 text-amber-800 dark:text-amber-300"
                    : isCategoryDropdownOpen
                    ? "bg-sky-50 dark:bg-sky-950/70 border-sky-400 dark:border-sky-600 text-sky-800 dark:text-sky-200"
                    : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800"
                }`}
              >
                <kbd className="px-1 py-0.2 bg-slate-100 dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[9px] font-mono text-slate-500">
                  F2
                </kbd>
                <span>{selectedCategory ? `📁 ${selectedCategory}` : "+ Categoría"}</span>
                <span className="text-[9px] text-slate-400">▼</span>
              </button>

              {isCategoryDropdownOpen && (
                <div className="absolute right-0 top-full mt-1.5 w-[520px] max-w-[90vw] bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 rounded-2xl shadow-2xl z-40 overflow-hidden animate-in fade-in zoom-in-95">
                  {rootCategories.length === 0 ? (
                    <div className="text-slate-400 text-xs italic p-6 text-center">
                      Sin categorías registradas
                    </div>
                  ) : (
                    <>
                      <div className="grid grid-cols-12 divide-x divide-slate-100 dark:divide-slate-800">
                        {/* Columna Izquierda: Categorías Principales */}
                        <div className="col-span-5 p-2 bg-slate-50/40 dark:bg-slate-950/40">
                          <div className="text-[10px] font-extrabold text-slate-400 uppercase tracking-wider px-2 py-1 mb-1 flex items-center justify-between">
                            <span>Categorías</span>
                            <span className="text-[9px] font-mono">{rootCategories.length}</span>
                          </div>
                          <div className="max-h-72 overflow-y-auto space-y-0.5 pr-0.5">
                            {rootCategories.map((root, idx) => {
                              const isHighlighted = idx === catRootIdx;
                              const isFocusedCol = catNavColumn === "root" && isHighlighted;
                              const isSelected =
                                selectedCategory?.toLowerCase() === root.name.toLowerCase();
                              const isPinned = pinnedFilters.some(
                                (f) =>
                                  f.type === "category" &&
                                  f.value.toLowerCase() === root.name.toLowerCase()
                              );
                              return (
                                <div
                                  key={root.id}
                                  id={`cat-root-${idx}`}
                                  onMouseEnter={() => {
                                    setCatRootIdx(idx);
                                    setCatSubIdx(0);
                                  }}
                                  className={`flex items-center justify-between gap-1 px-2 py-1.5 rounded-xl text-xs cursor-pointer transition-colors ${
                                    isFocusedCol
                                      ? "bg-sky-100 dark:bg-sky-900/60 text-sky-950 dark:text-white font-bold ring-1 ring-sky-400/70"
                                      : isHighlighted
                                      ? "bg-slate-100 dark:bg-slate-800 text-slate-900 dark:text-white font-bold"
                                      : isSelected
                                      ? "bg-amber-50 dark:bg-amber-950/60 text-amber-900 dark:text-amber-200 font-bold"
                                      : "text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-slate-800/60 font-medium"
                                  }`}
                                >
                                  <span
                                    className="flex-1 truncate flex items-center gap-1.5"
                                    onClick={() => {
                                      setSelectedCategory(isSelected ? null : root.name);
                                      setIsCategoryDropdownOpen(false);
                                      inputRef.current?.focus();
                                    }}
                                  >
                                    <span>📁</span>
                                    <span className="truncate">{root.name}</span>
                                  </span>
                                  <div className="flex items-center gap-0.5 shrink-0">
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        togglePinFilter("category", root.name);
                                      }}
                                      className={`p-0.5 rounded text-[11px] cursor-pointer ${
                                        isPinned
                                          ? "text-rose-500"
                                          : "text-slate-300 hover:text-rose-500"
                                      }`}
                                      title={isPinned ? "Desanclar" : "Fijar en frecuentes (tecla P)"}
                                    >
                                      📌
                                    </button>
                                    {root.subs.length > 0 && (
                                      <span className="text-[11px] text-slate-400 pl-0.5">›</span>
                                    )}
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        </div>

                        {/* Columna Derecha: Subcategorías de la Categoría activa */}
                        <div className="col-span-7 p-2 bg-white dark:bg-slate-900">
                          <div className="text-[10px] font-extrabold text-slate-400 uppercase tracking-wider px-2 py-1 mb-1 truncate">
                            {activeRootCategory
                              ? `Subcategorías · ${activeRootCategory.name}`
                              : "Subcategorías"}
                          </div>
                          {activeRootCategory && (
                            <div className="max-h-72 overflow-y-auto space-y-0.5 pr-0.5">
                              {/* Opción 0: Ver todo en la categoría principal */}
                              <div
                                id="cat-sub-0"
                                onMouseEnter={() => {
                                  setCatNavColumn("sub");
                                  setCatSubIdx(0);
                                }}
                                onClick={() => {
                                  const isSel =
                                    selectedCategory?.toLowerCase() ===
                                    activeRootCategory.name.toLowerCase();
                                  setSelectedCategory(isSel ? null : activeRootCategory.name);
                                  setIsCategoryDropdownOpen(false);
                                  inputRef.current?.focus();
                                }}
                                className={`flex items-center justify-between px-2.5 py-2 rounded-xl text-xs font-bold cursor-pointer transition-colors mb-1 ${
                                  catNavColumn === "sub" && catSubIdx === 0
                                    ? "bg-emerald-100 dark:bg-emerald-900/60 text-emerald-900 dark:text-emerald-100 ring-1 ring-emerald-400"
                                    : "bg-emerald-50/70 dark:bg-emerald-950/40 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100/80"
                                }`}
                              >
                                <span className="truncate">
                                  Ver todo en {activeRootCategory.name}
                                </span>
                                <span className="font-mono text-[11px] opacity-80 shrink-0 ml-2">
                                  ({activeRootCategory.totalProducts})
                                </span>
                              </div>

                              {activeRootCategory.subs.length === 0 ? (
                                <div className="text-slate-400 text-[11px] italic px-2.5 py-4 text-center">
                                  Sin subcategorías · Presiona Enter para filtrar esta categoría
                                </div>
                              ) : (
                                activeRootCategory.subs.map((sub, sIdx) => {
                                  const navIdx = sIdx + 1;
                                  const isFocusedSub = catNavColumn === "sub" && catSubIdx === navIdx;
                                  const isSelected =
                                    selectedCategory?.toLowerCase() === sub.name.toLowerCase();
                                  const isPinned = pinnedFilters.some(
                                    (f) =>
                                      f.type === "category" &&
                                      f.value.toLowerCase() === sub.name.toLowerCase()
                                  );
                                  return (
                                    <div
                                      key={sub.id}
                                      id={`cat-sub-${navIdx}`}
                                      onMouseEnter={() => {
                                        setCatNavColumn("sub");
                                        setCatSubIdx(navIdx);
                                      }}
                                      className={`flex items-center justify-between gap-1 px-2.5 py-1.5 rounded-xl text-xs cursor-pointer transition-colors ${
                                        isFocusedSub
                                          ? "bg-sky-100 dark:bg-sky-900/60 text-sky-950 dark:text-white font-bold ring-1 ring-sky-400/70"
                                          : isSelected
                                          ? "bg-amber-50 dark:bg-amber-950/60 text-amber-900 dark:text-amber-200 font-bold"
                                          : "text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800/60 font-medium"
                                      }`}
                                    >
                                      <span
                                        className="flex-1 truncate flex items-center gap-1.5"
                                        onClick={() => {
                                          setSelectedCategory(isSelected ? null : sub.name);
                                          setIsCategoryDropdownOpen(false);
                                          inputRef.current?.focus();
                                        }}
                                      >
                                        <span className="text-slate-400">↳</span>
                                        <span className="truncate">{sub.name}</span>
                                        <span className="text-[10px] text-slate-400 font-mono">
                                          ({sub.productCount})
                                        </span>
                                      </span>
                                      <button
                                        type="button"
                                        onClick={(e) => {
                                          e.stopPropagation();
                                          togglePinFilter("category", sub.name);
                                        }}
                                        className={`p-0.5 rounded text-[11px] cursor-pointer ${
                                          isPinned
                                            ? "text-rose-500"
                                            : "text-slate-300 hover:text-rose-500"
                                        }`}
                                        title={isPinned ? "Desanclar" : "Fijar en frecuentes (tecla P)"}
                                      >
                                        📌
                                      </button>
                                    </div>
                                  );
                                })
                              )}
                            </div>
                          )}
                        </div>
                      </div>

                      {/* Barra de atajos de teclado dentro del panel */}
                      <div className="px-3 py-2 bg-slate-50 dark:bg-slate-950 border-t border-slate-100 dark:border-slate-800 flex flex-wrap items-center gap-x-3 gap-y-1 text-[10px] text-slate-500 dark:text-slate-400 font-semibold">
                        <span>
                          <kbd className="px-1 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded font-mono">↑↓</kbd> Mover
                        </span>
                        <span>
                          <kbd className="px-1 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded font-mono">→</kbd> Subcategorías
                        </span>
                        <span>
                          <kbd className="px-1 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded font-mono">←</kbd> Categorías
                        </span>
                        <span>
                          <kbd className="px-1 py-0.5 bg-emerald-50 dark:bg-emerald-950 border border-emerald-300 dark:border-emerald-700 text-emerald-700 dark:text-emerald-300 rounded font-mono">Enter</kbd> Filtrar
                        </span>
                        <span>
                          <kbd className="px-1 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded font-mono">P</kbd> Fijar
                        </span>
                        <span>
                          <kbd className="px-1 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded font-mono">Esc</kbd> Cerrar
                        </span>
                      </div>
                    </>
                  )}
                </div>
              )}
            </div>

            {/* Desplegable Contextual de Etiquetas (solo etiquetas disponibles en la categoría/búsqueda actual) */}
            <div className="relative" ref={tagMenuRef}>
              <button
                type="button"
                onClick={() => {
                  setIsTagDropdownOpen((prev) => !prev);
                  setIsCategoryDropdownOpen(false);
                }}
                className={`flex items-center gap-1.5 px-3 py-1.5 rounded-xl border text-xs font-bold transition-all shadow-xs cursor-pointer ${
                  selectedTag
                    ? "bg-cyan-50 dark:bg-cyan-950/70 border-cyan-300 dark:border-cyan-700 text-cyan-800 dark:text-cyan-300"
                    : dropdownTagFacets.length === 0
                    ? "bg-white/70 dark:bg-slate-900/70 border-slate-200 dark:border-slate-800 text-slate-400 dark:text-slate-500 hover:bg-slate-50 dark:hover:bg-slate-800"
                    : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800"
                }`}
                title={
                  selectedCategory
                    ? `Etiquetas disponibles en ${selectedCategory}`
                    : "Filtrar por etiqueta disponible"
                }
              >
                <span>{selectedTag ? `🏷️ ${selectedTag}` : "🏷️ Etiquetas"}</span>
                {!selectedTag && dropdownTagFacets.length > 0 && (
                  <span className="px-1.5 py-0.2 rounded-full bg-cyan-100 dark:bg-cyan-900/60 text-cyan-700 dark:text-cyan-300 text-[10px] font-mono font-bold">
                    {dropdownTagFacets.length}
                  </span>
                )}
                <span className="text-[9px] text-slate-400">▼</span>
              </button>

              {isTagDropdownOpen && (
                <div className="absolute right-0 top-full mt-1.5 w-68 bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-xl z-40 p-2 animate-in fade-in zoom-in-95">
                  <div className="text-[10px] font-extrabold text-slate-400 uppercase tracking-wider px-2 py-1 border-b border-slate-100 dark:border-slate-800 mb-1 flex items-center justify-between gap-2">
                    <span className="truncate">
                      {selectedCategory
                        ? `Etiquetas en ${selectedCategory}`
                        : "Etiquetas disponibles"}
                    </span>
                    <span className="font-mono text-[10px] shrink-0">
                      {dropdownTagFacets.length}
                    </span>
                  </div>
                  <div className="max-h-56 overflow-y-auto space-y-0.5">
                    {dropdownTagFacets.length === 0 ? (
                      <div className="text-slate-400 text-xs italic p-3 text-center">
                        {selectedCategory
                          ? `Sin etiquetas en "${selectedCategory}"`
                          : "Sin etiquetas disponibles"}
                      </div>
                    ) : (
                      dropdownTagFacets.map((facet) => {
                        const isPinned = pinnedFilters.some(
                          (f) => f.type === "tag" && f.value.toLowerCase() === facet.name.toLowerCase()
                        );
                        const isSelected = selectedTag?.toLowerCase() === facet.name.toLowerCase();
                        const tagColor =
                          facet.colorHex || tagColorMap.get(facet.name.toLowerCase()) || "#3b82f6";
                        return (
                          <div
                            key={facet.name}
                            className={`flex items-center justify-between px-2.5 py-1.5 rounded-xl text-xs font-semibold cursor-pointer transition-colors ${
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
                                className="w-2.5 h-2.5 rounded-full shrink-0 shadow-xs"
                                style={{ backgroundColor: tagColor }}
                              />
                              <span className="truncate">{facet.name}</span>
                              <span className="text-[10px] text-slate-400 font-mono shrink-0">
                                ({facet.count})
                              </span>
                            </div>
                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                togglePinFilter("tag", facet.name);
                              }}
                              className={`p-1 rounded-md text-xs cursor-pointer shrink-0 ${
                                isPinned ? "text-cyan-500" : "text-slate-300 hover:text-cyan-500"
                              }`}
                              title={isPinned ? "Desanclar de frecuentes" : "Anclar a frecuentes"}
                            >
                              📌
                            </button>
                          </div>
                        );
                      })
                    )}
                  </div>
                </div>
              )}
            </div>

            {/* Limpiar filtros */}
            {hasActiveFilters && (
              <button
                type="button"
                onClick={handleClearFilters}
                className="text-slate-400 hover:text-rose-600 dark:hover:text-rose-400 font-semibold text-xs transition-colors px-1 cursor-pointer"
              >
                Limpiar filtros
              </button>
            )}
          </div>
        </div>

        {/* ====================================================================
            4. FILTROS FRECUENTES ANCLADOS (PINNED FILTERS)
            ==================================================================== */}
        <div className="px-6 py-2.5 bg-slate-50/50 dark:bg-slate-950/40 border-b border-slate-200/80 dark:border-slate-800/60 flex items-center gap-2.5 overflow-x-auto text-xs">
          <div className="flex items-center gap-1.5 font-bold text-slate-600 dark:text-slate-400 shrink-0">
            <span>📌</span>
            <span>Frecuentes:</span>
          </div>

          <div className="flex items-center gap-2 flex-wrap">
            {pinnedFilters.length === 0 ? (
              <span className="text-slate-400 dark:text-slate-500 text-xs italic">
                Sin categorías frecuentes fijadas. Puedes fijarlas desde el menú &quot;+ Categoría&quot; con el icono 📌.
              </span>
            ) : (
              pinnedFilters.map((f, idx) => {
                const isActive =
                  (f.type === "category" && selectedCategory?.toLowerCase() === f.value.toLowerCase()) ||
                  (f.type === "tag" && selectedTag?.toLowerCase() === f.value.toLowerCase());
                const shortcut = idx < 3 ? `Alt+${idx + 1}` : null;

                return (
                  <div key={f.id} className="relative inline-flex items-center">
                    <button
                      type="button"
                      onClick={() => handleTogglePinned(f)}
                      style={{
                        backgroundColor: isActive ? `${f.color}25` : undefined,
                        borderColor: isActive ? f.color : undefined,
                      }}
                      className={`flex items-center gap-1.5 px-3 py-1.5 rounded-full border text-xs font-semibold transition-all cursor-pointer shadow-2xs ${
                        isActive
                          ? "ring-2 font-bold shadow-xs scale-102"
                          : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700/80 text-slate-700 dark:text-slate-300 hover:border-slate-300 hover:scale-102"
                      }`}
                    >
                      <span>{f.icon || (f.type === "category" ? "📁" : "🏷️")}</span>
                      <span style={{ color: isActive ? f.color : undefined }}>
                        {f.type === "tag" && !f.value.startsWith("#") ? `#${f.value}` : f.value}
                      </span>
                      {shortcut && (
                        <span
                          style={{ color: f.color }}
                          className="font-mono text-[10px] font-bold opacity-80"
                        >
                          {shortcut}
                        </span>
                      )}
                    </button>
                  </div>
                );
              })
            )}
          </div>
        </div>

        {/* ====================================================================
            4.5. CHIPS CONTEXTUALES DE ETIQUETAS (BÚSQUEDA FACETADA CONTEXTUAL)
            Solo se muestra cuando hay una categoría activa con etiquetas reales.
            ==================================================================== */}
        {selectedCategory && contextualTags.length > 0 && (
          <div className="px-6 py-2 bg-cyan-50/40 dark:bg-cyan-950/20 border-b border-cyan-200/60 dark:border-cyan-900/40 flex items-center gap-2 overflow-x-auto text-xs">
            <div className="flex items-center gap-1.5 font-bold text-cyan-800 dark:text-cyan-300 shrink-0">
              <span>🏷️</span>
              <span>
                {categoryParentNameMap.get(selectedCategory.toLowerCase().trim())
                  ? `${categoryParentNameMap.get(selectedCategory.toLowerCase().trim())} › ${selectedCategory}:`
                  : `${selectedCategory}:`}
              </span>
            </div>

            <div className="flex items-center gap-1.5 flex-wrap">
              <button
                type="button"
                onClick={() => {
                  setSelectedTag(null);
                  inputRef.current?.focus();
                }}
                className={`px-2.5 py-1 rounded-full border text-xs font-semibold transition-all cursor-pointer ${
                  !selectedTag
                    ? "bg-cyan-600 text-white border-cyan-600 shadow-xs font-bold"
                    : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:border-cyan-400"
                }`}
              >
                Todos
              </button>

              {contextualTags.slice(0, 8).map((facet) => {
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
                    className={`flex items-center gap-1.5 px-2.5 py-1 rounded-full border text-xs transition-all cursor-pointer ${
                      isSelected
                        ? "ring-2 font-bold shadow-xs text-slate-900 dark:text-white"
                        : "bg-white dark:bg-slate-900 border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:border-cyan-400 font-medium"
                    }`}
                  >
                    <span
                      className="w-2 h-2 rounded-full shrink-0"
                      style={{ backgroundColor: chipColor }}
                    />
                    <span>{facet.name}</span>
                    <span className="text-[10px] text-slate-400 font-mono">({facet.count})</span>
                  </button>
                );
              })}

              {contextualTags.length > 8 && (
                <button
                  type="button"
                  onClick={() => {
                    setIsTagDropdownOpen(true);
                    setIsCategoryDropdownOpen(false);
                  }}
                  className="px-2.5 py-1 rounded-full border border-dashed border-cyan-400/70 text-cyan-700 dark:text-cyan-300 hover:bg-cyan-100/60 dark:hover:bg-cyan-900/40 text-xs font-semibold cursor-pointer transition-colors"
                >
                  +{contextualTags.length - 8} más
                </button>
              )}
            </div>
          </div>
        )}

        {/* ====================================================================
            5. RESULTADOS DE PRODUCTOS (MODO CARDS O MODO TABLA)
            ==================================================================== */}
        <div
          ref={tableContainerRef}
          onScroll={handleScroll}
          className={`flex-1 overflow-y-auto ${
            viewMode === "cards"
              ? "p-4 bg-slate-50/60 dark:bg-slate-900/60"
              : "bg-white dark:bg-slate-900/60"
          }`}
        >
          {products.length === 0 ? (
            <div className="py-20 text-center text-slate-400 dark:text-slate-500 font-sans">
              <div className="text-4xl mb-3">🔍</div>
              <p className="font-bold text-base text-slate-700 dark:text-slate-300">
                {loading ? "Buscando productos…" : "No se encontraron productos coincidentes"}
              </p>
              <p className="text-xs text-slate-400 mt-1 max-w-sm mx-auto">
                Prueba ajustando el término de búsqueda o cambiando los filtros seleccionados.
              </p>
              {hasActiveFilters && (
                <button
                  type="button"
                  onClick={handleClearFilters}
                  className="mt-4 px-4 py-2 rounded-xl bg-sky-50 dark:bg-sky-950 text-sky-600 dark:text-sky-400 border border-sky-200 dark:border-sky-800 text-xs font-bold hover:bg-sky-100 transition-colors cursor-pointer shadow-xs"
                >
                  Limpiar filtros aplicados
                </button>
              )}
            </div>
          ) : viewMode === "cards" ? (
            <>
              {/* =============================================================
                  VISTA EN MODO CARDS (POS TOUCH & VISUAL)
                  ============================================================= */}
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-4">
                {products.map((p, idx) => {
                  const isSelected = idx === selectedIndex;
                  const itemTags = parseTags(p.tags, dbTags);
                  const isOutOfStock = !p.isService && p.controlsStock && p.stock <= 0;
                  const isLowStock = !isOutOfStock && p.controlsStock && p.stock <= p.minStock;
                  const kind = p.isBundle ? "bundle" : p.isService ? "service" : "product";
                  const imgSrc = resolveProductImageSrc(p.imageLocalPath, p.imageUrl, kind);
                  const pvpCents = calcProductPvpCents(p.priceCents, p.taxRateBp, p.taxFixedCents);
                  const hasTax = p.taxRateBp > 0 || (p.taxFixedCents ?? 0) > 0;

                  return (
                    <div
                      key={`${p.id}-${idx}`}
                      id={`search-row-${idx}`}
                      onClick={() => handleSelectProduct(p)}
                      className={`group relative rounded-2xl border overflow-hidden transition-all cursor-pointer flex flex-col select-none ${
                        isSelected
                          ? "bg-white dark:bg-slate-900 border-sky-500 dark:border-sky-400 ring-2 ring-sky-500/40 dark:ring-sky-400/40 shadow-lg shadow-sky-500/15 dark:shadow-sky-500/20 scale-[1.01]"
                          : isOutOfStock
                          ? "bg-white/90 dark:bg-slate-900/80 border-slate-200/80 dark:border-slate-800/80 opacity-80 hover:opacity-100 hover:border-slate-300 dark:hover:border-slate-700"
                          : "bg-white dark:bg-slate-900 border-slate-200/90 dark:border-slate-800 hover:border-slate-300 dark:hover:border-slate-700 hover:shadow-md dark:hover:shadow-lg dark:hover:shadow-black/30"
                      }`}
                    >
                      {/* FOTO PROTAGONISTA DE BORDE A BORDE */}
                      {showProductImages ? (
                        <div
                          className={`relative w-full h-44 sm:h-48 overflow-hidden flex items-center justify-center shrink-0 border-b border-slate-200/80 dark:border-slate-800/80 ${
                            isSelected
                              ? "bg-gradient-to-b from-sky-100/90 via-sky-50/70 to-white dark:from-sky-100 dark:via-slate-100 dark:to-slate-200"
                              : isOutOfStock
                              ? "bg-gradient-to-b from-slate-100 to-slate-200/85 dark:from-slate-300 dark:to-slate-400/85"
                              : "bg-gradient-to-b from-slate-50 via-white to-slate-100/90 dark:from-slate-100 dark:via-white dark:to-slate-200/95"
                          }`}
                        >
                          <img
                            src={imgSrc}
                            alt={p.name}
                            className={`w-full h-full object-contain p-2.5 group-hover:scale-105 transition-transform duration-200 ${
                              isOutOfStock && !isSelected ? "grayscale-[25%] opacity-85" : ""
                            }`}
                            onError={(e) => {
                              (e.currentTarget as HTMLImageElement).src = getDefaultProductImage(kind);
                            }}
                          />

                          {/* Badge flotante superior izquierdo: Tipo o Categoría */}
                          {p.isBundle ? (
                            <span className="absolute top-2.5 left-2.5 bg-amber-500 text-white text-[10px] font-black px-2.5 py-0.5 rounded-full shadow-sm flex items-center gap-1">
                              🎁 PRODUCTO COMPUESTO
                            </span>
                          ) : p.isService ? (
                            <span className="absolute top-2.5 left-2.5 bg-purple-600 text-white text-[10px] font-black px-2.5 py-0.5 rounded-full shadow-sm flex items-center gap-1">
                              🛠️ SERVICIO
                            </span>
                          ) : p.categoryName ? (
                            <span
                              className="absolute top-2.5 left-2.5 bg-sky-600/95 text-white text-[10px] font-bold px-2.5 py-0.5 rounded-full shadow-sm max-w-[75%] truncate"
                              title={p.categoryName}
                            >
                              {p.categoryName}
                            </span>
                          ) : null}

                          {/* Indicador de selección activa en esquina inferior derecha */}
                          {isSelected && (
                            <span className="absolute bottom-2.5 right-2.5 bg-sky-500 text-white text-[10px] font-bold pl-1.5 pr-2.5 py-1 rounded-lg shadow-md flex items-center gap-1.5 animate-in fade-in">
                              <kbd className="px-1.5 py-0.2 rounded bg-sky-600/90 border border-sky-300/50 font-mono text-[9px] font-bold">
                                Enter
                              </kbd>
                              <span>Agregar</span>
                            </span>
                          )}
                        </div>
                      ) : (
                        <div className="px-3.5 pt-3 flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2 min-w-0">
                            <div className="w-7 h-7 rounded-lg bg-slate-100 dark:bg-slate-800 flex items-center justify-center text-sm shrink-0">
                              {p.isBundle ? "🎁" : p.isService ? "🛠️" : "📦"}
                            </div>
                            {p.categoryName && (
                              <span className="text-[10px] font-bold px-2 py-0.5 rounded-full bg-sky-100 dark:bg-sky-950/70 text-sky-700 dark:text-sky-300 truncate">
                                {p.categoryName}
                              </span>
                            )}
                          </div>
                          {isSelected && (
                            <span className="bg-sky-500 text-white text-[10px] font-bold px-2 py-0.5 rounded-lg shadow-xs shrink-0">
                              [Enter] Agregar
                            </span>
                          )}
                        </div>
                      )}

                      {/* CUERPO DE DATOS DEL PRODUCTO */}
                      <div className="p-3.5 flex-1 flex flex-col justify-between gap-2.5">
                        <div className="min-w-0">
                          {/* Nombre del producto */}
                          <h3
                            className={`font-bold text-[13px] sm:text-sm leading-snug line-clamp-2 min-h-[2.35rem] ${
                              isOutOfStock && !isSelected
                                ? "text-slate-600 dark:text-slate-400"
                                : "text-slate-900 dark:text-white"
                            }`}
                            title={p.name}
                          >
                            {p.name}
                          </h3>

                          {/* Fila compacta de metadatos: SKU / Código de barras + Etiquetas */}
                          <div className="flex items-center flex-wrap gap-1.5 mt-1.5">
                            <span
                              className="text-[11px] font-mono text-slate-500 dark:text-slate-400 truncate max-w-[160px]"
                              title={p.barcode || p.sku}
                            >
                              <span className="text-slate-400 dark:text-slate-500">SKU:</span>{" "}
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
                                  className="text-[10px] font-medium px-2 py-0.2 rounded-full border truncate max-w-[95px]"
                                >
                                  #{tag}
                                </span>
                              );
                            })}
                            {itemTags.length > 2 && (
                              <span className="text-[10px] text-slate-400 dark:text-slate-500 font-mono">
                                +{itemTags.length - 2}
                              </span>
                            )}
                          </div>
                        </div>

                        {/* PIE: PRECIO PVP + IMPUESTO Y CANTIDAD EXISTENTE */}
                        <div className="pt-2.5 border-t border-slate-100 dark:border-slate-800/90 flex items-center justify-between gap-2">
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
                                  ? "text-slate-500 dark:text-slate-400"
                                  : "text-emerald-600 dark:text-emerald-400"
                              }`}
                            >
                              {formatCents(pvpCents)}
                            </span>
                            {hasTax && (
                              <span className="text-[10px] font-medium text-slate-400 dark:text-slate-500 whitespace-nowrap">
                                {p.taxRateBp > 0
                                  ? `IVA ${Number((p.taxRateBp / 100).toFixed(2))}% incl.`
                                  : "Imp. incl."}
                              </span>
                            )}
                          </div>

                          <div className="shrink-0">
                            {p.isService || !p.controlsStock ? (
                              <span className="inline-flex items-center text-[10px] font-semibold px-2.5 py-1 rounded-full bg-purple-50 dark:bg-purple-950/60 text-purple-700 dark:text-purple-300 border border-purple-200 dark:border-purple-800/60">
                                Servicio
                              </span>
                            ) : isOutOfStock ? (
                              <span className="inline-flex items-center text-[10px] font-extrabold px-2.5 py-1 rounded-full bg-rose-100 dark:bg-rose-950/80 text-rose-700 dark:text-rose-300 border border-rose-300 dark:border-rose-800/70 uppercase tracking-wider">
                                Agotado
                              </span>
                            ) : isLowStock ? (
                              <span className="inline-flex items-center gap-1 text-[11px] font-mono font-bold px-2.5 py-1 rounded-full bg-amber-100 dark:bg-amber-950/70 text-amber-800 dark:text-amber-300 border border-amber-300 dark:border-amber-700/60">
                                <span aria-hidden="true">⚠</span>
                                <span>
                                  {p.stock} {p.unit}
                                </span>
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1.5 text-[11px] font-mono font-bold px-2.5 py-1 rounded-full bg-emerald-50 dark:bg-emerald-950/60 text-emerald-700 dark:text-emerald-300 border border-emerald-200 dark:border-emerald-800/60">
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

              {/* Sentinel invisible para scroll infinito */}
              {hasMore && <div ref={sentinelRef} className="h-4 w-full" />}

              {/* Indicador de carga de más productos */}
              {loadingMore && (
                <div className="py-4 text-center text-xs text-sky-600 dark:text-sky-400 font-semibold flex items-center justify-center gap-2">
                  <span className="inline-block animate-spin">🔄</span>
                  Cargando más productos al desplazar...
                </div>
              )}

              {/* Fin de catálogo */}
              {!hasMore && products.length >= 30 && (
                <div className="py-3 text-center text-[11px] text-slate-400 dark:text-slate-500 font-medium">
                  Has llegado al final de los {totalCount} resultados
                </div>
              )}
            </>
          ) : (
            <>
              {/* =============================================================
                  VISTA EN MODO TABLA / FILAS (COMPACTA CLÁSICA)
                  ============================================================= */}
              <table className="w-full text-left border-collapse text-xs">
                <thead>
                  <tr className="border-b border-slate-200 dark:border-slate-800 text-[11px] uppercase tracking-wider text-slate-400 dark:text-slate-500 font-bold bg-white dark:bg-slate-900 sticky top-0 z-10">
                    <th className="py-2.5 px-4 w-16 text-center">Tipo</th>
                    <th className="py-2.5 px-4 w-36">SKU / Código</th>
                    <th className="py-2.5 px-4">Descripción</th>
                    <th className="py-2.5 px-4 w-44">Etiquetas</th>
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
                    const imgSrc = resolveProductImageSrc(p.imageLocalPath, p.imageUrl, kind);
                    const pvpCents = calcProductPvpCents(p.priceCents, p.taxRateBp, p.taxFixedCents);
                    const hasTax = p.taxRateBp > 0 || (p.taxFixedCents ?? 0) > 0;

                    return (
                      <tr
                        key={`${p.id}-${idx}`}
                        id={`search-row-${idx}`}
                        onClick={() => handleSelectProduct(p)}
                        className={`cursor-pointer transition-colors ${
                          isSelected
                            ? "bg-sky-200/85 dark:bg-sky-950/40 text-slate-950 dark:text-white border-l-4 border-l-sky-600 font-semibold"
                            : "hover:bg-slate-100/80 dark:hover:bg-slate-800/40 text-slate-700 dark:text-slate-300"
                        }`}
                      >
                        {/* TIPO / FOTO */}
                        <td className="py-2.5 px-4 text-center">
                          {showProductImages ? (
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
                          ) : p.isBundle ? (
                            <div
                              className="w-8 h-8 rounded-xl bg-amber-50 dark:bg-amber-950/70 border border-amber-300 dark:border-amber-700/60 flex items-center justify-center text-xs mx-auto shadow-2xs"
                              title="Producto Compuesto"
                            >
                              🎁
                            </div>
                          ) : p.isService ? (
                            <div
                              className="w-8 h-8 rounded-xl bg-purple-50 dark:bg-purple-950/70 border border-purple-200 dark:border-purple-800/50 flex items-center justify-center text-xs mx-auto shadow-2xs"
                              title="Servicio"
                            >
                              🛠️
                            </div>
                          ) : (
                            <div
                              className="w-8 h-8 rounded-xl bg-sky-50 dark:bg-sky-950/70 border border-sky-200 dark:border-sky-800/50 flex items-center justify-center text-xs mx-auto shadow-2xs"
                              title="Producto físico"
                            >
                              📦
                            </div>
                          )}
                        </td>

                        {/* SKU / CÓDIGO */}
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

                        {/* DESCRIPCIÓN */}
                        <td className="py-2.5 px-4">
                          <div className="font-bold text-slate-900 dark:text-white text-xs">
                            {p.name}
                          </div>
                          <div className="text-[10px] text-slate-400 dark:text-slate-500 font-normal">
                            {p.unit ? `Unidad: ${p.unit}` : ""} {p.isBundle ? "• Producto Compuesto" : ""}
                          </div>
                        </td>

                        {/* ETIQUETAS */}
                        <td className="py-2.5 px-4">
                          {itemTags.length > 0 ? (
                            <div className="flex flex-wrap gap-1">
                              {itemTags.map((tag) => {
                                const tagColor = tagColorMap.get(tag.toLowerCase().trim()) || "#3b82f6";
                                return (
                                  <span
                                    key={tag}
                                    style={{
                                      backgroundColor: `${tagColor}18`,
                                      borderColor: `${tagColor}40`,
                                      color: tagColor,
                                    }}
                                    className="text-[10px] font-mono font-bold px-2 py-0.5 rounded-md border"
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

                        {/* CATEGORÍA / SUBCATEGORÍA */}
                        <td className="py-2.5 px-4 text-slate-600 dark:text-slate-400 font-medium text-xs">
                          {p.categoryName ? (
                            (() => {
                              const parent = categoryParentNameMap.get(
                                p.categoryName.toLowerCase().trim()
                              );
                              return parent ? (
                                <div className="leading-tight">
                                  <div className="text-[10px] text-slate-400 dark:text-slate-500 truncate max-w-[140px]">
                                    {parent} ›
                                  </div>
                                  <div className="font-bold text-slate-800 dark:text-slate-200 truncate max-w-[140px]">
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

                        {/* PRECIO VENTA */}
                        <td className="py-2.5 px-4 text-right font-mono">
                          <div className="font-black text-sm text-emerald-600 dark:text-emerald-400">
                            {formatCents(pvpCents)}
                          </div>
                          {hasTax && (
                            <div className="text-[10px] font-normal text-slate-400 dark:text-slate-500">
                              Base {formatCents(p.priceCents)}
                              {p.taxRateBp > 0 ? ` · IVA ${Number((p.taxRateBp / 100).toFixed(2))}%` : ""}
                            </div>
                          )}
                        </td>

                        {/* EXISTENCIA */}
                        <td className="py-2.5 px-4 text-right font-mono font-bold text-xs">
                          {p.isService || !p.controlsStock ? (
                            <span className="text-slate-400 dark:text-slate-500 font-sans italic text-[11px]">
                              Servicio
                            </span>
                          ) : p.stock <= 0 ? (
                            <span className="inline-flex items-center gap-1.5 text-[10px] font-sans font-bold text-rose-700 dark:text-rose-300 bg-rose-50 dark:bg-rose-950/80 px-2 py-0.5 rounded-md border border-rose-200 dark:border-rose-900/50 uppercase tracking-wide">
                              <span>0 {p.unit}</span>
                              <span className="font-extrabold text-[9px] bg-rose-200 dark:bg-rose-900/90 text-rose-900 dark:text-rose-100 px-1 rounded">
                                Agotado
                              </span>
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

              {/* Sentinel invisible para scroll infinito */}
              {hasMore && <div ref={sentinelRef} className="h-4 w-full" />}

              {/* Indicador de carga de más productos al hacer scroll */}
              {loadingMore && (
                <div className="py-3.5 text-center text-xs text-sky-600 dark:text-sky-400 bg-sky-50/50 dark:bg-sky-950/30 font-semibold flex items-center justify-center gap-2">
                  <span className="inline-block animate-spin">🔄</span>
                  Cargando más productos al desplazar...
                </div>
              )}

              {/* Mensaje de fin de resultados */}
              {!hasMore && products.length >= 30 && (
                <div className="py-2.5 text-center text-[11px] text-slate-400 dark:text-slate-500 bg-slate-50/50 dark:bg-slate-900/40 font-medium">
                  Has llegado al final de los {totalCount} resultados
                </div>
              )}
            </>
          )}
        </div>

        {/* ====================================================================
            6. FOOTER DE ATAJOS Y CIERRE
            ==================================================================== */}
        <footer className="bg-slate-50 dark:bg-slate-950 px-6 py-3 border-t border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3 text-xs text-slate-500 dark:text-slate-400">
          <div className="flex items-center gap-3 flex-wrap">
            <span className="flex items-center gap-1.5">
              <kbd className="px-1.5 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[11px] font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                {viewMode === "cards" ? "↑ ↓ ← →" : "↑ ↓"}
              </kbd>
              <span>Navegar</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-emerald-50 dark:bg-emerald-950 border border-emerald-300 dark:border-emerald-700 text-emerald-700 dark:text-emerald-300 rounded text-[11px] font-mono font-bold shadow-2xs">
                Enter
              </kbd>
              <span className="text-emerald-700 dark:text-emerald-300 font-semibold">
                Agregar
              </span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[11px] font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                F2
              </kbd>
              <span>Categorías</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[11px] font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Tab
              </kbd>
              <span>Cambiar Tipo</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[11px] font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Espacio
              </kbd>
              <span>{viewMode === "cards" ? "Vista Tabla" : "Vista Tarjetas"}</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-1.5 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[11px] font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Alt+1..9
              </kbd>
              <span>Filtro Rápido</span>
            </span>

            <span className="flex items-center gap-1.5">
              <kbd className="px-2 py-0.5 bg-white dark:bg-slate-800 border border-slate-200 dark:border-slate-700 rounded text-[11px] font-mono font-bold text-slate-700 dark:text-slate-300 shadow-2xs">
                Esc
              </kbd>
              <span>Salir</span>
            </span>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="px-4 py-1.5 rounded-xl border border-slate-300 dark:border-slate-700 hover:bg-slate-200 dark:hover:bg-slate-800 text-slate-700 dark:text-slate-300 font-bold transition-colors cursor-pointer text-xs"
          >
            Cerrar
          </button>
        </footer>
      </div>
    </div>
  );
}
