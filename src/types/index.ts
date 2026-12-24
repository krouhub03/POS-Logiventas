/** Espejo de `models::product::Product` (Rust). Importes en centavos. */
export interface Product {
  id: number;
  sku: string;
  barcode: string | null;
  name: string;
  categoryId: number | null;
  categoryName?: string | null;
  unit: string;
  priceCents: number;
  priceMode?: "base" | "included";
  wholesalePriceCents?: number;
  costCents: number;
  taxRateBp: number;
  impoconsumoRateBp?: number;
  stock: number;
  minStock: number;
  maxStock?: number;
  isService: boolean;
  controlsStock: boolean;
  allowNegativeStock: boolean;
  isBundle: boolean;
  tags?: string | null;
  taxFixedCents: number;
  imageUrl?: string | null;
  imageLocalPath?: string | null;
  imageHash?: string | null;
  imageSyncStatus?: "none" | "pending_download" | "pending_upload" | "synced" | "failed";
  active: boolean;
  components?: ProductComponent[];
}

/** Parámetros para la búsqueda paginada y progresiva de productos/servicios/combos. */
export interface ProductSearchPagedInput {
  query?: string;
  typeFilter?: "all" | "products" | "services" | "bundles";
  category?: string | null;
  tag?: string | null;
  hideOutOfStock?: boolean;
  limit?: number;
  offset?: number;
}

/** Resultado de búsqueda paginada optimizada con conteos globales. */
export interface ProductSearchPagedResult {
  items: Product[];
  totalCount: number;
  productsCount: number;
  servicesCount: number;
  bundlesCount: number;
  outOfStockCount: number;
  hasMore: boolean;
}

/** Filtro rápido anclado en la barra de búsqueda de productos (F10). */
export interface PinnedFilter {
  id: string;
  type: "category" | "tag";
  value: string;
  icon?: string;
  color?: string;
}

/** Espejo de `models::product::CategoryDetailedDto` (Rust). */
export interface CategoryDetailed {
  id: number;
  erpId?: string | null;
  name: string;
  parentId?: number | null;
  parentName?: string | null;
  suggestedTags?: string | null;
  active: boolean;
  productCount: number;
  productsCount?: number;
  servicesCount?: number;
  bundlesCount?: number;
}

/** Espejo de `models::product::ProductTag` (Rust). */
export interface ProductTag {
  id: number;
  name: string;
  colorHex: string;
  active: boolean;
}

/** Parámetros para calcular facetas de etiquetas contextuales (Búsqueda Facetada Contextual). */
export interface ContextualTagsInput {
  query?: string;
  typeFilter?: "all" | "products" | "services" | "bundles";
  category?: string | null;
}

/** Faceta contextual de etiqueta con conteo real de productos en la vista/categoría actual. */
export interface ContextualTagFacet {
  name: string;
  colorHex: string;
  count: number;
}

/** Espejo de `models::product::NewProduct` (Rust). */
export interface NewProduct {
  sku: string;
  barcode?: string | null;
  name: string;
  categoryId?: number | null;
  unit?: string;
  priceCents: number;
  priceMode?: "base" | "included";
  wholesalePriceCents?: number;
  costCents?: number;
  taxRateBp?: number;
  impoconsumoRateBp?: number;
  stock?: number;
  minStock?: number;
  maxStock?: number;
  isService?: boolean;
  controlsStock?: boolean;
  allowNegativeStock?: boolean;
  isBundle?: boolean;
  tags?: string | null;
  taxFixedCents?: number;
  imageUrl?: string | null;
  imageLocalPath?: string | null;
  imageHash?: string | null;
}

/** Espejo de `models::product::UpdateProductInput` (Rust). */
export interface UpdateProductInput {
  id: number;
  sku: string;
  barcode?: string | null;
  name: string;
  categoryId?: number | null;
  unit?: string;
  priceCents: number;
  priceMode?: "base" | "included";
  wholesalePriceCents?: number;
  costCents?: number;
  taxRateBp?: number;
  impoconsumoRateBp?: number;
  stock?: number;
  minStock?: number;
  maxStock?: number;
  isService?: boolean;
  controlsStock?: boolean;
  allowNegativeStock?: boolean;
  isBundle?: boolean;
  tags?: string | null;
  taxFixedCents?: number;
  imageUrl?: string | null;
  imageLocalPath?: string | null;
  imageHash?: string | null;
  imageSyncStatus?: "none" | "pending_download" | "pending_upload" | "synced" | "failed";
  active?: boolean;
}

/** Espejo de `models::product::StockAdjustmentInput` (Rust). */
export interface StockAdjustmentInput {
  productId: number;
  newStock: number;
  reason: string;
  userId?: number;
  warehouseId?: string;
}

/** Espejo de `models::product::WarehouseDto` (Rust). */
export interface Warehouse {
  id: string;
  code: string;
  name: string;
  isDefault: boolean;
  active: boolean;
  updatedAt?: string | null;
}

/** Espejo de `models::product::PosTerminalDto` (Rust). */
export interface PosTerminalOption {
  id: string;
  code: string;
  name: string;
  warehouseId?: string | null;
  isCurrent: boolean;
  active: boolean;
  updatedAt?: string | null;
}

/** Parámetros de filtrado para consulta de Kardex. */
export interface KardexFilter {
  productId?: number;
  warehouseId?: string;
  cajaId?: string;
  timePreset?: "today" | "week" | "month" | "custom";
  fromDate?: string;
  toDate?: string;
  limit?: number;
  offset?: number;
}

/** Espejo de `models::product::InventoryMovementDto` (Rust). */
export interface InventoryMovement {
  id: number | string;
  productId: number | string;
  productName?: string | null;
  productSku?: string | null;
  productUnit?: string | null;
  warehouseId?: string | null;
  warehouseCode?: string | null;
  warehouseName?: string | null;
  cajaId?: string | null;
  cajaCode?: string | null;
  cajaName?: string | null;
  kind: "sale" | "purchase" | "adjustment" | "return" | string;
  tipoMovimiento?: string | null;
  quantity: number;
  balanceBefore?: number | null;
  balanceAfter?: number | null;
  unitCostCents?: number | null;
  costoTotalCents?: number | null;
  reference?: string | null;
  userId?: number | string | null;
  createdAt: string;
}

export interface AppInfo {
  version: string;
  dbPath: string;
  schemaVersion: number;
}

/** Operador / Cajero sincronizado con ERP y disponible en SQLite local */
export interface CashierUser {
  id: number;
  erpUserId: string | null;
  username: string;
  fullName: string;
  email: string | null;
  role: string;
  active: boolean;
  permissions: string[];
  profileName?: string | null;
  erpRoleCode?: string | null;
  loginCount?: number;
}

/** Estado de vinculación M2M de la terminal física con el ERP */
export interface TerminalStatus {
  isPaired: boolean;
  erpUrl: string;
  cajaId: string | null;
  cajaNombre: string | null;
  cajaCodigo: string | null;
  bodegaId?: string | null;
  bodegaNombre?: string | null;
  empresaId: string | null;
  empresaNombre: string | null;
  empresaNit: string | null;
  empresaDireccion?: string | null;
  empresaTelefono?: string | null;
  empresaCiudad?: string | null;
  empresaRegimen?: string | null;
  empresaLogoBase64?: string | null;
  planCodigo?: string | null;
  activeCashier: CashierUser | null;
  activeCashierRevoked?: boolean;
  lastCajaId?: string | null;
  lastCajaCodigo?: string | null;
  lastCajaNombre?: string | null;
  lastEmpresaNombre?: string | null;
  isDisconnected?: boolean;
}

export interface ReconnectTerminalInput {
  erpUrl?: string;
  cajaId?: string;
  cajaCodigo?: string;
  pin?: string;
  email?: string;
  password?: string;
}

export interface PairCodeInput {
  erpUrl: string;
  code: string;
}

export interface PairLoginInput {
  erpUrl: string;
  email: string;
  password: string;
  cajaId?: string;
  nuevoNombreCaja?: string;
  nuevoCodigoCaja?: string;
}

export interface ErpCajaOption {
  id: string;
  nombre: string;
  codigo: string;
  estado: string;
}

export interface PairLoginResult {
  success: boolean;
  requiereSeleccionCaja: boolean;
  cajasDisponibles?: ErpCajaOption[];
  terminalStatus?: TerminalStatus;
}

/* ==============================================================
   Modelos de Venta y Cobro (Eleventa-Style)
   ============================================================== */

export interface CartItemInput {
  productId?: number | null;
  sku?: string;
  barcode?: string;
  description: string;
  quantity: number;
  unitPriceCents: number;
  taxRateBp?: number;
  impoconsumoRateBp?: number;
  taxFixedCents?: number;
  discountCents?: number;
}

export interface PaymentInput {
  method: "cash" | "card" | "transfer" | "other" | (string & {});
  amountCents: number;
  reference?: string;
}

export interface CreateSaleInput {
  userId?: number;
  customerId?: number;
  items: CartItemInput[];
  payments: PaymentInput[];
  clientTxId?: string;
  dianDocType?: "DE_POS" | "FEV";
}

export interface SaleItemDto {
  id: number;
  productId: number | null;
  sku?: string | null;
  barcode?: string | null;
  unit?: string | null;
  description: string;
  quantity: number;
  returnedQuantity: number;
  unitPriceCents: number;
  discountCents: number;
  taxCents: number;
  totalCents: number;
  isService?: boolean;
  isBundle?: boolean;
}

export interface SalePaymentDto {
  id: number;
  method: string;
  methodName: string;
  amountCents: number;
  reference?: string | null;
}

export interface SaleReturnItemDto {
  id: number;
  saleItemId: number;
  productId: number | null;
  description: string;
  quantity: number;
  unitPriceCents: number;
  discountCents: number;
  taxCents: number;
  totalCents: number;
  inventoryDisposition: "restock" | "merma" | "no_stock" | string;
}

export interface SaleReturnDto {
  id: number;
  folio: string;
  saleId: number;
  saleFolio: string;
  customerId?: number | null;
  customerName?: string | null;
  cashierName?: string | null;
  returnType: "full" | "partial" | string;
  reason: string;
  refundMethod: "cash" | "credit_balance" | "transfer" | "other" | string;
  subtotalCents: number;
  discountCents: number;
  taxCents: number;
  totalCents: number;
  notes?: string | null;
  createdAt: string;
  items: SaleReturnItemDto[];
}

export interface SaleReceipt {
  id: number;
  folio: string;
  customerId?: number | null;
  customerName?: string | null;
  customerTaxId?: string | null;
  cashierName?: string | null;
  subtotalCents: number;
  discountCents: number;
  taxCents: number;
  totalCents: number;
  paidCents: number;
  changeCents: number;
  reprintCount: number;
  lastReprintedAt?: string | null;
  returnStatus: "none" | "partial" | "full" | string;
  returnedCents: number;
  itemsCount: number;
  items: SaleItemDto[];
  payments: SalePaymentDto[];
  returns: SaleReturnDto[];
  createdAt: string;
  dianDocType?: "DE_POS" | "FEV" | string | null;
  dianStatus?: string | null;
  cufeOrCude?: string | null;
  qrUrl?: string | null;
  dianValidatedAt?: string | null;
  isContingency?: boolean;
}

export interface SaleSummaryItem {
  id: number;
  remoteId?: string | null;
  folio: string;
  customerId?: number | null;
  customerName?: string | null;
  customerTaxId?: string | null;
  cashierName?: string | null;
  subtotalCents: number;
  discountCents: number;
  taxCents: number;
  totalCents: number;
  paidCents: number;
  changeCents: number;
  itemsCount: number;
  reprintCount: number;
  returnStatus: "none" | "partial" | "full" | string;
  returnedCents: number;
  paymentSummary: string;
  createdAt: string;
}

export interface RemoteSalesPage {
  items: SaleSummaryItem[];
  hasMore: boolean;
  nextOffset?: number | null;
}

export interface CreateSaleReturnItemInput {
  saleItemId: number;
  quantity: number;
  inventoryDisposition?: "restock" | "merma" | "no_stock" | string;
}

export interface CreateSaleReturnInput {
  saleId: number;
  userId?: number | null;
  reason: string;
  refundMethod: "cash" | "credit_balance" | "transfer" | "other" | string;
  notes?: string | null;
  items: CreateSaleReturnItemInput[];
}

export interface TodaySalesSummary {
  totalSalesCount: number;
  totalCents: number;
  cashCents: number;
  cardCents: number;
  transferCents: number;
}

export type PosSettings = Record<string, string>;

/** Impresora detectada en el sistema operativo */
export interface SystemPrinter {
  name: string;
  port?: string | null;
  driver?: string | null;
  isDefault: boolean;
  isLikelyPos: boolean;
}

/* ==============================================================
   Modelos de Sincronización y Control de Stock Multi-Caja
   ============================================================== */

export interface CheckStockItemInput {
  productId: number;
  quantity: number;
}

export interface VerifyStockResult {
  ok: boolean;
  motivo?: "STOCK_INSUFICIENTE" | "STOCK_LOCAL_AGOTADO" | "OFFLINE_STRICT_BLOCKED" | string;
  productId?: number;
  productName?: string;
  stockDisponible?: number;
  offlineWarning?: boolean;
}

export interface SyncStatus {
  isPaired: boolean;
  isOnline: boolean;
  pendingCount: number;
  lastSyncAt?: string;
  offlinePolicy: "strict" | "flexible" | string;
  criticalThreshold: number;
}

export interface OutboxBatchResult {
  dispatched: number;
  synced: number;
  failed: number;
}

export interface PaymentMethod {
  id: string;
  code: string;
  erpCode: string;
  name: string;
  type: string;
  color?: string | null;
  imageUrl?: string | null;
  pucCode: string | null;
  pucAccountId: string | null;
  pucAccountName: string | null;
  active: number;
  terminalEnabled: number;
  openDrawer: number;
}

/* ==============================================================
   Modelos de Turnos de Caja y Arqueo Z-Report (NIIF v6.2)
   ============================================================== */

export interface CashShift {
  id: number;
  folio: string;
  userId: number;
  userName?: string;
  openedAt: string;
  closedAt?: string;
  openingCents: number;
  closingCents?: number;
  expectedCents?: number;
  declaredCents?: number;
  differenceCents?: number;
  notes?: string;
  status: "open" | "closed";
  erpTurnoId?: string;
}

export interface OpenShiftInput {
  openingCents: number;
  notes?: string;
}

export interface TodayShiftOpenContext {
  closedShiftsTodayCount: number;
  lastClosedFolio?: string | null;
  lastClosedDeclaredCents?: number | null;
  lastClosedOpeningCents?: number | null;
}

export interface CloseShiftInput {
  declaredCents: number;
  notes?: string;
  paymentReconciliation?: CloseShiftPaymentInput[];
}

export interface CloseShiftPaymentInput {
  code: string;
  declaredCents: number;
  notes?: string;
}

export interface ShiftPaymentBreakdown {
  code: string;
  name: string;
  paymentType: string;
  amountCents: number;
  txCount: number;
}

export type CashMovementKind = "IN" | "OUT";
export type CashMovementCategory =
  | "REFUERZO_BASE"
  | "OTRO_INGRESO"
  | "DEPOSITO_ENVASE"
  | "SANGRIA"
  | "GASTO_MENOR"
  | "PAGO_PROVEEDOR"
  | "DEVOLUCION_ENVASE";

export interface CashMovement {
  id: number;
  clientTxId: string;
  folio: string;
  cashSessionId: number;
  folioTurno: string;
  userId: number;
  erpUserId?: string | null;
  cashierName: string;
  kind: CashMovementKind;
  category: CashMovementCategory;
  amountCents: number;
  reason: string;
  thirdParty?: string | null;
  reference?: string | null;
  status: "ACTIVE" | "VOIDED" | string;
  voidedByUserId?: number | null;
  voidedByName?: string | null;
  voidedReason?: string | null;
  voidedAt?: string | null;
  createdAt: string;
  synced: boolean;
}

export interface CreateCashMovementInput {
  userId: number;
  kind: CashMovementKind;
  category: CashMovementCategory;
  amountCents: number;
  reason: string;
  thirdParty?: string | null;
  reference?: string | null;
  allowOverdraw?: boolean;
}

export interface VoidCashMovementInput {
  movementId: number;
  userId: number;
  reason: string;
}

export interface ShiftCashierSummary {
  userId?: number | null;
  userName: string;
  salesCount: number;
  totalSalesCents: number;
}

export interface ShiftSummary {
  shiftId: number;
  folio: string;
  openedAt: string;
  userName: string;
  openingCents: number;
  salesCount: number;
  totalSalesCents: number;
  cashSalesCents: number;
  cardSalesCents: number;
  transferSalesCents: number;
  creditSalesCents?: number;
  otherSalesCents: number;
  customerPaymentsCashCents: number;
  customerPaymentsOtherCents: number;
  cashReturnsCents?: number;
  returnsCount?: number;
  cashInCents?: number;
  cashOutCents?: number;
  cashInCount?: number;
  cashOutCount?: number;
  voidedMovementsCount?: number;
  manualDrawerOpens?: number;
  totalTaxCents: number;
  expectedCashCents: number;
  paymentBreakdown?: ShiftPaymentBreakdown[];
  cashierSales?: ShiftCashierSummary[];
}

export type DrawerSecurityMode =
  | "active_cashier_pin"
  | "supervisor_pin"
  | "reason_only";

export interface OpenDrawerAuthorizedInput {
  cashierUserId: number;
  cashierName: string;
  sessionId?: number | null;
  pin?: string | null;
  reason: string;
}

export interface DrawerOpenEvent {
  id: number;
  sessionId?: number | null;
  cashierUserId?: number | null;
  cashierName: string;
  authorizedByUserId?: number | null;
  authorizedByName: string;
  authMode: DrawerSecurityMode | string;
  reason: string;
  createdAt: string;
}

export interface Customer {
  id: number;
  erpId?: string | null;
  name: string;
  taxId?: string | null;
  email?: string | null;
  phone?: string | null;
  address?: string | null;
  creditLimitCents: number;
  currentBalanceCents: number;
  isCreditBlocked: boolean;
  creditDays: number;
  notes?: string | null;
  active: boolean;
}

export interface CreateCustomerInput {
  name: string;
  taxId?: string | null;
  email?: string | null;
  phone?: string | null;
  address?: string | null;
  creditLimitCents?: number;
  creditDays?: number;
  notes?: string | null;
}

export interface UpdateCustomerCreditInput {
  id: number;
  creditLimitCents: number;
  isCreditBlocked: boolean;
  creditDays: number;
  notes?: string | null;
}

export interface UpdateCustomerInput {
  id: number;
  name: string;
  taxId?: string | null;
  email?: string | null;
  phone?: string | null;
  address?: string | null;
  creditLimitCents?: number;
  creditDays?: number;
  notes?: string | null;
}

export interface RemoteCustomerCreditSale {
  id: string;
  folio: string;
  cashierName?: string | null;
  cajaNombre?: string | null;
  totalCents: number;
  creditAmountCents: number;
  createdAt: string;
  concepto: string;
  itemsCount?: number;
  items?: CustomerSaleItem[];
}

export interface RemoteCustomerPayment {
  id: string;
  folio: string;
  cashierName?: string | null;
  cajaNombre?: string | null;
  amountCents: number;
  method: string;
  createdAt: string;
  notes?: string | null;
}

export interface CustomerRemoteMovements {
  currentBalanceCents: number;
  creditLimitCents: number;
  isCreditBlocked: boolean;
  creditSales: RemoteCustomerCreditSale[];
  payments: RemoteCustomerPayment[];
}

export interface RecordCustomerPaymentInput {
  customerId: number;
  userId: number;
  paymentMethodId?: string | null;
  method: string;
  amountCents: number;
  reference?: string | null;
  notes?: string | null;
  clientTxId?: string;
}

export interface CustomerPayment {
  id: number;
  folio: string;
  customerId: number;
  customerName: string;
  sessionId?: number | null;
  userId: number;
  cashierName?: string | null;
  paymentMethodId?: string | null;
  method?: string | null;
  amountCents: number;
  previousBalanceCents: number;
  newBalanceCents: number;
  reference?: string | null;
  notes?: string | null;
  createdAt: string;
}

export interface CustomerSaleItem {
  id: number;
  productId?: number | null;
  sku?: string | null;
  barcode?: string | null;
  unit?: string | null;
  description: string;
  quantity: number;
  unitPriceCents: number;
  discountCents: number;
  totalCents: number;
}

export interface CustomerCreditSale {
  id: number;
  folio: string;
  customerId: number;
  cashierName?: string | null;
  subtotalCents: number;
  discountCents: number;
  taxCents: number;
  totalCents: number;
  creditAmountCents: number;
  otherPaymentsCents: number;
  returnStatus: "none" | "partial" | "total" | string;
  returnedCents: number;
  createdAt: string;
  itemsCount: number;
  items: CustomerSaleItem[];
}

/** Componente integrante de un combo/kit (receta local). */
export interface ProductComponent {
  id: number;
  parentProductId: number;
  childProductId: number;
  childName: string;
  childSku: string;
  childBarcode?: string | null;
  childStock: number;
  childUnit: string;
  childPriceCents: number;
  childCostCents: number;
  quantity: number;
  orderIndex: number;
}

export interface SaveProductComponentItem {
  childProductId: number;
  quantity: number;
  orderIndex?: number;
}

// ---------- Licencia ----------
export interface PlanInfo {
  plan_type: string; // "free" | "pro" | "enterprise"
  plan_expiration?: string; // ISO‑8601 date string
  plan_code?: string; // legacy code
  version: string;
  permite_sync_cloud: boolean;
  is_paired: boolean;
}

// ---------- Importación / Exportación Excel (Eleventa & Metahabi) ----------
export interface ParsedImportRow {
  rowNumber: number;
  code: string;
  barcode: string | null;
  name: string;
  costCents: number;
  priceCents: number;
  wholesalePriceCents: number;
  stock: number;
  minStock: number;
  maxStock: number;
  department: string;
  unit: string;
  taxRateBp: number;
  status: "new" | "existing" | "new_zero_stock" | "invalid";
  warnings: string[];
}

export interface ImportPreviewResult {
  detectedFormat: string;
  totalRows: number;
  validRows: number;
  newWithStockCount: number;
  newZeroStockCount: number;
  existingCount: number;
  invalidCount: number;
  costWarningCount: number;
  newDepartments: string[];
  sampleRows: ParsedImportRow[];
}

export interface ImportOptionsInput {
  updateExisting: boolean;
  overwriteExistingStock: boolean;
  zeroStockPolicy: "local_only" | "skip" | "set_one";
  userId?: number;
}

export interface ImportExecutionResult {
  createdCount: number;
  updatedCount: number;
  skippedCount: number;
  departmentsCreated: number;
  queuedForErpSync: number;
  localOnlyZeroStock: number;
}

export interface ExportFileResult {
  fileName: string;
  base64Data: string;
  savedPath?: string | null;
  totalExported: number;
}

/* ==============================================================
   Inteligencia y Reportes de Ventas (BI Local Offline-First)
   ============================================================== */

export interface SalesReportFilterInput {
  startDate: string;
  endDate: string;
  prevStartDate?: string;
  prevEndDate?: string;
  prev2StartDate?: string;
  prev2EndDate?: string;
  cashierId?: number;
  categoryName?: string;
  cashSessionId?: number;
}

export interface SalesKpiSummary {
  grossSalesCents: number;
  returnsCents: number;
  netSalesCents: number;
  prevNetSalesCents: number;
  netSalesGrowthBp: number;
  totalCostCents: number;
  estimatedProfitCents: number;
  prevProfitCents: number;
  profitMarginBp: number;
  ticketsCount: number;
  prevTicketsCount: number;
  avgTicketCents: number;
  totalUnitsSold: number;
  returnsCount: number;
  peakHour: number | null;
  peakHourLabel: string;
  peakHourSalesCents: number;
  peakHourTicketsCount: number;
}

export interface HourlySalesBucket {
  hour: number;
  label: string;
  ticketsCount: number;
  totalCents: number;
  profitCents: number;
  unitsSold: number;
}

export interface DailySalesPoint {
  date: string;
  label: string;
  ticketsCount: number;
  totalCents: number;
  profitCents: number;
  returnsCents: number;
}

export interface TopProductStat {
  productId: number | null;
  sku?: string | null;
  barcode?: string | null;
  name: string;
  categoryName: string;
  unit: string;
  imageUrl?: string | null;
  imageLocalPath?: string | null;
  unitsSold: number;
  revenueCents: number;
  costCents: number;
  profitCents: number;
  marginBp: number;
  shareBp: number;
}

export interface CategorySalesStat {
  categoryName: string;
  unitsSold: number;
  ticketsCount: number;
  revenueCents: number;
  profitCents: number;
  shareBp: number;
}

export interface PaymentMethodStat {
  methodCode: string;
  methodName: string;
  transactionsCount: number;
  totalCents: number;
  shareBp: number;
}

export interface CashierSalesStat {
  userId: number | null;
  cashierName: string;
  ticketsCount: number;
  netSalesCents: number;
  avgTicketCents: number;
  shareBp: number;
}

export interface ForecastSeriesPoint {
  label: string;
  salesCents: number;
  isProjected: boolean;
}

export interface SalesForecastSummary {
  projectedSalesCents: number;
  conservativeSalesCents: number;
  optimisticSalesCents: number;
  projectedProfitCents: number;
  projectedTicketsCount: number;
  targetRateCents: number;
  targetRateLabel: string;
  expectedGrowthBp: number;
  confidenceLabel: "Alta" | "Media" | "En aprendizaje" | string;
  series: ForecastSeriesPoint[];
}

export interface SalesAnalyticsReport {
  startDate: string;
  endDate: string;
  kpis: SalesKpiSummary;
  forecast: SalesForecastSummary;
  hourlyDistribution: HourlySalesBucket[];
  dailyTrend: DailySalesPoint[];
  topProducts: TopProductStat[];
  topCategories: CategorySalesStat[];
  paymentMethods: PaymentMethodStat[];
  cashierBreakdown: CashierSalesStat[];
}

/* ==============================================================
   Módulo de Pedidos a Proveedores y Proyección en Unidades Netas
   ============================================================== */

export interface Supplier {
  id: string;
  nit: string;
  name: string;
  phone: string | null;
  cellphone: string | null;
  whatsapp: string | null;
  email: string | null;
  contact: string | null;
  active: boolean;
}

export interface ProjectionItem {
  localProductId: number | null;
  erpProductId: string | null;
  sku: string;
  barcode: string | null;
  name: string;
  unit: string;
  costCents: number;
  currentStock: number;
  inTransitUnits: number;
  soldInPeriod: number;
  dailySales: number;
  projectedBaseUnits: number;
  bufferUnits: number;
  suggestedUnits: number;
  daysOfStock: number;
  trendPct?: number;
  confidence?: "alta" | "media" | "baja" | string;
  expirationDate?: string | null;
  shelfLifeDays?: number | null;
  supplierIds: string[];
}

export interface DailySalesPointOrder {
  date: string;
  weekday: number;
  unitsSold: number;
}

export interface ProductSalesHistoryInput {
  localProductId?: number | null;
  erpProductId?: string | null;
  sku: string;
  warehouseId?: string;
  coverageDays?: number;
  bufferPct?: number;
}

export interface ProductSalesHistoryResponse {
  source: "cloud_all_registers" | "local_offline" | string;
  erpProductId: string | null;
  sku: string;
  name: string;
  unit: string;
  currentStock: number;
  inTransitUnits: number;
  totalSold7d: number;
  totalSold14d: number;
  totalSold30d: number;
  totalSold60d: number;
  peakDate: string | null;
  peakUnits: number;
  activeDays: number;
  dailySales: number;
  trendPct: number;
  confidence: "alta" | "media" | "baja" | string;
  projectedBaseUnits: number;
  bufferUnits: number;
  suggestedUnits: number;
  daysOfStock: number;
  weekdayFactors: number[];
  dailyPoints: DailySalesPointOrder[];
}

export interface PurchaseProjectionResponse {
  source: "cloud_all_registers" | "local_offline" | string;
  historyDays: number;
  coverageDays: number;
  bufferPct: number;
  warehouseId: string;
  items: ProjectionItem[];
}

export interface ProjectionFilterInput {
  warehouseId?: string;
  historyDays?: number;
  coverageDays?: number;
  bufferPct?: number;
}

export interface PurchaseOrderItemInput {
  productId?: number | null;
  erpProductId?: string | null;
  sku: string;
  name: string;
  stockAtOrder: number;
  dailySales: number;
  suggestedUnits: number;
  orderedUnits: number;
  unitCostCents: number;
}

export interface CreatePurchaseOrderInput {
  supplierId?: string | null;
  supplierName: string;
  warehouseId?: string | null;
  warehouseName?: string | null;
  status?: "BORRADOR" | "PROGRAMADO" | "ENVIADO" | "RECIBIDO" | "CANCELADO";
  historyDays: number;
  coverageDays: number;
  bufferPct: number;
  notes?: string | null;
  items: PurchaseOrderItemInput[];
}

export interface PurchaseOrderItem {
  id: number;
  productId: number | null;
  erpProductId: string | null;
  sku: string;
  name: string;
  stockAtOrder: number;
  dailySales: number;
  suggestedUnits: number;
  orderedUnits: number;
  receivedUnits: number;
  unitCostCents: number;
  subtotalCents: number;
}

export interface PurchaseOrder {
  id: number;
  erpId: string | null;
  folio: string;
  supplierId: string | null;
  supplierName: string;
  warehouseId: string | null;
  warehouseName: string | null;
  status: string;
  historyDays: number;
  coverageDays: number;
  bufferPct: number;
  totalUnits: number;
  totalEstimatedCents: number;
  notes: string | null;
  scheduledOrderDate: string | null;
  createdAt: string;
  receivedAt: string | null;
  synced: boolean;
  items: PurchaseOrderItem[];
}

export interface ReceiveOrderItemInput {
  orderItemId?: number | null;
  productId?: number | null;
  erpProductId?: string | null;
  sku: string;
  name: string;
  receivedUnits: number;
  unitCostCents: number;
}

export interface ReceivePurchaseOrderInput {
  orderId: number;
  items: ReceiveOrderItemInput[];
  closeOrder: boolean;
}

