use std::time::Duration;
use tauri::State;

use super::catalog::{sync_catalog_internal_mode, sync_warehouses_internal};
use super::customers::sync_customers_internal_mode;
use super::inventory::pull_inventory_deltas_with_hint;
use super::is_cloud_sync_allowed;
use super::outbox::dispatch_outbox_internal;
use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, ErpClient};
use crate::error::AppResult;
use crate::models::sync::SyncStatusDto;
/// ℹ️ Obtiene el estado actual de sincronización, conectividad y tamaño de la cola outbox.
pub async fn get_sync_status_internal(db: &Db) -> AppResult<SyncStatusDto> {
    let (is_paired, cfg, pending_count, last_sync_at, offline_policy, critical_threshold) = {
        let conn = db.conn()?;
        let pairing_status = get_setting(&conn, "pairing_status").unwrap_or_else(|| "unpaired".into());
        let is_paired = pairing_status == "linked";
        let cfg = resolve_erp_config(&conn);

        let pending_sales_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let pending_products_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM products WHERE active = 1 AND needs_erp_upload = 1 AND (erp_id IS NOT NULL OR is_service = 1 OR is_bundle = 1 OR stock > 0)",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let pending_count = pending_sales_count + pending_products_count;

        let last_sync_at = get_setting(&conn, "last_sync_timestamp");
        let offline_policy = get_setting(&conn, "offline_stock_policy").unwrap_or_else(|| "permissive".into());
        let critical_threshold: f64 = get_setting(&conn, "critical_stock_threshold")
            .and_then(|s| s.parse().ok())
            .unwrap_or(2.0);

        (is_paired, cfg, pending_count, last_sync_at, offline_policy, critical_threshold)
    };

    let mut is_online = false;
    if is_paired {
        let mut active_token = cfg.token.clone();
        if active_token.is_empty() {
            if crate::commands::auth::try_silent_reconnect(db).await {
                if let Ok(conn) = db.conn() {
                    active_token = resolve_erp_config(&conn).token;
                }
            }
        }

        if !active_token.is_empty() {
            let check_url = cfg.endpoint("/api/pos/v1/terminal/estado");
            if let Ok(res) = ErpClient::shared()
                .get(&check_url)
                .timeout(Duration::from_millis(4000))
                .header("Authorization", format!("Bearer {active_token}"))
                .send()
                .await
            {
                if res.status().is_success() {
                    is_online = true;
                } else if res.status() == reqwest::StatusCode::UNAUTHORIZED {
                    if crate::commands::auth::try_silent_reconnect(db).await {
                        is_online = true;
                    }
                }
            }
        }
    }

    Ok(SyncStatusDto {
        is_paired,
        is_online,
        pending_count,
        last_sync_at,
        offline_policy,
        critical_threshold,
    })
}

#[tauri::command]
pub async fn get_sync_status(db: State<'_, Db>) -> AppResult<SyncStatusDto> {
    get_sync_status_internal(&db).await
}

/// 🚀 Daemon continuo de sincronización en segundo plano.
/// Corre permanentemente en un hilo asíncrono gestionado por Tauri.
pub fn start_sync_daemon(app: tauri::AppHandle, db: Db) {
    tauri::async_runtime::spawn(async move {
        // Pausa inicial para permitir arranque completo del entorno gráfico
        tokio::time::sleep(Duration::from_secs(3)).await;

        let mut loop_count: u64 = 0;
        let mut last_catalog_sync_loop: u64 = 0;
        let mut last_full_customers_sync_loop: u64 = 0;
        let mut interval = tokio::time::interval(Duration::from_secs(10));

        loop {
            interval.tick().await;
            loop_count += 1;
            let mut customers_synced_this_tick = false;

            // 0. Si el plan no permite sincronización cloud o se recibió HTTP 402, pausar ciclo sin spamear cada 10s
            let cloud_sync_enabled = db
                .conn()
                .ok()
                .map(|c| is_cloud_sync_allowed(&c))
                .unwrap_or(true);
            if !cloud_sync_enabled {
                if loop_count % 6 == 1 {
                    if let Ok(status) = get_sync_status_internal(&db).await {
                        use tauri::Emitter;
                        let _ = app.emit("sync-status-changed", &status);
                    }
                }
                continue;
            }

            // 1. Despachar Outbox si hay ventas o movimientos pendientes
            let _ = dispatch_outbox_internal(&db).await;

            // 1.5 Retransmitir ventas DIAN en Contingencia Tipo 03 (plazo legal 48h)
            let _ = crate::commands::sales::retry_pending_dian_contingencies(&db).await;

            // Re-verificar por si dispatch_outbox_internal recibió HTTP 402 y pausó sync cloud
            let still_enabled = db
                .conn()
                .ok()
                .map(|c| is_cloud_sync_allowed(&c))
                .unwrap_or(true);
            if !still_enabled {
                continue;
            }

            // 2. Si hay ajustes de stock, productos o categorías locales pendientes de subir al ERP
            let has_pending_products = db
                .conn()
                .ok()
                .and_then(|c| {
                    c.query_row(
                        "SELECT (SELECT COUNT(*) FROM products WHERE active = 1 AND needs_erp_upload = 1) + (SELECT COUNT(*) FROM categories WHERE (active = 1 AND erp_id IS NULL) OR COALESCE(needs_erp_upload, 0) = 1)",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .ok()
                })
                .unwrap_or(0)
                > 0;

            // Sincronización completa de catálogo al arrancar (loop 1) o cada 10 minutos (60 ticks);
            // incremental en 30s si hay productos pendientes locales o cuando deltas detecte productos nuevos.
            // La completa al arrancar autocorrige existencias locales desfasadas (no presentes en deltas).
            let should_full_catalog_sync = loop_count == 1 || loop_count >= last_catalog_sync_loop + 60;
            let should_incremental_sync =
                has_pending_products && loop_count >= last_catalog_sync_loop + 3;

            if should_full_catalog_sync || should_incremental_sync {
                let force_full = should_full_catalog_sync;
                match sync_catalog_internal_mode(&db, force_full).await {
                    Ok(synced_count) => {
                        last_catalog_sync_loop = loop_count;
                        customers_synced_this_tick = true;
                        if force_full {
                            last_full_customers_sync_loop = loop_count;
                        }
                        use tauri::Emitter;
                        let _ = app.emit("catalog-updated", synced_count);
                    }
                    Err(e) => {
                        eprintln!("[sync-daemon] Error en sync_catalog (force_full={force_full}): {e}");
                        // Reintentar en ~60s (6 ticks) si falló, no esperar 10 minutos
                        last_catalog_sync_loop = loop_count.saturating_sub(54);
                    }
                }
            } else {
                // 3. Traer deltas de existencias desde el ERP cada ciclo ligero (10 segundos)
                match pull_inventory_deltas_with_hint(&db).await {
                    Ok((_, true)) => {
                        // Llegó un producto nuevo o cambio de catálogo en el ERP: descargar incrementalmente ya
                        match sync_catalog_internal_mode(&db, false).await {
                            Ok(synced_count) => {
                                last_catalog_sync_loop = loop_count;
                                customers_synced_this_tick = true;
                                use tauri::Emitter;
                                let _ = app.emit("catalog-updated", synced_count);
                            }
                            Err(e) => {
                                eprintln!("[sync-daemon] Error en sync_catalog incremental disparado por deltas: {e}");
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("[sync-daemon] Error en pull_inventory_deltas: {e}");
                    }
                    _ => {}
                }
            }

            // 4. Sincronización incremental continua de clientes cada 10s (para propagar abonos/saldos entre todas las cajas),
            //    con full sync al arranque y cada 10 min
            if !customers_synced_this_tick {
                let force_full_customers =
                    loop_count == 1 || loop_count >= last_full_customers_sync_loop + 60;
                if sync_customers_internal_mode(&db, force_full_customers, false)
                    .await
                    .is_ok()
                    && force_full_customers
                {
                    last_full_customers_sync_loop = loop_count;
                }
            }

            // 4.5 Sincronización periódica (cada 30s) de bodegas, proveedores e imágenes
            if loop_count == 1 || loop_count % 3 == 0 {
                let _ = sync_warehouses_internal(&db).await;
                let _ = crate::commands::orders::sync_suppliers_internal(&db).await;
                let _ = crate::commands::images::upload_pending_images_internal(&app, &db).await;
                let _ = crate::commands::images::download_pending_images_internal(&app, &db).await;
            }

            // 5. Emitir evento a la UI de React para actualizar indicadores en tiempo real
            if let Ok(status) = get_sync_status_internal(&db).await {
                use tauri::Emitter;
                let _ = app.emit("sync-status-changed", &status);
            }
        }
    });
}
