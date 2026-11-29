pub mod migrations;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{Connection, OpenFlags};

use crate::error::{AppError, AppResult};

/// Normaliza un texto para búsqueda en SQLite:
/// Convierte a minúsculas Unicode y remueve tildes / diacríticos
/// (á->a, é->e, í->i, ó->o, ú->u, ü->u, ñ->n).
/// Esto garantiza que búsquedas como "doña", "DOÑA", "dOÑA" o "dona"
/// encuentren siempre el producto sin importar mayúsculas, minúsculas o tildes.
pub fn normalize_search_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        for lc in c.to_lowercase() {
            match lc {
                'á' | 'à' | 'ä' | 'â' | 'ã' | 'ā' => out.push('a'),
                'é' | 'è' | 'ë' | 'ê' | 'ē' => out.push('e'),
                'í' | 'ì' | 'ï' | 'î' | 'ī' => out.push('i'),
                'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ō' => out.push('o'),
                'ú' | 'ù' | 'ü' | 'û' | 'ū' => out.push('u'),
                'ñ' => out.push('n'),
                other => out.push(other),
            }
        }
    }
    out
}

/// Registra funciones escalares personalizadas en SQLite (ej. normalización Unicode).
pub fn register_custom_functions(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "pos_norm",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let val: Option<String> = ctx.get(0)?;
            Ok(val.map(|s| normalize_search_text(&s)).unwrap_or_default())
        },
    )?;
    Ok(())
}

/// Estado global con las conexiones SQLite (escritura + lectura concurrente WAL),
/// administrado por Tauri (`app.manage`).
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    read_conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

impl Db {
    /// Abre (o crea) la base de datos en `path`, configura pragmas y aplica migraciones.
    /// Para bases en disco abre además una conexión dedicada de solo lectura (`read_conn`)
    /// aprovechando SQLite WAL para evitar contención en mostrador durante sincronizaciones.
    /// Si `path` es `:memory:`, ambas referencias comparten la misma conexión.
    pub fn open(path: &Path) -> AppResult<Self> {
        let is_memory = path.to_str() == Some(":memory:");
        if !is_memory {
            if let Some(dir) = path.parent() {
                if !dir.as_os_str().is_empty() {
                    std::fs::create_dir_all(dir)?;
                }
            }
        }

        let mut conn = Connection::open(path)?;
        register_custom_functions(&conn)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        if !is_memory {
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
        conn.busy_timeout(std::time::Duration::from_secs(5))?;

        migrations::run(&mut conn)?;

        let conn_arc = Arc::new(Mutex::new(conn));
        let read_conn_arc = if is_memory {
            Arc::clone(&conn_arc)
        } else {
            let rconn = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            register_custom_functions(&rconn)?;
            rconn.pragma_update(None, "query_only", true)?;
            rconn.busy_timeout(std::time::Duration::from_secs(5))?;
            Arc::new(Mutex::new(rconn))
        };

        Ok(Self {
            conn: conn_arc,
            read_conn: read_conn_arc,
            path: path.to_path_buf(),
        })
    }

    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| AppError::Lock)
    }

    /// Obtiene la conexión dedicada de solo lectura (SQLite WAL).
    /// Permite ejecutar lecturas de mostrador sin bloquearse mientras el daemon de sync escribe.
    pub fn read_conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.read_conn.lock().map_err(|_| AppError::Lock)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schema_version(&self) -> AppResult<i64> {
        let conn = self.read_conn()?;
        Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wal_read_conn_allows_concurrent_reads_and_blocks_writes() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "pos_wal_read_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let db_path = tmp_dir.join("test_wal.db");
        let db = Db::open(&db_path).expect("open file db");

        // Mantener el lock de escritura mientras leemos por read_conn()
        let write_guard = db.conn().expect("lock write conn");
        write_guard
            .execute(
                "INSERT INTO products (sku, name, price_cents, cost_cents, stock, active)
                 VALUES ('WAL-01', 'Café Molido', 500000, 300000, 10.0, 1)",
                [],
            )
            .expect("insert via write conn");

        let read_guard = db.read_conn().expect("lock read conn concurrently");
        let found: String = read_guard
            .query_row(
                "SELECT name FROM products WHERE pos_norm(name) LIKE '%cafe%'",
                [],
                |r| r.get(0),
            )
            .expect("read via read_conn with pos_norm");
        assert_eq!(found, "Café Molido");

        // Escritura en read_conn debe fallar (SQLITE_OPEN_READ_ONLY + query_only=ON)
        let write_attempt = read_guard.execute(
            "INSERT INTO settings (key, value) VALUES ('should_fail', '1')",
            [],
        );
        assert!(write_attempt.is_err(), "read_conn no debe permitir escrituras");

        drop(read_guard);
        drop(write_guard);
        drop(db);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn memory_db_shares_connection_safely() {
        let db = Db::open(Path::new(":memory:")).expect("open memory db");
        let version = db.schema_version().expect("schema version");
        assert!(version > 0);
    }
}
