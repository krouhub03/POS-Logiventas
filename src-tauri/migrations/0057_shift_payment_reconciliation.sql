ALTER TABLE cash_sessions
ADD COLUMN payment_reconciliation_json TEXT NOT NULL DEFAULT '[]';
