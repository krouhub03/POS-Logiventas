-- Migración 0051: Control de idempotencia en abonos de clientes mediante client_tx_id único
ALTER TABLE customer_payments ADD COLUMN client_tx_id TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_customer_payments_client_tx_id
    ON customer_payments(client_tx_id)
    WHERE client_tx_id IS NOT NULL;
