-- Auditoría de aperturas manuales del cajón monedero (Shift+F8)
CREATE TABLE IF NOT EXISTS drawer_open_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER REFERENCES cash_sessions(id) ON DELETE SET NULL,
    cashier_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    cashier_name TEXT NOT NULL,
    authorized_by_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    authorized_by_name TEXT NOT NULL,
    auth_mode TEXT NOT NULL DEFAULT 'active_cashier_pin',
    reason TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_drawer_open_events_session
    ON drawer_open_events(session_id, created_at DESC);
