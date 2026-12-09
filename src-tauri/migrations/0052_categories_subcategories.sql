-- Migración 0052: Soporte de Categorías y Subcategorías (2 niveles) sincronizadas con el ERP
-- Todas las categorías existentes permanecen como Categorías principales (parent_id = NULL).
ALTER TABLE categories ADD COLUMN erp_id TEXT;
ALTER TABLE categories ADD COLUMN parent_id INTEGER REFERENCES categories(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_categories_erp_id ON categories(erp_id) WHERE erp_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_categories_parent_id ON categories(parent_id);
