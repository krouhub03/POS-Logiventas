use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::State;

use crate::db::Db;
use crate::erp_client::{get_setting, resolve_erp_config, set_setting, ErpClient};
use crate::error::AppResult;

#[derive(Serialize, Deserialize, Debug)]
pub struct PlanInfo {
    pub plan_type: String,               // "free" | "pro" | "enterprise"
    pub plan_expiration: Option<String>, // ISO-8601 date string
    pub plan_code: Option<String>,       // legacy code (e.g., "POS_FREE")
    pub version: String,
    pub permite_sync_cloud: bool,
    pub is_paired: bool,
}

/// Obtiene la información de licencia/plan almacenada en `settings`.
#[tauri::command]
pub fn get_plan_info(db: State<'_, Db>) -> AppResult<PlanInfo> {
    let conn = db.conn()?;
    let plan_type = get_setting(&conn, "plan_type").unwrap_or_else(|| "free".to_string());
    let plan_expiration = get_setting(&conn, "plan_expiration");
    let plan_code = get_setting(&conn, "plan_codigo");
    let version = env!("CARGO_PKG_VERSION").to_string();
    let cfg = resolve_erp_config(&conn);
    let is_paired = cfg.has_token()
        && get_setting(&conn, "pairing_status").as_deref() == Some("linked");
    let permite_sync_cloud =
        is_paired && crate::commands::sync::is_cloud_sync_allowed(&conn);

    Ok(PlanInfo {
        plan_type,
        plan_expiration,
        plan_code,
        version,
        permite_sync_cloud,
        is_paired,
    })
}

/// Persiste metadatos del plan devueltos por `/api/pos/v1/license/validate` y retorna
/// `false` si el ERP reporta `data.activo == false` (suscripción suspendida/cancelada/vencida).
pub(crate) fn apply_license_response_in_conn(
    conn: &rusqlite::Connection,
    body: &serde_json::Value,
) -> bool {
    let data = body.get("data");

    if let Some(plan_obj) = data.and_then(|d| d.get("plan")) {
        if let Some(tipo) = plan_obj.get("tipo").and_then(|t| t.as_str()) {
            let _ = set_setting(conn, "plan_type", tipo);
        }
        if let Some(codigo) = plan_obj.get("codigo").and_then(|c| c.as_str()) {
            let _ = set_setting(conn, "plan_codigo", codigo);
        }
        if let Some(exp) = plan_obj.get("expiracion").and_then(|e| e.as_str()) {
            let _ = set_setting(conn, "plan_expiration", exp);
        }
        if let Some(permite_sync) = plan_obj
            .get("permiteSyncCloud")
            .and_then(|v| v.as_bool())
            .or_else(|| {
                plan_obj
                    .get("limites")
                    .and_then(|l| l.get("permiteSyncCloud"))
                    .and_then(|v| v.as_bool())
            })
        {
            let _ = set_setting(conn, "permite_sync_cloud", if permite_sync { "1" } else { "0" });
        }
    }

    if let Some(activo) = data.and_then(|d| d.get("activo")).and_then(|v| v.as_bool()) {
        if !activo {
            return false;
        }
    }

    true
}

/// Valida que el token de la terminal siga activo y que el plan permita la operación.
/// Devuelve `true` si la licencia es válida; `false` si está revocada o caducada.
#[tauri::command]
pub async fn validate_license(
    db: State<'_, Db>,
    erp_client: State<'_, ErpClient>,
) -> AppResult<bool> {
    // 1. Extraer configuraciones necesarias liberando el MutexGuard antes del await
    let (cfg, plan_type, plan_expiration) = {
        let conn = db.conn()?;
        let cfg = resolve_erp_config(&conn);
        let plan_type = get_setting(&conn, "plan_type").unwrap_or_else(|| "free".to_string());
        let plan_expiration = get_setting(&conn, "plan_expiration");
        (cfg, plan_type, plan_expiration)
    };

    // Si la terminal no está vinculada, siempre se considera válida (modo offline-first)
    if !cfg.has_token() {
        return Ok(true);
    }

    let url = cfg.endpoint("/api/pos/v1/license/validate");

    // Intentar validación remota
    let remote_res = erp_client
        .client()
        .get(&url)
        .timeout(Duration::from_secs(5))
        .header("Authorization", format!("Bearer {}", cfg.token))
        .send()
        .await;

    // Si la llamada remota responde
    if let Ok(resp) = remote_res {
        let status = resp.status();
        if status.is_success() {
            if let Ok(body) = resp.json::<serde_json::Value>().await {
                if let Ok(conn) = db.conn() {
                    crate::security::record_erp_contact(&conn);
                    let is_active = apply_license_response_in_conn(&conn, &body);
                    return Ok(is_active);
                }
                if body.get("data").and_then(|d| d.get("activo")).and_then(|v| v.as_bool()) == Some(false) {
                    return Ok(false);
                }
            }
            return Ok(true);
        }

        // Si responde 401 o 403 explícito, la terminal o la licencia fueron suspendidas/revocadas
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Ok(false);
        }
    }

    // ---- Fallback offline ------------------------------------------------
    // Si la red no está disponible o el ERP da error 5xx, aplicamos política Offline-First:
    // El plan "free" es perpetuo a menos que tenga una fecha de expiración explícita configurada.
    if let Some(exp_str) = plan_expiration {
        if !exp_str.is_empty() {
            let conn = db.conn()?;
            let is_valid: bool = conn
                .query_row(
                    "SELECT datetime(?1) > datetime('now')",
                    rusqlite::params![exp_str],
                    |r| r.get(0),
                )
                .unwrap_or(false);

            return Ok(is_valid);
        }
    }

    // Si es plan free sin fecha de caducidad o planes pro/enterprise en offline:
    // Permitir operar localmente bajo el principio Offline-First
    let _ = plan_type;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn setup_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn
    }

    #[test]
    fn apply_license_response_persists_permite_sync_cloud_and_respects_activo() {
        let conn = setup_db();

        let body_free_active = serde_json::json!({
            "data": {
                "valido": true,
                "activo": true,
                "plan": {
                    "tipo": "free",
                    "codigo": "POS_FREE",
                    "expiracion": null,
                    "permiteSyncCloud": false
                }
            }
        });
        assert!(apply_license_response_in_conn(&conn, &body_free_active));
        assert_eq!(get_setting(&conn, "permite_sync_cloud").as_deref(), Some("0"));
        assert_eq!(get_setting(&conn, "plan_type").as_deref(), Some("free"));

        let body_suspended = serde_json::json!({
            "data": {
                "valido": true,
                "activo": false,
                "plan": {
                    "tipo": "pro",
                    "codigo": "PRO_COMERCIO",
                    "expiracion": "2026-01-01T00:00:00.000Z",
                    "permiteSyncCloud": true
                }
            }
        });
        assert!(!apply_license_response_in_conn(&conn, &body_suspended));
        assert_eq!(get_setting(&conn, "permite_sync_cloud").as_deref(), Some("1"));
        assert_eq!(get_setting(&conn, "plan_codigo").as_deref(), Some("PRO_COMERCIO"));
    }
}
