-- =============================================================
-- Migración 0046: Corrección de zona horaria UTC y metadata de
-- medio de pago en abonos de cartera (`customer_payments`)
-- =============================================================

-- 1. Preservar nombre y tipo real del medio de pago en el recibo local
ALTER TABLE customer_payments ADD COLUMN method_name TEXT;
ALTER TABLE customer_payments ADD COLUMN method_type TEXT;

-- 2. Normalizar registros históricos guardados con datetime('now', 'localtime') (migración 0019)
--    a UTC estándar para evitar doble desplazamiento (-5h) en UI y en sincronización ERP.
UPDATE customer_payments
SET created_at = datetime(created_at, 'utc')
WHERE created_at IS NOT NULL
  AND created_at NOT LIKE '%T%'
  AND created_at NOT LIKE '%Z%'
  AND datetime(created_at, 'utc') IS NOT NULL;
