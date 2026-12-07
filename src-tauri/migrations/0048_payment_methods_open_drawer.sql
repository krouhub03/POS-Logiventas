-- Configuración por terminal de apertura automática de cajón monedero por medio de pago.
-- Por defecto solo los medios de tipo efectivo abren el cajón; digitales, tarjetas y crédito quedan en 0.
ALTER TABLE payment_methods ADD COLUMN open_drawer INTEGER NOT NULL DEFAULT 0;

UPDATE payment_methods
SET open_drawer = 1
WHERE UPPER(COALESCE(type, '')) = 'EFECTIVO'
   OR LOWER(COALESCE(code, '')) IN ('cash', 'efectivo')
   OR LOWER(COALESCE(erp_code, '')) IN ('cash', 'efectivo');
