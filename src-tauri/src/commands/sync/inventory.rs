use rusqlite::params;
use serde_json::Value;
use std::time::Duration;
use tauri::State;

use super::catalog::upsert_pos_terminals_from_json;
use super::{is_cloud_sync_allowed, pause_cloud_sync_on_402};
use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, ErpClient};
use crate::error::{AppError, AppResult};
#[tauri::command]
pub async fn query_remote_kardex(
    db: State<'_, Db>,
    filter: crate::models::product::KardexFilterInput,
) -> AppResult<serde_json::Value> {
    let (cfg, erp_product_id, sku) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        if !cfg.has_token() {
            return Err(AppError::Auth("Terminal no vinculada con el ERP".into()));
        }

        let mut erp_prod_id = None;
        let mut prod_sku = None;

        if let Some(pid) = filter.product_id {
            if let Ok(row) = conn.query_row(
                "SELECT erp_id, sku FROM products WHERE id = ?1",
                rusqlite::params![pid],
                |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)),
            ) {
                erp_prod_id = row.0;
                prod_sku = row.1;
            }
        }

        (cfg, erp_prod_id, prod_sku)
    };

    let url = cfg.endpoint("/api/pos/v1/sync/kardex");

    let payload = serde_json::json!({
        "warehouseId": filter.warehouse_id,
        "cajaId": filter.caja_id,
        "productId": filter.product_id,
        "erpProductId": erp_product_id,
        "sku": sku,
        "timePreset": filter.time_preset,
        "fromDate": filter.from_date,
        "toDate": filter.to_date,
        "limit": filter.limit.unwrap_or(200),
        "offset": filter.offset.unwrap_or(0),
    });

    let resp = ErpClient::shared()
        .post(&url)
        .timeout(Duration::from_secs(12))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .json(&payload)
        .send()
        .await
        .map_err(|e| AppError::Validation(format!("Error de red al consultar Kardex remoto: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::Validation(format!(
            "Servidor respondió con código de error {}",
            resp.status()
        )));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::Validation(format!("Respuesta inválida del servidor: {e}")))?;

    if let Some(cajas_arr) = json["data"]["cajas"].as_array() {
        if let Ok(conn) = db.conn() {
            upsert_pos_terminals_from_json(&conn, cajas_arr);
        }
    }

    Ok(json["data"].clone())
}

/// 📡 Consulta deltas de inventario al ERP y actualiza el stock local en SQLite.
/// Retorna `(cantidad_actualizada, requiere_sync_catalogo)`.
pub async fn pull_inventory_deltas_with_hint(db: &Db) -> AppResult<(usize, bool)> {
    let (cfg, last_sync, sync_cloud_allowed) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let last_sync = get_setting(&conn, "last_sync_timestamp").unwrap_or_default();
        let allowed = is_cloud_sync_allowed(&conn);
        (cfg, last_sync, allowed)
    };

    if !cfg.has_token() || !sync_cloud_allowed {
        return Ok((0, false));
    }

    let url = cfg.endpoint("/api/pos/v1/sync/inventario/deltas");
    let mut req = ErpClient::shared()
        .get(&url)
        .timeout(Duration::from_secs(10))
        .header("Authorization", format!("Bearer {}", cfg.token));
    if !last_sync.is_empty() {
        req = req.query(&[("since", &last_sync)]);
    }

    let res = req.send().await;
    let res = match res {
        Ok(r) if r.status() == reqwest::StatusCode::PAYMENT_REQUIRED => {
            pause_cloud_sync_on_402(db);
            return Ok((0, false));
        }
        Ok(r) if r.status().is_success() => r,
        _ => return Ok((0, false)),
    };

    let json: Value = res.json().await.unwrap_or_default();
    let mut needs_catalog_sync = json["data"]["hasCatalogUpdates"].as_bool().unwrap_or(false);
    let deltas = match json["data"]["deltas"].as_array() {
        Some(d) => d,
        None => return Ok((0, needs_catalog_sync)),
    };

    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let pending_deltas_map = compute_all_pending_stock_deltas(&tx);
    let mut count = 0;
    for d in deltas {
        let p_id = d["productoId"].as_str().unwrap_or_default();
        let stock_actual = d["stockActual"].as_f64().unwrap_or(0.0);

        if !p_id.is_empty() {
            let local_info: Option<(i64, i64, i64, i64)> = tx
                .prepare_cached(
                    "SELECT id, is_service, is_bundle, COALESCE(needs_erp_upload, 0) FROM products WHERE erp_id = ?1",
                )?
                .query_row(
                    params![p_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .ok();

            if let Some((local_id, is_service, is_bundle, needs_erp_upload)) = local_info {
                if is_service == 1 || is_bundle == 1 || needs_erp_upload == 1 {
                    continue;
                }

                // pending_net_delta pre-calculado en memoria O(1)
                let net_delta = pending_deltas_map.get(&local_id).copied().unwrap_or(0.0);
                let effective_stock = (stock_actual + net_delta).max(0.0);

                let affected = tx.prepare_cached(
                    "UPDATE products SET stock = ?1, updated_at = datetime('now') WHERE id = ?2 AND COALESCE(needs_erp_upload, 0) = 0",
                )?.execute(params![effective_stock, local_id]);
                if let Ok(n) = affected {
                    if n > 0 {
                        count += 1;
                    }
                }
            } else {
                // Producto nuevo creado en el ERP u otra caja que aún no existe en este SQLite local
                needs_catalog_sync = true;
            }
        }
    }

    if let Some(ts) = json["data"]["timestamp"].as_str() {
        let _ = tx.prepare_cached(
            "INSERT INTO settings (key, value) VALUES ('last_sync_timestamp', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1",
        )?.execute(params![ts]);
    }

    tx.commit()?;
    Ok((count, needs_catalog_sync))
}

pub async fn pull_inventory_deltas_internal(db: &Db) -> AppResult<usize> {
    let (count, _) = pull_inventory_deltas_with_hint(db).await?;
    Ok(count)
}

#[tauri::command]
pub async fn pull_inventory_deltas(db: State<'_, Db>) -> AppResult<usize> {
    pull_inventory_deltas_internal(&db).await
}

/// Pre-calcula los deltas netos de inventario pendientes de sincronizar en `sync_queue`
/// para TODOS los productos locales en una sola pasada rápida con GROUP BY en memoria.
/// Retorna `local_id -> delta_neto`. Evita miles de consultas repetitivas N+1.
pub fn compute_all_pending_stock_deltas(conn: &rusqlite::Connection) -> std::collections::HashMap<i64, f64> {
    let mut map: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();

    // 1. Unidades vendidas directamente en tickets pendientes
    if let Ok(mut stmt) = conn.prepare(
        "SELECT si.product_id, COALESCE(SUM(si.quantity), 0) \
         FROM sale_items si \
         JOIN sync_queue sq ON sq.entity_type = 'sale' AND sq.entity_id = si.sale_id \
         WHERE sq.status IN ('pending', 'in_flight') \
         GROUP BY si.product_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))) {
            for (pid, qty) in rows.flatten() {
                *map.entry(pid).or_insert(0.0) -= qty;
            }
        }
    }

    // 2. Unidades hijas vendidas a través de combos/kits en tickets pendientes
    if let Ok(mut stmt) = conn.prepare(
        "SELECT pc.child_product_id, COALESCE(SUM(si.quantity * pc.quantity), 0) \
         FROM sale_items si \
         JOIN product_components pc ON pc.parent_product_id = si.product_id \
         JOIN sync_queue sq ON sq.entity_type = 'sale' AND sq.entity_id = si.sale_id \
         WHERE sq.status IN ('pending', 'in_flight') \
         GROUP BY pc.child_product_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))) {
            for (pid, qty) in rows.flatten() {
                *map.entry(pid).or_insert(0.0) -= qty;
            }
        }
    }

    // 3. Unidades devueltas directamente (con reingreso a stock) en devoluciones pendientes
    if let Ok(mut stmt) = conn.prepare(
        "SELECT sri.product_id, COALESCE(SUM(sri.quantity), 0) \
         FROM sale_return_items sri \
         JOIN sync_queue sq ON sq.entity_type = 'sale_return' AND sq.entity_id = sri.return_id \
         WHERE sri.inventory_disposition = 'restock' AND sq.status IN ('pending', 'in_flight') \
         GROUP BY sri.product_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))) {
            for (pid, qty) in rows.flatten() {
                *map.entry(pid).or_insert(0.0) += qty;
            }
        }
    }

    // 4. Unidades hijas devueltas a través de combos en devoluciones pendientes
    if let Ok(mut stmt) = conn.prepare(
        "SELECT pc.child_product_id, COALESCE(SUM(sri.quantity * pc.quantity), 0) \
         FROM sale_return_items sri \
         JOIN product_components pc ON pc.parent_product_id = sri.product_id \
         JOIN sync_queue sq ON sq.entity_type = 'sale_return' AND sq.entity_id = sri.return_id \
         WHERE sri.inventory_disposition = 'restock' AND sq.status IN ('pending', 'in_flight') \
         GROUP BY pc.child_product_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))) {
            for (pid, qty) in rows.flatten() {
                *map.entry(pid).or_insert(0.0) += qty;
            }
        }
    }

    // 5. Ajustes / entradas / salidas manuales de inventario pendientes en sync_queue.
    // Solo se consideran los que aún pueden llegar al ERP ('pending' / 'in_flight'): un movimiento
    // en 'failed' fue rechazado definitivamente (ej. desborde numérico por un código de barras
    // escaneado en el campo de cantidad) y sumarlo aquí desfasaría el stock de forma permanente.
    if let Ok(mut stmt) = conn.prepare(
        "SELECT im.product_id, COALESCE(SUM(im.quantity), 0) \
         FROM inventory_movements im \
         JOIN sync_queue sq ON sq.entity_type = 'inventory_movement' AND sq.entity_id = im.id \
         WHERE sq.status IN ('pending', 'in_flight') \
         GROUP BY im.product_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))) {
            for (pid, qty) in rows.flatten() {
                *map.entry(pid).or_insert(0.0) += qty;
            }
        }
    }

    // 6. Recepciones de pedidos a proveedores pendientes ('purchase_order_status' con RECIBIDO + ingresarStock=1)
    if let Ok(mut stmt) = conn.prepare(
        "SELECT poi.product_id, COALESCE(SUM(CASE WHEN poi.received_units > 0 THEN poi.received_units ELSE poi.ordered_units END), 0) \
         FROM purchase_order_items poi \
         WHERE poi.product_id IS NOT NULL \
           AND EXISTS ( \
               SELECT 1 FROM sync_queue sq \
               WHERE sq.entity_type = 'purchase_order_status' \
                 AND sq.entity_id = poi.order_id \
                 AND sq.status IN ('pending', 'in_flight') \
                 AND json_extract(sq.payload, '$.estado') = 'RECIBIDO' \
                 AND json_extract(sq.payload, '$.ingresarStock') = 1 \
           ) \
         GROUP BY poi.product_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))) {
            for (pid, qty) in rows.flatten() {
                *map.entry(pid).or_insert(0.0) += qty;
            }
        }
    }

    map
}

/// Calcula el delta neto de unidades pendientes de sincronizar en `sync_queue` para un producto local:
/// `pending_returned (restock) - pending_sold (directas + combos)`
#[allow(dead_code)]
pub fn compute_pending_stock_delta(conn: &rusqlite::Connection, local_id: i64) -> f64 {
    let direct_sold: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(si.quantity), 0) \
             FROM sale_items si \
             JOIN sync_queue sq ON sq.entity_type = 'sale' AND sq.entity_id = si.sale_id \
             WHERE si.product_id = ?1 AND sq.status IN ('pending', 'in_flight')",
            params![local_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    let combo_sold: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(si.quantity * pc.quantity), 0) \
             FROM sale_items si \
             JOIN product_components pc ON pc.parent_product_id = si.product_id \
             JOIN sync_queue sq ON sq.entity_type = 'sale' AND sq.entity_id = si.sale_id \
             WHERE pc.child_product_id = ?1 AND sq.status IN ('pending', 'in_flight')",
            params![local_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    let direct_returned: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(sri.quantity), 0) \
             FROM sale_return_items sri \
             JOIN sync_queue sq ON sq.entity_type = 'sale_return' AND sq.entity_id = sri.return_id \
             WHERE sri.product_id = ?1 AND sri.inventory_disposition = 'restock' AND sq.status IN ('pending', 'in_flight')",
            params![local_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    let combo_returned: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(sri.quantity * pc.quantity), 0) \
             FROM sale_return_items sri \
             JOIN product_components pc ON pc.parent_product_id = sri.product_id \
             JOIN sync_queue sq ON sq.entity_type = 'sale_return' AND sq.entity_id = sri.return_id \
             WHERE pc.child_product_id = ?1 AND sri.inventory_disposition = 'restock' AND sq.status IN ('pending', 'in_flight')",
            params![local_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    let manual_adjustments: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(im.quantity), 0) \
             FROM inventory_movements im \
             JOIN sync_queue sq ON sq.entity_type = 'inventory_movement' AND sq.entity_id = im.id \
             WHERE im.product_id = ?1 AND sq.status IN ('pending', 'in_flight')",
            params![local_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    let pending_purchase_receipts: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(CASE WHEN poi.received_units > 0 THEN poi.received_units ELSE poi.ordered_units END), 0) \
             FROM purchase_order_items poi \
             WHERE poi.product_id = ?1 \
               AND EXISTS ( \
                   SELECT 1 FROM sync_queue sq \
                   WHERE sq.entity_type = 'purchase_order_status' \
                     AND sq.entity_id = poi.order_id \
                     AND sq.status IN ('pending', 'in_flight') \
                     AND json_extract(sq.payload, '$.estado') = 'RECIBIDO' \
                     AND json_extract(sq.payload, '$.ingresarStock') = 1 \
               )",
            params![local_id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    (direct_returned + combo_returned + manual_adjustments + pending_purchase_receipts) - (direct_sold + combo_sold)
}
