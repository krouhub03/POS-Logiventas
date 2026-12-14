-- 0054: Bandera needs_erp_upload en categories para sincronización bidireccional inmediata POS <-> ERP
ALTER TABLE categories ADD COLUMN needs_erp_upload INTEGER NOT NULL DEFAULT 0;
UPDATE categories SET needs_erp_upload = 1 WHERE active = 1 AND erp_id IS NULL;
