use rusqlite::params;
use serde_json::Value;
use std::time::Duration;
use tauri::State;

use super::inventory::compute_all_pending_stock_deltas;
use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, ErpClient};
use crate::error::AppResult;
use crate::models::sync::{CheckStockItemInput, VerifyStockResult};
struct CriticalItemLocal {
    product_id: i64,
    sku: String,
    barcode: Option<String>,
    name: String,
    quantity: f64,
    erp_id: Option<String>,
}

/// 🛡️ Verifica disponibilidad y reserva temporal de productos con stock crítico (<= umbral).
/// Previene colisiones cuando 2 cajas intentan vender la última unidad al mismo tiempo.
#[tauri::command]
pub async fn verify_and_reserve_stock(
    db: State<'_, Db>,
    items: Vec<CheckStockItemInput>,
) -> AppResult<VerifyStockResult> {
    // 1. Verificación local inmediata: Si algún producto no tiene existencias suficientes en SQLite local
    let (cfg, critical_items) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let threshold = get_setting(&conn, "critical_stock_threshold")
            .and_then(|s| s.parse().ok())
            .unwrap_or(2.0);

        // Desglosar combos/kits en sus productos hijos físicos y acumular la demanda física total del ticket
        let mut required_by_product: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
        for it in &items {
            let is_bundle: i64 = conn
                .query_row(
                    "SELECT is_bundle FROM products WHERE id = ?1",
                    params![it.product_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);

            if is_bundle != 0 {
                let mut stmt = conn.prepare(
                    "SELECT child_product_id, quantity FROM product_components WHERE parent_product_id = ?1",
                )?;
                let comps: Vec<(i64, f64)> = stmt
                    .query_map(params![it.product_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .filter_map(|r| r.ok())
                    .collect();

                if comps.is_empty() {
                    return Ok(VerifyStockResult {
                        ok: false,
                        motivo: Some("PRODUCTO_AGOTADO".into()),
                        product_id: Some(it.product_id),
                        product_name: Some("Producto compuesto sin insumos configurados".into()),
                        stock_disponible: Some(0.0),
                        offline_warning: None,
                    });
                }

                for (child_id, comp_qty) in comps {
                    *required_by_product.entry(child_id).or_insert(0.0) += comp_qty * it.quantity;
                }
            } else {
                *required_by_product.entry(it.product_id).or_insert(0.0) += it.quantity;
            }
        }

        let pending_deltas_map = compute_all_pending_stock_deltas(&conn);

        // Primero verificamos si hay algún producto físico que localmente ya esté agotado o insuficiente
        let mut critical_items = Vec::new();
        for (&prod_id, &req_qty) in &required_by_product {
            let (stock, name, is_service, controls_stock, _allow_neg, erp_id, sku, barcode, needs_erp_upload): (
                f64,
                String,
                i64,
                i64,
                i64,
                Option<String>,
                String,
                Option<String>,
                i64,
            ) = conn
                .query_row(
                    "SELECT stock, name, is_service, controls_stock, allow_negative_stock, erp_id, sku, barcode, COALESCE(needs_erp_upload, 0) FROM products WHERE id = ?1",
                    params![prod_id],
                    |r| {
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
                        ))
                    },
                )
                .unwrap_or((999.0, "Producto".into(), 0, 1, 0, None, String::new(), None, 0));

            if is_service == 0 && (stock <= 0.0 || stock + 1e-9 < req_qty) {
                return Ok(VerifyStockResult {
                    ok: false,
                    motivo: if stock <= 0.0 {
                        Some("PRODUCTO_AGOTADO".into())
                    } else {
                        Some("STOCK_INSUFICIENTE".into())
                    },
                    product_id: Some(prod_id),
                    product_name: Some(name),
                    stock_disponible: Some(stock),
                    offline_warning: None,
                });
            }

            let pending_delta = pending_deltas_map.get(&prod_id).copied().unwrap_or(0.0);
            let is_synced_with_erp = erp_id.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false)
                && needs_erp_upload == 0
                && pending_delta.abs() < 1e-9;

            // Solo consultar reserva multi-caja en el ERP si el producto ya está sincronizado y sin cambios locales pendientes
            if is_service == 0 && controls_stock != 0 && stock <= threshold && is_synced_with_erp {
                critical_items.push(CriticalItemLocal {
                    product_id: prod_id,
                    sku,
                    barcode,
                    name,
                    quantity: req_qty,
                    erp_id,
                });
            }
        }
        (cfg, critical_items)
    };

    // Si ningún ítem requiere consulta de reserva remota, aprobamos de inmediato en local sin latencia de red
    if critical_items.is_empty() {
        return Ok(VerifyStockResult {
            ok: true,
            motivo: None,
            product_id: None,
            product_name: None,
            stock_disponible: None,
            offline_warning: None,
        });
    }

    // Si la terminal no está vinculada al ERP, el stock local es suficiente para proceder
    if !cfg.has_token() {
        return Ok(VerifyStockResult {
            ok: true,
            motivo: None,
            product_id: None,
            product_name: None,
            stock_disponible: None,
            offline_warning: Some(true),
        });
    }

    // 2. Consulta de reserva atómica en tiempo real contra el ERP para evitar colisiones entre cajas
    let payload_items: Vec<serde_json::Value> = critical_items
        .iter()
        .map(|it| {
            let p_id_str = it.erp_id.clone().unwrap_or_else(|| it.product_id.to_string());
            serde_json::json!({
                "productId": p_id_str,
                "erpProductId": it.erp_id,
                "sku": it.sku,
                "barcode": it.barcode,
                "quantity": it.quantity
            })
        })
        .collect();

    let url = cfg.endpoint("/api/pos/v1/sync/inventario/verificar-reserva");
    let resp = ErpClient::shared()
        .post(&url)
        .timeout(Duration::from_millis(2500))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .json(&serde_json::json!({ "items": payload_items }))
        .send()
        .await;

    match resp {
        Ok(res) if res.status().is_success() => {
            let json: Value = res.json().await.unwrap_or_default();
            let data = &json["data"];
            let ok = data["ok"].as_bool().unwrap_or(false);

            if ok {
                Ok(VerifyStockResult {
                    ok: true,
                    motivo: None,
                    product_id: None,
                    product_name: None,
                    stock_disponible: None,
                    offline_warning: Some(false),
                })
            } else {
                let motivo = data["motivo"].as_str().unwrap_or("STOCK_INSUFICIENTE").to_string();
                let p_nombre = data["productoNombre"].as_str().map(|s| s.to_string());
                let disp = data["stockDisponible"].as_f64();
                let p_id_str = data["productoId"].as_str().unwrap_or_default();

                let matched_item = critical_items
                    .iter()
                    .find(|it| {
                        it.erp_id.as_deref() == Some(p_id_str)
                            || it.product_id.to_string() == p_id_str
                            || (!p_id_str.is_empty() && it.sku == p_id_str)
                    })
                    .or_else(|| critical_items.first());

                let resolved_local_id = matched_item.map(|it| it.product_id);
                let resolved_name = p_nombre.or_else(|| matched_item.map(|it| it.name.clone()));

                // Únicamente bloquear si otra caja física tiene reservada activamente la última unidad en este instante.
                // Si el ERP aún no tiene el stock local sincronizado (PRODUCTO_NO_EXISTE, SIN_BODEGA o desfase pendiente),
                // encolamos el producto para subida y permitimos la venta bajo política Offline-First sin pisar el stock local.
                if motivo == "RESERVADO_OTRA_CAJA" {
                    Ok(VerifyStockResult {
                        ok: false,
                        motivo: Some(motivo),
                        product_id: resolved_local_id,
                        product_name: resolved_name,
                        stock_disponible: disp,
                        offline_warning: Some(false),
                    })
                } else {
                    if let Some(local_id) = resolved_local_id {
                        if let Ok(conn) = db.conn() {
                            let _ = conn.execute(
                                "UPDATE products SET needs_erp_upload = 1 WHERE id = ?1",
                                params![local_id],
                            );
                        }
                    }
                    Ok(VerifyStockResult {
                        ok: true,
                        motivo: None,
                        product_id: None,
                        product_name: None,
                        stock_disponible: None,
                        offline_warning: Some(true),
                    })
                }
            }
        }
        _ => {
            // Conexión no disponible o error de red: bajo arquitectura Offline-First,
            // habiendo validado que existe stock local suficiente en SQLite, siempre permitimos la venta.
            Ok(VerifyStockResult {
                ok: true,
                motivo: None,
                product_id: None,
                product_name: None,
                stock_disponible: None,
                offline_warning: Some(true),
            })
        }
    }
}

/// 🔓 Libera cualquier reserva de stock si el cajero cancela el cobro o vacía el ticket.
#[tauri::command]
pub async fn release_stock_reservation(
    db: State<'_, Db>,
    product_id: Option<i64>,
) -> AppResult<()> {
    let (cfg, erp_product_id) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let erp_product_id: Option<String> = product_id.and_then(|pid| {
            conn.query_row(
                "SELECT erp_id FROM products WHERE id = ?1",
                params![pid],
                |r| r.get(0),
            )
            .ok()
        });
        (cfg, erp_product_id)
    };

    if !cfg.has_token() {
        return Ok(());
    }

    let url = cfg.endpoint("/api/pos/v1/sync/inventario/liberar-reserva");
    let _ = ErpClient::shared()
        .post(&url)
        .timeout(Duration::from_millis(1500))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .json(&serde_json::json!({ "productId": erp_product_id }))
        .send()
        .await;

    Ok(())
}
