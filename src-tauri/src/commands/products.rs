use rusqlite::{Row, params};
use tauri::State;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::product::{
    CategoryDetailedDto, ContextualTagFacet, ContextualTagsInput, InventoryMovementDto, NewProduct,
    Product, ProductComponentDto, ProductSearchPagedInput, ProductSearchPagedResult, ProductTag,
    SaveProductComponentItem, StockAdjustmentInput, UpdateProductInput,
};

const PRODUCT_COLUMNS: &str = "p.id, p.sku, p.barcode, p.name, p.category_id, p.unit, p.price_cents, p.cost_cents, \
     p.tax_rate_bp, p.stock, p.min_stock, p.is_service, p.active, p.controls_stock, p.allow_negative_stock, p.is_bundle, p.tags, p.tax_fixed_cents, c.name, \
     p.image_url, p.image_local_path, p.image_hash, p.image_sync_status, p.wholesale_price_cents, p.max_stock, p.impoconsumo_rate_bp, COALESCE(p.price_mode, 'included')";
const PRODUCT_FROM: &str = "products p LEFT JOIN categories c ON c.id = p.category_id";

/// Existencia máxima admitida por producto en una sola bodega.
/// Protege contra códigos de barras escaneados por error en campos de cantidad
/// (ej. 7702495110310) que desbordan el `Decimal(12,4)` del ERP y quedan
/// atascados en la cola de sincronización desfasando el inventario entre cajas.
pub const MAX_STOCK_QUANTITY: f64 = 1_000_000.0;

pub fn validate_stock_quantity(qty: f64, field: &str) -> AppResult<()> {
    if !qty.is_finite() || qty > MAX_STOCK_QUANTITY {
        return Err(AppError::Validation(format!(
            "{field} inválida ({qty}). El máximo permitido es {MAX_STOCK_QUANTITY:.0}. \
             Verifique que no haya escaneado un código de barras en el campo de cantidad."
        )));
    }
    Ok(())
}

/// Calcula dinámicamente el stock disponible de un combo basado en sus componentes hijos.
pub fn calculate_bundle_stock(conn: &rusqlite::Connection, parent_id: i64) -> rusqlite::Result<Option<f64>> {
    let mut stmt = conn.prepare(
        "SELECT MIN(CAST(p_child.stock / pc.quantity AS REAL))
         FROM product_components pc
         JOIN products p_child ON p_child.id = pc.child_product_id
         WHERE pc.parent_product_id = ?1 AND p_child.active = 1",
    )?;
    let val: Option<f64> = stmt.query_row(params![parent_id], |r| r.get(0)).ok().flatten();
    Ok(val.map(|v| v.floor().max(0.0)))
}

/// Consulta los componentes de un combo junto con su precio y costo unitario actual.
pub fn query_product_components(conn: &rusqlite::Connection, parent_id: i64) -> rusqlite::Result<Vec<ProductComponentDto>> {
    let mut stmt = conn.prepare(
        "SELECT pc.id, pc.parent_product_id, pc.child_product_id, p.name, p.sku, p.barcode, \
                p.stock, p.unit, p.price_cents, p.cost_cents, pc.quantity, pc.order_index \
         FROM product_components pc \
         JOIN products p ON p.id = pc.child_product_id \
         WHERE pc.parent_product_id = ?1 \
         ORDER BY pc.order_index ASC, pc.id ASC",
    )?;

    let rows = stmt.query_map(params![parent_id], |r| {
        Ok(ProductComponentDto {
            id: r.get(0)?,
            parent_product_id: r.get(1)?,
            child_product_id: r.get(2)?,
            child_name: r.get(3)?,
            child_sku: r.get(4)?,
            child_barcode: r.get(5)?,
            child_stock: r.get(6)?,
            child_unit: r.get(7)?,
            child_price_cents: r.get(8)?,
            child_cost_cents: r.get(9)?,
            quantity: r.get(10)?,
            order_index: r.get(11)?,
        })
    })?;

    rows.collect()
}

/// Enriquecer un producto compuesto con su lista de componentes, stock armable y costo calculado.
pub fn enrich_bundle_product(conn: &rusqlite::Connection, p: &mut Product) {
    if !p.is_bundle {
        return;
    }
    p.allow_negative_stock = false;
    if let Ok(comps) = query_product_components(conn, p.id) {
        if comps.is_empty() {
            p.stock = 0.0;
        } else {
            let mut min_stock = f64::INFINITY;
            let mut total_cost_cents: i64 = 0;
            for c in &comps {
                if c.quantity > 0.0 {
                    let possible = (c.child_stock / c.quantity).floor();
                    if possible < min_stock {
                        min_stock = possible;
                    }
                }
                total_cost_cents += (c.child_cost_cents as f64 * c.quantity).round() as i64;
            }
            p.stock = if min_stock.is_finite() { min_stock.max(0.0) } else { 0.0 };
            if total_cost_cents > 0 {
                p.cost_cents = total_cost_cents;
            }
        }
        p.components = Some(comps);
    }
}

fn map_product(r: &Row<'_>) -> rusqlite::Result<Product> {
    let id: i64 = r.get(0)?;
    let sku: String = r.get(1).unwrap_or_default();
    let barcode: Option<String> = r.get(2).ok();
    let name: String = r.get(3).unwrap_or_default();
    let category_id: Option<i64> = r.get(4).ok();
    let unit: String = r.get(5).unwrap_or_else(|_| "pza".to_string());
    let price_cents: i64 = r.get(6).unwrap_or(0);
    let cost_cents: i64 = r.get(7).unwrap_or(0);
    let tax_rate_bp: i64 = r.get(8).unwrap_or(0);
    let stock: f64 = r.get(9).unwrap_or(0.0);
    let min_stock: f64 = r.get(10).unwrap_or(0.0);
    let is_service_int: i64 = r.get(11).unwrap_or(0);
    let active_int: i64 = r.get(12).unwrap_or(1);
    let is_bundle_int: i64 = r.get(15).unwrap_or(0);
    let tags: Option<String> = r.get(16).ok();
    let tax_fixed_cents: i64 = r.get(17).unwrap_or(0);
    let category_name: Option<String> = r.get(18).ok();
    let image_url: Option<String> = r.get(19).ok();
    let image_local_path: Option<String> = r.get(20).ok();
    let image_hash: Option<String> = r.get(21).ok();
    let image_sync_status: Option<String> = r.get(22).ok();
    let wholesale_price_cents: i64 = r.get(23).unwrap_or(0);
    let max_stock: f64 = r.get(24).unwrap_or(0.0);
    let impoconsumo_rate_bp: i64 = r.get(25).unwrap_or(0);
    let price_mode: String = r
        .get::<_, String>(26)
        .ok()
        .filter(|s| s == "base" || s == "included")
        .unwrap_or_else(|| "included".to_string());

    Ok(Product {
        id,
        sku,
        barcode,
        name,
        category_id,
        category_name,
        unit,
        price_cents,
        price_mode,
        wholesale_price_cents,
        cost_cents,
        tax_rate_bp,
        impoconsumo_rate_bp,
        stock,
        min_stock,
        max_stock,
        is_service: is_service_int != 0,
        controls_stock: is_service_int == 0,
        allow_negative_stock: false,
        is_bundle: is_bundle_int != 0,
        tags,
        tax_fixed_cents,
        image_url,
        image_local_path,
        image_hash,
        image_sync_status,
        active: active_int != 0,
        components: None,
    })
}

/// Lista los nombres de categorías registradas (orden alfabético).
#[tauri::command]
pub fn list_categories(db: State<'_, Db>) -> AppResult<Vec<String>> {
    let conn = db.read_conn()?;
    let mut stmt = conn.prepare("SELECT name FROM categories WHERE active = 1 ORDER BY name ASC")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut list = Vec::new();
    for name in rows.flatten() {
        if !name.trim().is_empty() && !list.contains(&name) {
            list.push(name);
        }
    }
    Ok(list)
}

fn normalize_suggested_tags(raw: Option<String>) -> Option<String> {
    let text = raw?;
    let mut seen = std::collections::HashSet::<String>::new();
    let mut cleaned = Vec::<String>::new();
    for tok in crate::db::split_tag_tokens(&text) {
        let key = crate::db::normalize_search_text(&tok);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        cleaned.push(tok);
    }
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.join(", "))
    }
}

/// Lista el maestro completo de categorías y subcategorías (2 niveles) con su estado y conteo de ítems por tipo.
#[tauri::command]
pub fn list_categories_detailed(db: State<'_, Db>) -> AppResult<Vec<CategoryDetailedDto>> {
    let conn = db.read_conn()?;
    let mut stmt = conn.prepare(
        "SELECT c.id, c.erp_id, c.name, c.parent_id, parent.name, c.suggested_tags, c.active, \
                COUNT(p.id) AS p_count, \
                COALESCE(SUM(CASE WHEN p.id IS NOT NULL AND p.is_service = 0 AND p.is_bundle = 0 THEN 1 ELSE 0 END), 0) AS products_count, \
                COALESCE(SUM(CASE WHEN p.id IS NOT NULL AND p.is_service = 1 THEN 1 ELSE 0 END), 0) AS services_count, \
                COALESCE(SUM(CASE WHEN p.id IS NOT NULL AND p.is_bundle = 1 THEN 1 ELSE 0 END), 0) AS bundles_count \
         FROM categories c \
         LEFT JOIN categories parent ON parent.id = c.parent_id \
         LEFT JOIN products p ON p.category_id = c.id AND p.active = 1 \
         GROUP BY c.id \
         ORDER BY CASE WHEN c.parent_id IS NULL THEN 0 ELSE 1 END ASC, c.name COLLATE NOCASE ASC"
    )?;
    let rows = stmt.query_map([], |r| {
        let active_int: i64 = r.get(6)?;
        Ok(CategoryDetailedDto {
            id: r.get(0)?,
            erp_id: r.get(1)?,
            name: r.get(2)?,
            parent_id: r.get(3)?,
            parent_name: r.get(4)?,
            suggested_tags: r.get(5)?,
            active: active_int != 0,
            product_count: r.get(7)?,
            products_count: r.get(8)?,
            services_count: r.get(9)?,
            bundles_count: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Crea una nueva categoría principal o subcategoría (máximo 2 niveles) en la base de datos local.
#[tauri::command]
pub fn create_category(
    db: State<'_, Db>,
    name: String,
    parent_id: Option<i64>,
    suggested_tags: Option<String>,
) -> AppResult<CategoryDetailedDto> {
    let name_clean = name.trim();
    if name_clean.is_empty() {
        return Err(AppError::Validation("El nombre de la categoría es obligatorio".into()));
    }
    let clean_suggested = normalize_suggested_tags(suggested_tags);
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let mut parent_name: Option<String> = None;
    if let Some(pid) = parent_id {
        let (p_name, p_parent): (String, Option<i64>) = tx
            .query_row(
                "SELECT name, parent_id FROM categories WHERE id = ?1",
                params![pid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| AppError::Validation("La categoría padre seleccionada no existe".into()))?;
        if p_parent.is_some() {
            return Err(AppError::Validation(
                "Solo se permiten 2 niveles: Categoría principal y Subcategoría".into(),
            ));
        }
        parent_name = Some(p_name);
    }

    let exists: i64 = tx.query_row(
        "SELECT COUNT(*) FROM categories WHERE name = ?1 COLLATE NOCASE",
        params![name_clean],
        |r| r.get(0),
    ).unwrap_or(0);

    if exists > 0 {
        return Err(AppError::Validation(format!("Ya existe una categoría llamada '{}'", name_clean)));
    }

    tx.execute(
        "INSERT INTO categories (name, parent_id, suggested_tags, active, needs_erp_upload) VALUES (?1, ?2, ?3, 1, 1)",
        params![name_clean, parent_id, clean_suggested],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;

    Ok(CategoryDetailedDto {
        id,
        erp_id: None,
        name: name_clean.to_string(),
        parent_id,
        parent_name,
        suggested_tags: clean_suggested,
        active: true,
        product_count: 0,
        products_count: 0,
        services_count: 0,
        bundles_count: 0,
    })
}

/// Actualiza o renombra una categoría maestra existente (soporta mover a subcategoría en 2 niveles).
#[tauri::command]
pub fn update_category(
    db: State<'_, Db>,
    id: i64,
    name: String,
    active: bool,
    parent_id: Option<i64>,
    suggested_tags: Option<String>,
) -> AppResult<CategoryDetailedDto> {
    let name_clean = name.trim();
    if name_clean.is_empty() {
        return Err(AppError::Validation("El nombre de la categoría es obligatorio".into()));
    }
    let clean_suggested = normalize_suggested_tags(suggested_tags);
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let mut parent_name: Option<String> = None;
    if let Some(pid) = parent_id {
        if pid == id {
            return Err(AppError::Validation("Una categoría no puede ser subcategoría de sí misma".into()));
        }
        let child_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM categories WHERE parent_id = ?1", params![id], |r| r.get(0))
            .unwrap_or(0);
        if child_count > 0 {
            return Err(AppError::Validation(
                "No se puede convertir en subcategoría porque ya tiene subcategorías hijas".into(),
            ));
        }
        let (p_name, p_parent): (String, Option<i64>) = tx
            .query_row(
                "SELECT name, parent_id FROM categories WHERE id = ?1",
                params![pid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| AppError::Validation("La categoría padre seleccionada no existe".into()))?;
        if p_parent.is_some() {
            return Err(AppError::Validation(
                "Solo se permiten 2 niveles: Categoría principal y Subcategoría".into(),
            ));
        }
        parent_name = Some(p_name);
    }

    let exists_duplicate: i64 = tx.query_row(
        "SELECT COUNT(*) FROM categories WHERE name = ?1 COLLATE NOCASE AND id != ?2",
        params![name_clean, id],
        |r| r.get(0),
    ).unwrap_or(0);

    if exists_duplicate > 0 {
        return Err(AppError::Validation(format!("Ya existe otra categoría llamada '{}'", name_clean)));
    }

    let active_int = if active { 1 } else { 0 };
    let affected = tx.execute(
        "UPDATE categories SET name = ?1, active = ?2, parent_id = ?3, suggested_tags = ?4, needs_erp_upload = 1 WHERE id = ?5",
        params![name_clean, active_int, parent_id, clean_suggested, id],
    )?;

    if affected == 0 {
        return Err(AppError::Validation("Categoría no encontrada".into()));
    }

    let (erp_id, p_count, products_count, services_count, bundles_count): (Option<String>, i64, i64, i64, i64) = tx.query_row(
        "SELECT c.erp_id, \
                COUNT(p.id), \
                COALESCE(SUM(CASE WHEN p.id IS NOT NULL AND p.is_service = 0 AND p.is_bundle = 0 THEN 1 ELSE 0 END), 0), \
                COALESCE(SUM(CASE WHEN p.id IS NOT NULL AND p.is_service = 1 THEN 1 ELSE 0 END), 0), \
                COALESCE(SUM(CASE WHEN p.id IS NOT NULL AND p.is_bundle = 1 THEN 1 ELSE 0 END), 0) \
         FROM categories c \
         LEFT JOIN products p ON p.category_id = c.id AND p.active = 1 \
         WHERE c.id = ?1 \
         GROUP BY c.id",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    ).unwrap_or((None, 0, 0, 0, 0));

    tx.commit()?;

    Ok(CategoryDetailedDto {
        id,
        erp_id,
        name: name_clean.to_string(),
        parent_id,
        parent_name,
        suggested_tags: clean_suggested,
        active,
        product_count: p_count,
        products_count,
        services_count,
        bundles_count,
    })
}

/// Elimina o desactiva una categoría protegiendo la integridad de los productos y subcategorías asignados.
#[tauri::command]
pub fn delete_category(db: State<'_, Db>, id: i64, reassign_to_id: Option<i64>) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let sub_count: i64 = tx
        .query_row("SELECT COUNT(*) FROM categories WHERE parent_id = ?1", params![id], |r| r.get(0))
        .unwrap_or(0);
    if sub_count > 0 {
        return Err(AppError::Validation(format!(
            "No se puede eliminar la categoría porque tiene {} subcategoría(s) asociada(s). Elimínalas o muévelas primero.",
            sub_count
        )));
    }

    let p_count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM products WHERE category_id = ?1 AND active = 1",
        params![id],
        |r| r.get(0),
    ).unwrap_or(0);

    if p_count > 0 {
        if let Some(target_id) = reassign_to_id {
            if target_id == id {
                return Err(AppError::Validation("No se puede reasignar a la misma categoría que se está eliminando".into()));
            }
            let target_exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM categories WHERE id = ?1",
                params![target_id],
                |r| r.get(0),
            ).unwrap_or(0);
            if target_exists == 0 {
                return Err(AppError::Validation("La categoría de destino para reasignar productos no existe".into()));
            }

            tx.execute(
                "UPDATE products SET category_id = ?1, needs_erp_upload = 1, updated_at = datetime('now') WHERE category_id = ?2",
                params![target_id, id],
            )?;
        } else {
            return Err(AppError::Validation(format!(
                "No se puede eliminar la categoría porque tiene {} producto(s) asignado(s). Seleccione una categoría de destino para reasignarlos o desactívela.",
                p_count
            )));
        }
    }

    let affected = tx.execute("DELETE FROM categories WHERE id = ?1", params![id])?;
    if affected == 0 {
        return Err(AppError::Validation("Categoría no encontrada".into()));
    }

    tx.commit()?;
    Ok(())
}

/// Construye filtros SQL para búsqueda de productos por texto.
/// Soporta múltiples palabras separadas por `%` (ej. `coca%600`, `limon%3d`) con lógica AND
/// en cualquier orden, insensible a mayúsculas, minúsculas y tildes.
fn append_product_text_search_filter(
    query: &str,
    include_category: bool,
    conditions: &mut Vec<String>,
    params_vec: &mut Vec<rusqlite::types::Value>,
) {
    let tokens: Vec<&str> = query
        .trim()
        .split('%')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();

    for tok in tokens {
        let norm_pattern = format!("%{}%", crate::db::normalize_search_text(tok));
        let raw_pattern = format!("%{}%", tok);
        if include_category {
            conditions.push(
                "(\
                    pos_norm(p.name) LIKE ? OR pos_norm(p.sku) LIKE ? OR pos_norm(p.barcode) LIKE ? OR pos_norm(p.tags) LIKE ? OR pos_norm(c.name) LIKE ? \
                    OR p.name LIKE ? COLLATE NOCASE OR p.sku LIKE ? COLLATE NOCASE OR p.barcode LIKE ? COLLATE NOCASE OR p.tags LIKE ? COLLATE NOCASE OR c.name LIKE ? COLLATE NOCASE\
                )".to_string(),
            );
            for _ in 0..5 {
                params_vec.push(norm_pattern.clone().into());
            }
            for _ in 0..5 {
                params_vec.push(raw_pattern.clone().into());
            }
        } else {
            conditions.push(
                "(\
                    pos_norm(p.name) LIKE ? OR pos_norm(p.sku) LIKE ? OR pos_norm(p.barcode) LIKE ? OR pos_norm(p.tags) LIKE ? \
                    OR p.name LIKE ? COLLATE NOCASE OR p.sku LIKE ? COLLATE NOCASE OR p.barcode LIKE ? COLLATE NOCASE OR p.tags LIKE ? COLLATE NOCASE\
                )".to_string(),
            );
            for _ in 0..4 {
                params_vec.push(norm_pattern.clone().into());
            }
            for _ in 0..4 {
                params_vec.push(raw_pattern.clone().into());
            }
        }
    }
}

/// Lista productos activos. `search` filtra por nombre, SKU, código de barras o tags (#frio, etc.).
/// Soporta búsqueda insensible a mayúsculas, minúsculas y tildes y varias palabras con `%`.
#[tauri::command]
pub fn list_products(db: State<'_, Db>, search: Option<String>) -> AppResult<Vec<Product>> {
    let conn = db.read_conn()?;
    let query_raw = search.unwrap_or_default().trim().to_string();
    let mut conditions = vec!["p.active = 1".to_string()];
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
    if !query_raw.is_empty() {
        append_product_text_search_filter(&query_raw, true, &mut conditions, &mut params_vec);
    }
    let sql = format!(
        "SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} \
         WHERE {} \
         ORDER BY p.name LIMIT 20000",
        conditions.join(" AND ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut products = stmt
        .query_map(rusqlite::params_from_iter(params_vec.iter()), map_product)?
        .collect::<Result<Vec<_>, _>>()?;

    for p in &mut products {
        enrich_bundle_product(&conn, p);
    }

    Ok(products)
}

/// Búsqueda paginada y optimizada de productos, servicios y combos con filtros y conteos dinámicos.
const IS_IN_STOCK_SQL: &str = "(
    p.is_service = 1
    OR p.controls_stock = 0
    OR (p.is_bundle = 0 AND p.stock > 0)
    OR (
        p.is_bundle = 1
        AND EXISTS (
            SELECT 1 FROM product_components pc
            JOIN products ch ON ch.id = pc.child_product_id
            WHERE pc.parent_product_id = p.id
        )
        AND NOT EXISTS (
            SELECT 1 FROM product_components pc
            JOIN products ch ON ch.id = pc.child_product_id
            WHERE pc.parent_product_id = p.id
              AND pc.quantity > 0
              AND ch.is_service = 0
              AND ch.controls_stock = 1
              AND ch.stock < pc.quantity
        )
    )
)";

/// Soporta búsqueda insensible a mayúsculas, minúsculas y tildes en nombres, códigos y categorías.
#[tauri::command]
pub fn search_products_paged(
    db: State<'_, Db>,
    input: ProductSearchPagedInput,
) -> AppResult<ProductSearchPagedResult> {
    let conn = db.read_conn()?;
    search_products_paged_in_conn(&conn, input)
}

pub(crate) fn search_products_paged_in_conn(
    conn: &rusqlite::Connection,
    input: ProductSearchPagedInput,
) -> AppResult<ProductSearchPagedResult> {
    let limit = input.limit.unwrap_or(30).clamp(1, 200) as i64;
    let offset = input.offset.unwrap_or(0) as i64;
    let hide_out_of_stock = input.hide_out_of_stock.unwrap_or(false);

    // 1. Construir condiciones WHERE base (sin filtro de tipo ni agotados para calcular out_of_stock_count exacto)
    let mut base_conditions = vec!["p.active = 1".to_string()];
    let mut base_params: Vec<rusqlite::types::Value> = Vec::new();

    // Filtro por texto (soporta varias palabras separadas por `%`, insensible a mayúsculas y tildes)
    if let Some(ref q) = input.query {
        let q_trimmed = q.trim();
        if !q_trimmed.is_empty() {
            append_product_text_search_filter(q_trimmed, true, &mut base_conditions, &mut base_params);
        }
    }

    // Filtro por categoría (insensible a mayúsculas/minúsculas y acentos; al elegir categoría padre incluye sus subcategorías)
    if let Some(ref cat) = input.category {
        let cat_trimmed = cat.trim();
        if !cat_trimmed.is_empty() && cat_trimmed != "all" {
            let norm_cat = crate::db::normalize_search_text(cat_trimmed);
            base_conditions.push(
                "(pos_norm(c.name) = ? OR c.name = ? COLLATE NOCASE OR c.parent_id IN (SELECT id FROM categories WHERE pos_norm(name) = ? OR name = ? COLLATE NOCASE))".to_string(),
            );
            base_params.push(norm_cat.clone().into());
            base_params.push(cat_trimmed.to_string().into());
            base_params.push(norm_cat.into());
            base_params.push(cat_trimmed.to_string().into());
        }
    }

    // Filtro por etiqueta (coincidencia exacta por token, insensible a tildes/mayúsculas y sin falsos positivos)
    if let Some(ref tag) = input.tag {
        let tag_clean = tag.trim().trim_start_matches('#').trim();
        if !tag_clean.is_empty() && tag_clean != "all" {
            base_conditions.push("pos_has_tag(p.tags, ?) = 1".to_string());
            base_params.push(tag_clean.to_string().into());
        }
    }

    let type_filter = input.type_filter.as_deref().unwrap_or("all");

    // 2. Calcular cuántos productos están agotados para el conjunto filtrado actual
    let oos_type_clause = match type_filter {
        "products" => " AND p.is_service = 0 AND p.is_bundle = 0",
        "services" => " AND p.is_service = 1",
        "bundles" => " AND p.is_bundle = 1",
        _ => "",
    };
    let pre_stock_where_sql = base_conditions.join(" AND ");
    let oos_sql = format!(
        "SELECT COALESCE(SUM(CASE WHEN NOT {IS_IN_STOCK_SQL} THEN 1 ELSE 0 END), 0) \
         FROM {PRODUCT_FROM} \
         WHERE {pre_stock_where_sql}{oos_type_clause}"
    );
    let out_of_stock_count: i64 = conn
        .prepare(&oos_sql)?
        .query_row(rusqlite::params_from_iter(base_params.iter()), |r| r.get(0))?;

    if hide_out_of_stock {
        base_conditions.push(IS_IN_STOCK_SQL.to_string());
    }

    let base_where_sql = base_conditions.join(" AND ");

    // 3. Ejecutar conteos en una sola consulta rápida (incluyendo combos)
    let count_sql = format!(
        "SELECT \
            COUNT(*), \
            COALESCE(SUM(CASE WHEN p.is_service = 0 AND p.is_bundle = 0 THEN 1 ELSE 0 END), 0), \
            COALESCE(SUM(CASE WHEN p.is_service = 1 THEN 1 ELSE 0 END), 0), \
            COALESCE(SUM(CASE WHEN p.is_bundle = 1 THEN 1 ELSE 0 END), 0) \
         FROM {PRODUCT_FROM} \
         WHERE {base_where_sql}"
    );

    let mut count_stmt = conn.prepare(&count_sql)?;
    let (all_count, products_count, services_count, bundles_count): (i64, i64, i64, i64) = count_stmt.query_row(
        rusqlite::params_from_iter(base_params.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;

    // Determinar total_count según el type_filter
    let total_count = match type_filter {
        "products" => products_count,
        "services" => services_count,
        "bundles" => bundles_count,
        _ => all_count,
    };

    // 4. Construir consulta paginada de ítems
    let mut item_conditions = base_conditions;
    let mut item_params = base_params;

    if type_filter == "products" {
        item_conditions.push("p.is_service = 0 AND p.is_bundle = 0".to_string());
    } else if type_filter == "services" {
        item_conditions.push("p.is_service = 1".to_string());
    } else if type_filter == "bundles" {
        item_conditions.push("p.is_bundle = 1".to_string());
    }

    let item_where_sql = item_conditions.join(" AND ");
    let items_sql = format!(
        "SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} \
         WHERE {item_where_sql} \
         ORDER BY p.name ASC \
         LIMIT ? OFFSET ?"
    );

    item_params.push(limit.into());
    item_params.push(offset.into());

    let mut items_stmt = conn.prepare(&items_sql)?;
    let mut items = items_stmt
        .query_map(rusqlite::params_from_iter(item_params.iter()), map_product)?
        .collect::<Result<Vec<_>, _>>()?;

    // 5. Enriquecer combos solo para los ítems devueltos en esta página
    for p in &mut items {
        enrich_bundle_product(conn, p);
    }

    let has_more = (offset + items.len() as i64) < total_count;

    Ok(ProductSearchPagedResult {
        items,
        total_count,
        products_count,
        services_count,
        bundles_count,
        out_of_stock_count,
        has_more,
    })
}

/// Busca un producto por código de barras o SKU exacto (flujo de escáner o tipeo de código rápido).
#[tauri::command]
pub fn find_product_by_barcode(db: State<'_, Db>, barcode: String) -> AppResult<Option<Product>> {
    let conn = db.read_conn()?;
    let code = barcode.trim();
    let norm_code = crate::db::normalize_search_text(code);
    let sql = format!(
        "SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} \
         WHERE p.active = 1 AND (\
             p.barcode = ?1 COLLATE NOCASE OR p.sku = ?1 COLLATE NOCASE \
             OR pos_norm(p.barcode) = ?2 OR pos_norm(p.sku) = ?2\
         ) \
         ORDER BY CASE WHEN p.barcode = ?1 COLLATE NOCASE THEN 0 ELSE 1 END \
         LIMIT 1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query_map(params![code, norm_code], map_product)?;
    let mut product = rows.next().transpose()?;
    if let Some(ref mut p) = product {
        enrich_bundle_product(&conn, p);
    }
    Ok(product)
}

/// Obtiene un producto por ID.
#[tauri::command]
pub fn get_product(db: State<'_, Db>, id: i64) -> AppResult<Product> {
    let conn = db.read_conn()?;
    let sql = format!("SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} WHERE p.id = ?1");
    let mut product = conn.query_row(&sql, params![id], map_product)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                AppError::Validation(format!("Producto con ID {} no encontrado", id))
            }
            other => AppError::Database(other),
        })?;

    enrich_bundle_product(&conn, &mut product);

    Ok(product)
}

/// Crea un nuevo producto o servicio.
#[tauri::command]
pub fn create_product(db: State<'_, Db>, input: NewProduct) -> AppResult<Product> {
    if input.sku.trim().is_empty() || input.name.trim().is_empty() {
        return Err(AppError::Validation("SKU y nombre son obligatorios".into()));
    }
    if input.price_cents < 0 {
        return Err(AppError::Validation("El precio no puede ser negativo".into()));
    }

    let is_service = input.is_service.unwrap_or(false);
    let is_bundle = input.is_bundle.unwrap_or(false);
    let cost_cents = input.cost_cents.unwrap_or(0);

    if is_bundle && input.price_cents < cost_cents {
        return Err(AppError::Validation(format!(
            "El precio de venta del producto compuesto (${:.2}) nunca puede ser menor al costo total de sus productos (${:.2})",
            input.price_cents as f64 / 100.0,
            cost_cents as f64 / 100.0
        )));
    }

    let unit = input
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if is_service { "serv" } else { "pza" });

    let stock = if is_service || is_bundle { 0.0 } else { input.stock.unwrap_or(0.0).max(0.0) };
    validate_stock_quantity(stock, "Existencia")?;
    let min_stock = if is_service || is_bundle { 0.0 } else { input.min_stock.unwrap_or(0.0) };
    let max_stock = if is_service || is_bundle { 0.0 } else { input.max_stock.unwrap_or(0.0).max(0.0) };
    let wholesale_price_cents = input.wholesale_price_cents.unwrap_or(0).max(0);

    let controls_stock = !is_service;
    let allow_negative_stock = false;
    let tags_val = input.tags.as_deref().unwrap_or("").trim().to_string();
    let tax_fixed_cents = input.tax_fixed_cents.unwrap_or(0);
    let impoconsumo_rate_bp = input.impoconsumo_rate_bp.unwrap_or(0).max(0);
    let price_mode = match input.price_mode.as_deref() {
        Some("base") => "base",
        _ => "included",
    };

    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let barcode_clean = input.barcode.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(bc) = barcode_clean {
        let _ = tx.execute(
            "UPDATE products SET barcode = NULL WHERE barcode = ?1 AND active = 0",
            params![bc],
        );
    }

    let image_sync_status = if input.image_local_path.is_some() { "pending_upload" } else { "none" };

    tx.execute(
        "INSERT INTO products (sku, barcode, name, category_id, unit, price_cents, cost_cents, \
         tax_rate_bp, stock, min_stock, is_service, active, needs_erp_upload, \
         controls_stock, allow_negative_stock, is_bundle, tags, tax_fixed_cents, \
         image_url, image_local_path, image_hash, image_sync_status, wholesale_price_cents, max_stock, impoconsumo_rate_bp, price_mode) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, 1, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
        params![
            input.sku.trim(),
            barcode_clean,
            input.name.trim(),
            input.category_id,
            unit,
            input.price_cents,
            cost_cents,
            input.tax_rate_bp.unwrap_or(0),
            stock,
            min_stock,
            if is_service { 1 } else { 0 },
            if controls_stock { 1 } else { 0 },
            if allow_negative_stock { 1 } else { 0 },
            if is_bundle { 1 } else { 0 },
            tags_val,
            tax_fixed_cents,
            input.image_url,
            input.image_local_path,
            input.image_hash,
            image_sync_status,
            wholesale_price_cents,
            max_stock,
            impoconsumo_rate_bp,
            price_mode,
        ],
    )?;

    let id = tx.last_insert_rowid();

    // Si tiene stock inicial y es producto físico simple, registrar movimiento inicial
    if controls_stock && !is_bundle && stock > 0.0 {
        let default_wh: String = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'default_warehouse_id'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "bod-default".to_string());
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

        tx.execute(
            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name) \
             VALUES (?1, 'adjustment', ?2, 'Inventario inicial', ?3, 0.0, ?2, ?4, ?5, ?6, ?7)",
            params![id, stock, default_wh, cost_cents, caja_id, caja_code, caja_name],
        )?;
    }

    let sql = format!("SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} WHERE p.id = ?1");
    let mut product = tx.query_row(&sql, params![id], map_product)?;
    enrich_bundle_product(&tx, &mut product);
    tx.commit()?;

    Ok(product)
}

/// Actualiza un producto o servicio existente.
#[tauri::command]
pub fn update_product(db: State<'_, Db>, input: UpdateProductInput) -> AppResult<Product> {
    if input.id <= 0 {
        return Err(AppError::Validation("ID de producto inválido".into()));
    }
    if input.sku.trim().is_empty() || input.name.trim().is_empty() {
        return Err(AppError::Validation("SKU y nombre son obligatorios".into()));
    }
    if input.price_cents < 0 {
        return Err(AppError::Validation("El precio no puede ser negativo".into()));
    }

    let is_service = input.is_service.unwrap_or(false);
    let is_bundle = input.is_bundle.unwrap_or(false);
    let cost_cents = input.cost_cents.unwrap_or(0);

    if is_bundle && input.price_cents < cost_cents {
        return Err(AppError::Validation(format!(
            "El precio de venta del producto compuesto (${:.2}) nunca puede ser menor al costo total de sus productos (${:.2})",
            input.price_cents as f64 / 100.0,
            cost_cents as f64 / 100.0
        )));
    }

    let unit = input
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if is_service { "serv" } else { "pza" });

    let controls_stock = !is_service;
    let allow_negative_stock = false;
    let tags_val = input.tags.as_deref().unwrap_or("").trim().to_string();
    // P1 / P2: Preservar tax_fixed_cents e impoconsumo_rate_bp existentes cuando el frontend envía None
    let tax_fixed_cents_opt = input.tax_fixed_cents.map(|v| v.max(0));
    let impoconsumo_rate_bp_opt = input.impoconsumo_rate_bp.map(|v| v.max(0));
    let price_mode_opt: Option<&str> = match input.price_mode.as_deref() {
        Some("base") => Some("base"),
        Some("included") => Some("included"),
        _ => None,
    };

    let stock = if !controls_stock || is_bundle { 0.0 } else { input.stock.unwrap_or(0.0).max(0.0) };
    validate_stock_quantity(stock, "Existencia")?;
    let min_stock = if !controls_stock || is_bundle { 0.0 } else { input.min_stock.unwrap_or(0.0) };
    let max_stock = if !controls_stock || is_bundle { 0.0 } else { input.max_stock.unwrap_or(0.0).max(0.0) };
    let wholesale_price_cents = input.wholesale_price_cents.unwrap_or(0).max(0);
    let active_int = if input.active.unwrap_or(true) { 1 } else { 0 };

    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let prev_stock: f64 = tx
        .query_row(
            "SELECT stock FROM products WHERE id = ?1",
            params![input.id],
            |r| r.get(0),
        )
        .unwrap_or(0.0);

    // Si se marca como combo, verificar que no sea ya insumo hijo de otro combo
    if is_bundle {
        let used_as_child: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM product_components WHERE child_product_id = ?1",
                params![input.id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if used_as_child > 0 {
            return Err(AppError::Validation(
                "Este producto ya forma parte de otro producto compuesto como insumo. No puede convertirse en producto compuesto.".into(),
            ));
        }
    }

    let barcode_clean = input.barcode.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(bc) = barcode_clean {
        let _ = tx.execute(
            "UPDATE products SET barcode = NULL WHERE barcode = ?1 AND active = 0 AND id != ?2",
            params![bc, input.id],
        );
    }

    tx.execute(
        "UPDATE products SET \
         sku = ?1, barcode = ?2, name = ?3, category_id = ?4, unit = ?5, \
         price_cents = ?6, cost_cents = ?7, tax_rate_bp = ?8, stock = ?9, \
         min_stock = ?10, is_service = ?11, active = ?12, needs_erp_upload = 1, \
         controls_stock = ?13, allow_negative_stock = ?14, is_bundle = ?15, tags = ?16, \
         tax_fixed_cents = COALESCE(?17, tax_fixed_cents), \
         wholesale_price_cents = ?18, max_stock = ?19, \
         impoconsumo_rate_bp = COALESCE(?20, impoconsumo_rate_bp), \
         price_mode = COALESCE(?21, price_mode), \
         updated_at = datetime('now') \
         WHERE id = ?22",
        params![
            input.sku.trim(),
            barcode_clean,
            input.name.trim(),
            input.category_id,
            unit,
            input.price_cents,
            cost_cents,
            input.tax_rate_bp.unwrap_or(0),
            stock,
            min_stock,
            if is_service { 1 } else { 0 },
            active_int,
            if controls_stock { 1 } else { 0 },
            if allow_negative_stock { 1 } else { 0 },
            if is_bundle { 1 } else { 0 },
            tags_val,
            tax_fixed_cents_opt,
            wholesale_price_cents,
            max_stock,
            impoconsumo_rate_bp_opt,
            price_mode_opt,
            input.id,
        ],
    )?;

    // Si el cajero modificó la cantidad desde la edición del producto, registrar y encolar el delta
    // relativo en 'inventory_movement' para que el ERP y las demás cajas reciban el cambio.
    let stock_diff = stock - prev_stock;
    if controls_stock && !is_bundle && stock_diff.abs() > f64::EPSILON {
        let default_wh: String = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'default_warehouse_id'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "bod-default".to_string());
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

        let (operator_uid, erp_user_id) = resolve_inventory_operator(&tx, None);

        let reason = "Ajuste desde edición de producto";
        tx.execute(
            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name) \
             VALUES (?1, 'adjustment', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![input.id, stock_diff, reason, operator_uid, default_wh, prev_stock, stock, cost_cents, caja_id, caja_code, caja_name],
        )?;
        let movement_id = tx.last_insert_rowid();

        let now_nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let sync_uuid = format!("MOV-{}-{}", input.id, now_nanos);

        let sync_payload = serde_json::json!({
            "uuid": sync_uuid,
            "sku": input.sku.trim(),
            "delta": stock_diff,
            "warehouseId": default_wh,
            "motivo": reason,
            "costoCents": cost_cents,
            "cajaId": caja_id,
            "erpUserId": erp_user_id,
        });

        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('inventory_movement', ?1, ?2, 'pending')",
            params![movement_id, sync_payload.to_string()],
        )?;
    }

    if let Some(ref local_path) = input.image_local_path {
        tx.execute(
            "UPDATE products SET image_local_path = ?1, image_hash = ?2, image_sync_status = 'pending_upload' WHERE id = ?3",
            params![local_path, input.image_hash, input.id],
        )?;
    }

    let sql = format!("SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} WHERE p.id = ?1");
    let mut product = tx.query_row(&sql, params![input.id], map_product)?;
    enrich_bundle_product(&tx, &mut product);
    tx.commit()?;

    Ok(product)
}

/// Resuelve el `(user_id_local, erp_user_id)` del operador que ejecuta un movimiento de inventario.
/// Prioridad: 1) `explicit_user_id` enviado desde la UI, 2) cajero del turno abierto actual,
/// 3) último usuario autenticado en la terminal.
fn resolve_inventory_operator(
    tx: &rusqlite::Transaction<'_>,
    explicit_user_id: Option<i64>,
) -> (Option<i64>, Option<String>) {
    let resolved_uid: Option<i64> = explicit_user_id
        .filter(|&id| id > 0)
        .or_else(|| {
            tx.query_row(
                "SELECT user_id FROM cash_sessions WHERE status = 'open' AND user_id IS NOT NULL ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok()
        })
        .or_else(|| {
            tx.query_row(
                "SELECT id FROM users WHERE active = 1 AND last_login_at IS NOT NULL ORDER BY last_login_at DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok()
        });

    let erp_user_id: Option<String> = resolved_uid.and_then(|uid| {
        tx.query_row(
            "SELECT erp_user_id FROM users WHERE id = ?1",
            params![uid],
            |r| r.get(0),
        )
        .ok()
        .flatten()
        .filter(|s: &String| !s.trim().is_empty())
    });

    (resolved_uid, erp_user_id)
}

/// Eliminación segura (Soft Delete) para preservar integridad con ventas históricas.
#[tauri::command]
pub fn delete_product(db: State<'_, Db>, id: i64) -> AppResult<()> {
    if id <= 0 {
        return Err(AppError::Validation("ID de producto inválido".into()));
    }
    let conn = db.conn()?;
    let affected = conn.execute(
        "UPDATE products SET active = 0, needs_erp_upload = 1, updated_at = datetime('now') WHERE id = ?1",
        params![id],
    )?;

    if affected == 0 {
        return Err(AppError::Validation(format!("Producto con ID {} no existe", id)));
    }
    Ok(())
}

/// Ajuste manual o corrección de existencias de un producto físico (F4: Inventario).
#[tauri::command]
pub fn adjust_stock(db: State<'_, Db>, input: StockAdjustmentInput) -> AppResult<Product> {
    let mut conn = db.conn()?;
    adjust_stock_in_conn(&mut conn, input)
}

pub fn adjust_stock_in_conn(
    conn: &mut rusqlite::Connection,
    input: StockAdjustmentInput,
) -> AppResult<Product> {
    if input.product_id <= 0 {
        return Err(AppError::Validation("ID de producto inválido".into()));
    }
    if input.new_stock < 0.0 {
        return Err(AppError::Validation("La existencia no puede ser negativa".into()));
    }
    validate_stock_quantity(input.new_stock, "Existencia")?;

    let tx = conn.transaction()?;

    // Verificar si existe y si es servicio o combo
    let (current_stock, is_service_int, is_bundle_int, cost_cents): (f64, i64, i64, i64) = tx
        .query_row(
            "SELECT stock, is_service, is_bundle, cost_cents FROM products WHERE id = ?1 AND active = 1",
            params![input.product_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                AppError::Validation("Producto no encontrado o inactivo".into())
            }
            other => AppError::Database(other),
        })?;

    if is_service_int != 0 {
        return Err(AppError::Validation(
            "No se puede ajustar inventario de un servicio (los servicios no manejan existencias físicas)".into(),
        ));
    }

    if is_bundle_int != 0 {
        return Err(AppError::Validation(
            "No se puede ajustar manualmente el stock de un producto compuesto. Ajuste las existencias de sus productos componentes.".into(),
        ));
    }

    let diff = input.new_stock - current_stock;
    if diff.abs() > f64::EPSILON {
        // Actualizar stock local del producto (sin needs_erp_upload=1 para no sobreescribir con stock absoluto en sync_catalog)
        tx.execute(
            "UPDATE products SET stock = ?1, updated_at = datetime('now') WHERE id = ?2",
            params![input.new_stock, input.product_id],
        )?;

        // Determinar bodega del ajuste
        let default_wh: String = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'default_warehouse_id'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "bod-default".to_string());
        let wh_id = input.warehouse_id.as_deref().unwrap_or(&default_wh);

        // Registrar en historial de movimientos con trazabilidad de saldos
        let reason = if input.reason.trim().is_empty() {
            "Ajuste manual de inventario".to_string()
        } else {
            input.reason.trim().to_string()
        };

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

        let (operator_uid, erp_user_id) = resolve_inventory_operator(&tx, input.user_id);

        tx.execute(
            "INSERT INTO inventory_movements (product_id, kind, quantity, reference, user_id, warehouse_id, balance_before, balance_after, unit_cost_cents, caja_id, caja_code, caja_name) \
             VALUES (?1, 'adjustment', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![input.product_id, diff, reason, operator_uid, wh_id, current_stock, input.new_stock, cost_cents, caja_id, caja_code, caja_name],
        )?;

        let movement_id = tx.last_insert_rowid();

        // 🛡️ ENCOLADO RELATIVO MULTI-CAJA: Encolar delta exacto en sync_queue para no pisar ventas entre cajas
        let sku: String = tx
            .query_row("SELECT sku FROM products WHERE id = ?1", params![input.product_id], |r| r.get(0))?;

        let now_nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let sync_uuid = format!("MOV-{}-{}", input.product_id, now_nanos);

        let sync_payload = serde_json::json!({
            "uuid": sync_uuid,
            "sku": sku,
            "delta": diff,
            "warehouseId": wh_id,
            "motivo": reason,
            "costoCents": cost_cents,
            "cajaId": caja_id,
            "erpUserId": erp_user_id,
        });

        tx.execute(
            "INSERT INTO sync_queue (entity_type, entity_id, payload, status) VALUES ('inventory_movement', ?1, ?2, 'pending')",
            params![movement_id, sync_payload.to_string()],
        )?;
    }

    let sql = format!("SELECT {PRODUCT_COLUMNS} FROM {PRODUCT_FROM} WHERE p.id = ?1");
    let product = tx.query_row(&sql, params![input.product_id], map_product)?;
    tx.commit()?;

    Ok(product)
}

/// Lista las bodegas activas sincronizadas del ERP o registradas localmente.
#[tauri::command]
pub fn list_warehouses(db: State<'_, Db>) -> AppResult<Vec<crate::models::product::WarehouseDto>> {
    let conn = db.read_conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, code, name, is_default, active, updated_at \
         FROM warehouses \
         WHERE active = 1 \
         ORDER BY is_default DESC, code ASC",
    )?;

    let rows = stmt.query_map([], |r| {
        Ok(crate::models::product::WarehouseDto {
            id: r.get(0)?,
            code: r.get(1)?,
            name: r.get(2)?,
            is_default: r.get::<_, i64>(3)? != 0,
            active: r.get::<_, i64>(4)? != 0,
            updated_at: r.get(5)?,
        })
    })?;

    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Lista las terminales POS (Cajas) sincronizadas del ERP o registradas localmente.
#[tauri::command]
pub fn list_pos_terminals(db: State<'_, Db>) -> AppResult<Vec<crate::models::product::PosTerminalDto>> {
    let conn = db.read_conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, code, name, warehouse_id, is_current, active, updated_at \
         FROM pos_terminals \
         WHERE active = 1 \
         ORDER BY is_current DESC, code ASC",
    )?;

    let rows = stmt.query_map([], |r| {
        Ok(crate::models::product::PosTerminalDto {
            id: r.get(0)?,
            code: r.get(1)?,
            name: r.get(2)?,
            warehouse_id: r.get(3)?,
            is_current: r.get::<_, i64>(4)? != 0,
            active: r.get::<_, i64>(5)? != 0,
            updated_at: r.get(6)?,
        })
    })?;

    let mut terminals: Vec<crate::models::product::PosTerminalDto> = rows.collect::<Result<Vec<_>, _>>()?;

    // Fallback: si aún no hay terminales sincronizadas en pos_terminals, incluir la caja actual desde settings
    if terminals.is_empty() {
        let caja_id: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'caja_id'", [], |r| r.get(0))
            .ok()
            .filter(|s: &String| !s.trim().is_empty());
        let caja_code: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
            .ok()
            .filter(|s: &String| !s.trim().is_empty());
        let caja_name: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'caja_nombre'", [], |r| r.get(0))
            .ok()
            .filter(|s: &String| !s.trim().is_empty());
        let wh_id: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = 'default_warehouse_id'", [], |r| r.get(0))
            .ok()
            .filter(|s: &String| !s.trim().is_empty());

        if let Some(id_or_code) = caja_id.clone().or_else(|| caja_code.clone()) {
            let code = caja_code.unwrap_or_else(|| id_or_code.clone());
            let name = caja_name.unwrap_or_else(|| format!("Caja {}", code));
            terminals.push(crate::models::product::PosTerminalDto {
                id: id_or_code,
                code,
                name,
                warehouse_id: wh_id,
                is_current: true,
                active: true,
                updated_at: None,
            });
        }
    }

    Ok(terminals)
}

/// Lista el historial de movimientos de inventario (Kardex) con soporte multi-bodega, filtro por caja y temporalidad.
#[tauri::command]
pub fn list_inventory_movements(
    db: State<'_, Db>,
    filter: Option<crate::models::product::KardexFilterInput>,
    product_id: Option<i64>,
    limit: Option<i64>,
) -> AppResult<Vec<InventoryMovementDto>> {
    let conn = db.read_conn()?;
    let f = filter.unwrap_or_default();

    let target_product_id = f.product_id.or(product_id);
    let target_warehouse_id = f.warehouse_id;
    let target_caja_id = f.caja_id;
    let target_preset = f.time_preset;
    let target_from_date = f.from_date;
    let target_to_date = f.to_date;
    let max_rows = f.limit.or(limit).unwrap_or(100).clamp(1, 500);
    let offset = f.offset.unwrap_or(0).max(0);

    let mut conditions = Vec::new();
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(pid) = target_product_id {
        conditions.push("m.product_id = ?");
        params_vec.push(pid.into());
    }

    if let Some(ref wh) = target_warehouse_id {
        if wh != "all" && !wh.trim().is_empty() {
            conditions.push("m.warehouse_id = ?");
            params_vec.push(wh.clone().into());
        }
    }

    if let Some(ref cid) = target_caja_id {
        let cid_trim = cid.trim();
        if cid_trim != "all" && !cid_trim.is_empty() {
            // Resolver código de la caja desde pos_terminals o settings
            let resolved_code: String = conn
                .query_row(
                    "SELECT code FROM pos_terminals WHERE id = ?1 OR code = ?1 LIMIT 1",
                    params![cid_trim],
                    |r| r.get(0),
                )
                .ok()
                .or_else(|| {
                    let cur_id: Option<String> = conn
                        .query_row("SELECT value FROM settings WHERE key = 'caja_id'", [], |r| r.get(0))
                        .ok();
                    if cur_id.as_deref() == Some(cid_trim) {
                        conn.query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0)).ok()
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| cid_trim.to_string());

            let cur_caja_id: Option<String> = conn
                .query_row("SELECT value FROM settings WHERE key = 'caja_id'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());
            let cur_caja_code: Option<String> = conn
                .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
                .ok()
                .filter(|s: &String| !s.trim().is_empty());
            let is_current_terminal = cur_caja_id.as_deref() == Some(cid_trim)
                || cur_caja_code.as_deref() == Some(cid_trim)
                || cur_caja_code.as_deref() == Some(resolved_code.as_str());

            if is_current_terminal {
                // Los movimientos históricos en esta terminal con caja_id NULL pertenecen a esta caja
                conditions.push("(m.caja_id = ? OR m.caja_code = ? OR m.reference LIKE ? OR m.reference LIKE ? OR (m.caja_id IS NULL AND m.caja_code IS NULL))");
            } else {
                conditions.push("(m.caja_id = ? OR m.caja_code = ? OR m.reference LIKE ? OR m.reference LIKE ?)");
            }
            params_vec.push(cid_trim.to_string().into());
            params_vec.push(resolved_code.clone().into());
            params_vec.push(format!("{}-%", resolved_code).into());
            params_vec.push(format!("NC-{}-%", resolved_code).into());
        }
    }

    // Filtros temporales
    match target_preset.as_deref() {
        Some("today") => {
            conditions.push("date(m.created_at, 'localtime') = date('now', 'localtime')");
        }
        Some("week") => {
            conditions.push("date(m.created_at, 'localtime') >= date('now', 'localtime', 'weekday 0', '-6 days')");
        }
        Some("month") => {
            conditions.push("date(m.created_at, 'localtime') >= date('now', 'localtime', 'start of month')");
        }
        Some("custom") | None => {
            if let Some(ref from) = target_from_date {
                if !from.trim().is_empty() {
                    let from_val = if from.len() == 10 {
                        format!("{} 00:00:00", from)
                    } else {
                        from.clone()
                    };
                    conditions.push("m.created_at >= ?");
                    params_vec.push(from_val.into());
                }
            }
            if let Some(ref to) = target_to_date {
                if !to.trim().is_empty() {
                    let to_val = if to.len() == 10 {
                        format!("{} 23:59:59", to)
                    } else {
                        to.clone()
                    };
                    conditions.push("m.created_at <= ?");
                    params_vec.push(to_val.into());
                }
            }
        }
        _ => {}
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    let sql = format!(
        "SELECT m.id, m.product_id, p.name, p.sku, m.kind, m.quantity, \
                m.reference, m.user_id, COALESCE(datetime(m.created_at, 'localtime'), m.created_at), \
                m.warehouse_id, w.code, w.name, \
                COALESCE(m.balance_before, 0.0), COALESCE(m.balance_after, 0.0), COALESCE(m.unit_cost_cents, 0), \
                COALESCE(m.caja_id, pt.id, (SELECT value FROM settings WHERE key = 'caja_id')), \
                COALESCE(m.caja_code, pt.code, (SELECT value FROM settings WHERE key = 'caja_codigo')), \
                COALESCE(m.caja_name, pt.name, (SELECT value FROM settings WHERE key = 'caja_nombre')) \
         FROM inventory_movements m \
         LEFT JOIN products p ON p.id = m.product_id \
         LEFT JOIN warehouses w ON w.id = m.warehouse_id \
         LEFT JOIN pos_terminals pt ON pt.id = m.caja_id OR pt.code = m.caja_code \
         {where_clause} \
         ORDER BY m.id DESC LIMIT ? OFFSET ?"
    );

    params_vec.push(max_rows.into());
    params_vec.push(offset.into());

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params_vec), |r| {
        Ok(InventoryMovementDto {
            id: r.get(0)?,
            product_id: r.get(1)?,
            product_name: r.get(2)?,
            product_sku: r.get(3)?,
            kind: r.get(4)?,
            quantity: r.get(5)?,
            reference: r.get(6)?,
            user_id: r.get(7)?,
            created_at: r.get(8)?,
            warehouse_id: r.get(9)?,
            warehouse_code: r.get(10)?,
            warehouse_name: r.get(11)?,
            balance_before: r.get(12)?,
            balance_after: r.get(13)?,
            unit_cost_cents: r.get(14)?,
            caja_id: r.get(15)?,
            caja_code: r.get(16)?,
            caja_name: r.get(17)?,
        })
    })?;

    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Lista todas las etiquetas maestras activas.
#[tauri::command]
pub fn list_product_tags(db: State<'_, Db>) -> AppResult<Vec<ProductTag>> {
    let conn = db.read_conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, name, color_hex, active FROM product_tags WHERE active = 1 ORDER BY name ASC"
    )?;
    let rows = stmt.query_map([], |r| {
        let active_int: i64 = r.get(3)?;
        Ok(ProductTag {
            id: r.get(0)?,
            name: r.get(1)?,
            color_hex: r.get(2)?,
            active: active_int != 0,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Calcula las facetas de etiquetas contextuales para los productos que coinciden con
/// la categoría/subcategoría, tipo y texto de búsqueda activos (Búsqueda Facetada Contextual).
/// Solo retorna etiquetas que existen realmente en esos productos, ordenadas por frecuencia.
pub(crate) fn list_contextual_tags_in_conn(
    conn: &rusqlite::Connection,
    input: ContextualTagsInput,
) -> AppResult<Vec<ContextualTagFacet>> {
    use std::collections::{HashMap, HashSet};

    // 1. Cargar mapa de etiquetas maestras para preservar nombre canónico y color
    let mut master_tags: HashMap<String, (String, String)> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT name, color_hex FROM product_tags WHERE active = 1",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows.flatten() {
            let clean = row.0.trim().trim_start_matches('#').trim();
            if !clean.is_empty() {
                let norm = crate::db::normalize_search_text(clean);
                master_tags.insert(norm, (clean.to_string(), row.1));
            }
        }
    }

    // 2. Construir condiciones WHERE espejo de `search_products_paged` (sin filtro de tag)
    let mut conditions = vec![
        "p.active = 1".to_string(),
        "p.tags IS NOT NULL".to_string(),
        "TRIM(p.tags) != ''".to_string(),
    ];
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(ref q) = input.query {
        let q_trimmed = q.trim();
        if !q_trimmed.is_empty() {
            append_product_text_search_filter(q_trimmed, true, &mut conditions, &mut params_vec);
        }
    }

    if let Some(ref cat) = input.category {
        let cat_trimmed = cat.trim();
        if !cat_trimmed.is_empty() && cat_trimmed != "all" {
            let norm_cat = crate::db::normalize_search_text(cat_trimmed);
            conditions.push(
                "(pos_norm(c.name) = ? OR c.name = ? COLLATE NOCASE OR c.parent_id IN (SELECT id FROM categories WHERE pos_norm(name) = ? OR name = ? COLLATE NOCASE))".to_string(),
            );
            params_vec.push(norm_cat.clone().into());
            params_vec.push(cat_trimmed.to_string().into());
            params_vec.push(norm_cat.into());
            params_vec.push(cat_trimmed.to_string().into());
        }
    }

    match input.type_filter.as_deref().unwrap_or("all") {
        "products" => conditions.push("p.is_service = 0 AND p.is_bundle = 0".to_string()),
        "services" => conditions.push("p.is_service = 1".to_string()),
        "bundles" => conditions.push("p.is_bundle = 1".to_string()),
        _ => {}
    }

    let where_sql = conditions.join(" AND ");
    let sql = format!("SELECT p.tags FROM {PRODUCT_FROM} WHERE {where_sql}");

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params_vec.iter()), |r| {
        r.get::<_, String>(0)
    })?;

    // 3. Contar productos únicos por etiqueta normalizada
    let mut counts: HashMap<String, (String, String, i64)> = HashMap::new();
    for raw_tags in rows.flatten() {
        let tokens = crate::db::split_tag_tokens(&raw_tags);
        let mut seen_in_product: HashSet<String> = HashSet::new();
        for tok in tokens {
            let norm = crate::db::normalize_search_text(&tok);
            if norm.is_empty() || !seen_in_product.insert(norm.clone()) {
                continue;
            }
            let entry = counts.entry(norm.clone()).or_insert_with(|| {
                if let Some((canonical_name, color_hex)) = master_tags.get(&norm) {
                    (canonical_name.clone(), color_hex.clone(), 0)
                } else {
                    (tok.clone(), "#3b82f6".to_string(), 0)
                }
            });
            entry.2 += 1;
        }
    }

    let mut facets: Vec<ContextualTagFacet> = counts
        .into_values()
        .map(|(name, color_hex, count)| ContextualTagFacet {
            name,
            color_hex,
            count,
        })
        .collect();

    facets.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(facets)
}

/// Comando IPC: Lista las etiquetas contextuales disponibles para la búsqueda/categoría actual.
#[tauri::command]
pub fn list_contextual_tags(
    db: State<'_, Db>,
    input: ContextualTagsInput,
) -> AppResult<Vec<ContextualTagFacet>> {
    let conn = db.read_conn()?;
    list_contextual_tags_in_conn(&conn, input)
}

/// Crea una nueva etiqueta maestra.
#[tauri::command]
pub fn create_product_tag(db: State<'_, Db>, name: String, color_hex: String) -> AppResult<ProductTag> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(AppError::Validation("El nombre de la etiqueta no puede estar vacío".into()));
    }
    let clean_color = if color_hex.trim().is_empty() {
        "#6366f1".to_string()
    } else {
        color_hex.trim().to_string()
    };

    let conn = db.conn()?;
    conn.execute(
        "INSERT INTO product_tags (name, color_hex, active) VALUES (?1, ?2, 1) \
         ON CONFLICT(name) DO UPDATE SET color_hex = ?2, active = 1",
        params![clean_name, clean_color],
    )?;
    let id = conn.last_insert_rowid();

    Ok(ProductTag {
        id,
        name: clean_name.to_string(),
        color_hex: clean_color,
        active: true,
    })
}

/// Actualiza el nombre o color de una etiqueta maestra.
#[tauri::command]
pub fn update_product_tag(db: State<'_, Db>, id: i64, name: String, color_hex: String) -> AppResult<ProductTag> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(AppError::Validation("El nombre de la etiqueta no puede estar vacío".into()));
    }
    let clean_color = if color_hex.trim().is_empty() {
        "#6366f1".to_string()
    } else {
        color_hex.trim().to_string()
    };

    let conn = db.conn()?;
    let affected = conn.execute(
        "UPDATE product_tags SET name = ?1, color_hex = ?2 WHERE id = ?3",
        params![clean_name, clean_color, id],
    )?;
    if affected == 0 {
        return Err(AppError::Validation(format!("Etiqueta con ID {} no encontrada", id)));
    }

    Ok(ProductTag {
        id,
        name: clean_name.to_string(),
        color_hex: clean_color,
        active: true,
    })
}

/// Elimina (borra) una etiqueta maestra.
#[tauri::command]
pub fn delete_product_tag(db: State<'_, Db>, id: i64) -> AppResult<()> {
    let conn = db.conn()?;
    conn.execute(
        "DELETE FROM product_tags WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

/// Obtiene la lista de componentes de un producto compuesto (combo/kit).
#[tauri::command]
pub fn get_product_components(db: State<'_, Db>, parent_id: i64) -> AppResult<Vec<ProductComponentDto>> {
    let conn = db.read_conn()?;
    Ok(query_product_components(&conn, parent_id)?)
}

/// Guarda o reemplaza los componentes de un producto compuesto (combo/kit).
#[tauri::command]
pub fn save_product_components(
    db: State<'_, Db>,
    parent_id: i64,
    components: Vec<SaveProductComponentItem>,
) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;

    let (is_bundle, parent_price_cents, parent_name): (i64, i64, String) = tx
        .query_row(
            "SELECT is_bundle, price_cents, name FROM products WHERE id = ?1",
            params![parent_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| AppError::Validation(format!("Producto padre con ID {} no encontrado", parent_id)))?;

    if is_bundle == 1 && components.is_empty() {
        return Err(AppError::Validation(
            "Un producto compuesto debe tener al menos un producto componente".into(),
        ));
    }

    // Consolidar/validar componentes únicos y calcular el costo total de los productos hijos
    let mut unique_components: Vec<(i64, f64, i64)> = Vec::new();
    let mut total_bundle_cost_cents: i64 = 0;

    for (idx, comp) in components.iter().enumerate() {
        if comp.child_product_id == parent_id {
            return Err(AppError::Validation("Un producto no puede ser componente de sí mismo".into()));
        }
        if comp.quantity <= 0.0 {
            return Err(AppError::Validation("La cantidad del componente debe ser mayor a cero".into()));
        }
        if unique_components.iter().any(|(cid, _, _)| *cid == comp.child_product_id) {
            return Err(AppError::Validation(
                "No se puede agregar el mismo producto más de una vez al producto compuesto; edite su cantidad directamente.".into(),
            ));
        }

        let (child_name, child_cost_cents, child_is_bundle, child_stock, child_is_service): (String, i64, i64, f64, i64) = tx
            .query_row(
                "SELECT name, cost_cents, is_bundle, stock, is_service FROM products WHERE id = ?1 AND active = 1",
                params![comp.child_product_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(|_| AppError::Validation(format!("El producto componente (ID {}) no existe o está inactivo", comp.child_product_id)))?;

        if child_is_bundle != 0 {
            return Err(AppError::Validation(format!(
                "El producto '{}' ya es un producto compuesto. Agregue únicamente productos simples como componentes.",
                child_name
            )));
        }

        if child_is_service == 0 && (child_stock <= 0.0 || child_stock + 1e-9 < comp.quantity) {
            return Err(AppError::Validation(format!(
                "No se puede registrar el producto '{}' en el producto compuesto porque no tiene inventario suficiente (Disponible: {}, Requerido: {})",
                child_name, child_stock, comp.quantity
            )));
        }

        total_bundle_cost_cents += (child_cost_cents as f64 * comp.quantity).round() as i64;
        let order = comp.order_index.unwrap_or(idx as i64);
        unique_components.push((comp.child_product_id, comp.quantity, order));
    }

    if !unique_components.is_empty() && parent_price_cents < total_bundle_cost_cents {
        return Err(AppError::Validation(format!(
            "El precio de venta del producto compuesto '{}' (${:.2}) nunca puede ser menor al costo total de sus productos (${:.2})",
            parent_name,
            parent_price_cents as f64 / 100.0,
            total_bundle_cost_cents as f64 / 100.0
        )));
    }

    let should_be_bundle = if !unique_components.is_empty() { 1 } else { is_bundle };
    tx.execute(
        "UPDATE products SET is_bundle = ?1, cost_cents = ?2, allow_negative_stock = 0, needs_erp_upload = 1, updated_at = datetime('now') WHERE id = ?3",
        params![should_be_bundle, total_bundle_cost_cents, parent_id],
    )?;

    tx.execute("DELETE FROM product_components WHERE parent_product_id = ?1", params![parent_id])?;

    let mut insert_stmt = tx.prepare(
        "INSERT INTO product_components (parent_product_id, child_product_id, quantity, order_index) \
         VALUES (?1, ?2, ?3, ?4)",
    )?;

    for (child_product_id, quantity, order) in unique_components {
        insert_stmt.execute(params![parent_id, child_product_id, quantity, order])?;
    }

    drop(insert_stmt);
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inventory_manual_adjustment_kardex_and_prevent_negative() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'admin1', 'Admin Inventario', 'admin', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (100, 'KARDEX-01', '7709991', 'Producto Kardex', 'UND', 500000, 300000, 10.0, 0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // 1. Ajustar stock de 10.0 a 25.0 (+15.0 unidades)
        let updated = adjust_stock_in_conn(
            &mut conn,
            StockAdjustmentInput {
                product_id: 100,
                new_stock: 25.0,
                reason: "Conteo físico inicial".into(),
                user_id: Some(1),
                warehouse_id: None,
            },
        )
        .unwrap();
        assert!((updated.stock - 25.0).abs() < 1e-6);

        // Verificar movimiento en inventory_movements (+15.0) y flag needs_erp_upload = 1
        let (mov_qty, mov_ref, bal_before, bal_after): (f64, String, f64, f64) = conn
            .query_row(
                "SELECT quantity, reference, balance_before, balance_after FROM inventory_movements WHERE product_id = 100 ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert!((mov_qty - 15.0).abs() < 1e-6);
        assert_eq!(mov_ref, "Conteo físico inicial");
        assert!((bal_before - 10.0).abs() < 1e-6);
        assert!((bal_after - 25.0).abs() < 1e-6);

        let sync_queue_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_queue WHERE entity_type = 'inventory_movement'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sync_queue_count, 1, "Debe encolar el delta de movimiento en sync_queue");

        // 2. Intentar ajustar a stock negativo (-5.0) debe ser bloqueado
        let neg_err = adjust_stock_in_conn(
            &mut conn,
            StockAdjustmentInput {
                product_id: 100,
                new_stock: -5.0,
                reason: "Error digitación".into(),
                user_id: Some(1),
                warehouse_id: None,
            },
        );
        assert!(neg_err.is_err(), "No debe permitir existencia negativa");
    }

    #[test]
    fn test_search_products_case_and_accent_insensitive_matching() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::register_custom_functions(&conn).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (101, 'SKU-LECHE-1', '7702495110310', 'DOÑA LECHE 1000ML', 'pza', 490000, 430000, 15.0, 0, 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO products (id, sku, barcode, name, unit, price_cents, cost_cents, stock, is_service, controls_stock, active)
             VALUES (102, 'SKU-CAFE-1', '7702495110999', 'CAFÉ SELLO ROJO 500G', 'pza', 1800000, 1400000, 20.0, 0, 1, 1)",
            [],
        )
        .unwrap();

        let norm_search = |q: &str| -> Vec<i64> {
            let norm_pattern = format!("%{}%", crate::db::normalize_search_text(q.trim()));
            let mut stmt = conn
                .prepare(
                    "SELECT id FROM products WHERE active = 1 AND (\
                        pos_norm(name) LIKE ?1 OR pos_norm(sku) LIKE ?1 OR pos_norm(barcode) LIKE ?1\
                    )",
                )
                .unwrap();
            let rows = stmt.query_map(params![norm_pattern], |r| r.get(0)).unwrap();
            rows.filter_map(Result::ok).collect()
        };

        // Búsquedas de DOÑA LECHE con minúsculas, mayúsculas, combinadas y sin tilde (n)
        assert_eq!(norm_search("doña"), vec![101]);
        assert_eq!(norm_search("DOÑA"), vec![101]);
        assert_eq!(norm_search("dOÑA"), vec![101]);
        assert_eq!(norm_search("dona"), vec![101]);
        assert_eq!(norm_search("leche"), vec![101]);
        assert_eq!(norm_search("LECHE"), vec![101]);

        // Búsquedas de CAFÉ con tilde, sin tilde, minúsculas y mayúsculas
        assert_eq!(norm_search("cafe"), vec![102]);
        assert_eq!(norm_search("café"), vec![102]);
        assert_eq!(norm_search("CAFÉ"), vec![102]);
        assert_eq!(norm_search("CAFE"), vec![102]);
        assert_eq!(norm_search("sello"), vec![102]);
    }

    #[test]
    fn test_contextual_tags_filter_by_category_and_exact_tag_match() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::register_custom_functions(&conn).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        // Categorías: Despensa (padre) -> Panadería (hija), y Bebidas (padre)
        conn.execute("INSERT INTO categories (id, name, parent_id, active) VALUES (1, 'Despensa y Mercado', NULL, 1)", []).unwrap();
        conn.execute("INSERT INTO categories (id, name, parent_id, active) VALUES (2, 'Panadería', 1, 1)", []).unwrap();
        conn.execute("INSERT INTO categories (id, name, parent_id, active) VALUES (3, 'Lácteos', 1, 1)", []).unwrap();
        conn.execute("INSERT INTO categories (id, name, parent_id, active) VALUES (4, 'Bebidas', NULL, 1)", []).unwrap();

        // Etiquetas maestras
        conn.execute("INSERT INTO product_tags (name, color_hex, active) VALUES ('Alfajor', '#f59e0b', 1)", []).unwrap();
        conn.execute("INSERT INTO product_tags (name, color_hex, active) VALUES ('Pan', '#10b981', 1)", []).unwrap();
        conn.execute("INSERT INTO product_tags (name, color_hex, active) VALUES ('Fría', '#06b6d4', 1)", []).unwrap();

        // Productos en Panadería
        conn.execute(
            "INSERT INTO products (id, sku, name, category_id, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active, tags)
             VALUES (10, 'PAN-1', 'ALFAJOR DEL CERRO 85G', 2, 'pza', 480000, 300000, 12.0, 0, 0, 1, 1, 'Alfajor, Dulce')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO products (id, sku, name, category_id, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active, tags)
             VALUES (11, 'PAN-2', 'ALFAJOR BLANCO 40G', 2, 'pza', 300000, 200000, 9.0, 0, 0, 1, 1, '#alfajor; #pan')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO products (id, sku, name, category_id, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active, tags)
             VALUES (12, 'PAN-3', 'EMPANADA DE POLLO', 2, 'pza', 250000, 150000, 5.0, 0, 0, 1, 1, 'Empanada')",
            [],
        ).unwrap();
        // Producto en Lácteos (hermana dentro de Despensa)
        conn.execute(
            "INSERT INTO products (id, sku, name, category_id, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active, tags)
             VALUES (13, 'LAC-1', 'LECHE ENTERA', 3, 'pza', 450000, 350000, 10.0, 0, 0, 1, 1, 'Deslactosada')",
            [],
        ).unwrap();
        // Producto en Bebidas (otra categoría)
        conn.execute(
            "INSERT INTO products (id, sku, name, category_id, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active, tags)
             VALUES (14, 'BEB-1', 'GASEOSA 400ML', 4, 'pza', 350000, 250000, 20.0, 0, 0, 1, 1, 'Fría')",
            [],
        ).unwrap();

        // 1. Al filtrar por Panadería, solo deben aparecer etiquetas de Panadería (NO Fría ni Deslactosada)
        let panaderia_facets = list_contextual_tags_in_conn(
            &conn,
            ContextualTagsInput {
                category: Some("Panadería".into()),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(panaderia_facets.len(), 4);
        assert_eq!(panaderia_facets[0].name, "Alfajor");
        assert_eq!(panaderia_facets[0].count, 2);
        assert_eq!(panaderia_facets[0].color_hex, "#f59e0b");
        assert!(!panaderia_facets.iter().any(|f| f.name == "Fría"));
        assert!(!panaderia_facets.iter().any(|f| f.name == "Deslactosada"));

        // 2. Al filtrar por categoría padre Despensa y Mercado, incluye Panadería + Lácteos, pero NO Bebidas
        let despensa_facets = list_contextual_tags_in_conn(
            &conn,
            ContextualTagsInput {
                category: Some("Despensa y Mercado".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(despensa_facets.iter().any(|f| f.name == "Alfajor" && f.count == 2));
        assert!(despensa_facets.iter().any(|f| f.name == "Deslactosada" && f.count == 1));
        assert!(!despensa_facets.iter().any(|f| f.name == "Fría"));

        // 3. pos_has_tag debe evitar falsos positivos ('Pan' NO debe coincidir con 'Empanada')
        let matched_ids: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT id FROM products WHERE pos_has_tag(tags, 'Pan') = 1 ORDER BY id ASC")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .filter_map(Result::ok)
                .collect()
        };
        assert_eq!(matched_ids, vec![11], "Solo PAN-2 tiene la etiqueta exacta Pan; PAN-3 (Empanada) no debe coincidir");
    }

    #[test]
    fn test_search_products_paged_hide_out_of_stock_handles_physical_services_and_bundles() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let conn = db.conn().unwrap();

        // 1. Físico con stock (visible siempre)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (101, 'BEB-1', 'CANADA DRY 1.5L', 'pza', 500000, 350000, 23.0, 0, 0, 1, 1)",
            [],
        ).unwrap();
        // 2. Físico agotado (oculto cuando hide_out_of_stock = true)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (102, 'BEB-2', 'CANADA DRY 1.75L', 'pza', 300000, 200000, 0.0, 0, 0, 1, 1)",
            [],
        ).unwrap();
        // 3. Servicio con stock 0 (visible siempre)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (103, 'SRV-1', 'CANADA DOMICILIO', 'srv', 400000, 0, 0.0, 1, 0, 0, 1)",
            [],
        ).unwrap();
        // 4. Físico sin control de stock (visible siempre)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (104, 'GEN-1', 'CANADA BOLSA', 'pza', 10000, 5000, 0.0, 0, 0, 0, 1)",
            [],
        ).unwrap();
        // 5. Combo agotado (requiere 2x BEB-2 que tiene 0)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (105, 'CMB-1', 'CANADA COMBO AGOTADO', 'pza', 550000, 400000, 0.0, 0, 1, 1, 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO product_components (parent_product_id, child_product_id, quantity, order_index)
             VALUES (105, 102, 2.0, 0)",
            [],
        ).unwrap();
        // 6. Combo disponible (requiere 2x BEB-1 que tiene 23)
        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES (106, 'CMB-2', 'CANADA COMBO DISPONIBLE', 'pza', 900000, 700000, 0.0, 0, 1, 1, 1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO product_components (parent_product_id, child_product_id, quantity, order_index)
             VALUES (106, 101, 2.0, 0)",
            [],
        ).unwrap();

        // Con hide_out_of_stock = false: aparecen los 6, y out_of_stock_count = 2 (102 y 105)
        let res_all = search_products_paged_in_conn(
            &conn,
            ProductSearchPagedInput {
                query: Some("canada".into()),
                hide_out_of_stock: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res_all.total_count, 6);
        assert_eq!(res_all.out_of_stock_count, 2);

        // Con hide_out_of_stock = true: aparecen 4 (101, 103, 104, 106) y out_of_stock_count sigue siendo 2
        let res_in_stock = search_products_paged_in_conn(
            &conn,
            ProductSearchPagedInput {
                query: Some("canada".into()),
                hide_out_of_stock: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res_in_stock.total_count, 4);
        assert_eq!(res_in_stock.out_of_stock_count, 2);
        let ids: Vec<i64> = res_in_stock.items.iter().map(|p| p.id).collect();
        assert!(ids.contains(&101));
        assert!(!ids.contains(&102));
        assert!(ids.contains(&103));
        assert!(ids.contains(&104));
        assert!(!ids.contains(&105));
        assert!(ids.contains(&106));
    }

    #[test]
    fn test_search_products_multiword_percent_wildcard() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let conn = db.conn().unwrap();

        conn.execute(
            "INSERT INTO products (id, sku, name, unit, price_cents, cost_cents, stock, is_service, is_bundle, controls_stock, active)
             VALUES
             (201, 'JAB-1', '3D EUCALIPTO/LIMÓN 125g', 'pza', 150000, 100000, 5.0, 0, 0, 1, 1),
             (202, 'JAB-2', '3D BICARBONATO ALOE 125g', 'pza', 150000, 100000, 5.0, 0, 0, 1, 1),
             (203, 'BEB-9', 'COCA COLA 600ML RETORNABLE', 'pza', 300000, 200000, 10.0, 0, 0, 1, 1)",
            [],
        )
        .unwrap();

        // Varias palabras con `%` en cualquier orden y sin tildes
        let res1 = search_products_paged_in_conn(
            &conn,
            ProductSearchPagedInput {
                query: Some("limon%3d".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res1.total_count, 1);
        assert_eq!(res1.items[0].id, 201);

        // Tres tokens separados por `%`
        let res2 = search_products_paged_in_conn(
            &conn,
            ProductSearchPagedInput {
                query: Some("coca%600%ret".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res2.total_count, 1);
        assert_eq!(res2.items[0].id, 203);
    }
}



