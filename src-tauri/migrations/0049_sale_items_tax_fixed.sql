-- 0049: Persistir impuesto nominal fijo (Impoconsumo / bolsas / ICUI) en líneas de venta y devolución
-- para separar IVA porcentual vs impuesto fijo en contabilidad ERP y reportes fiscales.
ALTER TABLE sale_items ADD COLUMN tax_fixed_cents INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sale_return_items ADD COLUMN tax_fixed_cents INTEGER NOT NULL DEFAULT 0;
