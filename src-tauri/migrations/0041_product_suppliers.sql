-- Relación local Producto <-> Proveedor (sincronizada con el ERP)
CREATE TABLE IF NOT EXISTS product_suppliers (
    product_erp_id TEXT NOT NULL,
    supplier_erp_id TEXT NOT NULL,
    is_primary INTEGER NOT NULL DEFAULT 0,
    last_cost_cents INTEGER,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (product_erp_id, supplier_erp_id)
);

CREATE INDEX IF NOT EXISTS idx_product_suppliers_supplier
    ON product_suppliers(supplier_erp_id);
