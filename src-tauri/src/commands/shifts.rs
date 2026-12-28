use rusqlite::{params, Connection};
use serde_json::json;
use std::time::Duration;
use tauri::State;

use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, ErpClient};
use crate::error::{AppError, AppResult};
use crate::models::shift::{
    CashMovementDto, CashShift, CloseShiftInput, CreateCashMovementInput, OpenShiftInput,
    ShiftCashierSummary, ShiftPaymentBreakdown, ShiftPaymentReconciliation, ShiftSummary, ShiftZReport,
    TodayShiftOpenContext, VoidCashMovementInput,
};

pub fn internal_get_active_shift(conn: &rusqlite::Connection) -> AppResult<Option<CashShift>> {
    let mut stmt = conn.prepare(
        "SELECT cs.id, cs.folio, cs.user_id, u.full_name,
                COALESCE(datetime(cs.opened_at, 'localtime'), cs.opened_at),
                CASE WHEN cs.closed_at IS NOT NULL THEN COALESCE(datetime(cs.closed_at, 'localtime'), cs.closed_at) ELSE NULL END,
                cs.opening_cents, cs.closing_cents, cs.expected_cents, cs.declared_cents,
                cs.difference_cents, cs.notes, cs.status, cs.erp_turno_id
         FROM cash_sessions cs
         LEFT JOIN users u ON u.id = cs.user_id
         WHERE cs.status = 'open'
         ORDER BY cs.opened_at DESC
         LIMIT 1",
    )?;

    let shift = stmt
        .query_row([], |r| {
            Ok(CashShift {
                id: r.get(0)?,
                folio: r.get(1)?,
                user_id: r.get(2)?,
                user_name: r.get(3)?,
                opened_at: r.get(4)?,
                closed_at: r.get(5)?,
                opening_cents: r.get(6)?,
                closing_cents: r.get(7)?,
                expected_cents: r.get(8)?,
                declared_cents: r.get(9)?,
                difference_cents: r.get(10)?,
                notes: r.get(11)?,
                status: r.get(12)?,
                erp_turno_id: r.get(13)?,
            })
        })
        .ok();

    Ok(shift)
}

#[tauri::command]
pub fn get_active_shift(db: State<'_, Db>) -> AppResult<Option<CashShift>> {
    let conn = db.conn()?;
    internal_get_active_shift(&conn)
}

pub fn open_shift_in_conn(
    conn: &Connection,
    user_id: i64,
    input: &OpenShiftInput,
) -> AppResult<CashShift> {
    if input.opening_cents < 0 {
        return Err(AppError::Validation(
            "La base inicial no puede ser negativa".into(),
        ));
    }

    let existe_abierto: i64 = conn.query_row(
        "SELECT COUNT(*) FROM cash_sessions WHERE status = 'open'",
        [],
        |r| r.get(0),
    )?;
    if existe_abierto > 0 {
        return Err(AppError::Validation(
            "Ya existe un turno de caja abierto en esta terminal".into(),
        ));
    }

    let caja_codigo = get_setting(conn, "caja_codigo").unwrap_or_else(|| "CAJA-01".into());
    let today: String = conn.query_row(
        "SELECT strftime('%Y%m%d', 'now', 'localtime')",
        [],
        |r| r.get(0),
    )?;

    let count_today: i64 = conn.query_row(
        "SELECT COUNT(*) FROM cash_sessions WHERE date(opened_at, 'localtime') >= date('now', 'localtime')",
        [],
        |r| r.get(0),
    )?;

    let folio = format!("T-{}-{}-{:02}", caja_codigo, today, count_today + 1);

    conn.execute(
        "INSERT INTO cash_sessions (folio, user_id, opening_cents, notes, status, opened_at)
         VALUES (?1, ?2, ?3, ?4, 'open', datetime('now'))",
        params![folio, user_id, input.opening_cents, input.notes],
    )?;

    let shift_id = conn.last_insert_rowid();

    let opened_at: String = conn.query_row(
        "SELECT opened_at FROM cash_sessions WHERE id = ?1",
        params![shift_id],
        |r| r.get(0),
    )?;

    let user_name: Option<String> = conn
        .query_row(
            "SELECT full_name FROM users WHERE id = ?1",
            params![user_id],
            |r| r.get(0),
        )
        .ok();

    Ok(CashShift {
        id: shift_id,
        folio,
        user_id,
        user_name,
        opened_at,
        closed_at: None,
        opening_cents: input.opening_cents,
        closing_cents: None,
        expected_cents: None,
        declared_cents: None,
        difference_cents: None,
        notes: input.notes.clone(),
        status: "open".into(),
        erp_turno_id: None,
    })
}

#[tauri::command]
pub async fn open_shift(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    user_id: i64,
    input: OpenShiftInput,
) -> AppResult<CashShift> {
    let (mut shift, cfg, erp_user_id) = {
        let conn = db.conn()?;
        crate::security::check_offline_ttl_for_new_shift(&conn, crate::security::now_unix_secs())
            .map_err(AppError::Auth)?;
        let created = open_shift_in_conn(&conn, user_id, &input)?;
        let cfg = resolve_erp_config(&conn);
        let erp_uid: Option<String> = conn
            .query_row(
                "SELECT erp_user_id FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        (created, cfg, erp_uid)
    };

    // Intentar sincronizar con el ERP (M2M) si hay red y token
    if cfg.has_token() {
        if let Some(ref uid) = erp_user_id {
            let api_url = cfg.endpoint("/api/pos/v1/sync/turno");
            let body = json!({
                "folioTurno": shift.folio,
                "baseInicial": (input.opening_cents as f64) / 100.0,
                "erpUserId": uid,
                "fechaApertura": shift.opened_at,
            });

            if let Ok(res) = erp_client
                .client()
                .post(&api_url)
                .timeout(Duration::from_secs(5))
                .header("Authorization", format!("Bearer {}", cfg.token))
                .json(&body)
                .send()
                .await
            {
                if res.status().is_success() {
                    if let Ok(conn) = db.conn() {
                        crate::security::record_erp_contact(&conn);
                    }
                    if let Ok(json_res) = res.json::<serde_json::Value>().await {
                        match crate::commands::sync::extract_matching_erp_turno_id(&shift.folio, &json_res) {
                            Ok(Some(tid)) => {
                                shift.erp_turno_id = Some(tid.clone());
                                let conn = db.conn()?;
                                let _ = conn.execute(
                                    "UPDATE cash_sessions SET erp_turno_id = ?1 WHERE id = ?2",
                                    params![tid, shift.id],
                                );
                                crate::commands::sync::clear_shift_folio_conflict(&shift.folio);
                            }
                            Err(erp_folio) => {
                                let wait_secs = crate::commands::sync::record_shift_folio_conflict(&shift.folio);
                                eprintln!(
                                    "[shifts] Conflicto de folio al abrir turno: local='{}', erp='{}'. No se guarda erp_turno_id (backoff {}s).",
                                    shift.folio, erp_folio, wait_secs
                                );
                            }
                            Ok(None) => {}
                        }
                    }
                }
            }
        }
    }

    Ok(shift)
}

#[tauri::command]
pub fn get_shift_summary(db: State<'_, Db>) -> AppResult<ShiftSummary> {
    let conn = db.conn()?;
    get_shift_summary_in_conn(&conn)
}

pub fn get_today_shift_open_context_in_conn(conn: &Connection) -> AppResult<TodayShiftOpenContext> {
    let closed_shifts_today_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM cash_sessions
             WHERE status = 'closed'
               AND date(COALESCE(closed_at, opened_at), 'localtime') = date('now', 'localtime')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let last_closed: Option<(String, Option<i64>, i64)> = conn
        .query_row(
            "SELECT folio, declared_cents, opening_cents
             FROM cash_sessions
             WHERE status = 'closed'
               AND date(COALESCE(closed_at, opened_at), 'localtime') = date('now', 'localtime')
             ORDER BY COALESCE(closed_at, opened_at) DESC, id DESC
             LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    Ok(TodayShiftOpenContext {
        closed_shifts_today_count,
        last_closed_folio: last_closed.as_ref().map(|x| x.0.clone()),
        last_closed_declared_cents: last_closed.as_ref().and_then(|x| x.1),
        last_closed_opening_cents: last_closed.map(|x| x.2),
    })
}

#[tauri::command]
pub fn get_today_shift_open_context(db: State<'_, Db>) -> AppResult<TodayShiftOpenContext> {
    let conn = db.read_conn()?;
    get_today_shift_open_context_in_conn(&conn)
}

pub fn get_shift_summary_in_conn(conn: &Connection) -> AppResult<ShiftSummary> {
    let shift = internal_get_active_shift(conn)?
        .ok_or_else(|| AppError::Validation("No hay un turno de caja abierto actualmente".into()))?;
    get_shift_summary_for_shift(conn, &shift)
}

pub fn get_shift_summary_for_shift(conn: &Connection, shift: &CashShift) -> AppResult<ShiftSummary> {
    // 1. Totales de cabecera de ventas desacoplados del JOIN de pagos para evitar duplicación en pagos mixtos
    let (sales_count, total_sales_cents, total_tax_cents): (i64, i64, i64) = conn.query_row(
        "SELECT 
            COUNT(s.id) as sales_count,
            COALESCE(SUM(s.total_cents), 0) as total_sales_cents,
            COALESCE(SUM(s.tax_cents), 0) as total_tax_cents
         FROM sales s
         WHERE s.cash_session_id = ?1 AND s.status = 'completed'",
        params![shift.id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;

    // 2. Agregación exacta de pagos por categoría normalizada (separando CREDITO de otros/digitales)
    let (cash_sales_cents, card_sales_cents, transfer_sales_cents, credit_sales_cents, other_sales_cents): (i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT 
            COALESCE(SUM(CASE 
                WHEN LOWER(p.method) IN ('cash', 'efectivo') OR UPPER(COALESCE(pm.type, '')) = 'EFECTIVO'
                THEN p.amount_cents ELSE 0 END), 0) as cash_cents,
            COALESCE(SUM(CASE 
                WHEN LOWER(p.method) IN ('card', 'tarjeta') OR UPPER(COALESCE(pm.type, '')) = 'TARJETA'
                THEN p.amount_cents ELSE 0 END), 0) as card_cents,
            COALESCE(SUM(CASE 
                WHEN LOWER(p.method) IN ('transfer', 'transferencia', 'banco') OR UPPER(COALESCE(pm.type, '')) IN ('TRANSFERENCIA', 'BANCO')
                THEN p.amount_cents ELSE 0 END), 0) as transfer_cents,
            COALESCE(SUM(CASE 
                WHEN LOWER(p.method) IN ('credit', 'credito', 'fiado') OR UPPER(COALESCE(pm.type, '')) = 'CREDITO'
                THEN p.amount_cents ELSE 0 END), 0) as credit_cents,
            COALESCE(SUM(CASE 
                WHEN NOT (
                    LOWER(p.method) IN ('cash', 'efectivo', 'card', 'tarjeta', 'transfer', 'transferencia', 'banco', 'credit', 'credito', 'fiado')
                    OR UPPER(COALESCE(pm.type, '')) IN ('EFECTIVO', 'TARJETA', 'TRANSFERENCIA', 'BANCO', 'CREDITO')
                )
                THEN p.amount_cents ELSE 0 END), 0) as other_cents
         FROM payments p
         JOIN sales s ON s.id = p.sale_id
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE s.cash_session_id = ?1 AND s.status = 'completed'",
        params![shift.id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;

    let (customer_payments_cash_cents, customer_payments_other_cents): (i64, i64) = conn.query_row(
        "SELECT 
            COALESCE(SUM(CASE 
                WHEN UPPER(COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), ''), '')) = 'EFECTIVO'
                     OR (
                         COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), '')) IS NULL
                         AND (
                             LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%cash%'
                             OR LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%efectivo%'
                             OR (cp.payment_method_id IS NULL AND cp.method_name IS NULL)
                         )
                     )
                THEN cp.amount_cents 
                ELSE 0 
            END), 0) as cp_cash_cents,
            COALESCE(SUM(CASE 
                WHEN NOT (
                    UPPER(COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), ''), '')) = 'EFECTIVO'
                    OR (
                        COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), '')) IS NULL
                        AND (
                            LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%cash%'
                            OR LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%efectivo%'
                            OR (cp.payment_method_id IS NULL AND cp.method_name IS NULL)
                        )
                    )
                )
                THEN cp.amount_cents 
                ELSE 0 
            END), 0) as cp_other_cents
         FROM customer_payments cp
         LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id
         WHERE cp.session_id = ?1",
        params![shift.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).unwrap_or((0, 0));

    let (cash_returns_cents, returns_count): (i64, i64) = conn.query_row(
        "SELECT 
            COALESCE(SUM(CASE WHEN refund_method = 'cash' THEN total_cents ELSE 0 END), 0),
            COUNT(id)
         FROM sale_returns
         WHERE cash_session_id = ?1",
        params![shift.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).unwrap_or((0, 0));

    let (cash_in_cents, cash_out_cents, cash_in_count, cash_out_count, voided_movements_count): (
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = conn
        .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN status = 'ACTIVE' AND kind = 'IN' THEN amount_cents ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'ACTIVE' AND kind = 'OUT' THEN amount_cents ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'ACTIVE' AND kind = 'IN' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'ACTIVE' AND kind = 'OUT' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'VOIDED' THEN 1 ELSE 0 END), 0)
             FROM cash_movements
             WHERE cash_session_id = ?1",
            params![shift.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap_or((0, 0, 0, 0, 0));

    let expected_cash_cents = shift.opening_cents
        + cash_sales_cents
        + customer_payments_cash_cents
        + cash_in_cents
        - cash_returns_cents
        - cash_out_cents;

    // Obtener desglose dinámico de todos los medios de pago configurados y con operaciones
    let mut breakdown_map: std::collections::HashMap<String, ShiftPaymentBreakdown> = std::collections::HashMap::new();

    // 1. Obtener todas las ventas agrupadas por medio de pago en este turno
    let mut p_stmt = conn.prepare(
        "SELECT 
            COALESCE(pm.code, p.method, 'other') as p_method,
            COALESCE(pm.name, CASE 
                WHEN LOWER(p.method) IN ('cash', 'efectivo') THEN 'Efectivo M/N'
                WHEN LOWER(p.method) IN ('credit', 'credito', 'fiado') THEN 'Crédito / Fiado'
                WHEN LOWER(p.method) IN ('card', 'tarjeta') THEN 'Tarjeta Débito / Crédito'
                WHEN LOWER(p.method) IN ('transfer', 'transferencia') THEN 'Transferencia'
                ELSE p.method
            END) as p_name,
            COALESCE(pm.type, CASE 
                WHEN LOWER(p.method) IN ('cash', 'efectivo') THEN 'EFECTIVO'
                WHEN LOWER(p.method) IN ('credit', 'credito', 'fiado') THEN 'CREDITO'
                WHEN LOWER(p.method) IN ('card', 'tarjeta') THEN 'TARJETA'
                WHEN LOWER(p.method) IN ('transfer', 'transferencia') THEN 'TRANSFERENCIA'
                ELSE 'OTRO'
            END) as p_type,
            COALESCE(SUM(p.amount_cents), 0) as total_cents,
            COUNT(p.id) as count_tx
         FROM payments p
         JOIN sales s ON s.id = p.sale_id
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE s.cash_session_id = ?1 AND s.status = 'completed'
         GROUP BY p_method, p_name, p_type",
    )?;

    let rows = p_stmt.query_map(params![shift.id], |r| {
        Ok(ShiftPaymentBreakdown {
            code: r.get(0)?,
            name: r.get(1)?,
            payment_type: r.get(2)?,
            amount_cents: r.get(3)?,
            tx_count: r.get(4)?,
        })
    })?;

    for r in rows {
        if let Ok(item) = r {
            breakdown_map.insert(item.code.to_lowercase(), item);
        }
    }

    let mut cp_stmt = conn.prepare(
        "SELECT
            COALESCE(pm.code, cp.payment_method_id, cp.method_name, 'other') as p_method,
            COALESCE(pm.name, cp.method_name, cp.payment_method_id, 'Otro medio') as p_name,
            COALESCE(NULLIF(pm.type, ''), NULLIF(cp.method_type, ''), 'OTRO') as p_type,
            COALESCE(SUM(cp.amount_cents), 0) as total_cents,
            COUNT(cp.id) as count_tx
         FROM customer_payments cp
         LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id
         WHERE cp.session_id = ?1
         GROUP BY p_method, p_name, p_type",
    )?;
    let customer_payment_rows = cp_stmt.query_map(params![shift.id], |r| {
        Ok(ShiftPaymentBreakdown {
            code: r.get(0)?,
            name: r.get(1)?,
            payment_type: r.get(2)?,
            amount_cents: r.get(3)?,
            tx_count: r.get(4)?,
        })
    })?;
    for row in customer_payment_rows {
        let item = row?;
        let key = item.code.to_lowercase();
        if let Some(existing) = breakdown_map.get_mut(&key) {
            existing.amount_cents += item.amount_cents;
            existing.tx_count += item.tx_count;
        } else {
            breakdown_map.insert(key, item);
        }
    }

    // 2. Cargar medios de pago configurados en el negocio (activos y habilitados para esta terminal)
    let mut pm_stmt = conn.prepare(
        "SELECT code, name, type FROM payment_methods WHERE active = 1 AND terminal_enabled = 1",
    )?;
    let pm_rows = pm_stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;

    for r in pm_rows {
        if let Ok((code, name, p_type)) = r {
            let key = code.to_lowercase();
            breakdown_map.entry(key.clone()).or_insert_with(|| ShiftPaymentBreakdown {
                code,
                name,
                payment_type: p_type,
                amount_cents: 0,
                tx_count: 0,
            });
        }
    }

    let mut payment_breakdown: Vec<ShiftPaymentBreakdown> = breakdown_map.into_values().collect();
    // Ordenar: primero los que tienen dinero facturado > 0 (mayor a menor), luego alfabéticamente
    payment_breakdown.sort_by(|a, b| {
        b.amount_cents.cmp(&a.amount_cents).then_with(|| a.name.cmp(&b.name))
    });

    // Desglose de cajeros que realizaron ventas en este turno
    let cashier_sales: Vec<ShiftCashierSummary> = {
        let mut c_stmt = conn.prepare(
            "SELECT
                s.user_id,
                COALESCE(NULLIF(TRIM(u.full_name), ''), 'Cajero') as cashier_name,
                COUNT(s.id) as sales_count,
                COALESCE(SUM(s.total_cents), 0) as total_sales_cents
             FROM sales s
             LEFT JOIN users u ON u.id = s.user_id
             WHERE s.cash_session_id = ?1 AND s.status = 'completed'
             GROUP BY s.user_id, cashier_name
             ORDER BY total_sales_cents DESC, sales_count DESC, cashier_name ASC",
        )?;
        let iter = c_stmt.query_map(params![shift.id], |r| {
            Ok(ShiftCashierSummary {
                user_id: r.get(0)?,
                user_name: r.get(1)?,
                sales_count: r.get(2)?,
                total_sales_cents: r.get(3)?,
            })
        })?;
        iter.filter_map(|r| r.ok()).collect()
    };

    let manual_drawer_opens: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM drawer_open_events WHERE session_id = ?1",
            params![shift.id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    Ok(ShiftSummary {
        shift_id: shift.id,
        folio: shift.folio.clone(),
        opened_at: shift.opened_at.clone(),
        user_name: shift.user_name.clone().unwrap_or_else(|| "Cajero".into()),
        opening_cents: shift.opening_cents,
        sales_count,
        total_sales_cents,
        cash_sales_cents,
        card_sales_cents,
        transfer_sales_cents,
        credit_sales_cents,
        other_sales_cents,
        customer_payments_cash_cents,
        customer_payments_other_cents,
        cash_returns_cents,
        returns_count,
        cash_in_cents,
        cash_out_cents,
        cash_in_count,
        cash_out_count,
        voided_movements_count,
        manual_drawer_opens,
        total_tax_cents,
        expected_cash_cents,
        payment_breakdown,
        cashier_sales,
    })
}

pub fn build_shift_z_report(conn: &Connection, shift_id: i64) -> AppResult<ShiftZReport> {
    let shift = conn.query_row(
        "SELECT cs.id, cs.folio, cs.user_id, u.full_name,
                COALESCE(datetime(cs.opened_at, 'localtime'), cs.opened_at),
                CASE WHEN cs.closed_at IS NOT NULL THEN COALESCE(datetime(cs.closed_at, 'localtime'), cs.closed_at) ELSE NULL END,
                cs.opening_cents, cs.closing_cents, cs.expected_cents, cs.declared_cents,
                cs.difference_cents, cs.notes, cs.status, cs.erp_turno_id
         FROM cash_sessions cs
         LEFT JOIN users u ON u.id = cs.user_id
         WHERE cs.id = ?1",
        params![shift_id],
        |r| {
            Ok(CashShift {
                id: r.get(0)?,
                folio: r.get(1)?,
                user_id: r.get(2)?,
                user_name: r.get(3)?,
                opened_at: r.get(4)?,
                closed_at: r.get(5)?,
                opening_cents: r.get(6)?,
                closing_cents: r.get(7)?,
                expected_cents: r.get(8)?,
                declared_cents: r.get(9)?,
                difference_cents: r.get(10)?,
                notes: r.get(11)?,
                status: r.get(12)?,
                erp_turno_id: r.get(13)?,
            })
        },
    ).map_err(|_| AppError::Validation(format!("Turno de caja #{shift_id} no encontrado")))?;

    let summary = get_shift_summary_for_shift(conn, &shift)?;
    let movements = list_shift_cash_movements_in_conn(conn, shift.id)?;
    let payment_reconciliation_json: String = conn.query_row(
        "SELECT payment_reconciliation_json FROM cash_sessions WHERE id = ?1",
        params![shift.id],
        |r| r.get(0),
    )?;
    let payment_reconciliation = serde_json::from_str(&payment_reconciliation_json).map_err(|error| {
        AppError::Validation(format!(
            "No se pudo leer la conciliación de medios del cierre: {error}"
        ))
    })?;
    Ok(ShiftZReport {
        shift,
        summary,
        movements,
        payment_reconciliation,
    })
}

fn is_reconcilable_payment_method(method: &ShiftPaymentBreakdown) -> bool {
    let payment_type = method.payment_type.trim().to_uppercase();
    let code = method.code.trim().to_lowercase();
    !matches!(payment_type.as_str(), "EFECTIVO" | "CREDITO")
        && !matches!(code.as_str(), "cash" | "efectivo" | "credit" | "credito" | "fiado")
}

pub fn close_shift_in_conn(
    conn: &mut Connection,
    input: &CloseShiftInput,
) -> AppResult<CashShift> {
    if input.declared_cents < 0 {
        return Err(AppError::Validation(
            "El efectivo declarado no puede ser negativo".into(),
        ));
    }

    let active = internal_get_active_shift(conn)?
        .ok_or_else(|| AppError::Validation("No hay un turno de caja abierto para cerrar".into()))?;

    let summary = get_shift_summary_for_shift(conn, &active)?;
    let mut reconciled_codes = std::collections::HashSet::new();
    let mut payment_reconciliation = Vec::new();
    for payment in &input.payment_reconciliation {
        let code = payment.code.trim();
        let key = code.to_lowercase();
        if code.is_empty() || code.len() > 80 {
            return Err(AppError::Validation(
                "El código del medio de pago es inválido".into(),
            ));
        }
        if !reconciled_codes.insert(key) {
            return Err(AppError::Validation(format!(
                "El medio de pago {code} está repetido en la conciliación"
            )));
        }
        if payment.declared_cents < 0 {
            return Err(AppError::Validation(format!(
                "El valor declarado para {code} no puede ser negativo"
            )));
        }
        let method = summary
            .payment_breakdown
            .iter()
            .find(|method| method.code.trim().eq_ignore_ascii_case(code))
            .ok_or_else(|| {
                AppError::Validation(format!(
                    "El medio de pago {code} no pertenece al resumen del turno"
                ))
            })?;
        if !is_reconcilable_payment_method(method) {
            return Err(AppError::Validation(format!(
                "El medio de pago {code} no requiere conciliación física"
            )));
        }
        let notes = payment
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if notes.as_ref().map_or(false, |value| value.len() > 250) {
            return Err(AppError::Validation(format!(
                "La observación para {code} supera los 250 caracteres"
            )));
        }
        let difference_cents = payment.declared_cents - method.amount_cents;
        if difference_cents != 0 && notes.is_none() {
            return Err(AppError::Validation(format!(
                "Justifica la diferencia reportada para {code}"
            )));
        }
        payment_reconciliation.push(ShiftPaymentReconciliation {
            code: method.code.clone(),
            name: method.name.clone(),
            payment_type: method.payment_type.clone(),
            expected_cents: method.amount_cents,
            declared_cents: payment.declared_cents,
            difference_cents,
            notes,
        });
    }
    for method in &summary.payment_breakdown {
        if is_reconcilable_payment_method(method)
            && method.amount_cents > 0
            && !reconciled_codes.contains(&method.code.trim().to_lowercase())
        {
            return Err(AppError::Validation(format!(
                "Debes declarar el valor verificado para {}",
                method.name
            )));
        }
    }

    let shift_id = active.id;
    let folio = active.folio;
    let user_id = active.user_id;
    let user_name = active.user_name;
    let opened_at = active.opened_at;
    let opened_at_utc: String = conn
        .query_row(
            "SELECT opened_at FROM cash_sessions WHERE id = ?1",
            params![shift_id],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| opened_at.clone());
    let opening_cents = active.opening_cents;

    let erp_user_id: Option<String> = conn
        .query_row(
            "SELECT erp_user_id FROM users WHERE id = ?1",
            params![user_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let cash_sales_cents: i64 = conn.query_row(
        "SELECT COALESCE(SUM(p.amount_cents), 0)
         FROM payments p
         JOIN sales s ON s.id = p.sale_id
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE s.cash_session_id = ?1 AND s.status = 'completed'
           AND (LOWER(p.method) IN ('cash', 'efectivo') OR UPPER(COALESCE(pm.type, '')) = 'EFECTIVO')",
        params![shift_id],
        |r| r.get(0),
    )?;

    let (
        customer_payments_cash_cents,
        customer_payments_tarjeta_cents,
        customer_payments_banco_cents,
        customer_payments_digital_cents,
    ): (i64, i64, i64, i64) = conn
        .query_row(
            "SELECT 
                COALESCE(SUM(CASE 
                    WHEN UPPER(COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), ''), '')) = 'EFECTIVO'
                         OR (
                             COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), '')) IS NULL
                             AND (
                                 LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%cash%'
                                 OR LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%efectivo%'
                                 OR (cp.payment_method_id IS NULL AND cp.method_name IS NULL)
                             )
                         )
                    THEN cp.amount_cents ELSE 0 
                END), 0),
                COALESCE(SUM(CASE 
                    WHEN UPPER(COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), ''), '')) = 'TARJETA'
                         OR (
                             COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), '')) IS NULL
                             AND (
                                 LOWER(COALESCE(pm.code, cp.method_name, '')) LIKE '%card%'
                                 OR LOWER(COALESCE(pm.code, cp.method_name, '')) LIKE '%tarjeta%'
                             )
                         )
                    THEN cp.amount_cents ELSE 0 
                END), 0),
                COALESCE(SUM(CASE 
                    WHEN UPPER(COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), ''), '')) IN ('BANCO', 'TRANSFERENCIA')
                    THEN cp.amount_cents ELSE 0 
                END), 0),
                COALESCE(SUM(CASE 
                    WHEN UPPER(COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), ''), '')) IN ('DIGITAL', 'OTRO')
                         OR (
                             COALESCE(NULLIF(TRIM(pm.type), ''), NULLIF(TRIM(cp.method_type), '')) IS NULL
                             AND NOT (
                                 LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%cash%'
                                 OR LOWER(COALESCE(pm.code, cp.method_name, cp.payment_method_id, '')) LIKE '%efectivo%'
                                 OR LOWER(COALESCE(pm.code, cp.method_name, '')) LIKE '%card%'
                                 OR LOWER(COALESCE(pm.code, cp.method_name, '')) LIKE '%tarjeta%'
                                 OR (cp.payment_method_id IS NULL AND cp.method_name IS NULL)
                             )
                         )
                    THEN cp.amount_cents ELSE 0 
                END), 0)
             FROM customer_payments cp
             LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id
             WHERE cp.session_id = ?1",
            params![shift_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or((0, 0, 0, 0));

    let cash_returns_cents: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(total_cents), 0)
             FROM sale_returns
             WHERE cash_session_id = ?1 AND refund_method = 'cash'",
            params![shift_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let expected_cents = opening_cents
        + cash_sales_cents
        + customer_payments_cash_cents
        + summary.cash_in_cents
        - cash_returns_cents
        - summary.cash_out_cents;
    let difference_cents = input.declared_cents - expected_cents;
    let payment_reconciliation_json =
        serde_json::to_string(&payment_reconciliation).map_err(|error| {
            AppError::Validation(format!(
                "No se pudo preparar la conciliación de medios del cierre: {error}"
            ))
        })?;

    let tx = conn.transaction()?;

    tx.execute(
        "UPDATE cash_sessions
         SET closed_at = datetime('now'),
             closing_cents = ?1,
             expected_cents = ?2,
             declared_cents = ?3,
             difference_cents = ?4,
             notes = COALESCE(?5, notes),
             status = 'closed',
             payment_reconciliation_json = ?6
         WHERE id = ?7",
        params![
            input.declared_cents,
            expected_cents,
            input.declared_cents,
            difference_cents,
            input.notes,
            payment_reconciliation_json,
            shift_id
        ],
    )?;

    let closed_at: String = tx.query_row(
        "SELECT closed_at FROM cash_sessions WHERE id = ?1",
        params![shift_id],
        |r| r.get(0),
    )?;

    // P4: Separar IVA e Impoconsumo (porcentual + nominal fijo) y costo histórico en el Z-Report del turno
    let (total_impoconsumo_cents, total_cost_cents): (i64, i64) = tx
        .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN COALESCE(si.impoconsumo_cents, 0) > 0 THEN si.impoconsumo_cents ELSE COALESCE(si.tax_fixed_cents, 0) END), 0),
                COALESCE(SUM(CAST(ROUND(COALESCE(si.unit_cost_cents, 0) * si.quantity) AS INTEGER)), 0)
             FROM sale_items si
             JOIN sales s ON s.id = si.sale_id
             WHERE s.cash_session_id = ?1 AND s.status = 'completed'",
            params![shift_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    let total_iva_cents = (summary.total_tax_cents - total_impoconsumo_cents).max(0);

    // Encolar en sync_queue dentro de la misma transacción ACID con fechas UTC consistentes,
    // canales de venta puros (sin abonos de cartera) y totalCredito separado
    let sync_payload = json!({
        "folioTurno": folio,
        "erpUserId": erp_user_id,
        "efectivoDeclarado": (input.declared_cents as f64) / 100.0,
        "baseInicial": (opening_cents as f64) / 100.0,
        "fechaApertura": opened_at_utc,
        "fechaCierre": closed_at,
        "observaciones": input.notes.clone().unwrap_or_default(),
        "totalVentas": (summary.total_sales_cents as f64) / 100.0,
        "cantidadVentas": summary.sales_count,
        "totalEfectivo": ((summary.cash_sales_cents + customer_payments_cash_cents) as f64) / 100.0,
        "totalBanco": ((summary.transfer_sales_cents + customer_payments_banco_cents) as f64) / 100.0,
        "totalTarjeta": ((summary.card_sales_cents + customer_payments_tarjeta_cents) as f64) / 100.0,
        "totalDigital": ((summary.other_sales_cents + customer_payments_digital_cents) as f64) / 100.0,
        "totalCredito": (summary.credit_sales_cents as f64) / 100.0,
        "ventaEfectivo": (summary.cash_sales_cents as f64) / 100.0,
        "ventaBanco": (summary.transfer_sales_cents as f64) / 100.0,
        "ventaTarjeta": (summary.card_sales_cents as f64) / 100.0,
        "ventaDigital": (summary.other_sales_cents as f64) / 100.0,
        "totalCostoInventario": (total_cost_cents as f64) / 100.0,
        "totalDevolucionesEfectivo": (cash_returns_cents as f64) / 100.0,
        "totalEntradasEfectivo": (summary.cash_in_cents as f64) / 100.0,
        "totalSalidasEfectivo": (summary.cash_out_cents as f64) / 100.0,
        "totalIva": (total_iva_cents as f64) / 100.0,
        "totalImpoconsumo": (total_impoconsumo_cents as f64) / 100.0,
        "conciliacionMedios": payment_reconciliation
    });

    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
         VALUES ('cash_session', ?1, ?2, 'pending')",
        params![shift_id, sync_payload.to_string()],
    )?;

    tx.commit()?;

    Ok(CashShift {
        id: shift_id,
        folio,
        user_id,
        user_name,
        opened_at,
        closed_at: Some(closed_at),
        opening_cents,
        closing_cents: Some(input.declared_cents),
        expected_cents: Some(expected_cents),
        declared_cents: Some(input.declared_cents),
        difference_cents: Some(difference_cents),
        notes: input.notes.clone(),
        status: "closed".into(),
        erp_turno_id: None,
    })
}

#[tauri::command]
pub async fn close_shift(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
    input: CloseShiftInput,
) -> AppResult<CashShift> {
    let (closed_shift, cfg, erp_user_id, pending_sales_or_payments, queued_payload_str) = {
        let mut conn = db.conn()?;
        let closed = close_shift_in_conn(&mut conn, &input)?;
        let cfg = resolve_erp_config(&conn);
        let erp_uid: Option<String> = conn
            .query_row(
                "SELECT erp_user_id FROM users WHERE id = ?1",
                params![closed.user_id],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        let pending_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE status = 'pending' AND entity_type IN ('sale', 'customer_payment', 'sale_return', 'cash_movement')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let payload_str: Option<String> = conn
            .query_row(
                "SELECT payload FROM sync_queue WHERE entity_type = 'cash_session' AND entity_id = ?1 ORDER BY id DESC LIMIT 1",
                params![closed.id],
                |r| r.get(0),
            )
            .ok();
        (closed, cfg, erp_uid, pending_count, payload_str)
    };

    // Si hay ventas o abonos pendientes en cola, despachar primero el outbox completo en orden
    // para que las ventas lleguen al ERP antes que el cierre Z-Report.
    if pending_sales_or_payments > 0 {
        let _ = crate::commands::sync::dispatch_outbox_internal(&db).await;
    } else if cfg.has_token() {
        if let Some(ref uid) = erp_user_id {
            let api_url = cfg.endpoint("/api/pos/v1/sync/cierre-turno");

            let mut body = queued_payload_str
                .as_deref()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                .unwrap_or_else(|| {
                    json!({
                        "folioTurno": closed_shift.folio,
                        "erpUserId": uid,
                        "efectivoDeclarado": (input.declared_cents as f64) / 100.0,
                        "baseInicial": (closed_shift.opening_cents as f64) / 100.0,
                        "fechaApertura": closed_shift.opened_at,
                        "fechaCierre": closed_shift.closed_at.clone().unwrap_or_default(),
                        "observaciones": input.notes.clone().unwrap_or_default()
                    })
                });
            body["erpUserId"] = json!(uid);

            if let Ok(res) = erp_client
                .client()
                .post(&api_url)
                .timeout(Duration::from_secs(8))
                .header("Authorization", format!("Bearer {}", cfg.token))
                .json(&body)
                .send()
                .await
            {
                if res.status().is_success() {
                    let conn = db.conn()?;
                    let _ = conn.execute(
                        "UPDATE sync_queue SET status = 'synced', synced_at = datetime('now')
                         WHERE entity_type = 'cash_session' AND entity_id = ?1",
                        params![closed_shift.id],
                    );
                }
            }
        }
    }

    // Respaldo Preventivo de Base de Datos Local (Auto-Backup SQLite)
    // Protege a la tienda/PyME ante fallas de disco o apagones tras consolidar el arqueo
    if let Ok(conn) = db.conn() {
        let backup_query = "VACUUM INTO ?1";
        let backup_name = format!("backup_turno_{}.db", closed_shift.folio.replace(['/', '\\', ':', '*'], "-"));
        let _ = conn.execute(backup_query, params![backup_name]);
    }

    Ok(closed_shift)
}

pub fn load_cash_movement_by_id(conn: &Connection, movement_id: i64) -> AppResult<CashMovementDto> {
    conn.query_row(
        "SELECT cm.id, cm.client_tx_id, cm.folio, cm.cash_session_id,
                COALESCE(cs.folio, ''), cm.user_id, cm.erp_user_id, cm.cashier_name,
                cm.kind, cm.category, cm.amount_cents, cm.reason, cm.third_party, cm.reference,
                cm.status, cm.voided_by_user_id, cm.voided_by_name, cm.voided_reason,
                CASE WHEN cm.voided_at IS NOT NULL THEN COALESCE(datetime(cm.voided_at, 'localtime'), cm.voided_at) ELSE NULL END,
                COALESCE(datetime(cm.created_at, 'localtime'), cm.created_at),
                cm.synced
         FROM cash_movements cm
         JOIN cash_sessions cs ON cs.id = cm.cash_session_id
         WHERE cm.id = ?1",
        params![movement_id],
        |r| {
            Ok(CashMovementDto {
                id: r.get(0)?,
                client_tx_id: r.get(1)?,
                folio: r.get(2)?,
                cash_session_id: r.get(3)?,
                folio_turno: r.get(4)?,
                user_id: r.get(5)?,
                erp_user_id: r.get(6)?,
                cashier_name: r.get(7)?,
                kind: r.get(8)?,
                category: r.get(9)?,
                amount_cents: r.get(10)?,
                reason: r.get(11)?,
                third_party: r.get(12)?,
                reference: r.get(13)?,
                status: r.get(14)?,
                voided_by_user_id: r.get(15)?,
                voided_by_name: r.get(16)?,
                voided_reason: r.get(17)?,
                voided_at: r.get(18)?,
                created_at: r.get(19)?,
                synced: r.get::<_, i64>(20)? != 0,
            })
        },
    )
    .map_err(|_| AppError::Validation(format!("Movimiento de caja #{movement_id} no encontrado")))
}

pub fn list_shift_cash_movements_in_conn(
    conn: &Connection,
    shift_id: i64,
) -> AppResult<Vec<CashMovementDto>> {
    let mut stmt = conn.prepare(
        "SELECT cm.id, cm.client_tx_id, cm.folio, cm.cash_session_id,
                COALESCE(cs.folio, ''), cm.user_id, cm.erp_user_id, cm.cashier_name,
                cm.kind, cm.category, cm.amount_cents, cm.reason, cm.third_party, cm.reference,
                cm.status, cm.voided_by_user_id, cm.voided_by_name, cm.voided_reason,
                CASE WHEN cm.voided_at IS NOT NULL THEN COALESCE(datetime(cm.voided_at, 'localtime'), cm.voided_at) ELSE NULL END,
                COALESCE(datetime(cm.created_at, 'localtime'), cm.created_at),
                cm.synced
         FROM cash_movements cm
         JOIN cash_sessions cs ON cs.id = cm.cash_session_id
         WHERE cm.cash_session_id = ?1
         ORDER BY cm.id DESC",
    )?;

    let rows = stmt.query_map(params![shift_id], |r| {
        Ok(CashMovementDto {
            id: r.get(0)?,
            client_tx_id: r.get(1)?,
            folio: r.get(2)?,
            cash_session_id: r.get(3)?,
            folio_turno: r.get(4)?,
            user_id: r.get(5)?,
            erp_user_id: r.get(6)?,
            cashier_name: r.get(7)?,
            kind: r.get(8)?,
            category: r.get(9)?,
            amount_cents: r.get(10)?,
            reason: r.get(11)?,
            third_party: r.get(12)?,
            reference: r.get(13)?,
            status: r.get(14)?,
            voided_by_user_id: r.get(15)?,
            voided_by_name: r.get(16)?,
            voided_reason: r.get(17)?,
            voided_at: r.get(18)?,
            created_at: r.get(19)?,
            synced: r.get::<_, i64>(20)? != 0,
        })
    })?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

#[tauri::command]
pub fn list_shift_cash_movements(
    db: State<'_, Db>,
    shift_id: Option<i64>,
) -> AppResult<Vec<CashMovementDto>> {
    let conn = db.read_conn()?;
    let target_shift_id = match shift_id {
        Some(sid) => sid,
        None => match internal_get_active_shift(&conn)? {
            Some(active) => active.id,
            None => return Ok(Vec::new()),
        },
    };
    list_shift_cash_movements_in_conn(&conn, target_shift_id)
}

fn build_cash_movement_sync_payload(conn: &Connection, movement_id: i64) -> AppResult<serde_json::Value> {
    let dto = load_cash_movement_by_id(conn, movement_id)?;
    let (shift_opened_utc, shift_opening_cents, created_utc, voided_utc): (String, i64, String, Option<String>) =
        conn.query_row(
            "SELECT cs.opened_at, cs.opening_cents, cm.created_at, cm.voided_at
             FROM cash_movements cm
             JOIN cash_sessions cs ON cs.id = cm.cash_session_id
             WHERE cm.id = ?1",
            params![movement_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;

    Ok(json!({
        "clientTxId": dto.client_tx_id,
        "folioMovimiento": dto.folio,
        "folioTurno": dto.folio_turno,
        "fechaAperturaTurno": shift_opened_utc,
        "baseInicialTurnoCents": shift_opening_cents,
        "erpUserId": dto.erp_user_id,
        "nombreCajero": dto.cashier_name,
        "tipo": if dto.kind == "IN" { "ENTRADA" } else { "SALIDA" },
        "categoria": dto.category,
        "montoCents": dto.amount_cents,
        "motivo": dto.reason,
        "terceroNombre": dto.third_party,
        "referencia": dto.reference,
        "fecha": created_utc,
        "estado": if dto.status == "VOIDED" { "ANULADO" } else { "ACTIVO" },
        "anuladoPorNombre": dto.voided_by_name,
        "motivoAnulacion": dto.voided_reason,
        "fechaAnulacion": voided_utc,
    }))
}

pub fn record_cash_movement_in_conn(
    conn: &mut Connection,
    input: CreateCashMovementInput,
) -> AppResult<CashMovementDto> {
    let kind = input.kind.trim().to_uppercase();
    if kind != "IN" && kind != "OUT" {
        return Err(AppError::Validation(
            "El tipo de movimiento debe ser IN (entrada) u OUT (salida)".into(),
        ));
    }

    let category = input.category.trim().to_uppercase();
    let valid_category = matches!(
        (kind.as_str(), category.as_str()),
        ("IN", "REFUERZO_BASE")
            | ("IN", "OTRO_INGRESO")
            | ("IN", "DEPOSITO_ENVASE")
            | ("OUT", "SANGRIA")
            | ("OUT", "GASTO_MENOR")
            | ("OUT", "PAGO_PROVEEDOR")
            | ("OUT", "DEVOLUCION_ENVASE")
    );
    if !valid_category {
        return Err(AppError::Validation(format!(
            "Categoría '{}' no válida para movimiento '{}'",
            category, kind
        )));
    }

    if input.amount_cents <= 0 {
        return Err(AppError::Validation(
            "El monto del movimiento debe ser mayor a cero".into(),
        ));
    }

    let reason = input.reason.trim().to_string();
    if reason.chars().count() < 3 {
        return Err(AppError::Validation(
            "Ingresa un motivo descriptivo (mínimo 3 caracteres)".into(),
        ));
    }

    let tx = conn.transaction()?;

    let active_shift = internal_get_active_shift(&tx)?
        .ok_or_else(|| AppError::Validation("Debes tener un turno de caja abierto para registrar entradas o salidas".into()))?;

    if kind == "OUT" && !input.allow_overdraw.unwrap_or(false) {
        let summary = get_shift_summary_for_shift(&tx, &active_shift)?;
        if input.amount_cents > summary.expected_cash_cents {
            let disp = (summary.expected_cash_cents as f64) / 100.0;
            return Err(AppError::Validation(format!(
                "SALDO_CAJA_INSUFICIENTE: El monto supera el efectivo teórico actual en caja (${disp:.2}). Verifica si digitaste un cero de más."
            )));
        }
    }

    let (cashier_name, erp_user_id): (String, Option<String>) = tx
        .query_row(
            "SELECT full_name, erp_user_id FROM users WHERE id = ?1",
            params![input.user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| AppError::Validation("Usuario cajero no encontrado".into()))?;

    let caja_code = get_setting(&tx, "caja_codigo")
        .or_else(|| get_setting(&tx, "terminal_code"))
        .unwrap_or_else(|| "POS".into())
        .to_uppercase();
    let next_seq: i64 = tx
        .query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM cash_movements", [], |r| r.get(0))
        .unwrap_or(1);
    let folio = format!("MC-{}-{:05}", caja_code, next_seq);
    let rand_hex: String = tx
        .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .unwrap_or_else(|_| format!("{next_seq}"));
    let client_tx_id = format!("cm-{}-{}", caja_code.to_lowercase(), rand_hex);

    let third_party = input
        .third_party
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let reference = input
        .reference
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    tx.execute(
        "INSERT INTO cash_movements (
            client_tx_id, folio, cash_session_id, user_id, erp_user_id, cashier_name,
            kind, category, amount_cents, reason, third_party, reference, status, synced
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'ACTIVE', 0)",
        params![
            client_tx_id,
            folio,
            active_shift.id,
            input.user_id,
            erp_user_id,
            cashier_name,
            kind,
            category,
            input.amount_cents,
            reason,
            third_party,
            reference,
        ],
    )?;

    let movement_id = tx.last_insert_rowid();
    let sync_payload = build_cash_movement_sync_payload(&tx, movement_id)?;

    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
         VALUES ('cash_movement', ?1, ?2, 'pending')",
        params![movement_id, sync_payload.to_string()],
    )?;

    let dto = load_cash_movement_by_id(&tx, movement_id)?;
    tx.commit()?;
    Ok(dto)
}

#[tauri::command]
pub async fn record_cash_movement(
    db: State<'_, Db>,
    input: CreateCashMovementInput,
) -> AppResult<CashMovementDto> {
    let dto = {
        let mut conn = db.conn()?;
        record_cash_movement_in_conn(&mut conn, input)?
    };

    let db_clone = db.inner().clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::commands::sync::dispatch_outbox_internal(&db_clone).await;
    });

    Ok(dto)
}

/// Anulación trazable e inmutable (jamás borra la fila de SQLite).
pub fn void_cash_movement_in_conn(
    conn: &mut Connection,
    input: VoidCashMovementInput,
) -> AppResult<CashMovementDto> {
    let void_reason = input.reason.trim().to_string();
    if void_reason.chars().count() < 3 {
        return Err(AppError::Validation(
            "Debes indicar el motivo de la anulación (mínimo 3 caracteres)".into(),
        ));
    }

    let tx = conn.transaction()?;

    let (session_id, current_status, session_status): (i64, String, String) = tx
        .query_row(
            "SELECT cm.cash_session_id, cm.status, cs.status
             FROM cash_movements cm
             JOIN cash_sessions cs ON cs.id = cm.cash_session_id
             WHERE cm.id = ?1",
            params![input.movement_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| AppError::Validation("El movimiento de caja no existe".into()))?;

    let _ = session_id;
    if session_status != "open" {
        return Err(AppError::Validation(
            "No se puede anular un movimiento de un turno ya cerrado".into(),
        ));
    }
    if current_status == "VOIDED" {
        return Err(AppError::Validation(
            "Este movimiento de caja ya fue anulado anteriormente".into(),
        ));
    }

    let voided_by_name: String = tx
        .query_row(
            "SELECT full_name FROM users WHERE id = ?1",
            params![input.user_id],
            |r| r.get(0),
        )
        .map_err(|_| AppError::Validation("Usuario operador no encontrado".into()))?;

    tx.execute(
        "UPDATE cash_movements
         SET status = 'VOIDED',
             voided_by_user_id = ?1,
             voided_by_name = ?2,
             voided_reason = ?3,
             voided_at = datetime('now'),
             synced = 0
         WHERE id = ?4",
        params![input.user_id, voided_by_name, void_reason, input.movement_id],
    )?;

    let sync_payload = build_cash_movement_sync_payload(&tx, input.movement_id)?;

    // Si aún había un evento pendiente en cola para este movimiento, actualizar su payload;
    // si ya había sido sincronizado, encolar un nuevo evento de actualización ANULADO.
    let updated_pending = tx.execute(
        "UPDATE sync_queue
         SET payload = ?1
         WHERE entity_type = 'cash_movement' AND entity_id = ?2 AND status = 'pending'",
        params![sync_payload.to_string(), input.movement_id],
    )?;

    if updated_pending == 0 {
        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
             VALUES ('cash_movement', ?1, ?2, 'pending')",
            params![input.movement_id, sync_payload.to_string()],
        )?;
    }

    let dto = load_cash_movement_by_id(&tx, input.movement_id)?;
    tx.commit()?;
    Ok(dto)
}

#[tauri::command]
pub async fn void_cash_movement(
    db: State<'_, Db>,
    input: VoidCashMovementInput,
) -> AppResult<CashMovementDto> {
    let dto = {
        let mut conn = db.conn()?;
        void_cash_movement_in_conn(&mut conn, input)?
    };

    let db_clone = db.inner().clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::commands::sync::dispatch_outbox_internal(&db_clone).await;
    });

    Ok(dto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::customers::{record_customer_payment_in_conn, RecordCustomerPaymentInput};
    use crate::commands::sales::{create_sale_in_conn, create_sale_return_in_conn};
    use crate::models::shift::CloseShiftPaymentInput;
    use crate::models::sale::{
        CartItemInput, CreateSaleInput, CreateSaleReturnInput, CreateSaleReturnItemInput,
        PaymentInput,
    };

    fn setup_shift_test_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Turno', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO products (id, sku, name, unit, price_cents, cost_cents, tax_rate_bp, stock, is_service, controls_stock, active)
             VALUES (1, 'PROD-01', 'Producto Turno', 'UND', 1000000, 600000, 0, 100.0, 0, 1, 1)",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn test_shift_mixed_payments_no_total_duplication() {
        let mut conn = setup_shift_test_db();

        // Abrir turno con base de $100.000 (10,000,000 centavos)
        let shift = open_shift_in_conn(
            &conn,
            1,
            &OpenShiftInput {
                opening_cents: 10000000,
                notes: Some("Apertura prueba mixta".into()),
            },
        )
        .unwrap();
        assert_eq!(shift.opening_cents, 10000000);

        // Registrar 1 venta de 2 unidades ($20.000 = 2,000,000 centavos) pagada con:
        // - $10.000 en transferencia (1,000,000 centavos)
        // - Billete de $20.000 en efectivo (2,000,000 centavos) -> devuelve $10.000 de cambio, retiene $10.000 netos
        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(1),
                    sku: Some("PROD-01".into()),
                    barcode: None,
                    description: "Producto Turno".into(),
                    quantity: 2.0,
                    unit_price_cents: 1000000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![
                    PaymentInput {
                        method: "transfer".into(),
                        amount_cents: 1000000,
                        reference: Some("NEQUI-123".into()),
                    },
                    PaymentInput {
                        method: "cash".into(),
                        amount_cents: 2000000,
                        reference: None,
                    },
                ],
                client_tx_id: None,
            },
        )
        .unwrap();

        assert_eq!(sale.total_cents, 2000000);
        assert_eq!(sale.change_cents, 1000000);

        // Consultar resumen del turno:
        // Total ventas debe ser $20.000 (2,000,000) y NUNCA $40.000 duplicado por el JOIN de los 2 pagos
        // Efectivo en ventas debe ser $10.000 netos (1,000,000) y transferencia $10.000 (1,000,000)
        // Efectivo esperado en gaveta = Base ($100.000) + Efectivo neto ($10.000) = $110.000 (11,000,000)
        let summary = get_shift_summary_in_conn(&conn).unwrap();
        assert_eq!(summary.sales_count, 1);
        assert_eq!(summary.total_sales_cents, 2000000);
        assert_eq!(summary.cash_sales_cents, 1000000);
        assert_eq!(summary.transfer_sales_cents, 1000000);
        assert_eq!(summary.expected_cash_cents, 11000000);
    }

    #[test]
    fn test_shift_full_cash_equation_with_returns_and_abonos() {
        let mut conn = setup_shift_test_db();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (1, 'Cliente Abono', '900555666', 10000000, 3000000, 0, 1)",
            [],
        )
        .unwrap();

        // 1. Abrir turno con Base Inicial = $50.000 (5,000,000 centavos)
        open_shift_in_conn(
            &conn,
            1,
            &OpenShiftInput {
                opening_cents: 5000000,
                notes: None,
            },
        )
        .unwrap();

        // 2. Venta en efectivo de 3 unidades ($30.000 = 3,000,000 centavos)
        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(1),
                    sku: None,
                    barcode: None,
                    description: "Producto Turno".into(),
                    quantity: 3.0,
                    unit_price_cents: 1000000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "efectivo".into(), // probando código 'efectivo' en español
                    amount_cents: 3000000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        // 3. Abono de cartera en efectivo por $15.000 (1,500,000 centavos)
        record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 1,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "cash".into(),
                amount_cents: 1500000,
                reference: None,
                notes: Some("Abono en efectivo".into()),
                client_tx_id: None,
            },
        )
        .unwrap();

        // 4. Devolución en efectivo de 1 unidad ($10.000 = 1,000,000 centavos)
        create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Devolución efectivo".into(),
                refund_method: "cash".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id: sale.items[0].id,
                    quantity: 1.0,
                    inventory_disposition: Some("restock".into()),
                }],
            },
        )
        .unwrap();

        // Ecuación Maestra del Cajón:
        // Base ($50.000) + Ventas Efectivo ($30.000) + Abonos Efectivo ($15.000) - Devoluciones Efectivo ($10.000) = $85.000 (8,500,000 centavos)
        let summary = get_shift_summary_in_conn(&conn).unwrap();
        assert_eq!(summary.expected_cash_cents, 8500000);

        // 5. Cerrar turno declarando exactamente $85.000 -> Diferencia = 0
        let closed = close_shift_in_conn(
            &mut conn,
            &CloseShiftInput {
                declared_cents: 8500000,
                notes: Some("Cuadre perfecto".into()),
                payment_reconciliation: vec![],
            },
        )
        .unwrap();

        assert_eq!(closed.expected_cents, Some(8500000));
        assert_eq!(closed.declared_cents, Some(8500000));
        assert_eq!(closed.difference_cents, Some(0));
        assert_eq!(closed.status, "closed");

        // Verificar que sync_payload envíe totalBanco y totalDevolucionesEfectivo por separado
        let payload_str: String = conn
            .query_row(
                "SELECT payload FROM sync_queue WHERE entity_type = 'cash_session' AND entity_id = ?1",
                params![closed.id],
                |r| r.get(0),
            )
            .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&payload_str).unwrap();
        assert_eq!(payload["totalDevolucionesEfectivo"].as_f64(), Some(10000.0));
        assert_eq!(payload["totalBanco"].as_f64(), Some(0.0));
    }

    #[test]
    fn test_shift_non_cash_abonos_do_not_inflate_expected_cash_and_route_totals() {
        let mut conn = setup_shift_test_db();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (1, 'Cliente Transferencia', '900777888', 10000000, 5000000, 0, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payment_methods (id, code, erp_code, name, type, active, terminal_enabled)
             VALUES ('pm-card', 'TARJETA_DATAFONO', 'TARJETA', 'Datáfono', 'TARJETA', 1, 1)",
            [],
        )
        .unwrap();

        open_shift_in_conn(
            &conn,
            1,
            &OpenShiftInput {
                opening_cents: 5000000, // $50.000 base
                notes: None,
            },
        )
        .unwrap();

        // Abono por transferencia SIN payment_method_id resuelto (payment_method_id IS NULL, method = 'transfer')
        record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 1,
                user_id: 1,
                payment_method_id: None,
                method: "transfer".into(),
                amount_cents: 1200000, // $12.000
                reference: Some("TRF-001".into()),
                notes: None,
                client_tx_id: None,
            },
        )
        .unwrap();

        // Abono con tarjeta vinculado a payment_method_id 'pm-card'
        record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 1,
                user_id: 1,
                payment_method_id: Some("pm-card".into()),
                method: "TARJETA_DATAFONO".into(),
                amount_cents: 800000, // $8.000
                reference: Some("AUTH-44".into()),
                notes: None,
                client_tx_id: None,
            },
        )
        .unwrap();

        let summary = get_shift_summary_in_conn(&conn).unwrap();
        // Ninguno de los abonos no-efectivo debe sumarse al cajón ni a customer_payments_cash_cents
        assert_eq!(summary.customer_payments_cash_cents, 0);
        assert_eq!(summary.expected_cash_cents, 5000000);
        assert_eq!(
            summary
                .payment_breakdown
                .iter()
                .find(|method| method.code.eq_ignore_ascii_case("transfer"))
                .map(|method| method.amount_cents),
            Some(1200000)
        );
        assert_eq!(
            summary
                .payment_breakdown
                .iter()
                .find(|method| method.code.eq_ignore_ascii_case("TARJETA_DATAFONO"))
                .map(|method| method.amount_cents),
            Some(800000)
        );

        let missing_reason = close_shift_in_conn(
            &mut conn,
            &CloseShiftInput {
                declared_cents: 5000000,
                notes: None,
                payment_reconciliation: vec![CloseShiftPaymentInput {
                    code: "transfer".into(),
                    declared_cents: 1100000,
                    notes: None,
                }],
            },
        )
        .unwrap_err();
        assert!(missing_reason.to_string().contains("Justifica"));

        let closed = close_shift_in_conn(
            &mut conn,
            &CloseShiftInput {
                declared_cents: 5000000,
                notes: None,
                payment_reconciliation: vec![
                    CloseShiftPaymentInput {
                        code: "transfer".into(),
                        declared_cents: 1200000,
                        notes: None,
                    },
                    CloseShiftPaymentInput {
                        code: "TARJETA_DATAFONO".into(),
                        declared_cents: 800000,
                        notes: None,
                    },
                ],
            },
        )
        .unwrap();

        let payload_str: String = conn
            .query_row(
                "SELECT payload FROM sync_queue WHERE entity_type = 'cash_session' AND entity_id = ?1",
                params![closed.id],
                |r| r.get(0),
            )
            .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&payload_str).unwrap();
        assert_eq!(payload["totalEfectivo"].as_f64(), Some(0.0));
        assert_eq!(payload["totalBanco"].as_f64(), Some(12000.0));
        assert_eq!(payload["totalTarjeta"].as_f64(), Some(8000.0));
        assert_eq!(payload["totalDigital"].as_f64(), Some(0.0));
        assert_eq!(payload["conciliacionMedios"].as_array().unwrap().len(), 2);
        let report = build_shift_z_report(&conn, closed.id).unwrap();
        assert_eq!(report.payment_reconciliation.len(), 2);
        assert!(report
            .payment_reconciliation
            .iter()
            .all(|payment| payment.difference_cents == 0));
    }

    #[test]
    fn test_cash_movements_audit_overdraw_guard_and_void_immutability() {
        let mut conn = setup_shift_test_db();

        // Crear un segundo cajero para validar trazabilidad independiente por operador
        conn.execute(
            "INSERT INTO users (id, username, full_name, pin_hash, role, erp_user_id)
             VALUES (2, 'laura', 'Laura Gómez', 'hash', 'cashier', 'erp-user-2')",
            [],
        )
        .unwrap();

        // Cajero 1 abre turno con base de $50.000 (5_000_000 cents)
        conn.execute(
            "INSERT INTO cash_sessions (user_id, folio, opening_cents, status)
             VALUES (1, 'T-CAJA1-MOV-01', 5000000, 'open')",
            [],
        )
        .unwrap();

        // 1. Cajero 1 registra entrada de sencillo de $20.000
        let mov_in = record_cash_movement_in_conn(
            &mut conn,
            CreateCashMovementInput {
                user_id: 1,
                kind: "IN".into(),
                category: "REFUERZO_BASE".into(),
                amount_cents: 2000000,
                reason: "Monedas y billetes de $2.000".into(),
                third_party: Some("Administración".into()),
                reference: None,
                allow_overdraw: None,
            },
        )
        .unwrap();
        assert_eq!(mov_in.user_id, 1);
        assert_eq!(mov_in.kind, "IN");

        // Efectivo esperado ahora: $50.000 + $20.000 = $70.000
        let sum_after_in = get_shift_summary_in_conn(&conn).unwrap();
        assert_eq!(sum_after_in.cash_in_cents, 2000000);
        assert_eq!(sum_after_in.expected_cash_cents, 7000000);

        // 2. Escudo anti-error de dedo: intentar retirar $150.000 cuando solo hay $70.000 debe bloquearse
        let overdraw_err = record_cash_movement_in_conn(
            &mut conn,
            CreateCashMovementInput {
                user_id: 2,
                kind: "OUT".into(),
                category: "SANGRIA".into(),
                amount_cents: 15000000,
                reason: "Sangría con cero de más".into(),
                third_party: None,
                reference: None,
                allow_overdraw: Some(false),
            },
        );
        assert!(overdraw_err.is_err());

        // 3. Cajero 2 (Laura Gómez) registra sangría real de $30.000 y un gasto menor erróneo de $5.000
        let mov_sangria = record_cash_movement_in_conn(
            &mut conn,
            CreateCashMovementInput {
                user_id: 2,
                kind: "OUT".into(),
                category: "SANGRIA".into(),
                amount_cents: 3000000,
                reason: "Retiro a caja fuerte mediodía".into(),
                third_party: Some("Supervisor Carlos".into()),
                reference: Some("VALE-01".into()),
                allow_overdraw: None,
            },
        )
        .unwrap();
        assert_eq!(mov_sangria.cashier_name, "Laura Gómez");
        assert_eq!(mov_sangria.erp_user_id.as_deref(), Some("erp-user-2"));

        let mov_error = record_cash_movement_in_conn(
            &mut conn,
            CreateCashMovementInput {
                user_id: 2,
                kind: "OUT".into(),
                category: "GASTO_MENOR".into(),
                amount_cents: 500000,
                reason: "Compra bolsa hielo duplicada".into(),
                third_party: None,
                reference: None,
                allow_overdraw: None,
            },
        )
        .unwrap();

        // Efectivo esperado antes de anular: 50k + 20k - 30k - 5k = $35.000
        assert_eq!(get_shift_summary_in_conn(&conn).unwrap().expected_cash_cents, 3500000);

        // 4. Cajero 1 anula el gasto duplicado -> registro permanece en BD como VOIDED con autor y motivo
        let voided = void_cash_movement_in_conn(
            &mut conn,
            VoidCashMovementInput {
                movement_id: mov_error.id,
                user_id: 1,
                reason: "Se registró dos veces por error".into(),
            },
        )
        .unwrap();
        assert_eq!(voided.status, "VOIDED");
        assert!(voided.voided_by_name.is_some());
        assert_eq!(
            voided.voided_reason.as_deref(),
            Some("Se registró dos veces por error")
        );

        // El efectivo esperado vuelve exactamente a $40.000 (50k + 20k - 30k) y cuenta 1 anulado
        let sum_final = get_shift_summary_in_conn(&conn).unwrap();
        assert_eq!(sum_final.cash_in_cents, 2000000);
        assert_eq!(sum_final.cash_out_cents, 3000000);
        assert_eq!(sum_final.voided_movements_count, 1);
        assert_eq!(sum_final.expected_cash_cents, 4000000);

        // Los 3 registros siguen existiendo físicamente en el historial (cero borrado silencioso)
        let history = list_shift_cash_movements_in_conn(&conn, sum_final.shift_id).unwrap();
        assert_eq!(history.len(), 3);

        // 5. Cerrar turno con $40.000 declarados -> diferencia 0 y payload incluye entradas/salidas
        let closed = close_shift_in_conn(
            &mut conn,
            &CloseShiftInput {
                declared_cents: 4000000,
                notes: Some("Cuadre perfecto con sangría".into()),
                payment_reconciliation: vec![],
            },
        )
        .unwrap();
        assert_eq!(closed.difference_cents, Some(0));

        let payload_str: String = conn
            .query_row(
                "SELECT payload FROM sync_queue WHERE entity_type = 'cash_session' AND entity_id = ?1",
                params![closed.id],
                |r| r.get(0),
            )
            .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&payload_str).unwrap();
        assert_eq!(payload["totalEntradasEfectivo"].as_f64(), Some(20000.0));
        assert_eq!(payload["totalSalidasEfectivo"].as_f64(), Some(30000.0));
    }
}
