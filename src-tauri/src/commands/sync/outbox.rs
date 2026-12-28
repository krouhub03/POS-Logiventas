use rusqlite::params;
use serde_json::Value;
use std::time::Duration;
use tauri::State;

use super::{is_cloud_sync_allowed, pause_cloud_sync_on_402};
use crate::db::Db;
use crate::erp_client::{resolve_erp_config, ErpClient};
use crate::error::AppResult;
use crate::models::sync::OutboxBatchResult;
static IS_DISPATCHING_OUTBOX: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

struct OutboxDispatchGuard;

impl Drop for OutboxDispatchGuard {
    fn drop(&mut self) {
        IS_DISPATCHING_OUTBOX.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

struct ShiftFolioConflictBackoff {
    folio: String,
    attempts: u32,
    next_retry_at: std::time::Instant,
}

static SHIFT_OPEN_SYNC_BACKOFF: std::sync::Mutex<Option<ShiftFolioConflictBackoff>> =
    std::sync::Mutex::new(None);

pub(crate) fn shift_conflict_backoff_secs(attempts: u32) -> u64 {
    match attempts {
        0 | 1 => 60,   // 1 min
        2 => 300,      // 5 min
        _ => 900,      // 15 min
    }
}

pub(crate) fn is_shift_folio_in_backoff(folio: &str) -> bool {
    if let Ok(guard) = SHIFT_OPEN_SYNC_BACKOFF.lock() {
        if let Some(ref entry) = *guard {
            if entry.folio == folio && std::time::Instant::now() < entry.next_retry_at {
                return true;
            }
        }
    }
    false
}

pub(crate) fn record_shift_folio_conflict(folio: &str) -> u64 {
    let mut guard = match SHIFT_OPEN_SYNC_BACKOFF.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let next_attempts = match *guard {
        Some(ref prev) if prev.folio == folio => prev.attempts.saturating_add(1),
        _ => 1,
    };
    let delay_secs = shift_conflict_backoff_secs(next_attempts);
    *guard = Some(ShiftFolioConflictBackoff {
        folio: folio.to_string(),
        attempts: next_attempts,
        next_retry_at: std::time::Instant::now() + Duration::from_secs(delay_secs),
    });
    delay_secs
}

pub(crate) fn clear_shift_folio_conflict(folio: &str) {
    if let Ok(mut guard) = SHIFT_OPEN_SYNC_BACKOFF.lock() {
        if guard.as_ref().map(|e| e.folio.as_str()) == Some(folio) {
            *guard = None;
        }
    }
}

/// Valida que la respuesta de `/api/pos/v1/sync/turno` corresponda exactamente al `local_folio`.
/// - `Ok(Some(id))`: el `turno.folioTurno` coincide con `local_folio` y se puede guardar `erp_turno_id`.
/// - `Err(erp_folio)`: el ERP retornó otro turno abierto con folio distinto (conflicto de folio).
/// - `Ok(None)`: respuesta sin `id` o sin `folioTurno` verificable.
pub(crate) fn extract_matching_erp_turno_id(
    local_folio: &str,
    json_res: &Value,
) -> Result<Option<String>, String> {
    let turno = &json_res["data"]["turno"];
    let tid = turno["id"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let erp_folio = turno["folioTurno"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match (tid, erp_folio) {
        (Some(id), Some(f)) if f == local_folio => Ok(Some(id.to_string())),
        (_, Some(f)) if f != local_folio => Err(f.to_string()),
        _ => Ok(None),
    }
}

/// Intenta registrar en el ERP el turno abierto local actual si aún no tiene `erp_turno_id`.
/// Retorna `Ok(false)` únicamente cuando el ERP responde HTTP 402 (pausando el ciclo cloud).
async fn try_sync_active_open_shift(
    db: &Db,
    client: &reqwest::Client,
    erp_url: &str,
    token: &str,
) -> AppResult<bool> {
    let active_open_shift = {
        let conn = db.conn()?;
        conn.query_row(
            "SELECT cs.id, cs.folio, cs.opening_cents, cs.opened_at, u.erp_user_id
             FROM cash_sessions cs
             LEFT JOIN users u ON u.id = cs.user_id
             WHERE cs.status = 'open'
               AND (cs.erp_turno_id IS NULL OR TRIM(cs.erp_turno_id) = '')
             ORDER BY cs.opened_at DESC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .ok()
    };

    if let Some((shift_id, folio, opening_cents, opened_at, erp_uid)) = active_open_shift {
        if !is_shift_folio_in_backoff(&folio) {
            let url = format!("{}/api/pos/v1/sync/turno", erp_url.trim_end_matches('/'));
            let body = serde_json::json!({
                "folioTurno": folio,
                "baseInicial": (opening_cents as f64) / 100.0,
                "erpUserId": erp_uid,
                "fechaApertura": opened_at,
            });
            if let Ok(res) = client
                .post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .json(&body)
                .send()
                .await
            {
                if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                    pause_cloud_sync_on_402(db);
                    return Ok(false);
                }
                if res.status().is_success() {
                    if let Ok(json_res) = res.json::<Value>().await {
                        match extract_matching_erp_turno_id(&folio, &json_res) {
                            Ok(Some(tid)) => {
                                if let Ok(conn) = db.conn() {
                                    let _ = conn.execute(
                                        "UPDATE cash_sessions SET erp_turno_id = ?1 WHERE id = ?2",
                                        params![tid, shift_id],
                                    );
                                }
                                clear_shift_folio_conflict(&folio);
                            }
                            Err(erp_folio) => {
                                let wait_secs = record_shift_folio_conflict(&folio);
                                eprintln!(
                                    "[sync-outbox] Conflicto de folio en turno abierto: local='{}', erp='{}'. Backoff {}s.",
                                    folio, erp_folio, wait_secs
                                );
                            }
                            Ok(None) => {}
                        }
                    }
                }
            }
        }
    }

    Ok(true)
}

/// 📤 Despacha las ventas pendientes en la cola outbox (sync_queue) hacia el ERP.
pub async fn dispatch_outbox_internal(db: &Db) -> AppResult<OutboxBatchResult> {
    if IS_DISPATCHING_OUTBOX
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return Ok(OutboxBatchResult {
            dispatched: 0,
            synced: 0,
            failed: 0,
        });
    }
    let _guard = OutboxDispatchGuard;

    let (erp_url, token, sync_cloud_allowed) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let allowed = is_cloud_sync_allowed(&conn);
        (cfg.base_url, cfg.token, allowed)
    };

    if token.is_empty() || !sync_cloud_allowed {
        return Ok(OutboxBatchResult { dispatched: 0, synced: 0, failed: 0 });
    }

    let client = ErpClient::shared();

    let mut total_dispatched = 0;
    let mut total_synced = 0;
    let mut total_failed = 0;

    // ── 0a. Priorizar registro de turno abierto si no hay cierres previos pendientes en cola ──
    let has_pending_closed_sessions: bool = {
        let conn = db.conn()?;
        conn.query_row(
            "SELECT COUNT(*) FROM sync_queue WHERE entity_type = 'cash_session' AND status = 'pending'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
            > 0
    };
    if !has_pending_closed_sessions && !try_sync_active_open_shift(db, &client, &erp_url, &token).await? {
        return Ok(OutboxBatchResult {
            dispatched: total_dispatched,
            synced: total_synced,
            failed: total_failed,
        });
    }

    // ── 0. Despacho Prioritario de Clientes ('customer') ───────────────────
    let (pending_customers, clientes_json) = {
        let conn = db.conn()?;
        let _ = conn.execute(
            "UPDATE sync_queue SET status = 'pending' WHERE entity_type = 'customer' AND status = 'failed' AND attempts < 10",
            [],
        );
        let mut stmt = conn.prepare(
            "SELECT id, COALESCE(entity_id, 0), payload FROM sync_queue WHERE entity_type = 'customer' AND status = 'pending' ORDER BY id ASC LIMIT 30",
        )?;

        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;

        let mut pending = Vec::new();
        let mut json_list = Vec::new();

        for r in rows {
            let (queue_id, entity_id, payload_str) = r?;
            if let Ok(mut parsed) = serde_json::from_str::<Value>(&payload_str) {
                let local_id = parsed["localId"]
                    .as_i64()
                    .filter(|&id| id > 0)
                    .unwrap_or(entity_id);
                parsed["localId"] = serde_json::json!(local_id);

                if parsed["erpId"].is_null() && local_id > 0 {
                    if let Ok(Some(existing_erp_id)) = conn.query_row(
                        "SELECT erp_id FROM customers WHERE id = ?1",
                        params![local_id],
                        |row| row.get::<_, Option<String>>(0),
                    ) {
                        parsed["erpId"] = serde_json::json!(existing_erp_id);
                    }
                }

                pending.push((queue_id, local_id));
                json_list.push(parsed);
            }
        }

        (pending, json_list)
    };

    if !pending_customers.is_empty() {
        total_dispatched += pending_customers.len();
        let url = format!("{}/api/pos/v1/sync/clientes", erp_url.trim_end_matches('/'));
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&serde_json::json!({ "clientes": clientes_json }))
            .send()
            .await;

        match resp {
            Ok(res) => {
                if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                    pause_cloud_sync_on_402(db);
                    return Ok(OutboxBatchResult {
                        dispatched: total_dispatched,
                        synced: total_synced,
                        failed: total_failed,
                    });
                }
                let is_success = res.status().is_success();
                let res_text = res.text().await.unwrap_or_default();
                let conn = db.conn()?;

                if is_success {
                    let json: Value = serde_json::from_str(&res_text).unwrap_or_default();
                    let resultados_map: std::collections::HashMap<i64, (String, Option<String>, Option<String>)> =
                        json["data"]["resultados"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|item| {
                                        let local_id = item["localId"].as_i64()?;
                                        let status = item["status"].as_str().unwrap_or("failed").to_string();
                                        let erp_id = item["erpId"].as_str().map(|s| s.to_string());
                                        let err = item["error"].as_str().map(|s| s.to_string());
                                        Some((local_id, (status, erp_id, err)))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();

                    for (queue_id, local_id) in &pending_customers {
                        if let Some((status, erp_id_opt, err_opt)) = resultados_map.get(local_id) {
                            if status == "synced" {
                                if let Some(erp_id) = erp_id_opt {
                                    let _ = conn.execute(
                                        "UPDATE customers SET erp_id = ?1 WHERE id = ?2",
                                        params![erp_id, local_id],
                                    );
                                }
                                let _ = conn.execute(
                                    "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                    params![queue_id],
                                );
                                total_synced += 1;
                            } else {
                                let _ = conn.execute(
                                    "UPDATE sync_queue
                                     SET attempts = attempts + 1,
                                         last_error = ?1,
                                         status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                                     WHERE id = ?2",
                                    params![
                                        err_opt.clone().unwrap_or_else(|| "Error al sincronizar cliente".into()),
                                        queue_id
                                    ],
                                );
                                total_failed += 1;
                            }
                        }
                    }
                } else {
                    for (queue_id, _) in &pending_customers {
                        let _ = conn.execute(
                            "UPDATE sync_queue
                             SET attempts = attempts + 1,
                                 last_error = ?1,
                                 status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                             WHERE id = ?2",
                            params![res_text, queue_id],
                        );
                    }
                    total_failed += pending_customers.len();
                }
            }
            Err(e) => {
                let conn = db.conn()?;
                let err_str = e.to_string();
                for (queue_id, _) in &pending_customers {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET last_error = ?1 WHERE id = ?2",
                        params![err_str, queue_id],
                    );
                }
                total_failed += pending_customers.len();
            }
        }
    }

    // ── 1. Despacho de Ventas ('sale') priorizando ventas de clientes (CxC) ──
    for _batch_iter in 0..3 {
        let (pending_sales, ventas_json, has_customer_sales) = {
            let conn = db.conn()?;
            let _ = conn.execute(
                "UPDATE sync_queue SET status = 'pending' WHERE entity_type = 'sale' AND status = 'failed' AND attempts < 10",
                [],
            );
            let mut stmt = conn.prepare(
                "SELECT sq.id, sq.payload, s.customer_id \
                 FROM sync_queue sq \
                 LEFT JOIN sales s ON s.id = sq.entity_id \
                 WHERE sq.entity_type = 'sale' AND sq.status = 'pending' \
                 ORDER BY CASE WHEN s.customer_id IS NOT NULL OR (sq.payload LIKE '%\"customerId\":%' AND sq.payload NOT LIKE '%\"customerId\":null%') THEN 0 ELSE 1 END ASC, \
                          sq.id ASC \
                 LIMIT 20",
            )?;

            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?;

            let mut pending = Vec::new();
            let mut json_list = Vec::new();
            let mut any_cust = false;

            for r in rows {
                let (id, payload_str, sale_cust_id) = r?;
                if let Ok(mut parsed) = serde_json::from_str::<Value>(&payload_str) {
                    let folio = parsed["folio"].as_str().unwrap_or_default().to_string();
                    let resolved_cid = parsed["customerId"]
                        .as_i64()
                        .filter(|&c| c > 0)
                        .or(sale_cust_id);

                    if let Some(cid) = resolved_cid {
                        any_cust = true;
                        parsed["customerId"] = serde_json::json!(cid);
                        if let Ok((cname, ctax, cerp)) = conn.query_row(
                            "SELECT name, tax_id, erp_id FROM customers WHERE id = ?1",
                            params![cid],
                            |row| {
                                Ok((
                                    row.get::<_, String>(0)?,
                                    row.get::<_, Option<String>>(1)?,
                                    row.get::<_, Option<String>>(2)?,
                                ))
                            },
                        ) {
                            if parsed["customerErpId"].is_null() {
                                parsed["customerErpId"] = serde_json::json!(cerp);
                            }
                            if parsed["customerName"].is_null() {
                                parsed["customerName"] = serde_json::json!(cname);
                            }
                            if parsed["customerTaxId"].is_null() {
                                parsed["customerTaxId"] = serde_json::json!(ctax);
                            }
                        }
                    }
                    let credit_delta_cents: i64 = parsed["payments"]
                        .as_array()
                        .map(|payments| {
                            payments
                                .iter()
                                .filter(|p| {
                                    let m = p["method"].as_str().unwrap_or_default().to_lowercase();
                                    let erp = p["erpCode"].as_str().unwrap_or_default().to_uppercase();
                                    m == "credit"
                                        || erp == "CREDITO"
                                        || erp.contains("CREDITO")
                                        || m.contains("credito")
                                        || m.contains("crédito")
                                        || m.contains("fiar")
                                        || m.contains("cartera")
                                })
                                .filter_map(|p| p["amountCents"].as_i64())
                                .filter(|&amt| amt > 0)
                                .sum()
                        })
                        .unwrap_or(0);
                    pending.push((id, folio, resolved_cid, credit_delta_cents));
                    json_list.push(parsed);
                }
            }

            (pending, json_list, any_cust)
        };

        if pending_sales.is_empty() {
            break;
        }

        total_dispatched += pending_sales.len();
        let url = format!("{}/api/pos/v1/sync/ventas", erp_url.trim_end_matches('/'));
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&serde_json::json!({ "ventas": ventas_json }))
            .send()
            .await;

        let mut batch_ok = false;
        match resp {
            Ok(res) => {
                if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                    pause_cloud_sync_on_402(db);
                    return Ok(OutboxBatchResult {
                        dispatched: total_dispatched,
                        synced: total_synced,
                        failed: total_failed,
                    });
                }
                let is_success = res.status().is_success();
                let res_text = res.text().await.unwrap_or_default();
                let conn = db.conn()?;
                if is_success {
                    batch_ok = true;
                    let json: Value = serde_json::from_str(&res_text).unwrap_or_default();
                    let resultados_map: std::collections::HashMap<String, (String, Option<String>)> = json["data"]["resultados"]
                        .as_array()
                        .map(|arr| {
                            arr.iter().filter_map(|item| {
                                let folio = item["folio"].as_str()?.to_string();
                                let status = item["status"].as_str().unwrap_or("failed").to_string();
                                let err = item["error"].as_str().map(|s| s.to_string());
                                Some((folio, (status, err)))
                            }).collect()
                        })
                        .unwrap_or_default();

                    for (id, folio, sale_cid, credit_delta_cents) in &pending_sales {
                        if let Some((status, err)) = resultados_map.get(folio) {
                            if status == "synced" || status == "skipped" {
                                let _ = conn.execute(
                                    "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                    params![id],
                                );
                                if let Some(cid) = *sale_cid {
                                    if *credit_delta_cents > 0 {
                                        crate::commands::customers::apply_delta_to_cached_remote_balance(
                                            &conn,
                                            cid,
                                            *credit_delta_cents,
                                        );
                                    }
                                }
                                total_synced += 1;
                            } else {
                                let _ = conn.execute(
                                    "UPDATE sync_queue
                                     SET attempts = attempts + 1,
                                         last_error = ?1,
                                         status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                                     WHERE id = ?2",
                                    params![err.clone().unwrap_or_else(|| "Fallo al procesar venta en ERP".to_string()), id],
                                );
                                total_failed += 1;
                            }
                        }
                    }
                } else {
                    for (id, _, _, _) in &pending_sales {
                        let _ = conn.execute(
                            "UPDATE sync_queue
                             SET attempts = attempts + 1,
                                 last_error = ?1,
                                 status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                             WHERE id = ?2",
                            params![res_text, id],
                        );
                    }
                    total_failed += pending_sales.len();
                }
            }
            Err(e) => {
                let conn = db.conn()?;
                let err_str = e.to_string();
                for (id, _, _, _) in &pending_sales {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET last_error = ?1 WHERE id = ?2",
                        params![err_str, id],
                    );
                }
                total_failed += pending_sales.len();
            }
        }

        if !batch_ok || !has_customer_sales {
            break;
        }
    }

    // ── 2. Despacho de Abonos de Cartera ('customer_payment') ───────────────
    let (pending_payments, abonos_json) = {
        let conn = db.conn()?;
        let _ = conn.execute(
            "UPDATE sync_queue SET status = 'pending' WHERE entity_type = 'customer_payment' AND status = 'failed' AND attempts < 10",
            [],
        );
        let mut stmt = conn.prepare(
            "SELECT sq.id, sq.entity_id, sq.payload,
                    strftime('%Y-%m-%dT%H:%M:%SZ', cp.created_at),
                    cp.payment_method_id,
                    COALESCE(pm.code, ''),
                    COALESCE(pm.type, cp.method_type, ''),
                    COALESCE(pm.name, cp.method_name, '')
             FROM sync_queue sq
             LEFT JOIN customer_payments cp ON cp.id = sq.entity_id
             LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id
             WHERE sq.entity_type = 'customer_payment' AND sq.status = 'pending'
             ORDER BY sq.id ASC LIMIT 30"
        )?;

        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;

        let mut pending = Vec::new();
        let mut json_list = Vec::new();

        for r in rows {
            let (id, _entity_id, payload_str, cp_utc_iso, cp_pm_id, pm_code, pm_type, pm_name) = r?;
            if let Ok(mut parsed) = serde_json::from_str::<Value>(&payload_str) {
                let folio = parsed["folio"].as_str().unwrap_or_default().to_string();
                if let Some(cid) = parsed["customerId"].as_i64().filter(|&c| c > 0) {
                    if let Ok((cname, ctax, cerp)) = conn.query_row(
                        "SELECT name, tax_id, erp_id FROM customers WHERE id = ?1",
                        params![cid],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, Option<String>>(1)?,
                                row.get::<_, Option<String>>(2)?,
                            ))
                        },
                    ) {
                        let missing_erp = parsed["customerErpId"]
                            .as_str()
                            .map(|s| s.trim().is_empty())
                            .unwrap_or(true);
                        if missing_erp {
                            parsed["customerErpId"] = serde_json::json!(cerp);
                        }
                        if parsed["customerName"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true) {
                            parsed["customerName"] = serde_json::json!(cname);
                        }
                        if parsed["customerTaxId"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true) {
                            parsed["customerTaxId"] = serde_json::json!(ctax);
                        }
                    }
                }
                if let Some(ref utc_iso) = cp_utc_iso {
                    let raw_ts = parsed["createdAt"].as_str().unwrap_or_default();
                    if !raw_ts.contains('T') || !raw_ts.ends_with('Z') {
                        parsed["createdAt"] = serde_json::json!(utc_iso);
                    }
                }
                if parsed["paymentMethodId"].is_null() && cp_pm_id.is_some() {
                    parsed["paymentMethodId"] = serde_json::json!(cp_pm_id);
                }
                if parsed["paymentMethodCode"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true) && !pm_code.is_empty() {
                    parsed["paymentMethodCode"] = serde_json::json!(pm_code);
                }
                if parsed["paymentMethodType"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true) && !pm_type.is_empty() {
                    parsed["paymentMethodType"] = serde_json::json!(pm_type);
                }
                if parsed["method"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true) && !pm_name.is_empty() {
                    parsed["method"] = serde_json::json!(pm_name);
                }
                let pay_cid = parsed["customerId"].as_i64().filter(|&c| c > 0);
                let pay_amount_cents = parsed["amountCents"].as_i64().unwrap_or(0).max(0);
                pending.push((id, folio, pay_cid, pay_amount_cents));
                json_list.push(parsed);
            }
        }

        (pending, json_list)
    };

    if !pending_payments.is_empty() {
        total_dispatched += pending_payments.len();
        let url = format!("{}/api/pos/v1/sync/abonos", erp_url.trim_end_matches('/'));
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&serde_json::json!({ "abonos": abonos_json }))
            .send()
            .await;

        match resp {
            Ok(res) => {
                if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                    pause_cloud_sync_on_402(db);
                    return Ok(OutboxBatchResult {
                        dispatched: total_dispatched,
                        synced: total_synced,
                        failed: total_failed,
                    });
                }
                let is_success = res.status().is_success();
                let res_text = res.text().await.unwrap_or_default();
                let conn = db.conn()?;
                if is_success {
                    let json: Value = serde_json::from_str(&res_text).unwrap_or_default();
                    let resultados_map: std::collections::HashMap<String, (String, Option<String>)> = json["data"]["resultados"]
                        .as_array()
                        .map(|arr| {
                            arr.iter().filter_map(|item| {
                                let folio = item["folio"].as_str()?.to_string();
                                let status = item["status"].as_str().unwrap_or("failed").to_string();
                                let err = item["error"].as_str().map(|s| s.to_string());
                                Some((folio, (status, err)))
                            }).collect()
                        })
                        .unwrap_or_default();

                    for (id, folio, pay_cid, pay_amount_cents) in &pending_payments {
                        if let Some((status, err)) = resultados_map.get(folio) {
                            if status == "synced" || status == "skipped" {
                                let _ = conn.execute(
                                    "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                    params![id],
                                );
                                if let Some(cid) = *pay_cid {
                                    if *pay_amount_cents > 0 {
                                        crate::commands::customers::apply_delta_to_cached_remote_balance(
                                            &conn,
                                            cid,
                                            -*pay_amount_cents,
                                        );
                                    }
                                }
                                total_synced += 1;
                            } else {
                                let _ = conn.execute(
                                    "UPDATE sync_queue
                                     SET attempts = attempts + 1,
                                         last_error = ?1,
                                         status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                                     WHERE id = ?2",
                                    params![err.clone().unwrap_or_else(|| "Fallo al procesar abono en ERP".to_string()), id],
                                );
                                total_failed += 1;
                            }
                        }
                    }
                } else {
                    for (id, _, _, _) in &pending_payments {
                        let _ = conn.execute(
                            "UPDATE sync_queue
                             SET attempts = attempts + 1,
                                 last_error = ?1,
                                 status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                             WHERE id = ?2",
                            params![res_text, id],
                        );
                    }
                    total_failed += pending_payments.len();
                }
            }
            Err(e) => {
                let conn = db.conn()?;
                let err_str = e.to_string();
                for (id, _, _, _) in &pending_payments {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET last_error = ?1 WHERE id = ?2",
                        params![err_str, id],
                    );
                }
                total_failed += pending_payments.len();
            }
        }
    }

    // ── 3. Despacho de Devoluciones / Notas Crédito POS ('sale_return') ────
    let (pending_returns, devoluciones_json) = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, payload FROM sync_queue WHERE entity_type = 'sale_return' AND status = 'pending' ORDER BY id ASC LIMIT 30"
        )?;

        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;

        let mut pending = Vec::new();
        let mut json_list = Vec::new();

        for r in rows {
            let (id, payload_str) = r?;
            if let Ok(mut parsed) = serde_json::from_str::<Value>(&payload_str) {
                let folio = parsed["folio"].as_str().unwrap_or_default().to_string();
                if parsed["customerErpId"].is_null() {
                    if let Some(cid) = parsed["customerId"].as_i64().filter(|&c| c > 0) {
                        if let Ok(Some(erp_id)) = conn.query_row(
                            "SELECT erp_id FROM customers WHERE id = ?1",
                            params![cid],
                            |row| row.get::<_, Option<String>>(0),
                        ) {
                            parsed["customerErpId"] = serde_json::json!(erp_id);
                        }
                    }
                }
                let ret_cid = parsed["customerId"].as_i64().filter(|&c| c > 0);
                let ret_credit_delta = if parsed["refundMethod"]
                    .as_str()
                    .unwrap_or_default()
                    .eq_ignore_ascii_case("credit_balance")
                {
                    parsed["totalCents"].as_i64().unwrap_or(0).max(0)
                } else {
                    0
                };
                pending.push((id, folio, ret_cid, ret_credit_delta));
                json_list.push(parsed);
            }
        }

        (pending, json_list)
    };

    if !pending_returns.is_empty() {
        total_dispatched += pending_returns.len();
        let url = format!("{}/api/pos/v1/sync/devoluciones", erp_url.trim_end_matches('/'));
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&serde_json::json!({ "devoluciones": devoluciones_json }))
            .send()
            .await;

        match resp {
            Ok(res) => {
                if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                    pause_cloud_sync_on_402(db);
                    return Ok(OutboxBatchResult {
                        dispatched: total_dispatched,
                        synced: total_synced,
                        failed: total_failed,
                    });
                }
                let is_success = res.status().is_success();
                let res_text = res.text().await.unwrap_or_default();
                let conn = db.conn()?;
                if is_success {
                    let json: Value = serde_json::from_str(&res_text).unwrap_or_default();
                    let resultados_map: std::collections::HashMap<String, (String, Option<String>)> = json["data"]["resultados"]
                        .as_array()
                        .map(|arr| {
                            arr.iter().filter_map(|item| {
                                let folio = item["folio"].as_str()?.to_string();
                                let status = item["status"].as_str().unwrap_or("failed").to_string();
                                let err = item["error"].as_str().map(|s| s.to_string());
                                Some((folio, (status, err)))
                            }).collect()
                        })
                        .unwrap_or_default();

                    for (id, folio, ret_cid, ret_credit_delta) in &pending_returns {
                        let (status, err) = resultados_map.get(folio)
                            .cloned()
                            .unwrap_or_else(|| ("failed".to_string(), Some("Sin respuesta del ERP para esta devolución".to_string())));

                        if status == "synced" || status == "skipped" {
                            let _ = conn.execute(
                                "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                params![id],
                            );
                            if let Some(cid) = *ret_cid {
                                if *ret_credit_delta > 0 {
                                    crate::commands::customers::apply_delta_to_cached_remote_balance(
                                        &conn,
                                        cid,
                                        -*ret_credit_delta,
                                    );
                                }
                            }
                            total_synced += 1;
                        } else {
                            let err_msg = err.unwrap_or_else(|| "Fallo al procesar devolución en ERP".to_string());
                            // P5: Permitir reintentos cuando un producto aún está en cola de sincronización ("no encontrad")
                            let is_permanent = err_msg.contains("inválido") || err_msg.contains("DUPLICADO");
                            let _ = conn.execute(
                                "UPDATE sync_queue
                                 SET attempts = attempts + 1,
                                     last_error = ?1,
                                     status = CASE WHEN ?2 OR attempts + 1 >= 10 THEN 'failed' ELSE status END
                                 WHERE id = ?3",
                                params![err_msg, is_permanent, id],
                            );
                            total_failed += 1;
                        }
                    }
                } else {
                    for (id, _, _, _) in &pending_returns {
                        let _ = conn.execute(
                            "UPDATE sync_queue
                             SET attempts = attempts + 1,
                                 last_error = ?1,
                                 status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                             WHERE id = ?2",
                            params![res_text, id],
                        );
                    }
                    total_failed += pending_returns.len();
                }
            }
            Err(e) => {
                let conn = db.conn()?;
                let err_str = e.to_string();
                for (id, _, _, _) in &pending_returns {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                        params![err_str, id],
                    );
                }
                total_failed += pending_returns.len();
            }
        }
    }

    // ── 4. Despacho de Cambios de PIN de Usuario ('user_pin') ────
    let pending_pins = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, payload FROM sync_queue WHERE entity_type = 'user_pin' AND status = 'pending' ORDER BY id ASC LIMIT 10"
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    if !pending_pins.is_empty() {
        total_dispatched += pending_pins.len();
        let url = format!("{}/api/pos/v1/terminal/usuarios/cambiar-pin", erp_url.trim_end_matches('/'));

        for (id, payload_str) in pending_pins {
            if let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) {
                let resp = client
                    .post(&url)
                    .header("Authorization", format!("Bearer {token}"))
                    .json(&parsed)
                    .send()
                    .await;

                let (is_synced, error_msg) = match resp {
                    Ok(res) => {
                        if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                            pause_cloud_sync_on_402(db);
                            return Ok(OutboxBatchResult {
                                dispatched: total_dispatched,
                                synced: total_synced,
                                failed: total_failed,
                            });
                        }
                        let is_success = res.status().is_success();
                        if is_success {
                            (true, None)
                        } else {
                            let err_text = res.text().await.unwrap_or_default();
                            (false, Some(err_text))
                        }
                    }
                    Err(e) => (false, Some(e.to_string())),
                };

                let conn = db.conn()?;
                if is_synced {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                        params![id],
                    );
                    total_synced += 1;
                } else {
                    let _ = conn.execute(
                        "UPDATE sync_queue
                         SET attempts = attempts + 1,
                             last_error = ?1,
                             status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                         WHERE id = ?2",
                        params![error_msg.unwrap_or_else(|| "Error al sincronizar PIN".to_string()), id],
                    );
                    total_failed += 1;
                }
            }
        }
    }

    // ── 4b. Despacho de Movimientos de Inventario ('inventory_movement') ────
    let pending_movements = {
        let conn = db.conn()?;
        let _ = conn.execute(
            "UPDATE sync_queue SET status = 'pending' WHERE entity_type = 'inventory_movement' AND status = 'failed' AND attempts < 15 AND last_error LIKE '%no encontrado%'",
            [],
        );
        let mut stmt = conn.prepare(
            "SELECT id, payload FROM sync_queue WHERE entity_type = 'inventory_movement' AND status = 'pending' ORDER BY id ASC LIMIT 50"
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    if !pending_movements.is_empty() {
        total_dispatched += pending_movements.len();
        let url = format!("{}/api/pos/v1/sync/inventario/movimientos", erp_url.trim_end_matches('/'));

        let mut items = Vec::new();
        for (_, p_str) in &pending_movements {
            if let Ok(val) = serde_json::from_str::<Value>(p_str) {
                items.push(val);
            }
        }

        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&serde_json::json!({ "movimientos": items }))
            .send()
            .await;

        match resp {
            Ok(res) => {
                if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                    pause_cloud_sync_on_402(db);
                    return Ok(OutboxBatchResult {
                        dispatched: total_dispatched,
                        synced: total_synced,
                        failed: total_failed,
                    });
                }
                let is_success = res.status().is_success();
                let res_text = res.text().await.unwrap_or_default();
                let conn = db.conn()?;
                if is_success {
                    let json: Value = serde_json::from_str(&res_text).unwrap_or_default();
                    let resultados_map: std::collections::HashMap<String, (String, Option<String>)> = json["data"]["resultados"]
                        .as_array()
                        .map(|arr| {
                            arr.iter().filter_map(|item| {
                                let uuid = item["uuid"].as_str()?.to_string();
                                let status = item["status"].as_str().unwrap_or("failed").to_string();
                                let err = item["error"].as_str().map(|s| s.to_string());
                                Some((uuid, (status, err)))
                            }).collect()
                        })
                        .unwrap_or_default();

                    for (id, p_str) in &pending_movements {
                        let uuid = serde_json::from_str::<Value>(p_str)
                            .ok()
                            .and_then(|v| v["uuid"].as_str().map(|s| s.to_string()))
                            .unwrap_or_default();

                        let (status, err) = resultados_map.get(&uuid)
                            .cloned()
                            .unwrap_or_else(|| (
                                "omitted_partial".to_string(),
                                Some("Omitido por corte preventivo de lote ERP; se reintentará".to_string()),
                            ));

                        if status == "synced" || status == "skipped" {
                            let _ = conn.execute(
                                "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                params![id],
                            );
                            total_synced += 1;
                        } else if status == "omitted_partial" {
                            let _ = conn.execute(
                                "UPDATE sync_queue SET status = 'pending', last_error = ?1 WHERE id = ?2",
                                params![err, id],
                            );
                        } else {
                            let err_msg = err.unwrap_or_else(|| "Error al procesar movimiento de inventario".to_string());
                            let _ = conn.execute(
                                "UPDATE sync_queue
                                 SET attempts = attempts + 1,
                                     last_error = ?1,
                                     status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                                 WHERE id = ?2",
                                params![err_msg, id],
                            );
                            total_failed += 1;
                        }
                    }
                } else {
                    for (id, _) in &pending_movements {
                        let _ = conn.execute(
                            "UPDATE sync_queue
                             SET attempts = attempts + 1,
                                 last_error = ?1,
                                 status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                             WHERE id = ?2",
                            params![res_text, id],
                        );
                    }
                    total_failed += pending_movements.len();
                }
            }
            Err(e) => {
                let conn = db.conn()?;
                let err_str = e.to_string();
                for (id, _) in &pending_movements {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                        params![err_str, id],
                    );
                }
                total_failed += pending_movements.len();
            }
        }
    }

    // ── 4c. Despacho de Movimientos Manuales de Efectivo en Caja ('cash_movement') ────
    let pending_cash_movements: Vec<(i64, i64, String)> = {
        let conn = db.conn()?;
        let _ = conn.execute(
            "UPDATE sync_queue SET status = 'pending' WHERE entity_type = 'cash_movement' AND status = 'failed' AND attempts < 10",
            [],
        );
        let mut stmt = conn.prepare(
            "SELECT id, entity_id, payload FROM sync_queue WHERE entity_type = 'cash_movement' AND status = 'pending' ORDER BY id ASC LIMIT 30"
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    if !pending_cash_movements.is_empty() {
        let mut items = Vec::new();
        for (_, _, p_str) in &pending_cash_movements {
            if let Ok(val) = serde_json::from_str::<Value>(p_str) {
                items.push(val);
            }
        }

        if !items.is_empty() {
            total_dispatched += pending_cash_movements.len();
            let url = format!("{}/api/pos/v1/sync/movimientos-caja", erp_url.trim_end_matches('/'));
            let resp = client
                .post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .json(&serde_json::json!({ "movimientos": items }))
                .send()
                .await;

            match resp {
                Ok(res) => {
                    if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                        pause_cloud_sync_on_402(db);
                        return Ok(OutboxBatchResult {
                            dispatched: total_dispatched,
                            synced: total_synced,
                            failed: total_failed,
                        });
                    }
                    let is_success = res.status().is_success();
                    let res_text = res.text().await.unwrap_or_default();
                    let conn = db.conn()?;
                    if is_success {
                        let json: Value = serde_json::from_str(&res_text).unwrap_or_default();
                        let resultados_map: std::collections::HashMap<String, (String, Option<String>)> =
                            json["data"]["resultados"]
                                .as_array()
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|item| {
                                            let tx_id = item["clientTxId"].as_str()?.to_string();
                                            let status = item["status"]
                                                .as_str()
                                                .unwrap_or("failed")
                                                .to_string();
                                            let err = item["error"].as_str().map(|s| s.to_string());
                                            Some((tx_id, (status, err)))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();

                        for (queue_id, entity_id, p_str) in &pending_cash_movements {
                            let client_tx_id = serde_json::from_str::<Value>(p_str)
                                .ok()
                                .and_then(|v| v["clientTxId"].as_str().map(|s| s.to_string()))
                                .unwrap_or_default();

                            let (status, err) = resultados_map
                                .get(&client_tx_id)
                                .cloned()
                                .unwrap_or_else(|| (
                                    "omitted_partial".to_string(),
                                    Some("Omitido por corte preventivo de lote ERP; se reintentará".to_string()),
                                ));

                            if status == "synced" || status == "updated" || status == "skipped" {
                                let _ = conn.execute(
                                    "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                    params![queue_id],
                                );
                                let _ = conn.execute(
                                    "UPDATE cash_movements SET synced = 1 WHERE id = ?1",
                                    params![entity_id],
                                );
                                total_synced += 1;
                            } else if status == "omitted_partial" {
                                let _ = conn.execute(
                                    "UPDATE sync_queue SET status = 'pending', last_error = ?1 WHERE id = ?2",
                                    params![err, queue_id],
                                );
                            } else {
                                let err_msg = err.unwrap_or_else(|| {
                                    "Error al procesar movimiento de caja en ERP".to_string()
                                });
                                let _ = conn.execute(
                                    "UPDATE sync_queue
                                     SET attempts = attempts + 1,
                                         last_error = ?1,
                                         status = CASE WHEN attempts + 1 >= 10 THEN 'failed' ELSE status END
                                     WHERE id = ?2",
                                    params![err_msg, queue_id],
                                );
                                total_failed += 1;
                            }
                        }
                    } else {
                        for (queue_id, _, _) in &pending_cash_movements {
                            let _ = conn.execute(
                                "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                                params![res_text, queue_id],
                            );
                        }
                        total_failed += pending_cash_movements.len();
                    }
                }
                Err(e) => {
                    let conn = db.conn()?;
                    let err_str = e.to_string();
                    for (queue_id, _, _) in &pending_cash_movements {
                        let _ = conn.execute(
                            "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                            params![err_str, queue_id],
                        );
                    }
                    total_failed += pending_cash_movements.len();
                }
            }
        }
    }

    // ── 5. Despacho de Cierres de Turno ('cash_session') ────
    let pending_sessions = {
        let conn = db.conn()?;
        // Auto-recuperar cierres de turno que hayan quedado en 'failed' por cortes de red o despliegues del ERP (sin abandono salvo JSON corrupto)
        let _ = conn.execute(
            "UPDATE sync_queue SET status = 'pending', attempts = CASE WHEN attempts >= 10 THEN 0 ELSE attempts END
             WHERE entity_type = 'cash_session' AND status = 'failed' AND COALESCE(last_error, '') != 'Payload JSON inválido'",
            [],
        );
        let mut stmt = conn.prepare(
            "SELECT sq.id, sq.payload, cs.opening_cents, cs.opened_at, cs.closed_at
             FROM sync_queue sq
             LEFT JOIN cash_sessions cs ON cs.id = sq.entity_id
             WHERE sq.entity_type = 'cash_session' AND sq.status = 'pending'
             ORDER BY sq.id ASC LIMIT 20"
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    if !pending_sessions.is_empty() {
        total_dispatched += pending_sessions.len();
        let url = format!("{}/api/pos/v1/sync/cierre-turno", erp_url.trim_end_matches('/'));

        for (id, payload_str, opening_cents_opt, opened_at_opt, closed_at_opt) in pending_sessions {
            if let Ok(mut parsed) = serde_json::from_str::<Value>(&payload_str) {
                if parsed.get("observaciones").map(|v| v.is_null()).unwrap_or(false) {
                    parsed["observaciones"] = serde_json::json!("");
                }
                if parsed.get("baseInicial").is_none() {
                    if let Some(oc) = opening_cents_opt {
                        parsed["baseInicial"] = serde_json::json!((oc as f64) / 100.0);
                    }
                }
                if parsed.get("fechaApertura").is_none() {
                    if let Some(oa) = opened_at_opt {
                        parsed["fechaApertura"] = serde_json::json!(oa);
                    }
                }
                if parsed.get("fechaCierre").is_none() {
                    if let Some(ca) = closed_at_opt {
                        parsed["fechaCierre"] = serde_json::json!(ca);
                    }
                }

                let resp = client
                    .post(&url)
                    .header("Authorization", format!("Bearer {token}"))
                    .json(&parsed)
                    .send()
                    .await;

                let (is_synced, is_transient_network, is_permanent, error_msg) = match resp {
                    Ok(res) => {
                        if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                            pause_cloud_sync_on_402(db);
                            return Ok(OutboxBatchResult {
                                dispatched: total_dispatched,
                                synced: total_synced,
                                failed: total_failed,
                            });
                        }
                        let status_code = res.status().as_u16();
                        if res.status().is_success() || status_code == 409 {
                            (true, false, false, None)
                        } else {
                            let err_text = res.text().await.unwrap_or_default();
                            let perm = err_text.contains("ya se encuentra CERRADO") || err_text.contains("ya se encuentra CONTABILIZADO");
                            if perm {
                                (true, false, false, None)
                            } else if (500..=599).contains(&status_code) || status_code == 429 || status_code == 408 {
                                (false, true, false, Some(err_text))
                            } else {
                                (false, false, false, Some(err_text))
                            }
                        }
                    }
                    Err(e) => (false, true, false, Some(e.to_string())),
                };

                let conn = db.conn()?;
                if is_synced {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                        params![id],
                    );
                    total_synced += 1;
                } else if is_transient_network {
                    // No quemar contador de intentos ante caídas de internet o reinicios 5xx del servidor ERP
                    let _ = conn.execute(
                        "UPDATE sync_queue SET last_error = ?1 WHERE id = ?2",
                        params![error_msg.unwrap_or_else(|| "Error temporal de red al sincronizar cierre de turno".to_string()), id],
                    );
                    total_failed += 1;
                } else {
                    let _ = conn.execute(
                        "UPDATE sync_queue
                         SET attempts = attempts + 1,
                             last_error = ?1,
                             status = CASE WHEN ?2 OR attempts + 1 >= 10 THEN 'failed' ELSE status END
                         WHERE id = ?3",
                        params![error_msg.unwrap_or_else(|| "Error al sincronizar cierre de turno".to_string()), is_permanent, id],
                    );
                    total_failed += 1;
                }
            } else {
                let conn = db.conn()?;
                let _ = conn.execute(
                    "UPDATE sync_queue SET status = 'failed', last_error = 'Payload JSON inválido' WHERE id = ?1",
                    params![id],
                );
            }
        }
    }

    // ── 5b. Sincronizar turno abierto actual si aún no está registrado en el ERP ──
    if !try_sync_active_open_shift(db, &client, &erp_url, &token).await? {
        return Ok(OutboxBatchResult {
            dispatched: total_dispatched,
            synced: total_synced,
            failed: total_failed,
        });
    }

    // ── 6a. Despacho de Relaciones Producto-Proveedor ('product_suppliers') ──
    let pending_prod_suppliers: Vec<(i64, String)> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, payload FROM sync_queue
             WHERE entity_type = 'product_suppliers' AND status = 'pending'
             ORDER BY id ASC LIMIT 30",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        rows.filter_map(|r| r.ok()).collect()
    };

    if !pending_prod_suppliers.is_empty() {
        let url = format!("{}/api/pos/v1/sync/productos/proveedores", erp_url.trim_end_matches('/'));
        for (queue_id, payload_str) in pending_prod_suppliers {
            total_dispatched += 1;
            let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) else {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'failed', last_error = 'Payload JSON inválido' WHERE id = ?1",
                        params![queue_id],
                    );
                }
                total_failed += 1;
                continue;
            };

            match client
                .post(&url)
                .timeout(Duration::from_secs(12))
                .header("Authorization", format!("Bearer {token}"))
                .json(&parsed)
                .send()
                .await
            {
                Ok(res) => {
                    if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                        pause_cloud_sync_on_402(db);
                        return Ok(OutboxBatchResult {
                            dispatched: total_dispatched,
                            synced: total_synced,
                            failed: total_failed,
                        });
                    }
                    if res.status().is_success() {
                        if let Ok(conn) = db.conn() {
                            let _ = conn.execute(
                                "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                params![queue_id],
                            );
                        }
                        total_synced += 1;
                    } else {
                        let status_code = res.status().as_u16();
                        let err_text = res.text().await.unwrap_or_default();
                        let is_permanent = status_code == 404 || status_code == 422;
                        if let Ok(conn) = db.conn() {
                            let _ = conn.execute(
                                "UPDATE sync_queue
                                 SET attempts = attempts + 1,
                                     last_error = ?1,
                                     status = CASE WHEN ?2 OR attempts + 1 >= 10 THEN 'failed' ELSE status END
                                 WHERE id = ?3",
                                params![err_text, is_permanent, queue_id],
                            );
                        }
                        total_failed += 1;
                    }
                }
                Err(e) => {
                    if let Ok(conn) = db.conn() {
                        let _ = conn.execute(
                            "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                            params![e.to_string(), queue_id],
                        );
                    }
                    total_failed += 1;
                }
            }
        }
    }

    // ── 6b. Despacho de Pedidos a Proveedores ('purchase_order') ──
    let pending_orders: Vec<(i64, i64, String)> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, entity_id, payload FROM sync_queue
             WHERE entity_type = 'purchase_order' AND status = 'pending'
             ORDER BY id ASC LIMIT 20",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        rows.filter_map(|r| r.ok()).collect()
    };

    if !pending_orders.is_empty() {
        let url = format!("{}/api/pos/v1/sync/pedidos", erp_url.trim_end_matches('/'));
        for (queue_id, order_id, payload_str) in pending_orders {
            total_dispatched += 1;
            let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) else {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'failed', last_error = 'Payload JSON inválido' WHERE id = ?1",
                        params![queue_id],
                    );
                }
                total_failed += 1;
                continue;
            };

            match client
                .post(&url)
                .timeout(Duration::from_secs(15))
                .header("Authorization", format!("Bearer {token}"))
                .json(&parsed)
                .send()
                .await
            {
                Ok(res) => {
                    if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                        pause_cloud_sync_on_402(db);
                        return Ok(OutboxBatchResult {
                            dispatched: total_dispatched,
                            synced: total_synced,
                            failed: total_failed,
                        });
                    }
                    if res.status().is_success() {
                        let json: Value = res.json().await.unwrap_or_default();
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
                        }
                        total_synced += 1;
                    } else {
                        let err_text = res.text().await.unwrap_or_default();
                        if let Ok(conn) = db.conn() {
                            let _ = conn.execute(
                                "UPDATE sync_queue
                                 SET attempts = attempts + 1,
                                     last_error = ?1,
                                     status = CASE WHEN attempts + 1 >= 15 THEN 'failed' ELSE status END
                                 WHERE id = ?2",
                                params![err_text, queue_id],
                            );
                        }
                        total_failed += 1;
                    }
                }
                Err(e) => {
                    if let Ok(conn) = db.conn() {
                        let _ = conn.execute(
                            "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                            params![e.to_string(), queue_id],
                        );
                    }
                    total_failed += 1;
                }
            }
        }
    }

    // ── 6c. Despacho de Cambios de Estado / Recepción de Pedidos ('purchase_order_status') ──
    let pending_order_statuses: Vec<(i64, i64, String)> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, entity_id, payload FROM sync_queue
             WHERE entity_type = 'purchase_order_status' AND status = 'pending'
             ORDER BY id ASC LIMIT 20",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        rows.filter_map(|r| r.ok()).collect()
    };

    if !pending_order_statuses.is_empty() {
        for (queue_id, order_id, payload_str) in pending_order_statuses {
            // Posponer si la creación del pedido ('purchase_order') aún sigue pendiente en sync_queue
            let (has_pending_create, current_erp_id, current_folio) = {
                let conn = db.conn()?;
                let pending_create: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM sync_queue
                         WHERE entity_type = 'purchase_order' AND entity_id = ?1 AND status IN ('pending', 'in_flight')",
                        params![order_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let order_keys: Option<(Option<String>, String)> = conn
                    .query_row(
                        "SELECT erp_id, folio FROM purchase_orders WHERE id = ?1",
                        params![order_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();
                (
                    pending_create > 0,
                    order_keys.as_ref().and_then(|k| k.0.clone()),
                    order_keys.map(|k| k.1),
                )
            };

            if has_pending_create {
                continue;
            }

            total_dispatched += 1;
            let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) else {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'failed', last_error = 'Payload JSON inválido' WHERE id = ?1",
                        params![queue_id],
                    );
                }
                total_failed += 1;
                continue;
            };

            let target_key = current_erp_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| parsed["erpId"].as_str().filter(|s| !s.trim().is_empty()))
                .or(current_folio.as_deref())
                .or_else(|| parsed["folio"].as_str())
                .unwrap_or_default()
                .to_string();

            if target_key.is_empty() {
                if let Ok(conn) = db.conn() {
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'failed', last_error = 'Pedido sin erp_id ni folio' WHERE id = ?1",
                        params![queue_id],
                    );
                }
                total_failed += 1;
                continue;
            }

            let url = format!(
                "{}/api/pos/v1/sync/pedidos/{}",
                erp_url.trim_end_matches('/'),
                target_key
            );
            let patch_body = serde_json::json!({
                "estado": parsed["estado"],
                "ingresarStock": parsed["ingresarStock"].as_bool().unwrap_or(false),
                "bodegaId": parsed["bodegaId"],
            });

            match client
                .patch(&url)
                .timeout(Duration::from_secs(15))
                .header("Authorization", format!("Bearer {token}"))
                .json(&patch_body)
                .send()
                .await
            {
                Ok(res) => {
                    if res.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
                        pause_cloud_sync_on_402(db);
                        return Ok(OutboxBatchResult {
                            dispatched: total_dispatched,
                            synced: total_synced,
                            failed: total_failed,
                        });
                    }
                    if res.status().is_success() {
                        if let Ok(conn) = db.conn() {
                            let _ = conn.execute(
                                "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now'), last_error = NULL WHERE id = ?1",
                                params![queue_id],
                            );
                        }
                        total_synced += 1;
                    } else {
                        let err_text = res.text().await.unwrap_or_default();
                        if let Ok(conn) = db.conn() {
                            let _ = conn.execute(
                                "UPDATE sync_queue
                                 SET attempts = attempts + 1,
                                     last_error = ?1,
                                     status = CASE WHEN attempts + 1 >= 15 THEN 'failed' ELSE status END
                                 WHERE id = ?2",
                                params![err_text, queue_id],
                            );
                        }
                        total_failed += 1;
                    }
                }
                Err(e) => {
                    if let Ok(conn) = db.conn() {
                        let _ = conn.execute(
                            "UPDATE sync_queue SET attempts = attempts + 1, last_error = ?1 WHERE id = ?2",
                            params![e.to_string(), queue_id],
                        );
                    }
                    total_failed += 1;
                }
            }
        }
    }

    // ── 7. Saneamiento Dead-Letter para registros no críticos estancados (>= 15 intentos) ──
    if let Ok(conn) = db.conn() {
        let _ = conn.execute(
            "UPDATE sync_queue SET status = 'failed' WHERE status = 'pending' AND attempts >= 15 AND entity_type NOT IN ('customer', 'sale', 'customer_payment', 'cash_movement', 'cash_session')",
            [],
        );
    }

    Ok(OutboxBatchResult {
        dispatched: total_dispatched,
        synced: total_synced,
        failed: total_failed,
    })
}

#[tauri::command]
pub async fn dispatch_sync_outbox(db: State<'_, Db>) -> AppResult<OutboxBatchResult> {
    dispatch_outbox_internal(&db).await
}
