import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Supplier,
  PurchaseProjectionResponse,
  ProjectionFilterInput,
  ProductSalesHistoryInput,
  ProductSalesHistoryResponse,
  CreatePurchaseOrderInput,
  PurchaseOrder,
  ReceivePurchaseOrderInput,
} from "../types";
import type {
  AppInfo,
  DrawerOpenEvent,
  OpenDrawerAuthorizedInput,
  CashierUser,
  CashMovement,
  CashShift,
  CheckStockItemInput,
  CloseShiftInput,
  CreateCashMovementInput,
  CreateCustomerInput,
  CreateSaleInput,
  VoidCashMovementInput,
  Customer,
  CustomerCreditSale,
  CustomerPayment,
  InventoryMovement,
  NewProduct,
  OpenShiftInput,
  TodayShiftOpenContext,
  OutboxBatchResult,
  PairCodeInput,
  PairLoginInput,
  PairLoginResult,
  PaymentMethod,
  Product,
  ProductSearchPagedInput,
  ProductSearchPagedResult,
  ProductComponent,
  ProductTag,
  ContextualTagFacet,
  ContextualTagsInput,
  RecordCustomerPaymentInput,
  ReconnectTerminalInput,
  CreateSaleReturnInput,
  SaleReturnDto,
  RemoteSalesPage,
  SaleReceipt,
  SaleSummaryItem,
  SaveProductComponentItem,
  ShiftSummary,
  StockAdjustmentInput,
  Warehouse,
  PosTerminalOption,
  CategoryDetailed,
  KardexFilter,
  SyncStatus,
  SystemPrinter,
  TerminalStatus,
  TodaySalesSummary,
  UpdateCustomerCreditInput,
  UpdateCustomerInput,
  CustomerRemoteMovements,
  UpdateProductInput,
  VerifyStockResult,
  PlanInfo,
  ImportPreviewResult,
  ImportOptionsInput,
  ImportExecutionResult,
  ExportFileResult,
  SalesReportFilterInput,
  SalesAnalyticsReport,
} from "../types";

/**
 * Único punto de acceso al backend Rust. Los componentes NO deben llamar
 * `invoke` directamente: así los nombres de comandos y tipos quedan centralizados.
 */
export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  system: {
    appInfo: () => invoke<AppInfo>("app_info"),
    toggleFullscreen: () => invoke<boolean>("toggle_fullscreen"),
    setFullscreen: (fullscreen: boolean) =>
      invoke<void>("set_fullscreen", { fullscreen }),
    minimizeWindow: () => invoke<void>("minimize_window"),
    restartApp: () => invoke<void>("restart_app"),
    closeApp: (force?: boolean) => invoke<void>("close_app", { force }),
  },

  auth: {
    getTerminalStatus: () => invoke<TerminalStatus>("get_terminal_status"),
    validateSession: (activeErpUserId?: string) =>
      invoke<TerminalStatus>("validate_terminal_session", { activeErpUserId }),
    pairCode: (input: PairCodeInput) =>
      invoke<TerminalStatus>("pair_terminal_code", { input }),
    pairLogin: (input: PairLoginInput) =>
      invoke<PairLoginResult>("pair_terminal_login", { input }),
    syncUsers: () => invoke<CashierUser[]>("sync_users_from_erp"),
    listCashiers: () => invoke<CashierUser[]>("list_local_cashiers"),
    loginPin: (pin: string) => invoke<CashierUser>("login_cashier_pin", { pin }),
    loginUserPin: (userId: number, pin: string) =>
      invoke<CashierUser>("login_cashier_user_pin", { userId, pin }),
    changePin: (userId: number, currentPin: string, newPin: string) =>
      invoke<boolean>("change_cashier_pin", { userId, currentPin, newPin }),
    unpair: () => invoke<TerminalStatus>("unpair_terminal"),
    forgetTerminal: () => invoke<TerminalStatus>("forget_terminal"),
    reconnectTerminal: (input: ReconnectTerminalInput) =>
      invoke<TerminalStatus>("reconnect_terminal", { input }),
    disconnectTemporarily: () =>
      invoke<TerminalStatus>("disconnect_terminal_temporarily"),
  },

  products: {
    list: (search?: string) => invoke<Product[]>("list_products", { search }),
    searchPaged: (input: ProductSearchPagedInput) =>
      invoke<ProductSearchPagedResult>("search_products_paged", { input }),
    findByBarcode: (barcode: string) =>
      invoke<Product | null>("find_product_by_barcode", { barcode }),
    get: (id: number) => invoke<Product>("get_product", { id }),
    create: (input: NewProduct) => invoke<Product>("create_product", { input }),
    update: (input: UpdateProductInput) =>
      invoke<Product>("update_product", { input }),
    delete: (id: number) => invoke<void>("delete_product", { id }),
    adjustStock: (input: StockAdjustmentInput) =>
      invoke<Product>("adjust_stock", { input }),
    listWarehouses: () => invoke<Warehouse[]>("list_warehouses"),
    listPosTerminals: () => invoke<PosTerminalOption[]>("list_pos_terminals"),
    listMovements: (filterOrProductId?: KardexFilter | number, limit?: number) => {
      if (typeof filterOrProductId === "object" && filterOrProductId !== null) {
        return invoke<InventoryMovement[]>("list_inventory_movements", {
          filter: filterOrProductId,
        });
      }
      return invoke<InventoryMovement[]>("list_inventory_movements", {
        productId: filterOrProductId,
        limit,
      });
    },
    getComponents: (parentId: number) =>
      invoke<ProductComponent[]>("get_product_components", { parentId }),
    saveComponents: (
      parentId: number,
      components: SaveProductComponentItem[]
    ) =>
      invoke<void>("save_product_components", { parentId, components }),
    saveImage: (productId: number, imageBase64: string) =>
      invoke<Product>("save_product_image_local", { productId, imageBase64 }),
    deleteImage: (productId: number) =>
      invoke<Product>("delete_product_image_local", { productId }),
    getImageBase64: (productId: number) =>
      invoke<string | null>("get_product_image_base64", { productId }),
    previewImportXlsx: (fileBase64: string) =>
      invoke<ImportPreviewResult>("preview_products_xlsx", { fileBase64 }),
    executeImportXlsx: (fileBase64: string, options: ImportOptionsInput) =>
      invoke<ImportExecutionResult>("execute_products_xlsx_import", {
        fileBase64,
        options,
      }),
    exportXlsx: (format: "eleventa" | "metahabi" | "template", categoryFilter?: string) =>
      invoke<ExportFileResult>("export_products_xlsx", {
        format,
        categoryFilter,
      }),
  },

  categories: {
    list: () => invoke<string[]>("list_categories"),
    listDetailed: () => invoke<CategoryDetailed[]>("list_categories_detailed"),
    create: (name: string, parentId?: number | null, suggestedTags?: string | null) =>
      invoke<CategoryDetailed>("create_category", {
        name,
        parentId: parentId ?? null,
        suggestedTags: suggestedTags ?? null,
      }),
    update: (
      id: number,
      name: string,
      active: boolean,
      parentId?: number | null,
      suggestedTags?: string | null
    ) =>
      invoke<CategoryDetailed>("update_category", {
        id,
        name,
        active,
        parentId: parentId ?? null,
        suggestedTags: suggestedTags ?? null,
      }),
    delete: (id: number, reassignToId?: number | null) =>
      invoke<void>("delete_category", { id, reassignToId }),
  },

  tags: {
    list: () => invoke<ProductTag[]>("list_product_tags"),
    listContextual: (input: ContextualTagsInput) =>
      invoke<ContextualTagFacet[]>("list_contextual_tags", { input }),
    create: (name: string, colorHex: string) =>
      invoke<ProductTag>("create_product_tag", { name, colorHex }),
    update: (id: number, name: string, colorHex: string) =>
      invoke<ProductTag>("update_product_tag", { id, name, colorHex }),
    delete: (id: number) => invoke<void>("delete_product_tag", { id }),
  },

  sales: {
    create: (input: CreateSaleInput) =>
      invoke<SaleReceipt>("create_sale", { input }),
    emitDianOrContingency: (saleId: number) =>
      invoke<SaleReceipt>("emit_sale_dian_or_contingency", { saleId }),
    getLast: () => invoke<SaleReceipt | null>("get_last_sale"),
    getTodaySummary: () => invoke<TodaySalesSummary>("get_today_summary"),
    listRecent: (params?: { query?: string; statusFilter?: string; limit?: number }) =>
      invoke<SaleSummaryItem[]>("list_recent_sales", {
        query: params?.query,
        statusFilter: params?.statusFilter,
        limit: params?.limit,
      }),
    listRemote: (params?: { query?: string; limit?: number; offset?: number; cajaId?: string }) =>
      invoke<RemoteSalesPage>("list_remote_sales", {
        query: params?.query,
        limit: params?.limit,
        offset: params?.offset,
        cajaId: params?.cajaId,
      }),
    getRemoteDetail: (remoteId: string) =>
      invoke<SaleReceipt>("get_remote_sale_detail", { remoteId }),
    getDetail: (saleId: number) =>
      invoke<SaleReceipt>("get_sale_detail", { saleId }),
    reprintSale: (saleId: number) =>
      invoke<SaleReceipt>("register_sale_reprint", { saleId }),
    createReturn: (input: CreateSaleReturnInput) =>
      invoke<SaleReturnDto>("create_sale_return", { input }),
  },

  reports: {
    getSalesAnalytics: (filter: SalesReportFilterInput) =>
      invoke<SalesAnalyticsReport>("get_sales_analytics", { filter }),
  },

  settings: {
    getAll: () => invoke<Record<string, string>>("get_all_settings"),
    update: (settings: Record<string, string>) =>
      invoke<void>("update_settings", { settings }),
    testPrintTicket: () => invoke<string>("test_print_ticket"),
    testOpenDrawer: () => invoke<string>("test_open_drawer"),
    openDrawerAuthorized: (input: OpenDrawerAuthorizedInput) =>
      invoke<DrawerOpenEvent>("open_cash_drawer_authorized", { input }),
    listDrawerOpenEvents: (sessionId?: number | null, limit?: number) =>
      invoke<DrawerOpenEvent[]>("list_drawer_open_events", {
        sessionId: sessionId ?? null,
        limit: limit ?? 50,
      }),
  },

  licensing: {
    getPlanInfo: () => invoke<PlanInfo>('get_plan_info'),
    validateLicense: () => invoke<boolean>('validate_license'),
  },

  printers: {
    list: () => invoke<SystemPrinter[]>("list_system_printers"),
    printSaleTicket: (
      saleId: number,
      options?: { openDrawer?: boolean; isReprint?: boolean }
    ) =>
      invoke<string>("print_sale_ticket", {
        saleId,
        openDrawer: options?.openDrawer,
        isReprint: options?.isReprint,
      }),
    printSaleReceiptSnapshot: (receipt: SaleReceipt, isReprint?: boolean) =>
      invoke<string>("print_sale_receipt_snapshot", {
        receipt,
        isReprint: isReprint ?? true,
      }),
    printSaleReturnTicket: (returnId: number, openDrawer?: boolean) =>
      invoke<string>("print_sale_return_ticket", {
        returnId,
        openDrawer: openDrawer ?? false,
      }),
    printShiftTicket: (shiftId: number, openDrawer?: boolean) =>
      invoke<string>("print_shift_ticket", {
        shiftId,
        openDrawer: openDrawer ?? false,
      }),
    printCashMovementTicket: (movementId: number, openDrawer?: boolean) =>
      invoke<string>("print_cash_movement_ticket", {
        movementId,
        openDrawer: openDrawer ?? false,
      }),
    printCustomerPaymentTicket: (paymentId: number, openDrawer?: boolean) =>
      invoke<string>("print_customer_payment_ticket", {
        paymentId,
        openDrawer: openDrawer ?? false,
      }),
  },

  sync: {
    verifyStock: (items: CheckStockItemInput[]) =>
      invoke<VerifyStockResult>("verify_and_reserve_stock", { items }),
    releaseStock: (productId?: number) =>
      invoke<void>("release_stock_reservation", { productId }),
    syncCatalog: () => invoke<number>("sync_catalog_from_erp"),
    dispatchOutbox: () => invoke<OutboxBatchResult>("dispatch_sync_outbox"),
    pullDeltas: () => invoke<number>("pull_inventory_deltas"),
    getStatus: () => invoke<SyncStatus>("get_sync_status"),
    syncPaymentMethods: () => invoke<number>("sync_payment_methods"),
    getPaymentMethods: () => invoke<PaymentMethod[]>("get_payment_methods"),
    togglePaymentMethodTerminalStatus: (id: string, enabled: boolean) =>
      invoke<void>("toggle_payment_method_terminal_status", { id, enabled }),
    togglePaymentMethodOpenDrawer: (id: string, openDrawer: boolean) =>
      invoke<void>("toggle_payment_method_open_drawer", { id, openDrawer }),
    syncWarehouses: () => invoke<number>("sync_warehouses"),
    syncCustomers: () => invoke<number>("sync_customers"),
    queryRemoteKardex: (filter: KardexFilter) =>
      invoke<{
        total: number;
        limit: number;
        offset: number;
        cajas?: PosTerminalOption[];
        movements: InventoryMovement[];
      }>(
        "query_remote_kardex",
        { filter }
      ),
    onStatusChange: (callback: (status: SyncStatus) => void): Promise<UnlistenFn> =>
      listen<SyncStatus>("sync-status-changed", (event) => callback(event.payload)),
    onCatalogUpdated: (callback: (count: number) => void): Promise<UnlistenFn> =>
      listen<number>("catalog-updated", (event) => callback(event.payload)),
  },

  shifts: {
    getActiveShift: () => invoke<CashShift | null>("get_active_shift"),
    openShift: (userId: number, input: OpenShiftInput) =>
      invoke<CashShift>("open_shift", { userId, input }),
    getShiftSummary: () => invoke<ShiftSummary>("get_shift_summary"),
    getTodayOpenContext: () => invoke<TodayShiftOpenContext>("get_today_shift_open_context"),
    closeShift: (input: CloseShiftInput) =>
      invoke<CashShift>("close_shift", { input }),
    listCashMovements: (shiftId?: number) =>
      invoke<CashMovement[]>("list_shift_cash_movements", {
        shiftId: shiftId ?? null,
      }),
    recordCashMovement: (input: CreateCashMovementInput) =>
      invoke<CashMovement>("record_cash_movement", { input }),
    voidCashMovement: (input: VoidCashMovementInput) =>
      invoke<CashMovement>("void_cash_movement", { input }),
  },

  customers: {
    list: () => invoke<Customer[]>("get_customers"),
    get: (id: number) => invoke<Customer>("get_customer", { id }),
    search: (query: string) => invoke<Customer[]>("search_customers", { query }),
    create: (input: CreateCustomerInput) => invoke<Customer>("create_customer", { input }),
    update: (input: UpdateCustomerInput) => invoke<Customer>("update_customer", { input }),
    updateCredit: (input: UpdateCustomerCreditInput) =>
      invoke<Customer>("update_customer_credit", { input }),
    recordPayment: (input: RecordCustomerPaymentInput) =>
      invoke<CustomerPayment>("record_customer_payment", { input }),
    getPayments: (customerId: number) =>
      invoke<CustomerPayment[]>("get_customer_payments", { customerId }),
    getCreditSales: (customerId: number, limit?: number) =>
      invoke<CustomerCreditSale[]>("get_customer_credit_sales", { customerId, limit }),
    getRemoteMovements: (erpId: string) =>
      invoke<CustomerRemoteMovements>("get_customer_remote_movements", { erpId }),
    printStatement: (customerId: number) =>
      invoke<string>("print_customer_statement", { customerId }),
  },

  orders: {
    syncSuppliers: () => invoke<number>("sync_suppliers"),
    listSuppliers: () => invoke<Supplier[]>("list_suppliers"),
    getProjection: (filter: ProjectionFilterInput) =>
      invoke<PurchaseProjectionResponse>("get_purchase_projection", { filter }),
    getProductHistory: (input: ProductSalesHistoryInput) =>
      invoke<ProductSalesHistoryResponse>("get_product_sales_history", { input }),
    setProductExpirationDate: (params: {
      localProductId?: number | null;
      erpProductId?: string | null;
      sku?: string | null;
      expirationDate: string | null;
    }) =>
      invoke<string | null>("set_product_expiration_date", {
        localProductId: params.localProductId ?? null,
        erpProductId: params.erpProductId ?? null,
        sku: params.sku ?? null,
        expirationDate: params.expirationDate,
      }),
    setProductShelfLifeDays: (params: {
      localProductId?: number | null;
      erpProductId?: string | null;
      sku?: string | null;
      shelfLifeDays: number | null;
    }) =>
      invoke<number | null>("set_product_shelf_life_days", {
        localProductId: params.localProductId ?? null,
        erpProductId: params.erpProductId ?? null,
        sku: params.sku ?? null,
        shelfLifeDays: params.shelfLifeDays,
      }),
    create: (input: CreatePurchaseOrderInput) =>
      invoke<PurchaseOrder>("create_purchase_order", { input }),
    updateDraft: (orderId: number, input: CreatePurchaseOrderInput) =>
      invoke<PurchaseOrder>("update_draft_purchase_order", { orderId, input }),
    deleteDraft: (orderId: number) =>
      invoke<void>("delete_draft_purchase_order", { orderId }),
    schedule: (orderId: number, scheduledOrderDate: string | null) =>
      invoke<PurchaseOrder>("schedule_purchase_order", {
        orderId,
        scheduledOrderDate,
      }),
    list: () => invoke<PurchaseOrder[]>("list_purchase_orders"),
    updateStatus: (orderId: number, status: string, receiveIntoStock: boolean) =>
      invoke<PurchaseOrder>("update_purchase_order_status", {
        orderId,
        status,
        receiveIntoStock,
      }),
    receive: (input: ReceivePurchaseOrderInput) =>
      invoke<PurchaseOrder>("receive_purchase_order", { input }),
    getProductSuppliers: (params: { productErpId?: string | null; localProductId?: number | null }) =>
      invoke<string[]>("get_product_suppliers", {
        productErpId: params.productErpId ?? null,
        localProductId: params.localProductId ?? null,
      }),
    setProductSuppliers: (params: {
      productErpId?: string | null;
      localProductId?: number | null;
      supplierErpIds: string[];
    }) =>
      invoke<string[]>("set_product_suppliers", {
        productErpId: params.productErpId ?? null,
        localProductId: params.localProductId ?? null,
        supplierErpIds: params.supplierErpIds,
      }),
  },
};

const TAXONOMY_UPDATED_EVENT = "pos:taxonomy-updated";

/** Notifica a todas las pantallas abiertas del POS que cambiaron categorías o etiquetas. */
export function notifyTaxonomyChanged(): void {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent(TAXONOMY_UPDATED_EVENT));
  }
}

/** Suscribe un componente a cambios dinámicos en categorías y etiquetas (locales o sincronizados). */
export function onTaxonomyChanged(callback: () => void): () => void {
  if (typeof window === "undefined") return () => {};
  const handler = () => callback();
  window.addEventListener(TAXONOMY_UPDATED_EVENT, handler);
  return () => window.removeEventListener(TAXONOMY_UPDATED_EVENT, handler);
}
