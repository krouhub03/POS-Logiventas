-- Migración 0040: Proveedores y Pedidos a Proveedores (Proyección en Unidades Netas POS <-> ERP)
CREATE TABLE IF NOT EXISTS suppliers (
    id TEXT PRIMARY KEY,
    nit TEXT NOT NULL DEFAULT '',
    name TEXT NOT NULL,
    phone TEXT,
    cellphone TEXT,
    whatsapp TEXT,
    email TEXT,
    contact TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS purchase_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    erp_id TEXT,
    folio TEXT NOT NULL UNIQUE,
    supplier_id TEXT,
    supplier_name TEXT NOT NULL,
    warehouse_id TEXT,
    warehouse_name TEXT,
    status TEXT NOT NULL DEFAULT 'ENVIADO',
    history_days INTEGER NOT NULL DEFAULT 30,
    coverage_days INTEGER NOT NULL DEFAULT 14,
    buffer_pct INTEGER NOT NULL DEFAULT 10,
    total_units REAL NOT NULL DEFAULT 0,
    total_estimated_cents INTEGER NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    received_at TEXT,
    synced INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS purchase_order_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id INTEGER NOT NULL REFERENCES purchase_orders(id) ON DELETE CASCADE,
    product_id INTEGER,
    erp_product_id TEXT,
    sku TEXT NOT NULL,
    name TEXT NOT NULL,
    stock_at_order REAL NOT NULL DEFAULT 0,
    daily_sales REAL NOT NULL DEFAULT 0,
    suggested_units REAL NOT NULL DEFAULT 0,
    ordered_units REAL NOT NULL DEFAULT 0,
    received_units REAL NOT NULL DEFAULT 0,
    unit_cost_cents INTEGER NOT NULL DEFAULT 0,
    subtotal_cents INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_purchase_orders_status ON purchase_orders(status);
CREATE INDEX IF NOT EXISTS idx_purchase_orders_created ON purchase_orders(created_at);
CREATE INDEX IF NOT EXISTS idx_purchase_order_items_order ON purchase_order_items(order_id);
