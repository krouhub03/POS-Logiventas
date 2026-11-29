use rusqlite::params;
use serde_json::Value;
use std::time::Duration;
use tauri::State;

use super::outbox::dispatch_outbox_internal;
use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, set_setting, ErpClient};
use crate::error::{AppError, AppResult};
/// 👥 Sincroniza bidireccionalmente los clientes de la empresa (incremental por defecto, con despacho previo de outbox).
pub async fn sync_customers_internal(db: &Db) -> AppResult<usize> {
    sync_customers_internal_mode(db, false, true).await
}

/// 👥 Sincroniza clientes con soporte incremental (`?since=<last_customers_sync_at>&limit=500`) y paginación por cursor.
pub async fn sync_customers_internal_mode(
    db: &Db,
    force_full: bool,
    dispatch_outbox_first: bool,
) -> AppResult<usize> {
    // 0. Reactivar registros fallidos de clientes/ventas/abonos y auto-encolar clientes locales sin erp_id
    if dispatch_outbox_first {
        if let Ok(conn) = db.conn() {
            let _ = conn.execute(
                "UPDATE sync_queue SET status = 'pending', attempts = 0 \
                 WHERE entity_type IN ('customer', 'sale', 'customer_payment') AND status = 'failed'",
                [],
            );

            let missing_rows: Vec<(i64, String, Option<String>, Option<String>, Option<String>, Option<String>, i64, i32, i32, Option<String>, i32)> = {
                let mut stmt = conn.prepare(
                    "SELECT c.id, c.name, c.tax_id, c.email, c.phone, c.address, \
                            COALESCE(c.credit_limit_cents, 0), COALESCE(c.credit_days, 30), \
                            COALESCE(c.is_credit_blocked, 0), c.notes, COALESCE(c.active, 1) \
                     FROM customers c \
                     WHERE c.erp_id IS NULL AND c.active = 1 \
                       AND NOT EXISTS ( \
                         SELECT 1 FROM sync_queue sq \
                         WHERE sq.entity_type = 'customer' AND sq.entity_id = c.id AND sq.status = 'pending' \
                       )",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                    ))
                })?;
                rows.filter_map(|r| r.ok()).collect()
            };

            for (cid, name, tax_id, email, phone, address, credit_limit_cents, credit_days, is_blocked, notes, active) in missing_rows {
                let payload = serde_json::json!({
                    "localId": cid,
                    "erpId": serde_json::Value::Null,
                    "name": name,
                    "taxId": tax_id,
                    "email": email,
                    "phone": phone,
                    "address": address,
                    "creditLimitCents": credit_limit_cents,
                    "creditDays": credit_days,
                    "isCreditBlocked": is_blocked == 1,
                    "notes": notes,
                    "active": active == 1,
                });
                let _ = conn.execute(
                    "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('customer', ?1, ?2, 'pending')",
                    params![cid, payload.to_string()],
                );
            }
        }

        // 1. Empujar primero cualquier cliente nuevo o modificado y sus ventas/abonos en esta caja
        let _ = dispatch_outbox_internal(db).await;
    }

    let (cfg, last_customers_sync_at) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let last_sync = get_setting(&conn, "last_customers_sync_at").unwrap_or_default();
        (cfg, last_sync)
    };

    if !cfg.has_token() {
        return Ok(0);
    }

    let url = cfg.endpoint("/api/pos/v1/sync/clientes");
    let since_opt: Option<String> = if !force_full && !last_customers_sync_at.is_empty() {
        Some(last_customers_sync_at)
    } else {
        None
    };

    let mut total_count: usize = 0;
    let mut cursor: Option<String> = None;
    let mut first_page_timestamp: Option<String> = None;
    let mut completed_all_pages = false;
    const MAX_PAGES: usize = 200;

    for _page in 0..MAX_PAGES {
        let mut query_params: Vec<(&str, &str)> = vec![("limit", "500")];
        if let Some(ref since) = since_opt {
            query_params.push(("since", since.as_str()));
        }
        if let Some(ref cur) = cursor {
            query_params.push(("cursor", cur.as_str()));
        }

        let resp = ErpClient::shared()
            .get(&url)
            .timeout(Duration::from_secs(20))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .query(&query_params)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(AppError::Validation(format!(
                "Error HTTP al sincronizar clientes: {}",
                resp.status()
            )));
        }

        let json: serde_json::Value = resp.json().await?;
        if first_page_timestamp.is_none() {
            first_page_timestamp = json["data"]["timestamp"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
        }

        let customers = json["data"]["customers"]
            .as_array()
            .or_else(|| json["customers"].as_array());

        let has_more = json["data"]["hasMore"].as_bool().unwrap_or(false);
        let next_cursor = json["data"]["nextCursor"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let page_synced = {
            let mut count = 0;
            let mut conn = db.conn()?;
            let tx = conn.transaction()?;

            // Identificar clientes que aún tengan cambios pendientes de subir para no sobreescribirlos
            let pending_customer_ids: std::collections::HashSet<i64> = {
                let mut stmt = tx.prepare(
                    "SELECT entity_id FROM sync_queue WHERE entity_type = 'customer' AND status = 'pending' AND entity_id IS NOT NULL",
                )?;
                let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
                rows.filter_map(|r| r.ok()).collect()
            };

            // Pre-calcular deltas de cartera (CxC) pendientes en sync_queue para evitar sobreescritura/doble conteo
            let mut pending_credit_by_customer: std::collections::HashMap<i64, i64> =
                std::collections::HashMap::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT payload FROM sync_queue WHERE entity_type = 'sale' AND status IN ('pending', 'in_flight')",
                )?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for payload_str in rows.flatten() {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) {
                        if let Some(cid) = parsed["customerId"].as_i64().filter(|&id| id > 0) {
                            if let Some(payments) = parsed["payments"].as_array() {
                                let credit_sum: i64 = payments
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
                                    .sum();
                                if credit_sum > 0 {
                                    *pending_credit_by_customer.entry(cid).or_insert(0) += credit_sum;
                                }
                            }
                        }
                    }
                }
            }

            let mut pending_payment_by_customer: std::collections::HashMap<i64, i64> =
                std::collections::HashMap::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT payload FROM sync_queue WHERE entity_type = 'customer_payment' AND status IN ('pending', 'in_flight')",
                )?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for payload_str in rows.flatten() {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) {
                        if let Some(cid) = parsed["customerId"].as_i64().filter(|&id| id > 0) {
                            let amt = parsed["amountCents"].as_i64().unwrap_or(0);
                            if amt > 0 {
                                *pending_payment_by_customer.entry(cid).or_insert(0) += amt;
                            }
                        }
                    }
                }
            }
            {
                let mut stmt = tx.prepare(
                    "SELECT payload FROM sync_queue WHERE entity_type = 'sale_return' AND status IN ('pending', 'in_flight')",
                )?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for payload_str in rows.flatten() {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&payload_str) {
                        let refund_method = parsed["refundMethod"].as_str().unwrap_or_default();
                        if refund_method.eq_ignore_ascii_case("credit_balance") {
                            if let Some(cid) = parsed["customerId"].as_i64().filter(|&id| id > 0) {
                                let amt = parsed["totalCents"].as_i64().unwrap_or(0);
                                if amt > 0 {
                                    *pending_payment_by_customer.entry(cid).or_insert(0) += amt;
                                }
                            }
                        }
                    }
                }
            }

            if let Some(list) = customers {
                for c in list {
                    let erp_id = c["erpId"]
                        .as_str()
                        .or_else(|| c["id"].as_str())
                        .unwrap_or_default()
                        .trim();
                    let name = c["name"].as_str().unwrap_or_default().trim();

                    if erp_id.is_empty() || name.is_empty() {
                        continue;
                    }

                    let tax_id = c["taxId"]
                        .as_str()
                        .or_else(|| c["tax_id"].as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.starts_with("POS-SIN-DOC-"));
                    let email = c["email"].as_str().map(str::trim).filter(|s| !s.is_empty());
                    let phone = c["phone"].as_str().map(str::trim).filter(|s| !s.is_empty());
                    let address = c["address"].as_str().map(str::trim).filter(|s| !s.is_empty());
                    let credit_limit_cents = c["creditLimitCents"]
                        .as_i64()
                        .or_else(|| c["credit_limit_cents"].as_i64())
                        .unwrap_or(0);
                    let erp_balance_cents = c["currentBalanceCents"]
                        .as_i64()
                        .or_else(|| c["current_balance_cents"].as_i64())
                        .unwrap_or(0)
                        .max(0);
                    let is_credit_blocked: i32 = if c["isCreditBlocked"]
                        .as_bool()
                        .or_else(|| c["is_credit_blocked"].as_bool())
                        .unwrap_or(false)
                    {
                        1
                    } else {
                        0
                    };
                    let notes = c["notes"].as_str().map(str::trim).filter(|s| !s.is_empty());
                    let credit_days = c["creditDays"]
                        .as_i64()
                        .or_else(|| c["credit_days"].as_i64())
                        .unwrap_or(30) as i32;
                    let active = c["active"].as_i64().unwrap_or(1) as i32;

                    // Buscar coincidencia local por erp_id o por tax_id
                    let mut local_id_opt: Option<i64> = tx
                        .query_row(
                            "SELECT id FROM customers WHERE erp_id = ?1 LIMIT 1",
                            params![erp_id],
                            |r| r.get(0),
                        )
                        .ok();

                    if local_id_opt.is_none() {
                        if let Some(tid) = tax_id {
                            local_id_opt = tx
                                .query_row(
                                    "SELECT id FROM customers WHERE tax_id = ?1 LIMIT 1",
                                    params![tid],
                                    |r| r.get(0),
                                )
                                .ok();
                        }
                    }

                    if local_id_opt.is_none() && tax_id.is_none() {
                        local_id_opt = tx
                            .query_row(
                                "SELECT id FROM customers WHERE erp_id IS NULL AND LOWER(name) = LOWER(?1) LIMIT 1",
                                params![name],
                                |r| r.get(0),
                            )
                            .ok();
                    }

                    let resolved_local_id = if let Some(local_id) = local_id_opt {
                        let pending_credit = pending_credit_by_customer.get(&local_id).copied().unwrap_or(0);
                        let pending_payment = pending_payment_by_customer.get(&local_id).copied().unwrap_or(0);
                        let effective_balance_cents = (erp_balance_cents + pending_credit - pending_payment).max(0);

                        if pending_customer_ids.contains(&local_id) {
                            let _ = tx.execute(
                                "UPDATE customers SET erp_id = COALESCE(erp_id, ?1), current_balance_cents = ?2 WHERE id = ?3",
                                params![erp_id, effective_balance_cents, local_id],
                            );
                        } else {
                            let local_limit: i64 = tx
                                .query_row(
                                    "SELECT COALESCE(credit_limit_cents, 0) FROM customers WHERE id = ?1",
                                    params![local_id],
                                    |r| r.get(0),
                                )
                                .unwrap_or(0);
                            let final_limit_cents = if credit_limit_cents > 0 {
                                credit_limit_cents
                            } else {
                                local_limit
                            };

                            tx.execute(
                                "UPDATE customers \
                                 SET erp_id = ?1, name = ?2, tax_id = COALESCE(?3, tax_id), \
                                     email = COALESCE(?4, email), phone = COALESCE(?5, phone), \
                                     address = COALESCE(?6, address), credit_limit_cents = ?7, \
                                     current_balance_cents = ?8, is_credit_blocked = ?9, \
                                     credit_days = ?10, notes = COALESCE(?11, notes), active = ?12 \
                                 WHERE id = ?13",
                                params![
                                    erp_id,
                                    name,
                                    tax_id,
                                    email,
                                    phone,
                                    address,
                                    final_limit_cents,
                                    effective_balance_cents,
                                    is_credit_blocked,
                                    credit_days,
                                    notes,
                                    active,
                                    local_id,
                                ],
                            )?;

                            // Si la caja tenía un cupo autorizado local mayor a 0 que aún no estaba en el ERP, encolarlo para propagarlo a todas las cajas
                            if local_limit > 0 && credit_limit_cents == 0 {
                                let sync_payload = serde_json::json!({
                                    "localId": local_id,
                                    "erpId": erp_id,
                                    "name": name,
                                    "taxId": tax_id,
                                    "email": email,
                                    "phone": phone,
                                    "address": address,
                                    "creditLimitCents": local_limit,
                                    "creditDays": credit_days,
                                    "isCreditBlocked": is_credit_blocked == 1,
                                    "notes": notes,
                                    "active": active == 1,
                                });
                                let _ = tx.execute(
                                    "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('customer', ?1, ?2, 'pending')",
                                    params![local_id, sync_payload.to_string()],
                                );
                            }
                        }
                        local_id
                    } else {
                        tx.execute(
                            "INSERT INTO customers (erp_id, name, tax_id, email, phone, address, credit_limit_cents, current_balance_cents, is_credit_blocked, credit_days, notes, active) \
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                            params![
                                erp_id,
                                name,
                                tax_id,
                                email,
                                phone,
                                address,
                                credit_limit_cents,
                                erp_balance_cents,
                                is_credit_blocked,
                                credit_days,
                                notes,
                                active,
                            ],
                        )?;
                        tx.last_insert_rowid()
                    };

                    if c["creditSales"].is_array() || c["payments"].is_array() {
                        let cache_key = format!("customer_remote_movements_{}", resolved_local_id);
                        let cache_val = serde_json::json!({
                            "currentBalanceCents": erp_balance_cents,
                            "creditLimitCents": credit_limit_cents,
                            "isCreditBlocked": is_credit_blocked == 1,
                            "creditSales": c["creditSales"],
                            "payments": c["payments"],
                        });
                        let _ = set_setting(&tx, &cache_key, &cache_val.to_string());
                    }

                    count += 1;
                }
            }

            tx.commit()?;
            count
        };

        total_count += page_synced;

        if has_more && next_cursor.is_some() && next_cursor != cursor {
            cursor = next_cursor;
        } else {
            completed_all_pages = true;
            break;
        }
    }

    if completed_all_pages {
        if let Ok(conn) = db.conn() {
            if let Some(ref ts) = first_page_timestamp {
                let _ = set_setting(&conn, "last_customers_sync_at", ts);
            } else {
                let _ = conn.execute(
                    "INSERT INTO settings (key, value) VALUES ('last_customers_sync_at', strftime('%Y-%m-%dT%H:%M:%SZ', 'now')) \
                     ON CONFLICT(key) DO UPDATE SET value = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
                    [],
                );
            }
        }
    }

    Ok(total_count)
}

#[tauri::command]
pub async fn sync_customers(db: State<'_, Db>) -> AppResult<usize> {
    sync_customers_internal_mode(&db, true, true).await
}
