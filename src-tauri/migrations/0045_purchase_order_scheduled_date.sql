-- Fecha programada para realizar un pedido desde borrador (formato YYYY-MM-DD)
ALTER TABLE purchase_orders ADD COLUMN scheduled_order_date TEXT;

CREATE INDEX IF NOT EXISTS idx_purchase_orders_status_sched
    ON purchase_orders(status, scheduled_order_date);
