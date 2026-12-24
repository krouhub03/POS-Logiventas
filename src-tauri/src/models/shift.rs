use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CashShift {
    pub id: i64,
    pub folio: String,
    pub user_id: i64,
    pub user_name: Option<String>,
    pub opened_at: String,
    pub closed_at: Option<String>,
    pub opening_cents: i64,
    pub closing_cents: Option<i64>,
    pub expected_cents: Option<i64>,
    pub declared_cents: Option<i64>,
    pub difference_cents: Option<i64>,
    pub notes: Option<String>,
    pub status: String, // "open" | "closed"
    pub erp_turno_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenShiftInput {
    pub opening_cents: i64,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseShiftInput {
    pub declared_cents: i64,
    pub notes: Option<String>,
    #[serde(default)]
    pub payment_reconciliation: Vec<CloseShiftPaymentInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseShiftPaymentInput {
    pub code: String,
    pub declared_cents: i64,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CashMovementDto {
    pub id: i64,
    pub client_tx_id: String,
    pub folio: String,
    pub cash_session_id: i64,
    pub folio_turno: String,
    pub user_id: i64,
    pub erp_user_id: Option<String>,
    pub cashier_name: String,
    pub kind: String,     // "IN" | "OUT"
    pub category: String, // "REFUERZO_BASE" | "OTRO_INGRESO" | "SANGRIA" | "GASTO_MENOR" | "PAGO_PROVEEDOR"
    pub amount_cents: i64,
    pub reason: String,
    pub third_party: Option<String>,
    pub reference: Option<String>,
    pub status: String, // "ACTIVE" | "VOIDED"
    pub voided_by_user_id: Option<i64>,
    pub voided_by_name: Option<String>,
    pub voided_reason: Option<String>,
    pub voided_at: Option<String>,
    pub created_at: String,
    pub synced: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCashMovementInput {
    pub user_id: i64,
    pub kind: String,
    pub category: String,
    pub amount_cents: i64,
    pub reason: String,
    pub third_party: Option<String>,
    pub reference: Option<String>,
    pub allow_overdraw: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoidCashMovementInput {
    pub movement_id: i64,
    pub user_id: i64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftPaymentBreakdown {
    pub code: String,
    pub name: String,
    pub payment_type: String,
    pub amount_cents: i64,
    pub tx_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftPaymentReconciliation {
    pub code: String,
    pub name: String,
    pub payment_type: String,
    pub expected_cents: i64,
    pub declared_cents: i64,
    pub difference_cents: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftCashierSummary {
    pub user_id: Option<i64>,
    pub user_name: String,
    pub sales_count: i64,
    pub total_sales_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftSummary {
    pub shift_id: i64,
    pub folio: String,
    pub opened_at: String,
    pub user_name: String,
    pub opening_cents: i64,
    pub sales_count: i64,
    pub total_sales_cents: i64,
    pub cash_sales_cents: i64,
    pub card_sales_cents: i64,
    pub transfer_sales_cents: i64,
    #[serde(default)]
    pub credit_sales_cents: i64,
    pub other_sales_cents: i64,
    pub customer_payments_cash_cents: i64,
    pub customer_payments_other_cents: i64,
    #[serde(default)]
    pub cash_returns_cents: i64,
    #[serde(default)]
    pub returns_count: i64,
    #[serde(default)]
    pub cash_in_cents: i64,
    #[serde(default)]
    pub cash_out_cents: i64,
    #[serde(default)]
    pub cash_in_count: i64,
    #[serde(default)]
    pub cash_out_count: i64,
    #[serde(default)]
    pub voided_movements_count: i64,
    #[serde(default)]
    pub manual_drawer_opens: i64,
    pub total_tax_cents: i64,
    pub expected_cash_cents: i64,
    #[serde(default)]
    pub payment_breakdown: Vec<ShiftPaymentBreakdown>,
    #[serde(default)]
    pub cashier_sales: Vec<ShiftCashierSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShiftZReport {
    pub shift: CashShift,
    pub summary: ShiftSummary,
    #[serde(default)]
    pub movements: Vec<CashMovementDto>,
    #[serde(default)]
    pub payment_reconciliation: Vec<ShiftPaymentReconciliation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TodayShiftOpenContext {
    pub closed_shifts_today_count: i64,
    pub last_closed_folio: Option<String>,
    pub last_closed_declared_cents: Option<i64>,
    pub last_closed_opening_cents: Option<i64>,
}
