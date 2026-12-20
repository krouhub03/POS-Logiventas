-- Persistir el modo de precio por producto en SQLite local (Offline-First)
-- Valores válidos: 'base' (Más IVA) | 'included' (PVP con IVA incluido)
ALTER TABLE products ADD COLUMN price_mode TEXT NOT NULL DEFAULT 'included';
