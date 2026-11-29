-- Vida útil / caducidad en días por producto (ej. 2, 7, 15, 30 días) para tope anti-vencimiento en pedidos
ALTER TABLE products ADD COLUMN shelf_life_days INTEGER;
