pub mod catalog;
pub mod customers;
pub mod daemon;
pub mod inventory;
pub mod outbox;
pub mod reservations;

use crate::db::Db;
use crate::erp_client::{get_setting, set_setting};

pub use catalog::*;
pub use customers::*;
pub use daemon::*;
pub use inventory::*;
pub use outbox::*;
pub use reservations::*;
pub(crate) fn is_cloud_sync_allowed(conn: &rusqlite::Connection) -> bool {
    get_setting(conn, "permite_sync_cloud").as_deref() != Some("0")
}

pub(crate) fn pause_cloud_sync_on_402(db: &Db) {
    if let Ok(conn) = db.conn() {
        let _ = set_setting(&conn, "permite_sync_cloud", "0");
    }
    eprintln!("[sync-outbox] HTTP 402 Payment Required: sincronización cloud pausada (permite_sync_cloud=0).");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::sales::{create_sale_in_conn, create_sale_return_in_conn};
    use crate::models::sale::{
        CartItemInput, CreateSaleInput, CreateSaleReturnInput, CreateSaleReturnItemInput,
        PaymentInput,
    };

    #[test]
    fn test_failed_inventory_movement_does_not_skew_pending_delta() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT INTO products (id, erp_id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (90, 'erp-prod-90', 'SKU-90', 'Leche', 'pza', 490000, 430000, 15.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // Movimiento absurdo (código de barras escaneado como cantidad) rechazado por el ERP
        conn.execute(
            "INSERT INTO inventory_movements (id, product_id, kind, quantity) VALUES (500, 90, 'adjustment', 7702495110310.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status, attempts) VALUES ('inventory_movement', 500, '{}', 'failed', 10)",
            [],
        )
        .unwrap();

        // Movimiento válido aún pendiente de subir
        conn.execute(
            "INSERT INTO inventory_movements (id, product_id, kind, quantity) VALUES (501, 90, 'adjustment', 3.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('inventory_movement', 501, '{}', 'pending')",
            [],
        )
        .unwrap();

        let map = compute_all_pending_stock_deltas(&conn);
        assert!((map.get(&90).copied().unwrap_or(0.0) - 3.0).abs() < 1e-9);
        assert!((compute_pending_stock_delta(&conn, 90) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn test_adjust_stock_rejects_scanned_barcode_quantity() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (91, 'SKU-91', 'Leche', 'pza', 490000, 430000, 15.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        let res = crate::commands::products::adjust_stock_in_conn(
            &mut conn,
            crate::models::product::StockAdjustmentInput {
                product_id: 91,
                new_stock: 7702495110325.0,
                reason: "Entrada".into(),
                user_id: None,
                warehouse_id: None,
            },
        );
        assert!(res.is_err());
        let stock: f64 = conn.query_row("SELECT stock FROM products WHERE id = 91", [], |r| r.get(0)).unwrap();
        assert!((stock - 15.0).abs() < 1e-9);
    }

    #[test]
    fn test_sync_catalog_preserves_pending_sales_and_pending_returns() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Sync', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-SYNC-01', 1, 5000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        // Producto con stock inicial = 20 en el ERP y en el POS
        conn.execute(
            "INSERT INTO products (id, erp_id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (77, 'erp-prod-77', 'SYNC-77', 'Producto Offline Sync', 'UND', 500000, 300000, 20.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // 1. Cajero vende 5 unidades offline (queda pendiente en sync_queue, stock local baja a 15)
        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(77),
                    sku: Some("SYNC-77".into()),
                    barcode: None,
                    description: "Producto Offline Sync".into(),
                    quantity: 5.0,
                    unit_price_cents: 500000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 2500000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        // 2. Cajero procesa devolución con reingreso ('restock') de 2 unidades offline (pendiente en sync_queue, stock local sube a 17)
        create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Devolución parcial offline".into(),
                refund_method: "cash".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id: sale.items[0].id,
                    quantity: 2.0,
                    inventory_disposition: Some("restock".into()),
                }],
            },
        )
        .unwrap();

        // 3. El delta neto pendiente en sync_queue debe ser: +2 (devueltas) - 5 (vendidas) = -3.0
        let pending_delta = compute_pending_stock_delta(&conn, 77);
        assert!((pending_delta - (-3.0)).abs() < 1e-6);

        // Si el ERP aún informa stock = 20.0 antes de que el outbox termine de subir,
        // el stock efectivo calculado por sync_catalog debe ser 20.0 + (-3.0) = 17.0 (preservando la venta y la devolución)
        let erp_reported_stock = 20.0;
        let effective_stock = (erp_reported_stock + pending_delta).max(0.0);
        assert!((effective_stock - 17.0).abs() < 1e-6);
    }

    #[test]
    fn test_sale_of_last_single_unit_when_low_stock_succeeds() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        let policy = get_setting(&conn, "offline_stock_policy").unwrap_or_default();
        assert_eq!(policy, "permissive");

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Uno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-LOW-01', 1, 5000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        // Producto bajo de existencias (min_stock = 5.0, stock actual = 1.0 unidad)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, min_stock, is_service, controls_stock, needs_erp_upload, active)
             VALUES (88, 'LOW-88', 'Producto Última Unidad', 'UND', 250000, 150000, 1.0, 5.0, 0, 1, 1, 1)",
            [],
        )
        .unwrap();

        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(88),
                    sku: Some("LOW-88".into()),
                    barcode: None,
                    description: "Producto Última Unidad".into(),
                    quantity: 1.0,
                    unit_price_cents: 250000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 250000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        assert_eq!(sale.total_cents, 250000);
        let remaining_stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 88", [], |r| r.get(0))
            .unwrap();
        assert!(remaining_stock.abs() < 1e-6);
    }

    #[test]
    fn test_extract_matching_erp_turno_id_and_conflict_backoff() {
        let ok_json = serde_json::json!({
            "data": {
                "turno": {
                    "id": "erp-turno-123",
                    "folioTurno": "T-CAJA-01-20261126-01"
                }
            }
        });
        assert_eq!(
            extract_matching_erp_turno_id("T-CAJA-01-20261126-01", &ok_json),
            Ok(Some("erp-turno-123".to_string()))
        );

        let conflict_json = serde_json::json!({
            "data": {
                "turno": {
                    "id": "erp-turno-old",
                    "folioTurno": "T-CAJA-01-20261125-01"
                }
            }
        });
        assert_eq!(
            extract_matching_erp_turno_id("T-CAJA-01-20261126-01", &conflict_json),
            Err("T-CAJA-01-20261125-01".to_string())
        );

        let missing_folio_json = serde_json::json!({
            "data": { "turno": { "id": "erp-turno-999" } }
        });
        assert_eq!(
            extract_matching_erp_turno_id("T-CAJA-01-20261126-01", &missing_folio_json),
            Ok(None)
        );

        assert_eq!(shift_conflict_backoff_secs(1), 60);
        assert_eq!(shift_conflict_backoff_secs(2), 300);
        assert_eq!(shift_conflict_backoff_secs(3), 900);
        assert_eq!(shift_conflict_backoff_secs(10), 900);

        let test_folio = "T-TEST-BACKOFF-UNIQUE";
        clear_shift_folio_conflict(test_folio);
        assert!(!is_shift_folio_in_backoff(test_folio));
        assert_eq!(record_shift_folio_conflict(test_folio), 60);
        assert!(is_shift_folio_in_backoff(test_folio));
        assert_eq!(record_shift_folio_conflict(test_folio), 300);
        assert_eq!(record_shift_folio_conflict(test_folio), 900);
        clear_shift_folio_conflict(test_folio);
        assert!(!is_shift_folio_in_backoff(test_folio));
    }

    #[test]
    fn test_pending_purchase_receipt_delta_and_cloud_sync_guard() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        assert!(is_cloud_sync_allowed(&conn));
        set_setting(&conn, "permite_sync_cloud", "0").unwrap();
        assert!(!is_cloud_sync_allowed(&conn));
        set_setting(&conn, "permite_sync_cloud", "1").unwrap();
        assert!(is_cloud_sync_allowed(&conn));

        conn.execute(
            "INSERT INTO products (id, erp_id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (200, 'erp-p200', 'SKU-200', 'Arroz 1kg', 'pza', 450000, 320000, 10.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        let (order_id, _, _, _) = crate::commands::orders::create_purchase_order_in_conn(
            &mut conn,
            crate::commands::orders::CreatePurchaseOrderInput {
                supplier_id: None,
                supplier_name: "Molino".into(),
                warehouse_id: Some("bod-default".into()),
                warehouse_name: Some("Bodega Principal".into()),
                status: Some("ENVIADO".into()),
                history_days: 30,
                coverage_days: 14,
                buffer_pct: 10,
                notes: None,
                items: vec![crate::commands::orders::PurchaseOrderItemInput {
                    product_id: Some(200),
                    erp_product_id: Some("erp-p200".into()),
                    sku: "SKU-200".into(),
                    name: "Arroz 1kg".into(),
                    stock_at_order: 10.0,
                    daily_sales: 2.0,
                    suggested_units: 20.0,
                    ordered_units: 25.0,
                    unit_cost_cents: 320000,
                }],
            },
        )
        .unwrap();

        // Antes de recibir, delta pendiente debe ser 0
        let map_before = compute_all_pending_stock_deltas(&conn);
        assert_eq!(map_before.get(&200).copied().unwrap_or(0.0), 0.0);

        // Recibir con ingresarStock = true -> delta pendiente debe ser +25.0
        crate::commands::orders::update_purchase_order_status_in_conn(&mut conn, order_id, "RECIBIDO", true)
            .unwrap();

        let map_after = compute_all_pending_stock_deltas(&conn);
        assert!((map_after.get(&200).copied().unwrap_or(0.0) - 25.0).abs() < 1e-6);
        assert!((compute_pending_stock_delta(&conn, 200) - 25.0).abs() < 1e-6);
    }
}


