use rusqlite::{params, Connection};
use serde::Deserialize;
use tauri::State;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::sale::{
    CreateSaleInput, CreateSaleReturnInput, RemoteSalesPage, SaleItemDto, SalePaymentDto,
    SaleReceipt, SaleReturnDto, SaleReturnItemDto, SaleSummaryItem, TodaySalesSummary,
};

pub fn format_payment_method_label(method: &str, custom_name: Option<String>) -> String {
    if let Some(name) = custom_name {
        if !name.trim().is_empty() {
            return name;
        }
    }
    match method.to_lowercase().as_str() {
        "cash" | "efectivo" => "Efectivo".to_string(),
        "card" | "tarjeta" => "Tarjeta".to_string(),
        "transfer" | "transferencia" => "Transferencia".to_string(),
        "credit" | "credito" | "crédito" => "Crédito Cliente".to_string(),
        "credit_balance" => "Cruce Cartera".to_string(),
        other => other.to_uppercase(),
    }
}

pub fn build_sale_receipt(conn: &Connection, sale_id: i64) -> AppResult<SaleReceipt> {
    let sale_row = conn.query_row(
        "SELECT s.id, s.folio, s.customer_id, c.name, c.tax_id, u.full_name,
                s.subtotal_cents, s.discount_cents, s.tax_cents, s.total_cents,
                s.paid_cents, COALESCE(s.change_cents, 0),
                COALESCE(s.reprint_count, 0), s.last_reprinted_at,
                COALESCE(s.return_status, 'none'), COALESCE(s.returned_cents, 0),
                COALESCE(datetime(s.created_at, 'localtime'), s.created_at)
         FROM sales s
         LEFT JOIN customers c ON c.id = s.customer_id
         LEFT JOIN users u ON u.id = s.user_id
         WHERE s.id = ?1",
        params![sale_id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, Option<i64>>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, Option<String>>(13)?,
                r.get::<_, String>(14)?,
                r.get::<_, i64>(15)?,
                r.get::<_, String>(16)?,
            ))
        },
    )?;

    let (
        id,
        folio,
        customer_id,
        customer_name,
        customer_tax_id,
        cashier_name,
        subtotal_cents,
        discount_cents,
        tax_cents,
        total_cents,
        stored_paid_cents,
        stored_change_cents,
        reprint_count,
        last_reprinted_at,
        return_status,
        returned_cents,
        created_at,
    ) = sale_row;

    // Pagos asociados
    let mut pay_stmt = conn.prepare(
        "SELECT p.id, p.method, pm.name, p.amount_cents, p.reference
         FROM payments p
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE p.sale_id = ?1
         ORDER BY p.id ASC",
    )?;
    let payments: Vec<SalePaymentDto> = pay_stmt
        .query_map(params![id], |r| {
            let method: String = r.get(1)?;
            let pm_name: Option<String> = r.get(2)?;
            Ok(SalePaymentDto {
                id: r.get(0)?,
                method_name: format_payment_method_label(&method, pm_name),
                method,
                amount_cents: r.get(3)?,
                reference: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let sum_payments_cents: i64 = if payments.is_empty() {
        total_cents
    } else {
        payments.iter().map(|p| p.amount_cents).sum()
    };

    let (paid_cents, change_cents) = match stored_paid_cents {
        Some(pc) if pc > 0 => (pc, stored_change_cents.max(0)),
        _ => (
            sum_payments_cents,
            (sum_payments_cents - total_cents).max(0),
        ),
    };

    // Ítems de la venta
    let mut item_stmt = conn.prepare(
        "SELECT si.id, si.product_id, p.sku, p.barcode, p.unit,
                si.description, si.quantity, COALESCE(si.returned_quantity, 0.0),
                si.unit_price_cents, si.discount_cents, si.tax_cents, si.total_cents,
                COALESCE(p.is_service, 0), COALESCE(p.is_bundle, 0)
         FROM sale_items si
         LEFT JOIN products p ON p.id = si.product_id
         WHERE si.sale_id = ?1
         ORDER BY si.id ASC",
    )?;

    let items: Vec<SaleItemDto> = item_stmt
        .query_map(params![id], |r| {
            Ok(SaleItemDto {
                id: r.get(0)?,
                product_id: r.get(1)?,
                sku: r.get(2)?,
                barcode: r.get(3)?,
                unit: r.get(4)?,
                description: r.get(5)?,
                quantity: r.get(6)?,
                returned_quantity: r.get(7)?,
                unit_price_cents: r.get(8)?,
                discount_cents: r.get(9)?,
                tax_cents: r.get(10)?,
                total_cents: r.get(11)?,
                is_service: r.get::<_, i64>(12)? != 0,
                is_bundle: r.get::<_, i64>(13)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // Devoluciones asociadas a esta venta
    let mut ret_stmt = conn.prepare(
        "SELECT sr.id, sr.folio, sr.sale_id, sr.sale_folio, sr.customer_id,
                c.name, u.full_name, sr.return_type, sr.reason, sr.refund_method,
                sr.subtotal_cents, sr.discount_cents, sr.tax_cents, sr.total_cents,
                sr.notes, sr.created_at
         FROM sale_returns sr
         LEFT JOIN customers c ON c.id = sr.customer_id
         LEFT JOIN users u ON u.id = sr.user_id
         WHERE sr.sale_id = ?1
         ORDER BY sr.id DESC",
    )?;

    let return_headers = ret_stmt
        .query_map(params![id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, i64>(13)?,
                r.get::<_, Option<String>>(14)?,
                r.get::<_, String>(15)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut returns = Vec::new();
    for (
        ret_id,
        ret_folio,
        ret_sale_id,
        ret_sale_folio,
        ret_customer_id,
        ret_customer_name,
        ret_cashier_name,
        ret_type,
        ret_reason,
        ret_refund_method,
        ret_sub,
        ret_disc,
        ret_tax,
        ret_tot,
        ret_notes,
        ret_created,
    ) in return_headers
    {
        let mut r_item_stmt = conn.prepare(
            "SELECT id, sale_item_id, product_id, description, quantity,
                    unit_price_cents, discount_cents, tax_cents, total_cents, inventory_disposition
             FROM sale_return_items
             WHERE return_id = ?1
             ORDER BY id ASC",
        )?;
        let ret_items = r_item_stmt
            .query_map(params![ret_id], |r| {
                Ok(SaleReturnItemDto {
                    id: r.get(0)?,
                    sale_item_id: r.get(1)?,
                    product_id: r.get(2)?,
                    description: r.get(3)?,
                    quantity: r.get(4)?,
                    unit_price_cents: r.get(5)?,
                    discount_cents: r.get(6)?,
                    tax_cents: r.get(7)?,
                    total_cents: r.get(8)?,
                    inventory_disposition: r.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        returns.push(SaleReturnDto {
            id: ret_id,
            folio: ret_folio,
            sale_id: ret_sale_id,
            sale_folio: ret_sale_folio,
            customer_id: ret_customer_id,
            customer_name: ret_customer_name,
            cashier_name: ret_cashier_name,
            return_type: ret_type,
            reason: ret_reason,
            refund_method: ret_refund_method,
            subtotal_cents: ret_sub,
            discount_cents: ret_disc,
            tax_cents: ret_tax,
            total_cents: ret_tot,
            notes: ret_notes,
            created_at: ret_created,
            items: ret_items,
        });
    }

    let items_count = items.len();

    let (dian_doc_type, dian_status, cufe_or_cude, qr_url, dian_validated_at, is_contingency_int): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
    ) = conn
        .query_row(
            "SELECT dian_doc_type, dian_status, cufe_or_cude, qr_url, dian_validated_at, COALESCE(is_contingency, 0)
             FROM sales WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap_or((Some("DE_POS".into()), Some("PENDING".into()), None, None, None, 0));

    Ok(SaleReceipt {
        id,
        folio,
        customer_id,
        customer_name,
        customer_tax_id,
        cashier_name,
        subtotal_cents,
        discount_cents,
        tax_cents,
        total_cents,
        paid_cents,
        change_cents,
        reprint_count,
        last_reprinted_at,
        return_status,
        returned_cents,
        items_count,
        items,
        payments,
        returns,
        created_at,
        dian_doc_type,
        dian_status,
        cufe_or_cude,
        qr_url,
        dian_validated_at,
        is_contingency: is_contingency_int != 0,
    })
}

#[tauri::command]
pub fn create_sale(db: State<'_, Db>, input: CreateSaleInput) -> AppResult<SaleReceipt> {
    let mut conn = db.conn()?;
    create_sale_in_conn(&mut conn, input)
}

pub fn create_sale_in_conn(conn: &mut Connection, input: CreateSaleInput) -> AppResult<SaleReceipt> {
    if input.items.is_empty() {
        return Err(AppError::Validation("La venta debe contener al menos un producto".into()));
    }

    // 1. Obtener prefijo de caja para el folio
    let caja_codigo: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'caja_codigo'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "CAJA-01".into());

    // 2. Calcular importes con precisión en centavos conforme a AGENTS.md y Art. 454 E.T. Colombia
    let mut subtotal_cents: i64 = 0;
    let mut tax_cents: i64 = 0;
    let mut total_percent_tax_cents: i64 = 0;
    let mut total_impoconsumo_cents: i64 = 0;
    let mut total_fixed_tax_cents: i64 = 0;
    let mut discount_cents: i64 = 0;
    let mut calculated_items = Vec::new();

    for it in &input.items {
        if it.quantity <= 0.0 {
            return Err(AppError::Validation("La cantidad debe ser mayor a 0".into()));
        }
        if it.unit_price_cents < 0 {
            return Err(AppError::Validation("El precio no puede ser negativo".into()));
        }

        let item_subtotal = (it.quantity * it.unit_price_cents as f64).round() as i64;
        let item_discount = it.discount_cents.unwrap_or(0);
        if item_discount < 0 {
            return Err(AppError::Validation("El descuento no puede ser negativo".into()));
        }
        if item_discount > item_subtotal {
            return Err(AppError::Validation(format!(
                "El descuento de la línea '{}' (${:.2}) no puede superar el subtotal bruto (${:.2})",
                it.description,
                item_discount as f64 / 100.0,
                item_subtotal as f64 / 100.0
            )));
        }
        let taxable_base = (item_subtotal - item_discount).max(0);
        let tax_bp = it.tax_rate_bp.unwrap_or(0).max(0);
        let inc_bp = it.impoconsumo_rate_bp.unwrap_or(0).max(0);
        let tax_fixed = it.tax_fixed_cents.unwrap_or(0).max(0);
        // Base gravable neta (Art. 454 E.T.): descuento comercial en factura reduce la base del IVA e Impoconsumo
        let percent_tax = if tax_bp > 0 {
            (taxable_base * tax_bp + 5000) / 10000
        } else {
            0
        };
        let percent_inc = if inc_bp > 0 {
            (taxable_base * inc_bp + 5000) / 10000
        } else {
            0
        };
        let fixed_tax = (tax_fixed as f64 * it.quantity).round() as i64;
        let item_impoconsumo = percent_inc + fixed_tax;
        let item_tax = percent_tax + item_impoconsumo;
        let item_total = taxable_base + item_tax;

        subtotal_cents += item_subtotal;
        tax_cents += item_tax;
        total_percent_tax_cents += percent_tax;
        total_impoconsumo_cents += item_impoconsumo;
        total_fixed_tax_cents += fixed_tax;
        discount_cents += item_discount;

        calculated_items.push((
            it,
            item_subtotal,
            item_discount,
            percent_tax,
            fixed_tax,
            item_impoconsumo,
            item_tax,
            item_total,
            tax_bp,
            inc_bp,
        ));
    }

    let total_cents = subtotal_cents + tax_cents - discount_cents;

    // 2.5 Idempotencia estricta mediante client_tx_id (prevención de doble envío / anti-replay)
    if let Some(ref tx_id) = input.client_tx_id {
        let existing_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM sales WHERE client_tx_id = ?1",
                params![tx_id],
                |r| r.get(0),
            )
            .ok();

        if let Some(existing_id) = existing_id {
            eprintln!(
                "[create_sale] Idempotencia activada: venta existente id={} para client_tx_id={}",
                existing_id, tx_id
            );
            return build_sale_receipt(conn, existing_id);
        }
    }

    // Calcular siguiente consecutivo de folio sin colisiones tras reinstalaciones o cambios de PC:
    // usa el máximo entre los folios locales de esta caja, el piso sincronizado del ERP (multi-empresa) y el conteo local.
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))?;
    let erp_min_seq: i64 = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'erp_min_sale_seq'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0);

    let prefix_with_dash = format!("{caja_codigo}-");
    let mut local_max_seq: i64 = 0;
    {
        let mut stmt = conn.prepare("SELECT folio FROM sales WHERE folio LIKE ?1")?;
        let pattern = format!("{prefix_with_dash}%");
        let rows = stmt.query_map(params![pattern], |r| r.get::<_, String>(0))?;
        for row in rows.flatten() {
            if let Some(suffix) = row.strip_prefix(&prefix_with_dash) {
                if let Ok(n) = suffix.parse::<i64>() {
                    if n > local_max_seq {
                        local_max_seq = n;
                    }
                }
            }
        }
    }

    let mut next_seq = local_max_seq.max(erp_min_seq).max(count) + 1;
    let folio = loop {
        let candidate = format!("{}-{:06}", caja_codigo, next_seq);
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sales WHERE folio = ?1",
                params![&candidate],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            break candidate;
        }
        next_seq += 1;
    };

    // 3. Validar pagos
    if input.payments.is_empty() {
        return Err(AppError::Validation("Debe registrar al menos un medio de pago".into()));
    }
    for p in &input.payments {
        if p.amount_cents <= 0 {
            return Err(AppError::Validation(
                "Cada medio de pago debe tener un monto mayor a cero".into(),
            ));
        }
    }
    let paid_cents: i64 = input.payments.iter().map(|p| p.amount_cents).sum();
    if paid_cents < total_cents {
        return Err(AppError::Validation(format!(
            "Monto pagado insuficiente. Total: ${:.2}, Pagado: ${:.2}",
            total_cents as f64 / 100.0,
            paid_cents as f64 / 100.0
        )));
    }
    let change_cents = paid_cents - total_cents;

    // Validación estricta NIIF: el cambio solo puede originarse a partir de pagos en efectivo
    if change_cents > 0 {
        let mut cash_paid_cents: i64 = 0;
        for p in &input.payments {
            let m = p.method.to_lowercase();
            let pm_type: Option<String> = conn
                .query_row(
                    "SELECT type FROM payment_methods WHERE code = ?1 OR erp_code = ?1 LIMIT 1",
                    params![p.method],
                    |r| r.get(0),
                )
                .ok();
            let is_cash = m.contains("cash")
                || m.contains("efectivo")
                || pm_type
                    .as_deref()
                    .map(|t| t.eq_ignore_ascii_case("EFECTIVO"))
                    .unwrap_or(false);
            if is_cash {
                cash_paid_cents += p.amount_cents;
            }
        }

        if cash_paid_cents < change_cents {
            return Err(AppError::Validation(
                "El cambio (vuelto) solo puede originarse a partir de pagos en efectivo.".to_string(),
            ));
        }
    }

    // 4. Transacción atómica ACID
    let tx = conn.transaction()?;

    let (active_shift_id, active_shift_folio, active_shift_erp_id): (i64, String, Option<String>) = tx
        .query_row(
            "SELECT id, folio, erp_turno_id FROM cash_sessions WHERE status = 'open' ORDER BY opened_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| {
            AppError::Validation(
                "No hay un turno de caja abierto. Debe abrir turno antes de registrar ventas."
                    .into(),
            )
        })?;

    // Resolver llaves foráneas con fallback seguro para evitar FOREIGN KEY constraint failed
    let resolved_user_id: Option<i64> = if let Some(uid) = input.user_id {
        tx.query_row("SELECT id FROM users WHERE id = ?1 LIMIT 1", params![uid], |r| r.get(0))
            .ok()
            .or_else(|| {
                tx.query_row(
                    "SELECT u.id FROM cash_sessions cs JOIN users u ON u.id = cs.user_id WHERE cs.id = ?1 LIMIT 1",
                    params![active_shift_id],
                    |r| r.get(0),
                )
                .ok()
            })
            .or_else(|| {
                tx.query_row("SELECT id FROM users WHERE active = 1 ORDER BY id ASC LIMIT 1", [], |r| r.get(0)).ok()
            })
    } else {
        None
    };

    let resolved_customer_id: Option<i64> = input.customer_id.and_then(|cid| {
        tx.query_row("SELECT id FROM customers WHERE id = ?1 LIMIT 1", params![cid], |r| r.get(0))
            .ok()
    });

    let resolved_dian_doc_type = match input.dian_doc_type.as_deref().map(str::trim) {
        Some("FEV") => "FEV",
        _ => "DE_POS",
    };

    tx.execute(
        "INSERT INTO sales (folio, customer_id, user_id, cash_session_id, subtotal_cents, discount_cents, tax_cents, total_cents, paid_cents, change_cents, client_tx_id, status, dian_doc_type, dian_status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'completed', ?12, 'PENDING')",
        params![
            folio,
            resolved_customer_id,
            resolved_user_id,
            active_shift_id,
            subtotal_cents,
            discount_cents,
            tax_cents,
            total_cents,
            paid_cents,
            change_cents,
            input.client_tx_id,
            resolved_dian_doc_type
        ],
    )?;

    let sale_id = tx.last_insert_rowid();

    // Persistir piso de consecutivo de folio dentro de la misma transacción ACID
    tx.execute(
        "INSERT INTO settings (key, value) VALUES ('erp_min_sale_seq', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![next_seq.to_string()],
    )?;

    // Pre-validación transversal de inventario para Combos/Kits e insumos compartidos en el mismo ticket:
    let mut bundle_children_ids = std::collections::HashSet::<i64>::new();
    let mut total_physical_demand = std::collections::HashMap::<i64, f64>::new();

    for (it, _, _, _, _, _, _, _, _, _) in &calculated_items {
        if let Some(pid) = it.product_id {
            let is_bundle: i64 = tx
                .query_row("SELECT is_bundle FROM products WHERE id = ?1", params![pid], |r| r.get(0))
                .unwrap_or(0);
            if is_bundle == 1 {
                let mut comp_stmt = tx.prepare(
                    "SELECT child_product_id, quantity FROM product_components WHERE parent_product_id = ?1",
                )?;
                let comps = comp_stmt
                    .query_map(params![pid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?;
                if comps.is_empty() {
                    return Err(AppError::Validation(format!(
                        "El producto compuesto '{}' no tiene productos componentes configurados.",
                        it.description
                    )));
                }
                for (cid, cqty) in comps {
                    bundle_children_ids.insert(cid);
                    *total_physical_demand.entry(cid).or_insert(0.0) += it.quantity * cqty;
                }
            }
        }
    }

    if !bundle_children_ids.is_empty() {
        for (it, _, _, _, _, _, _, _, _, _) in &calculated_items {
            if let Some(pid) = it.product_id {
                if bundle_children_ids.contains(&pid) {
                    *total_physical_demand.entry(pid).or_insert(0.0) += it.quantity;
                }
            }
        }

        for cid in &bundle_children_ids {
            let demanded = *total_physical_demand.get(cid).unwrap_or(&0.0);
            let (child_name, child_controls_stock, child_is_service, child_stock): (String, i64, i64, f64) = tx
                .query_row(
                    "SELECT name, controls_stock, is_service, stock FROM products WHERE id = ?1",
                    params![cid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap_or_else(|_| ("Componente".to_string(), 1, 0, 0.0));

            if child_controls_stock == 1 && child_is_service == 0 && child_stock + 1e-9 < demanded {
                return Err(AppError::Validation(format!(
                    "Stock físico insuficiente para el producto '{}' (Disponible en almacén: {}, Requerido en el ticket entre productos compuestos y unidades sueltas: {}). No se permite vender productos compuestos sin existencias ni duplicar productos ya comprometidos.",
                    child_name, child_stock, demanded
                )));
            }
        }
    }

    for (it, _item_subtotal, item_discount, _percent_tax, fixed_tax, item_impoconsumo, item_tax, item_total, tax_bp, inc_bp) in &calculated_items {
        let item_discount = *item_discount;
        let fixed_tax = *fixed_tax;
        let item_impoconsumo = *item_impoconsumo;
        let item_tax = *item_tax;
        let item_total = *item_total;
        let tax_bp = *tax_bp;
        let inc_bp = *inc_bp;
        let (mut unit_cost_cents, is_bundle_item): (i64, i64) = if let Some(pid) = it.product_id {
            tx.query_row(
                "SELECT cost_cents, is_bundle FROM products WHERE id = ?1",
                params![pid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ).unwrap_or((0, 0))
        } else {
            (0, 0)
        };

        if is_bundle_item == 1 {
            if let Some(pid) = it.product_id {
                let mut cost_stmt = tx.prepare(
                    "SELECT p.cost_cents, pc.quantity \
                     FROM product_components pc \
                     JOIN products p ON p.id = pc.child_product_id \
                     WHERE pc.parent_product_id = ?1",
                )?;
                let comp_costs = cost_stmt
                    .query_map(params![pid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?;
                let calculated_bundle_cost: i64 = comp_costs
                    .iter()
                    .map(|(cc, q)| (*cc as f64 * *q).round() as i64)
                    .sum();
                if calculated_bundle_cost > 0 {
                    unit_cost_cents = calculated_bundle_cost;
                    let _ = tx.execute(
                        "UPDATE products SET cost_cents = ?1 WHERE id = ?2",
                        params![unit_cost_cents, pid],
                    );
                }
                if it.unit_price_cents < unit_cost_cents {
                    return Err(AppError::Validation(format!(
                        "El precio de venta del producto compuesto '{}' (${:.2}) nunca puede ser menor al costo total de sus productos (${:.2})",
                        it.description,
                        it.unit_price_cents as f64 / 100.0,
                        unit_cost_cents as f64 / 100.0
                    )));
                }
            }
        }

        tx.execute(
            "INSERT INTO sale_items (sale_id, product_id, description, quantity, unit_price_cents, discount_cents, tax_cents, tax_fixed_cents, total_cents, unit_cost_cents, tax_rate_bp, impoconsumo_rate_bp, impoconsumo_cents)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                sale_id,
                it.product_id,
                it.description.trim(),
                it.quantity,
                it.unit_price_cents,
                item_discount,
                item_tax,
                fixed_tax,
                item_total,
                unit_cost_cents,
                tax_bp,
                inc_bp,
                item_impoconsumo
            ],
        )?;

        if let Some(pid) = it.product_id {
            let (is_service, current_stock, is_bundle): (i64, f64, i64) = tx
                .query_row(
                    "SELECT is_service, stock, is_bundle FROM products WHERE id = ?1",
                    params![pid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap_or((0, 0.0, 0));

            let configured_wh: Option<String> = tx
                .query_row(
                    "SELECT value FROM settings WHERE key = 'default_warehouse_id'",
                    [],
                    |r| r.get(0),
                )
                .ok();
            let default_wh: Option<String> = configured_wh
                .and_then(|wid| {
                    tx.query_row("SELECT id FROM warehouses WHERE id = ?1 LIMIT 1", params![wid], |r| r.get(0))
                        .ok()
                })
                .or_else(|| {
                    tx.query_row("SELECT id FROM warehouses WHERE is_default = 1 LIMIT 1", [], |r| r.get(0))
                        .ok()
                })
                .or_else(|| {
                    tx.query_row("SELECT id FROM warehouses ORDER BY id ASC LIMIT 1", [], |r| r.get(0))
                        .ok()
                });
            let caja_id: Option<String> = tx
                .query_row("SELECT value FROM settings WHERE key = 'caja_id'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());
            let caja_code: Option<String> = tx
                .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());
            let caja_name: Option<String> = tx
                .query_row("SELECT value FROM settings WHERE key = 'caja_nombre'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());

            if is_bundle == 1 {
                let mut comp_stmt = tx.prepare(
                    "SELECT pc.child_product_id, pc.quantity, p.name, p.is_service, p.stock, p.cost_cents \
                     FROM product_components pc \
                     JOIN products p ON p.id = pc.child_product_id \
                     WHERE pc.parent_product_id = ?1",
                )?;
                let components = comp_stmt.query_map(params![pid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, f64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, f64>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })?.collect::<Result<Vec<_>, _>>()?;
                drop(comp_stmt);

                for (child_id, comp_qty, child_name, child_is_service, child_stock, child_cost) in components {
                    let total_child_qty = it.quantity * comp_qty;
                    if child_is_service == 0 {
                        if child_stock <= 0.0 || child_stock + 1e-9 < total_child_qty {
                            return Err(AppError::Validation(format!(
                                "Stock local insuficiente para el componente '{}' del producto compuesto '{}'. Disponible: {}, Solicitado: {}",
                                child_name, it.description, child_stock, total_child_qty
                            )));
                        }
                        tx.execute(
                            "UPDATE products SET stock = stock - ?1, updated_at = datetime('now') WHERE id = ?2",
                            params![total_child_qty, child_id],
                        )?;
                        let child_balance_before = child_stock;
                        let child_balance_after = child_stock - total_child_qty;
                        tx.execute(
                            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name) \
                             VALUES (?1, 'sale', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                            params![child_id, -total_child_qty, format!("{folio} (Prod. Compuesto)"), resolved_user_id, default_wh, child_balance_before, child_balance_after, child_cost, caja_id, caja_code, caja_name],
                        )?;
                    }
                }
            } else if is_service == 0 {
                if current_stock <= 0.0 || current_stock + 1e-9 < it.quantity {
                    return Err(AppError::Validation(format!(
                        "No se permite vender productos sin inventario. Stock insuficiente para '{}'. Disponible: {}, Solicitado: {}",
                        it.description, current_stock, it.quantity
                    )));
                }

                tx.execute(
                    "UPDATE products SET stock = stock - ?1, updated_at = datetime('now') WHERE id = ?2",
                    params![it.quantity, pid],
                )?;

                let balance_before = current_stock;
                let balance_after = current_stock - it.quantity;
                tx.execute(
                    "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name) \
                     VALUES (?1, 'sale', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![pid, -it.quantity, folio, resolved_user_id, default_wh, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name],
                )?;
            }
        }
    }

    // Validar y registrar pagos a crédito sobre cartera de cliente
    let mut credit_amount_cents: i64 = 0;
    for p in &input.payments {
        let m = p.method.to_lowercase();
        let is_credit_by_name = m == "credit"
            || m == "credito"
            || m.contains("crédito")
            || m.contains("credito")
            || m.contains("fiar")
            || m.contains("cartera");
        let is_credit_by_db = if !is_credit_by_name {
            tx.query_row(
                "SELECT type, erp_code FROM payment_methods WHERE code = ?1 OR erp_code = ?1 OR id = ?1 LIMIT 1",
                params![p.method],
                |r| {
                    let t: Option<String> = r.get(0)?;
                    let erp: Option<String> = r.get(1)?;
                    Ok(
                        t.as_deref().map(|s| s.eq_ignore_ascii_case("CREDITO")).unwrap_or(false)
                            || erp
                                .as_deref()
                                .map(|s| s.to_uppercase().contains("CREDITO"))
                                .unwrap_or(false),
                    )
                },
            )
            .unwrap_or(false)
        } else {
            false
        };

        if is_credit_by_name || is_credit_by_db {
            credit_amount_cents += p.amount_cents;
        }
    }

    if credit_amount_cents > 0 {
        let customer_id = input.customer_id.ok_or_else(|| {
            AppError::Validation("Para realizar una venta a crédito se debe seleccionar un cliente registrado".into())
        })?;

        let (customer_name, credit_limit, _raw_db_balance, is_blocked, is_active): (String, i64, i64, i64, i64) = tx
            .query_row(
                "SELECT name, credit_limit_cents, current_balance_cents, is_credit_blocked, COALESCE(active, 1) FROM customers WHERE id = ?1",
                params![customer_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(|_| AppError::Validation(format!("Cliente con ID {} no encontrado", customer_id)))?;

        if is_active != 1 {
            return Err(AppError::Validation(format!(
                "El cliente '{}' se encuentra inactivo y no puede realizar compras a crédito",
                customer_name
            )));
        }

        if is_blocked == 1 {
            return Err(AppError::Validation(format!(
                "El cliente '{}' se encuentra bloqueado para compras a crédito",
                customer_name
            )));
        }

        if credit_limit <= 0 {
            return Err(AppError::Validation(format!(
                "El cliente '{}' no tiene cupo de crédito autorizado ($0.00). Asígnele un cupo de crédito mayor a cero para poder fiarle.",
                customer_name
            )));
        }

        let current_balance = crate::commands::customers::reconcile_local_customer_balance(&tx, customer_id);
        let nuevo_saldo = current_balance + credit_amount_cents;
        if nuevo_saldo > credit_limit {
            let cupo_disponible = (credit_limit - current_balance).max(0);
            return Err(AppError::Validation(format!(
                "El cliente '{}' no tiene cupo suficiente. Cupo autorizado: ${:.2}, Saldo deudor: ${:.2}, Cupo disponible: ${:.2}, Solicitado a crédito: ${:.2}",
                customer_name,
                credit_limit as f64 / 100.0,
                current_balance as f64 / 100.0,
                cupo_disponible as f64 / 100.0,
                credit_amount_cents as f64 / 100.0
            )));
        }

        tx.execute(
            "UPDATE customers SET current_balance_cents = ?1 WHERE id = ?2",
            params![nuevo_saldo, customer_id],
        )?;
    }

    // Registrar pagos normalizando el efectivo neto retenido en caja (descontando change_cents)
    let mut remaining_change_to_deduct = change_cents;
    let mut normalized_payload_payments = Vec::with_capacity(input.payments.len());

    for p in &input.payments {
        let (pm_id, pm_type, cuenta_puc_id, puc_code, erp_code): (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = tx
            .query_row(
                "SELECT id, type, puc_account_id, puc_code, erp_code FROM payment_methods WHERE code = ?1 OR erp_code = ?1 LIMIT 1",
                params![p.method],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap_or((None, None, None, None, None));

        let m_lower = p.method.to_lowercase();
        let is_cash = m_lower.contains("cash")
            || m_lower.contains("efectivo")
            || pm_type
                .as_deref()
                .map(|t| t.eq_ignore_ascii_case("EFECTIVO"))
                .unwrap_or(false);

        let net_amount_cents = if is_cash && remaining_change_to_deduct > 0 {
            let deduct = remaining_change_to_deduct.min(p.amount_cents);
            remaining_change_to_deduct -= deduct;
            p.amount_cents - deduct
        } else {
            p.amount_cents
        };

        tx.execute(
            "INSERT INTO payments (sale_id, payment_method_id, method, amount_cents, reference)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sale_id, pm_id, p.method, net_amount_cents, p.reference],
        )?;

        normalized_payload_payments.push(serde_json::json!({
            "method": p.method,
            "amountCents": net_amount_cents,
            "tenderedCents": p.amount_cents,
            "reference": p.reference,
            "cuentaPucId": cuenta_puc_id,
            "pucCode": puc_code,
            "erpCode": erp_code
        }));
    }

    let created_at: String = tx.query_row(
        "SELECT created_at FROM sales WHERE id = ?1",
        params![sale_id],
        |r| r.get(0),
    )?;

    // 5. Inserción en outbox (sync_queue) dentro de la misma transacción ACID
    let payload_items: Vec<serde_json::Value> = calculated_items.iter().map(|(it, _item_subtotal, item_discount, percent_tax, fixed_tax, item_impoconsumo, item_tax, item_total, tax_bp, inc_bp)| {
        let (erp_id, sku, barcode, cost_cents): (Option<String>, Option<String>, Option<String>, i64) = if let Some(pid) = it.product_id {
            tx.query_row(
                "SELECT erp_id, sku, barcode, cost_cents FROM products WHERE id = ?1",
                params![pid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            ).unwrap_or((None, None, None, 0))
        } else {
            (None, None, None, 0)
        };

        let resolved_sku = sku.or_else(|| it.sku.clone());
        let resolved_barcode = barcode.or_else(|| it.barcode.clone());
        let candidate_id = erp_id.clone().or_else(|| it.product_id.map(|id| id.to_string()));

        serde_json::json!({
            "erpProductId": erp_id,
            "localProductId": it.product_id,
            "productId": candidate_id,
            "sku": resolved_sku,
            "barcode": resolved_barcode,
            "description": it.description,
            "quantity": it.quantity,
            "unitPriceCents": it.unit_price_cents,
            "unitCostCents": cost_cents,
            "taxRateBp": *tax_bp,
            "impoconsumoRateBp": *inc_bp,
            "discountCents": *item_discount,
            "ivaCents": *percent_tax,
            "impoconsumoCents": *item_impoconsumo,
            "taxFixedCents": *fixed_tax,
            "taxCents": *item_tax,
            "totalCents": *item_total
        })
    }).collect();

    let customer_info: Option<(String, Option<String>, Option<String>)> = if let Some(cid) = input.customer_id {
        tx.query_row(
            "SELECT name, tax_id, erp_id FROM customers WHERE id = ?1",
            params![cid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).ok()
    } else {
        None
    };

    let (customer_name, customer_tax_id, customer_erp_id) = match customer_info {
        Some((name, tax_id, erp_id)) => (Some(name), tax_id, erp_id),
        None => (None, None, None),
    };

    let cashier_info: Option<(Option<String>, String)> = if let Some(uid) = input.user_id {
        tx.query_row(
            "SELECT erp_user_id, full_name FROM users WHERE id = ?1",
            params![uid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).ok()
    } else {
        None
    };

    let (cajero_erp_id, cajero_nombre) = match cashier_info {
        Some((erp_id, name)) => (erp_id, Some(name)),
        None => (None, None),
    };

    let sale_payload = serde_json::json!({
        "id": sale_id,
        "folio": &folio,
        "folioTurno": &active_shift_folio,
        "erpTurnoId": &active_shift_erp_id,
        "userId": input.user_id,
        "erpUserId": cajero_erp_id,
        "cajeroNombre": cajero_nombre,
        "customerId": input.customer_id,
        "customerErpId": customer_erp_id,
        "customerName": customer_name,
        "customerTaxId": customer_tax_id,
        "subtotalCents": subtotal_cents,
        "discountCents": discount_cents,
        "ivaCents": total_percent_tax_cents,
        "impoconsumoCents": total_impoconsumo_cents,
        "taxFixedCents": total_fixed_tax_cents,
        "taxCents": tax_cents,
        "totalCents": total_cents,
        "paidCents": paid_cents,
        "changeCents": change_cents,
        "clientTxId": input.client_tx_id,
        "status": "completed",
        "createdAt": &created_at,
        "items": payload_items,
        "payments": normalized_payload_payments
    });

    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('sale', ?1, ?2, 'pending')",
        params![sale_id, sale_payload.to_string()],
    )?;

    tx.commit()?;

    build_sale_receipt(&conn, sale_id)
}

/// Fase 2 (Bloque 2.4): Validación previa síncrona DIAN (DE-POS o FEV) con idempotencia
/// y fallback automático a **Contingencia Tipo 03** offline (plazo legal 48 h).
pub async fn emit_sale_dian_internal(db: &Db, sale_id: i64) -> AppResult<SaleReceipt> {
    let (erp_cfg, payload_opt) = {
        let conn = db.conn()?;
        let erp_cfg = crate::erp_client::resolve_erp_config(&conn);
        let permite_cloud: bool = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'permite_sync_cloud'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map(|v| v != "0" && v.to_lowercase() != "false")
            .unwrap_or(true);

        if !permite_cloud {
            return build_sale_receipt(&conn, sale_id);
        }

        let receipt = build_sale_receipt(&conn, sale_id)?;
        let doc_type = receipt.dian_doc_type.clone().unwrap_or_else(|| "DE_POS".to_string());
        let idempotencia_clave = format!("pos-sale-{}", receipt.folio);

        let adq_json = if let Some(cid) = receipt.customer_id {
            conn.query_row(
                "SELECT name, tax_id, email, COALESCE(tipo_documento_dian, '13'), dv, COALESCE(tipo_persona, '2')
                 FROM customers WHERE id = ?1",
                params![cid],
                |r| {
                    Ok(serde_json::json!({
                        "nombreCompleto": r.get::<_, String>(0)?,
                        "numeroDocumento": r.get::<_, Option<String>>(1)?,
                        "email": r.get::<_, Option<String>>(2)?,
                        "tipoDocumentoDian": r.get::<_, String>(3)?,
                        "dv": r.get::<_, Option<String>>(4)?,
                        "tipoPersona": r.get::<_, String>(5)?,
                    }))
                },
            )
            .ok()
        } else {
            None
        };

        let mut stmt = conn.prepare(
            "SELECT COALESCE(p.sku, CAST(si.id AS TEXT)), si.description, si.quantity,
                    si.unit_price_cents, si.discount_cents, COALESCE(si.tax_rate_bp, 0),
                    COALESCE(si.impoconsumo_rate_bp, 0), COALESCE(p.tax_fixed_cents, 0),
                    COALESCE(p.tratamiento_iva, CASE WHEN COALESCE(si.tax_rate_bp, 0) > 0 THEN 'GRAVADO' ELSE 'EXCLUIDO' END),
                    COALESCE(p.unidad_medida_dian, '94')
             FROM sale_items si
             LEFT JOIN products p ON p.id = si.product_id
             WHERE si.sale_id = ?1
             ORDER BY si.id ASC",
        )?;
        let items_json: Vec<serde_json::Value> = stmt
            .query_map(params![sale_id], |r| {
                Ok(serde_json::json!({
                    "codigoItem": r.get::<_, String>(0)?,
                    "descripcion": r.get::<_, String>(1)?,
                    "cantidad": r.get::<_, f64>(2)?,
                    "precioUnitario": (r.get::<_, i64>(3)? as f64) / 100.0,
                    "descuento": (r.get::<_, i64>(4)? as f64) / 100.0,
                    "tarifaIva": (r.get::<_, i64>(5)? as f64) / 100.0,
                    "tarifaImpoconsumo": (r.get::<_, i64>(6)? as f64) / 100.0,
                    "impuestoNominalUnit": (r.get::<_, i64>(7)? as f64) / 100.0,
                    "tratamientoIva": r.get::<_, String>(8)?,
                    "unidadMedidaDian": r.get::<_, String>(9)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();

        let is_credit = receipt.payments.iter().any(|p| {
            let m = p.method.to_lowercase();
            m.contains("credit") || m.contains("credito") || m.contains("fiado")
        });

        let payload = serde_json::json!({
            "idempotenciaClave": idempotencia_clave,
            "tipoDocumento": doc_type,
            "formaPagoDian": if is_credit { "2" } else { "1" },
            "medioPagoDian": if is_credit { "ZZZ" } else { "10" },
            "adquirente": adq_json,
            "items": items_json,
        });
        (erp_cfg, Some(payload))
    };

    let Some(payload) = payload_opt else {
        let conn = db.conn()?;
        return build_sale_receipt(&conn, sale_id);
    };
    if erp_cfg.base_url.trim().is_empty() || erp_cfg.token.trim().is_empty() {
        let conn = db.conn()?;
        return build_sale_receipt(&conn, sale_id);
    }

    let url = format!("{}/api/pos/v1/facturacion/emitir", erp_cfg.base_url.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .build()
        .map_err(|e| AppError::Validation(e.to_string()))?;

    let send_res = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", erp_cfg.token))
        .json(&payload)
        .send()
        .await;

    let (status_code_opt, body_opt) = match send_res {
        Ok(resp) => {
            let code = resp.status().as_u16();
            let body = if resp.status().is_success() {
                resp.json::<serde_json::Value>().await.ok()
            } else {
                None
            };
            (Some(code), body)
        }
        Err(_) => (None, None),
    };

    let conn = db.conn()?;
    match (status_code_opt, body_opt) {
        (Some(code), Some(body)) if (200..300).contains(&code) => {
            let data = body.get("data").unwrap_or(&body);
            let cufe = data["cufeOCude"].as_str();
            let qr = data["qrUrl"].as_str();
            let estado = data["estado"].as_str().unwrap_or("ACEPTADA");
            if cufe.is_some() || qr.is_some() {
                let _ = conn.execute(
                    "UPDATE sales
                     SET dian_status = ?1, cufe_or_cude = ?2, qr_url = ?3,
                         dian_validated_at = datetime('now'), is_contingency = 0
                     WHERE id = ?4",
                    params![estado, cufe, qr, sale_id],
                );
            }
        }
        (Some(409 | 402), _) => {
            let _ = conn.execute(
                "UPDATE sales SET dian_status = 'NO_CONFIGURADA', is_contingency = 0 WHERE id = ?1",
                params![sale_id],
            );
        }
        _ => {
            let _ = conn.execute(
                "UPDATE sales
                 SET dian_status = 'CONTINGENCIA_PENDIENTE', is_contingency = 1
                 WHERE id = ?1",
                params![sale_id],
            );
        }
    }

    build_sale_receipt(&conn, sale_id)
}

#[tauri::command]
pub async fn emit_sale_dian_or_contingency(
    db: State<'_, Db>,
    sale_id: i64,
) -> AppResult<SaleReceipt> {
    emit_sale_dian_internal(&db, sale_id).await
}

/// Retransmite automáticamente ventas marcadas en `CONTINGENCIA_PENDIENTE` (plazo legal 48h DIAN).
pub async fn retry_pending_dian_contingencies(db: &Db) -> usize {
    let pending_ids: Vec<i64> = {
        let Ok(conn) = db.conn() else { return 0 };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id FROM sales
             WHERE dian_status = 'CONTINGENCIA_PENDIENTE'
               AND status = 'completed'
             ORDER BY created_at ASC
             LIMIT 10",
        ) else {
            return 0;
        };
        let Ok(rows) = stmt.query_map([], |r| r.get::<_, i64>(0)) else {
            return 0;
        };
        rows.filter_map(|r| r.ok()).collect()
    };

    let mut synced = 0usize;
    for sid in pending_ids {
        if let Ok(rec) = emit_sale_dian_internal(db, sid).await {
            if !rec.is_contingency && rec.dian_status.as_deref() != Some("CONTINGENCIA_PENDIENTE") {
                synced += 1;
            }
        }
    }
    synced
}

#[tauri::command]
pub fn get_last_sale(db: State<'_, Db>) -> AppResult<Option<SaleReceipt>> {
    let conn = db.read_conn()?;

    let last_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM sales WHERE status = 'completed' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();

    match last_id {
        Some(id) => Ok(Some(build_sale_receipt(&conn, id)?)),
        None => Ok(None),
    }
}

#[tauri::command]
pub fn get_sale_detail(db: State<'_, Db>, sale_id: i64) -> AppResult<SaleReceipt> {
    let conn = db.read_conn()?;
    build_sale_receipt(&conn, sale_id)
}


#[tauri::command]
pub fn register_sale_reprint(db: State<'_, Db>, sale_id: i64) -> AppResult<SaleReceipt> {
    let conn = db.conn()?;
    conn.execute(
        "UPDATE sales
         SET reprint_count = COALESCE(reprint_count, 0) + 1,
             last_reprinted_at = datetime('now')
         WHERE id = ?1",
        params![sale_id],
    )?;
    build_sale_receipt(&conn, sale_id)
}


#[tauri::command]
pub fn list_recent_sales(
    db: State<'_, Db>,
    query: Option<String>,
    status_filter: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<SaleSummaryItem>> {
    let conn = db.read_conn()?;
    let max_rows = limit.unwrap_or(80).clamp(1, 300);
    let q = query.unwrap_or_default().trim().to_lowercase();
    let status_f = status_filter.unwrap_or_else(|| "all".into()).to_lowercase();

    let mut stmt = conn.prepare(
        "SELECT s.id, s.folio, s.customer_id, c.name, c.tax_id, u.full_name,
                s.subtotal_cents, s.discount_cents, s.tax_cents, s.total_cents,
                COALESCE(s.reprint_count, 0), COALESCE(s.return_status, 'none'),
                COALESCE(s.returned_cents, 0), COALESCE(datetime(s.created_at, 'localtime'), s.created_at),
                (SELECT COUNT(*) FROM sale_items si WHERE si.sale_id = s.id) as items_count,
                COALESCE(s.paid_cents, (SELECT SUM(p.amount_cents) FROM payments p WHERE p.sale_id = s.id), s.total_cents) as paid_cents,
                COALESCE((SELECT GROUP_CONCAT(DISTINCT p.method) FROM payments p WHERE p.sale_id = s.id), 'cash') as payment_methods_raw
         FROM sales s
         LEFT JOIN customers c ON c.id = s.customer_id
         LEFT JOIN users u ON u.id = s.user_id
         WHERE s.status = 'completed'
           AND (?1 = '' OR LOWER(s.folio) LIKE '%' || ?1 || '%'
                OR LOWER(COALESCE(c.name, '')) LIKE '%' || ?1 || '%'
                OR LOWER(COALESCE(c.tax_id, '')) LIKE '%' || ?1 || '%'
                OR EXISTS (
                    SELECT 1 FROM sale_items si
                    LEFT JOIN products pr ON pr.id = si.product_id
                    WHERE si.sale_id = s.id
                      AND (LOWER(si.description) LIKE '%' || ?1 || '%'
                           OR LOWER(COALESCE(pr.barcode, '')) LIKE '%' || ?1 || '%'
                           OR LOWER(COALESCE(pr.sku, '')) LIKE '%' || ?1 || '%')
                ))
           AND (?2 = 'all' OR COALESCE(s.return_status, 'none') = ?2)
         ORDER BY s.id DESC
         LIMIT ?3",
    )?;

    let rows = stmt.query_map(params![q, status_f, max_rows], |r| {
        let total_cents: i64 = r.get(9)?;
        let paid_cents: i64 = r.get(15)?;
        let raw_methods: String = r.get(16)?;
        let summary = raw_methods
            .split(',')
            .map(|m| format_payment_method_label(m.trim(), None))
            .collect::<Vec<_>>()
            .join(" + ");

        Ok(SaleSummaryItem {
            id: r.get(0)?,
            remote_id: None,
            folio: r.get(1)?,
            customer_id: r.get(2)?,
            customer_name: r.get(3)?,
            customer_tax_id: r.get(4)?,
            cashier_name: r.get(5)?,
            subtotal_cents: r.get(6)?,
            discount_cents: r.get(7)?,
            tax_cents: r.get(8)?,
            total_cents,
            paid_cents,
            change_cents: (paid_cents - total_cents).max(0),
            reprint_count: r.get(10)?,
            return_status: r.get(11)?,
            returned_cents: r.get(12)?,
            created_at: r.get(13)?,
            items_count: r.get(14)?,
            payment_summary: summary,
        })
    })?;

    let mut list = Vec::new();
    for row in rows {
        list.push(row?);
    }
    Ok(list)
}

pub(crate) fn ensure_cloud_history_access(
    conn: &Connection,
) -> AppResult<crate::erp_client::ErpConfig> {
    if !crate::commands::sync::is_cloud_sync_allowed(conn) {
        return Err(AppError::Validation(
            "CLOUD_REQUIRED: El historial de ventas de todas las cajas requiere un plan con acceso Cloud.".into(),
        ));
    }
    let cfg = crate::erp_client::resolve_erp_config(conn);
    if !cfg.has_token() {
        return Err(AppError::Validation(
            "UNPAIRED: Vincula esta terminal a tu cuenta Cloud para consultar ventas de otras cajas.".into(),
        ));
    }
    Ok(cfg)
}

async fn send_cloud_get_with_retry(
    db: &Db,
    erp_client: &crate::erp_client::ErpClient,
    url: &str,
    token: &str,
    query_params: &[(&str, &str)],
) -> AppResult<reqwest::Response> {
    let mut active_token = token.to_string();
    let mut resp = erp_client
        .client()
        .get(url)
        .timeout(std::time::Duration::from_secs(8))
        .header("Authorization", format!("Bearer {active_token}"))
        .query(query_params)
        .send()
        .await
        .map_err(|_| {
            AppError::Validation(
                "OFFLINE: No se pudo conectar con la nube. Verifica tu conexión a internet.".into(),
            )
        })?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        if crate::commands::auth::try_silent_reconnect(db).await {
            if let Ok(conn) = db.conn() {
                active_token = crate::erp_client::resolve_erp_config(&conn).token;
            }
            if !active_token.is_empty() {
                resp = erp_client
                    .client()
                    .get(url)
                    .timeout(std::time::Duration::from_secs(8))
                    .header("Authorization", format!("Bearer {active_token}"))
                    .query(query_params)
                    .send()
                    .await
                    .map_err(|_| {
                        AppError::Validation(
                            "OFFLINE: No se pudo conectar con la nube. Verifica tu conexión a internet.".into(),
                        )
                    })?;
            }
        }
    }

    if resp.status() == reqwest::StatusCode::PAYMENT_REQUIRED {
        crate::commands::sync::pause_cloud_sync_on_402(db);
        return Err(AppError::Validation(
            "CLOUD_REQUIRED: Tu plan actual no incluye acceso al historial de ventas en la nube.".into(),
        ));
    }

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(AppError::Auth(
            "Sesión Cloud expirada. Reconecta la terminal para consultar otras cajas.".into(),
        ));
    }

    if !resp.status().is_success() {
        return Err(AppError::Validation(format!(
            "CLOUD_ERROR: El servidor respondió con error HTTP {}.",
            resp.status().as_u16()
        )));
    }

    Ok(resp)
}

#[tauri::command]
pub async fn list_remote_sales(
    db: State<'_, Db>,
    erp_client: State<'_, crate::erp_client::ErpClient>,
    query: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
    caja_id: Option<String>,
) -> AppResult<RemoteSalesPage> {
    let cfg = {
        let conn = db.conn()?;
        ensure_cloud_history_access(&conn)?
    };

    let url = cfg.endpoint("/api/pos/v1/sync/ventas");
    let max_rows = limit.unwrap_or(30).clamp(1, 50);
    let offset_val = offset.unwrap_or(0).max(0);
    let max_rows_str = max_rows.to_string();
    let offset_str = offset_val.to_string();
    let q_str = query.unwrap_or_default();
    let caja_str = caja_id.unwrap_or_default();

    let mut query_params = vec![
        ("limit", max_rows_str.as_str()),
        ("offset", offset_str.as_str()),
    ];
    if !q_str.trim().is_empty() {
        query_params.push(("query", q_str.trim()));
    }
    if !caja_str.trim().is_empty() {
        query_params.push(("cajaId", caja_str.trim()));
    }

    let resp = send_cloud_get_with_retry(&db, &erp_client, &url, &cfg.token, &query_params).await?;

    #[derive(Deserialize)]
    struct RemoteResponse {
        data: Option<RemoteData>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RemoteData {
        ventas: Option<Vec<RemoteSaleDto>>,
        has_more: Option<bool>,
        next_offset: Option<i64>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RemoteSaleDto {
        id: Option<String>,
        folio: String,
        cashier_name: Option<String>,
        customer_name: Option<String>,
        customer_tax_id: Option<String>,
        subtotal_cents: Option<i64>,
        discount_cents: Option<i64>,
        tax_cents: Option<i64>,
        total_cents: Option<i64>,
        paid_cents: Option<i64>,
        change_cents: Option<i64>,
        items_count: Option<i64>,
        reprint_count: Option<i64>,
        return_status: Option<String>,
        returned_cents: Option<i64>,
        payment_summary: Option<String>,
        created_at: Option<String>,
    }

    let parsed: RemoteResponse = resp.json().await.map_err(|_| {
        AppError::Validation("CLOUD_ERROR: Respuesta inválida del servidor Cloud.".into())
    })?;

    let mut list = Vec::new();
    let mut has_more = false;
    let mut next_offset = None;

    if let Some(data) = parsed.data {
        has_more = data.has_more.unwrap_or(false);
        next_offset = data.next_offset;
        if let Some(ventas) = data.ventas {
            for (idx, v) in ventas.into_iter().enumerate() {
                let total_cents = v.total_cents.unwrap_or(0);
                let paid_cents = v.paid_cents.unwrap_or(total_cents);
                list.push(SaleSummaryItem {
                    id: 900_000_000 + offset_val + idx as i64,
                    remote_id: v.id,
                    folio: v.folio,
                    customer_id: None,
                    customer_name: v.customer_name,
                    customer_tax_id: v.customer_tax_id,
                    cashier_name: v.cashier_name,
                    subtotal_cents: v.subtotal_cents.unwrap_or(total_cents),
                    discount_cents: v.discount_cents.unwrap_or(0),
                    tax_cents: v.tax_cents.unwrap_or(0),
                    total_cents,
                    paid_cents,
                    change_cents: v.change_cents.unwrap_or((paid_cents - total_cents).max(0)),
                    reprint_count: v.reprint_count.unwrap_or(0),
                    return_status: v.return_status.unwrap_or_else(|| "none".into()),
                    returned_cents: v.returned_cents.unwrap_or(0),
                    created_at: v.created_at.unwrap_or_default(),
                    items_count: v.items_count.unwrap_or(1),
                    payment_summary: v.payment_summary.unwrap_or_else(|| "Efectivo".into()),
                });
            }
        }
    }

    Ok(RemoteSalesPage {
        items: list,
        has_more,
        next_offset,
    })
}

#[tauri::command]
pub async fn get_remote_sale_detail(
    db: State<'_, Db>,
    erp_client: State<'_, crate::erp_client::ErpClient>,
    remote_id: String,
) -> AppResult<SaleReceipt> {
    let trimmed_id = remote_id.trim();
    if trimmed_id.is_empty() {
        return Err(AppError::Validation("Identificador de venta remoto inválido".into()));
    }

    let cfg = {
        let conn = db.conn()?;
        ensure_cloud_history_access(&conn)?
    };

    let url = cfg.endpoint(&format!("/api/pos/v1/sync/ventas/{trimmed_id}"));
    let resp = send_cloud_get_with_retry(&db, &erp_client, &url, &cfg.token, &[]).await?;

    #[derive(Deserialize)]
    struct RemoteDetailResponse {
        data: Option<RemoteDetailData>,
    }
    #[derive(Deserialize)]
    struct RemoteDetailData {
        venta: Option<RemoteSaleDetailDto>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RemoteSaleDetailItemDto {
        description: Option<String>,
        quantity: Option<f64>,
        unit_price_cents: Option<i64>,
        discount_cents: Option<i64>,
        tax_cents: Option<i64>,
        total_cents: Option<i64>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RemoteSaleDetailPaymentDto {
        method: Option<String>,
        method_name: Option<String>,
        amount_cents: Option<i64>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RemoteSaleDetailDto {
        folio: String,
        cashier_name: Option<String>,
        customer_name: Option<String>,
        customer_tax_id: Option<String>,
        subtotal_cents: Option<i64>,
        discount_cents: Option<i64>,
        tax_cents: Option<i64>,
        total_cents: Option<i64>,
        paid_cents: Option<i64>,
        change_cents: Option<i64>,
        reprint_count: Option<i64>,
        return_status: Option<String>,
        returned_cents: Option<i64>,
        created_at: Option<String>,
        items: Option<Vec<RemoteSaleDetailItemDto>>,
        payments: Option<Vec<RemoteSaleDetailPaymentDto>>,
    }

    let parsed: RemoteDetailResponse = resp.json().await.map_err(|_| {
        AppError::Validation("CLOUD_ERROR: Respuesta inválida al obtener el detalle de la venta.".into())
    })?;

    let venta = parsed
        .data
        .and_then(|d| d.venta)
        .ok_or_else(|| AppError::Validation("Venta remota no encontrada en la nube.".into()))?;

    let total_cents = venta.total_cents.unwrap_or(0);
    let paid_cents = venta.paid_cents.unwrap_or(total_cents);

    let items: Vec<SaleItemDto> = venta
        .items
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, it)| SaleItemDto {
            id: (i + 1) as i64,
            product_id: None,
            sku: None,
            barcode: None,
            unit: None,
            description: it.description.unwrap_or_else(|| "Producto POS".into()),
            quantity: it.quantity.unwrap_or(1.0),
            returned_quantity: 0.0,
            unit_price_cents: it.unit_price_cents.unwrap_or(0),
            discount_cents: it.discount_cents.unwrap_or(0),
            tax_cents: it.tax_cents.unwrap_or(0),
            total_cents: it.total_cents.unwrap_or(0),
            is_service: false,
            is_bundle: false,
        })
        .collect();

    let payments: Vec<SalePaymentDto> = venta
        .payments
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let method = p.method.unwrap_or_else(|| "cash".into());
            let method_name = p
                .method_name
                .unwrap_or_else(|| format_payment_method_label(&method, None));
            SalePaymentDto {
                id: (i + 1) as i64,
                method,
                method_name,
                amount_cents: p.amount_cents.unwrap_or(0),
                reference: None,
            }
        })
        .collect();

    Ok(SaleReceipt {
        id: 900_000_000,
        folio: venta.folio,
        customer_id: None,
        customer_name: venta.customer_name,
        customer_tax_id: venta.customer_tax_id,
        cashier_name: venta.cashier_name,
        subtotal_cents: venta.subtotal_cents.unwrap_or(total_cents),
        discount_cents: venta.discount_cents.unwrap_or(0),
        tax_cents: venta.tax_cents.unwrap_or(0),
        total_cents,
        paid_cents,
        change_cents: venta.change_cents.unwrap_or((paid_cents - total_cents).max(0)),
        reprint_count: venta.reprint_count.unwrap_or(0),
        last_reprinted_at: None,
        return_status: venta.return_status.unwrap_or_else(|| "none".into()),
        returned_cents: venta.returned_cents.unwrap_or(0),
        items_count: items.len(),
        items,
        payments,
        returns: Vec::new(),
        created_at: venta.created_at.unwrap_or_default(),
        dian_doc_type: None,
        dian_status: None,
        cufe_or_cude: None,
        qr_url: None,
        dian_validated_at: None,
        is_contingency: false,
    })
}

#[tauri::command]
pub fn create_sale_return(
    db: State<'_, Db>,
    input: CreateSaleReturnInput,
) -> AppResult<SaleReturnDto> {
    let mut conn = db.conn()?;
    create_sale_return_in_conn(&mut conn, input)
}

pub fn create_sale_return_in_conn(
    conn: &mut Connection,
    input: CreateSaleReturnInput,
) -> AppResult<SaleReturnDto> {
    if input.items.is_empty() {
        return Err(AppError::Validation(
            "Seleccione al menos un producto y cantidad para procesar la devolución".into(),
        ));
    }
    let reason = input.reason.trim();
    if reason.is_empty() {
        return Err(AppError::Validation(
            "El motivo de la devolución es obligatorio por auditoría contable".into(),
        ));
    }

    let refund_method = match input.refund_method.trim().to_lowercase().as_str() {
        "cash" | "efectivo" => "cash",
        "credit_balance" | "cartera" | "credito" => "credit_balance",
        "transfer" | "transferencia" => "transfer",
        _ => "other",
    };

    let tx = conn.transaction()?;

    // 1. Verificar venta original
    let (sale_id, sale_folio, customer_id, sale_return_status): (i64, String, Option<i64>, String) = tx
        .query_row(
            "SELECT id, folio, customer_id, COALESCE(return_status, 'none')
             FROM sales WHERE id = ?1 AND status = 'completed'",
            params![input.sale_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| AppError::Validation("La venta original no existe o no está completada".into()))?;

    if sale_return_status == "full" {
        return Err(AppError::Validation(
            "Este ticket ya fue devuelto en su totalidad.".into(),
        ));
    }

    // 2. Verificar turno activo si el reembolso es en efectivo
    let active_shift_id: Option<i64> = tx
        .query_row(
            "SELECT id FROM cash_sessions WHERE status = 'open' ORDER BY opened_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();

    if refund_method == "cash" && active_shift_id.is_none() {
        return Err(AppError::Validation(
            "Para reembolsar efectivo desde la gaveta debe haber un turno de caja abierto.".into(),
        ));
    }

    if refund_method == "credit_balance" && customer_id.is_none() {
        return Err(AppError::Validation(
            "El cruce de cartera solo aplica para ventas con un cliente asignado.".into(),
        ));
    }

    // 3. Generar consecutivo local anti-colisión de Nota Crédito POS (P5)
    let caja_codigo: String = tx
        .query_row(
            "SELECT value FROM settings WHERE key = 'caja_codigo'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "CAJA-01".into());

    let return_count: i64 = tx.query_row("SELECT COUNT(*) FROM sale_returns", [], |r| r.get(0))?;
    let nc_prefix = format!("NC-{}-", caja_codigo);
    let local_max_nc_seq: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(CAST(SUBSTR(folio, LENGTH(?1) + 1) AS INTEGER)), 0)
             FROM sale_returns
             WHERE folio LIKE (?1 || '%')",
            params![&nc_prefix],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let erp_min_return_seq: i64 = tx
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'erp_min_return_seq'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let next_nc_seq = return_count.max(local_max_nc_seq).max(erp_min_return_seq) + 1;
    let return_folio = format!("{}{:05}", nc_prefix, next_nc_seq);

    let active_return_shift: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT folio, erp_turno_id FROM cash_sessions WHERE status = 'open' ORDER BY opened_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let (return_folio_turno, return_erp_turno_id) = match active_return_shift {
        Some((f, eid)) => (Some(f), eid),
        None => (None, None),
    };

    // 4. Validar cada línea y calcular importes exactos en centavos enteros
    let mut return_subtotal_cents: i64 = 0;
    let mut return_discount_cents: i64 = 0;
    let mut return_tax_cents: i64 = 0;
    let mut return_impoconsumo_cents: i64 = 0;
    let mut return_total_cents: i64 = 0;

    struct ValidatedReturnLine {
        sale_item_id: i64,
        product_id: Option<i64>,
        description: String,
        req_qty: f64,
        unit_price_cents: i64,
        unit_cost_cents: i64,
        line_discount_cents: i64,
        line_tax_cents: i64,
        line_tax_fixed_cents: i64,
        line_impoconsumo_cents: i64,
        line_total_cents: i64,
        tax_rate_bp: i64,
        impoconsumo_rate_bp: i64,
        disposition: String,
    }

    let mut validated_lines = Vec::new();
    let mut return_tax_fixed_cents: i64 = 0;

    for req_item in &input.items {
        if req_item.quantity <= 0.0 {
            continue;
        }

        let (
            si_id,
            product_id,
            description,
            orig_qty,
            already_returned,
            unit_price_cents,
            orig_discount_cents,
            orig_tax_cents,
            orig_tax_fixed_cents,
            orig_total_cents,
            unit_cost_cents,
            orig_tax_rate_bp,
            orig_impoconsumo_rate_bp,
            orig_impoconsumo_cents,
        ): (i64, Option<i64>, String, f64, f64, i64, i64, i64, i64, i64, i64, i64, i64, i64) = tx
            .query_row(
                "SELECT id, product_id, description, quantity, COALESCE(returned_quantity, 0.0),
                        unit_price_cents, discount_cents, tax_cents, COALESCE(tax_fixed_cents, 0), total_cents, COALESCE(unit_cost_cents, 0),
                        COALESCE(tax_rate_bp, 0), COALESCE(impoconsumo_rate_bp, 0), COALESCE(impoconsumo_cents, 0)
                 FROM sale_items
                 WHERE id = ?1 AND sale_id = ?2",
                params![req_item.sale_item_id, sale_id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                        r.get(12)?,
                        r.get(13)?,
                    ))
                },
            )
            .map_err(|_| {
                AppError::Validation(format!(
                    "La línea de venta #{} no pertenece al ticket {}",
                    req_item.sale_item_id, sale_folio
                ))
            })?;

        let available_qty = (orig_qty - already_returned).max(0.0);
        if req_item.quantity > available_qty + 1e-6 {
            return Err(AppError::Validation(format!(
                "La cantidad a devolver de '{}' ({}) supera la cantidad disponible para devolución ({}).",
                description, req_item.quantity, available_qty
            )));
        }

        let orig_effective_impoconsumo = if orig_impoconsumo_cents > 0 {
            orig_impoconsumo_cents
        } else {
            orig_tax_fixed_cents
        };
        let is_full_line = (req_item.quantity - orig_qty).abs() < 1e-6 && already_returned < 1e-6;
        let (line_sub, line_disc, line_tax, line_tax_fixed, line_impoconsumo, line_tot) = if is_full_line {
            let sub = (orig_qty * unit_price_cents as f64).round() as i64;
            (sub, orig_discount_cents, orig_tax_cents, orig_tax_fixed_cents, orig_effective_impoconsumo, orig_total_cents)
        } else {
            let ratio = req_item.quantity / orig_qty;
            let sub = (req_item.quantity * unit_price_cents as f64).round() as i64;
            let disc = (orig_discount_cents as f64 * ratio).round() as i64;
            let tax = (orig_tax_cents as f64 * ratio).round() as i64;
            let tax_fixed = (orig_tax_fixed_cents as f64 * ratio).round() as i64;
            let impoconsumo = (orig_effective_impoconsumo as f64 * ratio).round() as i64;
            let tot = sub + tax - disc;
            (sub, disc, tax, tax_fixed, impoconsumo, tot)
        };

        let raw_disp = req_item
            .inventory_disposition
            .as_deref()
            .unwrap_or("restock")
            .to_lowercase();
        let disposition = match raw_disp.as_str() {
            "merma" | "averia" | "damaged" => "merma".to_string(),
            "no_stock" | "service" => "no_stock".to_string(),
            _ => "restock".to_string(),
        };

        return_subtotal_cents += line_sub;
        return_discount_cents += line_disc;
        return_tax_cents += line_tax;
        return_tax_fixed_cents += line_tax_fixed;
        return_impoconsumo_cents += line_impoconsumo;
        return_total_cents += line_tot;

        validated_lines.push(ValidatedReturnLine {
            sale_item_id: si_id,
            product_id,
            description,
            req_qty: req_item.quantity,
            unit_price_cents,
            unit_cost_cents,
            line_discount_cents: line_disc,
            line_tax_cents: line_tax,
            line_tax_fixed_cents: line_tax_fixed,
            line_impoconsumo_cents: line_impoconsumo,
            line_total_cents: line_tot,
            tax_rate_bp: orig_tax_rate_bp,
            impoconsumo_rate_bp: orig_impoconsumo_rate_bp,
            disposition,
        });
    }

    if validated_lines.is_empty() {
        return Err(AppError::Validation(
            "Las cantidades a devolver deben ser mayores a cero".into(),
        ));
    }

    // 5. Actualizar cantidades devueltas en sale_items y ejecutar movimientos de inventario
    for line in &validated_lines {
        tx.execute(
            "UPDATE sale_items
             SET returned_quantity = COALESCE(returned_quantity, 0.0) + ?1
             WHERE id = ?2",
            params![line.req_qty, line.sale_item_id],
        )?;

        if let Some(pid) = line.product_id {
            let (is_service, controls_stock, is_bundle, prod_stock, prod_cost): (i64, i64, i64, f64, i64) = tx
                .query_row(
                    "SELECT COALESCE(is_service, 0), COALESCE(controls_stock, 1), COALESCE(is_bundle, 0), COALESCE(stock, 0.0), COALESCE(cost_cents, 0)
                     FROM products WHERE id = ?1",
                    params![pid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .unwrap_or((0, 1, 0, 0.0, 0));

            let configured_wh: Option<String> = tx
                .query_row(
                    "SELECT value FROM settings WHERE key = 'default_warehouse_id'",
                    [],
                    |r| r.get(0),
                )
                .ok();
            let default_wh: Option<String> = configured_wh
                .and_then(|wid| {
                    tx.query_row("SELECT id FROM warehouses WHERE id = ?1 LIMIT 1", params![wid], |r| r.get(0))
                        .ok()
                })
                .or_else(|| {
                    tx.query_row("SELECT id FROM warehouses WHERE is_default = 1 LIMIT 1", [], |r| r.get(0))
                        .ok()
                })
                .or_else(|| {
                    tx.query_row("SELECT id FROM warehouses ORDER BY id ASC LIMIT 1", [], |r| r.get(0))
                        .ok()
                });
            let caja_id: Option<String> = tx
                .query_row("SELECT value FROM settings WHERE key = 'caja_id'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());
            let caja_code: Option<String> = tx
                .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());
            let caja_name: Option<String> = tx
                .query_row("SELECT value FROM settings WHERE key = 'caja_nombre'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());

            if is_service == 0 {
                if line.disposition == "restock" {
                    if is_bundle == 1 {
                        // Reintegrar proporcionalmente cada componente físico del combo
                        let mut comp_stmt = tx.prepare(
                            "SELECT pc.child_product_id, pc.quantity, p.is_service, p.controls_stock, p.stock, p.cost_cents
                             FROM product_components pc
                             JOIN products p ON p.id = pc.child_product_id
                             WHERE pc.parent_product_id = ?1",
                        )?;
                        let comps = comp_stmt
                            .query_map(params![pid], |r| {
                                Ok((
                                    r.get::<_, i64>(0)?,
                                    r.get::<_, f64>(1)?,
                                    r.get::<_, i64>(2)?,
                                    r.get::<_, i64>(3)?,
                                    r.get::<_, f64>(4)?,
                                    r.get::<_, i64>(5)?,
                                ))
                            })?
                            .collect::<Result<Vec<_>, _>>()?;
                        drop(comp_stmt);

                        for (child_id, comp_qty, child_service, child_controls, child_stock, child_cost) in comps {
                            if child_service == 0 && child_controls == 1 {
                                let restore_qty = line.req_qty * comp_qty;
                                tx.execute(
                                    "UPDATE products SET stock = stock + ?1, updated_at = datetime('now') WHERE id = ?2",
                                    params![restore_qty, child_id],
                                )?;
                                tx.execute(
                                    "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name)
                                     VALUES (?1, 'return', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                                    params![
                                        child_id,
                                        restore_qty,
                                        format!("{} (Devolución Prod. Compuesto {})", return_folio, sale_folio),
                                        input.user_id,
                                        default_wh,
                                        child_stock,
                                        child_stock + restore_qty,
                                        child_cost,
                                        caja_id,
                                        caja_code,
                                        caja_name
                                    ],
                                )?;
                            }
                        }
                    } else if controls_stock == 1 {
                        tx.execute(
                            "UPDATE products SET stock = stock + ?1, updated_at = datetime('now') WHERE id = ?2",
                            params![line.req_qty, pid],
                        )?;
                        tx.execute(
                            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name)
                             VALUES (?1, 'return', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                            params![
                                pid,
                                line.req_qty,
                                format!("{} (Devolución {})", return_folio, sale_folio),
                                input.user_id,
                                default_wh,
                                prod_stock,
                                prod_stock + line.req_qty,
                                prod_cost,
                                caja_id,
                                caja_code,
                                caja_name
                            ],
                        )?;
                    }
                } else if line.disposition == "merma" {
                    // Registrar trazabilidad en movimientos sin contaminar el stock vendible
                    tx.execute(
                        "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name)
                         VALUES (?1, 'return', 0, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            pid,
                            format!("{} [MERMA/AVERÍA x{}] ({})", return_folio, line.req_qty, sale_folio),
                            input.user_id,
                            default_wh,
                            prod_stock,
                            prod_stock,
                            prod_cost,
                            caja_id,
                            caja_code,
                            caja_name
                        ],
                    )?;
                }
            }
        }
    }

    // 6. Determinar si la venta quedó devuelta parcial o totalmente
    let remaining_items: i64 = tx.query_row(
        "SELECT COUNT(*) FROM sale_items
         WHERE sale_id = ?1 AND (quantity - COALESCE(returned_quantity, 0.0)) > 1e-6",
        params![sale_id],
        |r| r.get(0),
    )?;

    let return_type = if remaining_items == 0 { "full" } else { "partial" };
    let new_sale_return_status = if remaining_items == 0 { "full" } else { "partial" };

    tx.execute(
        "UPDATE sales
         SET return_status = ?1,
             returned_cents = COALESCE(returned_cents, 0) + ?2
         WHERE id = ?3",
        params![new_sale_return_status, return_total_cents, sale_id],
    )?;

    // 7. Si el método de compensación es cruce de cartera, validar deuda vigente y descontar sobre saldo reconciliado
    if refund_method == "credit_balance" {
        if let Some(cid) = customer_id {
            let current_debt = crate::commands::customers::reconcile_local_customer_balance(&tx, cid);
            if current_debt <= 0 {
                return Err(AppError::Validation(
                    "El cliente no tiene saldo deudor vigente ($0.00). El cruce de cartera solo aplica para descontar deuda activa; utilice reembolso en efectivo o transferencia.".into(),
                ));
            }
            if return_total_cents > current_debt {
                return Err(AppError::Validation(format!(
                    "El monto a cruzar (${:.2}) supera la deuda vigente del cliente (${:.2}). Realice el reembolso por efectivo o transferencia para no perder la diferencia.",
                    return_total_cents as f64 / 100.0,
                    current_debt as f64 / 100.0
                )));
            }
            let new_balance = (current_debt - return_total_cents).max(0);
            tx.execute(
                "UPDATE customers
                 SET current_balance_cents = ?1
                 WHERE id = ?2",
                params![new_balance, cid],
            )?;
        }
    }

    // 8. Insertar cabecera y detalle de la devolución local
    tx.execute(
        "INSERT INTO sale_returns (
            folio, sale_id, sale_folio, customer_id, user_id, cash_session_id,
            return_type, reason, refund_method, subtotal_cents, discount_cents,
            tax_cents, total_cents, notes
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            return_folio,
            sale_id,
            sale_folio,
            customer_id,
            input.user_id,
            active_shift_id,
            return_type,
            reason,
            refund_method,
            return_subtotal_cents,
            return_discount_cents,
            return_tax_cents,
            return_total_cents,
            input.notes
        ],
    )?;

    let return_id = tx.last_insert_rowid();
    let mut return_item_dtos = Vec::new();
    let mut outbox_items = Vec::new();

    for line in &validated_lines {
        let final_disp = if let Some(pid) = line.product_id {
            let is_srv: i64 = tx
                .query_row("SELECT COALESCE(is_service, 0) FROM products WHERE id = ?1", params![pid], |r| r.get(0))
                .unwrap_or(0);
            if is_srv != 0 {
                "no_stock".to_string()
            } else {
                line.disposition.clone()
            }
        } else {
            "no_stock".to_string()
        };

        tx.execute(
            "INSERT INTO sale_return_items (
                return_id, sale_item_id, product_id, description, quantity,
                unit_price_cents, unit_cost_cents, discount_cents, tax_cents, tax_fixed_cents,
                total_cents, inventory_disposition
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                return_id,
                line.sale_item_id,
                line.product_id,
                line.description,
                line.req_qty,
                line.unit_price_cents,
                line.unit_cost_cents,
                line.line_discount_cents,
                line.line_tax_cents,
                line.line_tax_fixed_cents,
                line.line_total_cents,
                final_disp
            ],
        )?;

        let r_item_id = tx.last_insert_rowid();
        return_item_dtos.push(SaleReturnItemDto {
            id: r_item_id,
            sale_item_id: line.sale_item_id,
            product_id: line.product_id,
            description: line.description.clone(),
            quantity: line.req_qty,
            unit_price_cents: line.unit_price_cents,
            discount_cents: line.line_discount_cents,
            tax_cents: line.line_tax_cents,
            total_cents: line.line_total_cents,
            inventory_disposition: final_disp.clone(),
        });

        let (erp_id, sku, barcode, catalog_tax_rate_bp): (Option<String>, Option<String>, Option<String>, i64) =
            if let Some(pid) = line.product_id {
                tx.query_row(
                    "SELECT erp_id, sku, barcode, COALESCE(tax_rate_bp, 0) FROM products WHERE id = ?1",
                    params![pid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap_or((None, None, None, 0))
            } else {
                (None, None, None, 0)
            };

        // P5: Usar tarifa congelada en sale_items (fallback a catálogo solo para ventas previas a migración 0055)
        let line_iva_cents = (line.line_tax_cents - line.line_impoconsumo_cents).max(0);
        let effective_tax_rate_bp = if line.tax_rate_bp > 0 || line_iva_cents == 0 {
            line.tax_rate_bp
        } else {
            catalog_tax_rate_bp
        };

        outbox_items.push(serde_json::json!({
            "erpProductId": erp_id,
            "localProductId": line.product_id,
            "sku": sku,
            "barcode": barcode,
            "description": line.description,
            "quantity": line.req_qty,
            "unitPriceCents": line.unit_price_cents,
            "unitCostCents": line.unit_cost_cents,
            "discountCents": line.line_discount_cents,
            "ivaCents": line_iva_cents,
            "impoconsumoCents": line.line_impoconsumo_cents,
            "taxFixedCents": line.line_tax_fixed_cents,
            "taxCents": line.line_tax_cents,
            "totalCents": line.line_total_cents,
            "taxRateBp": effective_tax_rate_bp,
            "impoconsumoRateBp": line.impoconsumo_rate_bp,
            "inventoryDisposition": final_disp
        }));
    }

    let created_at: String = tx.query_row(
        "SELECT created_at FROM sale_returns WHERE id = ?1",
        params![return_id],
        |r| r.get(0),
    )?;

    let (customer_name, customer_tax_id, customer_erp_id): (Option<String>, Option<String>, Option<String>) = if let Some(cid) = customer_id {
        tx.query_row(
            "SELECT name, tax_id, erp_id FROM customers WHERE id = ?1",
            params![cid],
            |r| Ok((Some(r.get(0)?), r.get(1)?, r.get(2)?)),
        )
        .unwrap_or((None, None, None))
    } else {
        (None, None, None)
    };

    let (erp_user_id, cashier_name): (Option<String>, Option<String>) = if let Some(uid) = input.user_id {
        tx.query_row(
            "SELECT erp_user_id, full_name FROM users WHERE id = ?1",
            params![uid],
            |r| Ok((r.get(0)?, Some(r.get(1)?))),
        )
        .unwrap_or((None, None))
    } else {
        (None, None)
    };

    // 9. Encolar en sync_queue para sincronizar con el ERP (NotaContable NIIF v6.2 + Kardex)
    let return_payload = serde_json::json!({
        "id": return_id,
        "folio": &return_folio,
        "folioTurno": &return_folio_turno,
        "erpTurnoId": &return_erp_turno_id,
        "saleId": sale_id,
        "saleFolio": &sale_folio,
        "returnType": return_type,
        "reason": reason,
        "refundMethod": refund_method,
        "customerId": customer_id,
        "customerErpId": &customer_erp_id,
        "customerName": &customer_name,
        "customerTaxId": &customer_tax_id,
        "userId": input.user_id,
        "erpUserId": &erp_user_id,
        "cashierName": &cashier_name,
        "subtotalCents": return_subtotal_cents,
        "discountCents": return_discount_cents,
        "ivaCents": (return_tax_cents - return_impoconsumo_cents).max(0),
        "impoconsumoCents": return_impoconsumo_cents,
        "taxFixedCents": return_tax_fixed_cents,
        "taxCents": return_tax_cents,
        "totalCents": return_total_cents,
        "notes": &input.notes,
        "createdAt": &created_at,
        "items": outbox_items
    });

    tx.execute(
        "INSERT INTO sync_queue (entity_type, entity_id, payload, status)
         VALUES ('sale_return', ?1, ?2, 'pending')",
        params![return_id, return_payload.to_string()],
    )?;

    tx.commit()?;

    Ok(SaleReturnDto {
        id: return_id,
        folio: return_folio,
        sale_id,
        sale_folio,
        customer_id,
        customer_name,
        cashier_name,
        return_type: return_type.to_string(),
        reason: reason.to_string(),
        refund_method: refund_method.to_string(),
        subtotal_cents: return_subtotal_cents,
        discount_cents: return_discount_cents,
        tax_cents: return_tax_cents,
        total_cents: return_total_cents,
        notes: input.notes,
        created_at,
        items: return_item_dtos,
    })
}

#[tauri::command]
pub fn get_today_summary(db: State<'_, Db>) -> AppResult<TodaySalesSummary> {
    let conn = db.read_conn()?;
    get_today_summary_in_conn(&conn)
}

pub fn get_today_summary_in_conn(conn: &Connection) -> AppResult<TodaySalesSummary> {
    let (total_sales_count, total_cents): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(total_cents - COALESCE(returned_cents, 0)), 0)
         FROM sales
         WHERE status = 'completed' AND date(created_at, 'localtime') = date('now', 'localtime')",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let cash_cents: i64 = conn.query_row(
        "SELECT COALESCE(SUM(p.amount_cents), 0)
         FROM payments p
         JOIN sales s ON s.id = p.sale_id
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE s.status = 'completed'
           AND (LOWER(p.method) IN ('cash', 'efectivo') OR UPPER(COALESCE(pm.type, '')) = 'EFECTIVO')
           AND date(s.created_at, 'localtime') = date('now', 'localtime')",
        [],
        |r| r.get(0),
    )?;

    let cash_returns_cents: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(total_cents), 0)
             FROM sale_returns
             WHERE refund_method = 'cash' AND date(created_at, 'localtime') = date('now', 'localtime')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let card_cents: i64 = conn.query_row(
        "SELECT COALESCE(SUM(p.amount_cents), 0)
         FROM payments p
         JOIN sales s ON s.id = p.sale_id
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE s.status = 'completed'
           AND (LOWER(p.method) IN ('card', 'tarjeta') OR UPPER(COALESCE(pm.type, '')) = 'TARJETA')
           AND date(s.created_at, 'localtime') = date('now', 'localtime')",
        [],
        |r| r.get(0),
    )?;

    let transfer_cents: i64 = conn.query_row(
        "SELECT COALESCE(SUM(p.amount_cents), 0)
         FROM payments p
         JOIN sales s ON s.id = p.sale_id
         LEFT JOIN payment_methods pm ON pm.id = p.payment_method_id OR pm.code = p.method
         WHERE s.status = 'completed'
           AND (LOWER(p.method) IN ('transfer', 'transferencia') OR UPPER(COALESCE(pm.type, '')) = 'TRANSFERENCIA')
           AND date(s.created_at, 'localtime') = date('now', 'localtime')",
        [],
        |r| r.get(0),
    )?;

    Ok(TodaySalesSummary {
        total_sales_count,
        total_cents,
        cash_cents: (cash_cents - cash_returns_cents).max(0),
        card_cents,
        transfer_cents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::sale::{CartItemInput, CreateSaleReturnItemInput, PaymentInput};

    fn setup_test_db() -> Connection {
        let mut conn = Connection::open_in_memory().expect("No se pudo abrir DB en memoria");
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).expect("Deben aplicar todas las migraciones");
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Prueba', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA01-01', 1, 10000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn test_sale_tax_bp_and_fixed_tax_exact_math() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, tax_rate_bp, tax_fixed_cents, stock, is_service, controls_stock, active)
             VALUES (10, 'PROD-IVA', '7701001', 'Ron Añejo', 'UND', 5000000, 3500000, 1900, 15000, 20.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // Venta de 2 unidades (Base gravable neta Art. 454 E.T.):
        // Subtotal = 2 * 5,000,000 = 10,000,000 ($100,000.00)
        // Descuento = 50,000 ($500.00) -> Base gravable neta = 9,950,000 ($99,500.00)
        // IVA 19% (1900 bp) sobre base neta = 1,890,500 + Impoconsumo fijo = 2 * 15,000 = 30,000 -> tax_cents = 1,920,500
        // Total esperado = 10,000,000 + 1,920,500 - 50,000 = 11,870,500 ($118,705.00)
        let receipt = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(10),
                    sku: Some("PROD-IVA".into()),
                    barcode: Some("7701001".into()),
                    description: "Ron Añejo".into(),
                    quantity: 2.0,
                    unit_price_cents: 5000000,
                    tax_rate_bp: Some(1900),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(15000),
                    discount_cents: Some(50000),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 11870500,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .expect("Debe registrar la venta con impuestos exactos");

        assert_eq!(receipt.subtotal_cents, 10000000);
        assert_eq!(receipt.tax_cents, 1920500);
        assert_eq!(receipt.discount_cents, 50000);
        assert_eq!(receipt.total_cents, 11870500);
        assert_eq!(
            receipt.total_cents,
            receipt.subtotal_cents + receipt.tax_cents - receipt.discount_cents
        );

        // Validar que el costo histórico haya quedado preservado en sale_items
        let saved_cost: i64 = conn
            .query_row(
                "SELECT unit_cost_cents FROM sale_items WHERE sale_id = ?1",
                params![receipt.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(saved_cost, 3500000);
    }

    #[test]
    fn test_sale_cash_change_net_drawer_integrity() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, tax_rate_bp, stock, is_service, controls_stock, active)
             VALUES (11, 'COCA-350', '7702002', 'Coca-Cola 350ml', 'UND', 310000, 200000, 0, 50.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // Cliente compra 1 Coca-Cola de $3.100 (310,000 centavos) y entrega un billete de $50.000 (5,000,000 centavos)
        let receipt = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(11),
                    sku: Some("COCA-350".into()),
                    barcode: Some("7702002".into()),
                    description: "Coca-Cola 350ml".into(),
                    quantity: 1.0,
                    unit_price_cents: 310000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 5000000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .expect("Venta con vuelto debe procesarse");

        // 1. La tirilla debe reflejar: Total $3.100, Recibido $50.000 y Cambio $46.900
        assert_eq!(receipt.total_cents, 310000);
        assert_eq!(receipt.paid_cents, 5000000);
        assert_eq!(receipt.change_cents, 4690000);

        // 2. En la tabla `payments` debe quedar registrado únicamente el efectivo NETO que permaneció en el cajón ($3.100)
        let net_payment_in_db: i64 = conn
            .query_row(
                "SELECT SUM(amount_cents) FROM payments WHERE sale_id = ?1",
                params![receipt.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(net_payment_in_db, 310000);

        // 3. El resumen del día debe reportar $3.100 en efectivo y nunca $50.000
        let today = get_today_summary_in_conn(&conn).unwrap();
        assert_eq!(today.total_cents, 310000);
        assert_eq!(today.cash_cents, 310000);
    }

    #[test]
    fn test_sale_physical_stock_deduction_and_negative_stock_block() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (12, 'PAPA-LIM', '7703003', 'Papas Limón', 'UND', 250000, 150000, 5.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // Vender 3 unidades (quedan 2)
        create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(12),
                    sku: None,
                    barcode: None,
                    description: "Papas Limón".into(),
                    quantity: 3.0,
                    unit_price_cents: 250000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 750000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .expect("Venta de 3 unidades con stock 5 debe pasar");

        let remaining_stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 12", [], |r| r.get(0))
            .unwrap();
        assert!((remaining_stock - 2.0).abs() < 1e-6);

        // Intentar vender 3 unidades cuando solo quedan 2 debe fallar y hacer rollback
        let err = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(12),
                    sku: None,
                    barcode: None,
                    description: "Papas Limón".into(),
                    quantity: 3.0,
                    unit_price_cents: 250000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 750000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        );
        assert!(err.is_err(), "Debe bloquear venta que dejaría el stock en negativo");

        let stock_after_failed: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 12", [], |r| r.get(0))
            .unwrap();
        assert!((stock_after_failed - 2.0).abs() < 1e-6);
    }

    #[test]
    fn test_sale_bundle_kit_shared_stock_and_kardex() {
        let mut conn = setup_test_db();
        // Insumo hijo: Cerveza lata con stock = 10 unidades, costo $2.000
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (20, 'CERV-UND', '7704001', 'Cerveza Lata 330ml', 'UND', 350000, 200000, 10.0, 0, 0, 1, 1)",
            [],
        )
        .unwrap();
        // Producto Padre Combo: Sixpack Cerveza (6 unidades del hijo 20), precio $18.000
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (21, 'SIX-CERV', '7704006', 'Sixpack Cerveza', 'UND', 1800000, 1200000, 0.0, 0, 1, 0, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO product_components (parent_product_id, child_product_id, quantity) VALUES (21, 20, 6.0)",
            [],
        )
        .unwrap();

        // Caso A: Intentar vender 1 Sixpack (6 und) + 5 Cervezas sueltas (5 und) = 11 > 10 disponibles -> Debe rechazar
        let over_attempt = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![
                    CartItemInput {
                        product_id: Some(21),
                        sku: None,
                        barcode: None,
                        description: "Sixpack Cerveza".into(),
                        quantity: 1.0,
                        unit_price_cents: 1800000,
                        tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                        tax_fixed_cents: Some(0),
                        discount_cents: Some(0),
                    },
                    CartItemInput {
                        product_id: Some(20),
                        sku: None,
                        barcode: None,
                        description: "Cerveza Lata 330ml".into(),
                        quantity: 5.0,
                        unit_price_cents: 350000,
                        tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                        tax_fixed_cents: Some(0),
                        discount_cents: Some(0),
                    },
                ],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 3550000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        );
        assert!(
            over_attempt.is_err(),
            "Debe bloquear cuando la suma de combo + unidades sueltas supera el stock físico del componente"
        );

        // Caso B: Vender 1 Sixpack (6 und) + 2 Cervezas sueltas (2 und) = 8 <= 10 -> Debe pasar y dejar stock en 2
        create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![
                    CartItemInput {
                        product_id: Some(21),
                        sku: None,
                        barcode: None,
                        description: "Sixpack Cerveza".into(),
                        quantity: 1.0,
                        unit_price_cents: 1800000,
                        tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                        tax_fixed_cents: Some(0),
                        discount_cents: Some(0),
                    },
                    CartItemInput {
                        product_id: Some(20),
                        sku: None,
                        barcode: None,
                        description: "Cerveza Lata 330ml".into(),
                        quantity: 2.0,
                        unit_price_cents: 350000,
                        tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                        tax_fixed_cents: Some(0),
                        discount_cents: Some(0),
                    },
                ],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 2500000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .expect("Venta compartida dentro del stock debe procesarse");

        let child_stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 20", [], |r| r.get(0))
            .unwrap();
        assert!((child_stock - 2.0).abs() < 1e-6);

        let kardex_sum: f64 = conn
            .query_row(
                "SELECT COALESCE(SUM(quantity), 0) FROM inventory_movements WHERE product_id = 20",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!((kardex_sum - (-8.0)).abs() < 1e-6);
    }

    #[test]
    fn test_sale_credit_limit_and_blocked_customer_guard() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (30, 'PROD-CRED', 'Arroz 5kg', 'UND', 2000000, 1500000, 30.0, 0, 1, 1)",
            [],
        )
        .unwrap();
        // Cliente con cupo de $50.000 (5,000,000 centavos) y saldo actual de $40.000 (4,000,000 centavos)
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (1, 'Cliente Cartera', '900123456', 5000000, 4000000, 0, 1)",
            [],
        )
        .unwrap();

        // 1. Venta a crédito por $20.000 supera el cupo disponible ($10.000) -> Debe bloquearse
        let over_limit = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: Some(1),
                items: vec![CartItemInput {
                    product_id: Some(30),
                    sku: None,
                    barcode: None,
                    description: "Arroz 5kg".into(),
                    quantity: 1.0,
                    unit_price_cents: 2000000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "credit".into(),
                    amount_cents: 2000000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        );
        assert!(over_limit.is_err(), "Debe rechazar venta que excede el cupo de crédito");

        // 2. Venta mixta ($10.000 en efectivo + $10.000 a crédito) cabe exactamente en el cupo ($40.000 + $10.000 = $50.000)
        create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: Some(1),
                items: vec![CartItemInput {
                    product_id: Some(30),
                    sku: None,
                    barcode: None,
                    description: "Arroz 5kg".into(),
                    quantity: 1.0,
                    unit_price_cents: 2000000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![
                    PaymentInput {
                        method: "cash".into(),
                        amount_cents: 1000000,
                        reference: None,
                    },
                    PaymentInput {
                        method: "credit".into(),
                        amount_cents: 1000000,
                        reference: None,
                    },
                ],
                client_tx_id: None,
            },
        )
        .expect("Venta mixta dentro del cupo de crédito debe aprobarse");

        let new_balance: i64 = conn
            .query_row(
                "SELECT current_balance_cents FROM customers WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(new_balance, 5000000);

        // 3. Cliente sin cupo autorizado (credit_limit_cents = 0) -> Debe bloquearse toda venta a crédito
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (9, 'Cliente Sin Cupo', '111222333', 0, 0, 0, 1)",
            [],
        )
        .unwrap();

        let no_credit_limit = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: Some(9),
                items: vec![CartItemInput {
                    product_id: Some(30),
                    sku: None,
                    barcode: None,
                    description: "Arroz 5kg".into(),
                    quantity: 1.0,
                    unit_price_cents: 2000000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "credito_cliente".into(),
                    amount_cents: 2000000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        );
        assert!(
            no_credit_limit.is_err(),
            "No debe permitir registrar ventas a crédito a clientes sin cupo ($0)"
        );
    }

    #[test]
    fn test_sale_return_restock_vs_merma_and_double_return_guard() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (40, 'LECHE-1L', 'Leche Entera 1L', 'UND', 400000, 300000, 10.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // Vender 4 unidades (stock baja de 10 a 6)
        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: Some(40),
                    sku: None,
                    barcode: None,
                    description: "Leche Entera 1L".into(),
                    quantity: 4.0,
                    unit_price_cents: 400000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 1600000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        let sale_item_id = sale.items[0].id;

        // 1. Devolver 1 unidad con 'restock' -> Stock sube de 6 a 7
        let ret1 = create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Cliente cambió de opinión".into(),
                refund_method: "cash".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id,
                    quantity: 1.0,
                    inventory_disposition: Some("restock".into()),
                }],
            },
        )
        .unwrap();
        assert_eq!(ret1.total_cents, 400000);
        assert_eq!(ret1.return_type, "partial");

        let stock_after_restock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 40", [], |r| r.get(0))
            .unwrap();
        assert!((stock_after_restock - 7.0).abs() < 1e-6);

        // 2. Devolver 1 unidad dañada con 'merma' -> Reembolsa $4.000 pero el stock vendible permanece en 7
        let ret2 = create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Empaque roto".into(),
                refund_method: "cash".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id,
                    quantity: 1.0,
                    inventory_disposition: Some("merma".into()),
                }],
            },
        )
        .unwrap();
        assert_eq!(ret2.total_cents, 400000);

        let stock_after_merma: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 40", [], |r| r.get(0))
            .unwrap();
        assert!(
            (stock_after_merma - 7.0).abs() < 1e-6,
            "La devolución por merma no debe inflar el stock vendible"
        );

        // 3. Intentar devolver 3 unidades cuando solo quedan 2 por devolver (4 - 1 - 1 = 2) -> Debe fallar
        let over_return = create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Intento excesivo".into(),
                refund_method: "cash".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id,
                    quantity: 3.0,
                    inventory_disposition: Some("restock".into()),
                }],
            },
        );
        assert!(over_return.is_err(), "No debe permitir devolver más unidades de las compradas");
    }

    #[test]
    fn test_sale_return_credit_crosses_customer_balance() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (50, 'ACEITE-1L', 'Aceite Vegetal 1L', 'UND', 900000, 700000, 15.0, 0, 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (2, 'Cliente Crédito Devolución', '800999111', 5000000, 0, 0, 1)",
            [],
        )
        .unwrap();

        // Venta a crédito de 2 aceites ($18.000) -> Deuda del cliente sube a $18.000 (1,800,000 centavos)
        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: Some(2),
                items: vec![CartItemInput {
                    product_id: Some(50),
                    sku: None,
                    barcode: None,
                    description: "Aceite Vegetal 1L".into(),
                    quantity: 2.0,
                    unit_price_cents: 900000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "credit".into(),
                    amount_cents: 1800000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        // Devolver 1 aceite por cruce de cartera (`credit_balance`) -> Deuda baja de $18.000 a $9.000
        create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Devolución a favor de cartera".into(),
                refund_method: "credit_balance".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id: sale.items[0].id,
                    quantity: 1.0,
                    inventory_disposition: Some("restock".into()),
                }],
            },
        )
        .unwrap();

        let updated_balance: i64 = conn
            .query_row("SELECT current_balance_cents FROM customers WHERE id = 2", [], |r| r.get(0))
            .unwrap();
        assert_eq!(updated_balance, 900000);

        // Si el cliente ya pagó su saldo restante ($0.00), intentar otro cruce de cartera debe rechazarse (P0-3)
        conn.execute("UPDATE customers SET current_balance_cents = 0 WHERE id = 2", [])
            .unwrap();
        let invalid_credit_return = create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Intento de cruce sin deuda".into(),
                refund_method: "credit_balance".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id: sale.items[0].id,
                    quantity: 1.0,
                    inventory_disposition: Some("restock".into()),
                }],
            },
        );
        assert!(
            invalid_credit_return.is_err(),
            "No debe permitir cruce de cartera cuando el cliente no tiene saldo deudor vigente"
        );
    }

    #[test]
    fn test_duplicate_sale_replay_prevention() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (99, 'ARROZ-1K', 'Arroz 1Kg', 'UND', 500000, 350000, 20.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        let input = CreateSaleInput {
            user_id: Some(1),
            customer_id: None,
            client_tx_id: Some("tx-anti-dup-12345".into()),
                dian_doc_type: None,
            items: vec![CartItemInput {
                product_id: Some(99),
                sku: None,
                barcode: None,
                description: "Arroz 1Kg".into(),
                quantity: 2.0,
                unit_price_cents: 500000,
                tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                tax_fixed_cents: Some(0),
                discount_cents: Some(0),
            }],
            payments: vec![PaymentInput {
                method: "cash".into(),
                amount_cents: 1000000,
                reference: None,
            }],
        };

        // Primera llamada: crea la venta normalmente
        let sale1 = create_sale_in_conn(&mut conn, input.clone()).expect("La primera venta debe ser exitosa");
        assert_eq!(sale1.total_cents, 1000000);

        // Segunda llamada inmediata (dentro de los 2s): debe detectar replay y retornar la misma venta
        let sale2 = create_sale_in_conn(&mut conn, input).expect("El replay debe retornar la venta existente sin error");
        assert_eq!(sale1.id, sale2.id, "Debe retornar el mismo ID de venta");
        assert_eq!(sale1.folio, sale2.folio, "Debe retornar el mismo folio");

        // Verificar que en la base de datos solo exista 1 venta registrada
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sales", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1, "No debe registrarse una segunda venta duplicada");

        // Verificar que el stock solo se haya descontado una vez (20 - 2 = 18)
        let stock: f64 = conn
            .query_row("SELECT stock FROM products WHERE id = 99", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stock, 18.0, "El stock solo debe descontarse una vez");
    }

    #[test]
    fn test_sale_requires_open_shift_and_emits_real_item_totals_in_outbox() {
        let mut conn = setup_test_db();
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, tax_rate_bp, stock, is_service, controls_stock, active)
             VALUES (120, 'SKU-F1', 'Producto Fase 1', 'UND', 1000000, 600000, 1900, 10.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // 1. Con turno abierto, verificar que sync_queue payload tenga item_total, item_tax y item_discount reales
        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                customer_id: None,
                client_tx_id: None,
                dian_doc_type: None,
                items: vec![CartItemInput {
                    product_id: Some(120),
                    sku: Some("SKU-F1".into()),
                    barcode: None,
                    description: "Producto Fase 1".into(),
                    quantity: 1.0,
                    unit_price_cents: 1000000,
                    tax_rate_bp: Some(1900),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(5000),
                    discount_cents: Some(50000),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 1135500,
                    reference: None,
                }],
            },
        )
        .unwrap();

        let payload_str: String = conn
            .query_row(
                "SELECT payload FROM sync_queue WHERE entity_type = 'sale' AND entity_id = ?1",
                params![sale.id],
                |r| r.get(0),
            )
            .unwrap();
        let payload: serde_json::Value = serde_json::from_str(&payload_str).unwrap();
        let item0 = &payload["items"][0];
        // Base gravable neta (Art. 454 E.T.): 1,000,000 - 50,000 = 950,000 -> IVA 19% = 180,500; impuesto fijo = 5,000; tax = 185,500; total = 1,135,500
        assert_eq!(item0["discountCents"].as_i64(), Some(50000));
        assert_eq!(item0["ivaCents"].as_i64(), Some(180500));
        assert_eq!(item0["taxFixedCents"].as_i64(), Some(5000));
        assert_eq!(item0["taxCents"].as_i64(), Some(185500));
        assert_eq!(item0["totalCents"].as_i64(), Some(1135500));
        assert_eq!(payload["ivaCents"].as_i64(), Some(180500));
        assert_eq!(payload["taxFixedCents"].as_i64(), Some(5000));

        // 2. Cerrar todos los turnos y verificar que create_sale_in_conn rechace ventas sin turno abierto
        conn.execute("UPDATE cash_sessions SET status = 'closed'", []).unwrap();
        let err = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                customer_id: None,
                client_tx_id: None,
                dian_doc_type: None,
                items: vec![CartItemInput {
                    product_id: Some(120),
                    sku: Some("SKU-F1".into()),
                    barcode: None,
                    description: "Producto Fase 1".into(),
                    quantity: 1.0,
                    unit_price_cents: 1000000,
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 1000000,
                    reference: None,
                }],
            },
        );
        assert!(err.is_err(), "Debe rechazar venta cuando no hay turno abierto");
    }

    #[test]
    fn test_cloud_history_access_requires_cloud_plan_and_pairing() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        // 1. Sin token vinculado -> UNPAIRED
        let err_unpaired = ensure_cloud_history_access(&conn).unwrap_err();
        assert!(err_unpaired.to_string().contains("UNPAIRED"));

        // 2. Con token pero plan sin Cloud (permite_sync_cloud = 0) -> CLOUD_REQUIRED
        crate::erp_client::set_setting(&conn, "terminal_token", "tok_test_123").unwrap();
        crate::erp_client::set_setting(&conn, "permite_sync_cloud", "0").unwrap();
        let err_cloud = ensure_cloud_history_access(&conn).unwrap_err();
        assert!(err_cloud.to_string().contains("CLOUD_REQUIRED"));

        // 3. Con token y plan Cloud habilitado (permite_sync_cloud = 1) -> Ok
        crate::erp_client::set_setting(&conn, "permite_sync_cloud", "1").unwrap();
        let cfg = ensure_cloud_history_access(&conn).unwrap();
        assert_eq!(cfg.token, "tok_test_123");
    }
}
