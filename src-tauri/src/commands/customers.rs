use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;
use crate::db::Db;
use crate::erp_client::get_setting;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerDto {
    pub id: i64,
    pub erp_id: Option<String>,
    pub name: String,
    pub tax_id: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub credit_limit_cents: i64,
    pub current_balance_cents: i64,
    pub is_credit_blocked: bool,
    pub credit_days: i32,
    pub notes: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCustomerInput {
    pub name: String,
    pub tax_id: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub credit_limit_cents: Option<i64>,
    pub credit_days: Option<i32>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCustomerCreditInput {
    pub id: i64,
    pub credit_limit_cents: i64,
    pub is_credit_blocked: bool,
    pub credit_days: i32,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCustomerInput {
    pub id: i64,
    pub name: String,
    pub tax_id: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub credit_limit_cents: Option<i64>,
    pub credit_days: Option<i32>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCustomerCreditSaleDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub folio: String,
    #[serde(default)]
    pub cashier_name: Option<String>,
    #[serde(default)]
    pub caja_nombre: Option<String>,
    #[serde(default)]
    pub total_cents: i64,
    #[serde(default)]
    pub credit_amount_cents: i64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub concepto: String,
    #[serde(default)]
    pub items_count: i64,
    #[serde(default)]
    pub items: Vec<CustomerSaleItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCustomerPaymentDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub folio: String,
    #[serde(default)]
    pub cashier_name: Option<String>,
    #[serde(default)]
    pub caja_nombre: Option<String>,
    #[serde(default)]
    pub amount_cents: i64,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerRemoteMovementsDto {
    #[serde(default)]
    pub current_balance_cents: i64,
    #[serde(default)]
    pub credit_limit_cents: i64,
    #[serde(default)]
    pub is_credit_blocked: bool,
    #[serde(default)]
    pub credit_sales: Vec<RemoteCustomerCreditSaleDto>,
    #[serde(default)]
    pub payments: Vec<RemoteCustomerPaymentDto>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordCustomerPaymentInput {
    pub customer_id: i64,
    pub user_id: i64,
    pub payment_method_id: Option<String>,
    pub method: String,
    pub amount_cents: i64,
    pub reference: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub client_tx_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerPaymentDto {
    pub id: i64,
    pub folio: String,
    pub customer_id: i64,
    pub customer_name: String,
    pub session_id: Option<i64>,
    pub user_id: i64,
    pub cashier_name: Option<String>,
    pub payment_method_id: Option<String>,
    pub method: Option<String>,
    pub amount_cents: i64,
    pub previous_balance_cents: i64,
    pub new_balance_cents: i64,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerSaleItemDto {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub product_id: Option<i64>,
    #[serde(default)]
    pub sku: Option<String>,
    #[serde(default)]
    pub barcode: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub quantity: f64,
    #[serde(default)]
    pub unit_price_cents: i64,
    #[serde(default)]
    pub discount_cents: i64,
    #[serde(default)]
    pub total_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerCreditSaleDto {
    pub id: i64,
    pub folio: String,
    pub customer_id: i64,
    pub cashier_name: Option<String>,
    pub subtotal_cents: i64,
    pub discount_cents: i64,
    pub tax_cents: i64,
    pub total_cents: i64,
    pub credit_amount_cents: i64,
    pub other_payments_cents: i64,
    pub return_status: String,
    pub returned_cents: i64,
    pub created_at: String,
    pub items_count: i64,
    pub items: Vec<CustomerSaleItemDto>,
}

const CUSTOMER_COLUMNS: &str = 
    "id, erp_id, name, tax_id, email, phone, address, credit_limit_cents, current_balance_cents, is_credit_blocked, credit_days, notes, active";

fn map_customer(row: &rusqlite::Row<'_>) -> rusqlite::Result<CustomerDto> {
    let is_blocked_int: i32 = row.get(9).unwrap_or(0);
    let active_int: i32 = row.get(12).unwrap_or(1);
    Ok(CustomerDto {
        id: row.get(0)?,
        erp_id: row.get(1)?,
        name: row.get(2)?,
        tax_id: row.get(3)?,
        email: row.get(4)?,
        phone: row.get(5)?,
        address: row.get(6)?,
        credit_limit_cents: row.get(7).unwrap_or(0),
        current_balance_cents: row.get(8).unwrap_or(0),
        is_credit_blocked: is_blocked_int == 1,
        credit_days: row.get(10).unwrap_or(30),
        notes: row.get(11)?,
        active: active_int == 1,
    })
}

#[tauri::command]
pub async fn get_customers(db: State<'_, Db>) -> Result<Vec<CustomerDto>, String> {
    let conn = db.read_conn().map_err(|e| e.to_string())?;
    let sql = format!(
        "SELECT {CUSTOMER_COLUMNS} FROM customers WHERE active = 1 ORDER BY name ASC"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], map_customer).map_err(|e| e.to_string())?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| e.to_string())?);
    }
    Ok(list)
}

#[tauri::command]
pub async fn search_customers(
    db: State<'_, Db>,
    query: String,
) -> Result<Vec<CustomerDto>, String> {
    let conn = db.read_conn().map_err(|e| e.to_string())?;
    let search_term = format!("%{}%", query.trim());
    let sql = format!(
        "SELECT {CUSTOMER_COLUMNS} FROM customers \
         WHERE active = 1 AND (name LIKE ?1 OR tax_id LIKE ?1 OR phone LIKE ?1) \
         ORDER BY name ASC"
    );

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([&search_term], map_customer).map_err(|e| e.to_string())?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| e.to_string())?);
    }
    Ok(list)
}

#[tauri::command]
pub async fn get_customer(db: State<'_, Db>, id: i64) -> Result<CustomerDto, String> {
    let conn = db.read_conn().map_err(|e| e.to_string())?;
    let sql = format!("SELECT {CUSTOMER_COLUMNS} FROM customers WHERE id = ?1");
    conn.query_row(&sql, params![id], map_customer)
        .map_err(|e| format!("Cliente con ID {} no encontrado: {}", id, e))
}

#[tauri::command]
pub async fn create_customer(
    db: State<'_, Db>,
    input: CreateCustomerInput,
) -> Result<CustomerDto, String> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err("El nombre del cliente es obligatorio".to_string());
    }
    if let Some(limit) = input.credit_limit_cents {
        if limit < 0 {
            return Err("El cupo de crédito no puede ser negativo".to_string());
        }
    }
    if let Some(days) = input.credit_days {
        if days < 1 {
            return Err("El plazo de crédito debe ser de al menos 1 día".to_string());
        }
    }

    let conn = db.conn().map_err(|e| e.to_string())?;
    let credit_limit = input.credit_limit_cents.unwrap_or(0);
    let credit_days = input.credit_days.unwrap_or(30);
    let clean_tax_id = input.tax_id.as_deref().map(str::trim).filter(|s| !s.is_empty());

    // Si ya existe localmente un cliente con el mismo documento, actualizarlo en lugar de duplicar
    let existing_by_tax: Option<(i64, Option<String>, i64, bool)> = if let Some(tid) = clean_tax_id {
        conn.query_row(
            "SELECT id, erp_id, current_balance_cents, is_credit_blocked FROM customers WHERE tax_id = ?1 LIMIT 1",
            params![tid],
            |r| {
                let blocked_int: i32 = r.get(3).unwrap_or(0);
                Ok((r.get(0)?, r.get(1)?, r.get(2).unwrap_or(0), blocked_int == 1))
            },
        )
        .ok()
    } else {
        None
    };

    let (customer_id, erp_id, current_balance_cents, is_credit_blocked) = if let Some((existing_id, existing_erp_id, bal, blocked)) = existing_by_tax {
        conn.execute(
            "UPDATE customers \
             SET name = ?1, email = COALESCE(?2, email), phone = COALESCE(?3, phone), \
                 address = COALESCE(?4, address), credit_limit_cents = ?5, credit_days = ?6, \
                 notes = COALESCE(?7, notes), active = 1 \
             WHERE id = ?8",
            params![
                name,
                input.email.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                input.phone.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                input.address.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                credit_limit,
                credit_days,
                input.notes.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                existing_id,
            ],
        )
        .map_err(|e| format!("Error actualizando cliente existente: {}", e))?;
        (existing_id, existing_erp_id, bal, blocked)
    } else {
        conn.execute(
            "INSERT INTO customers (name, tax_id, email, phone, address, credit_limit_cents, current_balance_cents, is_credit_blocked, credit_days, notes, active) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, ?7, ?8, 1)",
            params![
                name,
                clean_tax_id,
                input.email.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                input.phone.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                input.address.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                credit_limit,
                credit_days,
                input.notes.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            ],
        )
        .map_err(|e| format!("Error guardando cliente: {}", e))?;
        (conn.last_insert_rowid(), None, 0, false)
    };

    // Encolar en sync_queue para sincronización con el ERP Megalider
    let payload = serde_json::json!({
        "localId": customer_id,
        "erpId": erp_id,
        "name": name,
        "taxId": clean_tax_id,
        "email": input.email,
        "phone": input.phone,
        "address": input.address,
        "creditLimitCents": credit_limit,
        "creditDays": credit_days,
        "notes": input.notes,
        "active": true
    });

    let _ = conn.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status) \
         VALUES ('customer', ?1, ?2, 'pending')",
        params![customer_id, payload.to_string()],
    );

    Ok(CustomerDto {
        id: customer_id,
        erp_id,
        name,
        tax_id: clean_tax_id.map(str::to_string),
        email: input.email,
        phone: input.phone,
        address: input.address,
        credit_limit_cents: credit_limit,
        current_balance_cents,
        is_credit_blocked,
        credit_days,
        notes: input.notes,
        active: true,
    })
}

#[tauri::command]
pub async fn update_customer_credit(
    db: State<'_, Db>,
    input: UpdateCustomerCreditInput,
) -> Result<CustomerDto, String> {
    if input.credit_limit_cents < 0 {
        return Err("El cupo de crédito no puede ser negativo".to_string());
    }
    if input.credit_days < 1 {
        return Err("El plazo de crédito debe ser de al menos 1 día".to_string());
    }
    let conn = db.conn().map_err(|e| e.to_string())?;

    conn.execute(
        "UPDATE customers \
         SET credit_limit_cents = ?1, is_credit_blocked = ?2, credit_days = ?3, notes = ?4 \
         WHERE id = ?5",
        params![
            input.credit_limit_cents,
            if input.is_credit_blocked { 1 } else { 0 },
            input.credit_days,
            input.notes.as_deref().map(str::trim),
            input.id
        ],
    )
    .map_err(|e| format!("Error actualizando crédito del cliente: {}", e))?;

    let sql = format!("SELECT {CUSTOMER_COLUMNS} FROM customers WHERE id = ?1");
    let updated = conn
        .query_row(&sql, params![input.id], map_customer)
        .map_err(|e| format!("Error consultando cliente actualizado: {}", e))?;

    // Encolar actualización de cupo/plazo en sync_queue hacia el ERP
    let payload = serde_json::json!({
        "localId": updated.id,
        "erpId": updated.erp_id,
        "name": updated.name,
        "taxId": updated.tax_id,
        "email": updated.email,
        "phone": updated.phone,
        "address": updated.address,
        "creditLimitCents": updated.credit_limit_cents,
        "creditDays": updated.credit_days,
        "isCreditBlocked": updated.is_credit_blocked,
        "notes": updated.notes,
        "active": updated.active
    });

    let _ = conn.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status) \
         VALUES ('customer', ?1, ?2, 'pending')",
        params![updated.id, payload.to_string()],
    );

    Ok(updated)
}

fn payment_serial_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[tauri::command]
pub async fn record_customer_payment(
    db: State<'_, Db>,
    erp_client: State<'_, crate::erp_client::ErpClient>,
    input: RecordCustomerPaymentInput,
) -> Result<CustomerPaymentDto, String> {
    // Serializar llamadas concurrentes al registro de abonos para evitar condiciones de carrera
    // durante las esperas de red previas a la transacción SQLite (hasta 8s).
    let _guard = payment_serial_lock().lock().await;

    // 1. Empujar primero cualquier venta fiada o abono pendiente en el outbox local (timeout acotado)
    //    para que ventas recién hechas ya estén reflejadas en el ERP antes de consultar el saldo vivo.
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        crate::commands::sync::outbox::dispatch_outbox_internal(&db),
    )
    .await;

    // 2. Validación anti-doble-cobro multi-caja: refrescar el saldo vivo del ERP (timeout 4s).
    //    Si otra caja acaba de cobrarle al cliente, recibiremos saldo = $0 y bloquearemos el doble cobro.
    //    Si no hay conectividad, continúa en modo Offline-First con el saldo local.
    let local_target = format!("local:{}", input.customer_id);
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        fetch_and_cache_customer_remote_movements(&db, &erp_client, &local_target),
    )
    .await;

    let mut conn = db.conn().map_err(|e| e.to_string())?;
    record_customer_payment_in_conn(&mut conn, input)
}

/// Calcula el saldo deudor efectivo en centavos enteros bajo una única fuente de verdad determinista:
/// - Con saldo remoto conocido del ERP: max(0, erp_balance + ventas_fiadas_pendientes_outbox - abonos_y_devoluciones_pendientes_outbox)
/// - Sin caché remota (modo offline puro): `customers.current_balance_cents`
///
/// Jamás recalcula sobre el historial completo de compras/abonos anteriores, garantizando que
/// carteras iniciales migradas o abonos históricos sobrantes nunca borren deudas nuevas legítimas.
pub fn reconcile_local_customer_balance(conn: &rusqlite::Connection, customer_id: i64) -> i64 {
    let db_balance: i64 = conn
        .query_row(
            "SELECT COALESCE(current_balance_cents, 0) FROM customers WHERE id = ?1",
            params![customer_id],
            |r| r.get(0),
        )
        .unwrap_or(0)
        .max(0);

    let cache_key = format!("customer_remote_movements_{}", customer_id);
    let cached_str = match get_setting(conn, &cache_key) {
        Some(s) => s,
        None => return db_balance,
    };

    let cached_val: serde_json::Value = match serde_json::from_str(&cached_str) {
        Ok(v) => v,
        Err(_) => return db_balance,
    };

    let remote_balance = cached_val["currentBalanceCents"].as_i64().unwrap_or(0).max(0);

    // Calcular únicamente los deltas locales aún NO sincronizados al ERP (`sync_queue` en pending / in_flight)
    let mut pending_credit_sales_cents: i64 = 0;
    if let Ok(mut stmt) = conn.prepare(
        "SELECT payload FROM sync_queue WHERE entity_type = 'sale' AND status IN ('pending', 'in_flight')",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for payload_str in rows.flatten() {
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&payload_str) {
                    if parsed["customerId"].as_i64() == Some(customer_id) {
                        if let Some(payments) = parsed["payments"].as_array() {
                            for p in payments {
                                let m = p["method"].as_str().unwrap_or_default().to_lowercase();
                                let erp = p["erpCode"].as_str().unwrap_or_default().to_uppercase();
                                let is_credit = m == "credit"
                                    || erp == "CREDITO"
                                    || erp.contains("CREDITO")
                                    || m.contains("credito")
                                    || m.contains("crédito")
                                    || m.contains("fiar")
                                    || m.contains("cartera");
                                if is_credit {
                                    pending_credit_sales_cents += p["amountCents"].as_i64().unwrap_or(0).max(0);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut pending_payments_cents: i64 = 0;
    if let Ok(mut stmt) = conn.prepare(
        "SELECT payload FROM sync_queue WHERE entity_type = 'customer_payment' AND status IN ('pending', 'in_flight')",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for payload_str in rows.flatten() {
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&payload_str) {
                    if parsed["customerId"].as_i64() == Some(customer_id) {
                        pending_payments_cents += parsed["amountCents"].as_i64().unwrap_or(0).max(0);
                    }
                }
            }
        }
    }

    let mut pending_returns_cents: i64 = 0;
    if let Ok(mut stmt) = conn.prepare(
        "SELECT payload FROM sync_queue WHERE entity_type = 'sale_return' AND status IN ('pending', 'in_flight')",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for payload_str in rows.flatten() {
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&payload_str) {
                    if parsed["customerId"].as_i64() == Some(customer_id)
                        && parsed["refundMethod"]
                            .as_str()
                            .unwrap_or_default()
                            .eq_ignore_ascii_case("credit_balance")
                    {
                        pending_returns_cents += parsed["totalCents"].as_i64().unwrap_or(0).max(0);
                    }
                }
            }
        }
    }

    (remote_balance + pending_credit_sales_cents - pending_payments_cents - pending_returns_cents).max(0)
}

/// Actualiza el saldo ERP almacenado en `customer_remote_movements_{customer_id}` (si existe caché)
/// aplicando un delta entero en centavos cuando una venta fiada (+), abono (-) o devolución por cruce (-)
/// pasa de `pending` a `synced` en el outbox, manteniendo continuo el invariante `remote_balance + pending_deltas`.
pub fn apply_delta_to_cached_remote_balance(
    conn: &rusqlite::Connection,
    customer_id: i64,
    delta_cents: i64,
) {
    if customer_id <= 0 || delta_cents == 0 {
        return;
    }
    let cache_key = format!("customer_remote_movements_{}", customer_id);
    let Some(cached_str) = get_setting(conn, &cache_key) else {
        return;
    };
    let Ok(mut cached_val) = serde_json::from_str::<serde_json::Value>(&cached_str) else {
        return;
    };
    let prev = cached_val["currentBalanceCents"].as_i64().unwrap_or(0).max(0);
    let next = (prev + delta_cents).max(0);
    cached_val["currentBalanceCents"] = serde_json::json!(next);
    let _ = conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![cache_key, cached_val.to_string()],
    );
}

/// Sincroniza el saldo/cupo/bloqueo del ERP dentro del caché `customer_remote_movements_{customer_id}`
/// (si el caché existe) al recibir una actualización desde `/api/pos/v1/sync/clientes`.
pub fn sync_cached_remote_balance_fields(
    conn: &rusqlite::Connection,
    customer_id: i64,
    erp_balance_cents: i64,
    credit_limit_cents: Option<i64>,
    is_credit_blocked: Option<bool>,
) {
    if customer_id <= 0 {
        return;
    }
    let cache_key = format!("customer_remote_movements_{}", customer_id);
    let Some(cached_str) = get_setting(conn, &cache_key) else {
        return;
    };
    let Ok(mut cached_val) = serde_json::from_str::<serde_json::Value>(&cached_str) else {
        return;
    };
    cached_val["currentBalanceCents"] = serde_json::json!(erp_balance_cents.max(0));
    if let Some(limit) = credit_limit_cents {
        cached_val["creditLimitCents"] = serde_json::json!(limit.max(0));
    }
    if let Some(blocked) = is_credit_blocked {
        cached_val["isCreditBlocked"] = serde_json::json!(blocked);
    }
    let _ = conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![cache_key, cached_val.to_string()],
    );
}

fn infer_payment_method_type(code_or_id: Option<&str>, name: &str) -> String {
    let combined = format!(
        "{} {}",
        code_or_id.unwrap_or_default().to_lowercase(),
        name.to_lowercase()
    );
    if combined.contains("cash") || combined.contains("efectivo") {
        "EFECTIVO".to_string()
    } else if combined.contains("card")
        || combined.contains("tarjeta")
        || combined.contains("datafono")
        || combined.contains("datáfono")
    {
        "TARJETA".to_string()
    } else if combined.contains("nequi")
        || combined.contains("daviplata")
        || combined.contains("digital")
        || combined.contains("qr")
    {
        "DIGITAL".to_string()
    } else {
        "BANCO".to_string()
    }
}

fn load_customer_payment_by_id(
    conn: &rusqlite::Connection,
    payment_id: i64,
) -> Result<CustomerPaymentDto, String> {
    conn.query_row(
        "SELECT cp.id, cp.folio, cp.customer_id, c.name, cp.session_id, cp.user_id, u.full_name, \
                cp.payment_method_id, COALESCE(pm.name, cp.method_name, 'Efectivo'), cp.amount_cents, \
                cp.previous_balance_cents, cp.new_balance_cents, cp.reference, cp.notes, \
                COALESCE(datetime(cp.created_at, 'localtime'), cp.created_at) \
         FROM customer_payments cp \
         JOIN customers c ON c.id = cp.customer_id \
         LEFT JOIN users u ON u.id = cp.user_id \
         LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id \
         WHERE cp.id = ?1",
        params![payment_id],
        |r| {
            Ok(CustomerPaymentDto {
                id: r.get(0)?,
                folio: r.get(1)?,
                customer_id: r.get(2)?,
                customer_name: r.get(3)?,
                session_id: r.get(4)?,
                user_id: r.get(5)?,
                cashier_name: r.get(6)?,
                payment_method_id: r.get(7)?,
                method: r.get(8)?,
                amount_cents: r.get(9)?,
                previous_balance_cents: r.get(10)?,
                new_balance_cents: r.get(11)?,
                reference: r.get(12)?,
                notes: r.get(13)?,
                created_at: r.get(14)?,
            })
        },
    )
    .map_err(|e| format!("Error consultando recibo de abono existente {}: {}", payment_id, e))
}

pub fn record_customer_payment_in_conn(
    conn: &mut rusqlite::Connection,
    input: RecordCustomerPaymentInput,
) -> Result<CustomerPaymentDto, String> {
    if input.amount_cents <= 0 {
        return Err("El monto del abono debe ser mayor a 0".into());
    }

    let clean_client_tx_id: Option<String> = input
        .client_tx_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let tx = conn.transaction().map_err(|e| e.to_string())?;

    // 0. Idempotencia estricta por client_tx_id (anti-replay / reintentos)
    if let Some(ref tx_id) = clean_client_tx_id {
        let existing_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM customer_payments WHERE client_tx_id = ?1 LIMIT 1",
                params![tx_id],
                |r| r.get(0),
            )
            .ok();
        if let Some(eid) = existing_id {
            eprintln!(
                "[record_customer_payment] Idempotencia activada: abono existente id={} para client_tx_id={}",
                eid, tx_id
            );
            return load_customer_payment_by_id(&tx, eid);
        }
    }

    // 0.5 Protección anti-ráfaga: evitar doble registro idéntico del mismo cliente y monto en <= 10s
    // cuando llega sin client_tx_id coincidente (ej. doble envío accidental o ráfaga de clicks)
    let recent_dup_folio: Option<String> = tx
        .query_row(
            "SELECT folio FROM customer_payments \
             WHERE customer_id = ?1 AND amount_cents = ?2 \
               AND created_at >= datetime('now', '-10 seconds') \
             ORDER BY id DESC LIMIT 1",
            params![input.customer_id, input.amount_cents],
            |r| r.get(0),
        )
        .ok();
    if let Some(dup_folio) = recent_dup_folio {
        return Err(format!(
            "Ya se registró un abono idéntico por este monto hace unos segundos (Recibo {}). Espere unos instantes antes de registrar otro abono igual.",
            dup_folio
        ));
    }

    // 1. Obtener datos actuales del cliente y reconciliar contra mayor neto local/remoto
    let (customer_name, _raw_db_balance, customer_erp_id, customer_tax_id): (String, i64, Option<String>, Option<String>) = tx
        .query_row(
            "SELECT name, current_balance_cents, erp_id, tax_id FROM customers WHERE id = ?1",
            params![input.customer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| format!("Cliente con ID {} no encontrado", input.customer_id))?;

    let current_balance = reconcile_local_customer_balance(&tx, input.customer_id);

    if current_balance <= 0 {
        return Err(format!(
            "El cliente '{}' no tiene saldo pendiente por cobrar (Saldo actual: $0.00)",
            customer_name
        ));
    }

    if input.amount_cents > current_balance {
        return Err(format!(
            "El abono (${:.2}) no puede superar la deuda actual del cliente '{}' (${:.2})",
            input.amount_cents as f64 / 100.0,
            customer_name,
            current_balance as f64 / 100.0
        ));
    }

    let previous_balance_cents = current_balance;
    let new_balance_cents = previous_balance_cents - input.amount_cents;

    // 2. Exigir turno de caja abierto para evitar recaudos huérfanos fuera del Z-Report
    let (active_shift_id, active_shift_folio, active_shift_erp_id): (i64, String, Option<String>) = tx
        .query_row(
            "SELECT id, folio, erp_turno_id FROM cash_sessions WHERE status = 'open' ORDER BY opened_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| {
            "No hay un turno de caja abierto. Debe abrir turno antes de registrar abonos de cartera."
                .to_string()
        })?;

    // Resolver user_id válido en users con fallback seguro al operador del turno o primer usuario activo
    let resolved_user_id: i64 = tx
        .query_row("SELECT id FROM users WHERE id = ?1 LIMIT 1", params![input.user_id], |r| r.get(0))
        .ok()
        .or_else(|| {
            tx.query_row(
                "SELECT u.id FROM cash_sessions cs JOIN users u ON u.id = cs.user_id WHERE cs.id = ?1 LIMIT 1",
                params![active_shift_id],
                |r| r.get(0),
            )
            .ok()
        })
        .or_else(|| {
            tx.query_row("SELECT id FROM users WHERE active = 1 ORDER BY id ASC LIMIT 1", [], |r| r.get(0)).ok()
        })
        .ok_or_else(|| "No se encontró un operador válido en la terminal para registrar el abono".to_string())?;

    // 3. Generar folio único e irrepetible incluso tras reinstalación o desvinculación de caja
    let raw_caja_codigo = get_setting(&tx, "caja_codigo")
        .or_else(|| get_setting(&tx, "terminal_code"))
        .unwrap_or_else(|| "CAJA-01".into());
    let clean_caja: String = raw_caja_codigo
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(14)
        .collect();
    let caja_prefix = if clean_caja.is_empty() {
        "CAJA-01".to_string()
    } else {
        clean_caja
    };

    let stamp: String = tx
        .query_row("SELECT strftime('%Y%m%d%H%M', 'now', 'localtime')", [], |r| r.get(0))
        .unwrap_or_else(|_| "000000000000".into());

    let mut seq: i64 = tx
        .query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM customer_payments", [], |r| r.get(0))
        .unwrap_or(1);

    let folio = loop {
        let candidate = format!("REC-{}-{}-{:04}", caja_prefix, stamp, seq);
        let exists: i64 = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM customer_payments WHERE folio = ?1)",
                params![&candidate],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            break candidate;
        }
        seq += 1;
    };

    // 4. Actualizar el saldo deudor del cliente
    tx.execute(
        "UPDATE customers SET current_balance_cents = ?1 WHERE id = ?2",
        params![new_balance_cents, input.customer_id],
    )
    .map_err(|e| format!("Error actualizando balance de cliente: {}", e))?;

    // Resolver ID, código, nombre y tipo real en payment_methods
    let candidate_pm = input
        .payment_method_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(input.method.trim());

    let pm_row: Option<(String, String, String, String)> = tx
        .query_row(
            "SELECT id, code, name, type FROM payment_methods
             WHERE id = ?1 OR LOWER(code) = LOWER(?1) OR LOWER(erp_code) = LOWER(?1) OR LOWER(name) = LOWER(?1)
             LIMIT 1",
            params![candidate_pm],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();

    let (resolved_pm_id, resolved_pm_code, resolved_pm_name, resolved_pm_type) = match pm_row {
        Some((id, code, name, ptype)) => {
            let clean_name = if name.trim().is_empty() {
                input.method.trim().to_string()
            } else {
                name
            };
            let clean_type = if ptype.trim().is_empty() {
                infer_payment_method_type(Some(&code), &clean_name)
            } else {
                ptype.trim().to_uppercase()
            };
            (Some(id), Some(code), clean_name, clean_type)
        }
        None => {
            let fallback_name = if input.method.trim().is_empty() {
                "Efectivo".to_string()
            } else {
                input.method.trim().to_string()
            };
            let inferred_type = infer_payment_method_type(
                input.payment_method_id.as_deref(),
                &fallback_name,
            );
            (
                None,
                input.payment_method_id.clone(),
                fallback_name,
                inferred_type,
            )
        }
    };

    // 5. Registrar en customer_payments con marca temporal UTC estándar (`datetime('now')`) y client_tx_id único
    tx.execute(
        "INSERT INTO customer_payments (
            folio, customer_id, session_id, user_id, payment_method_id,
            method_name, method_type, amount_cents, previous_balance_cents,
            new_balance_cents, reference, notes, client_tx_id, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, datetime('now'))",
        params![
            folio,
            input.customer_id,
            Some(active_shift_id),
            resolved_user_id,
            resolved_pm_id,
            &resolved_pm_name,
            &resolved_pm_type,
            input.amount_cents,
            previous_balance_cents,
            new_balance_cents,
            input.reference.as_deref().map(str::trim),
            input.notes.as_deref().map(str::trim),
            clean_client_tx_id,
        ],
    )
    .map_err(|e| format!("Error guardando recibo de abono: {}", e))?;

    let payment_id = tx.last_insert_rowid();

    let (created_at_local, created_at_utc_iso): (String, String) = tx
        .query_row(
            "SELECT COALESCE(datetime(created_at, 'localtime'), created_at),
                    strftime('%Y-%m-%dT%H:%M:%SZ', created_at)
             FROM customer_payments WHERE id = ?1",
            params![payment_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|_| ("now".into(), "".into()));

    // Resolver erp_user_id y nombre del cajero si existe
    let (erp_user_id, cashier_name): (Option<String>, Option<String>) = tx
        .query_row(
            "SELECT erp_user_id, full_name FROM users WHERE id = ?1",
            params![resolved_user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((None, None));

    // 6. Encolar en sync_queue para reportar el ingreso a tesorería en el ERP
    let sync_payload = serde_json::json!({
        "localPaymentId": payment_id,
        "clientTxId": clean_client_tx_id,
        "folio": folio,
        "customerId": input.customer_id,
        "customerErpId": customer_erp_id,
        "customerTaxId": customer_tax_id,
        "customerName": customer_name,
        "sessionId": active_shift_id,
        "folioTurno": active_shift_folio,
        "erpTurnoId": active_shift_erp_id,
        "userId": resolved_user_id,
        "erpUserId": erp_user_id,
        "paymentMethodId": resolved_pm_id.as_deref().or(input.payment_method_id.as_deref()),
        "paymentMethodCode": resolved_pm_code,
        "paymentMethodType": resolved_pm_type,
        "method": resolved_pm_name,
        "amountCents": input.amount_cents,
        "previousBalanceCents": previous_balance_cents,
        "newBalanceCents": new_balance_cents,
        "reference": input.reference,
        "notes": input.notes,
        "createdAt": created_at_utc_iso
    });

    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status) \
         VALUES ('customer_payment', ?1, ?2, 'pending')",
        params![payment_id, sync_payload.to_string()],
    )
    .map_err(|e| format!("Error encolando abono para sincronización: {}", e))?;

    tx.commit().map_err(|e| format!("Error consolidando transacción de abono: {}", e))?;

    Ok(CustomerPaymentDto {
        id: payment_id,
        folio,
        customer_id: input.customer_id,
        customer_name,
        session_id: Some(active_shift_id),
        user_id: resolved_user_id,
        cashier_name,
        payment_method_id: resolved_pm_id.or(input.payment_method_id),
        method: Some(resolved_pm_name),
        amount_cents: input.amount_cents,
        previous_balance_cents,
        new_balance_cents,
        reference: input.reference,
        notes: input.notes,
        created_at: created_at_local,
    })
}

#[tauri::command]
pub async fn get_customer_payments(
    db: State<'_, Db>,
    customer_id: i64,
) -> Result<Vec<CustomerPaymentDto>, String> {
    let conn = db.read_conn().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT cp.id, cp.folio, cp.customer_id, c.name, cp.session_id, cp.user_id, u.full_name, \
                    cp.payment_method_id, COALESCE(pm.name, cp.method_name, 'Efectivo'), cp.amount_cents, cp.previous_balance_cents, \
                    cp.new_balance_cents, cp.reference, cp.notes, COALESCE(datetime(cp.created_at, 'localtime'), cp.created_at) \
             FROM customer_payments cp \
             JOIN customers c ON c.id = cp.customer_id \
             LEFT JOIN users u ON u.id = cp.user_id \
             LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id \
             WHERE cp.customer_id = ?1 \
             ORDER BY cp.created_at DESC, cp.id DESC LIMIT 50",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(params![customer_id], |r| {
            Ok(CustomerPaymentDto {
                id: r.get(0)?,
                folio: r.get(1)?,
                customer_id: r.get(2)?,
                customer_name: r.get(3)?,
                session_id: r.get(4)?,
                user_id: r.get(5)?,
                cashier_name: r.get(6)?,
                payment_method_id: r.get(7)?,
                method: r.get(8)?,
                amount_cents: r.get(9)?,
                previous_balance_cents: r.get(10)?,
                new_balance_cents: r.get(11)?,
                reference: r.get(12)?,
                notes: r.get(13)?,
                created_at: r.get(14)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| e.to_string())?);
    }

    let customer_name: String = conn
        .query_row("SELECT name FROM customers WHERE id = ?1", params![customer_id], |r| r.get(0))
        .unwrap_or_default();

    let cache_key = format!("customer_remote_movements_{}", customer_id);
    if let Some(cached_str) = get_setting(&conn, &cache_key) {
        if let Ok(cached_val) = serde_json::from_str::<serde_json::Value>(&cached_str) {
            if let Some(remote_payments) = cached_val["payments"].as_array() {
                let mut seen_folios: std::collections::HashSet<String> =
                    list.iter().map(|p| p.folio.clone()).collect();
                for rp_val in remote_payments {
                    if let Ok(rp) = serde_json::from_value::<RemoteCustomerPaymentDto>(rp_val.clone()) {
                        if !rp.folio.is_empty() && !seen_folios.contains(&rp.folio) {
                            seen_folios.insert(rp.folio.clone());
                            let remote_cashier = rp
                                .cashier_name
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToString::to_string)
                                .or_else(|| {
                                    rp.caja_nombre
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(ToString::to_string)
                                });
                            list.push(CustomerPaymentDto {
                                id: -((list.len() as i64) + 1),
                                folio: rp.folio,
                                customer_id,
                                customer_name: customer_name.clone(),
                                session_id: None,
                                user_id: 0,
                                cashier_name: remote_cashier,
                                payment_method_id: None,
                                method: Some(if rp.method.is_empty() { "Efectivo".to_string() } else { rp.method }),
                                amount_cents: rp.amount_cents,
                                previous_balance_cents: 0,
                                new_balance_cents: 0,
                                reference: Some("Sincronizado ERP".to_string()),
                                notes: rp.notes,
                                created_at: rp.created_at,
                            });
                        }
                    }
                }
                list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            }
        }
    }

    Ok(list)
}

#[tauri::command]
pub async fn get_customer_credit_sales(
    db: State<'_, Db>,
    customer_id: i64,
    limit: Option<i64>,
) -> Result<Vec<CustomerCreditSaleDto>, String> {
    let conn = db.read_conn().map_err(|e| e.to_string())?;
    get_customer_credit_sales_in_conn(&conn, customer_id, limit)
}

pub fn get_customer_credit_sales_in_conn(
    conn: &rusqlite::Connection,
    customer_id: i64,
    limit: Option<i64>,
) -> Result<Vec<CustomerCreditSaleDto>, String> {
    let max_rows = limit.unwrap_or(50).clamp(1, 200);

    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.folio, s.customer_id, u.full_name, \
                    s.subtotal_cents, s.discount_cents, s.tax_cents, s.total_cents, \
                    COALESCE(s.return_status, 'none'), COALESCE(s.returned_cents, 0), \
                    COALESCE(datetime(s.created_at, 'localtime'), s.created_at), \
                    (SELECT COUNT(*) FROM sale_items si WHERE si.sale_id = s.id) as items_count, \
                    (SELECT COALESCE(SUM(p.amount_cents), 0) FROM payments p \
                     LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method \
                     WHERE p.sale_id = s.id AND ( \
                         LOWER(p.method) LIKE '%credit%' OR LOWER(p.method) LIKE '%crédit%' OR LOWER(p.method) LIKE '%credito%' \
                         OR LOWER(p.method) LIKE '%fiar%' OR LOWER(p.method) LIKE '%cartera%' \
                         OR UPPER(COALESCE(pm.type, '')) = 'CREDITO' OR UPPER(COALESCE(pm.erp_code, '')) LIKE '%CREDITO%' \
                     )) as credit_cents \
             FROM sales s \
             LEFT JOIN users u ON u.id = s.user_id \
             WHERE s.customer_id = ?1 \
               AND s.status = 'completed' \
               AND EXISTS ( \
                   SELECT 1 FROM payments p \
                   LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method \
                   WHERE p.sale_id = s.id \
                     AND ( \
                         LOWER(p.method) LIKE '%credit%' OR LOWER(p.method) LIKE '%crédit%' OR LOWER(p.method) LIKE '%credito%' \
                         OR LOWER(p.method) LIKE '%fiar%' OR LOWER(p.method) LIKE '%cartera%' \
                         OR UPPER(COALESCE(pm.type, '')) = 'CREDITO' OR UPPER(COALESCE(pm.erp_code, '')) LIKE '%CREDITO%' \
                     ) \
               ) \
             ORDER BY s.id DESC \
             LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;

    let sale_rows = stmt
        .query_map(params![customer_id, max_rows], |r| {
            let id: i64 = r.get(0)?;
            let folio: String = r.get(1)?;
            let customer_id: i64 = r.get(2)?;
            let cashier_name: Option<String> = r.get(3)?;
            let subtotal_cents: i64 = r.get(4)?;
            let discount_cents: i64 = r.get(5)?;
            let tax_cents: i64 = r.get(6)?;
            let total_cents: i64 = r.get(7)?;
            let return_status: String = r.get(8)?;
            let returned_cents: i64 = r.get(9)?;
            let created_at: String = r.get(10)?;
            let items_count: i64 = r.get(11)?;
            let credit_amount_cents: i64 = r.get(12)?;
            let other_payments_cents = (total_cents - credit_amount_cents).max(0);

            Ok((
                id,
                folio,
                customer_id,
                cashier_name,
                subtotal_cents,
                discount_cents,
                tax_cents,
                total_cents,
                credit_amount_cents,
                other_payments_cents,
                return_status,
                returned_cents,
                created_at,
                items_count,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut sales = Vec::new();
    for row in sale_rows {
        let (
            id,
            folio,
            customer_id,
            cashier_name,
            subtotal_cents,
            discount_cents,
            tax_cents,
            total_cents,
            credit_amount_cents,
            other_payments_cents,
            return_status,
            returned_cents,
            created_at,
            items_count,
        ) = row.map_err(|e| e.to_string())?;

        // Cargar ítems detallados de cada venta a crédito
        let mut item_stmt = conn
            .prepare(
                "SELECT si.id, si.product_id, p.sku, p.barcode, p.unit, \
                        si.description, si.quantity, si.unit_price_cents, si.discount_cents, si.total_cents \
                 FROM sale_items si \
                 LEFT JOIN products p ON p.id = si.product_id \
                 WHERE si.sale_id = ?1 \
                 ORDER BY si.id ASC",
            )
            .map_err(|e| e.to_string())?;

        let items = item_stmt
            .query_map(params![id], |r| {
                Ok(CustomerSaleItemDto {
                    id: r.get(0)?,
                    product_id: r.get(1)?,
                    sku: r.get(2)?,
                    barcode: r.get(3)?,
                    unit: r.get(4)?,
                    description: r.get(5)?,
                    quantity: r.get(6)?,
                    unit_price_cents: r.get(7)?,
                    discount_cents: r.get(8)?,
                    total_cents: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        sales.push(CustomerCreditSaleDto {
            id,
            folio,
            customer_id,
            cashier_name,
            subtotal_cents,
            discount_cents,
            tax_cents,
            total_cents,
            credit_amount_cents,
            other_payments_cents,
            return_status,
            returned_cents,
            created_at,
            items_count,
            items,
        });
    }

    let cache_key = format!("customer_remote_movements_{}", customer_id);
    if let Some(cached_str) = get_setting(conn, &cache_key) {
        if let Ok(cached_val) = serde_json::from_str::<serde_json::Value>(&cached_str) {
            if let Some(remote_sales) = cached_val["creditSales"].as_array() {
                let mut seen_folios: std::collections::HashSet<String> =
                    sales.iter().map(|s| s.folio.clone()).collect();
                for rs_val in remote_sales {
                    if let Ok(rs) = serde_json::from_value::<RemoteCustomerCreditSaleDto>(rs_val.clone()) {
                        if !rs.folio.is_empty() && !seen_folios.contains(&rs.folio) {
                            seen_folios.insert(rs.folio.clone());
                            let items_len = rs.items.len() as i64;
                            let resolved_cashier = rs
                                .cashier_name
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToString::to_string)
                                .or_else(|| {
                                    rs.caja_nombre
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(ToString::to_string)
                                })
                                .or_else(|| Some("Otra Caja / ERP".to_string()));
                            sales.push(CustomerCreditSaleDto {
                                id: -((sales.len() as i64) + 1),
                                folio: rs.folio,
                                customer_id,
                                cashier_name: resolved_cashier,
                                subtotal_cents: rs.total_cents,
                                discount_cents: 0,
                                tax_cents: 0,
                                total_cents: rs.total_cents,
                                credit_amount_cents: rs.credit_amount_cents,
                                other_payments_cents: (rs.total_cents - rs.credit_amount_cents).max(0),
                                return_status: "none".to_string(),
                                returned_cents: 0,
                                created_at: rs.created_at,
                                items_count: if rs.items_count > 0 { rs.items_count } else { items_len },
                                items: rs.items,
                            });
                        }
                    }
                }
                sales.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            }
        }
    }

    Ok(sales)
}

#[tauri::command]
pub async fn update_customer(
    db: State<'_, Db>,
    input: UpdateCustomerInput,
) -> Result<CustomerDto, String> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err("El nombre del cliente es obligatorio".to_string());
    }
    if let Some(limit) = input.credit_limit_cents {
        if limit < 0 {
            return Err("El cupo de crédito no puede ser negativo".to_string());
        }
    }
    if let Some(days) = input.credit_days {
        if days < 1 {
            return Err("El plazo de crédito debe ser de al menos 1 día".to_string());
        }
    }

    let conn = db.conn().map_err(|e| e.to_string())?;
    let clean_tax_id = input.tax_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let clean_email = input.email.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let clean_phone = input.phone.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let clean_address = input.address.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let clean_notes = input.notes.as_deref().map(str::trim).filter(|s| !s.is_empty());

    // Verificar que la cédula/NIT no pertenezca a otro cliente distinto
    if let Some(tid) = clean_tax_id {
        let duplicate: Option<i64> = conn
            .query_row(
                "SELECT id FROM customers WHERE tax_id = ?1 AND id != ?2 LIMIT 1",
                params![tid, input.id],
                |r| r.get(0),
            )
            .ok();
        if duplicate.is_some() {
            return Err(format!("Ya existe otro cliente registrado con el documento {tid}"));
        }
    }

    conn.execute(
        "UPDATE customers \
         SET name = ?1, tax_id = ?2, email = ?3, phone = ?4, address = ?5, \
             credit_limit_cents = COALESCE(?6, credit_limit_cents), \
             credit_days = COALESCE(?7, credit_days), \
             notes = COALESCE(?8, notes) \
         WHERE id = ?9",
        params![
            name,
            clean_tax_id,
            clean_email,
            clean_phone,
            clean_address,
            input.credit_limit_cents,
            input.credit_days,
            clean_notes,
            input.id,
        ],
    )
    .map_err(|e| format!("Error actualizando cliente: {}", e))?;

    let sql = format!("SELECT {CUSTOMER_COLUMNS} FROM customers WHERE id = ?1");
    let updated = conn
        .query_row(&sql, params![input.id], map_customer)
        .map_err(|e| format!("Error consultando cliente actualizado: {}", e))?;

    let payload = serde_json::json!({
        "localId": updated.id,
        "erpId": updated.erp_id,
        "name": updated.name,
        "taxId": updated.tax_id,
        "email": updated.email,
        "phone": updated.phone,
        "address": updated.address,
        "creditLimitCents": updated.credit_limit_cents,
        "creditDays": updated.credit_days,
        "isCreditBlocked": updated.is_credit_blocked,
        "notes": updated.notes,
        "active": updated.active
    });

    let _ = conn.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status) \
         VALUES ('customer', ?1, ?2, 'pending')",
        params![updated.id, payload.to_string()],
    );

    Ok(updated)
}

#[tauri::command]
pub async fn get_customer_remote_movements(
    db: State<'_, Db>,
    erp_client: State<'_, crate::erp_client::ErpClient>,
    erp_id: String,
) -> Result<CustomerRemoteMovementsDto, String> {
    fetch_and_cache_customer_remote_movements(&db, &erp_client, &erp_id).await
}

async fn fetch_and_cache_customer_remote_movements(
    db: &Db,
    erp_client: &crate::erp_client::ErpClient,
    erp_id: &str,
) -> Result<CustomerRemoteMovementsDto, String> {
    let mut resolved_erp_id = erp_id.trim().to_string();
    let mut resolved_local_id: Option<i64> = None;

    if resolved_erp_id.starts_with("local:") {
        let local_id: i64 = resolved_erp_id
            .trim_start_matches("local:")
            .parse()
            .unwrap_or(0);
        if local_id > 0 {
            resolved_local_id = Some(local_id);
            let existing_erp: Option<String> = {
                let conn = db.conn().map_err(|e| e.to_string())?;
                conn.query_row(
                    "SELECT erp_id FROM customers WHERE id = ?1",
                    params![local_id],
                    |r| r.get::<_, Option<String>>(0),
                )
                .ok()
                .flatten()
            };
            if let Some(eid) = existing_erp.filter(|s| !s.trim().is_empty()) {
                resolved_erp_id = eid;
            } else {
                let _ = crate::commands::sync::sync_customers_internal(&db).await;
                let synced_erp: Option<String> = {
                    let conn = db.conn().map_err(|e| e.to_string())?;
                    conn.query_row(
                        "SELECT erp_id FROM customers WHERE id = ?1",
                        params![local_id],
                        |r| r.get::<_, Option<String>>(0),
                    )
                    .ok()
                    .flatten()
                };
                resolved_erp_id = synced_erp.unwrap_or_default();
            }
        } else {
            resolved_erp_id.clear();
        }
    }

    let trimmed = resolved_erp_id.trim();
    if resolved_local_id.is_none() && !trimmed.is_empty() {
        if let Ok(conn) = db.conn() {
            resolved_local_id = conn
                .query_row(
                    "SELECT id FROM customers WHERE erp_id = ?1 LIMIT 1",
                    params![trimmed],
                    |r| r.get(0),
                )
                .ok();
        }
    }

    let fallback_from_cache = |local_id_opt: Option<i64>| -> Option<CustomerRemoteMovementsDto> {
        let lid = local_id_opt?;
        let conn = db.conn().ok()?;
        let cache_key = format!("customer_remote_movements_{}", lid);
        let cached_str = crate::erp_client::get_setting(&conn, &cache_key)?;
        let cached_val: serde_json::Value = serde_json::from_str(&cached_str).ok()?;
        let credit_sales = cached_val["creditSales"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| serde_json::from_value::<RemoteCustomerCreditSaleDto>(item.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        let payments = cached_val["payments"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| serde_json::from_value::<RemoteCustomerPaymentDto>(item.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        Some(CustomerRemoteMovementsDto {
            current_balance_cents: cached_val["currentBalanceCents"].as_i64().unwrap_or(0),
            credit_limit_cents: cached_val["creditLimitCents"].as_i64().unwrap_or(0),
            is_credit_blocked: cached_val["isCreditBlocked"].as_bool().unwrap_or(false),
            credit_sales,
            payments,
        })
    };

    if trimmed.is_empty() {
        if let Some(cached) = fallback_from_cache(resolved_local_id) {
            return Ok(cached);
        }
        return Err("Cliente sin erpId".to_string());
    }

    let cfg = {
        let conn = db.conn().map_err(|e| e.to_string())?;
        crate::erp_client::resolve_erp_config(&conn)
    };

    if !cfg.has_token() {
        if let Some(cached) = fallback_from_cache(resolved_local_id) {
            return Ok(cached);
        }
        return Err("Terminal no vinculada".to_string());
    }

    let url = cfg.endpoint(&format!("/api/pos/v1/sync/clientes/{}/movimientos", trimmed));
    let resp = match erp_client
        .client()
        .get(&url)
        .timeout(std::time::Duration::from_secs(10))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            if let Some(cached) = fallback_from_cache(resolved_local_id) {
                return Ok(cached);
            }
            return Err(format!("Error HTTP {} al consultar movimientos remotos", r.status()));
        }
        Err(e) => {
            if let Some(cached) = fallback_from_cache(resolved_local_id) {
                return Ok(cached);
            }
            return Err(format!("Sin conexión al consultar movimientos remotos: {}", e));
        }
    };

    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let data = &json["data"];
    let cust = &data["customer"];

    let current_balance_cents = cust["currentBalanceCents"].as_i64().unwrap_or(0);
    let credit_limit_cents = cust["creditLimitCents"].as_i64().unwrap_or(0);
    let is_credit_blocked = cust["isCreditBlocked"].as_bool().unwrap_or(false);

    let credit_sales: Vec<RemoteCustomerCreditSaleDto> = data["creditSales"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| serde_json::from_value::<RemoteCustomerCreditSaleDto>(item.clone()).ok())
                .collect()
        })
        .unwrap_or_default();

    let payments: Vec<RemoteCustomerPaymentDto> = data["payments"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| serde_json::from_value::<RemoteCustomerPaymentDto>(item.clone()).ok())
                .collect()
        })
        .unwrap_or_default();

    if let Some(lid) = resolved_local_id {
        if let Ok(conn) = db.conn() {
            let cache_key = format!("customer_remote_movements_{}", lid);
            let cache_val = serde_json::json!({
                "currentBalanceCents": current_balance_cents,
                "creditLimitCents": credit_limit_cents,
                "isCreditBlocked": is_credit_blocked,
                "creditSales": &credit_sales,
                "payments": &payments,
            });
            let _ = conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![cache_key, cache_val.to_string()],
            );

            // Persistir de inmediato en SQLite el saldo reconciliado para que record_customer_payment,
            // validaciones de cupo y vistas locales tengan el mismo valor exacto.
            // Respetar revocaciones de cupo a $0 desde el ERP salvo que haya un cambio local pendiente en sync_queue.
            let has_pending_customer_update: i64 = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sync_queue WHERE entity_type = 'customer' AND entity_id = ?1 AND status IN ('pending', 'in_flight'))",
                    params![lid],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let reconciled_balance = reconcile_local_customer_balance(&conn, lid);
            if has_pending_customer_update == 0 {
                let _ = conn.execute(
                    "UPDATE customers
                     SET current_balance_cents = ?1,
                         credit_limit_cents = ?2,
                         is_credit_blocked = ?3
                     WHERE id = ?4",
                    params![
                        reconciled_balance,
                        credit_limit_cents.max(0),
                        if is_credit_blocked { 1 } else { 0 },
                        lid
                    ],
                );
            } else {
                let _ = conn.execute(
                    "UPDATE customers SET current_balance_cents = ?1 WHERE id = ?2",
                    params![reconciled_balance, lid],
                );
            }
        }
    }

    Ok(CustomerRemoteMovementsDto {
        current_balance_cents,
        credit_limit_cents,
        is_credit_blocked,
        credit_sales,
        payments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_customer_payment_abono_reduces_balance_and_prevents_overpayment() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Cartera', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA01-99', 1, 5000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (10, 'Cliente Deudor', '10203040', 5000000, 2000000, 0, 1)",
            [],
        )
        .unwrap();

        // 1. Abono válido de $12.000 (1,200,000 centavos) sobre deuda de $20.000 (2,000,000 centavos)
        let payment = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 10,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "cash".into(),
                amount_cents: 1200000,
                reference: Some("REC-01".into()),
                notes: Some("Abono parcial".into()),
                client_tx_id: None,
            },
        )
        .unwrap();

        assert_eq!(payment.previous_balance_cents, 2000000);
        assert_eq!(payment.new_balance_cents, 800000);
        assert_eq!(payment.session_id, Some(1));

        // 2. Intentar abonar $10.000 (1,000,000 centavos) cuando solo debe $8.000 (800,000 centavos) debe fallar
        let over_abono = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 10,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "cash".into(),
                amount_cents: 1000000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        );
        assert!(
            over_abono.is_err(),
            "Debe impedir abonos que superen la deuda actual del cliente"
        );

        let final_balance: i64 = conn
            .query_row(
                "SELECT current_balance_cents FROM customers WHERE id = 10",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(final_balance, 800000);
    }

    #[test]
    fn test_get_customer_credit_sales_returns_items_and_amounts() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (20, 'Pedro Pérez', '10234567', 20000000, 6800000, 0, 1)",
            [],
        )
        .unwrap();

        // 1. Insertar venta 1 a crédito
        conn.execute(
            "INSERT INTO sales (id, folio, customer_id, user_id, subtotal_cents, discount_cents, tax_cents, total_cents, paid_cents, change_cents, status)
             VALUES (100, 'V-00158', 20, 1, 2800000, 0, 0, 2800000, 2800000, 0, 'completed')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payments (sale_id, method, amount_cents) VALUES (100, 'credit', 2800000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sale_items (sale_id, description, quantity, unit_price_cents, discount_cents, tax_cents, total_cents)
             VALUES (100, 'Leche Deslactosada 1.1L', 2.0, 550000, 0, 0, 1100000),
                    (100, 'Pan Tajado Bimbo Mediano', 1.0, 750000, 0, 0, 750000),
                    (100, 'Paquete Salchichas Zenú x12', 1.0, 950000, 0, 0, 950000)",
            [],
        )
        .unwrap();

        // 2. Insertar venta 2 de CONTADO para el mismo cliente (no debe salir en credit_sales)
        conn.execute(
            "INSERT INTO sales (id, folio, customer_id, user_id, subtotal_cents, discount_cents, tax_cents, total_cents, paid_cents, change_cents, status)
             VALUES (101, 'V-00159', 20, 1, 1500000, 0, 0, 1500000, 1500000, 0, 'completed')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payments (sale_id, method, amount_cents) VALUES (101, 'cash', 1500000)",
            [],
        )
        .unwrap();

        let credit_sales = get_customer_credit_sales_in_conn(&conn, 20, Some(50)).unwrap();
        assert_eq!(credit_sales.len(), 1);
        let sale = &credit_sales[0];
        assert_eq!(sale.folio, "V-00158");
        assert_eq!(sale.credit_amount_cents, 2800000);
        assert_eq!(sale.total_cents, 2800000);
        assert_eq!(sale.items.len(), 3);
        assert_eq!(sale.items[0].description, "Leche Deslactosada 1.1L");
        assert_eq!(sale.items[0].quantity, 2.0);
        assert_eq!(sale.items[0].total_cents, 1100000);
    }

    #[test]
    fn test_record_payment_uses_utc_queue_timestamp_unique_folio_and_method_metadata() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at, erp_turno_id) VALUES (1, 'T-CAJA-001', 1, 5000000, 'open', datetime('now'), 'erp-turno-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, erp_id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (30, 'erp-cust-30', 'Cliente Prueba Abono', '1020304050', 5000000, 3000000, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payment_methods (id, code, erp_code, name, type, active, terminal_enabled)
             VALUES ('pm-bold', 'BOLD_DATAFONO', 'TARJETA', 'Datáfono Bold', 'TARJETA', 1, 1)",
            [],
        )
        .unwrap();
        // caja_codigo vacío debe caer en fallback CAJA
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('caja_codigo', '   ')",
            [],
        )
        .unwrap();

        let p1 = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 30,
                user_id: 1,
                payment_method_id: Some("pm-bold".into()),
                method: "BOLD_DATAFONO".into(),
                amount_cents: 1000000,
                reference: Some("AUTH-99".into()),
                notes: None,
                client_tx_id: None,
            },
        )
        .unwrap();

        assert!(p1.folio.starts_with("REC-CAJA-"));
        assert_eq!(p1.method.as_deref(), Some("Datáfono Bold"));

        // Verificar que created_at en BD es UTC y el payload outbox tiene formato ISO UTC con Z
        let (db_created_at, expected_local_display, method_name, method_type): (
            String,
            String,
            Option<String>,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT created_at, COALESCE(datetime(created_at, 'localtime'), created_at), method_name, method_type
                 FROM customer_payments WHERE id = ?1",
                [p1.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(p1.created_at, expected_local_display);
        assert_eq!(method_name.as_deref(), Some("Datáfono Bold"));
        assert_eq!(method_type.as_deref(), Some("TARJETA"));

        let payload_str: String = conn
            .query_row(
                "SELECT payload FROM sync_queue WHERE entity_type = 'customer_payment' AND entity_id = ?1",
                [p1.id],
                |r| r.get(0),
            )
            .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&payload_str).unwrap();
        let expected_iso = format!("{}Z", db_created_at.replace(' ', "T"));
        assert_eq!(payload["createdAt"].as_str(), Some(expected_iso.as_str()));
        assert_eq!(payload["paymentMethodCode"].as_str(), Some("BOLD_DATAFONO"));
        assert_eq!(payload["paymentMethodType"].as_str(), Some("TARJETA"));
        assert_eq!(payload["folioTurno"].as_str(), Some("T-CAJA-001"));
        assert_eq!(payload["erpTurnoId"].as_str(), Some("erp-turno-01"));

        // Simular eliminación de fila intermedia y validar que el siguiente folio no colisione
        let p2 = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 30,
                user_id: 1,
                payment_method_id: None,
                method: "transfer".into(),
                amount_cents: 500000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        )
        .unwrap();
        assert_ne!(p1.folio, p2.folio);

        conn.execute("DELETE FROM customer_payments WHERE id = ?1", [p1.id])
            .unwrap();

        let p3 = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 30,
                user_id: 1,
                payment_method_id: None,
                method: "cash".into(),
                amount_cents: 250000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        )
        .unwrap();
        assert_ne!(p3.folio, p2.folio);
    }

    #[test]
    fn test_record_payment_reconciles_balance_from_cached_remote_movements_when_db_balance_zero() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA-045', 1, 5000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        // Simular el escenario exacto reportado: customers.current_balance_cents = 0 en SQLite,
        // pero movimientos remotos cacheados reflejan deuda real de $100.00 (10,000 centavos)
        conn.execute(
            "INSERT INTO customers (id, erp_id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (45, 'erp-brayan-45', 'Brayan Guevara', '1032447061', 5000000, 0, 1)",
            [],
        )
        .unwrap();

        let cached_remote = serde_json::json!({
            "currentBalanceCents": 10000,
            "creditLimitCents": 5000000,
            "isCreditBlocked": false,
            "creditSales": [
                {
                    "id": "ing-1",
                    "folio": "V-CAJA02-001",
                    "totalCents": 10000,
                    "creditAmountCents": 10000,
                    "createdAt": "2026-12-04T20:00:00.000Z",
                    "itemsCount": 1,
                    "items": []
                }
            ],
            "payments": []
        });
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('customer_remote_movements_45', ?1)",
            params![cached_remote.to_string()],
        )
        .unwrap();

        let receipt = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 45,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 10000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        )
        .expect("Debe permitir abonar los $100.00 reconciliados aunque current_balance_cents local estuviera en 0");

        assert_eq!(receipt.previous_balance_cents, 10000);
        assert_eq!(receipt.new_balance_cents, 0);

        let updated_db_balance: i64 = conn
            .query_row("SELECT current_balance_cents FROM customers WHERE id = 45", [], |r| r.get(0))
            .unwrap();
        assert_eq!(updated_db_balance, 0);

        // Un segundo intento de abonar con deuda ya saldada en $0.00 sí debe rechazarse
        let second_attempt = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 45,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 5000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        );
        assert!(second_attempt.is_err());
    }

    #[test]
    fn test_record_payment_preserves_new_debt_with_surplus_history_and_blocks_double_charge() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA-046', 1, 5000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, erp_id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (46, 'erp-brayan-46', 'Brayan Guevara', '1032447061', 5000000, 50000, 1)",
            [],
        )
        .unwrap();

        // Caso A (exacto del reporte): el cliente tiene abonos históricos sobrantes en el listado,
        // pero el ERP reporta saldoPendiente = $500.00 (50,000 centavos) por una compra nueva legítima.
        // El POS DEBE permitir abonar esos $500.00 sin borrarlos a $0.00.
        let cached_remote_with_new_debt = serde_json::json!({
            "currentBalanceCents": 50000,
            "creditLimitCents": 5000000,
            "isCreditBlocked": false,
            "creditSales": [
                {
                    "id": "ing-1",
                    "folio": "V-001",
                    "totalCents": 10000,
                    "creditAmountCents": 10000,
                    "createdAt": "2026-12-01T10:00:00.000Z",
                    "itemsCount": 1,
                    "items": []
                },
                {
                    "id": "ing-2",
                    "folio": "V-002",
                    "totalCents": 50000,
                    "creditAmountCents": 50000,
                    "createdAt": "2026-12-06T11:00:00.000Z",
                    "itemsCount": 1,
                    "items": []
                }
            ],
            "payments": [
                { "id": "p1", "folio": "REC-1", "amountCents": 40000, "method": "Efectivo", "createdAt": "2026-12-04T22:20:00.000Z", "notes": null },
                { "id": "p2", "folio": "REC-2", "amountCents": 40000, "method": "Efectivo", "createdAt": "2026-12-04T22:24:00.000Z", "notes": null }
            ]
        });
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('customer_remote_movements_46', ?1)",
            params![cached_remote_with_new_debt.to_string()],
        )
        .unwrap();

        assert_eq!(reconcile_local_customer_balance(&conn, 46), 50000);

        // 1. Abonar los $500.00 debe aprobarse y dejar saldo en $0.00
        let first_pay = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 46,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 50000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        )
        .expect("Debe permitir abonar los $500.00 vigentes aunque existan abonos históricos sobrantes");
        assert_eq!(first_pay.previous_balance_cents, 50000);
        assert_eq!(first_pay.new_balance_cents, 0);

        // 2. Un segundo abono inmediato (antes de que suba el outbox) debe ser rechazado (saldo = $0.00)
        assert_eq!(reconcile_local_customer_balance(&conn, 46), 0);
        let double_charge = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 46,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 50000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        );
        assert!(
            double_charge.is_err(),
            "Jamás debe permitir un segundo cobro cuando el abono ya está pendiente en outbox"
        );
    }

    #[test]
    fn test_record_payment_idempotency_by_client_tx_id_and_anti_burst_guard() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA-077', 1, 5000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (77, 'Andres Pineda', '1033371194', 10000000, 5000000, 1)",
            [],
        )
        .unwrap();

        // 1. Primer abono con client_tx_id explícito
        let first = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 77,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 1780000,
                reference: None,
                notes: None,
                client_tx_id: Some("abono-tx-andres-001".into()),
            },
        )
        .unwrap();

        // 2. Reintento con el MISMO client_tx_id: retorna el mismo recibo sin duplicar ni descontar otra vez
        let retry = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 77,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 1780000,
                reference: None,
                notes: None,
                client_tx_id: Some("abono-tx-andres-001".into()),
            },
        )
        .unwrap();
        assert_eq!(retry.id, first.id);
        assert_eq!(retry.folio, first.folio);

        // 3. Ráfaga inmediata con OTRO client_tx_id pero mismo cliente y monto: debe rechazarse
        let burst = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 77,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 1780000,
                reference: None,
                notes: None,
                client_tx_id: Some("abono-tx-andres-002".into()),
            },
        );
        assert!(burst.is_err(), "Debe bloquear ráfaga duplicada en <= 10s");

        // Verificar que solo existe 1 recibo, 1 evento en sync_queue y el saldo se descontó 1 sola vez
        let count_payments: i64 = conn
            .query_row("SELECT COUNT(*) FROM customer_payments WHERE customer_id = 77", [], |r| r.get(0))
            .unwrap();
        let count_queue: i64 = conn
            .query_row("SELECT COUNT(*) FROM sync_queue WHERE entity_type = 'customer_payment'", [], |r| r.get(0))
            .unwrap();
        let balance_after: i64 = conn
            .query_row("SELECT current_balance_cents FROM customers WHERE id = 77", [], |r| r.get(0))
            .unwrap();

        assert_eq!(count_payments, 1);
        assert_eq!(count_queue, 1);
        assert_eq!(balance_after, 5000000 - 1780000);
    }

    #[test]
    fn test_record_payment_requires_open_shift_and_prevents_stale_cache_double_charge() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, erp_id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (88, 'erp-cust-88', 'Cliente Auditoria', '1088888888', 5000000, 50000, 1)",
            [],
        )
        .unwrap();

        // 1. Sin turno abierto debe rechazar el abono (P0-2)
        let no_shift_err = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 88,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 50000,
                reference: None,
                notes: None,
                client_tx_id: None,
            },
        );
        assert!(no_shift_err.is_err(), "Debe exigir turno abierto para registrar abonos");

        // 2. Abrir turno y cachear saldo remoto = $500.00 (50,000 centavos)
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA-088', 1, 1000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        let cached = serde_json::json!({
            "currentBalanceCents": 50000,
            "creditLimitCents": 5000000,
            "isCreditBlocked": false,
            "creditSales": [],
            "payments": []
        });
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('customer_remote_movements_88', ?1)",
            params![cached.to_string()],
        )
        .unwrap();

        // 3. Registrar abono total (incluso con user_id inexistente para probar fallback FK P2-3)
        let pay = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 88,
                user_id: 9999,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 50000,
                reference: None,
                notes: None,
                client_tx_id: Some("tx-88-1".into()),
            },
        )
        .unwrap();
        assert_eq!(pay.user_id, 1);
        assert_eq!(pay.new_balance_cents, 0);

        // 4. Simular transición pending -> synced en outbox + actualización delta de caché remoto (P0-1)
        conn.execute(
            "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now') WHERE entity_type = 'customer_payment' AND entity_id = ?1",
            params![pay.id],
        )
        .unwrap();
        apply_delta_to_cached_remote_balance(&conn, 88, -50000);

        // 5. Estando offline tras sync, el saldo reconciliado DEBE seguir en 0 (sin doble cobro fantasma)
        assert_eq!(reconcile_local_customer_balance(&conn, 88), 0);
        let double_err = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 88,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 50000,
                reference: None,
                notes: None,
                client_tx_id: Some("tx-88-2".into()),
            },
        );
        assert!(double_err.is_err(), "No debe permitir doble cobro tras sincronizar el abono");
    }

    #[test]
    fn test_get_customer_credit_sales_preserves_remote_cashier_name() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let conn = db.conn().unwrap();

        conn.execute(
            "INSERT INTO customers (id, erp_id, name, credit_limit_cents, current_balance_cents, active)
             VALUES (91, 'erp-cust-91', 'PAULA', 65000000, 1500000, 1)",
            [],
        )
        .unwrap();

        let cached = serde_json::json!({
            "currentBalanceCents": 1500000,
            "creditLimitCents": 65000000,
            "isCreditBlocked": false,
            "creditSales": [
                {
                    "id": "ing-1",
                    "folio": "CAJA-02-008321",
                    "cashierName": "Cigarreria MG",
                    "cajaNombre": "CAJA 2",
                    "totalCents": 450000,
                    "creditAmountCents": 450000,
                    "createdAt": "2026-12-06T23:18:46.000Z",
                    "concepto": "Venta POS",
                    "itemsCount": 1,
                    "items": []
                },
                {
                    "id": "ing-2",
                    "folio": "CAJA-02-008320",
                    "cashierName": null,
                    "cajaNombre": "CAJA 2",
                    "totalCents": 1050000,
                    "creditAmountCents": 1050000,
                    "createdAt": "2026-12-06T22:18:46.000Z",
                    "concepto": "Venta POS",
                    "itemsCount": 2,
                    "items": []
                }
            ],
            "payments": []
        });
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('customer_remote_movements_91', ?1)",
            params![cached.to_string()],
        )
        .unwrap();

        let sales = get_customer_credit_sales_in_conn(&conn, 91, Some(20)).unwrap();
        assert_eq!(sales.len(), 2);
        assert_eq!(sales[0].folio, "CAJA-02-008321");
        assert_eq!(sales[0].cashier_name.as_deref(), Some("Cigarreria MG"));
        assert_eq!(sales[1].folio, "CAJA-02-008320");
        assert_eq!(sales[1].cashier_name.as_deref(), Some("CAJA 2"));
    }
}

