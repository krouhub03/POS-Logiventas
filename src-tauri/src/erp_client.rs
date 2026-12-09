use rusqlite::{params, Connection};
use std::sync::OnceLock;
use std::time::Duration;

pub const DEFAULT_ERP_URL: &str = "https://metahabi.com";
pub const POS_USER_AGENT: &str = "Metahabi-POS/0.2 (Windows; Desktop)";

static SHARED_HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// Configuración determinista de conexión hacia el ERP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErpConfig {
    pub base_url: String,
    pub token: String,
}

impl ErpConfig {
    pub fn has_token(&self) -> bool {
        !self.token.is_empty()
    }

    pub fn endpoint(&self, path: &str) -> String {
        let base = self.base_url.trim_end_matches('/');
        let clean_path = path.trim_start_matches('/');
        format!("{base}/{clean_path}")
    }
}

/// Cliente HTTP unificado con connection pooling compartido para toda la app Tauri.
/// Se registra en `lib.rs` vía `app.manage(ErpClient::new())`.
#[derive(Clone)]
pub struct ErpClient {
    inner: reqwest::Client,
}

impl ErpClient {
    pub fn new() -> Self {
        Self {
            inner: Self::shared().clone(),
        }
    }

    pub fn shared() -> &'static reqwest::Client {
        SHARED_HTTP_CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(POS_USER_AGENT)
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .pool_max_idle_per_host(8)
                .build()
                .expect("No se pudo inicializar el cliente HTTP compartido de Metahabi POS")
        })
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.inner
    }
}

impl Default for ErpClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Lee un parámetro no vacío desde la tabla `settings`.
/// Para secretos sensibles (`terminal_token`, `erp_api_token`), descifra transparentemente DPAPI.
pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    let raw = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .filter(|s| !s.is_empty())?;

    if crate::security::is_secret_setting_key(key) {
        crate::security::unprotect_secret(&raw)
    } else {
        Some(raw)
    }
}

/// Guarda o actualiza un parámetro en la tabla `settings`.
/// Para secretos sensibles (`terminal_token`, `erp_api_token`), cifra automáticamente con DPAPI.
pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    let stored = if crate::security::is_secret_setting_key(key) && !value.is_empty() {
        crate::security::protect_secret(value)
    } else {
        value.to_string()
    };

    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![key, stored],
    )?;
    Ok(())
}

/// Resuelve la configuración del ERP de forma determinista:
/// - URL: `erp_url` -> `erp_api_url` -> `"https://metahabi.com"` (con política estricta HTTPS/dominio en producción)
/// - Token: `terminal_token` -> `erp_api_token` -> `""` (descifrado vía DPAPI)
pub fn resolve_erp_config(conn: &Connection) -> ErpConfig {
    let raw_base_url = get_setting(conn, "erp_url")
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            get_setting(conn, "erp_api_url")
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| DEFAULT_ERP_URL.to_string());

    let base_url = crate::security::enforce_erp_url_policy(&raw_base_url, cfg!(not(debug_assertions)));

    let token = get_setting(conn, "terminal_token")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            get_setting(conn, "erp_api_token")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    ErpConfig { base_url, token }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn
    }

    #[test]
    fn resolve_erp_config_precedence_and_defaults() {
        let conn = setup_db();

        // 1. Default oficial cuando no hay settings (limpiamos erp_url si la migración puso algo)
        conn.execute("DELETE FROM settings WHERE key IN ('erp_url', 'erp_api_url', 'terminal_token', 'erp_api_token')", [])
            .unwrap();
        let cfg = resolve_erp_config(&conn);
        assert_eq!(cfg.base_url, "https://metahabi.com");
        assert_eq!(cfg.token, "");
        assert!(!cfg.has_token());

        // 2. Fallback a erp_api_url y erp_api_token
        set_setting(&conn, "erp_api_url", "https://fallback.metahabi.com/").unwrap();
        set_setting(&conn, "erp_api_token", "tok_legacy").unwrap();
        let cfg = resolve_erp_config(&conn);
        assert_eq!(cfg.base_url, "https://fallback.metahabi.com");
        assert_eq!(cfg.token, "tok_legacy");
        assert!(cfg.has_token());
        assert_eq!(
            cfg.endpoint("/api/pos/v1/sync/ventas"),
            "https://fallback.metahabi.com/api/pos/v1/sync/ventas"
        );

        // 3. Prioridad a erp_url y terminal_token sobre fallbacks
        set_setting(&conn, "erp_url", "https://tienda.metahabi.com/").unwrap();
        set_setting(&conn, "terminal_token", "tok_primary").unwrap();
        let cfg = resolve_erp_config(&conn);
        assert_eq!(cfg.base_url, "https://tienda.metahabi.com");
        assert_eq!(cfg.token, "tok_primary");
    }
}
