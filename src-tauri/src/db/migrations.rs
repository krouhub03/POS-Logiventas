use rusqlite::Connection;

use crate::error::AppResult;

/// Versión máxima de esquema (`PRAGMA user_version`) para la cual se tolera
/// `"duplicate column name"` por compatibilidad con instalaciones heredadas
/// donde `ensure_critical_schema` pudo haber agregado columnas antes de la migración.
/// Corresponde a las migraciones congeladas `0001..0041` (versiones 1..=40 debido al
/// salto histórico de numeración `0023 -> 0025`). A partir de `0042+` (version > 40)
/// la ejecución es estricta y cualquier error SQL aborta la transacción.
const LEGACY_DUPLICATE_COLUMN_MAX_VERSION: usize = 40;

/// Migraciones en orden. El índice + 1 es la versión del esquema (`PRAGMA user_version`).
/// Para agregar una nueva: crear `migrations/000N_nombre.sql` y añadirla al final.
///
/// POLÍTICA DE INMUTABILIDAD:
/// - Las migraciones `0001..0041` están CONGELADAS; NUNCA modificar ni reordenar entradas existentes.
/// - Salto histórico `0023 -> 0025`: nunca existió `0024_*.sql`, por lo que a partir de
///   `0025_add_plan_settings.sql` el `user_version` almacenado en SQLite es `N - 1`
///   (p. ej. `0041` = `user_version 40`, `0042` = `user_version 41`). No rellenar el hueco
///   `0024` bajo ninguna circunstancia para no desfasar bases de datos en producción.
const MIGRATIONS: &[&str] = &[
    // --- BLOQUE CONGELADO 0001..0041 (user_version 1..=40) ---
    include_str!("../../migrations/0001_initial.sql"),
    include_str!("../../migrations/0002_terminal_settings.sql"),
    include_str!("../../migrations/0003_hardware_settings.sql"),
    include_str!("../../migrations/0004_product_services.sql"),
    include_str!("../../migrations/0005_sync_queue.sql"),
    include_str!("../../migrations/0006_product_erp_id.sql"),
    include_str!("../../migrations/0007_product_sync_flag.sql"),
    include_str!("../../migrations/0008_payment_methods.sql"),
    include_str!("../../migrations/0009_cash_shifts.sql"),
    include_str!("../../migrations/0010_dynamic_payments.sql"),
    include_str!("../../migrations/0011_user_permissions.sql"),
    include_str!("../../migrations/0012_pos_profiles_and_granular_rbac.sql"),
    include_str!("../../migrations/0013_clean_dummy_profiles.sql"),
    include_str!("../../migrations/0014_product_policies_and_tags.sql"),
    include_str!("../../migrations/0015_sale_items_historical_cost.sql"),
    include_str!("../../migrations/0016_product_tags.sql"),
    include_str!("../../migrations/0017_pin_rate_limiting.sql"),
    include_str!("../../migrations/0018_product_components.sql"),
    include_str!("../../migrations/0019_customer_credit_and_payments.sql"),
    include_str!("../../migrations/0020_sync_queue_customer_payments.sql"),
    include_str!("../../migrations/0021_product_images.sql"),
    include_str!("../../migrations/0022_strict_no_negative_stock.sql"),
    include_str!("../../migrations/0023_sale_returns_and_reprints.sql"),
    // Salto histórico 0023 -> 0025: 0024 nunca se publicó; mantener índice intacto.
    include_str!("../../migrations/0025_add_plan_settings.sql"),
    include_str!("../../migrations/0026_user_permission_audit.sql"),
    include_str!("../../migrations/0027_eleventa_fields.sql"),
    include_str!("../../migrations/0028_sales_paid_and_change_cents.sql"),
    include_str!("../../migrations/0029_fix_user_permission_audit_trigger.sql"),
    include_str!("../../migrations/0030_optimize_sync_and_inventory_indexes.sql"),
    include_str!("../../migrations/0031_enqueue_unlinked_products_for_erp_upload.sql"),
    include_str!("../../migrations/0032_sales_client_tx_id.sql"),
    include_str!("../../migrations/0033_permissive_offline_stock_policy.sql"),
    include_str!("../../migrations/0034_sales_analytics_indexes.sql"),
    include_str!("../../migrations/0035_customer_sales_indexes.sql"),
    include_str!("../../migrations/0036_warehouses_and_kardex_enhancement.sql"),
    include_str!("../../migrations/0037_kardex_pos_terminals_filter.sql"),
    include_str!("../../migrations/0038_sync_warehouse_code_conflict_fix.sql"),
    include_str!("../../migrations/0039_payment_methods_color_and_image.sql"),
    include_str!("../../migrations/0040_suppliers_and_purchase_orders.sql"),
    include_str!("../../migrations/0041_product_suppliers.sql"),
    // --- MIGRACIONES ESTRICTAS 0042+ (user_version >= 41) ---
    include_str!("../../migrations/0042_sync_queue_orders_and_license.sql"),
    include_str!("../../migrations/0043_product_expiration_date.sql"),
    include_str!("../../migrations/0044_product_shelf_life_days.sql"),
    include_str!("../../migrations/0045_purchase_order_scheduled_date.sql"),
    include_str!("../../migrations/0046_fix_customer_payments_utc_and_method.sql"),
    include_str!("../../migrations/0047_cash_movements.sql"),
    include_str!("../../migrations/0048_payment_methods_open_drawer.sql"),
    include_str!("../../migrations/0049_sale_items_tax_fixed.sql"),
    include_str!("../../migrations/0050_cash_movements_envase_categories.sql"),
    include_str!("../../migrations/0051_customer_payments_client_tx_id.sql"),
    include_str!("../../migrations/0052_categories_subcategories.sql"),
    include_str!("../../migrations/0053_category_suggested_tags.sql"),
    include_str!("../../migrations/0054_categories_needs_erp_upload.sql"),
    include_str!("../../migrations/0055_impoconsumo_and_sale_item_tax_rates.sql"),
    include_str!("../../migrations/0056_dian_fiscal_metadata.sql"),
    include_str!("../../migrations/0057_shift_payment_reconciliation.sql"),
    include_str!("../../migrations/0058_product_price_mode.sql"),
    include_str!("../../migrations/0059_drawer_open_events.sql"),
];

fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    let mut stmt = match conn.prepare(&format!("PRAGMA table_info({})", table)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let rows = stmt.query_map([], |r| r.get::<_, String>(1));
    if let Ok(iter) = rows {
        for col in iter.flatten() {
            if col.eq_ignore_ascii_case(column) {
                return true;
            }
        }
    }
    false
}

fn exec_schema_guard(conn: &Connection, label: &str, sql: &str) {
    if let Err(err) = conn.execute(sql, []) {
        eprintln!("[db::migrations::ensure_critical_schema] {label}: {err}");
    }
}

fn ensure_critical_schema(conn: &Connection) -> AppResult<()> {
    if !column_exists(conn, "users", "last_modified_by") {
        exec_schema_guard(
            conn,
            "users.last_modified_by",
            "ALTER TABLE users ADD COLUMN last_modified_by TEXT DEFAULT 'system'",
        );
    }

    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS user_permission_audit (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            old_permissions TEXT NOT NULL,
            new_permissions TEXT NOT NULL,
            changed_at TEXT NOT NULL DEFAULT (datetime('now')),
            changed_by TEXT NOT NULL
        );
        DROP TRIGGER IF EXISTS trg_user_permissions_audit;
        CREATE TRIGGER trg_user_permissions_audit
        AFTER UPDATE OF permissions ON users
        FOR EACH ROW
        WHEN OLD.permissions IS NOT NEW.permissions
        BEGIN
            INSERT INTO user_permission_audit (
                user_id, old_permissions, new_permissions, changed_by
            ) VALUES (
                OLD.id,
                COALESCE(OLD.permissions, '[]'),
                COALESCE(NEW.permissions, '[]'),
                COALESCE(NEW.last_modified_by, 'system')
            );
        END;",
    )?;

    if !column_exists(conn, "products", "wholesale_price_cents") {
        exec_schema_guard(
            conn,
            "products.wholesale_price_cents",
            "ALTER TABLE products ADD COLUMN wholesale_price_cents INTEGER NOT NULL DEFAULT 0",
        );
    }
    if !column_exists(conn, "products", "max_stock") {
        exec_schema_guard(
            conn,
            "products.max_stock",
            "ALTER TABLE products ADD COLUMN max_stock REAL NOT NULL DEFAULT 0",
        );
    }
    if !column_exists(conn, "sales", "paid_cents") {
        exec_schema_guard(
            conn,
            "sales.paid_cents",
            "ALTER TABLE sales ADD COLUMN paid_cents INTEGER NOT NULL DEFAULT 0",
        );
    }
    if !column_exists(conn, "sales", "change_cents") {
        exec_schema_guard(
            conn,
            "sales.change_cents",
            "ALTER TABLE sales ADD COLUMN change_cents INTEGER NOT NULL DEFAULT 0",
        );
    }

    if !column_exists(conn, "sales", "client_tx_id") {
        exec_schema_guard(
            conn,
            "sales.client_tx_id",
            "ALTER TABLE sales ADD COLUMN client_tx_id TEXT",
        );
        exec_schema_guard(
            conn,
            "idx_sales_client_tx_id",
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_sales_client_tx_id ON sales(client_tx_id) WHERE client_tx_id IS NOT NULL",
        );
    }

    // Saneamiento automático de registros no financieros en sync_queue estancados (>= 10 intentos)
    exec_schema_guard(
        conn,
        "sync_queue.fail_stalled",
        "UPDATE sync_queue SET status = 'failed' WHERE status = 'pending' AND attempts >= 10 AND entity_type NOT IN ('customer', 'sale', 'customer_payment', 'cash_movement', 'cash_session')",
    );

    // Saneamiento y coherencia de configuración de apertura automática de cajón monedero
    exec_schema_guard(
        conn,
        "settings.drawer_open_on_print",
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('drawer_open_on_print', 'true')",
    );
    exec_schema_guard(
        conn,
        "settings.drawer_open_on_sale",
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('drawer_open_on_sale', 'true')",
    );

    // Alinear política de stock crítico con arquitectura Offline-First para no bloquear venta de última unidad
    exec_schema_guard(
        conn,
        "settings.offline_stock_policy.update",
        "UPDATE settings SET value = 'permissive' WHERE key = 'offline_stock_policy' AND value = 'strict'",
    );
    exec_schema_guard(
        conn,
        "settings.offline_stock_policy.insert",
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('offline_stock_policy', 'permissive')",
    );

    // Asegurar tabla warehouses y columnas de kardex enriquecidas
    exec_schema_guard(
        conn,
        "warehouses.create",
        "CREATE TABLE IF NOT EXISTS warehouses (
            id          TEXT PRIMARY KEY,
            code        TEXT NOT NULL UNIQUE,
            name        TEXT NOT NULL,
            is_default  INTEGER NOT NULL DEFAULT 0,
            active      INTEGER NOT NULL DEFAULT 1,
            updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
        )",
    );
    exec_schema_guard(
        conn,
        "warehouses.default_seed",
        "INSERT OR IGNORE INTO warehouses (id, code, name, is_default, active)
         VALUES ('bod-default', 'BOD-01', 'Bodega Principal', 1, 1)",
    );
    if !column_exists(conn, "inventory_movements", "warehouse_id") {
        exec_schema_guard(
            conn,
            "inventory_movements.warehouse_id",
            "ALTER TABLE inventory_movements ADD COLUMN warehouse_id TEXT REFERENCES warehouses(id)",
        );
        exec_schema_guard(
            conn,
            "inventory_movements.warehouse_id.backfill",
            "UPDATE inventory_movements SET warehouse_id = 'bod-default' WHERE warehouse_id IS NULL",
        );
    }
    if !column_exists(conn, "inventory_movements", "balance_before") {
        exec_schema_guard(
            conn,
            "inventory_movements.balance_before",
            "ALTER TABLE inventory_movements ADD COLUMN balance_before REAL DEFAULT 0",
        );
    }
    if !column_exists(conn, "inventory_movements", "balance_after") {
        exec_schema_guard(
            conn,
            "inventory_movements.balance_after",
            "ALTER TABLE inventory_movements ADD COLUMN balance_after REAL DEFAULT 0",
        );
    }
    if !column_exists(conn, "inventory_movements", "unit_cost_cents") {
        exec_schema_guard(
            conn,
            "inventory_movements.unit_cost_cents",
            "ALTER TABLE inventory_movements ADD COLUMN unit_cost_cents INTEGER DEFAULT 0",
        );
    }
    if !column_exists(conn, "inventory_movements", "erp_movement_id") {
        exec_schema_guard(
            conn,
            "inventory_movements.erp_movement_id",
            "ALTER TABLE inventory_movements ADD COLUMN erp_movement_id TEXT",
        );
    }
    exec_schema_guard(
        conn,
        "pos_terminals.create",
        "CREATE TABLE IF NOT EXISTS pos_terminals (
            id            TEXT PRIMARY KEY,
            code          TEXT NOT NULL,
            name          TEXT NOT NULL,
            warehouse_id  TEXT,
            is_current    INTEGER NOT NULL DEFAULT 0,
            active        INTEGER NOT NULL DEFAULT 1,
            updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
        )",
    );
    if !column_exists(conn, "inventory_movements", "caja_id") {
        exec_schema_guard(
            conn,
            "inventory_movements.caja_id",
            "ALTER TABLE inventory_movements ADD COLUMN caja_id TEXT",
        );
    }
    if !column_exists(conn, "inventory_movements", "caja_code") {
        exec_schema_guard(
            conn,
            "inventory_movements.caja_code",
            "ALTER TABLE inventory_movements ADD COLUMN caja_code TEXT",
        );
    }
    if !column_exists(conn, "inventory_movements", "caja_name") {
        exec_schema_guard(
            conn,
            "inventory_movements.caja_name",
            "ALTER TABLE inventory_movements ADD COLUMN caja_name TEXT",
        );
    }

    Ok(())
}

fn apply_migration_batch(tx: &rusqlite::Transaction<'_>, version: usize, sql: &str) -> AppResult<()> {
    if let Err(err) = tx.execute_batch(sql) {
        let msg = err.to_string().to_lowercase();
        if version <= LEGACY_DUPLICATE_COLUMN_MAX_VERSION && msg.contains("duplicate column name") {
            eprintln!(
                "[db::migrations] Tolerando columna duplicada en migración heredada v{version}: {err}"
            );
        } else {
            return Err(err.into());
        }
    }
    Ok(())
}

pub fn run(conn: &mut Connection) -> AppResult<()> {
    let current: usize = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;

    for (idx, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let version = idx + 1;
        let tx = conn.transaction()?;
        apply_migration_batch(&tx, version, sql)?;
        tx.pragma_update(None, "user_version", version as i64)?;
        tx.commit()?;
    }

    ensure_critical_schema(conn)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_on_empty_db() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        run(&mut conn).unwrap();
        let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        // Idempotente: correr de nuevo no falla
        run(&mut conn).unwrap();
    }

    #[test]
    fn user_permission_audit_trigger_works_on_update() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        run(&mut conn).unwrap();

        conn.execute(
            "INSERT INTO users (erp_user_id, username, email, full_name, pin_hash, role, permissions, active)
             VALUES ('erp_u1', 'cajero1', 'cajero1@test.com', 'Cajero Uno', 'hash1', 'cashier', '[\"ventas:crear\"]', 1)",
            [],
        ).unwrap();

        // Actualizar permisos simulando sync_users (ON CONFLICT DO UPDATE)
        conn.execute(
            "INSERT INTO users (erp_user_id, username, email, full_name, pin_hash, role, permissions, active)
             VALUES ('erp_u1', 'cajero1', 'cajero1@test.com', 'Cajero Uno', 'hash2', 'admin', '[\"ventas:crear\",\"inventario:ver\"]', 1)
             ON CONFLICT(erp_user_id) DO UPDATE SET
                pin_hash = COALESCE(excluded.pin_hash, users.pin_hash),
                role = excluded.role,
                permissions = excluded.permissions,
                active = 1",
            [],
        ).unwrap();

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM user_permission_audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    fn setup_db_at_v028(conn: &mut Connection) {
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        // Ejecutar solo hasta la migración 36 (estado exacto de v0.2.8)
        for (idx, sql) in MIGRATIONS.iter().take(36).enumerate() {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", (idx + 1) as i64).unwrap();
            tx.commit().unwrap();
        }
        // Insertar un producto base para registrar movimientos históricos
        conn.execute(
            "INSERT INTO products (id, sku, name, price_cents, cost_cents, stock, active)
             VALUES (1, 'SKU-TEST', 'Producto Test', 1000, 500, 10.0, 1)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn migration_0038_handles_existing_warehouse_and_missing_bodega_nombre() {
        // Caso 1: La caja ya tenía 'bod-default' Y también la bodega real sincronizada del ERP
        let mut conn = Connection::open_in_memory().unwrap();
        setup_db_at_v028(&mut conn);

        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('bodega_id', 'bod_real_1'), ('bodega_nombre', 'Bodega Norte')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO warehouses (id, code, name, is_default, active) VALUES ('bod_real_1', 'BOD-NORTE', 'Bodega Norte', 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, warehouse_id)
             VALUES (1, 'adjustment', 5.0, 'Mov legacy', 'bod-default')",
            [],
        )
        .unwrap();

        // Debe migrar 0037 y 0038 sin error de UNIQUE/FK
        run(&mut conn).unwrap();

        let moved_wh: String = conn
            .query_row(
                "SELECT warehouse_id FROM inventory_movements WHERE reference = 'Mov legacy'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(moved_wh, "bod_real_1");

        // Caso 2: La caja tenía bodega_id en settings, SIN bodega_nombre, y aún no existía la bodega real en warehouses
        let mut conn2 = Connection::open_in_memory().unwrap();
        setup_db_at_v028(&mut conn2);

        conn2
            .execute(
                "INSERT INTO settings (key, value) VALUES ('bodega_id', 'bod_real_2')",
                [],
            )
            .unwrap();
        conn2
            .execute(
                "INSERT INTO inventory_movements (product_id, kind, quantity, reference, warehouse_id)
                 VALUES (1, 'adjustment', 3.0, 'Mov legacy 2', 'bod-default')",
                [],
            )
            .unwrap();

        // Debe crear la bodega con fallback NOT NULL y reasignar sin error de FK
        run(&mut conn2).unwrap();

        let (wh_id, wh_name): (String, String) = conn2
            .query_row(
                "SELECT id, name FROM warehouses WHERE id = 'bod_real_2'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(wh_id, "bod_real_2");
        assert!(!wh_name.is_empty());

        let moved_wh2: String = conn2
            .query_row(
                "SELECT warehouse_id FROM inventory_movements WHERE reference = 'Mov legacy 2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(moved_wh2, "bod_real_2");
    }

    #[test]
    fn migration_0042_supports_new_sync_queue_entities_and_license_setting() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        run(&mut conn).unwrap();

        let permite_sync: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'permite_sync_cloud'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(permite_sync, "1");

        for etype in [
            "purchase_order",
            "purchase_order_status",
            "product_suppliers",
            "user_pin",
        ] {
            conn.execute(
                "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES (?1, 1, '{}', 'pending')",
                rusqlite::params![etype],
            )
            .unwrap();
        }

        // Debe rechazar entity_type vacío o solo espacios
        let blank_res = conn.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('   ', 1, '{}', 'pending')",
            [],
        );
        assert!(blank_res.is_err());

        // Debe permitir kind = 'purchase_receipt' en inventory_movements
        conn.execute(
            "INSERT INTO products (id, sku, name, price_cents, cost_cents, stock, active)
             VALUES (1, 'SKU-042', 'Prod 042', 1000, 500, 10.0, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, warehouse_id)
             VALUES (1, 'purchase_receipt', 5.0, 'Pedido #PED-00001', 'bod-default')",
            [],
        )
        .unwrap();
    }

    fn setup_db_at_version(conn: &mut Connection, target_version: usize) {
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        for (idx, sql) in MIGRATIONS.iter().take(target_version).enumerate() {
            let version = idx + 1;
            let tx = conn.transaction().unwrap();
            apply_migration_batch(&tx, version, sql).unwrap();
            tx.pragma_update(None, "user_version", version as i64).unwrap();
            tx.commit().unwrap();
        }
    }

    #[test]
    fn migrations_upgrade_cleanly_from_v0_v36_and_v40() {
        for start_version in [0usize, 36usize, 40usize] {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", true).unwrap();
            if start_version > 0 {
                setup_db_at_version(&mut conn, start_version);
                let v_before: i64 = conn
                    .pragma_query_value(None, "user_version", |r| r.get(0))
                    .unwrap();
                assert_eq!(v_before as usize, start_version);
            }

            run(&mut conn).unwrap();
            let v_after: i64 = conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(
                v_after as usize,
                MIGRATIONS.len(),
                "Fallo actualizando desde v{start_version}"
            );

            // Verificar elementos críticos de 0040..0042 y de ensure_critical_schema
            assert!(column_exists(&conn, "products", "wholesale_price_cents"));
            assert!(column_exists(&conn, "sales", "client_tx_id"));
            assert!(column_exists(&conn, "inventory_movements", "caja_id"));
            let permite_sync: String = conn
                .query_row(
                    "SELECT value FROM settings WHERE key = 'permite_sync_cloud'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(permite_sync, "1");

            // Idempotente tras llegar a HEAD
            run(&mut conn).unwrap();
        }
    }

    #[test]
    fn duplicate_column_tolerance_is_restricted_to_legacy_versions_only() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute("CREATE TABLE t_dup (id INTEGER PRIMARY KEY, col_a TEXT)", [])
            .unwrap();

        let dup_sql = "ALTER TABLE t_dup ADD COLUMN col_a TEXT;";

        // v40 (<= LEGACY_DUPLICATE_COLUMN_MAX_VERSION): tolera duplicate column name
        {
            let tx = conn.transaction().unwrap();
            apply_migration_batch(&tx, 40, dup_sql).expect("v40 debe tolerar duplicate column");
            tx.commit().unwrap();
        }

        // v41 (0042+): estricto, debe fallar ante duplicate column name
        {
            let tx = conn.transaction().unwrap();
            let res = apply_migration_batch(&tx, 41, dup_sql);
            assert!(
                res.is_err(),
                "0042+ (version > 40) no debe tolerar duplicate column name"
            );
        }
    }

    #[test]
    fn migration_0046_adds_method_columns_and_normalizes_customer_payments_to_utc() {
        let mut conn = Connection::open_in_memory().unwrap();
        let v_before_0046 = 44usize;
        setup_db_at_version(&mut conn, v_before_0046);

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active)
             VALUES (1, 'cajero1', 'Cajero', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (1, 'Cliente 0046', '900111222', 1000000, 500000, 1)",
            [],
        )
        .unwrap();

        let raw_local = "2026-11-30 10:30:00";
        conn.execute(
            "INSERT INTO customer_payments (folio, customer_id, user_id, payment_method_id, amount_cents, previous_balance_cents, new_balance_cents, created_at)
             VALUES ('REC-TEST-0001', 1, 1, 'pm_cash', 100000, 500000, 400000, ?1)",
            [raw_local],
        )
        .unwrap();

        let expected_utc: String = conn
            .query_row("SELECT datetime(?1, 'utc')", [raw_local], |r| r.get(0))
            .unwrap();

        run(&mut conn).unwrap();

        assert!(column_exists(&conn, "customer_payments", "method_name"));
        assert!(column_exists(&conn, "customer_payments", "method_type"));

        let (migrated_created_at, method_id, method_name, method_type): (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT created_at, payment_method_id, method_name, method_type FROM customer_payments WHERE folio = 'REC-TEST-0001'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();

        assert_eq!(migrated_created_at, expected_utc);
        assert_eq!(method_id.as_deref(), Some("pm_cash"));
        assert!(method_name.is_none());
        assert!(method_type.is_none());
    }

    #[test]
    fn migration_0047_creates_cash_movements_table() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        run(&mut conn).unwrap();

        assert!(column_exists(&conn, "cash_movements", "client_tx_id"));
        assert!(column_exists(&conn, "cash_movements", "cashier_name"));
        assert!(column_exists(&conn, "cash_movements", "status"));
        assert!(column_exists(&conn, "cash_movements", "voided_by_name"));
    }

    #[test]
    fn migration_0048_adds_payment_methods_open_drawer() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();

        // Ejecutar hasta justo antes de 0048 e insertar medios de prueba antes de 0048
        let before_0048 = MIGRATIONS
            .iter()
            .position(|sql| sql.contains("open_drawer"))
            .expect("Debe existir migración 0048 open_drawer");
        for (idx, sql) in MIGRATIONS.iter().take(before_0048).enumerate() {
            let tx = conn.transaction().unwrap();
            let version = idx + 1;
            apply_migration_batch(&tx, version, sql).unwrap();
            tx.pragma_update(None, "user_version", version as i64).unwrap();
            tx.commit().unwrap();
        }

        conn.execute(
            "INSERT INTO payment_methods (id, code, erp_code, name, type, active, terminal_enabled)
             VALUES ('pm-cash', 'EFECTIVO', 'EFECTIVO', 'Efectivo', 'EFECTIVO', 1, 1),
                    ('pm-nequi', 'NEQUI', 'NEQUI', 'Nequi', 'DIGITAL', 1, 1)",
            [],
        )
        .unwrap();

        run(&mut conn).unwrap();

        assert!(column_exists(&conn, "payment_methods", "open_drawer"));
        assert!(column_exists(&conn, "sale_items", "tax_fixed_cents"));
        assert!(column_exists(&conn, "sale_return_items", "tax_fixed_cents"));
        let cash_open: i64 = conn
            .query_row("SELECT open_drawer FROM payment_methods WHERE id = 'pm-cash'", [], |r| r.get(0))
            .unwrap();
        let nequi_open: i64 = conn
            .query_row("SELECT open_drawer FROM payment_methods WHERE id = 'pm-nequi'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cash_open, 1);
        assert_eq!(nequi_open, 0);
    }
}
