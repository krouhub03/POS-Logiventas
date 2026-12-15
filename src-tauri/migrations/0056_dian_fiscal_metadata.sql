-- Fase 1 DIAN (Software Propio — Res. 000227/2025, Anexo Técnico FEV 1.9 + DE-POS 1.0)
-- Almacenamiento local Offline-First de metadatos fiscales, resoluciones DIAN y trazabilidad de ventas.

CREATE TABLE IF NOT EXISTS dian_resolutions (
    id TEXT PRIMARY KEY,
    tipo_documento TEXT NOT NULL,
    numero_resolucion TEXT NOT NULL,
    prefijo TEXT NOT NULL,
    fecha_inicio_vigencia TEXT NOT NULL,
    fecha_fin_vigencia TEXT NOT NULL,
    rango_desde INTEGER NOT NULL,
    rango_hasta INTEGER NOT NULL,
    consecutivo_actual INTEGER NOT NULL DEFAULT 0,
    activa INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

ALTER TABLE products ADD COLUMN tratamiento_iva TEXT NOT NULL DEFAULT 'EXCLUIDO';
ALTER TABLE products ADD COLUMN codigo_tributo_dian TEXT NOT NULL DEFAULT '01';
ALTER TABLE products ADD COLUMN unidad_medida_dian TEXT NOT NULL DEFAULT '94';

ALTER TABLE customers ADD COLUMN tipo_documento_dian TEXT NOT NULL DEFAULT '13';
ALTER TABLE customers ADD COLUMN dv TEXT;
ALTER TABLE customers ADD COLUMN tipo_persona TEXT NOT NULL DEFAULT '2';
ALTER TABLE customers ADD COLUMN codigo_municipio_dane TEXT;

ALTER TABLE sales ADD COLUMN dian_doc_type TEXT NOT NULL DEFAULT 'DE_POS';
ALTER TABLE sales ADD COLUMN dian_status TEXT NOT NULL DEFAULT 'PENDING';
ALTER TABLE sales ADD COLUMN cufe_or_cude TEXT;
ALTER TABLE sales ADD COLUMN qr_url TEXT;
ALTER TABLE sales ADD COLUMN dian_validated_at TEXT;
ALTER TABLE sales ADD COLUMN is_contingency INTEGER NOT NULL DEFAULT 0;
