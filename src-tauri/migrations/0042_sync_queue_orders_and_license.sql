-- =============================================================
-- Migración 0042:
-- 1. Extender sync_queue con CHECK flexible en entity_type
--    (permite purchase_order, purchase_order_status, product_suppliers, user_pin, etc.)
-- 2. Extender inventory_movements.kind para admitir 'purchase_receipt'
-- 3. Agregar configuración permite_sync_cloud = '1'
-- =============================================================

-- 1. Recrear sync_queue con CHECK(length(trim(entity_type)) > 0)
CREATE TABLE IF NOT EXISTS sync_queue_v42 (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type TEXT    NOT NULL CHECK(length(trim(entity_type)) > 0),
    entity_id   INTEGER NOT NULL,
    payload     TEXT    NOT NULL,
    status      TEXT    NOT NULL DEFAULT 'pending' CHECK(status IN ('pending', 'in_flight', 'synced', 'failed')),
    attempts    INTEGER NOT NULL DEFAULT 0,
    last_error  TEXT,
    created_at  TEXT    NOT NULL DEFAULT (datetime('now')),
    synced_at   TEXT
);

INSERT INTO sync_queue_v42 (id, entity_type, entity_id, payload, status, attempts, last_error, created_at, synced_at)
SELECT id, entity_type, entity_id, payload, status, attempts, last_error, created_at, synced_at
FROM sync_queue;

DROP TABLE sync_queue;
ALTER TABLE sync_queue_v42 RENAME TO sync_queue;

CREATE INDEX IF NOT EXISTS idx_sync_queue_status_created ON sync_queue(status, created_at);
CREATE INDEX IF NOT EXISTS idx_sync_queue_entity ON sync_queue(entity_type, entity_id);

-- 2. Recrear inventory_movements admitiendo kind = 'purchase_receipt'
CREATE TABLE IF NOT EXISTS inventory_movements_v42 (
    id              INTEGER PRIMARY KEY,
    product_id      INTEGER NOT NULL REFERENCES products(id),
    kind            TEXT    NOT NULL CHECK (kind IN ('sale', 'purchase', 'purchase_receipt', 'adjustment', 'return')),
    quantity        REAL    NOT NULL,
    reference       TEXT,
    user_id         INTEGER REFERENCES users(id),
    created_at      TEXT    NOT NULL DEFAULT (datetime('now')),
    warehouse_id    TEXT    REFERENCES warehouses(id),
    balance_before  REAL    DEFAULT 0,
    balance_after   REAL    DEFAULT 0,
    unit_cost_cents INTEGER DEFAULT 0,
    erp_movement_id TEXT,
    caja_id         TEXT,
    caja_code       TEXT,
    caja_name       TEXT
);

INSERT INTO inventory_movements_v42 (
    id, product_id, kind, quantity, reference, user_id, created_at,
    warehouse_id, balance_before, balance_after, unit_cost_cents,
    erp_movement_id, caja_id, caja_code, caja_name
)
SELECT
    id, product_id, kind, quantity, reference, user_id, created_at,
    warehouse_id, balance_before, balance_after, unit_cost_cents,
    erp_movement_id, caja_id, caja_code, caja_name
FROM inventory_movements;

DROP TABLE inventory_movements;
ALTER TABLE inventory_movements_v42 RENAME TO inventory_movements;

CREATE INDEX IF NOT EXISTS idx_inventory_product ON inventory_movements(product_id);
CREATE INDEX IF NOT EXISTS idx_inv_mov_warehouse_created ON inventory_movements(warehouse_id, created_at);
CREATE INDEX IF NOT EXISTS idx_inv_mov_created_at ON inventory_movements(created_at);
CREATE INDEX IF NOT EXISTS idx_inv_mov_product_date ON inventory_movements(product_id, created_at);
CREATE INDEX IF NOT EXISTS idx_inv_mov_erp_id ON inventory_movements(erp_movement_id) WHERE erp_movement_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_inv_mov_caja_created ON inventory_movements(caja_id, created_at);
CREATE INDEX IF NOT EXISTS idx_inv_mov_caja_code_created ON inventory_movements(caja_code, created_at);

-- 3. Configuración local de permiso de sincronización cloud (cerrojo 402 / Plan)
INSERT OR IGNORE INTO settings (key, value) VALUES ('permite_sync_cloud', '1');
