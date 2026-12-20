use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, State};

use super::customers::sync_customers_internal_mode;
use super::inventory::compute_all_pending_stock_deltas;
use super::outbox::dispatch_outbox_internal;
use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, set_setting, ErpClient};
use crate::error::{AppError, AppResult};
use crate::models::sync::PaymentMethodDto;
/// 📥 Sincroniza el catálogo completo de productos y existencias desde el ERP hacia SQLite.
#[allow(dead_code)]
pub async fn sync_catalog_internal(db: &Db) -> AppResult<usize> {
    sync_catalog_internal_mode(db, false).await
}

pub async fn sync_catalog_internal_mode(db: &Db, force_full: bool) -> AppResult<usize> {
    let (erp_url, token, last_catalog_sync_at) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        if !cfg.has_token() {
            return Err(AppError::Auth("Terminal no vinculada con el ERP".into()));
        }
        let last_catalog_sync_at = get_setting(&conn, "last_catalog_sync_at").unwrap_or_default();
        (cfg.base_url, cfg.token, last_catalog_sync_at)
    };

    let client = ErpClient::shared();

    // 0. Despachar Outbox primero para que el ERP consolide ventas antes de retornarnos el stock
    let _ = dispatch_outbox_internal(db).await;

    // Sincronizar catálogo de bodegas
    let _ = sync_warehouses_internal(db).await;

    // 1.0 Extraer categorías creadas o modificadas localmente en el POS para subirlas al ERP
    let mut unsynced_categories: Vec<serde_json::Value> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT c.id, c.erp_id, c.name, c.active, p.erp_id, p.name \
             FROM categories c \
             LEFT JOIN categories p ON p.id = c.parent_id \
             WHERE (c.active = 1 AND c.erp_id IS NULL) OR COALESCE(c.needs_erp_upload, 0) = 1 \
             ORDER BY CASE WHEN c.parent_id IS NULL THEN 0 ELSE 1 END ASC, c.id ASC",
        )?;
        stmt.query_map([], |r| {
            Ok(serde_json::json!({
                "localId": r.get::<_, i64>(0)?,
                "erpId": r.get::<_, Option<String>>(1)?,
                "name": r.get::<_, String>(2)?,
                "active": r.get::<_, i64>(3).unwrap_or(1) == 1,
                "parentErpId": r.get::<_, Option<String>>(4)?,
                "parentName": r.get::<_, Option<String>>(5)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect()
    };

    // 1. Extraer productos creados o modificados localmente en el POS para subir al ERP
    struct UnsyncedProductRow {
        id: i64,
        erp_id: Option<String>,
        sku: String,
        barcode: Option<String>,
        name: String,
        unit: String,
        is_service: i64,
        price_cents: i64,
        price_mode: String,
        cost_cents: i64,
        tax_rate_bp: i64,
        impoconsumo_rate_bp: i64,
        tax_fixed_cents: i64,
        stock: f64,
        min_stock: f64,
        tags: String,
        is_bundle: i64,
        category_name: String,
        category_erp_id: Option<String>,
        active: i64,
        updated_at: Option<String>,
    }

    let unsynced_products: Vec<serde_json::Value> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT p.id, p.erp_id, p.sku, p.barcode, p.name, p.unit, p.is_service, p.price_cents, p.cost_cents, \
                    p.tax_rate_bp, COALESCE(p.impoconsumo_rate_bp, 0), COALESCE(p.tax_fixed_cents, 0), p.stock, p.min_stock, p.tags, p.is_bundle, COALESCE(c.name, 'General'), c.erp_id, p.active, p.updated_at, COALESCE(p.price_mode, 'included') \
             FROM products p \
             LEFT JOIN categories c ON c.id = p.category_id \
             WHERE p.needs_erp_upload = 1",
        )?;
        let rows: Vec<UnsyncedProductRow> = stmt
            .query_map([], |r| {
                Ok(UnsyncedProductRow {
                    id: r.get(0)?,
                    erp_id: r.get(1)?,
                    sku: r.get(2)?,
                    barcode: r.get(3)?,
                    name: r.get(4)?,
                    unit: r.get(5)?,
                    is_service: r.get(6)?,
                    price_cents: r.get(7)?,
                    price_mode: r
                        .get::<_, String>(20)
                        .ok()
                        .filter(|s| s == "base" || s == "included")
                        .unwrap_or_else(|| "included".to_string()),
                    cost_cents: r.get(8)?,
                    tax_rate_bp: r.get(9)?,
                    impoconsumo_rate_bp: r.get(10)?,
                    tax_fixed_cents: r.get(11)?,
                    stock: r.get(12)?,
                    min_stock: r.get(13)?,
                    tags: r.get::<_, Option<String>>(14)?.unwrap_or_default(),
                    is_bundle: r.get::<_, i64>(15).unwrap_or(0),
                    category_name: r.get::<_, String>(16).unwrap_or_else(|_| "General".to_string()),
                    category_erp_id: r.get(17)?,
                    active: r.get::<_, i64>(18).unwrap_or(1),
                    updated_at: r.get(19)?,
                })
            })?
            .filter_map(|r| r.ok())
            .collect();

        let mut list = Vec::new();
        for row in rows {
            let mut components_json = Vec::new();
            if row.is_bundle == 1 {
                if let Ok(mut c_stmt) = conn.prepare(
                    "SELECT p.sku, pc.quantity FROM product_components pc JOIN products p ON p.id = pc.child_product_id WHERE pc.parent_product_id = ?1 ORDER BY pc.order_index ASC",
                ) {
                    if let Ok(c_rows) = c_stmt.query_map(params![row.id], |cr| {
                        Ok(serde_json::json!({
                            "sku": cr.get::<_, String>(0)?,
                            "quantity": cr.get::<_, f64>(1)?,
                        }))
                    }) {
                        components_json = c_rows.filter_map(|cr| cr.ok()).collect();
                    }
                }
            }

            list.push(serde_json::json!({
                "erpId": row.erp_id,
                "sku": row.sku,
                "barcode": row.barcode,
                "name": row.name,
                "category": row.category_name,
                "categoryErpId": row.category_erp_id,
                "categoryExplicit": true,
                "unit": row.unit,
                "is_service": row.is_service,
                "is_bundle": row.is_bundle,
                "price_cents": row.price_cents,
                "price_mode": row.price_mode,
                "priceMode": row.price_mode,
                "cost_cents": row.cost_cents,
                "tax_rate_bp": row.tax_rate_bp,
                "impoconsumo_rate_bp": row.impoconsumo_rate_bp,
                "impoconsumoRateBp": row.impoconsumo_rate_bp,
                "tax_fixed_cents": row.tax_fixed_cents,
                "taxFixedCents": row.tax_fixed_cents,
                "stock": row.stock,
                "min_stock": row.min_stock,
                "tags": row.tags,
                "active": row.active,
                "updatedAt": row.updated_at,
                "components": components_json,
            }));
        }
        list
    };

    // 2. Subir productos locales modificados o nuevos hacia el ERP en lotes seguros de 50
    let mut uploaded_stocks_by_sku: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for item in &unsynced_products {
        if let (Some(s), Some(st)) = (item["sku"].as_str(), item["stock"].as_f64()) {
            uploaded_stocks_by_sku.insert(s.to_string(), st);
        }
    }

    let mut upload_error: Option<String> = None;
    if !unsynced_products.is_empty() || !unsynced_categories.is_empty() {
        let post_url = format!("{}/api/pos/v1/sync/productos", erp_url.trim_end_matches('/'));
        let product_chunks: Vec<&[serde_json::Value]> = if unsynced_products.is_empty() {
            vec![&[] as &[serde_json::Value]]
        } else {
            unsynced_products.chunks(50).collect()
        };

        for (chunk_idx, chunk) in product_chunks.into_iter().enumerate() {
            let cats_for_chunk = if chunk_idx == 0 {
                std::mem::take(&mut unsynced_categories)
            } else {
                Vec::new()
            };
            let payload = if cats_for_chunk.is_empty() {
                serde_json::json!({ "products": chunk })
            } else {
                serde_json::json!({ "categories": cats_for_chunk, "products": chunk })
            };

            match client
                .post(&post_url)
                .header("Authorization", format!("Bearer {token}"))
                .json(&payload)
                .send()
                .await
            {
                Ok(res) => {
                    if res.status().is_success() {
                        if let Ok(json) = res.json::<Value>().await {
                            let conn = db.conn()?;
                            // Vincular erp_id y limpiar needs_erp_upload de categorías recién subidas desde el POS
                            if let Some(cat_arr) = json["data"]["categorias"].as_array() {
                                for c_item in cat_arr {
                                    let c_erp_id = c_item["erpId"].as_str().unwrap_or_default();
                                    let c_local_id = c_item["localId"].as_i64();
                                    let c_name = c_item["nombre"].as_str().unwrap_or_default();
                                    if !c_erp_id.is_empty() {
                                        if let Some(lid) = c_local_id {
                                            let _ = conn.execute(
                                                "UPDATE categories SET erp_id = ?1, needs_erp_upload = 0 WHERE id = ?2",
                                                params![c_erp_id, lid],
                                            );
                                        } else if !c_name.is_empty() {
                                            let _ = conn.execute(
                                                "UPDATE categories SET erp_id = ?1, needs_erp_upload = 0 WHERE erp_id IS NULL AND name = ?2 COLLATE NOCASE",
                                                params![c_erp_id, c_name],
                                            );
                                        }
                                    }
                                }
                            }
                            if let Some(arr) = json["data"]["productos"].as_array() {
                                for item in arr {
                                    let sku = item["sku"].as_str().unwrap_or_default();
                                    let status = item["status"].as_str().unwrap_or("ok");
                                    if status == "rechazado" {
                                        let msg = item["mensaje"].as_str().unwrap_or("Producto rechazado por el ERP");
                                        upload_error = Some(format!("SKU {sku}: {msg}"));
                                        continue;
                                    }
                                    let erp_id = item["erpId"].as_str().unwrap_or_default();
                                    if !erp_id.is_empty() || !sku.is_empty() {
                                        if status == "conflicto_erp_mas_reciente" {
                                            let msg = item["mensaje"]
                                                .as_str()
                                                .unwrap_or("El ERP tiene una modificación más reciente que el reloj de esta caja.");
                                            upload_error = Some(format!("SKU {sku}: {msg}"));
                                            if let Some(erp_price) = item["price_cents"].as_i64() {
                                                let _ = conn.execute(
                                                    "UPDATE products SET erp_id = ?1, price_cents = ?2, needs_erp_upload = 0 WHERE erp_id = ?1 OR sku = ?3",
                                                    params![erp_id, erp_price, sku],
                                                );
                                                continue;
                                            }
                                        }
                                        // Si el servidor ERP aún corre una versión anterior que no devuelve `categoryErpId`,
                                        // NO marcar needs_erp_upload = 0 para no perder la categoría local al descargar el catálogo.
                                        if item.get("categoryErpId").is_none() {
                                            upload_error = Some(
                                                "El servidor ERP aún no tiene desplegada la actualización de sincronización de categorías (falta deploy en Easypanel). Cambio conservado localmente.".to_string(),
                                            );
                                            continue;
                                        }
                                        let _ = conn.execute(
                                            "UPDATE products SET erp_id = ?1, needs_erp_upload = 0 WHERE erp_id = ?1 OR sku = ?2",
                                            params![erp_id, sku],
                                        );
                                    }
                                }
                            }
                        }
                    } else {
                        let status_code = res.status();
                        let err_body = res.text().await.unwrap_or_default();
                        upload_error = Some(format!("Error HTTP {status_code} al subir productos al ERP: {err_body}"));
                    }
                }
                Err(e) => {
                    upload_error = Some(format!("Error de red al subir productos al ERP: {e}"));
                }
            }
        }
    }

    // 2.1 Subir imágenes pendientes de productos modificados o creados hacia el ERP
    let _ = crate::commands::images::upload_pending_images_db(db).await;

    // 3. Descargar catálogo (incremental si ya tenemos last_catalog_sync_at y no es forzado)
    let url = format!("{}/api/pos/v1/sync/productos", erp_url.trim_end_matches('/'));
    let mut get_req = client
        .get(&url)
        .timeout(Duration::from_secs(90))
        .header("Authorization", format!("Bearer {token}"));
    if !force_full && !last_catalog_sync_at.is_empty() {
        get_req = get_req.query(&[("since", &last_catalog_sync_at)]);
    }
    let res = get_req.send().await?;

    if !res.status().is_success() {
        let err_text = res.text().await.unwrap_or_default();
        return Err(AppError::Auth(format!("Error del ERP al sincronizar catálogo: {err_text}")));
    }

    let json: Value = res.json().await?;

    if let Some(bodega_nombre) = json["data"]["bodega"]["nombre"].as_str() {
        if let Ok(conn) = db.conn() {
            let _ = set_setting(&conn, "bodega_nombre", bodega_nombre);
            if let Some(bodega_id) = json["data"]["bodega"]["id"].as_str() {
                let _ = set_setting(&conn, "bodega_id", bodega_id);
            }
        }
    }

    let is_incremental = json["data"]["incremental"].as_bool().unwrap_or(false);
    let server_timestamp = json["data"]["timestamp"].as_str().map(|s| s.to_string());

    let products_array = json["data"]["products"]
        .as_array()
        .ok_or_else(|| AppError::Validation("Formato inválido de productos recibido del ERP".into()))?;

    let total_synced = {
        let mut conn = db.conn()?;
        let tx = conn.transaction()?;
        let mut total_synced = 0;

        // 2.5 Sincronizar jerarquía de categorías (2 pasadas: primero principales padreId=null, luego subcategorías)
        if let Some(categories_array) = json["data"]["categories"].as_array() {
            let mut active_erp_cat_ids = std::collections::HashSet::<String>::new();
            for pass in 0..2 {
                for c in categories_array {
                    let c_erp_id = c["id"].as_str().unwrap_or_default().trim();
                    let c_name = c["nombre"].as_str().unwrap_or_default().trim();
                    let c_padre_erp_id = c["padreId"].as_str().map(str::trim).filter(|s| !s.is_empty());
                    let c_suggested_tags = c["etiquetasSugeridas"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty());

                    if c_erp_id.is_empty() || c_name.is_empty() {
                        continue;
                    }
                    active_erp_cat_ids.insert(c_erp_id.to_string());
                    if pass == 0 && c_padre_erp_id.is_some() {
                        continue;
                    }
                    if pass == 1 && c_padre_erp_id.is_none() {
                        continue;
                    }

                    let parent_local_id: Option<i64> = if let Some(p_erp) = c_padre_erp_id {
                        tx.query_row(
                            "SELECT id FROM categories WHERE erp_id = ?1 LIMIT 1",
                            params![p_erp],
                            |r| r.get(0),
                        )
                        .ok()
                    } else {
                        None
                    };

                    let existing_by_erp: Option<i64> = tx
                        .query_row(
                            "SELECT id FROM categories WHERE erp_id = ?1 LIMIT 1",
                            params![c_erp_id],
                            |r| r.get(0),
                        )
                        .ok();

                    if let Some(cid) = existing_by_erp {
                        let _ = tx.execute(
                            "UPDATE categories SET name = ?1, parent_id = ?2, suggested_tags = ?3, active = 1 WHERE id = ?4 AND COALESCE(needs_erp_upload, 0) = 0",
                            params![c_name, parent_local_id, c_suggested_tags, cid],
                        );
                    } else {
                        let existing_by_name: Option<i64> = tx
                            .query_row(
                                "SELECT id FROM categories WHERE name = ?1 COLLATE NOCASE LIMIT 1",
                                params![c_name],
                                |r| r.get(0),
                            )
                            .ok();
                        if let Some(cid) = existing_by_name {
                            let _ = tx.execute(
                                "UPDATE categories SET erp_id = ?1, parent_id = ?2, suggested_tags = ?3, active = 1, needs_erp_upload = 0 WHERE id = ?4 AND COALESCE(needs_erp_upload, 0) = 0",
                                params![c_erp_id, parent_local_id, c_suggested_tags, cid],
                            );
                        } else {
                            let _ = tx.execute(
                                "INSERT INTO categories (erp_id, name, parent_id, suggested_tags, active, needs_erp_upload) VALUES (?1, ?2, ?3, ?4, 1, 0)",
                                params![c_erp_id, c_name, parent_local_id, c_suggested_tags],
                            );
                        }
                    }
                }
            }

            // Desactivar SOLO categorías que ya venían sincronizadas del ERP (erp_id IS NOT NULL)
            // y sin cambios locales pendientes (needs_erp_upload = 0). Nunca desactivar categorías creadas o reactivadas localmente.
            if !active_erp_cat_ids.is_empty() {
                let local_cats: Vec<(i64, String)> = tx
                    .prepare("SELECT id, erp_id FROM categories WHERE active = 1 AND erp_id IS NOT NULL AND COALESCE(needs_erp_upload, 0) = 0")
                    .and_then(|mut st| {
                        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                            .map(|rows| rows.filter_map(|x| x.ok()).collect())
                    })
                    .unwrap_or_default();

                for (local_cid, local_erp_id) in local_cats {
                    if !active_erp_cat_ids.contains(&local_erp_id) {
                        let _ = tx.execute(
                            "UPDATE categories SET active = 0 WHERE id = ?1",
                            params![local_cid],
                        );
                    }
                }
            }
        }

        let mut sorted_products = products_array.clone();
    sorted_products.sort_by_key(|p| if p["active"].as_i64().unwrap_or(1) == 1 { 0 } else { 1 });

        let mut used_barcodes = std::collections::HashSet::<String>::new();
        let pending_deltas_map = compute_all_pending_stock_deltas(&tx);

        for p in &sorted_products {
            let erp_id = p["id"].as_str().unwrap_or_default();
            let sku = p["sku"].as_str().unwrap_or_default();
            let raw_barcode = p["barcode"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let name = p["name"].as_str().unwrap_or("Sin Nombre");
            let unit = p["unit"].as_str().unwrap_or("pza");
            let is_service = p["is_service"].as_i64().unwrap_or(0);
            let controls_stock = if is_service == 1 { 0 } else { 1 };
            let allow_negative_stock: i64 = 0;
            let is_bundle = p["is_bundle"].as_i64().unwrap_or(0);
            let tags = p["tags"].as_str().unwrap_or("");
            let tax_fixed_cents = p["tax_fixed_cents"].as_i64().unwrap_or(0);
            let price_cents = p["price_cents"].as_i64().unwrap_or(0);
            let erp_price_mode = match p["price_mode"].as_str() {
                Some("base") => "base",
                _ => "included",
            };
            let cost_cents = p["cost_cents"].as_i64().unwrap_or(0);
            let tax_rate_bp = p["tax_rate_bp"].as_i64().unwrap_or(0);
            let impoconsumo_rate_bp = p["impoconsumo_rate_bp"].as_i64().unwrap_or(0);
            let tratamiento_iva = p["tratamiento_iva"].as_str().unwrap_or(if tax_rate_bp > 0 { "GRAVADO" } else { "EXCLUIDO" });
            let codigo_tributo_dian = p["codigo_tributo_dian"].as_str().unwrap_or("01");
            let unidad_medida_dian = p["unidad_medida_dian"].as_str().unwrap_or("94");
            let stock = p["stock"].as_f64().unwrap_or(0.0);
            let min_stock = p["min_stock"].as_f64().unwrap_or(0.0);
            let active = p["active"].as_i64().unwrap_or(1);

            if sku.is_empty() {
                continue;
            }

            // Buscar si ya existe localmente por erp_id o sku (usando caché de prepared statements)
            let local_match: Option<i64> = if !erp_id.is_empty() {
                tx.prepare_cached("SELECT id FROM products WHERE erp_id = ?1")?
                    .query_row(params![erp_id], |r| r.get(0))
                    .ok()
            } else {
                None
            }
            .or_else(|| {
                tx.prepare_cached("SELECT id FROM products WHERE sku = ?1")
                    .ok()?
                    .query_row(params![sku], |r| r.get(0))
                    .ok()
            });

            // Resolución segura de código de barras para evitar violación de UNIQUE constraint
            let mut resolved_barcode: Option<String> = None;
            if let Some(bc) = raw_barcode {
                if used_barcodes.contains(bc) {
                    // Ya asignado a otro producto prioritario en este lote
                    resolved_barcode = None;
                } else {
                    // Verificar si otro producto en SQLite tiene este código de barras
                    let other_row: Option<(i64, i64)> = tx
                        .prepare_cached("SELECT id, active FROM products WHERE barcode = ?1")?
                        .query_row(params![bc], |r| Ok((r.get(0)?, r.get(1)?)))
                        .ok();

                    match other_row {
                        Some((other_id, other_active)) => {
                            if Some(other_id) == local_match {
                                // Es el mismo producto
                                resolved_barcode = Some(bc.to_string());
                                used_barcodes.insert(bc.to_string());
                            } else if other_active == 0 {
                                // El otro producto está inactivo: liberamos su código de barras
                                let _ = tx.prepare_cached("UPDATE products SET barcode = NULL WHERE id = ?1")?
                                    .execute(params![other_id]);
                                if active == 1 {
                                    resolved_barcode = Some(bc.to_string());
                                    used_barcodes.insert(bc.to_string());
                                } else {
                                    resolved_barcode = None;
                                }
                            } else {
                                // El otro producto está activo: si este es inactivo o colisiona, se asigna None
                                resolved_barcode = None;
                            }
                        }
                        None => {
                            resolved_barcode = Some(bc.to_string());
                            used_barcodes.insert(bc.to_string());
                        }
                    }
                }
            }

            // Delta neto pre-calculado en memoria O(1) para evitar N*M consultas SQL secuenciales
            let pending_net_delta: f64 = if let Some(local_id) = local_match {
                pending_deltas_map.get(&local_id).copied().unwrap_or(0.0)
            } else {
                0.0
            };

        let effective_stock = if controls_stock == 0 {
            0.0
        } else {
            (stock + pending_net_delta).max(0.0)
        };

        let category_erp_id_str = p["category_erp_id"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let category_str = p["category"].as_str().unwrap_or("General").trim();
        let erp_category_id: Option<i64> = if let Some(c_erp) = category_erp_id_str {
            tx.query_row(
                "SELECT id FROM categories WHERE erp_id = ?1 LIMIT 1",
                params![c_erp],
                |r| r.get(0),
            )
            .ok()
        } else {
            None
        }
        .or_else(|| {
            if !category_str.is_empty() && !category_str.eq_ignore_ascii_case("General") {
                let _ = tx.execute(
                    "INSERT INTO categories (name, active) VALUES (?1, 1) ON CONFLICT(name) DO NOTHING",
                    params![category_str],
                );
                tx.query_row(
                    "SELECT id FROM categories WHERE name = ?1 COLLATE NOCASE LIMIT 1",
                    params![category_str],
                    |r| r.get(0),
                )
                .ok()
            } else {
                None
            }
        });

        // Si el ERP devuelve "General" pero el producto local ya tenía un Departamento específico (ej. importado de Eleventa), preservar el local
        let category_id: Option<i64> = if erp_category_id.is_some() {
            erp_category_id
        } else if let Some(lid) = local_match {
            tx.query_row("SELECT category_id FROM products WHERE id = ?1", params![lid], |r| r.get::<_, Option<i64>>(0))
                .ok()
                .flatten()
        } else {
            None
        };

        let erp_image_url = p["image_url"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let erp_image_hash = p["image_hash"].as_str().map(str::trim).filter(|s| !s.is_empty());

        let (
            current_img_hash,
            current_local_path,
            current_sync_status,
            local_needs_upload,
            local_stock,
            local_price_cents,
            local_cost_cents,
            local_category_id,
            local_tags,
            local_tax_rate_bp,
            local_tax_fixed_cents,
            local_impoconsumo_rate_bp,
            local_price_mode,
        ): (Option<String>, Option<String>, Option<String>, i64, f64, i64, i64, Option<i64>, String, i64, i64, i64, String) = if let Some(lid) = local_match {
            tx.query_row(
                "SELECT image_hash, image_local_path, image_sync_status, COALESCE(needs_erp_upload, 0), COALESCE(stock, 0), COALESCE(price_cents, 0), COALESCE(cost_cents, 0), category_id, COALESCE(tags, ''), COALESCE(tax_rate_bp, 0), COALESCE(tax_fixed_cents, 0), COALESCE(impoconsumo_rate_bp, 0), COALESCE(price_mode, 'included') FROM products WHERE id = ?1",
                params![lid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?)),
            )
            .unwrap_or((None, None, None, 0, 0.0, price_cents, cost_cents, None, tags.to_string(), tax_rate_bp, tax_fixed_cents, impoconsumo_rate_bp, erp_price_mode.to_string()))
        } else {
            (None, None, None, 0, 0.0, price_cents, cost_cents, None, tags.to_string(), tax_rate_bp, tax_fixed_cents, impoconsumo_rate_bp, erp_price_mode.to_string())
        };

        // Si el producto aún tiene cambios locales pendientes de subir al ERP (needs_erp_upload == 1),
        // preservamos por fila su precio, costo, stock, categoría, etiquetas y tarifas fiscales locales para jamás revertir
        // ediciones del cajero ante un fallo temporal de red, sin bloquear la descarga del resto del catálogo.
        let (final_stock, final_needs_upload) = if local_needs_upload == 1 {
            (local_stock, 1_i64)
        } else if let Some(&just_uploaded_stock) = uploaded_stocks_by_sku.get(sku) {
            if just_uploaded_stock > 0.0 && effective_stock <= 0.0 && is_service == 0 && is_bundle == 0 {
                ((just_uploaded_stock + pending_net_delta).max(0.0), 1_i64)
            } else {
                (effective_stock, 0_i64)
            }
        } else {
            (effective_stock, 0_i64)
        };

        let final_price_cents = if local_needs_upload == 1 { local_price_cents } else { price_cents };
        let final_cost_cents = if local_needs_upload == 1 { local_cost_cents } else { cost_cents };
        let final_category_id = if local_needs_upload == 1 { local_category_id } else { category_id };
        let final_tags = if local_needs_upload == 1 { local_tags } else { tags.to_string() };
        let final_tax_rate_bp = if local_needs_upload == 1 { local_tax_rate_bp } else { tax_rate_bp };
        let final_tax_fixed_cents = if local_needs_upload == 1 { local_tax_fixed_cents } else { tax_fixed_cents };
        let final_impoconsumo_rate_bp = if local_needs_upload == 1 { local_impoconsumo_rate_bp } else { impoconsumo_rate_bp };
        let final_price_mode = if local_needs_upload == 1 { local_price_mode } else { erp_price_mode.to_string() };

        let (final_img_url, final_local_path, final_img_hash, final_sync_status) = if current_sync_status.as_deref() == Some("pending_upload") {
            (None, current_local_path, current_img_hash, current_sync_status)
        } else if let Some(url) = erp_image_url {
            let file_exists = current_local_path.as_ref().map(|path| std::path::Path::new(path).exists()).unwrap_or(false);
            if erp_image_hash.is_some() && erp_image_hash == current_img_hash.as_deref() && file_exists {
                (Some(url.to_string()), current_local_path, current_img_hash, Some("synced".to_string()))
            } else {
                (Some(url.to_string()), current_local_path, erp_image_hash.map(String::from), Some("pending_download".to_string()))
            }
        } else {
            (None, None, None, Some("none".to_string()))
        };

        if let Some(local_id) = local_match {
            let upd_res = tx.prepare_cached(
                "UPDATE products SET
                    erp_id = ?1,
                    sku = ?2,
                    barcode = ?3,
                    name = ?4,
                    unit = ?5,
                    is_service = ?6,
                    price_cents = ?7,
                    cost_cents = ?8,
                    tax_rate_bp = ?9,
                    stock = ?10,
                    min_stock = ?11,
                    active = ?12,
                    needs_erp_upload = ?13,
                    controls_stock = ?14,
                    allow_negative_stock = ?15,
                    is_bundle = ?16,
                    tags = ?17,
                    tax_fixed_cents = ?18,
                    category_id = ?19,
                    image_url = ?20,
                    image_local_path = ?21,
                    image_hash = ?22,
                    image_sync_status = ?23,
                    impoconsumo_rate_bp = ?24,
                    tratamiento_iva = ?25,
                    codigo_tributo_dian = ?26,
                    unidad_medida_dian = ?27,
                    price_mode = ?28,
                    updated_at = CASE WHEN ?13 = 1 THEN updated_at ELSE datetime('now') END
                 WHERE id = ?29",
            )?
            .execute(params![
                erp_id,
                sku,
                resolved_barcode,
                name,
                unit,
                is_service,
                final_price_cents,
                final_cost_cents,
                final_tax_rate_bp,
                final_stock,
                min_stock,
                active,
                final_needs_upload,
                controls_stock,
                allow_negative_stock,
                is_bundle,
                final_tags,
                final_tax_fixed_cents,
                final_category_id,
                final_img_url,
                final_local_path,
                final_img_hash,
                final_sync_status,
                final_impoconsumo_rate_bp,
                tratamiento_iva,
                codigo_tributo_dian,
                unidad_medida_dian,
                final_price_mode,
                local_id
            ]);
            if let Err(e) = upd_res {
                eprintln!("[sync_catalog] Error actualizando producto SKU {sku} (id={local_id}): {e}");
                continue;
            }
        } else {
            let ins_res = tx.prepare_cached(
                "INSERT INTO products (
                    erp_id, sku, barcode, name, unit, is_service,
                    price_cents, cost_cents, tax_rate_bp, stock, min_stock, active, needs_erp_upload,
                    controls_stock, allow_negative_stock, is_bundle, tags, tax_fixed_cents, category_id,
                    image_url, image_local_path, image_hash, image_sync_status, impoconsumo_rate_bp,
                    tratamiento_iva, codigo_tributo_dian, unidad_medida_dian, price_mode
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27)",
            )?
            .execute(params![
                erp_id,
                sku,
                resolved_barcode,
                name,
                unit,
                is_service,
                price_cents,
                cost_cents,
                tax_rate_bp,
                effective_stock,
                min_stock,
                active,
                controls_stock,
                allow_negative_stock,
                is_bundle,
                final_tags,
                tax_fixed_cents,
                final_category_id,
                final_img_url,
                final_local_path,
                final_img_hash,
                final_sync_status,
                impoconsumo_rate_bp,
                tratamiento_iva,
                codigo_tributo_dian,
                unidad_medida_dian,
                erp_price_mode,
            ]);
            if let Err(e) = ins_res {
                eprintln!("[sync_catalog] Error insertando producto SKU {sku}: {e}");
                continue;
            }
        }

        total_synced += 1;
    }

    // Sincronizar componentes de combos/kits (product_components) una vez que todos los productos existen en SQLite
    for p in &sorted_products {
        if p["is_bundle"].as_i64().unwrap_or(0) != 1 {
            continue;
        }
        let Some(comps_arr) = p["bundle_components"].as_array() else {
            continue;
        };
        if comps_arr.is_empty() {
            continue;
        }
        let erp_id = p["id"].as_str().unwrap_or_default();
        let sku = p["sku"].as_str().unwrap_or_default();

        let parent_local_id: Option<i64> = if !erp_id.is_empty() {
            tx.query_row("SELECT id FROM products WHERE erp_id = ?1", params![erp_id], |r| r.get(0)).ok()
        } else {
            None
        }
        .or_else(|| {
            tx.query_row("SELECT id FROM products WHERE sku = ?1", params![sku], |r| r.get(0)).ok()
        });

        let Some(parent_id) = parent_local_id else {
            continue;
        };

        let _ = tx.execute("DELETE FROM product_components WHERE parent_product_id = ?1", params![parent_id]);

        let mut total_bundle_cost_cents: i64 = 0;
        for (idx, comp) in comps_arr.iter().enumerate() {
            let child_erp_id = comp["child_product_id"].as_str().unwrap_or_default();
            let child_sku = comp["child_sku"].as_str().unwrap_or_default();
            let qty = comp["quantity"].as_f64().unwrap_or(0.0);
            if qty <= 0.0 {
                continue;
            }

            let child_row: Option<(i64, i64)> = if !child_erp_id.is_empty() {
                tx.query_row(
                    "SELECT id, cost_cents FROM products WHERE erp_id = ?1",
                    params![child_erp_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok()
            } else {
                None
            }
            .or_else(|| {
                tx.query_row(
                    "SELECT id, cost_cents FROM products WHERE sku = ?1",
                    params![child_sku],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok()
            });

            if let Some((child_local_id, child_cost_cents)) = child_row {
                if child_local_id != parent_id {
                    let _ = tx.execute(
                        "INSERT INTO product_components (parent_product_id, child_product_id, quantity, order_index) \
                         VALUES (?1, ?2, ?3, ?4)",
                        params![parent_id, child_local_id, qty, idx as i64],
                    );
                    total_bundle_cost_cents += (child_cost_cents as f64 * qty).round() as i64;
                }
            }
        }

        if total_bundle_cost_cents > 0 {
            let _ = tx.execute(
                "UPDATE products SET cost_cents = ?1, allow_negative_stock = 0 WHERE id = ?2",
                params![total_bundle_cost_cents, parent_id],
            );
        }
    }

    // Desactivar en SQLite cualquier producto que ya no esté activo o haya sido eliminado en el ERP
    // (solo en sincronización completa, nunca en incremental)
    if !is_incremental {
        let erp_active_ids: std::collections::HashSet<String> = products_array
            .iter()
            .filter(|p| p["active"].as_i64().unwrap_or(1) == 1)
            .filter_map(|p| p["id"].as_str().map(|s| s.to_string()))
            .collect();

        {
            let mut stmt = tx.prepare("SELECT id, erp_id FROM products WHERE erp_id IS NOT NULL AND active = 1")?;
            let local_products: Vec<(i64, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .filter_map(|r| r.ok())
                .collect();

            for (local_id, erp_id) in local_products {
                if !erp_active_ids.contains(&erp_id) {
                    let _ = tx.execute(
                        "UPDATE products SET active = 0, updated_at = datetime('now') WHERE id = ?1",
                        params![local_id],
                    );
                }
            }
        }
    }

        if let Some(ref ts) = server_timestamp {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES ('last_catalog_sync_at', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1",
                params![ts],
            )?;
            tx.execute(
                "INSERT INTO settings (key, value) VALUES ('last_sync_timestamp', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1",
                params![ts],
            )?;
        } else {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES ('last_catalog_sync_at', strftime('%Y-%m-%dT%H:%M:%SZ', 'now')) ON CONFLICT(key) DO UPDATE SET value = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
                [],
            )?;
            tx.execute(
                "INSERT INTO settings (key, value) VALUES ('last_sync_timestamp', strftime('%Y-%m-%dT%H:%M:%SZ', 'now')) ON CONFLICT(key) DO UPDATE SET value = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
                [],
            )?;
        }

        tx.commit()?;
        Ok::<usize, AppError>(total_synced)
    }?;

    // Sincronizar también los medios de pago, bodegas y clientes vinculados (sin doble dispatch_outbox)
    let _ = sync_payment_methods_internal(db).await;
    let _ = sync_warehouses_internal(db).await;
    let _ = sync_customers_internal_mode(db, force_full, false).await;

    if let Some(err_msg) = upload_error {
        return Err(AppError::Validation(err_msg));
    }

    Ok(total_synced)
}

#[tauri::command]
pub async fn sync_catalog_from_erp(app: AppHandle, db: State<'_, Db>) -> AppResult<usize> {
    let count = sync_catalog_internal_mode(&db, true).await?;
    let _ = crate::commands::images::download_pending_images_internal(&app, &db).await;
    {
        use tauri::Emitter;
        let _ = app.emit("catalog-updated", count);
    }
    Ok(count)
}

/// 💳 Sincroniza medios de pago y sus cuentas PUC desde el ERP hacia SQLite local.
pub async fn sync_payment_methods_internal(db: &Db) -> AppResult<usize> {
    let cfg = {
        let conn = db.conn()?;
        resolve_erp_config(&conn)
    };

    if !cfg.has_token() {
        return Ok(0);
    }

    let url = cfg.endpoint("/api/pos/v1/sync/medios-pago");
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
    let payment_methods = match json["data"]["payment_methods"].as_array() {
        Some(arr) => arr,
        None => return Ok(0),
    };

    if payment_methods.is_empty() {
        let conn = db.conn()?;
        let _ = ensure_default_payment_methods(&conn);
        return Ok(0);
    }

    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let mut synced_count = 0;
    for pm in payment_methods {
        let id = pm["id"].as_str().unwrap_or_default();
        let code = pm["code"].as_str().unwrap_or_default();
        let erp_code = pm["erp_code"].as_str().unwrap_or_default();
        let name = pm["name"].as_str().unwrap_or_default();
        let pm_type = pm["type"].as_str().unwrap_or_default();
        let color = pm["color"].as_str();
        let image_url = pm["image_url"].as_str();
        let puc_code = pm["puc_code"].as_str();
        let puc_account_id = pm["puc_account_id"].as_str();
        let puc_account_name = pm["puc_account_name"].as_str();
        let active = pm["active"].as_i64().unwrap_or(1);
        let default_open_drawer: i64 = if pm_type.eq_ignore_ascii_case("EFECTIVO")
            || code.eq_ignore_ascii_case("cash")
            || code.eq_ignore_ascii_case("efectivo")
            || erp_code.eq_ignore_ascii_case("cash")
            || erp_code.eq_ignore_ascii_case("efectivo")
        {
            1
        } else {
            0
        };

        if !code.is_empty() {
            tx.execute(
                "INSERT INTO payment_methods (id, code, erp_code, name, type, color, image_url, puc_code, puc_account_id, puc_account_name, active, open_drawer, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, datetime('now'))
                 ON CONFLICT(code) DO UPDATE SET
                    id = excluded.id,
                    erp_code = excluded.erp_code,
                    name = excluded.name,
                    type = excluded.type,
                    color = excluded.color,
                    image_url = excluded.image_url,
                    puc_code = excluded.puc_code,
                    puc_account_id = excluded.puc_account_id,
                    puc_account_name = excluded.puc_account_name,
                    active = excluded.active,
                    updated_at = datetime('now')",
                params![
                    id,
                    code,
                    erp_code,
                    name,
                    pm_type,
                    color,
                    image_url,
                    puc_code,
                    puc_account_id,
                    puc_account_name,
                    active,
                    default_open_drawer
                ],
            )?;
            synced_count += 1;
        }
    }

    // Desactivar en SQLite cualquier medio de pago que ya no esté activo o haya sido eliminado en el ERP
    let erp_active_ids: std::collections::HashSet<String> = payment_methods
        .iter()
        .filter(|pm| pm["active"].as_i64().unwrap_or(1) == 1)
        .filter_map(|pm| pm["id"].as_str().map(|s| s.to_string()))
        .collect();

    {
        let mut stmt = tx.prepare("SELECT id FROM payment_methods WHERE active = 1")?;
        let local_ids: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .filter_map(|r| r.ok())
            .collect();

        for local_id in local_ids {
            if !erp_active_ids.contains(&local_id) {
                let _ = tx.execute(
                    "UPDATE payment_methods SET active = 0, updated_at = datetime('now') WHERE id = ?1",
                    params![local_id],
                );
            }
        }
    }

    tx.commit()?;
    Ok(synced_count)
}

/// Garantiza que siempre existan los medios de pago básicos por defecto en SQLite
/// para instalaciones nuevas, usuarios en modo local/Free o terminales recién purgadas.
pub fn ensure_default_payment_methods(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let active_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM payment_methods WHERE active = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    if active_count > 0 {
        return Ok(());
    }

    let defaults: &[(&str, &str, &str, &str, &str, &str, &str, &str, i64)] = &[
        (
            "pm_cash",
            "cash",
            "EFECTIVO",
            "Efectivo",
            "EFECTIVO",
            "#16a34a",
            "110505",
            "CAJA GENERAL",
            1,
        ),
        (
            "pm_card",
            "card",
            "TARJETA",
            "Tarjeta Débito / Crédito",
            "TARJETA",
            "#2563eb",
            "111005",
            "BANCOS MONEDA NACIONAL",
            0,
        ),
        (
            "pm_transfer",
            "transfer",
            "TRANSFERENCIA",
            "Transferencia Bancaria",
            "BANCO",
            "#0284c7",
            "111005",
            "BANCOS MONEDA NACIONAL",
            0,
        ),
        (
            "pm_nequi",
            "nequi",
            "NEQUI",
            "Nequi",
            "DIGITAL",
            "#db2777",
            "111005",
            "BILLETERAS DIGITALES",
            0,
        ),
        (
            "pm_daviplata",
            "daviplata",
            "DAVIPLATA",
            "Daviplata",
            "DIGITAL",
            "#dc2626",
            "111005",
            "BILLETERAS DIGITALES",
            0,
        ),
    ];

    for (id, code, erp_code, name, pm_type, color, puc_code, puc_name, open_drawer) in defaults {
        let _ = conn.execute(
            "INSERT INTO payment_methods (id, code, erp_code, name, type, color, puc_code, puc_account_name, active, terminal_enabled, open_drawer, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, 1, ?9, datetime('now'))
             ON CONFLICT(code) DO UPDATE SET
               active = 1,
               terminal_enabled = 1,
               color = COALESCE(payment_methods.color, excluded.color),
               updated_at = datetime('now')",
            params![id, code, erp_code, name, pm_type, color, puc_code, puc_name, open_drawer],
        );
    }

    Ok(())
}

#[tauri::command]
pub async fn sync_payment_methods(db: State<'_, Db>) -> AppResult<usize> {
    sync_payment_methods_internal(&db).await
}

#[tauri::command]
pub async fn get_payment_methods(db: State<'_, Db>) -> AppResult<Vec<PaymentMethodDto>> {
    let conn = db.conn()?;
    let _ = ensure_default_payment_methods(&conn);
    let mut stmt = conn.prepare(
        "SELECT id, code, erp_code, name, type, color, image_url, puc_code, puc_account_id, puc_account_name, active, terminal_enabled, open_drawer
         FROM payment_methods
         ORDER BY name ASC",
    )?;

    let rows = stmt.query_map([], |r| {
        Ok(PaymentMethodDto {
            id: r.get(0)?,
            code: r.get(1)?,
            erp_code: r.get(2)?,
            name: r.get(3)?,
            r#type: r.get(4)?,
            color: r.get(5)?,
            image_url: r.get(6)?,
            puc_code: r.get(7)?,
            puc_account_id: r.get(8)?,
            puc_account_name: r.get(9)?,
            active: r.get(10)?,
            terminal_enabled: r.get(11)?,
            open_drawer: r.get(12)?,
        })
    })?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r?);
    }
    Ok(list)
}

#[tauri::command]
pub async fn toggle_payment_method_terminal_status(
    db: State<'_, Db>,
    id: String,
    enabled: bool,
) -> AppResult<()> {
    let conn = db.conn()?;
    let val: i64 = if enabled { 1 } else { 0 };
    conn.execute(
        "UPDATE payment_methods SET terminal_enabled = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![val, id],
    )?;
    Ok(())
}

#[tauri::command]
pub async fn toggle_payment_method_open_drawer(
    db: State<'_, Db>,
    id: String,
    open_drawer: bool,
) -> AppResult<()> {
    let conn = db.conn()?;
    let val: i64 = if open_drawer { 1 } else { 0 };
    conn.execute(
        "UPDATE payment_methods SET open_drawer = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![val, id],
    )?;
    Ok(())
}

/// 🏢 Sincroniza las bodegas activas de la empresa desde el ERP.
pub async fn sync_warehouses_internal(db: &Db) -> AppResult<usize> {
    let cfg = {
        let conn = db.conn()?;
        resolve_erp_config(&conn)
    };

    if !cfg.has_token() {
        return Ok(0);
    }

    let url = cfg.endpoint("/api/pos/v1/sync/bodegas");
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
    let warehouses = match json["data"]["warehouses"].as_array() {
        Some(arr) => arr,
        None => return Ok(0),
    };

    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let mut count = 0;
    for w in warehouses {
        let id = w["id"].as_str().unwrap_or_default();
        let code = w["code"].as_str().unwrap_or_default();
        let name = w["name"].as_str().unwrap_or_default();
        let is_default = if w["isDefault"].as_bool().unwrap_or(false) { 1 } else { 0 };
        let active = if w["active"].as_bool().unwrap_or(true) { 1 } else { 0 };

        if !id.is_empty() && !code.is_empty() {
            // Verificar si ya existe una bodega por código o por id
            let existing: Option<(String, String)> = tx
                .query_row(
                    "SELECT id, name FROM warehouses WHERE code = ?1 OR id = ?2 LIMIT 1",
                    params![code, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            match existing {
                Some((old_id, _)) if old_id != id => {
                    // Migrar movimientos locales vinculados al id provisional previo (ej. 'bod-default')
                    let _ = tx.execute(
                        "UPDATE inventory_movements SET warehouse_id = ?1 WHERE warehouse_id = ?2",
                        params![id, old_id],
                    );
                    tx.execute(
                        "UPDATE warehouses 
                         SET id = ?1, code = ?2, name = ?3, is_default = ?4, active = ?5, updated_at = datetime('now') 
                         WHERE id = ?6",
                        params![id, code, name, is_default, active, old_id],
                    )?;
                }
                Some((matched_id, _)) => {
                    tx.execute(
                        "UPDATE warehouses 
                         SET code = ?1, name = ?2, is_default = ?3, active = ?4, updated_at = datetime('now') 
                         WHERE id = ?5",
                        params![code, name, is_default, active, matched_id],
                    )?;
                }
                None => {
                    tx.execute(
                        "INSERT INTO warehouses (id, code, name, is_default, active, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))",
                        params![id, code, name, is_default, active],
                    )?;
                }
            }
            count += 1;
        }
    }

    if let Some(default_wh) = json["data"]["defaultWarehouseId"].as_str() {
        if !default_wh.is_empty() {
            let _ = set_setting(&tx, "default_warehouse_id", default_wh);
        }
    }

    // Actualizar también bodega_id y bodega_nombre en settings para que la terminal siempre refleje el nombre más reciente
    let curr_bodega_id = get_setting(&tx, "bodega_id").unwrap_or_default();
    for w in warehouses {
        let wid = w["id"].as_str().unwrap_or_default();
        let wname = w["name"].as_str().unwrap_or_default();
        let is_default = w["isDefault"].as_bool().unwrap_or(false);
        if (!curr_bodega_id.is_empty() && curr_bodega_id == wid) || (curr_bodega_id.is_empty() && is_default) {
            let _ = set_setting(&tx, "bodega_id", wid);
            let _ = set_setting(&tx, "bodega_nombre", wname);
            break;
        }
    }

    if let Some(cajas_arr) = json["data"]["cajas"].as_array() {
        upsert_pos_terminals_from_json(&tx, cajas_arr);
    }

    tx.commit()?;
    Ok(count)
}

pub(crate) fn upsert_pos_terminals_from_json(conn: &rusqlite::Connection, cajas_arr: &[Value]) {
    for c in cajas_arr {
        let id = c["id"].as_str().unwrap_or_default();
        let code = c["code"].as_str().unwrap_or_default();
        let name = c["name"].as_str().unwrap_or_default();
        let wh_id = c["warehouseId"].as_str();
        let is_current = if c["isCurrent"].as_bool().unwrap_or(false) { 1 } else { 0 };
        let active = if c["active"].as_bool().unwrap_or(true) { 1 } else { 0 };

        if !id.is_empty() && !code.is_empty() {
            let _ = conn.execute(
                "INSERT INTO pos_terminals (id, code, name, warehouse_id, is_current, active, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'))
                 ON CONFLICT(id) DO UPDATE SET
                    code = excluded.code,
                    name = excluded.name,
                    warehouse_id = excluded.warehouse_id,
                    is_current = excluded.is_current,
                    active = excluded.active,
                    updated_at = datetime('now')",
                params![id, code, name, wh_id, is_current, active],
            );
        }
    }
}

#[tauri::command]
pub async fn sync_warehouses(db: State<'_, Db>) -> AppResult<usize> {
    sync_warehouses_internal(&db).await
}
