-- Entradas y salidas manuales de efectivo en caja (Inmutable / Auditable por operador)
CREATE TABLE IF NOT EXISTS cash_movements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_tx_id TEXT NOT NULL UNIQUE,
    folio TEXT NOT NULL UNIQUE,
    cash_session_id INTEGER NOT NULL REFERENCES cash_sessions(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    erp_user_id TEXT,
    cashier_name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('IN', 'OUT')),
    category TEXT NOT NULL CHECK(category IN ('REFUERZO_BASE', 'OTRO_INGRESO', 'SANGRIA', 'GASTO_MENOR', 'PAGO_PROVEEDOR')),
    amount_cents INTEGER NOT NULL CHECK(amount_cents > 0),
    reason TEXT NOT NULL,
    third_party TEXT,
    reference TEXT,
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK(status IN ('ACTIVE', 'VOIDED')),
    voided_by_user_id INTEGER REFERENCES users(id),
    voided_by_name TEXT,
    voided_reason TEXT,
    voided_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    synced INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_cash_movements_session
    ON cash_movements(cash_session_id, status, created_at);

CREATE INDEX IF NOT EXISTS idx_cash_movements_synced
    ON cash_movements(synced);
