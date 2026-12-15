-- Fase 0 (P2 / P5): Soporte de Impoconsumo porcentual (bp) y congelación de tarifas fiscales en sale_items
ALTER TABLE products ADD COLUMN impoconsumo_rate_bp INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_items ADD COLUMN tax_rate_bp INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_items ADD COLUMN impoconsumo_rate_bp INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_items ADD COLUMN impoconsumo_cents INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_return_items ADD COLUMN impoconsumo_cents INTEGER NOT NULL DEFAULT 0;
