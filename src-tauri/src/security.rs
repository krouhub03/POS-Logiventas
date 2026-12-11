use base64::Engine;
use rusqlite::{params, Connection};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::erp_client::{get_setting, resolve_erp_config, set_setting, DEFAULT_ERP_URL};

pub const DPAPI_PREFIX: &str = "dpapi:v1:";
pub const DEFAULT_OFFLINE_TTL_HOURS: i64 = 72;

pub fn is_secret_setting_key(key: &str) -> bool {
    matches!(key, "terminal_token" | "erp_api_token")
}

/// Cifra un secreto sensible usando Windows DPAPI (`CryptProtectData`), atándolo al usuario/equipo Windows actual.
/// Si se copia `logiventa.db` a otro PC o usuario, el secreto no podrá descifrarse.
#[cfg(windows)]
pub fn protect_secret(plain: &str) -> String {
    if plain.is_empty() || plain.starts_with(DPAPI_PREFIX) {
        return plain.to_string();
    }

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    let mut input_bytes = plain.as_bytes().to_vec();
    let in_blob = DataBlob {
        cb_data: input_bytes.len() as u32,
        pb_data: input_bytes.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: core::ptr::null_mut(),
    };

    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            core::ptr::null(),
            core::ptr::null(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };

    if ok == 0 || out_blob.pb_data.is_null() || out_blob.cb_data == 0 {
        eprintln!("[security] Aviso: CryptProtectData falló; conservando valor sin cifrar.");
        return plain.to_string();
    }

    let cipher_slice = unsafe { core::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let encoded = base64::engine::general_purpose::STANDARD.encode(cipher_slice);
    unsafe {
        LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
    }

    format!("{DPAPI_PREFIX}{encoded}")
}

#[cfg(not(windows))]
pub fn protect_secret(plain: &str) -> String {
    plain.to_string()
}

/// Descifra un secreto protegido con DPAPI.
/// - Valores antiguos en texto plano (sin prefijo `dpapi:v1:`) se devuelven por compatibilidad.
/// - Valores `dpapi:v1:` corruptos o copiados de otro equipo fallan cerrado (`None`).
#[cfg(windows)]
pub fn unprotect_secret(stored: &str) -> Option<String> {
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        return None;
    }

    let Some(b64_payload) = trimmed.strip_prefix(DPAPI_PREFIX) else {
        // Compatibilidad con instalaciones previas cuyo token estaba en texto plano
        return Some(trimmed.to_string());
    };

    let mut cipher_bytes = base64::engine::general_purpose::STANDARD.decode(b64_payload).ok()?;
    if cipher_bytes.is_empty() {
        return None;
    }

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    let in_blob = DataBlob {
        cb_data: cipher_bytes.len() as u32,
        pb_data: cipher_bytes.as_mut_ptr(),
    };
    let mut out_blob = DataBlob {
        cb_data: 0,
        pb_data: core::ptr::null_mut(),
    };

    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            core::ptr::null_mut(),
            core::ptr::null(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };

    if ok == 0 || out_blob.pb_data.is_null() {
        eprintln!("[security] Error al descifrar secreto DPAPI (¿BD copiada de otro equipo/usuario?).");
        return None;
    }

    let plain_slice = unsafe { core::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize) };
    let result = String::from_utf8(plain_slice.to_vec()).ok();
    unsafe {
        LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
    }

    result.filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
pub fn unprotect_secret(stored: &str) -> Option<String> {
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Valida la política estricta de URL del ERP en builds de producción:
/// - Exige esquema `https://`
/// - Permite cualquier dominio público HTTPS válido (soporta dominios propios registrados en Metahabi,
///   subdominios `*.metahabi.com` y `metahabi.com`)
/// - Rechaza credenciales embebidas (`@`), parámetros/fragmentos (`?`, `#`), IPs literales y hosts locales/privados.
pub fn validate_erp_url(raw_url: &str, strict_prod: bool) -> Result<String, String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(DEFAULT_ERP_URL.to_string());
    }

    if !strict_prod {
        return Ok(trimmed.to_string());
    }

    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(
            "La dirección del servidor ERP debe usar HTTPS (ej. https://tu-dominio.com).".into(),
        );
    };

    if rest.contains('?') || rest.contains('#') || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("La dirección del servidor ERP contiene caracteres no permitidos.".into());
    }

    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("La dirección del servidor ERP es inválida o contiene credenciales embebidas.".into());
    }

    if authority.starts_with('[') || authority.contains(']') {
        return Err("En producción debes ingresar un dominio HTTPS público válido (no direcciones IP).".into());
    }

    let mut authority_parts = authority.split(':');
    let raw_host = authority_parts.next().unwrap_or("");
    if let Some(port) = authority_parts.next() {
        if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) || authority_parts.next().is_some() {
            return Err("El puerto indicado en la URL del servidor ERP no es válido.".into());
        }
    }

    let host = raw_host.to_ascii_lowercase();
    if host.is_empty()
        || !host.contains('.')
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
    {
        return Err(format!("El dominio '{}' no es un dominio HTTPS público válido.", raw_host));
    }

    // Rechazar IPs literales (evita SSRF hacia 127.0.0.1, 10.x, 172.16-31.x, 192.168.x, 169.254.x)
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return Err("En producción debes ingresar un dominio HTTPS público válido (no direcciones IP).".into());
    }

    // Rechazar dominios reservados/locales y etiquetas DNS malformadas
    const RESERVED_LOCAL_TLDS: &[&str] = &["local", "localhost", "internal", "lan", "home", "arpa", "localdomain"];
    let labels: Vec<&str> = host.split('.').collect();
    if labels.iter().any(|l| l.is_empty() || l.starts_with('-') || l.ends_with('-')) {
        return Err(format!("El dominio '{}' tiene un formato DNS inválido.", raw_host));
    }
    let tld = *labels.last().unwrap_or(&"");
    let valid_tld = (tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_lowercase()))
        || (tld.starts_with("xn--") && tld.len() > 4);
    if !valid_tld || RESERVED_LOCAL_TLDS.contains(&tld) {
        return Err(format!("El dominio '{}' no corresponde a un dominio público válido.", raw_host));
    }

    Ok(trimmed.to_string())
}

/// Aplica política estricta de URL del ERP en lecturas de configuración almacenada:
/// si una URL guardada viola la política en producción, registra el evento y usa `DEFAULT_ERP_URL`.
pub fn enforce_erp_url_policy(raw_url: &str, strict_prod: bool) -> String {
    match validate_erp_url(raw_url, strict_prod) {
        Ok(valid_url) => valid_url,
        Err(reason) => {
            eprintln!(
                "[security] URL ERP rechazada en producción ('{}'): {}. Usando '{}'.",
                raw_url.trim(),
                reason,
                DEFAULT_ERP_URL
            );
            DEFAULT_ERP_URL.to_string()
        }
    }
}

/// Calcula el tiempo de bloqueo progresivo en segundos ante intentos fallidos de PIN.
/// - 1..4 fallos: sin bloqueo
/// - 5 fallos: 30 segundos
/// - 6..7 fallos: 120 segundos (2 min)
/// - 8+ fallos: 600 segundos (10 min)
pub fn progressive_lockout_seconds(failed_attempts: i64) -> Option<i64> {
    match failed_attempts {
        n if n < 5 => None,
        5 => Some(30),
        6..=7 => Some(120),
        _ => Some(600),
    }
}

pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Registra la marca de tiempo del último contacto exitoso con el ERP.
pub fn record_erp_contact(conn: &Connection) {
    let now = now_unix_secs();
    if now > 0 {
        let _ = set_setting(conn, "last_erp_contact_at", &now.to_string());
    }
}

/// Verifica si una terminal vinculada superó el tiempo máximo permitido sin contacto con el ERP (TTL offline).
/// Solo bloquea la apertura de NUEVOS turnos de caja; jamás interrumpe ventas en curso.
pub fn check_offline_ttl_for_new_shift(conn: &Connection, now_secs: i64) -> Result<(), String> {
    let pairing_status = get_setting(conn, "pairing_status").unwrap_or_else(|| "unpaired".into());
    if pairing_status != "linked" {
        return Ok(());
    }

    let cfg = resolve_erp_config(conn);
    if !cfg.has_token() {
        return Ok(());
    }

    let Some(last_contact_raw) = get_setting(conn, "last_erp_contact_at") else {
        return Ok(());
    };
    let Ok(last_contact_secs) = last_contact_raw.trim().parse::<i64>() else {
        return Ok(());
    };
    if last_contact_secs <= 0 || now_secs <= last_contact_secs {
        return Ok(());
    }

    let ttl_hours = get_setting(conn, "offline_ttl_hours")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(|h| h.clamp(1, 720))
        .unwrap_or(DEFAULT_OFFLINE_TTL_HOURS);

    let elapsed_secs = now_secs - last_contact_secs;
    if elapsed_secs > ttl_hours * 3600 {
        let elapsed_hours = elapsed_secs / 3600;
        return Err(format!(
            "Esta terminal lleva {} horas sin validar conexión con el ERP (límite offline: {}h). Conéctate a internet para validar tu sesión antes de abrir un nuevo turno.",
            elapsed_hours, ttl_hours
        ));
    }

    Ok(())
}

/// Verifica y actualiza el bloqueo global contra fuerza bruta en `login_cashier_pin` (sin user_id).
pub fn check_global_pin_lockout(conn: &Connection) -> Result<(), String> {
    if let Some(lock_until) = get_setting(conn, "pin_global_locked_until") {
        let is_locked: bool = conn
            .query_row(
                "SELECT datetime('now') < ?1",
                params![lock_until],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if is_locked {
            return Err(
                "⛔ Demasiados intentos de PIN erróneos en esta terminal. Espera unos segundos antes de intentar nuevamente."
                    .into(),
            );
        }
    }
    Ok(())
}

pub fn record_global_pin_failure(conn: &Connection) -> String {
    let prev = get_setting(conn, "pin_global_failed_attempts")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let new_failed = prev + 1;
    let _ = set_setting(conn, "pin_global_failed_attempts", &new_failed.to_string());

    if let Some(secs) = progressive_lockout_seconds(new_failed) {
        let modifier = format!("+{secs} seconds");
        if let Ok(lock_until) = conn.query_row(
            "SELECT datetime('now', ?1)",
            params![modifier],
            |r| r.get::<_, String>(0),
        ) {
            let _ = set_setting(conn, "pin_global_locked_until", &lock_until);
        }
        format!(
            "⛔ PIN incorrecto. Terminal bloqueada temporalmente por {} segundos tras {} intentos fallidos.",
            secs, new_failed
        )
    } else {
        "PIN incorrecto o usuario no autorizado".into()
    }
}

pub fn clear_global_pin_failures(conn: &Connection) {
    let _ = set_setting(conn, "pin_global_failed_attempts", "0");
    let _ = set_setting(conn, "pin_global_locked_until", "");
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
    fn dpapi_roundtrip_encrypts_and_decrypts_token() {
        let plain = "tok_super_secreto_123456";
        let protected = protect_secret(plain);
        #[cfg(windows)]
        {
            assert!(protected.starts_with(DPAPI_PREFIX));
            assert_ne!(protected, plain);
        }
        let restored = unprotect_secret(&protected);
        assert_eq!(restored.as_deref(), Some(plain));
    }

    #[test]
    fn dpapi_rejects_corrupted_ciphertext_fail_closed() {
        #[cfg(windows)]
        {
            assert_eq!(unprotect_secret("dpapi:v1:bm90LWEtdmFsaWQtYmxvYg=="), None);
        }
    }

    #[test]
    fn dpapi_preserves_legacy_plaintext_compatibility() {
        assert_eq!(unprotect_secret("legacy-plain-token").as_deref(), Some("legacy-plain-token"));
    }

    #[test]
    fn prod_url_policy_allows_public_https_domains_and_blocks_unsafe_urls() {
        // Dominios oficiales y dominios personalizados registrados en Metahabi
        assert_eq!(
            enforce_erp_url_policy("https://metahabi.com/", true),
            "https://metahabi.com"
        );
        assert_eq!(
            enforce_erp_url_policy("https://api.metahabi.com", true),
            "https://api.metahabi.com"
        );
        assert_eq!(
            enforce_erp_url_policy("https://cmegalider.com/", true),
            "https://cmegalider.com"
        );
        assert_eq!(
            enforce_erp_url_policy("https://ferreteria-norte.com.co/", true),
            "https://ferreteria-norte.com.co"
        );
        assert_eq!(
            enforce_erp_url_policy("https://pos.mi-negocio.net", true),
            "https://pos.mi-negocio.net"
        );

        // Bloquea HTTP sin cifrar en producción
        assert_eq!(
            enforce_erp_url_policy("http://metahabi.com", true),
            DEFAULT_ERP_URL
        );
        assert_eq!(
            enforce_erp_url_policy("http://cmegalider.com", true),
            DEFAULT_ERP_URL
        );

        // Bloquea credenciales embebidas, IPs literales, localhost y TLDs locales (anti-SSRF)
        assert!(validate_erp_url("https://metahabi.com@evil.com", true).is_err());
        assert!(validate_erp_url("https://127.0.0.1", true).is_err());
        assert!(validate_erp_url("https://192.168.1.50", true).is_err());
        assert!(validate_erp_url("https://169.254.169.254", true).is_err());
        assert!(validate_erp_url("https://[::1]", true).is_err());
        assert!(validate_erp_url("https://localhost", true).is_err());
        assert!(validate_erp_url("https://intranet.local", true).is_err());
        assert!(validate_erp_url("https://cmegalider.com?foo=bar", true).is_err());

        assert_eq!(
            enforce_erp_url_policy("https://metahabi.com@evil.com", true),
            DEFAULT_ERP_URL
        );
        assert_eq!(
            enforce_erp_url_policy("https://192.168.1.10", true),
            DEFAULT_ERP_URL
        );

        // En desarrollo permite localhost HTTP
        assert_eq!(
            enforce_erp_url_policy("http://localhost:3000", false),
            "http://localhost:3000"
        );
    }

    #[test]
    fn progressive_lockout_escalates_correctly() {
        assert_eq!(progressive_lockout_seconds(1), None);
        assert_eq!(progressive_lockout_seconds(4), None);
        assert_eq!(progressive_lockout_seconds(5), Some(30));
        assert_eq!(progressive_lockout_seconds(6), Some(120));
        assert_eq!(progressive_lockout_seconds(7), Some(120));
        assert_eq!(progressive_lockout_seconds(8), Some(600));
        assert_eq!(progressive_lockout_seconds(15), Some(600));
    }

    #[test]
    fn offline_ttl_blocks_new_shift_after_threshold_when_paired() {
        let conn = setup_db();
        set_setting(&conn, "pairing_status", "linked").unwrap();
        set_setting(&conn, "terminal_token", "tok-live-1").unwrap();
        set_setting(&conn, "last_erp_contact_at", "1000000").unwrap();

        // 10 horas después -> OK
        assert!(check_offline_ttl_for_new_shift(&conn, 1_000_000 + 10 * 3600).is_ok());

        // 73 horas después -> bloqueado (> 72h default)
        let err = check_offline_ttl_for_new_shift(&conn, 1_000_000 + 73 * 3600).unwrap_err();
        assert!(err.contains("72h"));
    }
}
