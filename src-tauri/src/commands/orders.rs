use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;
use tauri::State;

use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, ErpClient};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierDto {
    pub id: String,
    pub nit: String,
    pub name: String,
    pub phone: Option<String>,
    pub cellphone: Option<String>,
    pub whatsapp: Option<String>,
    pub email: Option<String>,
    pub contact: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionItemDto {
    pub local_product_id: Option<i64>,
    pub erp_product_id: Option<String>,
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub unit: String,
    pub cost_cents: i64,
    pub current_stock: f64,
    pub in_transit_units: f64,
    pub sold_in_period: f64,
    pub daily_sales: f64,
    pub projected_base_units: i64,
    pub buffer_units: i64,
    pub suggested_units: i64,
    pub days_of_stock: f64,
    #[serde(default)]
    pub trend_pct: f64,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub expiration_date: Option<String>,
    #[serde(default)]
    pub shelf_life_days: Option<i64>,
    #[serde(default)]
    pub supplier_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailySalesPointOrderDto {
    pub date: String,
    pub weekday: i64,
    pub units_sold: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductSalesHistoryResponse {
    pub source: String,
    pub erp_product_id: Option<String>,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub current_stock: f64,
    pub in_transit_units: f64,
    pub total_sold_7d: f64,
    pub total_sold_14d: f64,
    pub total_sold_30d: f64,
    pub total_sold_60d: f64,
    pub peak_date: Option<String>,
    pub peak_units: f64,
    pub active_days: i64,
    pub daily_sales: f64,
    pub trend_pct: f64,
    pub confidence: String,
    pub projected_base_units: i64,
    pub buffer_units: i64,
    pub suggested_units: i64,
    pub days_of_stock: f64,
    pub weekday_factors: Vec<f64>,
    pub daily_points: Vec<DailySalesPointOrderDto>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductSalesHistoryInput {
    pub local_product_id: Option<i64>,
    pub erp_product_id: Option<String>,
    pub sku: String,
    pub warehouse_id: Option<String>,
    pub coverage_days: Option<i64>,
    pub buffer_pct: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseProjectionResponse {
    pub source: String, // "cloud_all_registers" | "local_offline"
    pub history_days: i64,
    pub coverage_days: i64,
    pub buffer_pct: i64,
    pub warehouse_id: String,
    pub items: Vec<ProjectionItemDto>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionFilterInput {
    pub warehouse_id: Option<String>,
    pub history_days: Option<i64>,
    pub coverage_days: Option<i64>,
    pub buffer_pct: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseOrderItemInput {
    pub product_id: Option<i64>,
    pub erp_product_id: Option<String>,
    pub sku: String,
    pub name: String,
    pub stock_at_order: f64,
    pub daily_sales: f64,
    pub suggested_units: f64,
    pub ordered_units: f64,
    pub unit_cost_cents: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePurchaseOrderInput {
    pub supplier_id: Option<String>,
    pub supplier_name: String,
    pub warehouse_id: Option<String>,
    pub warehouse_name: Option<String>,
    pub status: Option<String>,
    pub history_days: i64,
    pub coverage_days: i64,
    pub buffer_pct: i64,
    pub notes: Option<String>,
    pub items: Vec<PurchaseOrderItemInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveOrderItemInput {
    pub order_item_id: Option<i64>,
    pub product_id: Option<i64>,
    pub erp_product_id: Option<String>,
    pub sku: String,
    pub name: String,
    pub received_units: f64,
    pub unit_cost_cents: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceivePurchaseOrderInput {
    pub order_id: i64,
    pub items: Vec<ReceiveOrderItemInput>,
    pub close_order: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseOrderItemDto {
    pub id: i64,
    pub product_id: Option<i64>,
    pub erp_product_id: Option<String>,
    pub sku: String,
    pub name: String,
    pub stock_at_order: f64,
    pub daily_sales: f64,
    pub suggested_units: f64,
    pub ordered_units: f64,
    pub received_units: f64,
    pub unit_cost_cents: i64,
    pub subtotal_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseOrderDto {
    pub id: i64,
    pub erp_id: Option<String>,
    pub folio: String,
    pub supplier_id: Option<String>,
    pub supplier_name: String,
    pub warehouse_id: Option<String>,
    pub warehouse_name: Option<String>,
    pub status: String,
    pub history_days: i64,
    pub coverage_days: i64,
    pub buffer_pct: i64,
    pub total_units: f64,
    pub total_estimated_cents: i64,
    pub notes: Option<String>,
    pub scheduled_order_date: Option<String>,
    pub created_at: String,
    pub received_at: Option<String>,
    pub synced: bool,
    pub items: Vec<PurchaseOrderItemDto>,
}

pub struct SmartProjectionV2Result {
    pub sold_in_period: f64,
    pub active_days: i64,
    pub daily_sales: f64,
    pub trend_pct: f64,
    pub projected_base_units: i64,
    pub buffer_units: i64,
    pub suggested_units: i64,
    pub days_of_stock: f64,
    pub confidence: String,
    pub weekday_factors: Vec<f64>,
}

fn calc_median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    let mid = n / 2;
    if n % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

fn winsorize_daily_series(active: &[f64]) -> Vec<f64> {
    let mut positives: Vec<f64> = active.iter().copied().filter(|&v| v > 0.0).collect();
    if positives.len() < 5 {
        return active.to_vec();
    }
    positives.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = positives.len();
    let q1 = calc_median(&positives[..n / 2]);
    let q3 = calc_median(&positives[(n + 1) / 2..]);
    let iqr = q3 - q1;
    let med = calc_median(&positives);
    let mean_pos = positives.iter().sum::<f64>() / (n as f64);
    let cap = (med + 2.5 * iqr).max(mean_pos * 3.0);
    active.iter().map(|&v| if v > cap { cap } else { v }).collect()
}

/// Motor de proyección inteligente v2 (paridad exacta con `purchaseProjectionEngine.ts` en el ERP):
/// ventana automática adaptativa de 60 días, winsorizing de outliers, ponderación multi-ventana
/// (7d: 45%, 8-28d: 35%, 29-60d: 20%), estacionalidad semanal y stock de seguridad acotado anti-vencimiento.
#[allow(clippy::too_many_arguments)]
pub fn compute_smart_projection_v2(
    daily_series_60: &[f64],
    coverage_days: i64,
    buffer_pct: i64,
    current_stock: f64,
    in_transit_units: f64,
    min_stock: f64,
    today_weekday: i64,
    max_shelf_life_days: Option<i64>,
) -> SmartProjectionV2Result {
    const SERIES_LEN: usize = 60;
    let mut raw = [0.0_f64; SERIES_LEN];
    let src_len = daily_series_60.len();
    for i in 0..SERIES_LEN.min(src_len) {
        let v = daily_series_60[src_len - 1 - i];
        raw[SERIES_LEN - 1 - i] = if v.is_finite() && v > 0.0 { v } else { 0.0 };
    }

    let c_days = coverage_days.clamp(1, 90);
    let pct = buffer_pct.clamp(0, 15) as f64;
    let stock = current_stock.max(0.0);
    let transit = in_transit_units.max(0.0);
    let min_st = min_stock.max(0.0);

    let sold_in_period: f64 = raw.iter().sum();
    let first_pos_idx = raw.iter().position(|&v| v > 0.0);
    let positive_days_count = raw.iter().filter(|&&v| v > 0.0).count();

    let active_span = match first_pos_idx {
        None => SERIES_LEN,
        Some(idx) => (SERIES_LEN - idx).max(7),
    };
    let active_start = SERIES_LEN - active_span;
    let clean_active = winsorize_daily_series(&raw[active_start..]);
    let alen = clean_active.len();

    let recent_slice = &clean_active[alen.saturating_sub(7)..];
    let recent_rate = if !recent_slice.is_empty() {
        recent_slice.iter().sum::<f64>() / (recent_slice.len() as f64)
    } else {
        0.0
    };

    let mid_start = alen.saturating_sub(28);
    let mid_end = alen.saturating_sub(7);
    let mid_slice = &clean_active[mid_start..mid_end];
    let mid_rate = if !mid_slice.is_empty() {
        mid_slice.iter().sum::<f64>() / (mid_slice.len() as f64)
    } else {
        recent_rate
    };

    let old_end = alen.saturating_sub(28);
    let old_slice = &clean_active[..old_end];
    let old_rate = if !old_slice.is_empty() {
        old_slice.iter().sum::<f64>() / (old_slice.len() as f64)
    } else {
        mid_rate
    };

    // Protección anti-espiral de desabastecimiento
    let effective_recent_rate = if stock <= 0.0 && mid_rate > 0.0 && recent_rate < mid_rate * 0.5 {
        mid_rate * 0.85
    } else {
        recent_rate
    };

    let daily_sales = if active_span <= 7 {
        effective_recent_rate
    } else if active_span <= 28 {
        effective_recent_rate * 0.56 + mid_rate * 0.44
    } else {
        effective_recent_rate * 0.45 + mid_rate * 0.35 + old_rate * 0.20
    };

    let trend_pct = if mid_rate > 0.01 {
        (((effective_recent_rate - mid_rate) / mid_rate) * 100.0)
            .round()
            .clamp(-100.0, 300.0)
    } else if effective_recent_rate > 0.01 {
        100.0
    } else {
        0.0
    };

    let today_wd = ((today_weekday % 7) + 7) % 7;
    let mut weekday_factors = vec![1.0_f64; 7];
    if active_span >= 28 && positive_days_count >= 7 && daily_sales > 0.0 {
        let mut wd_sums = [0.0_f64; 7];
        let mut wd_counts = [0usize; 7];
        for (i, &val) in clean_active.iter().enumerate() {
            let days_ago = (alen - 1 - i) as i64;
            let wd = (((today_wd - days_ago) % 7) + 7) % 7;
            wd_sums[wd as usize] += val;
            wd_counts[wd as usize] += 1;
        }
        let overall_mean = clean_active.iter().sum::<f64>() / (alen.max(1) as f64);
        if overall_mean > 0.0 {
            for wd in 0..7 {
                if wd_counts[wd] > 0 {
                    let wd_mean = wd_sums[wd] / (wd_counts[wd] as f64);
                    weekday_factors[wd] = (wd_mean / overall_mean).clamp(0.65, 1.50);
                }
            }
        }
    }

    let mut seasonal_sum = 0.0_f64;
    for d in 1..=c_days {
        let wd = ((today_wd + d) % 7) as usize;
        seasonal_sum += weekday_factors[wd];
    }
    let projected_base_raw = daily_sales * seasonal_sum;
    let projected_base_units = projected_base_raw.ceil() as i64;

    let active_mean = clean_active.iter().sum::<f64>() / (alen.max(1) as f64);
    let variance = clean_active
        .iter()
        .map(|&v| (v - active_mean) * (v - active_mean))
        .sum::<f64>()
        / (alen.max(1) as f64);
    let sigma_daily = variance.sqrt();

    let buffer_units: i64 = if projected_base_raw > 0.0 && pct > 0.0 {
        if projected_base_raw <= 5.0 {
            1
        } else {
            let stat_safety = (1.28 * sigma_daily * (c_days as f64).sqrt()).ceil() as i64;
            let max_cap = ((projected_base_raw * (pct / 100.0)).ceil() as i64).max(1);
            let chosen = if stat_safety > 0 {
                stat_safety.min(max_cap)
            } else {
                max_cap
            };
            chosen.max(1)
        }
    } else {
        0
    };

    let target = projected_base_units + buffer_units;
    let effective_stock = stock + transit;
    let mut suggested_units = ((target as f64) - effective_stock).ceil().max(0.0) as i64;

    if sold_in_period <= 0.0 && min_st > 0.0 && effective_stock < min_st {
        suggested_units = (min_st - effective_stock).ceil().max(0.0) as i64;
    }

    if let Some(shelf_days) = max_shelf_life_days {
        if shelf_days > 0 {
            let mut shelf_sum = 0.0_f64;
            for d in 1..=shelf_days {
                shelf_sum += weekday_factors[((today_wd + d) % 7) as usize];
            }
            let max_sellable = (daily_sales * shelf_sum).floor().max(0.0) as i64;
            let max_safe_order = (max_sellable - (effective_stock.floor() as i64)).max(0);
            if suggested_units > max_safe_order {
                suggested_units = max_safe_order;
            }
        }
    }

    let days_of_stock = if daily_sales > 0.0 {
        ((stock / daily_sales).min(999.0) * 10.0).round() / 10.0
    } else {
        999.0
    };

    let confidence = if active_span >= 28 && positive_days_count >= 10 {
        "alta"
    } else if active_span >= 14 && positive_days_count >= 4 {
        "media"
    } else {
        "baja"
    };

    SmartProjectionV2Result {
        sold_in_period: (sold_in_period * 1000.0).round() / 1000.0,
        active_days: active_span as i64,
        daily_sales: (daily_sales * 10000.0).round() / 10000.0,
        trend_pct,
        projected_base_units,
        buffer_units,
        suggested_units,
        days_of_stock,
        confidence: confidence.to_string(),
        weekday_factors: weekday_factors
            .into_iter()
            .map(|f| (f * 100.0).round() / 100.0)
            .collect(),
    }
}

/// Cálculo puro de proyección en unidades netas con colchón controlado anti-vencimiento (legado v1).
#[allow(dead_code)]
pub fn compute_net_units_projection(
    sold_in_period: f64,
    history_days: i64,
    coverage_days: i64,
    buffer_pct: i64,
    current_stock: f64,
    in_transit_units: f64,
    min_stock: f64,
) -> (f64, i64, i64, i64, f64) {
    let h_days = history_days.max(1) as f64;
    let c_days = coverage_days.max(1) as f64;
    let pct = buffer_pct.clamp(0, 15) as f64;

    let daily_sales = sold_in_period.max(0.0) / h_days;
    let base_raw = daily_sales * c_days;
    let projected_base = base_raw.ceil() as i64;

    let buffer: i64 = if base_raw > 0.0 && pct > 0.0 {
        if base_raw <= 5.0 {
            1
        } else {
            ((base_raw * (pct / 100.0)).ceil() as i64).max(1)
        }
    } else {
        0
    };

    let target = projected_base + buffer;
    let effective_stock = current_stock.max(0.0) + in_transit_units.max(0.0);
    let mut suggested = ((target as f64) - effective_stock).ceil().max(0.0) as i64;

    if sold_in_period <= 0.0 && min_stock > 0.0 && effective_stock < min_stock {
        suggested = (min_stock - effective_stock).ceil().max(0.0) as i64;
    }

    let days_of_stock = if daily_sales > 0.0 {
        (current_stock.max(0.0) / daily_sales).min(999.0)
    } else {
        999.0
    };

    (
        (daily_sales * 10000.0).round() / 10000.0,
        projected_base,
        buffer,
        suggested,
        (days_of_stock * 10.0).round() / 10.0,
    )
}

pub(crate) fn apply_suppliers_sync_in_conn(
    conn: &mut Connection,
    proveedores: &[Value],
    relaciones: Option<&[Value]>,
) -> AppResult<usize> {
    let tx = conn.transaction()?;
    let mut count = 0;

    for sup in proveedores {
        let id = sup["id"].as_str().unwrap_or_default();
        let name = sup["nombre"].as_str().unwrap_or_default();
        if id.is_empty() || name.is_empty() {
            continue;
        }
        let nit = sup["nit"].as_str().unwrap_or_default();
        let phone = sup["telefono"].as_str();
        let cellphone = sup["celular"].as_str();
        let whatsapp = sup["whatsapp"].as_str();
        let email = sup["email"].as_str();
        let contact = sup["contacto"].as_str();
        let active: i64 = if sup["activo"].as_bool().unwrap_or(true) { 1 } else { 0 };

        tx.execute(
            "INSERT INTO suppliers (id, nit, name, phone, cellphone, whatsapp, email, contact, active, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, datetime('now'))
             ON CONFLICT(id) DO UPDATE SET
                nit = excluded.nit,
                name = excluded.name,
                phone = excluded.phone,
                cellphone = excluded.cellphone,
                whatsapp = excluded.whatsapp,
                email = excluded.email,
                contact = excluded.contact,
                active = excluded.active,
                updated_at = datetime('now')",
            params![id, nit, name, phone, cellphone, whatsapp, email, contact, active],
        )?;
        count += 1;
    }

    if let Some(relaciones) = relaciones {
        // Proteger product_erp_id con cambios locales pendientes en sync_queue ('product_suppliers')
        let mut protected_products: HashSet<String> = HashSet::new();
        {
            let mut stmt = tx.prepare(
                "SELECT payload FROM sync_queue
                 WHERE entity_type = 'product_suppliers' AND status IN ('pending', 'in_flight')",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            for payload_str in rows.flatten() {
                if let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) {
                    if let Some(pid) = parsed["productoId"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        protected_products.insert(pid.to_string());
                    }
                }
            }
        }

        if protected_products.is_empty() {
            tx.execute("DELETE FROM product_suppliers", [])?;
        } else {
            let existing_pids: Vec<String> = {
                let mut stmt = tx.prepare("SELECT DISTINCT product_erp_id FROM product_suppliers")?;
                stmt.query_map([], |r| r.get::<_, String>(0))?
                    .filter_map(|r| r.ok())
                    .collect()
            };
            for existing_pid in existing_pids {
                if !protected_products.contains(&existing_pid) {
                    tx.execute(
                        "DELETE FROM product_suppliers WHERE product_erp_id = ?1",
                        params![existing_pid],
                    )?;
                }
            }
        }

        for rel in relaciones {
            let prod_id = rel["productoId"].as_str().unwrap_or_default();
            let sup_id = rel["proveedorId"].as_str().unwrap_or_default();
            if prod_id.is_empty() || sup_id.is_empty() || protected_products.contains(prod_id) {
                continue;
            }
            let is_primary: i64 = if rel["esPrincipal"].as_bool().unwrap_or(false) { 1 } else { 0 };
            let last_cost_cents: Option<i64> = rel["ultimoCostoCents"].as_i64();
            tx.execute(
                "INSERT INTO product_suppliers (product_erp_id, supplier_erp_id, is_primary, last_cost_cents, updated_at)
                 VALUES (?1, ?2, ?3, ?4, datetime('now'))
                 ON CONFLICT(product_erp_id, supplier_erp_id) DO UPDATE SET
                    is_primary = excluded.is_primary,
                    last_cost_cents = excluded.last_cost_cents,
                    updated_at = datetime('now')",
                params![prod_id, sup_id, is_primary, last_cost_cents],
            )?;
        }
    }

    tx.commit()?;
    Ok(count)
}

pub async fn sync_suppliers_internal(db: &Db) -> AppResult<usize> {
    let (cfg, sync_cloud_allowed) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = get_setting(&conn, "permite_sync_cloud").as_deref() != Some("0");
        (cfg, allowed)
    };

    if !cfg.has_token() || !sync_cloud_allowed {
        return Ok(0);
    }

    let url = cfg.endpoint("/api/pos/v1/sync/proveedores");
    let resp = ErpClient::shared()
        .get(&url)
        .timeout(Duration::from_secs(10))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .send()
        .await;

    let res = match resp {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(0),
    };

    let json: Value = res.json().await.unwrap_or_default();
    let proveedores = match json["data"]["proveedores"].as_array() {
        Some(arr) => arr,
        None => return Ok(0),
    };
    let relaciones = json["data"]["productoProveedores"].as_array().map(|v| v.as_slice());

    let mut conn = db.conn()?;
    apply_suppliers_sync_in_conn(&mut conn, proveedores, relaciones)
}

#[tauri::command]
pub async fn sync_suppliers(db: State<'_, Db>) -> AppResult<usize> {
    sync_suppliers_internal(&db).await
}

#[tauri::command]
pub async fn list_suppliers(db: State<'_, Db>) -> AppResult<Vec<SupplierDto>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, nit, name, phone, cellphone, whatsapp, email, contact, active
         FROM suppliers
         WHERE active = 1
         ORDER BY name ASC",
    )?;

    let rows = stmt.query_map([], |r| {
        Ok(SupplierDto {
            id: r.get(0)?,
            nit: r.get(1)?,
            name: r.get(2)?,
            phone: r.get(3)?,
            cellphone: r.get(4)?,
            whatsapp: r.get(5)?,
            email: r.get(6)?,
            contact: r.get(7)?,
            active: r.get::<_, i64>(8)? != 0,
        })
    })?;

    let mut list = Vec::new();
    for row in rows {
        list.push(row?);
    }
    Ok(list)
}

#[tauri::command]
pub async fn get_purchase_projection(
    db: State<'_, Db>,
    filter: ProjectionFilterInput,
) -> AppResult<PurchaseProjectionResponse> {
    let history_days = filter.history_days.unwrap_or(30).clamp(1, 180);
    let coverage_days = filter.coverage_days.unwrap_or(14).clamp(1, 90);
    let buffer_pct = filter.buffer_pct.unwrap_or(10).clamp(0, 15);
    let warehouse_id = filter
        .warehouse_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all")
        .to_string();

    let cfg = {
        let conn = db.conn()?;
        resolve_erp_config(&conn)
    };

    // 1. Intentar proyección consolidada de TODAS las cajas y bodegas desde el ERP
    if cfg.has_token() {
        let url = format!(
            "{}?bodegaId={}&diasHistorial={}&diasCobertura={}&colchonPct={}",
            cfg.endpoint("/api/pos/v1/sync/pedidos/proyeccion"),
            warehouse_id,
            history_days,
            coverage_days,
            buffer_pct
        );

        if let Ok(res) = ErpClient::shared()
            .get(&url)
            .timeout(Duration::from_secs(12))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(json) = res.json::<Value>().await {
                    if let Some(arr) = json["data"]["items"].as_array() {
                        let conn = db.read_conn()?;
                        let mut local_by_erp: std::collections::HashMap<String, (i64, Option<String>, Option<i64>)> =
                            std::collections::HashMap::new();
                        let mut meta_by_sku: std::collections::HashMap<String, (i64, Option<String>, Option<i64>)> =
                            std::collections::HashMap::new();
                        if let Ok(mut stmt) = conn.prepare(
                            "SELECT id, erp_id, sku, expiration_date, shelf_life_days FROM products",
                        ) {
                            if let Ok(rows) = stmt.query_map([], |r| {
                                Ok((
                                    r.get::<_, i64>(0)?,
                                    r.get::<_, Option<String>>(1)?,
                                    r.get::<_, String>(2)?,
                                    r.get::<_, Option<String>>(3)?,
                                    r.get::<_, Option<i64>>(4)?,
                                ))
                            }) {
                                for (lid, eid_opt, p_sku, exp_opt, shelf_opt) in rows.flatten() {
                                    let clean_exp = exp_opt.filter(|s| !s.trim().is_empty());
                                    let clean_shelf = shelf_opt.filter(|&d| d > 0);
                                    if let Some(eid) = eid_opt.filter(|s| !s.trim().is_empty()) {
                                        local_by_erp.insert(eid, (lid, clean_exp.clone(), clean_shelf));
                                    }
                                    meta_by_sku.insert(p_sku, (lid, clean_exp, clean_shelf));
                                }
                            }
                        }

                        let mut items = Vec::with_capacity(arr.len());
                        for it in arr {
                            let erp_id = it["erpProductId"].as_str().map(|s| s.to_string());
                            let sku_str = it["sku"].as_str().unwrap_or_default().to_string();
                            let local_meta = erp_id
                                .as_ref()
                                .and_then(|eid| local_by_erp.get(eid))
                                .or_else(|| meta_by_sku.get(&sku_str));
                            let local_id = local_meta.map(|m| m.0);
                            let expiration_date = local_meta.and_then(|m| m.1.clone());
                            let shelf_life_days = local_meta.and_then(|m| m.2);

                            let current_stock = it["currentStock"].as_f64().unwrap_or(0.0);
                            let in_transit_units = it["inTransitUnits"].as_f64().unwrap_or(0.0);
                            let daily_sales = it["dailySales"].as_f64().unwrap_or(0.0);
                            let mut suggested_units = it["suggestedUnits"].as_i64().unwrap_or(0);

                            // Aplicar tope automático por días de vida útil propios del producto
                            let effective_limit_days = shelf_life_days.or_else(|| {
                                expiration_date
                                    .as_deref()
                                    .and_then(|exp| calc_days_until_expiration(&conn, exp))
                            });
                            if let Some(days_left) = effective_limit_days {
                                let max_sellable =
                                    (daily_sales * (days_left.max(0) as f64)).floor().max(0.0) as i64;
                                let effective_stock =
                                    (current_stock.max(0.0) + in_transit_units.max(0.0)).floor() as i64;
                                let max_safe = (max_sellable - effective_stock).max(0);
                                if suggested_units > max_safe {
                                    suggested_units = max_safe;
                                }
                            }

                            items.push(ProjectionItemDto {
                                local_product_id: local_id,
                                erp_product_id: erp_id,
                                sku: sku_str,
                                barcode: it["barcode"].as_str().map(|s| s.to_string()),
                                name: it["name"].as_str().unwrap_or_default().to_string(),
                                unit: it["unit"].as_str().unwrap_or("UND").to_string(),
                                cost_cents: it["costCents"].as_i64().unwrap_or(0),
                                current_stock,
                                in_transit_units,
                                sold_in_period: it["soldInPeriod"].as_f64().unwrap_or(0.0),
                                daily_sales,
                                projected_base_units: it["projectedBaseUnits"].as_i64().unwrap_or(0),
                                buffer_units: it["bufferUnits"].as_i64().unwrap_or(0),
                                suggested_units,
                                days_of_stock: it["daysOfStock"].as_f64().unwrap_or(999.0),
                                trend_pct: it["trendPct"].as_f64().unwrap_or(0.0),
                                confidence: it["confidence"]
                                    .as_str()
                                    .unwrap_or("baja")
                                    .to_string(),
                                expiration_date,
                                shelf_life_days,
                                supplier_ids: it["supplierIds"]
                                    .as_array()
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                            });
                        }

                        return Ok(PurchaseProjectionResponse {
                            source: "cloud_all_registers".into(),
                            history_days,
                            coverage_days,
                            buffer_pct,
                            warehouse_id,
                            items,
                        });
                    }
                }
            }
        }
    }

    // 2. Fallback Offline-First: proyección inteligente v2 con serie diaria local de 60 días
    let conn = db.read_conn()?;
    const SERIES_DAYS: usize = 60;

    let mut date_index_map: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(SERIES_DAYS);
    let mut today_weekday: i64 = 0;
    {
        let mut d_stmt = conn.prepare(
            "WITH RECURSIVE days(n) AS (
                SELECT 0
                UNION ALL
                SELECT n + 1 FROM days WHERE n < 59
             )
             SELECT date('now', 'localtime', '-' || (59 - n) || ' days') AS d,
                    CAST(strftime('%w', date('now', 'localtime', '-' || (59 - n) || ' days')) AS INTEGER) AS wd,
                    n
             FROM days",
        )?;
        let rows = d_stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for (d, wd, idx) in rows.flatten() {
            date_index_map.insert(d, idx as usize);
            if idx == 59 {
                today_weekday = wd;
            }
        }
    }

    let mut daily_series_map: std::collections::HashMap<i64, [f64; SERIES_DAYS]> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT si.product_id, date(s.created_at, 'localtime') AS sale_day, COALESCE(SUM(si.quantity), 0)
             FROM sale_items si
             JOIN sales s ON s.id = si.sale_id
             WHERE si.product_id IS NOT NULL
               AND s.status = 'completed'
               AND date(s.created_at, 'localtime') >= date('now', 'localtime', '-59 days')
             GROUP BY si.product_id, sale_day",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })?;
        for (pid, day_str, qty) in rows.flatten() {
            if let Some(&idx) = date_index_map.get(&day_str) {
                let entry = daily_series_map.entry(pid).or_insert([0.0; SERIES_DAYS]);
                entry[idx] += qty.max(0.0);
            }
        }
    }

    let mut in_transit_map: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT poi.sku, COALESCE(SUM(MAX(0, poi.ordered_units - poi.received_units)), 0)
             FROM purchase_order_items poi
             JOIN purchase_orders po ON po.id = poi.order_id
             WHERE po.status IN ('ENVIADO', 'PARCIAL')
             GROUP BY poi.sku",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?;
        for row in rows.flatten() {
            in_transit_map.insert(row.0, row.1);
        }
    }

    let mut suppliers_by_erp: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT product_erp_id, supplier_erp_id FROM product_suppliers ORDER BY is_primary DESC",
    ) {
        if let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        {
            for (pid, sid) in rows.flatten() {
                suppliers_by_erp.entry(pid).or_default().push(sid);
            }
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, erp_id, sku, barcode, name, unit, cost_cents, stock, min_stock, expiration_date, shelf_life_days
         FROM products
         WHERE active = 1 AND is_service = 0 AND COALESCE(is_bundle, 0) = 0
         ORDER BY name ASC",
    )?;

    let mut items: Vec<ProjectionItemDto> = Vec::new();
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, f64>(7)?,
            r.get::<_, f64>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, Option<i64>>(10)?,
        ))
    })?;

    let empty_series = [0.0_f64; SERIES_DAYS];

    for row in rows {
        let (id, erp_id, sku, barcode, name, unit, cost_cents, stock, min_stock, expiration_date, shelf_life_days) = row?;
        let clean_exp = expiration_date.filter(|s| !s.trim().is_empty());
        let clean_shelf = shelf_life_days.filter(|&d| d > 0);
        let max_shelf_days = clean_shelf.or_else(|| {
            clean_exp
                .as_deref()
                .and_then(|exp| calc_days_until_expiration(&conn, exp))
        });
        let series = daily_series_map.get(&id).unwrap_or(&empty_series);
        let in_transit = in_transit_map.get(&sku).copied().unwrap_or(0.0);
        let proj = compute_smart_projection_v2(
            series,
            coverage_days,
            buffer_pct,
            stock,
            in_transit,
            min_stock,
            today_weekday,
            max_shelf_days,
        );

        let supplier_ids = erp_id
            .as_ref()
            .and_then(|eid| suppliers_by_erp.get(eid).cloned())
            .unwrap_or_default();

        items.push(ProjectionItemDto {
            local_product_id: Some(id),
            erp_product_id: erp_id,
            sku,
            barcode,
            name,
            unit,
            cost_cents,
            current_stock: stock,
            in_transit_units: in_transit,
            sold_in_period: proj.sold_in_period,
            daily_sales: proj.daily_sales,
            projected_base_units: proj.projected_base_units,
            buffer_units: proj.buffer_units,
            suggested_units: proj.suggested_units,
            days_of_stock: proj.days_of_stock,
            trend_pct: proj.trend_pct,
            confidence: proj.confidence,
            expiration_date: clean_exp,
            shelf_life_days: clean_shelf,
            supplier_ids,
        });
    }

    items.sort_by(|a, b| {
        a.days_of_stock
            .partial_cmp(&b.days_of_stock)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.suggested_units.cmp(&a.suggested_units))
    });

    Ok(PurchaseProjectionResponse {
        source: "local_offline".into(),
        history_days: SERIES_DAYS as i64,
        coverage_days,
        buffer_pct,
        warehouse_id,
        items,
    })
}

fn calc_days_until_expiration(conn: &Connection, exp_date: &str) -> Option<i64> {
    let trimmed = exp_date.trim();
    if trimmed.len() != 10 {
        return None;
    }
    conn.query_row(
        "SELECT CAST(julianday(?1) - julianday(date('now', 'localtime')) AS INTEGER)",
        params![trimmed],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
}

pub(crate) fn set_product_expiration_date_in_conn(
    conn: &Connection,
    local_product_id: Option<i64>,
    erp_product_id: Option<String>,
    sku: Option<String>,
    expiration_date: Option<String>,
) -> AppResult<Option<String>> {
    let clean_date = expiration_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    if let Some(ref d) = clean_date {
        let valid_len = d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-';
        if !valid_len {
            return Err(AppError::Validation(
                "Formato de fecha de caducidad inválido (esperado YYYY-MM-DD)".into(),
            ));
        }
    }

    let affected = if let Some(lid) = local_product_id {
        conn.execute(
            "UPDATE products SET expiration_date = ?1, updated_at = datetime('now') WHERE id = ?2",
            params![&clean_date, lid],
        )?
    } else if let Some(ref eid) = erp_product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        conn.execute(
            "UPDATE products SET expiration_date = ?1, updated_at = datetime('now') WHERE erp_id = ?2",
            params![&clean_date, eid],
        )?
    } else if let Some(ref s) = sku.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        conn.execute(
            "UPDATE products SET expiration_date = ?1, updated_at = datetime('now') WHERE sku = ?2",
            params![&clean_date, s],
        )?
    } else {
        return Err(AppError::Validation(
            "Se requiere identificar el producto para guardar su fecha de caducidad".into(),
        ));
    };

    if affected == 0 {
        return Err(AppError::Validation(
            "Producto no encontrado en la base local".into(),
        ));
    }

    Ok(clean_date)
}

#[tauri::command]
pub async fn set_product_expiration_date(
    db: State<'_, Db>,
    local_product_id: Option<i64>,
    erp_product_id: Option<String>,
    sku: Option<String>,
    expiration_date: Option<String>,
) -> AppResult<Option<String>> {
    let conn = db.conn()?;
    set_product_expiration_date_in_conn(&conn, local_product_id, erp_product_id, sku, expiration_date)
}

#[tauri::command]
pub async fn set_product_shelf_life_days(
    db: State<'_, Db>,
    local_product_id: Option<i64>,
    erp_product_id: Option<String>,
    sku: Option<String>,
    shelf_life_days: Option<i64>,
) -> AppResult<Option<i64>> {
    let clean_days = shelf_life_days.filter(|&d| d > 0);
    if let Some(d) = clean_days {
        if d > 3650 {
            return Err(AppError::Validation(
                "Los días de duración deben estar entre 1 y 3650".into(),
            ));
        }
    }

    let conn = db.conn()?;
    let affected = if let Some(lid) = local_product_id {
        conn.execute(
            "UPDATE products SET shelf_life_days = ?1, updated_at = datetime('now') WHERE id = ?2",
            params![clean_days, lid],
        )?
    } else if let Some(ref eid) = erp_product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        conn.execute(
            "UPDATE products SET shelf_life_days = ?1, updated_at = datetime('now') WHERE erp_id = ?2",
            params![clean_days, eid],
        )?
    } else if let Some(ref s) = sku.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        conn.execute(
            "UPDATE products SET shelf_life_days = ?1, updated_at = datetime('now') WHERE sku = ?2",
            params![clean_days, s],
        )?
    } else {
        return Err(AppError::Validation(
            "Se requiere identificar el producto para guardar su duración en días".into(),
        ));
    };

    if affected == 0 {
        return Err(AppError::Validation(
            "Producto no encontrado en la base local".into(),
        ));
    }

    Ok(clean_days)
}

static PRODUCT_HISTORY_ENDPOINT_404: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 📊 Obtiene el historial diario de ventas (60 días) de un producto para el gráfico de detalle.
/// Intenta primero el ERP (todas las cajas) y hace fallback a SQLite local (`db.read_conn()`).
#[tauri::command]
pub async fn get_product_sales_history(
    db: State<'_, Db>,
    input: ProductSalesHistoryInput,
) -> AppResult<ProductSalesHistoryResponse> {
    let coverage_days = input.coverage_days.unwrap_or(14).clamp(1, 90);
    let buffer_pct = input.buffer_pct.unwrap_or(10).clamp(0, 15);
    let warehouse_id = input
        .warehouse_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all")
        .to_string();

    let cfg = {
        let conn = db.read_conn()?;
        resolve_erp_config(&conn)
    };

    if cfg.has_token() && !PRODUCT_HISTORY_ENDPOINT_404.load(std::sync::atomic::Ordering::Relaxed) {
        let mut qs = format!(
            "bodegaId={}&diasCobertura={}&colchonPct={}",
            warehouse_id, coverage_days, buffer_pct
        );
        if let Some(ref eid) = input.erp_product_id {
            if !eid.trim().is_empty() {
                qs.push_str(&format!("&productoId={}", eid.trim()));
            }
        }
        if !input.sku.trim().is_empty() {
            qs.push_str(&format!("&sku={}", input.sku.trim()));
        }
        let url = format!(
            "{}?{}",
            cfg.endpoint("/api/pos/v1/sync/pedidos/proyeccion/producto"),
            qs
        );

        if let Ok(res) = ErpClient::shared()
            .get(&url)
            .timeout(Duration::from_secs(6))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send()
            .await
        {
            if res.status() == reqwest::StatusCode::NOT_FOUND {
                PRODUCT_HISTORY_ENDPOINT_404.store(true, std::sync::atomic::Ordering::Relaxed);
            } else if res.status().is_success() {
                if let Ok(json) = res.json::<Value>().await {
                    let data = &json["data"];
                    if let Some(points_arr) = data["dailyPoints"].as_array() {
                        let daily_points: Vec<DailySalesPointOrderDto> = points_arr
                            .iter()
                            .map(|pt| DailySalesPointOrderDto {
                                date: pt["date"].as_str().unwrap_or_default().to_string(),
                                weekday: pt["weekday"].as_i64().unwrap_or(0),
                                units_sold: pt["unitsSold"].as_f64().unwrap_or(0.0),
                            })
                            .collect();
                        let weekday_factors: Vec<f64> = data["weekdayFactors"]
                            .as_array()
                            .map(|a| a.iter().filter_map(|v| v.as_f64()).collect())
                            .unwrap_or_else(|| vec![1.0; 7]);

                        return Ok(ProductSalesHistoryResponse {
                            source: "cloud_all_registers".into(),
                            erp_product_id: data["erpProductId"].as_str().map(|s| s.to_string()),
                            sku: data["sku"].as_str().unwrap_or(&input.sku).to_string(),
                            name: data["name"].as_str().unwrap_or_default().to_string(),
                            unit: data["unit"].as_str().unwrap_or("UND").to_string(),
                            current_stock: data["currentStock"].as_f64().unwrap_or(0.0),
                            in_transit_units: data["inTransitUnits"].as_f64().unwrap_or(0.0),
                            total_sold_7d: data["totalSold7d"].as_f64().unwrap_or(0.0),
                            total_sold_14d: data["totalSold14d"].as_f64().unwrap_or(0.0),
                            total_sold_30d: data["totalSold30d"].as_f64().unwrap_or(0.0),
                            total_sold_60d: data["totalSold60d"].as_f64().unwrap_or(0.0),
                            peak_date: data["peakDate"].as_str().map(|s| s.to_string()),
                            peak_units: data["peakUnits"].as_f64().unwrap_or(0.0),
                            active_days: data["activeDays"].as_i64().unwrap_or(60),
                            daily_sales: data["dailySales"].as_f64().unwrap_or(0.0),
                            trend_pct: data["trendPct"].as_f64().unwrap_or(0.0),
                            confidence: data["confidence"].as_str().unwrap_or("baja").to_string(),
                            projected_base_units: data["projectedBaseUnits"].as_i64().unwrap_or(0),
                            buffer_units: data["bufferUnits"].as_i64().unwrap_or(0),
                            suggested_units: data["suggestedUnits"].as_i64().unwrap_or(0),
                            days_of_stock: data["daysOfStock"].as_f64().unwrap_or(999.0),
                            weekday_factors,
                            daily_points,
                        });
                    }
                }
            }
        }
    }

    // Preparar ventana de 60 días locales y datos base del producto (sirve para fallback Kardex nube y fallback Offline)
    let (prod_id, erp_id, sku, name, unit, stock, min_stock, in_transit, dates_and_wd, date_idx) = {
        let conn = db.read_conn()?;
        let (prod_id, erp_id, sku, name, unit, stock, min_stock): (
            Option<i64>,
            Option<String>,
            String,
            String,
            String,
            f64,
            f64,
        ) = if let Some(lid) = input.local_product_id {
            conn.query_row(
                "SELECT id, erp_id, sku, name, unit, stock, min_stock FROM products WHERE id = ?1",
                params![lid],
                |r| {
                    Ok((
                        Some(r.get(0)?),
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .unwrap_or((None, input.erp_product_id.clone(), input.sku.clone(), input.sku.clone(), "UND".into(), 0.0, 0.0))
        } else {
            conn.query_row(
                "SELECT id, erp_id, sku, name, unit, stock, min_stock FROM products WHERE sku = ?1 LIMIT 1",
                params![&input.sku],
                |r| {
                    Ok((
                        Some(r.get(0)?),
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .unwrap_or((None, input.erp_product_id.clone(), input.sku.clone(), input.sku.clone(), "UND".into(), 0.0, 0.0))
        };

        let mut dates_and_wd: Vec<(String, i64)> = Vec::with_capacity(60);
        let mut date_idx: std::collections::HashMap<String, usize> =
            std::collections::HashMap::with_capacity(60);
        {
            let mut d_stmt = conn.prepare(
                "WITH RECURSIVE days(n) AS (
                    SELECT 0
                    UNION ALL
                    SELECT n + 1 FROM days WHERE n < 59
                 )
                 SELECT date('now', 'localtime', '-' || (59 - n) || ' days') AS d,
                        CAST(strftime('%w', date('now', 'localtime', '-' || (59 - n) || ' days')) AS INTEGER) AS wd
                 FROM days",
            )?;
            let rows = d_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            for (idx, row) in rows.flatten().enumerate() {
                date_idx.insert(row.0.clone(), idx);
                dates_and_wd.push(row);
            }
        }

        let in_transit: f64 = conn
            .query_row(
                "SELECT COALESCE(SUM(MAX(0, poi.ordered_units - poi.received_units)), 0)
                 FROM purchase_order_items poi
                 JOIN purchase_orders po ON po.id = poi.order_id
                 WHERE po.status IN ('ENVIADO', 'PARCIAL') AND poi.sku = ?1",
                params![&sku],
                |r| r.get(0),
            )
            .unwrap_or(0.0);

        (prod_id, erp_id, sku, name, unit, stock, min_stock, in_transit, dates_and_wd, date_idx)
    };

    const SERIES_DAYS: usize = 60;
    let mut units_by_day = [0.0_f64; SERIES_DAYS];
    let mut resolved_source = "local_offline";

    // Nivel 2 (Nube universal compatible con ERP en producción): consultar /api/pos/v1/sync/kardex
    if cfg.has_token() {
        let from_date = dates_and_wd.first().map(|x| x.0.clone()).unwrap_or_default();
        let kardex_url = cfg.endpoint("/api/pos/v1/sync/kardex");
        let kardex_payload = serde_json::json!({
            "warehouseId": if warehouse_id == "all" { serde_json::Value::Null } else { serde_json::json!(&warehouse_id) },
            "erpProductId": input.erp_product_id.as_deref().or(erp_id.as_deref()),
            "sku": &sku,
            "fromDate": from_date,
            "limit": 500,
            "offset": 0,
        });

        if let Ok(res) = ErpClient::shared()
            .post(&kardex_url)
            .timeout(Duration::from_secs(10))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .json(&kardex_payload)
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(json) = res.json::<Value>().await {
                    if let Some(movs) = json["data"]["movements"].as_array() {
                        // Usar statement cacheado para evitar re-compilar SQL por cada movimiento
                        let conn = db.read_conn().ok();
                        let mut date_cache: std::collections::HashMap<String, String> =
                            std::collections::HashMap::new();
                        for m in movs {
                            let kind = m["kind"].as_str().unwrap_or_default();
                            let tipo = m["tipoMovimiento"].as_str().unwrap_or_default().to_uppercase();
                            let is_sale = kind == "sale" || tipo.contains("VENTA");
                            if !is_sale {
                                continue;
                            }
                            let qty = m["quantity"].as_f64().unwrap_or(0.0).abs();
                            if qty <= 0.0 {
                                continue;
                            }
                            let created = m["createdAt"].as_str().unwrap_or_default();
                            // Agrupar por prefijo YYYY-MM-DDTHH para minimizar conversiones de zona horaria
                            let hour_key: String = created.chars().take(13).collect();
                            let local_day = if let Some(cached) = date_cache.get(&hour_key) {
                                cached.clone()
                            } else {
                                let resolved = conn
                                    .as_ref()
                                    .and_then(|c| {
                                        c.prepare_cached("SELECT date(?1, 'localtime')")
                                            .ok()
                                            .and_then(|mut s| s.query_row(params![created], |r| r.get::<_, String>(0)).ok())
                                    })
                                    .unwrap_or_else(|| created.chars().take(10).collect());
                                date_cache.insert(hour_key, resolved.clone());
                                resolved
                            };

                            if let Some(&idx) = date_idx.get(&local_day) {
                                units_by_day[idx] += qty;
                            }
                        }
                        resolved_source = "cloud_all_registers";
                    }
                }
            }
        }
    }

    // Nivel 3: Fallback offline SQLite local si no se obtuvo de la nube
    if resolved_source == "local_offline" {
        let conn = db.read_conn()?;
        if let Some(pid) = prod_id {
            let mut s_stmt = conn.prepare(
                "SELECT date(s.created_at, 'localtime') AS d, COALESCE(SUM(si.quantity), 0)
                 FROM sale_items si
                 JOIN sales s ON s.id = si.sale_id
                 WHERE si.product_id = ?1
                   AND s.status = 'completed'
                   AND date(s.created_at, 'localtime') >= date('now', 'localtime', '-59 days')
                 GROUP BY d",
            )?;
            let rows = s_stmt.query_map(params![pid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
            })?;
            for (d, qty) in rows.flatten() {
                if let Some(&idx) = date_idx.get(&d) {
                    units_by_day[idx] += qty.max(0.0);
                }
            }
        }
    }

    let today_wd = dates_and_wd.last().map(|x| x.1).unwrap_or(0);
    let proj = compute_smart_projection_v2(
        &units_by_day,
        coverage_days,
        buffer_pct,
        stock,
        in_transit,
        min_stock,
        today_wd,
        None,
    );

    let mut peak_date: Option<String> = None;
    let mut peak_units = 0.0_f64;
    let mut daily_points = Vec::with_capacity(SERIES_DAYS);
    for (idx, (d, wd)) in dates_and_wd.into_iter().enumerate() {
        let u = (units_by_day[idx] * 1000.0).round() / 1000.0;
        if u > peak_units {
            peak_units = u;
            peak_date = Some(d.clone());
        }
        daily_points.push(DailySalesPointOrderDto {
            date: d,
            weekday: wd,
            units_sold: u,
        });
    }

    let sum_last = |n: usize| -> f64 {
        let start = SERIES_DAYS.saturating_sub(n);
        let s: f64 = units_by_day[start..].iter().sum();
        (s * 1000.0).round() / 1000.0
    };

    Ok(ProductSalesHistoryResponse {
        source: resolved_source.into(),
        erp_product_id: erp_id,
        sku,
        name,
        unit,
        current_stock: stock,
        in_transit_units: in_transit,
        total_sold_7d: sum_last(7),
        total_sold_14d: sum_last(14),
        total_sold_30d: sum_last(30),
        total_sold_60d: sum_last(60),
        peak_date,
        peak_units,
        active_days: proj.active_days,
        daily_sales: proj.daily_sales,
        trend_pct: proj.trend_pct,
        confidence: proj.confidence,
        projected_base_units: proj.projected_base_units,
        buffer_units: proj.buffer_units,
        suggested_units: proj.suggested_units,
        days_of_stock: proj.days_of_stock,
        weekday_factors: proj.weekday_factors,
        daily_points,
    })
}

fn load_order_by_id(conn: &rusqlite::Connection, order_id: i64) -> AppResult<PurchaseOrderDto> {
    let mut order: PurchaseOrderDto = conn.query_row(
        "SELECT id, erp_id, folio, supplier_id, supplier_name, warehouse_id, warehouse_name,
                status, history_days, coverage_days, buffer_pct, total_units, total_estimated_cents,
                notes, scheduled_order_date, COALESCE(datetime(created_at, 'localtime'), created_at), received_at, synced
         FROM purchase_orders WHERE id = ?1",
        params![order_id],
        |r| {
            Ok(PurchaseOrderDto {
                id: r.get(0)?,
                erp_id: r.get(1)?,
                folio: r.get(2)?,
                supplier_id: r.get(3)?,
                supplier_name: r.get(4)?,
                warehouse_id: r.get(5)?,
                warehouse_name: r.get(6)?,
                status: r.get(7)?,
                history_days: r.get(8)?,
                coverage_days: r.get(9)?,
                buffer_pct: r.get(10)?,
                total_units: r.get(11)?,
                total_estimated_cents: r.get(12)?,
                notes: r.get(13)?,
                scheduled_order_date: r.get(14)?,
                created_at: r.get(15)?,
                received_at: r.get(16)?,
                synced: r.get::<_, i64>(17)? != 0,
                items: Vec::new(),
            })
        },
    )?;

    let mut stmt = conn.prepare(
        "SELECT id, product_id, erp_product_id, sku, name, stock_at_order, daily_sales,
                suggested_units, ordered_units, received_units, unit_cost_cents, subtotal_cents
         FROM purchase_order_items WHERE order_id = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![order_id], |r| {
        Ok(PurchaseOrderItemDto {
            id: r.get(0)?,
            product_id: r.get(1)?,
            erp_product_id: r.get(2)?,
            sku: r.get(3)?,
            name: r.get(4)?,
            stock_at_order: r.get(5)?,
            daily_sales: r.get(6)?,
            suggested_units: r.get(7)?,
            ordered_units: r.get(8)?,
            received_units: r.get(9)?,
            unit_cost_cents: r.get(10)?,
            subtotal_cents: r.get(11)?,
        })
    })?;
    for row in rows {
        order.items.push(row?);
    }

    Ok(order)
}

fn build_purchase_order_sync_payload(dto: &PurchaseOrderDto) -> Value {
    serde_json::json!({
        "folio": dto.folio,
        "proveedorId": dto.supplier_id,
        "proveedorNombre": dto.supplier_name,
        "bodegaId": dto.warehouse_id,
        "bodegaNombre": dto.warehouse_name,
        "estado": dto.status,
        "diasHistorial": dto.history_days,
        "diasCobertura": dto.coverage_days,
        "colchonPct": dto.buffer_pct,
        "observaciones": dto.notes,
        "items": dto.items.iter().map(|it| serde_json::json!({
            "erpProductId": it.erp_product_id,
            "sku": it.sku,
            "nombre": it.name,
            "stockAlMomento": it.stock_at_order,
            "ventaDiaria": it.daily_sales,
            "cantidadSugerida": it.suggested_units,
            "cantidadPedida": it.ordered_units,
            "costoUnitarioCents": it.unit_cost_cents,
        })).collect::<Vec<_>>()
    })
}

async fn push_purchase_order_to_erp(
    db: &Db,
    erp_client: &ErpClient,
    order_id: i64,
    queue_id: i64,
    payload: &Value,
    cfg: &crate::erp_client::ErpConfig,
    sync_cloud_allowed: bool,
) -> Option<PurchaseOrderDto> {
    if !cfg.has_token() || !sync_cloud_allowed {
        return None;
    }
    let url = cfg.endpoint("/api/pos/v1/sync/pedidos");
    if let Ok(res) = erp_client
        .client()
        .post(&url)
        .timeout(Duration::from_secs(12))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .json(payload)
        .send()
        .await
    {
        if res.status().is_success() {
            if let Ok(json) = res.json::<Value>().await {
                let erp_id = json["data"]["pedido"]["id"].as_str().map(|s| s.to_string());
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE purchase_orders SET synced = 1, erp_id = COALESCE(?1, erp_id) WHERE id = ?2",
                        params![erp_id, order_id],
                    );
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                        params![queue_id],
                    );
                    if let Ok(refreshed) = load_order_by_id(&conn, order_id) {
                        return Some(refreshed);
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn create_purchase_order_in_conn(
    conn: &mut Connection,
    input: CreatePurchaseOrderInput,
) -> AppResult<(i64, PurchaseOrderDto, Value, Option<i64>)> {
    if input.items.is_empty() {
        return Err(AppError::Validation(
            "El pedido debe contener al menos un producto".into(),
        ));
    }

    let status = input.status.unwrap_or_else(|| "ENVIADO".into());
    let tx = conn.transaction()?;
    let next_seq: i64 = tx
        .query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM purchase_orders", [], |r| r.get(0))
        .unwrap_or(1);
    let caja_code = get_setting(&tx, "terminal_code")
        .or_else(|| get_setting(&tx, "caja_codigo"))
        .unwrap_or_else(|| "POS".into());
    let folio = format!("PED-{}-{:05}", caja_code.to_uppercase(), next_seq);

    let mut total_units = 0.0_f64;
    let mut total_estimated_cents: i64 = 0;

    for it in &input.items {
        if it.ordered_units <= 0.0 {
            continue;
        }
        total_units += it.ordered_units;
        total_estimated_cents += (it.ordered_units * (it.unit_cost_cents as f64)).round() as i64;
    }

    tx.execute(
        "INSERT INTO purchase_orders (
            folio, supplier_id, supplier_name, warehouse_id, warehouse_name,
            status, history_days, coverage_days, buffer_pct,
            total_units, total_estimated_cents, notes, synced
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0)",
        params![
            folio,
            input.supplier_id,
            input.supplier_name,
            input.warehouse_id,
            input.warehouse_name,
            status,
            input.history_days,
            input.coverage_days,
            input.buffer_pct,
            total_units,
            total_estimated_cents,
            input.notes
        ],
    )?;
    let order_id = tx.last_insert_rowid();

    for it in &input.items {
        if it.ordered_units <= 0.0 {
            continue;
        }
        let subtotal_cents = (it.ordered_units * (it.unit_cost_cents as f64)).round() as i64;
        tx.execute(
            "INSERT INTO purchase_order_items (
                order_id, product_id, erp_product_id, sku, name,
                stock_at_order, daily_sales, suggested_units, ordered_units,
                received_units, unit_cost_cents, subtotal_cents
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11)",
            params![
                order_id,
                it.product_id,
                it.erp_product_id,
                it.sku,
                it.name,
                it.stock_at_order,
                it.daily_sales,
                it.suggested_units,
                it.ordered_units,
                it.unit_cost_cents,
                subtotal_cents
            ],
        )?;
    }

    let dto = load_order_by_id(&tx, order_id)?;
    let payload = build_purchase_order_sync_payload(&dto);

    // Encolar hacia el ERP únicamente cuando el pedido se realiza (no en BORRADOR ni PROGRAMADO)
    let queue_id = if dto.status != "BORRADOR" && dto.status != "PROGRAMADO" {
        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
             VALUES ('purchase_order', ?1, ?2, 'pending')",
            params![order_id, payload.to_string()],
        )?;
        Some(tx.last_insert_rowid())
    } else {
        None
    };

    tx.commit()?;
    Ok((order_id, dto, payload, queue_id))
}

#[tauri::command]
pub async fn create_purchase_order(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    input: CreatePurchaseOrderInput,
) -> AppResult<PurchaseOrderDto> {
    let (order_id, order_dto, payload, queue_id, cfg, sync_cloud_allowed) = {
        let mut conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = get_setting(&conn, "permite_sync_cloud").as_deref() != Some("0");
        let (oid, dto, payload, qid) = create_purchase_order_in_conn(&mut conn, input)?;
        (oid, dto, payload, qid, cfg, allowed)
    };

    // Sincronización inmediata best-effort hacia el ERP únicamente si ya fue encolado (ENVIADO)
    if let Some(qid) = queue_id {
        if let Some(refreshed) = push_purchase_order_to_erp(
            &db,
            &erp_client,
            order_id,
            qid,
            &payload,
            &cfg,
            sync_cloud_allowed,
        )
        .await
        {
            return Ok(refreshed);
        }
    }

    Ok(order_dto)
}

pub(crate) fn update_draft_purchase_order_in_conn(
    conn: &mut Connection,
    order_id: i64,
    input: CreatePurchaseOrderInput,
) -> AppResult<(PurchaseOrderDto, Value, Option<i64>)> {
    if input.items.is_empty() {
        return Err(AppError::Validation(
            "El pedido debe contener al menos un producto".into(),
        ));
    }

    let tx = conn.transaction()?;
    let existing = load_order_by_id(&tx, order_id).map_err(|_| {
        AppError::Validation("El pedido borrador no existe".into())
    })?;
    if existing.status != "BORRADOR" && existing.status != "PROGRAMADO" {
        return Err(AppError::Validation(
            "Solo se pueden editar pedidos en estado BORRADOR o PROGRAMADO".into(),
        ));
    }

    let new_status = input.status.unwrap_or_else(|| existing.status.clone());
    let next_scheduled_date = if new_status == "BORRADOR" {
        None
    } else {
        existing.scheduled_order_date.clone()
    };
    let mut total_units = 0.0_f64;
    let mut total_estimated_cents: i64 = 0;

    for it in &input.items {
        if it.ordered_units <= 0.0 {
            continue;
        }
        total_units += it.ordered_units;
        total_estimated_cents += (it.ordered_units * (it.unit_cost_cents as f64)).round() as i64;
    }

    if total_units <= 0.0 {
        return Err(AppError::Validation(
            "El pedido debe tener al menos una unidad mayor a cero".into(),
        ));
    }

    tx.execute(
        "UPDATE purchase_orders
         SET supplier_id = ?1,
             supplier_name = ?2,
             warehouse_id = ?3,
             warehouse_name = ?4,
             status = ?5,
             history_days = ?6,
             coverage_days = ?7,
             buffer_pct = ?8,
             total_units = ?9,
             total_estimated_cents = ?10,
             notes = ?11,
             scheduled_order_date = ?12
         WHERE id = ?13",
        params![
            input.supplier_id,
            input.supplier_name,
            input.warehouse_id,
            input.warehouse_name,
            new_status,
            input.history_days,
            input.coverage_days,
            input.buffer_pct,
            total_units,
            total_estimated_cents,
            input.notes,
            next_scheduled_date,
            order_id
        ],
    )?;

    tx.execute(
        "DELETE FROM purchase_order_items WHERE order_id = ?1",
        params![order_id],
    )?;

    for it in &input.items {
        if it.ordered_units <= 0.0 {
            continue;
        }
        let subtotal_cents = (it.ordered_units * (it.unit_cost_cents as f64)).round() as i64;
        tx.execute(
            "INSERT INTO purchase_order_items (
                order_id, product_id, erp_product_id, sku, name,
                stock_at_order, daily_sales, suggested_units, ordered_units,
                received_units, unit_cost_cents, subtotal_cents
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11)",
            params![
                order_id,
                it.product_id,
                it.erp_product_id,
                it.sku,
                it.name,
                it.stock_at_order,
                it.daily_sales,
                it.suggested_units,
                it.ordered_units,
                it.unit_cost_cents,
                subtotal_cents
            ],
        )?;
    }

    let dto = load_order_by_id(&tx, order_id)?;
    let payload = build_purchase_order_sync_payload(&dto);

    // Encolar hacia el ERP únicamente si el borrador/programado se finalizó a ENVIADO
    let queue_id = if dto.status != "BORRADOR" && dto.status != "PROGRAMADO" {
        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
             VALUES ('purchase_order', ?1, ?2, 'pending')",
            params![order_id, payload.to_string()],
        )?;
        Some(tx.last_insert_rowid())
    } else {
        None
    };

    tx.commit()?;
    Ok((dto, payload, queue_id))
}

#[tauri::command]
pub async fn update_draft_purchase_order(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    order_id: i64,
    input: CreatePurchaseOrderInput,
) -> AppResult<PurchaseOrderDto> {
    let (order_dto, payload, queue_id, cfg, sync_cloud_allowed) = {
        let mut conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = get_setting(&conn, "permite_sync_cloud").as_deref() != Some("0");
        let (dto, payload, qid) = update_draft_purchase_order_in_conn(&mut conn, order_id, input)?;
        (dto, payload, qid, cfg, allowed)
    };

    if let Some(qid) = queue_id {
        if let Some(refreshed) = push_purchase_order_to_erp(
            &db,
            &erp_client,
            order_id,
            qid,
            &payload,
            &cfg,
            sync_cloud_allowed,
        )
        .await
        {
            return Ok(refreshed);
        }
    }

    Ok(order_dto)
}

pub(crate) fn delete_draft_purchase_order_in_conn(
    conn: &mut Connection,
    order_id: i64,
) -> AppResult<()> {
    let tx = conn.transaction()?;
    let status: String = tx
        .query_row(
            "SELECT status FROM purchase_orders WHERE id = ?1",
            params![order_id],
            |r| r.get(0),
        )
        .map_err(|_| AppError::Validation("El pedido borrador no existe".into()))?;

    if status != "BORRADOR" && status != "PROGRAMADO" {
        return Err(AppError::Validation(
            "Solo se pueden eliminar pedidos en estado BORRADOR o PROGRAMADO".into(),
        ));
    }

    tx.execute(
        "DELETE FROM purchase_order_items WHERE order_id = ?1",
        params![order_id],
    )?;
    tx.execute(
        "DELETE FROM purchase_orders WHERE id = ?1",
        params![order_id],
    )?;
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub async fn delete_draft_purchase_order(db: State<'_, Db>, order_id: i64) -> AppResult<()> {
    let mut conn = db.conn()?;
    delete_draft_purchase_order_in_conn(&mut conn, order_id)
}

fn validate_ymd_date(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let y: Result<i32, _> = raw[0..4].parse();
    let m: Result<u32, _> = raw[5..7].parse();
    let d: Result<u32, _> = raw[8..10].parse();
    matches!((y, m, d), (Ok(yr), Ok(mo), Ok(dy)) if (2000..=2100).contains(&yr) && (1..=12).contains(&mo) && (1..=31).contains(&dy))
}

pub(crate) fn schedule_purchase_order_in_conn(
    conn: &mut Connection,
    order_id: i64,
    scheduled_order_date: Option<String>,
) -> AppResult<PurchaseOrderDto> {
    let tx = conn.transaction()?;
    let existing = load_order_by_id(&tx, order_id)
        .map_err(|_| AppError::Validation("El pedido no existe".into()))?;

    if existing.status != "BORRADOR" && existing.status != "PROGRAMADO" {
        return Err(AppError::Validation(
            "Solo se puede programar la fecha de pedidos en estado BORRADOR o PROGRAMADO".into(),
        ));
    }

    let cleaned = scheduled_order_date
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (next_status, next_date) = match cleaned {
        Some(date_str) => {
            if !validate_ymd_date(&date_str) {
                return Err(AppError::Validation(
                    "Formato de fecha inválido. Usa AAAA-MM-DD.".into(),
                ));
            }
            ("PROGRAMADO", Some(date_str))
        }
        None => ("BORRADOR", None),
    };

    tx.execute(
        "UPDATE purchase_orders
         SET status = ?1,
             scheduled_order_date = ?2
         WHERE id = ?3",
        params![next_status, next_date, order_id],
    )?;

    let updated = load_order_by_id(&tx, order_id)?;
    tx.commit()?;
    Ok(updated)
}

#[tauri::command]
pub async fn schedule_purchase_order(
    db: State<'_, Db>,
    order_id: i64,
    scheduled_order_date: Option<String>,
) -> AppResult<PurchaseOrderDto> {
    let mut conn = db.conn()?;
    schedule_purchase_order_in_conn(&mut conn, order_id, scheduled_order_date)
}

#[tauri::command]
pub async fn list_purchase_orders(db: State<'_, Db>) -> AppResult<Vec<PurchaseOrderDto>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT id FROM purchase_orders ORDER BY id DESC LIMIT 50")?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    let mut list = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(order) = load_order_by_id(&conn, id) {
            list.push(order);
        }
    }
    Ok(list)
}

pub(crate) fn update_purchase_order_status_in_conn(
    conn: &mut Connection,
    order_id: i64,
    status: &str,
    receive_into_stock: bool,
) -> AppResult<(PurchaseOrderDto, PurchaseOrderDto, i64, bool)> {
    let tx = conn.transaction()?;
    let order_before = load_order_by_id(&tx, order_id)?;
    let already_received = order_before.status == "RECIBIDO";
    let will_receive_stock = status == "RECIBIDO" && receive_into_stock && !already_received;

    if will_receive_stock {
        let preferred_wh = order_before
            .warehouse_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| get_setting(&tx, "bodega_id"))
            .unwrap_or_else(|| "bod-default".to_string());

        let wh_exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM warehouses WHERE id = ?1)",
                params![&preferred_wh],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            != 0;
        let warehouse_id = if wh_exists {
            preferred_wh
        } else {
            "bod-default".to_string()
        };

        let caja_id = get_setting(&tx, "caja_id");
        let caja_code = get_setting(&tx, "caja_codigo").or_else(|| get_setting(&tx, "terminal_code"));
        let caja_name = get_setting(&tx, "caja_nombre");
        let reference = format!("Pedido #{}", order_before.folio);

        for it in &order_before.items {
            if it.ordered_units <= 0.0 {
                continue;
            }
            if let Some(pid) = it.product_id {
                let balance_before: f64 = tx
                    .query_row("SELECT stock FROM products WHERE id = ?1", params![pid], |r| r.get(0))
                    .unwrap_or(0.0);
                let balance_after = balance_before + it.ordered_units;

                tx.execute(
                    "UPDATE products SET stock = stock + ?1, updated_at = datetime('now') WHERE id = ?2",
                    params![it.ordered_units, pid],
                )?;

                tx.execute(
                    "INSERT INTO inventory_movements (
                        product_id, kind, quantity, reference, warehouse_id,
                        balance_before, balance_after, unit_cost_cents,
                        caja_id, caja_code, caja_name
                     ) VALUES (?1, 'purchase_receipt', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        pid,
                        it.ordered_units,
                        &reference,
                        &warehouse_id,
                        balance_before,
                        balance_after,
                        it.unit_cost_cents,
                        caja_id,
                        caja_code,
                        caja_name
                    ],
                )?;
            }
            tx.execute(
                "UPDATE purchase_order_items SET received_units = ordered_units WHERE id = ?1",
                params![it.id],
            )?;
        }
    }

    tx.execute(
        "UPDATE purchase_orders
         SET status = ?1,
             received_at = CASE WHEN ?1 = 'RECIBIDO' THEN datetime('now') ELSE received_at END
         WHERE id = ?2",
        params![status, order_id],
    )?;

    let order_after = load_order_by_id(&tx, order_id)?;

    // Si estaba en BORRADOR o PROGRAMADO y pasa a ENVIADO (Realizar Pedido), encolar creación 'purchase_order' hacia el ERP.
    // Si permanece en BORRADOR o PROGRAMADO, no encolar nada. Para el resto de transiciones, encolar 'purchase_order_status'.
    let was_local_draft = order_before.status == "BORRADOR" || order_before.status == "PROGRAMADO";
    let stays_local_draft = status == "BORRADOR" || status == "PROGRAMADO";
    let queue_id = if was_local_draft && status == "ENVIADO" {
        let create_payload = build_purchase_order_sync_payload(&order_after);
        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
             VALUES ('purchase_order', ?1, ?2, 'pending')",
            params![order_id, create_payload.to_string()],
        )?;
        tx.last_insert_rowid()
    } else if was_local_draft && stays_local_draft {
        0
    } else {
        let status_payload = serde_json::json!({
            "orderId": order_id,
            "erpId": order_before.erp_id,
            "folio": order_before.folio,
            "estado": status,
            "ingresarStock": will_receive_stock,
            "bodegaId": order_before.warehouse_id,
        });

        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
             VALUES ('purchase_order_status', ?1, ?2, 'pending')",
            params![order_id, status_payload.to_string()],
        )?;
        tx.last_insert_rowid()
    };

    tx.commit()?;
    Ok((order_before, order_after, queue_id, will_receive_stock))
}

#[tauri::command]
pub async fn update_purchase_order_status(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    order_id: i64,
    status: String,
    receive_into_stock: bool,
) -> AppResult<PurchaseOrderDto> {
    let (cfg, sync_cloud_allowed, order_before, order_after, queue_id, will_receive_stock, has_pending_create) = {
        let mut conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = get_setting(&conn, "permite_sync_cloud").as_deref() != Some("0");
        let (before, after, qid, received_now) =
            update_purchase_order_status_in_conn(&mut conn, order_id, &status, receive_into_stock)?;
        let pending_create: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue
                 WHERE entity_type = 'purchase_order' AND entity_id = ?1 AND status IN ('pending', 'in_flight')",
                params![order_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (cfg, allowed, before, after, qid, received_now, pending_create > 0)
    };

    if (order_before.status == "BORRADOR" || order_before.status == "PROGRAMADO") && status == "ENVIADO" {
        if queue_id > 0 {
            let create_payload = build_purchase_order_sync_payload(&order_after);
            if let Some(refreshed) = push_purchase_order_to_erp(
                &db,
                &erp_client,
                order_id,
                queue_id,
                &create_payload,
                &cfg,
                sync_cloud_allowed,
            )
            .await
            {
                return Ok(refreshed);
            }
        }
        return Ok(order_after);
    }

    if queue_id > 0 && cfg.has_token() && sync_cloud_allowed && !has_pending_create {
        let target_key = order_before.erp_id.as_deref().unwrap_or(&order_before.folio);
        let url = cfg.endpoint(&format!("/api/pos/v1/sync/pedidos/{}", target_key));

        if let Ok(res) = erp_client
            .client()
            .patch(&url)
            .timeout(Duration::from_secs(12))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .json(&serde_json::json!({
                "estado": status,
                "ingresarStock": will_receive_stock,
                "bodegaId": order_before.warehouse_id,
            }))
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                        params![queue_id],
                    );
                }
            }
        }
    }

    Ok(order_after)
}

/// Registra la recepción verificada ítem por ítem (completa, parcial y/o con extras de catálogo o comunes)
/// SIN modificar `products.stock` ni `inventory_movements`.
pub(crate) fn receive_purchase_order_in_conn(
    conn: &mut Connection,
    input: ReceivePurchaseOrderInput,
) -> AppResult<(PurchaseOrderDto, PurchaseOrderDto, i64)> {
    let tx = conn.transaction()?;
    let order_before = load_order_by_id(&tx, input.order_id)
        .map_err(|_| AppError::Validation("El pedido no existe".into()))?;

    if order_before.status != "ENVIADO" && order_before.status != "PARCIAL" {
        return Err(AppError::Validation(
            "Solo se pueden recibir pedidos en estado ENVIADO o PARCIAL".into(),
        ));
    }

    for item in &input.items {
        let qty_now = item.received_units.max(0.0);
        if let Some(oi_id) = item.order_item_id {
            if qty_now > 0.0 {
                tx.execute(
                    "UPDATE purchase_order_items
                     SET received_units = received_units + ?1
                     WHERE id = ?2 AND order_id = ?3",
                    params![qty_now, oi_id, input.order_id],
                )?;
            }
        } else if qty_now > 0.0 {
            let subtotal_cents = (qty_now * (item.unit_cost_cents as f64)).round() as i64;
            tx.execute(
                "INSERT INTO purchase_order_items (
                    order_id, product_id, erp_product_id, sku, name,
                    stock_at_order, daily_sales, suggested_units, ordered_units,
                    received_units, unit_cost_cents, subtotal_cents
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, 0, 0, ?6, ?7, ?8)",
                params![
                    input.order_id,
                    item.product_id,
                    item.erp_product_id,
                    item.sku,
                    item.name,
                    qty_now,
                    item.unit_cost_cents,
                    subtotal_cents
                ],
            )?;
        }
    }

    let next_status = if input.close_order {
        "RECIBIDO"
    } else {
        "PARCIAL"
    };

    tx.execute(
        "UPDATE purchase_orders
         SET status = ?1,
             received_at = CASE WHEN ?1 = 'RECIBIDO' THEN datetime('now') ELSE received_at END
         WHERE id = ?2",
        params![next_status, input.order_id],
    )?;

    let order_after = load_order_by_id(&tx, input.order_id)?;

    let status_payload = serde_json::json!({
        "orderId": input.order_id,
        "erpId": order_before.erp_id,
        "folio": order_before.folio,
        "estado": next_status,
        "ingresarStock": false,
        "bodegaId": order_before.warehouse_id,
    });

    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
         VALUES ('purchase_order_status', ?1, ?2, 'pending')",
        params![input.order_id, status_payload.to_string()],
    )?;
    let queue_id = tx.last_insert_rowid();

    tx.commit()?;
    Ok((order_before, order_after, queue_id))
}

#[tauri::command]
pub async fn receive_purchase_order(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    input: ReceivePurchaseOrderInput,
) -> AppResult<PurchaseOrderDto> {
    let (cfg, sync_cloud_allowed, order_before, order_after, queue_id, has_pending_create) = {
        let mut conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = get_setting(&conn, "permite_sync_cloud").as_deref() != Some("0");
        let order_id = input.order_id;
        let (before, after, qid) = receive_purchase_order_in_conn(&mut conn, input)?;
        let pending_create: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue
                 WHERE entity_type = 'purchase_order' AND entity_id = ?1 AND status IN ('pending', 'in_flight')",
                params![order_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (cfg, allowed, before, after, qid, pending_create > 0)
    };

    if queue_id > 0 && cfg.has_token() && sync_cloud_allowed && !has_pending_create {
        let target_key = order_before.erp_id.as_deref().unwrap_or(&order_before.folio);
        let url = cfg.endpoint(&format!("/api/pos/v1/sync/pedidos/{}", target_key));

        if let Ok(res) = erp_client
            .client()
            .patch(&url)
            .timeout(Duration::from_secs(12))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .json(&serde_json::json!({
                "estado": order_after.status,
                "ingresarStock": false,
                "bodegaId": order_before.warehouse_id,
            }))
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                        params![queue_id],
                    );
                }
            }
        }
    }

    Ok(order_after)
}

fn resolve_product_erp_id(
    conn: &rusqlite::Connection,
    product_erp_id: Option<String>,
    local_product_id: Option<i64>,
) -> Option<String> {
    if let Some(eid) = product_erp_id {
        let t = eid.trim().to_string();
        if !t.is_empty() {
            return Some(t);
        }
    }
    if let Some(lid) = local_product_id {
        if let Ok(eid) = conn.query_row(
            "SELECT erp_id FROM products WHERE id = ?1",
            params![lid],
            |r| r.get::<_, Option<String>>(0),
        ) {
            if let Some(s) = eid {
                let t = s.trim().to_string();
                if !t.is_empty() {
                    return Some(t);
                }
            }
        }
    }
    None
}

#[tauri::command]
pub async fn get_product_suppliers(
    db: State<'_, Db>,
    product_erp_id: Option<String>,
    local_product_id: Option<i64>,
) -> AppResult<Vec<String>> {
    let conn = db.conn()?;
    let Some(prod_id) = resolve_product_erp_id(&conn, product_erp_id, local_product_id) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare(
        "SELECT supplier_erp_id FROM product_suppliers WHERE product_erp_id = ?1 ORDER BY is_primary DESC",
    )?;
    let rows = stmt.query_map(params![prod_id], |r| r.get::<_, String>(0))?;
    Ok(rows.flatten().collect())
}

pub(crate) fn set_product_suppliers_in_conn(
    conn: &mut Connection,
    product_erp_id: Option<String>,
    local_product_id: Option<i64>,
    supplier_erp_ids: Vec<String>,
) -> AppResult<(String, Vec<String>, i64)> {
    let prod_id = resolve_product_erp_id(conn, product_erp_id, local_product_id).ok_or_else(|| {
        AppError::Validation("El producto aún no está sincronizado con el ERP".into())
    })?;

    let mut unique_ids: Vec<String> = Vec::new();
    for sid in supplier_erp_ids {
        let t = sid.trim().to_string();
        if !t.is_empty() && !unique_ids.contains(&t) {
            unique_ids.push(t);
        }
    }

    let resolved_local_id: i64 = local_product_id
        .or_else(|| {
            conn.query_row(
                "SELECT id FROM products WHERE erp_id = ?1 LIMIT 1",
                params![&prod_id],
                |r| r.get::<_, i64>(0),
            )
            .ok()
        })
        .unwrap_or(0);

    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM product_suppliers WHERE product_erp_id = ?1",
        params![&prod_id],
    )?;
    for (idx, sid) in unique_ids.iter().enumerate() {
        let is_primary: i64 = if idx == 0 { 1 } else { 0 };
        tx.execute(
            "INSERT INTO product_suppliers (product_erp_id, supplier_erp_id, is_primary, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'))
             ON CONFLICT(product_erp_id, supplier_erp_id) DO UPDATE SET
                is_primary = excluded.is_primary,
                updated_at = datetime('now')",
            params![&prod_id, sid, is_primary],
        )?;
    }

    // Reemplazar eventos pendientes anteriores del mismo producto para enviar siempre el estado final
    let _ = tx.execute(
        "UPDATE sync_queue
         SET status = 'synced', synced_at = datetime('now'), last_error = NULL
         WHERE entity_type = 'product_suppliers'
           AND status = 'pending'
           AND json_extract(payload, '$.productoId') = ?1",
        params![&prod_id],
    );

    let payload = serde_json::json!({
        "productoId": &prod_id,
        "proveedorIds": &unique_ids,
    });
    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
         VALUES ('product_suppliers', ?1, ?2, 'pending')",
        params![resolved_local_id, payload.to_string()],
    )?;
    let queue_id = tx.last_insert_rowid();

    tx.commit()?;
    Ok((prod_id, unique_ids, queue_id))
}

#[tauri::command]
pub async fn set_product_suppliers(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    product_erp_id: Option<String>,
    local_product_id: Option<i64>,
    supplier_erp_ids: Vec<String>,
) -> AppResult<Vec<String>> {
    let (prod_id, unique_ids, queue_id, cfg, sync_cloud_allowed) = {
        let mut conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = get_setting(&conn, "permite_sync_cloud").as_deref() != Some("0");
        let (pid, ids, qid) = set_product_suppliers_in_conn(
            &mut conn,
            product_erp_id,
            local_product_id,
            supplier_erp_ids,
        )?;
        (pid, ids, qid, cfg, allowed)
    };

    if cfg.has_token() && sync_cloud_allowed {
        let url = cfg.endpoint("/api/pos/v1/sync/productos/proveedores");
        if let Ok(res) = erp_client
            .client()
            .post(&url)
            .timeout(Duration::from_secs(10))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .json(&serde_json::json!({
                "productoId": prod_id,
                "proveedorIds": unique_ids,
            }))
            .send()
            .await
        {
            if res.status().is_success() {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                        params![queue_id],
                    );
                }
            }
        }
    }

    Ok(unique_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_projection_anti_expiration_buffer_math() {
        // Caso 1: 90 und vendidas en 30 días (3.0/día), cubrir 14 días (2 sem), margen 10%, stock 11
        // Base = 42, Colchón = ceil(4.2) = 5, Meta = 47, Sugerido = 47 - 11 = 36
        let (daily, base, buf, sug, days) =
            compute_net_units_projection(90.0, 30, 14, 10, 11.0, 0.0, 0.0);
        assert!((daily - 3.0).abs() < 1e-6);
        assert_eq!(base, 42);
        assert_eq!(buf, 5);
        assert_eq!(sug, 36);
        assert!((days - 3.7).abs() < 0.15);

        // Caso 2: Baja rotación perecedero (base <= 5): tope de colchón = +1 unidad
        // 6 und en 30 días (0.2/día), cubrir 14 días -> base = 2.8 (ceil 3), colchón = 1, meta = 4, stock = 1 -> sugerido = 3
        let (_, base2, buf2, sug2, _) =
            compute_net_units_projection(6.0, 30, 14, 15, 1.0, 0.0, 0.0);
        assert_eq!(base2, 3);
        assert_eq!(buf2, 1);
        assert_eq!(sug2, 3);
    }

    #[test]
    fn test_smart_projection_v2_outliers_new_product_and_shelf_life() {
        // 1. Outlier winsorizing: 2 und/día normales + 1 pico atípico de 80 und
        let mut outlier_series = [2.0_f64; 60];
        outlier_series[50] = 80.0;
        let res_out = compute_smart_projection_v2(&outlier_series, 14, 10, 0.0, 0.0, 0.0, 2, None);
        assert!(res_out.daily_sales < 2.5, "Winsorizing debe acotar el pico atípico");

        // 2. Producto nuevo: solo 7 días con ventas (4 und/día) -> no diluir en 60 días
        let mut new_prod = [0.0_f64; 60];
        for v in new_prod.iter_mut().skip(53) {
            *v = 4.0;
        }
        let res_new = compute_smart_projection_v2(&new_prod, 7, 10, 2.0, 0.0, 0.0, 3, None);
        assert_eq!(res_new.active_days, 7);
        assert!((res_new.daily_sales - 4.0).abs() < 0.05);
        assert_eq!(res_new.projected_base_units, 28);

        // 3. Tope anti-vencimiento (shelf life = 10d con venta 2/día -> máx vendible 20, stock 5 -> máx pedir 15)
        let steady = [2.0_f64; 60];
        let res_exp = compute_smart_projection_v2(&steady, 30, 10, 5.0, 0.0, 0.0, 1, Some(10));
        assert_eq!(res_exp.suggested_units, 15);
    }

    fn setup_orders_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO products (id, erp_id, sku, name, unit, price_cents, cost_cents, stock, active)
             VALUES (10, 'erp-p10', 'SKU-10', 'Café Molido', 'pza', 1200000, 800000, 5.0, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO products (id, erp_id, sku, name, unit, price_cents, cost_cents, stock, active)
             VALUES (11, 'erp-p11', 'SKU-11', 'Azúcar', 'pza', 500000, 300000, 8.0, 1)",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn offline_purchase_order_create_and_receive_enqueues_and_records_kardex() {
        let mut conn = setup_orders_db();

        let (order_id, dto, _payload, _qid) = create_purchase_order_in_conn(
            &mut conn,
            CreatePurchaseOrderInput {
                supplier_id: Some("sup-1".into()),
                supplier_name: "Proveedor Test".into(),
                warehouse_id: Some("bod-default".into()),
                warehouse_name: Some("Bodega Principal".into()),
                status: Some("ENVIADO".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 10,
                notes: Some("Pedido offline".into()),
                items: vec![PurchaseOrderItemInput {
                    product_id: Some(10),
                    erp_product_id: Some("erp-p10".into()),
                    sku: "SKU-10".into(),
                    name: "Café Molido".into(),
                    stock_at_order: 5.0,
                    daily_sales: 1.0,
                    suggested_units: 12.0,
                    ordered_units: 12.0,
                    unit_cost_cents: 800000,
                }],
            },
        )
        .unwrap();

        assert!(!dto.synced);
        let po_queue_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE entity_type = 'purchase_order' AND entity_id = ?1 AND status = 'pending'",
                params![order_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(po_queue_count, 1);

        // Recibir pedido offline con ingreso a stock
        let (_before, after, _status_qid, received_now) =
            update_purchase_order_status_in_conn(&mut conn, order_id, "RECIBIDO", true).unwrap();
        assert!(received_now);
        assert_eq!(after.status, "RECIBIDO");

        // Verificar stock local incrementado (5 + 12 = 17)
        let new_stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 10", [], |r| r.get(0))
            .unwrap();
        assert!((new_stock - 17.0).abs() < 1e-6);

        // Verificar movimiento 'purchase_receipt' en inventory_movements
        let (kind, qty, bal_before, bal_after): (String, f64, f64, f64) = conn
            .query_row(
                "SELECT kind, quantity, balance_before, balance_after
                 FROM inventory_movements WHERE product_id = 10 ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(kind, "purchase_receipt");
        assert!((qty - 12.0).abs() < 1e-6);
        assert!((bal_before - 5.0).abs() < 1e-6);
        assert!((bal_after - 17.0).abs() < 1e-6);

        // Verificar evento 'purchase_order_status' en sync_queue
        let status_queue_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue
                 WHERE entity_type = 'purchase_order_status'
                   AND entity_id = ?1
                   AND status = 'pending'
                   AND json_extract(payload, '$.estado') = 'RECIBIDO'
                   AND json_extract(payload, '$.ingresarStock') = 1",
                params![order_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status_queue_count, 1);
    }

    #[test]
    fn set_product_suppliers_enqueues_and_sync_suppliers_protects_pending_product() {
        let mut conn = setup_orders_db();

        // Asignar proveedores offline a erp-p10
        let (pid, ids, _qid) = set_product_suppliers_in_conn(
            &mut conn,
            Some("erp-p10".into()),
            Some(10),
            vec!["sup-local-1".into(), "sup-local-2".into()],
        )
        .unwrap();
        assert_eq!(pid, "erp-p10");
        assert_eq!(ids, vec!["sup-local-1".to_string(), "sup-local-2".to_string()]);

        // Simular llegada de sync_suppliers desde ERP con datos obsoletos para erp-p10 y datos nuevos para erp-p11
        let proveedores = vec![
            serde_json::json!({ "id": "sup-erp-old", "nombre": "ERP Old", "activo": true }),
            serde_json::json!({ "id": "sup-erp-new", "nombre": "ERP New", "activo": true }),
        ];
        let relaciones = vec![
            serde_json::json!({ "productoId": "erp-p10", "proveedorId": "sup-erp-old", "esPrincipal": true }),
            serde_json::json!({ "productoId": "erp-p11", "proveedorId": "sup-erp-new", "esPrincipal": true }),
        ];
        apply_suppliers_sync_in_conn(&mut conn, &proveedores, Some(&relaciones)).unwrap();

        // erp-p10 debe conservar su asignación local protegida (no sobrescrita por sup-erp-old)
        let mut stmt = conn
            .prepare("SELECT supplier_erp_id FROM product_suppliers WHERE product_erp_id = 'erp-p10' ORDER BY is_primary DESC")
            .unwrap();
        let p10_sups: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        assert_eq!(p10_sups, vec!["sup-local-1".to_string(), "sup-local-2".to_string()]);

        // erp-p11 (sin eventos pendientes) sí debe recibir la relación del ERP
        let p11_sup: String = conn
            .query_row(
                "SELECT supplier_erp_id FROM product_suppliers WHERE product_erp_id = 'erp-p11'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(p11_sup, "sup-erp-new");
    }

    #[test]
    fn draft_purchase_order_does_not_enqueue_until_sent_and_supports_edit_and_delete() {
        let mut conn = setup_orders_db();

        // 1. Crear pedido en BORRADOR -> NO debe encolar en sync_queue
        let (draft_id, draft_dto, _, qid) = create_purchase_order_in_conn(
            &mut conn,
            CreatePurchaseOrderInput {
                supplier_id: Some("sup-1".into()),
                supplier_name: "Proveedor Uno".into(),
                warehouse_id: Some("bod-default".into()),
                warehouse_name: Some("Bodega Principal".into()),
                status: Some("BORRADOR".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 10,
                notes: Some("Nota borrador".into()),
                items: vec![PurchaseOrderItemInput {
                    product_id: Some(10),
                    erp_product_id: Some("erp-p10".into()),
                    sku: "SKU-10".into(),
                    name: "Café Molido".into(),
                    stock_at_order: 5.0,
                    daily_sales: 1.0,
                    suggested_units: 10.0,
                    ordered_units: 10.0,
                    unit_cost_cents: 800000,
                }],
            },
        )
        .unwrap();
        assert_eq!(draft_dto.status, "BORRADOR");
        assert!(qid.is_none());

        let queued_before: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE entity_type IN ('purchase_order', 'purchase_order_status') AND entity_id = ?1",
                params![draft_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(queued_before, 0, "Un BORRADOR no debe encolarse en sync_queue");

        // 2. Editar borrador manteniendo BORRADOR -> actualiza ítems y sigue sin encolar
        let (updated_draft, _, upd_qid) = update_draft_purchase_order_in_conn(
            &mut conn,
            draft_id,
            CreatePurchaseOrderInput {
                supplier_id: Some("sup-2".into()),
                supplier_name: "Proveedor Dos".into(),
                warehouse_id: Some("bod-default".into()),
                warehouse_name: Some("Bodega Principal".into()),
                status: Some("BORRADOR".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 10,
                notes: Some("Nota editada".into()),
                items: vec![PurchaseOrderItemInput {
                    product_id: Some(10),
                    erp_product_id: Some("erp-p10".into()),
                    sku: "SKU-10".into(),
                    name: "Café Molido".into(),
                    stock_at_order: 5.0,
                    daily_sales: 1.0,
                    suggested_units: 10.0,
                    ordered_units: 15.0,
                    unit_cost_cents: 800000,
                }],
            },
        )
        .unwrap();
        assert_eq!(updated_draft.supplier_name, "Proveedor Dos");
        assert!((updated_draft.total_units - 15.0).abs() < 1e-6);
        assert!(upd_qid.is_none());

        // 3. Realizar Pedido (BORRADOR -> ENVIADO) -> ahora SÍ encola 'purchase_order'
        let (_, sent_dto, sent_qid, _) =
            update_purchase_order_status_in_conn(&mut conn, draft_id, "ENVIADO", false).unwrap();
        assert_eq!(sent_dto.status, "ENVIADO");
        assert!(sent_qid > 0);
        let queued_after: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE entity_type = 'purchase_order' AND entity_id = ?1 AND status = 'pending'",
                params![draft_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(queued_after, 1);

        // 4. Intentar editar o eliminar un pedido ya ENVIADO debe fallar
        assert!(delete_draft_purchase_order_in_conn(&mut conn, draft_id).is_err());
        assert!(update_draft_purchase_order_in_conn(
            &mut conn,
            draft_id,
            CreatePurchaseOrderInput {
                supplier_id: None,
                supplier_name: "X".into(),
                warehouse_id: None,
                warehouse_name: None,
                status: Some("BORRADOR".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 10,
                notes: None,
                items: vec![PurchaseOrderItemInput {
                    product_id: Some(10),
                    erp_product_id: Some("erp-p10".into()),
                    sku: "SKU-10".into(),
                    name: "Café Molido".into(),
                    stock_at_order: 5.0,
                    daily_sales: 1.0,
                    suggested_units: 10.0,
                    ordered_units: 5.0,
                    unit_cost_cents: 800000,
                }],
            },
        )
        .is_err());

        // 5. Crear otro borrador y eliminarlo correctamente
        let (draft2_id, _, _, _) = create_purchase_order_in_conn(
            &mut conn,
            CreatePurchaseOrderInput {
                supplier_id: None,
                supplier_name: "Proveedor General".into(),
                warehouse_id: None,
                warehouse_name: None,
                status: Some("BORRADOR".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 10,
                notes: None,
                items: vec![PurchaseOrderItemInput {
                    product_id: Some(11),
                    erp_product_id: Some("erp-p11".into()),
                    sku: "SKU-11".into(),
                    name: "Azúcar".into(),
                    stock_at_order: 8.0,
                    daily_sales: 1.0,
                    suggested_units: 6.0,
                    ordered_units: 6.0,
                    unit_cost_cents: 300000,
                }],
            },
        )
        .unwrap();
        delete_draft_purchase_order_in_conn(&mut conn, draft2_id).unwrap();
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM purchase_orders WHERE id = ?1",
                params![draft2_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(exists, 0);
    }

    #[test]
    fn test_schedule_purchase_order_lifecycle() {
        let mut conn = setup_orders_db();

        // 1. Crear borrador
        let (order_id, draft, _, qid) = create_purchase_order_in_conn(
            &mut conn,
            CreatePurchaseOrderInput {
                supplier_id: Some("sup-2".into()),
                supplier_name: "Postobón".into(),
                warehouse_id: None,
                warehouse_name: None,
                status: Some("BORRADOR".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 0,
                notes: None,
                items: vec![PurchaseOrderItemInput {
                    product_id: None,
                    erp_product_id: Some("erp-p20".into()),
                    sku: "SKU-20".into(),
                    name: "Uva 2L".into(),
                    stock_at_order: 2.0,
                    daily_sales: 1.5,
                    suggested_units: 19.0,
                    ordered_units: 20.0,
                    unit_cost_cents: 340000,
                }],
            },
        )
        .unwrap();
        assert_eq!(draft.status, "BORRADOR");
        assert!(draft.scheduled_order_date.is_none());
        assert!(qid.is_none());

        // 2. Programar fecha -> pasa a PROGRAMADO sin encolar al ERP todavía
        let scheduled =
            schedule_purchase_order_in_conn(&mut conn, order_id, Some("2026-12-05".into()))
                .unwrap();
        assert_eq!(scheduled.status, "PROGRAMADO");
        assert_eq!(scheduled.scheduled_order_date.as_deref(), Some("2026-12-05"));

        let queued_before: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE entity_type = 'purchase_order' AND entity_id = ?1",
                params![order_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(queued_before, 0);

        // 3. Devolver a BORRADOR quitando fecha
        let back_to_draft = schedule_purchase_order_in_conn(&mut conn, order_id, None).unwrap();
        assert_eq!(back_to_draft.status, "BORRADOR");
        assert!(back_to_draft.scheduled_order_date.is_none());

        // 4. Volver a programar y luego realizar (PROGRAMADO -> ENVIADO) -> encola al ERP
        schedule_purchase_order_in_conn(&mut conn, order_id, Some("2026-12-06".into())).unwrap();
        let (_, sent, qid_sent, _) =
            update_purchase_order_status_in_conn(&mut conn, order_id, "ENVIADO", false).unwrap();
        assert_eq!(sent.status, "ENVIADO");
        assert!(qid_sent > 0);

        // 5. No se puede reprogramar un pedido ya ENVIADO
        assert!(
            schedule_purchase_order_in_conn(&mut conn, order_id, Some("2026-12-10".into()))
                .is_err()
        );
    }

    #[test]
    fn test_receive_purchase_order_verified_without_touching_stock() {
        let mut conn = setup_orders_db();

        // Stock inicial del producto id=10 en setup_orders_db()
        let initial_stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 10", [], |r| r.get(0))
            .unwrap();

        let (order_id, created, _, _) = create_purchase_order_in_conn(
            &mut conn,
            CreatePurchaseOrderInput {
                supplier_id: Some("sup-1".into()),
                supplier_name: "Proveedor Test".into(),
                warehouse_id: None,
                warehouse_name: None,
                status: Some("ENVIADO".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 0,
                notes: None,
                items: vec![PurchaseOrderItemInput {
                    product_id: Some(10),
                    erp_product_id: Some("erp-p10".into()),
                    sku: "SKU-10".into(),
                    name: "Café Molido".into(),
                    stock_at_order: initial_stock,
                    daily_sales: 2.0,
                    suggested_units: 20.0,
                    ordered_units: 20.0,
                    unit_cost_cents: 800000,
                }],
            },
        )
        .unwrap();

        let item_id = created.items[0].id;

        // 1. Recepción parcial (12 de 20) + 1 producto extra común (5 und) sin cerrar
        let (_, partial, _) = receive_purchase_order_in_conn(
            &mut conn,
            ReceivePurchaseOrderInput {
                order_id,
                close_order: false,
                items: vec![
                    ReceiveOrderItemInput {
                        order_item_id: Some(item_id),
                        product_id: Some(10),
                        erp_product_id: Some("erp-p10".into()),
                        sku: "SKU-10".into(),
                        name: "Café Molido".into(),
                        received_units: 12.0,
                        unit_cost_cents: 800000,
                    },
                    ReceiveOrderItemInput {
                        order_item_id: None,
                        product_id: None,
                        erp_product_id: None,
                        sku: "COMUN-EXTRA-1".into(),
                        name: "Galletas Nuevas".into(),
                        received_units: 5.0,
                        unit_cost_cents: 250000,
                    },
                ],
            },
        )
        .unwrap();

        assert_eq!(partial.status, "PARCIAL");
        assert_eq!(partial.items.len(), 2);
        assert!((partial.items[0].received_units - 12.0).abs() < 1e-6);
        assert_eq!(partial.items[1].sku, "COMUN-EXTRA-1");
        assert!((partial.items[1].ordered_units - 0.0).abs() < 1e-6);
        assert!((partial.items[1].received_units - 5.0).abs() < 1e-6);

        // 2. Segunda recepción cerrando el pedido (llegan las 8 restantes)
        let (_, closed, _) = receive_purchase_order_in_conn(
            &mut conn,
            ReceivePurchaseOrderInput {
                order_id,
                close_order: true,
                items: vec![ReceiveOrderItemInput {
                    order_item_id: Some(item_id),
                    product_id: Some(10),
                    erp_product_id: Some("erp-p10".into()),
                    sku: "SKU-10".into(),
                    name: "Café Molido".into(),
                    received_units: 8.0,
                    unit_cost_cents: 800000,
                }],
            },
        )
        .unwrap();

        assert_eq!(closed.status, "RECIBIDO");
        assert!((closed.items[0].received_units - 20.0).abs() < 1e-6);

        // 3. Verificar que el stock local NO se tocó ni se crearon movimientos purchase_receipt
        let final_stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 10", [], |r| r.get(0))
            .unwrap();
        assert!((final_stock - initial_stock).abs() < 1e-6);

        let mov_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM inventory_movements WHERE kind = 'purchase_receipt'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mov_count, 0);
    }
}
