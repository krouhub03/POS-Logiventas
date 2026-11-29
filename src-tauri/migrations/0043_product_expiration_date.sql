-- Fecha de caducidad propia por producto (YYYY-MM-DD) para tope anti-vencimiento en proyección de pedidos
ALTER TABLE products ADD COLUMN expiration_date TEXT;
