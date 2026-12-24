use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;
use rusqlite::{params, Connection};
use tauri::State;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::sale::SaleReceipt;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPrinter {
    pub name: String,
    pub port: Option<String>,
    pub driver: Option<String>,
    pub is_default: bool,
    pub is_likely_pos: bool,
}

#[derive(Debug, Clone)]
struct PrinterConfig {
    enabled: bool,
    printer_type: String,
    target: String,
    paper_width: String,
    col_width: usize,
    auto_cut: bool,
    drawer_enabled: bool,
    drawer_on_print: bool,
    empresa_nombre: String,
    empresa_nit: String,
    empresa_regimen: String,
    empresa_direccion: String,
    empresa_telefono: String,
    empresa_ciudad: String,
    caja_codigo: String,
    header_text: String,
    footer_text: String,
}

fn get_non_empty_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| {
        r.get::<_, String>(0)
    })
    .ok()
    .map(|v| v.trim().to_string())
    .filter(|v| !v.is_empty())
}

fn is_legacy_placeholder_header(header: &str, empresa_nombre: &str, empresa_nit: &str) -> bool {
    let lower = header.to_lowercase();
    let is_dummy_seed = lower.contains("901.234.567-1") && lower.contains("555-0123");
    if !is_dummy_seed {
        return false;
    }
    let has_real_business = !empresa_nit.is_empty()
        || (!empresa_nombre.is_empty() && !empresa_nombre.eq_ignore_ascii_case("MI NEGOCIO POS") && !empresa_nombre.eq_ignore_ascii_case("METAHABI POS"));
    has_real_business
}

fn load_printer_config(conn: &Connection) -> PrinterConfig {
    let enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v.trim() != "false")
        .unwrap_or(true);

    let printer_type = get_non_empty_setting(conn, "printer_type")
        .unwrap_or_else(|| "system".into())
        .to_lowercase();

    let mut target = get_non_empty_setting(conn, "printer_target").unwrap_or_default();
    if target.is_empty() && printer_type == "system" {
        // Fallback automático a la primera impresora POS o predeterminada de Windows
        let detected = list_system_printers_windows();
        if let Some(best) = detected
            .iter()
            .find(|p| p.is_likely_pos)
            .or_else(|| detected.iter().find(|p| p.is_default))
            .or_else(|| detected.first())
        {
            target = best.name.clone();
        }
    }

    let paper_width = get_non_empty_setting(conn, "printer_paper_width").unwrap_or_else(|| "58mm".into());
    let col_width = if paper_width.contains("80") { 48 } else { 32 };

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v.trim() != "false")
        .unwrap_or(true);

    let drawer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v.trim() != "false")
        .unwrap_or(true);

    let drawer_on_print = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_open_on_print'", [], |r| r.get::<_, String>(0))
        .or_else(|_| conn.query_row("SELECT value FROM settings WHERE key = 'drawer_open_on_sale'", [], |r| r.get::<_, String>(0)))
        .map(|v| v.trim() != "false")
        .unwrap_or(true);

    let empresa_nombre = get_non_empty_setting(conn, "empresa_nombre")
        .or_else(|| get_non_empty_setting(conn, "business_name"))
        .unwrap_or_else(|| "METAHABI POS".into());

    let empresa_nit = get_non_empty_setting(conn, "empresa_nit").unwrap_or_default();
    let empresa_regimen = get_non_empty_setting(conn, "empresa_regimen").unwrap_or_default();
    let empresa_direccion = get_non_empty_setting(conn, "empresa_direccion").unwrap_or_default();
    let empresa_telefono = get_non_empty_setting(conn, "empresa_telefono").unwrap_or_default();
    let empresa_ciudad = get_non_empty_setting(conn, "empresa_ciudad").unwrap_or_default();
    let caja_codigo = get_non_empty_setting(conn, "caja_codigo").unwrap_or_else(|| "CAJA-01".into());

    let raw_header = get_non_empty_setting(conn, "printer_header_text")
        .unwrap_or_default()
        .replace("\\n", "\n");
    let header_text = if is_legacy_placeholder_header(&raw_header, &empresa_nombre, &empresa_nit) {
        String::new()
    } else {
        raw_header
    };

    let footer_text = get_non_empty_setting(conn, "printer_footer_text")
        .map(|s| s.replace("\\n", "\n"))
        .unwrap_or_else(|| "¡Gracias por su compra!\nConserve este ticket como comprobante.".into());

    PrinterConfig {
        enabled,
        printer_type,
        target,
        paper_width,
        col_width,
        auto_cut,
        drawer_enabled,
        drawer_on_print,
        empresa_nombre,
        empresa_nit,
        empresa_regimen,
        empresa_direccion,
        empresa_telefono,
        empresa_ciudad,
        caja_codigo,
        header_text,
        footer_text,
    }
}

fn ensure_printer_ready(cfg: &PrinterConfig, require_enabled: bool) -> AppResult<()> {
    if require_enabled && !cfg.enabled {
        return Err(AppError::Validation(
            "La impresión de tickets está deshabilitada en la configuración del POS.".into(),
        ));
    }
    if cfg.target.trim().is_empty() {
        return Err(AppError::Validation(
            "No hay ninguna impresora configurada. Selecciona una impresora en Configuración (F7) → Impresora.".into(),
        ));
    }
    Ok(())
}

/// Inicializa la impresora ESC/POS: ESC @ (reset), FS . (desactiva multibyte chino), ESC t 2 (CP850)
fn append_escpos_init(payload: &mut Vec<u8>) {
    payload.extend_from_slice(b"\x1B\x40\x1C\x2E\x1B\x74\x02");
}

/// Pulso RJ11 estándar de cajón monedero (Pin 2 y Pin 5)
fn append_drawer_pulse(payload: &mut Vec<u8>) {
    payload.extend_from_slice(b"\x1B\x70\x00\x19\xFA");
    payload.extend_from_slice(b"\x1B\x70\x01\x19\xFA");
}

/// Avance estándar de papel + corte ESC/POS unificado (GS V A 0)
fn append_feed_and_cut(payload: &mut Vec<u8>, auto_cut: bool) {
    payload.extend_from_slice(b"\n\n\n\n\n");
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x41\x00");
    }
}

/// Identifica si el nombre, puerto o driver corresponden a una impresora de tickets térmicos
fn is_thermal_pos_printer(name: &str, port: Option<&str>, driver: Option<&str>) -> bool {
    let combined = format!(
        "{} {} {}",
        name,
        port.unwrap_or(""),
        driver.unwrap_or("")
    )
    .to_lowercase();

    // Palabras clave comunes de fabricantes y modelos térmicos POS
    combined.contains("pos")
        || combined.contains("thermal")
        || combined.contains("receipt")
        || combined.contains("ticket")
        || combined.contains("58")
        || combined.contains("80")
        || combined.contains("epson")
        || combined.contains("sat")
        || combined.contains("bixolon")
        || combined.contains("xprinter")
        || combined.contains("star")
        || combined.contains("citizen")
        || combined.contains("rongta")
        || combined.contains("gprinter")
        || combined.contains("zijiang")
        || combined.contains("rp58")
        || combined.contains("rp80")
        || combined.contains("tm-t")
        || combined.contains("generic / text")
}

#[cfg(windows)]
pub fn list_system_printers_windows() -> Vec<SystemPrinter> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

    let mut printers = Vec::new();
    let mut seen_names = HashSet::new();

    // 1. Obtener la impresora predeterminada de Windows desde HKCU
    let default_printer = CURRENT_USER
        .open("Software\\Microsoft\\Windows NT\\CurrentVersion\\Windows")
        .and_then(|k| k.get_string("Device"))
        .ok()
        .and_then(|s| s.split(',').next().map(|p| p.trim().to_string()));

    // 2. Enumerar impresoras disponibles para el usuario en HKCU
    if let Ok(dev_key) = CURRENT_USER.open("Software\\Microsoft\\Windows NT\\CurrentVersion\\Devices") {
        if let Ok(values) = dev_key.values() {
            for (printer_name, value) in values {
                let port_str: Option<String> = value.try_into().ok();
                let port = port_str.as_deref().and_then(|s| s.split(',').nth(1)).map(|p| p.trim().to_string());

                let is_default = default_printer.as_deref() == Some(&printer_name);
                let is_likely = is_thermal_pos_printer(&printer_name, port.as_deref(), None);

                seen_names.insert(printer_name.to_lowercase());
                printers.push(SystemPrinter {
                    name: printer_name,
                    port,
                    driver: None,
                    is_default,
                    is_likely_pos: is_likely,
                });
            }
        }
    }

    // 3. Complementar con impresoras registradas en HKLM (drivers y puertos de sistema)
    if let Ok(printers_key) = LOCAL_MACHINE.open("SYSTEM\\CurrentControlSet\\Control\\Print\\Printers") {
        if let Ok(subkeys) = printers_key.keys() {
            for subkey_name in subkeys {
                let clean_name = if let Some(pos) = subkey_name.find(':') {
                    subkey_name[pos + 1..].trim().to_string()
                } else {
                    subkey_name.clone()
                };

                let port = printers_key
                    .open(&subkey_name)
                    .and_then(|k| k.get_string("Port"))
                    .ok();
                let driver = printers_key
                    .open(&subkey_name)
                    .and_then(|k| k.get_string("Printer Driver"))
                    .ok();

                if let Some(existing) = printers.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&clean_name)) {
                    if existing.port.is_none() {
                        existing.port = port;
                    }
                    if existing.driver.is_none() {
                        existing.driver = driver;
                    }
                    if !existing.is_likely_pos {
                        existing.is_likely_pos = is_thermal_pos_printer(&clean_name, existing.port.as_deref(), existing.driver.as_deref());
                    }
                } else if !seen_names.contains(&clean_name.to_lowercase()) {
                    let is_default = default_printer.as_deref() == Some(&clean_name);
                    let is_likely = is_thermal_pos_printer(&clean_name, port.as_deref(), driver.as_deref());
                    seen_names.insert(clean_name.to_lowercase());
                    printers.push(SystemPrinter {
                        name: clean_name,
                        port,
                        driver,
                        is_default,
                        is_likely_pos: is_likely,
                    });
                }
            }
        }
    }

    // Ordenar: primero térmicas/POS detectadas, luego la predeterminada, luego alfabético
    printers.sort_by(|a, b| {
        b.is_likely_pos.cmp(&a.is_likely_pos)
            .then_with(|| b.is_default.cmp(&a.is_default))
            .then_with(|| a.name.cmp(&b.name))
    });

    printers
}

#[cfg(not(windows))]
pub fn list_system_printers_windows() -> Vec<SystemPrinter> {
    Vec::new()
}

/// Comando Tauri para enumerar las impresoras disponibles en el sistema operativo
#[tauri::command]
pub fn list_system_printers() -> AppResult<Vec<SystemPrinter>> {
    Ok(list_system_printers_windows())
}

#[cfg(windows)]
#[repr(C)]
struct DocInfo1W {
    p_doc_name: *const u16,
    p_output_file: *const u16,
    p_datatype: *const u16,
}

#[cfg(windows)]
#[link(name = "winspool")]
unsafe extern "system" {
    fn OpenPrinterW(
        p_printer_name: *const u16,
        ph_printer: *mut *mut core::ffi::c_void,
        p_default: *const core::ffi::c_void,
    ) -> i32;

    fn StartDocPrinterW(
        h_printer: *mut core::ffi::c_void,
        level: u32,
        p_doc_info: *const DocInfo1W,
    ) -> u32;

    fn StartPagePrinter(h_printer: *mut core::ffi::c_void) -> i32;

    fn WritePrinter(
        h_printer: *mut core::ffi::c_void,
        p_buf: *const core::ffi::c_void,
        cb_buf: u32,
        pc_written: *mut u32,
    ) -> i32;

    fn EndPagePrinter(h_printer: *mut core::ffi::c_void) -> i32;
    fn EndDocPrinter(h_printer: *mut core::ffi::c_void) -> i32;
    fn ClosePrinter(h_printer: *mut core::ffi::c_void) -> i32;
}

/// Envía datos crudos (RAW / ESC/POS) a una impresora de Windows a través del Spooler nativo
#[cfg(windows)]
pub fn send_raw_to_printer_spooler(printer_name: &str, raw_data: &[u8], doc_title: &str) -> Result<(), String> {
    let wide_name: Vec<u16> = printer_name.encode_utf16().chain(std::iter::once(0)).collect();
    let wide_doc: Vec<u16> = doc_title.encode_utf16().chain(std::iter::once(0)).collect();
    let wide_raw: Vec<u16> = "RAW\0".encode_utf16().collect();

    let mut h_printer: *mut core::ffi::c_void = std::ptr::null_mut();

    unsafe {
        let open_res = OpenPrinterW(wide_name.as_ptr(), &mut h_printer, std::ptr::null());
        if open_res == 0 || h_printer.is_null() {
            return Err(format!("No se pudo abrir la impresora '{}'. Verifica que esté encendida y conectada.", printer_name));
        }

        let doc_info = DocInfo1W {
            p_doc_name: wide_doc.as_ptr(),
            p_output_file: std::ptr::null(),
            p_datatype: wide_raw.as_ptr(),
        };

        let job_id = StartDocPrinterW(h_printer, 1, &doc_info);
        if job_id == 0 {
            ClosePrinter(h_printer);
            return Err(format!("Error al iniciar trabajo de impresión en '{}'. Spooler ocupado o error de controlador.", printer_name));
        }

        StartPagePrinter(h_printer);

        let mut written: u32 = 0;
        let write_res = WritePrinter(
            h_printer,
            raw_data.as_ptr() as *const core::ffi::c_void,
            raw_data.len() as u32,
            &mut written,
        );

        EndPagePrinter(h_printer);
        EndDocPrinter(h_printer);
        ClosePrinter(h_printer);

        if write_res == 0 || written != raw_data.len() as u32 {
            return Err(format!("No se pudieron transmitir todos los bytes a '{}'.", printer_name));
        }

        Ok(())
    }
}

#[cfg(not(windows))]
pub fn send_raw_to_printer_spooler(_printer_name: &str, _raw_data: &[u8], _doc_title: &str) -> Result<(), String> {
    Ok(())
}

/// Envía bytes ESC/POS a una impresora de red Ethernet/WiFi por socket TCP (puerto 9100 por defecto)
pub fn send_raw_to_network_printer(target: &str, raw_data: &[u8]) -> Result<(), String> {
    let trimmed = target.trim();
    let addr_str = if trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("{}:9100", trimmed)
    };

    let sock_addr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("Dirección de impresora de red inválida '{}': {}", addr_str, e))?
        .next()
        .ok_or_else(|| format!("No se pudo resolver la dirección de red '{}'", addr_str))?;

    let mut stream = TcpStream::connect_timeout(&sock_addr, Duration::from_secs(4))
        .map_err(|e| format!("No se pudo conectar a la impresora de red '{}' (timeout 4s): {}", addr_str, e))?;

    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    stream
        .write_all(raw_data)
        .map_err(|e| format!("Error enviando datos a la impresora de red '{}': {}", addr_str, e))?;
    stream
        .flush()
        .map_err(|e| format!("Error confirmando transmisión a la impresora de red '{}': {}", addr_str, e))?;
    Ok(())
}

/// Envía bytes ESC/POS a un puerto serial COM (ej. COM3 -> \\.\COM3 en Windows)
pub fn send_raw_to_serial_port(target: &str, raw_data: &[u8]) -> Result<(), String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Puerto serial vacío. Configura un puerto como COM3.".into());
    }

    #[cfg(windows)]
    let device_path = if trimmed.starts_with(r"\\.\") {
        trimmed.to_string()
    } else {
        format!(r"\\.\{}", trimmed.to_uppercase())
    };
    #[cfg(not(windows))]
    let device_path = trimmed.to_string();

    let mut port = std::fs::OpenOptions::new()
        .write(true)
        .open(&device_path)
        .map_err(|e| format!("No se pudo abrir el puerto serial '{}': {}", trimmed, e))?;

    port.write_all(raw_data)
        .map_err(|e| format!("Error escribiendo en el puerto serial '{}': {}", trimmed, e))?;
    port.flush()
        .map_err(|e| format!("Error vaciando búfer en el puerto serial '{}': {}", trimmed, e))?;
    Ok(())
}

/// Despacha un payload ESC/POS según `printer_type` (system WinSpool, network TCP 9100 o serial COM)
fn dispatch_escpos_payload(cfg: &PrinterConfig, raw_data: &[u8], doc_title: &str) -> AppResult<()> {
    let res = match cfg.printer_type.as_str() {
        "network" => send_raw_to_network_printer(&cfg.target, raw_data),
        "serial" => send_raw_to_serial_port(&cfg.target, raw_data),
        _ => send_raw_to_printer_spooler(&cfg.target, raw_data, doc_title),
    };
    res.map_err(AppError::Validation)
}

/// Envía un ticket de prueba formateado en ESC/POS con corte de papel y pulso de cajón si está configurado
#[tauri::command]
pub fn test_print_ticket(db: State<'_, Db>) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, false)?;

    let col_width = cfg.col_width;
    let separator = "-".repeat(col_width);

    let mut payload = Vec::new();
    append_escpos_init(&mut payload);

    if cfg.drawer_enabled && cfg.drawer_on_print {
        append_drawer_pulse(&mut payload);
    }

    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    payload.extend_from_slice(b"\x1B\x45\x01"); // Negrita ON
    payload.extend_from_slice(&encode_escpos_text("*** TICKET DE PRUEBA ***\n"));
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita
    payload.extend_from_slice(&encode_escpos_text(cfg.empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00\x1B\x45\x00"); // Normal

    if !cfg.empresa_nit.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", cfg.empresa_nit)));
    }
    if !cfg.empresa_regimen.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_regimen)));
    }
    if !cfg.empresa_direccion.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_direccion)));
    }
    if !cfg.empresa_telefono.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", cfg.empresa_telefono)));
    }
    if !cfg.empresa_ciudad.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_ciudad)));
    }

    for line in cfg.header_text.split('\n') {
        let clean = line.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(&encode_escpos_text(clean));
            payload.push(b'\n');
        }
    }

    payload.extend_from_slice(b"\x1B\x61\x00"); // Izquierda
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    let now_str: String = conn
        .query_row("SELECT datetime('now', 'localtime')", [], |r| r.get(0))
        .unwrap_or_else(|_| chrono_or_fallback_time());
    payload.extend_from_slice(&encode_escpos_text(&format!("Fecha: {}\n", now_str)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Modo: {} | {}\n", cfg.printer_type.to_uppercase(), cfg.target)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Ancho papel: {} ({} col)\n", cfg.paper_width, col_width)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Corte automático: {}\n", if cfg.auto_cut { "SÍ" } else { "NO" })));
    payload.extend_from_slice(&encode_escpos_text(&format!("Apertura de cajón: {}\n", if cfg.drawer_enabled && cfg.drawer_on_print { "SÍ (Pulso RJ11)" } else { "NO" })));

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("1x PRODUCTO DEMO", "$10,000.00", col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Subtotal:", "$10,000.00", col_width))));
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("TOTAL:", "$10,000.00", col_width))));
    payload.extend_from_slice(b"\x1B\x21\x00");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(b"\x1B\x61\x01");
    for line in cfg.footer_text.split('\n') {
        let clean = line.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(&encode_escpos_text(clean));
            payload.push(b'\n');
        }
    }
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, cfg.auto_cut);
    dispatch_escpos_payload(&cfg, &payload, "Prueba Impresion Metahabi POS")?;

    let drawer_msg = if cfg.drawer_enabled && cfg.drawer_on_print { " con pulso de cajón" } else { "" };
    Ok(format!("Ticket de prueba enviado con éxito a '{}' ({}){}", cfg.target, cfg.paper_width, drawer_msg))
}

/// Convierte cadenas UTF-8 (español) a bytes de 1 byte compatibles simultáneamente
/// con las páginas de códigos térmicas ESC/POS estándar (CP437 / CP850), evitando
/// caracteres basura como "Cigarrer├ía", "Bogot├í" o "┬íGracias".
pub fn encode_escpos_text(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    for ch in input.chars() {
        let byte = match ch {
            '\n' => b'\n',
            '\r' => b'\r',
            '\t' => b' ',
            ' '..='~' => ch as u8,
            // Vocales acentuadas minúsculas y eñe (idénticas en CP437 y CP850)
            'á' | 'à' | 'â' | 'ä' => 0xA0,
            'é' | 'è' | 'ê' | 'ë' => 0x82,
            'í' | 'ì' | 'î' | 'ï' => 0xA1,
            'ó' | 'ò' | 'ô' | 'ö' => 0xA2,
            'ú' | 'ù' | 'û' | 'ü' => if ch == 'ü' { 0x81 } else { 0xA3 },
            'Ü' => 0x9A,
            'ñ' => 0xA4,
            'Ñ' => 0xA5,
            // Signos de apertura y símbolos comunes en CP437 / CP850
            '¡' => 0xAD,
            '¿' => 0xA8,
            '°' | 'º' | 'ª' => 0xF8,
            'É' => 0x90,
            // Mayúsculas acentuadas normalizadas a ASCII limpio para evitar símbolos de caja en CP437
            'Á' | 'À' | 'Â' | 'Ä' => b'A',
            'È' | 'Ê' | 'Ë' => b'E',
            'Í' | 'Ì' | 'Î' | 'Ï' => b'I',
            'Ó' | 'Ò' | 'Ô' | 'Ö' => b'O',
            'Ú' | 'Ù' | 'Û' => b'U',
            '—' | '–' | '•' | '·' => b'-',
            '“' | '”' | '«' | '»' => b'"',
            '‘' | '’' | '´' => b'\'',
            _ => b'?',
        };
        out.push(byte);
    }
    out
}

/// Formatea dinero en centavos a texto para ticket ($5,000.00)
fn format_money(cents: i64) -> String {
    let negative = cents < 0;
    let abs_cents = cents.abs();
    let units = abs_cents / 100;
    let decimals = abs_cents % 100;

    let units_str = units.to_string();
    let mut formatted_units = String::new();
    let len = units_str.len();
    for (i, ch) in units_str.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            formatted_units.push(',');
        }
        formatted_units.push(ch);
    }

    let sign = if negative { "-" } else { "" };
    format!("{}${}.{:02}", sign, formatted_units, decimals)
}

fn format_qty(qty: f64) -> String {
    if (qty - qty.round()).abs() < 1e-6 {
        format!("{:.0}", qty)
    } else {
        format!("{:.2}", qty)
    }
}

/// Alinea dos columnas justificando a la izquierda y derecha para ancho térmico
fn pad_cols(left: &str, right: &str, width: usize) -> String {
    let left_clean = left.trim_end();
    let right_clean = right.trim();
    let left_len = left_clean.chars().count();
    let right_len = right_clean.chars().count();

    if left_len + right_len >= width {
        if right_len >= width {
            return format!("{}\n{}", left_clean, right_clean);
        }
        let max_left = width.saturating_sub(right_len + 1);
        let truncated_left: String = left_clean.chars().take(max_left).collect();
        let spaces = width.saturating_sub(truncated_left.chars().count() + right_len);
        format!("{}{}{}", truncated_left, " ".repeat(spaces), right_clean)
    } else {
        let spaces = width - left_len - right_len;
        format!("{}{}{}", left_clean, " ".repeat(spaces), right_clean)
    }
}

/// Determina si una venta requiere disparar el pulso del cajón monedero según
/// la configuración `payment_methods.open_drawer` de los medios usados (o si generó cambio en efectivo).
pub(crate) fn sale_requires_drawer(conn: &Connection, sale_id: i64, change_cents: i64) -> bool {
    if change_cents > 0 {
        return true;
    }

    let mut stmt = match conn.prepare(
        "SELECT COALESCE(
            pm.open_drawer,
            CASE
                WHEN LOWER(COALESCE(p.method, '')) LIKE '%cash%'
                  OR LOWER(COALESCE(p.method, '')) LIKE '%efectivo%'
                THEN 1
                ELSE 0
            END
         )
         FROM payments p
         LEFT JOIN payment_methods pm
           ON pm.id = p.payment_method_id
           OR LOWER(pm.code) = LOWER(p.method)
           OR LOWER(pm.erp_code) = LOWER(p.method)
         WHERE p.sale_id = ?1",
    ) {
        Ok(s) => s,
        Err(_) => return false,
    };

    let rows = match stmt.query_map(params![sale_id], |r| r.get::<_, i64>(0)) {
        Ok(r) => r,
        Err(_) => return false,
    };

    for flag in rows.flatten() {
        if flag == 1 {
            return true;
        }
    }
    false
}

/// Construye el payload ESC/POS para un `SaleReceipt` (soporta tanto ventas locales como ventas remotas).
pub fn build_sale_escpos_payload_from_receipt(
    conn: &Connection,
    receipt: &SaleReceipt,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
    force_reprint_label: bool,
) -> Vec<u8> {
    let cfg = load_printer_config(conn);
    let separator = "-".repeat(col_width);

    let mut payload = Vec::with_capacity(1536);
    append_escpos_init(&mut payload);

    // Pulso de cajón únicamente cuando corresponde (nunca en reimpresiones)
    if open_drawer {
        append_drawer_pulse(&mut payload);
    }

    // Encabezado centrado
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(cfg.empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00");

    if !cfg.empresa_nit.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", cfg.empresa_nit)));
    }
    if !cfg.empresa_regimen.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_regimen)));
    }
    if !cfg.empresa_direccion.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_direccion)));
    }
    if !cfg.empresa_telefono.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", cfg.empresa_telefono)));
    }
    if !cfg.empresa_ciudad.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_ciudad)));
    }

    if !cfg.header_text.is_empty() {
        for line in cfg.header_text.split('\n') {
            let clean = line.trim();
            if !clean.is_empty() {
                payload.extend_from_slice(&encode_escpos_text(clean));
                payload.push(b'\n');
            }
        }
    }

    payload.extend_from_slice(&encode_escpos_text(&format!("Terminal: {}\n", cfg.caja_codigo)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Fecha: {}\n", receipt.created_at)));
    payload.extend_from_slice(&encode_escpos_text(&format!("TICKET: {}\n", receipt.folio)));

    if let Some(ref cashier) = receipt.cashier_name {
        payload.extend_from_slice(&encode_escpos_text(&format!("Cajero: {}\n", cashier)));
    }

    // Sello de reimpresión / copia
    let copy_number = if force_reprint_label {
        (receipt.reprint_count + 1).max(1)
    } else {
        receipt.reprint_count
    };
    if copy_number > 0 {
        payload.extend_from_slice(b"\n\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text(&format!("*** COPIA DE TICKET #{} ***\n", copy_number)));
        payload.extend_from_slice(b"\x1B\x45\x00");
        payload.extend_from_slice(&encode_escpos_text("REIMPRESIÓN SIN VALOR FISCAL ADICIONAL\n\n"));
    }

    // Cliente
    payload.extend_from_slice(b"\x1B\x61\x00");
    let cliente_str = receipt.customer_name.as_deref().unwrap_or("Consumidor Final");
    payload.extend_from_slice(&encode_escpos_text(&format!("Cliente: {}\n", cliente_str)));
    if let Some(ref nit) = receipt.customer_tax_id {
        if !nit.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("Doc/NIT: {}\n", nit.trim())));
        }
    }

    // Tabla de ítems
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("CANT. DESCRIPCIÓN", "TOTAL", col_width)));
    payload.extend_from_slice(b"\x1B\x45\x00\n");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    for item in &receipt.items {
        let qty_str = format_qty(item.quantity);
        let line_item_header = format!("{} x {}", qty_str, item.description);
        payload.extend_from_slice(&encode_escpos_text(&line_item_header));
        payload.push(b'\n');

        let price_str = format!("  Precio: {}", format_money(item.unit_price_cents));
        let total_str = format_money(item.total_cents);
        payload.extend_from_slice(&encode_escpos_text(&pad_cols(&price_str, &total_str, col_width)));
        payload.push(b'\n');

        if item.discount_cents > 0 {
            let desc_right = format!("-{}", format_money(item.discount_cents));
            payload.extend_from_slice(&encode_escpos_text(&pad_cols("  Descuento:", &desc_right, col_width)));
            payload.push(b'\n');
        }
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Totales
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("Subtotal:", &format_money(receipt.subtotal_cents), col_width)));
    payload.push(b'\n');

    if receipt.discount_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&pad_cols("Descuento:", &format!("-{}", format_money(receipt.discount_cents)), col_width)));
        payload.push(b'\n');
    }

    if receipt.tax_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&pad_cols("Impuestos:", &format_money(receipt.tax_cents), col_width)));
        payload.push(b'\n');
    }

    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("TOTAL:", &format_money(receipt.total_cents), col_width)));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00");

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Formas de pago (si hay cambio, reflejar el efectivo entregado para cuadrar visualmente con Total Pagado)
    payload.extend_from_slice(&encode_escpos_text("FORMAS DE PAGO:\n"));
    let sum_stored_payments: i64 = receipt.payments.iter().map(|p| p.amount_cents).sum();
    let total_paid_display = if receipt.paid_cents > 0 {
        receipt.paid_cents
    } else {
        sum_stored_payments
    };
    let mut change_to_restore = if receipt.change_cents > 0 && sum_stored_payments + receipt.change_cents == total_paid_display {
        receipt.change_cents
    } else {
        0
    };

    for payment in &receipt.payments {
        let method_label = crate::commands::sales::format_payment_method_label(
            &payment.method,
            Some(payment.method_name.clone()),
        );
        let m_lower = format!("{} {}", payment.method, method_label).to_lowercase();
        let is_cash = m_lower.contains("cash") || m_lower.contains("efectivo");
        let display_amount = if is_cash && change_to_restore > 0 {
            let add = change_to_restore;
            change_to_restore = 0;
            payment.amount_cents + add
        } else {
            payment.amount_cents
        };
        payload.extend_from_slice(&encode_escpos_text(&pad_cols(
            &format!("  {}", method_label),
            &format_money(display_amount),
            col_width,
        )));
        payload.push(b'\n');
    }

    payload.extend_from_slice(&encode_escpos_text(&pad_cols("Total Pagado:", &format_money(total_paid_display), col_width)));
    payload.push(b'\n');

    if receipt.change_cents > 0 {
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text(&pad_cols("Cambio / Vueltas:", &format_money(receipt.change_cents), col_width)));
        payload.extend_from_slice(b"\x1B\x45\x00\n");
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Bloque Legal DIAN (Res. Única 000227/2025 — DE-POS 1.0 / FEV 1.9 / Contingencia Tipo 03)
    let has_dian_qr = receipt.qr_url.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    let has_cufe = receipt.cufe_or_cude.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    if has_dian_qr || has_cufe || receipt.is_contingency {
        payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
        let doc_title = if receipt.is_contingency {
            "CONTINGENCIA TIPO 03 (PLAZO 48H DIAN)"
        } else if receipt.dian_doc_type.as_deref() == Some("FEV") {
            "FACTURA ELECTRONICA DE VENTA"
        } else {
            "DOCUMENTO EQUIVALENTE ELECTRONICO POS"
        };
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text(doc_title));
        payload.extend_from_slice(b"\x1B\x45\x00\n");

        if !cfg.empresa_nit.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "Emisor NIT: {}\n",
                cfg.empresa_nit.trim()
            )));
        }

        if receipt.is_contingency {
            payload.extend_from_slice(&encode_escpos_text(
                "Emitido en contingencia tecnologica.\nTransmision a DIAN dentro de las proximas 48h.\n",
            ));
        }

        if let Some(ref qr) = receipt.qr_url {
            if !qr.trim().is_empty() {
                append_escpos_qr_code(&mut payload, qr.trim());
                payload.push(b'\n');
            }
        }

        if let Some(ref cufe) = receipt.cufe_or_cude {
            if !cufe.trim().is_empty() {
                let label = if receipt.dian_doc_type.as_deref() == Some("FEV") { "CUFE:" } else { "CUDE:" };
                payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", label)));
                for chunk in cufe.as_bytes().chunks(col_width.max(24)) {
                    if let Ok(s) = std::str::from_utf8(chunk) {
                        payload.extend_from_slice(&encode_escpos_text(s));
                        payload.push(b'\n');
                    }
                }
            }
        }

        payload.extend_from_slice(&encode_escpos_text("Software: Metahabi POS/ERP\n"));
        payload.extend_from_slice(b"\x1B\x61\x00");
        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
    }

    // Pie de página centrado
    payload.extend_from_slice(b"\x1B\x61\x01");
    for line in cfg.footer_text.split('\n') {
        let clean = line.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(&encode_escpos_text(clean));
            payload.push(b'\n');
        }
    }
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, auto_cut);
    payload
}

/// Genera comandos ESC/POS nativos de código QR (`GS ( k`, `0x1D 0x28 0x6B`) — Model 2, módulo 4, corrección M.
/// Cumple con el estándar térmico requerido por Art. 19/20 Res. 000165/2023 (Res. Única 000227/2025).
pub fn append_escpos_qr_code(payload: &mut Vec<u8>, data: &str) {
    let bytes = data.as_bytes();
    if bytes.is_empty() {
        return;
    }
    // 1. Seleccionar Modelo 2: GS ( k pL=4 pH=0 cn=49 fn=65 n1=50 n2=0
    payload.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x04, 0x00, 0x31, 0x41, 0x32, 0x00]);
    // 2. Tamaño de módulo (4 dots): GS ( k pL=3 pH=0 cn=49 fn=67 n=4
    payload.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x43, 0x04]);
    // 3. Nivel de corrección de error M (49): GS ( k pL=3 pH=0 cn=49 fn=69 n=49
    payload.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x45, 0x31]);
    // 4. Almacenar datos en buffer QR: pL, pH = len + 3
    let store_len = bytes.len() + 3;
    let p_l = (store_len & 0xFF) as u8;
    let p_h = ((store_len >> 8) & 0xFF) as u8;
    payload.extend_from_slice(&[0x1D, 0x28, 0x6B, p_l, p_h, 0x31, 0x50, 0x30]);
    payload.extend_from_slice(bytes);
    // 5. Imprimir símbolo QR almacenado: GS ( k pL=3 pH=0 cn=49 fn=81 m=48
    payload.extend_from_slice(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x51, 0x30]);
}

/// Imprime un comprobante de venta local en la impresora térmica configurada (ESC/POS).
/// Nunca abre el cajón monedero si `is_reprint == Some(true)` o `open_drawer == Some(false)`.
#[tauri::command]
pub fn print_sale_ticket(
    db: State<'_, Db>,
    sale_id: i64,
    open_drawer: Option<bool>,
    is_reprint: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let receipt = crate::commands::sales::build_sale_receipt(&conn, sale_id)?;
    let reprint_flag = is_reprint.unwrap_or(false);
    let allow_drawer = open_drawer.unwrap_or(!reprint_flag && receipt.reprint_count == 0);
    let should_open_drawer = allow_drawer
        && !reprint_flag
        && cfg.drawer_enabled
        && cfg.drawer_on_print
        && sale_requires_drawer(&conn, sale_id, receipt.change_cents);

    let payload = build_sale_escpos_payload_from_receipt(
        &conn,
        &receipt,
        cfg.col_width,
        cfg.auto_cut,
        should_open_drawer,
        reprint_flag,
    );

    dispatch_escpos_payload(&cfg, &payload, &format!("Ticket {}", receipt.folio))?;
    Ok(format!("Ticket {} enviado con éxito a '{}'", receipt.folio, cfg.target))
}

/// Imprime directamente un snapshot de `SaleReceipt` (permite imprimir tickets remotos de otras cajas).
#[tauri::command]
pub fn print_sale_receipt_snapshot(
    db: State<'_, Db>,
    receipt: SaleReceipt,
    is_reprint: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let payload = build_sale_escpos_payload_from_receipt(
        &conn,
        &receipt,
        cfg.col_width,
        cfg.auto_cut,
        false, // Nunca abrir cajón al imprimir recibos remotos / copias
        is_reprint.unwrap_or(true),
    );

    dispatch_escpos_payload(&cfg, &payload, &format!("Ticket {}", receipt.folio))?;
    Ok(format!("Ticket {} enviado con éxito a '{}'", receipt.folio, cfg.target))
}

/// Construye el payload ESC/POS para un Comprobante de Devolución / Nota Crédito POS
pub fn build_sale_return_escpos_payload(
    conn: &Connection,
    return_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
    let cfg = load_printer_config(conn);

    let (
        folio,
        sale_folio,
        customer_name,
        customer_tax_id,
        cashier_name,
        return_type,
        reason,
        refund_method,
        subtotal_cents,
        discount_cents,
        tax_cents,
        total_cents,
        notes,
        created_at,
    ): (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
        i64,
        i64,
        i64,
        i64,
        Option<String>,
        String,
    ) = conn
        .query_row(
            "SELECT sr.folio, sr.sale_folio, c.name, c.tax_id, u.full_name,
                    sr.return_type, sr.reason, sr.refund_method,
                    sr.subtotal_cents, sr.discount_cents, sr.tax_cents, sr.total_cents,
                    sr.notes, COALESCE(datetime(sr.created_at, 'localtime'), sr.created_at)
             FROM sale_returns sr
             LEFT JOIN customers c ON c.id = sr.customer_id
             LEFT JOIN users u ON u.id = sr.user_id
             WHERE sr.id = ?1",
            params![return_id],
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
        .map_err(|_| AppError::Validation(format!("Devolución con ID {} no encontrada", return_id)))?;

    let mut item_stmt = conn.prepare(
        "SELECT description, quantity, unit_price_cents, total_cents, inventory_disposition
         FROM sale_return_items
         WHERE return_id = ?1
         ORDER BY id ASC",
    )?;
    let items: Vec<(String, f64, i64, i64, String)> = item_stmt
        .query_map(params![return_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let refund_label = match refund_method.as_str() {
        "cash" => "Efectivo de Caja",
        "credit_balance" => "Cruce de Cartera (CxC)",
        "transfer" => "Transferencia Bancaria",
        _ => "Otro / Saldo a Favor",
    };

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::with_capacity(1280);
    append_escpos_init(&mut payload);

    // Solo abrir gaveta si el reembolso fue en efectivo y se autorizó pulso
    if open_drawer && refund_method == "cash" {
        append_drawer_pulse(&mut payload);
    }

    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(cfg.empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00");

    if !cfg.empresa_nit.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", cfg.empresa_nit)));
    }
    if !cfg.empresa_direccion.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_direccion)));
    }

    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x01");
    let title = if return_type == "full" {
        "NOTA CREDITO / ANULACION TOTAL\n"
    } else {
        "NOTA CREDITO / DEVOLUCION\n"
    };
    payload.extend_from_slice(&encode_escpos_text(title));
    payload.extend_from_slice(b"\x1B\x45\x00");
    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(b"\x1B\x61\x00");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Nota Credito:", &folio, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Ticket Orig.:", &sale_folio, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Fecha:", &created_at, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &cfg.caja_codigo, col_width))));
    if let Some(ref cashier) = cashier_name {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Operador:", cashier, col_width))));
    }
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "Cliente: {}\n",
        customer_name.as_deref().unwrap_or("Consumidor Final")
    )));
    if let Some(ref nit) = customer_tax_id {
        if !nit.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("Doc/NIT: {}\n", nit.trim())));
        }
    }
    payload.extend_from_slice(&encode_escpos_text(&format!("Motivo: {}\n", reason)));

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("ARTICULOS DEVUELTOS", "VALOR", col_width)));
    payload.extend_from_slice(b"\x1B\x45\x00\n");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    for (desc, qty, unit_price, line_total, disp) in &items {
        let disp_tag = match disp.as_str() {
            "merma" => "Merma",
            "no_stock" => "Servicio",
            _ => "Reingreso",
        };
        payload.extend_from_slice(&encode_escpos_text(&format!("{} x {}\n", format_qty(*qty), desc)));
        let left = format!("  {} ({})", format_money(*unit_price), disp_tag);
        payload.extend_from_slice(&encode_escpos_text(&format!(
            "{}\n",
            pad_cols(&left, &format_money(*line_total), col_width)
        )));
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Subtotal:", &format_money(subtotal_cents), col_width))));
    if discount_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!(
            "{}\n",
            pad_cols("Descuento:", &format!("-{}", format_money(discount_cents)), col_width)
        )));
    }
    if tax_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Impuestos:", &format_money(tax_cents), col_width))));
    }
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("REEMBOLSO:", &format_money(total_cents), col_width)
    )));
    payload.extend_from_slice(b"\x1B\x21\x00");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Medio:", refund_label, col_width))));

    if let Some(ref nt) = notes {
        if !nt.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("Notas: {}\n", nt.trim())));
        }
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\n\n");
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text("Firma Recibido Cliente\n"));
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, auto_cut);
    Ok((folio, payload))
}

#[tauri::command]
pub fn print_sale_return_ticket(
    db: State<'_, Db>,
    return_id: i64,
    open_drawer: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let should_open_drawer = open_drawer.unwrap_or(false) && cfg.drawer_enabled;
    let (folio, payload) =
        build_sale_return_escpos_payload(&conn, return_id, cfg.col_width, cfg.auto_cut, should_open_drawer)?;

    dispatch_escpos_payload(&cfg, &payload, &format!("Devolucion {}", folio))?;
    Ok(format!("Comprobante de devolución ({}) enviado a '{}'", folio, cfg.target))
}

/// Construye el payload binario ESC/POS para el Comprobante Z de Cierre de Caja
pub fn build_shift_escpos_payload(
    conn: &Connection,
    shift_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
    let z = crate::commands::shifts::build_shift_z_report(conn, shift_id)?;
    let shift = &z.shift;
    let summary = &z.summary;
    let cfg = load_printer_config(conn);

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::new();
    append_escpos_init(&mut payload);

    if open_drawer {
        append_drawer_pulse(&mut payload);
    }

    // Encabezado centrado
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(cfg.empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00");

    if !cfg.empresa_nit.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", cfg.empresa_nit)));
    }
    if !cfg.empresa_direccion.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_direccion)));
    }
    if !cfg.empresa_telefono.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", cfg.empresa_telefono)));
    }

    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text("CIERRE DE CAJA (Z)\n"));
    payload.extend_from_slice(b"\x1B\x21\x00");
    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');

    // Datos generales del turno
    payload.extend_from_slice(b"\x1B\x61\x00");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &cfg.caja_codigo, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Folio:", &shift.folio, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cajero:", &summary.user_name, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Apertura:", &shift.opened_at, col_width))));
    let closed_str = shift.closed_at.as_deref().unwrap_or("En curso");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cierre:", closed_str, col_width))));

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Arqueo de Efectivo en Gaveta
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text("ARQUEO DE EFECTIVO EN CAJA\n"));
    payload.extend_from_slice(b"\x1B\x45\x00");

    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("(+) Base Inicial:", &format_money(summary.opening_cents), col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("(+) Ventas Efectivo:", &format_money(summary.cash_sales_cents), col_width))));

    if summary.customer_payments_cash_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("(+) Abonos Efectivo:", &format_money(summary.customer_payments_cash_cents), col_width))));
    }

    if summary.cash_in_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!(
            "{}\n",
            pad_cols(
                &format!("(+) Entradas Caja ({}):", summary.cash_in_count),
                &format_money(summary.cash_in_cents),
                col_width
            )
        )));
    }

    if summary.cash_returns_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("(-) Devol. Efectivo:", &format!("-{}", format_money(summary.cash_returns_cents)), col_width))));
    }

    if summary.cash_out_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!(
            "{}\n",
            pad_cols(
                &format!("(-) Salidas Caja ({}):", summary.cash_out_count),
                &format!("-{}", format_money(summary.cash_out_cents)),
                col_width
            )
        )));
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    let expected = shift.expected_cents.unwrap_or(summary.expected_cash_cents);
    let declared = shift.declared_cents.unwrap_or(expected);
    let diff = shift.difference_cents.unwrap_or(declared - expected);

    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("= Efectivo Esperado:", &format_money(expected), col_width))));
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("CONTADO FISICO:", &format_money(declared), col_width))));
    payload.extend_from_slice(b"\x1B\x21\x00");

    let diff_label = if diff == 0 {
        "Diferencia (EXACTO):"
    } else if diff < 0 {
        "FALTANTE DE CAJA:"
    } else {
        "SOBRANTE DE CAJA:"
    };
    let diff_val = if diff > 0 {
        format!("+{}", format_money(diff))
    } else {
        format_money(diff)
    };
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(diff_label, &diff_val, col_width))));
    payload.extend_from_slice(b"\x1B\x45\x00");

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Desglose de Ventas y Recaudos del Turno
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text("RESUMEN DE VENTAS DEL TURNO\n"));
    payload.extend_from_slice(b"\x1B\x45\x00");

    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Tickets emitidos:", &summary.sales_count.to_string(), col_width))));
    if summary.returns_count > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Devoluciones:", &summary.returns_count.to_string(), col_width))));
    }

    for m in &summary.payment_breakdown {
        if m.amount_cents > 0 || m.tx_count > 0 {
            let label = format!("{} ({})", m.name, m.tx_count);
            payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(&label, &format_money(m.amount_cents), col_width))));
        }
    }

    if !z.payment_reconciliation.is_empty() {
        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text("CONCILIACION DE OTROS MEDIOS\n"));
        payload.extend_from_slice(b"\x1B\x45\x00");
        for payment in &z.payment_reconciliation {
            let name: String = payment.name.chars().take(col_width).collect();
            payload.extend_from_slice(&encode_escpos_text(&format!("{name}\n")));
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "{}\n",
                pad_cols("  Esperado:", &format_money(payment.expected_cents), col_width)
            )));
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "{}\n",
                pad_cols("  Verificado:", &format_money(payment.declared_cents), col_width)
            )));
            let difference = if payment.difference_cents > 0 {
                format!("+{}", format_money(payment.difference_cents))
            } else {
                format_money(payment.difference_cents)
            };
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "{}\n",
                pad_cols("  Diferencia:", &difference, col_width)
            )));
            if let Some(notes) = payment.notes.as_deref().filter(|value| !value.is_empty()) {
                let notes: String = notes.chars().take(col_width.saturating_sub(2)).collect();
                payload.extend_from_slice(&encode_escpos_text(&format!("  Nota: {notes}\n")));
            }
        }
    }

    if summary.customer_payments_other_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!(
            "{}\n",
            pad_cols("Abonos Otros Medios:", &format_money(summary.customer_payments_other_cents), col_width)
        )));
    }

    if summary.total_tax_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Impuestos incluidos:", &format_money(summary.total_tax_cents), col_width))));
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("TOTAL VENTAS:", &format_money(summary.total_sales_cents), col_width))));
    payload.extend_from_slice(b"\x1B\x21\x00");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Detalle de Entradas y Salidas Manuales de Caja
    if !z.movements.is_empty() {
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text("MOVIMIENTOS MANUALES DE CAJA\n"));
        payload.extend_from_slice(b"\x1B\x45\x00");

        for mov in z.movements.iter().rev() {
            let prefix = if mov.status == "VOIDED" {
                "[ANULADO]"
            } else if mov.kind == "IN" {
                "(+)"
            } else {
                "(-)"
            };
            let amt_txt = if mov.status == "VOIDED" {
                format!("({})", format_money(mov.amount_cents))
            } else if mov.kind == "IN" {
                format_money(mov.amount_cents)
            } else {
                format!("-{}", format_money(mov.amount_cents))
            };
            let head_left = format!("{} {}", prefix, mov.reason);
            let trimmed_left: String = head_left.chars().take(col_width.saturating_sub(14)).collect();
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "{}\n",
                pad_cols(&trimmed_left, &amt_txt, col_width)
            )));
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "  Op: {} | {}\n",
                mov.cashier_name, mov.folio
            )));
        }

        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
    }

    // Observaciones y Firmas de Entrega
    if let Some(ref notes) = shift.notes {
        let clean = notes.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(b"\x1B\x45\x01");
            payload.extend_from_slice(&encode_escpos_text("Observaciones:\n"));
            payload.extend_from_slice(b"\x1B\x45\x00");
            payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", clean)));
            payload.extend_from_slice(separator.as_bytes());
            payload.push(b'\n');
        }
    }

    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\n\n");
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text(&format!("Entrega: {}\n\n\n", summary.user_name)));
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text("Recibe / Supervisor\n"));
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, auto_cut);
    Ok((shift.folio.clone(), payload))
}

/// Imprime el Comprobante Z de Cierre de Caja en la impresora térmica configurada (ESC/POS)
#[tauri::command]
pub fn print_shift_ticket(
    db: State<'_, Db>,
    shift_id: i64,
    open_drawer: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let should_open_drawer = open_drawer.unwrap_or(false) && cfg.drawer_enabled;
    let (folio, payload) =
        build_shift_escpos_payload(&conn, shift_id, cfg.col_width, cfg.auto_cut, should_open_drawer)?;

    dispatch_escpos_payload(&cfg, &payload, &format!("Cierre Z {}", folio))?;
    Ok(format!("Comprobante Z ({}) enviado con éxito a '{}'", folio, cfg.target))
}

fn friendly_cash_category_label(category: &str) -> &'static str {
    match category {
        "REFUERZO_BASE" => "Refuerzo de base / Sencillo",
        "OTRO_INGRESO" => "Otro ingreso a caja",
        "DEPOSITO_ENVASE" => "Deposito / Fianza de envase",
        "SANGRIA" => "Retiro / Sangria a caja fuerte",
        "GASTO_MENOR" => "Gasto menor operativo",
        "PAGO_PROVEEDOR" => "Pago a proveedor en efectivo",
        "DEVOLUCION_ENVASE" => "Devolucion deposito / envase",
        _ => "Movimiento de efectivo",
    }
}

pub fn build_cash_movement_escpos_payload(
    conn: &Connection,
    movement_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
    let mov = crate::commands::shifts::load_cash_movement_by_id(conn, movement_id)?;
    let cfg = load_printer_config(conn);

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::new();
    append_escpos_init(&mut payload);

    if open_drawer {
        append_drawer_pulse(&mut payload);
    }

    let title = if mov.status == "VOIDED" {
        "VALE DE CAJA (ANULADO)"
    } else if mov.kind == "IN" {
        "VALE ENTRADA DE CAJA"
    } else {
        "VALE SALIDA DE CAJA"
    };

    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_nombre.trim())));
    payload.extend_from_slice(b"\x1B\x45\x00");
    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", title)));
    payload.extend_from_slice(b"\x1B\x21\x00");
    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(b"\x1B\x61\x00");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Folio Vale:", &mov.folio, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &cfg.caja_codigo, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Turno:", &mov.folio_turno, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Fecha/Hora:", &mov.created_at, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Registrado por:", &mov.cashier_name, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("Categoria:", friendly_cash_category_label(&mov.category), col_width)
    )));

    if let Some(ref third) = mov.third_party {
        let label = if mov.kind == "IN" { "Entregado por:" } else { "Recibido por:" };
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(label, third, col_width))));
    }
    if let Some(ref rf) = mov.reference {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Referencia:", rf, col_width))));
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text("Concepto / Motivo:\n"));
    payload.extend_from_slice(b"\x1B\x45\x00");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", mov.reason)));

    if mov.status == "VOIDED" {
        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
        payload.extend_from_slice(&encode_escpos_text(&format!(
            "ANULADO POR: {}\nMotivo: {}\n",
            mov.voided_by_name.as_deref().unwrap_or("Operador"),
            mov.voided_reason.as_deref().unwrap_or("-")
        )));
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("MONTO:", &format_money(mov.amount_cents), col_width)
    )));
    payload.extend_from_slice(b"\x1B\x21\x00");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\n\n");
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text(&format!("Cajero: {}\n\n\n", mov.cashier_name)));
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text("Firma Tercero / Supervisor\n"));
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, auto_cut);
    Ok((mov.folio, payload))
}

#[tauri::command]
pub fn print_cash_movement_ticket(
    db: State<'_, Db>,
    movement_id: i64,
    open_drawer: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let should_open_drawer = open_drawer.unwrap_or(false) && cfg.drawer_enabled;
    let (folio, payload) =
        build_cash_movement_escpos_payload(&conn, movement_id, cfg.col_width, cfg.auto_cut, should_open_drawer)?;

    dispatch_escpos_payload(&cfg, &payload, &format!("Vale Caja {}", folio))?;
    Ok(format!("Vale de caja ({}) enviado con éxito a '{}'", folio, cfg.target))
}

/// Construye el payload ESC/POS para el Estado de Cuenta / Extracto de Cartera de un Cliente
pub fn build_customer_statement_escpos_payload(
    conn: &Connection,
    customer_id: i64,
    col_width: usize,
    auto_cut: bool,
) -> AppResult<(String, Vec<u8>)> {
    let cfg = load_printer_config(conn);

    let (customer_name, tax_id, phone, credit_limit_cents, _raw_balance_cents, credit_days): (
        String,
        Option<String>,
        Option<String>,
        i64,
        i64,
        i32,
    ) = conn
        .query_row(
            "SELECT name, tax_id, phone, credit_limit_cents, current_balance_cents, credit_days FROM customers WHERE id = ?1",
            params![customer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .map_err(|_| AppError::Validation(format!("Cliente con ID {} no encontrado", customer_id)))?;

    let current_balance_cents =
        crate::commands::customers::reconcile_local_customer_balance(conn, customer_id);

    let separator = "-".repeat(col_width);
    let now_str: String = conn
        .query_row("SELECT datetime('now', 'localtime')", [], |r| r.get(0))
        .unwrap_or_else(|_| chrono_or_fallback_time());

    let mut payload: Vec<u8> = Vec::with_capacity(2048);
    append_escpos_init(&mut payload);

    // Encabezado
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(cfg.empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x00");

    if !cfg.empresa_nit.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT: {}\n", cfg.empresa_nit)));
    }
    if !cfg.empresa_telefono.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", cfg.empresa_telefono)));
    }

    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text("*** ESTADO DE CUENTA CARTERA ***\n"));
    payload.extend_from_slice(b"\x1B\x45\x00");

    // Datos del cliente
    payload.extend_from_slice(b"\x1B\x61\x00");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(&encode_escpos_text(&format!("Cliente: {}\n", customer_name)));
    if let Some(ref tid) = tax_id {
        if !tid.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("C.C./NIT: {}\n", tid.trim())));
        }
    }
    if let Some(ref ph) = phone {
        if !ph.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", ph.trim())));
        }
    }
    payload.extend_from_slice(&encode_escpos_text(&format!("Fecha: {}\n", now_str)));
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Resumen de Cartera
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("SALDO DEUDOR:", &format_money(current_balance_cents), col_width))));
    payload.extend_from_slice(b"\x1B\x45\x00");

    if credit_limit_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cupo Autorizado:", &format_money(credit_limit_cents), col_width))));
        let cupo_disp = (credit_limit_cents - current_balance_cents).max(0);
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cupo Disponible:", &format_money(cupo_disp), col_width))));
    }
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Plazo Autorizado:", &format!("{} dias", credit_days), col_width))));
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Compras a crédito recientes (locales + remotas multi-caja)
    let credit_sales = crate::commands::customers::get_customer_credit_sales_in_conn(conn, customer_id, Some(5))
        .unwrap_or_default();

    let max_desc_chars = col_width.saturating_sub(16).max(12);

    if !credit_sales.is_empty() {
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text("ULTIMAS COMPRAS FIADAS:\n"));
        payload.extend_from_slice(b"\x1B\x45\x00");

        for cs in credit_sales.iter().take(5) {
            let date_part = cs.created_at.split([' ', 'T']).next().unwrap_or("");
            let left = format!("{} {}", cs.folio, date_part);
            let right = format_money(cs.credit_amount_cents);
            payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(&left, &right, col_width))));
            for item in cs.items.iter().take(3) {
                let desc = if item.description.chars().count() > max_desc_chars {
                    let cut: String = item.description.chars().take(max_desc_chars.saturating_sub(2)).collect();
                    format!("{}..", cut)
                } else {
                    item.description.clone()
                };
                let it_str = format!("  {}x {}", format_qty(item.quantity), desc);
                let it_pr = format_money(item.total_cents);
                payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(&it_str, &it_pr, col_width))));
            }
            if cs.items.len() > 3 {
                payload.extend_from_slice(&encode_escpos_text(&format!("  (+{} productos mas)\n", cs.items.len() - 3)));
            }
        }
        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
    }

    // Abonos recientes (locales + remotos cacheados multi-caja, deduplicados por folio)
    let mut payments_merged: Vec<(String, i64, String)> = Vec::new();
    let mut seen_pay_folios: HashSet<String> = HashSet::new();

    {
        let mut pay_stmt = conn.prepare(
            "SELECT folio, amount_cents, COALESCE(datetime(created_at, 'localtime'), created_at)
             FROM customer_payments
             WHERE customer_id = ?1
             ORDER BY created_at DESC, id DESC LIMIT 10"
        )?;
        let pay_rows = pay_stmt.query_map(params![customer_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        for pr in pay_rows.flatten() {
            seen_pay_folios.insert(pr.0.clone());
            payments_merged.push(pr);
        }
    }

    let cache_key = format!("customer_remote_movements_{}", customer_id);
    if let Some(cached_str) = get_non_empty_setting(conn, &cache_key) {
        if let Ok(cached_val) = serde_json::from_str::<serde_json::Value>(&cached_str) {
            if let Some(remote_payments) = cached_val["payments"].as_array() {
                for rp in remote_payments {
                    let folio = rp["folio"].as_str().unwrap_or_default().trim().to_string();
                    let amt = rp["amountCents"].as_i64().unwrap_or(0);
                    let created_at = rp["createdAt"].as_str().unwrap_or_default().to_string();
                    if !folio.is_empty() && amt > 0 && !seen_pay_folios.contains(&folio) {
                        seen_pay_folios.insert(folio.clone());
                        payments_merged.push((folio, amt, created_at));
                    }
                }
            }
        }
    }

    payments_merged.sort_by(|a, b| b.2.cmp(&a.2));

    if !payments_merged.is_empty() {
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text("ULTIMOS ABONOS RECIBIDOS:\n"));
        payload.extend_from_slice(b"\x1B\x45\x00");
        for (folio, amt, created_at) in payments_merged.iter().take(5) {
            let date_part = created_at.split([' ', 'T']).next().unwrap_or("");
            let left = format!("{} {}", folio, date_part);
            let right = format!("-{}", format_money(*amt));
            payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(&left, &right, col_width))));
        }
        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
    }

    // Firma de conformidad
    payload.extend_from_slice(&encode_escpos_text("\n\nFirma Cliente: _________________\nC.C.:\n"));
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(&encode_escpos_text("Comprobante de Cartera y Fiado\n\n"));
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, auto_cut);
    Ok((customer_name, payload))
}

/// Imprime el Estado de Cuenta / Extracto de Cartera de un Cliente en la impresora térmica configurada (ESC/POS)
#[tauri::command]
pub fn print_customer_statement(db: State<'_, Db>, customer_id: i64) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let (customer_name, payload) =
        build_customer_statement_escpos_payload(&conn, customer_id, cfg.col_width, cfg.auto_cut)?;

    dispatch_escpos_payload(&cfg, &payload, &format!("Extracto {}", customer_name))?;
    Ok(format!("Estado de cuenta de '{}' enviado a '{}'", customer_name, cfg.target))
}

/// Construye el payload ESC/POS para un Comprobante de Abono a Cartera
pub fn build_customer_payment_escpos_payload(
    conn: &Connection,
    payment_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
    let cfg = load_printer_config(conn);

    let (
        folio,
        customer_name,
        customer_tax_id,
        cashier_name,
        method_name,
        amount_cents,
        previous_balance_cents,
        new_balance_cents,
        reference,
        notes,
        created_at,
    ): (
        String,
        String,
        Option<String>,
        String,
        String,
        i64,
        i64,
        i64,
        Option<String>,
        Option<String>,
        String,
    ) = conn
        .query_row(
            "SELECT cp.folio,
                    c.name,
                    c.tax_id,
                    COALESCE(u.full_name, u.username, 'Cajero'),
                    COALESCE(pm.name, cp.method_name, 'Efectivo'),
                    cp.amount_cents,
                    cp.previous_balance_cents,
                    cp.new_balance_cents,
                    cp.reference,
                    cp.notes,
                    COALESCE(datetime(cp.created_at, 'localtime'), cp.created_at)
             FROM customer_payments cp
             JOIN customers c ON c.id = cp.customer_id
             LEFT JOIN users u ON u.id = cp.user_id
             LEFT JOIN payment_methods pm ON pm.id = cp.payment_method_id
             WHERE cp.id = ?1",
            params![payment_id],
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
                ))
            },
        )
        .map_err(|_| {
            AppError::Validation(format!(
                "Comprobante de abono con ID {} no encontrado",
                payment_id
            ))
        })?;

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::with_capacity(1024);
    append_escpos_init(&mut payload);

    if open_drawer {
        append_drawer_pulse(&mut payload);
    }

    // Encabezado centrado
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_nombre.trim())));
    payload.extend_from_slice(b"\x1B\x45\x00");

    if !cfg.empresa_nit.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT: {}\n", cfg.empresa_nit)));
    }
    if !cfg.empresa_direccion.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", cfg.empresa_direccion)));
    }
    if !cfg.empresa_telefono.is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", cfg.empresa_telefono)));
    }

    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text("COMPROBANTE DE ABONO CARTERA\n"));
    payload.extend_from_slice(b"\x1B\x45\x00");
    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');

    // Datos del recibo y cliente
    payload.extend_from_slice(b"\x1B\x61\x00");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Recibo:", &folio, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Fecha:", &created_at, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &cfg.caja_codigo, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cajero:", &cashier_name, col_width))));
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("Cliente: {}\n", customer_name)));
    payload.extend_from_slice(b"\x1B\x45\x00");
    if let Some(ref tid) = customer_tax_id {
        if !tid.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("Doc/NIT: {}\n", tid.trim())));
        }
    }
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // Resumen financiero del abono
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("Deuda Anterior:", &format_money(previous_balance_cents), col_width)
    )));
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("ABONO RECIBIDO:", &format_money(amount_cents), col_width)
    )));
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("NUEVO SALDO:", &format_money(new_balance_cents), col_width)
    )));
    payload.extend_from_slice(b"\x1B\x45\x00");

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(&encode_escpos_text(&format!(
        "{}\n",
        pad_cols("Medio de Pago:", &method_name, col_width)
    )));
    if let Some(ref rf) = reference {
        if !rf.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!(
                "{}\n",
                pad_cols("Referencia:", rf.trim(), col_width)
            )));
        }
    }
    if let Some(ref nt) = notes {
        if !nt.trim().is_empty() {
            payload.extend_from_slice(&encode_escpos_text(&format!("Notas: {}\n", nt.trim())));
        }
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(&encode_escpos_text("¡Gracias por su abono!\nConserve su comprobante.\n"));
    payload.extend_from_slice(b"\x1B\x61\x00");

    append_feed_and_cut(&mut payload, auto_cut);
    Ok((folio, payload))
}

/// Imprime un Comprobante Térmico ESC/POS de Abono de Cartera
#[tauri::command]
pub fn print_customer_payment_ticket(
    db: State<'_, Db>,
    payment_id: i64,
    open_drawer: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, true)?;

    let should_open_drawer = open_drawer.unwrap_or(false) && cfg.drawer_enabled;
    let (folio, payload) =
        build_customer_payment_escpos_payload(&conn, payment_id, cfg.col_width, cfg.auto_cut, should_open_drawer)?;

    dispatch_escpos_payload(&cfg, &payload, &format!("Abono {}", folio))?;
    Ok(format!("Comprobante de abono ({}) enviado a '{}'", folio, cfg.target))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenDrawerAuthorizedInput {
    pub cashier_user_id: i64,
    pub cashier_name: String,
    pub session_id: Option<i64>,
    pub pin: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawerOpenEventDto {
    pub id: i64,
    pub session_id: Option<i64>,
    pub cashier_user_id: Option<i64>,
    pub cashier_name: String,
    pub authorized_by_user_id: Option<i64>,
    pub authorized_by_name: String,
    pub auth_mode: String,
    pub reason: String,
    pub created_at: String,
}

static DRAWER_PIN_GUARD: std::sync::OnceLock<std::sync::Mutex<(u32, Option<std::time::Instant>)>> =
    std::sync::OnceLock::new();

fn drawer_pin_guard() -> &'static std::sync::Mutex<(u32, Option<std::time::Instant>)> {
    DRAWER_PIN_GUARD.get_or_init(|| std::sync::Mutex::new((0, None)))
}

fn check_drawer_rate_limit() -> AppResult<()> {
    let mut guard = drawer_pin_guard()
        .lock()
        .map_err(|_| AppError::Lock)?;
    if let Some(until) = guard.1 {
        let now = std::time::Instant::now();
        if now < until {
            let secs = (until - now).as_secs().max(1);
            return Err(AppError::Auth(format!(
                "Demasiados intentos fallidos de PIN. Espera {} segundos antes de intentar de nuevo.",
                secs
            )));
        }
        guard.0 = 0;
        guard.1 = None;
    }
    Ok(())
}

fn record_drawer_pin_failure() -> AppResult<()> {
    let mut guard = drawer_pin_guard()
        .lock()
        .map_err(|_| AppError::Lock)?;
    guard.0 = guard.0.saturating_add(1);
    if guard.0 >= 3 {
        guard.1 = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
    }
    Ok(())
}

fn reset_drawer_pin_failures() {
    if let Ok(mut guard) = drawer_pin_guard().lock() {
        guard.0 = 0;
        guard.1 = None;
    }
}

fn user_can_authorize_drawer(role: &str, erp_role_code: &str, permissions_json: &str) -> bool {
    let r = role.trim().to_uppercase();
    let erp = erp_role_code.trim().to_uppercase();
    if matches!(
        r.as_str(),
        "ADMIN" | "ADMIN_EMPRESA" | "SUPERADMIN" | "SUPERADMINSAAS" | "MANAGER"
    ) || matches!(
        erp.as_str(),
        "ADMIN" | "ADMIN_EMPRESA" | "SUPERADMIN" | "SUPERADMINSAAS"
    ) {
        return true;
    }
    if let Ok(perms) = serde_json::from_str::<Vec<String>>(permissions_json) {
        return perms
            .iter()
            .any(|p| p == "*" || p == "caja:abrir_cajon" || p == "pos:configuracion");
    }
    false
}

fn verify_user_pin(pin_input: &str, stored_hash: &str) -> bool {
    if stored_hash.starts_with("$2") {
        bcrypt::verify(pin_input, stored_hash).unwrap_or(false)
    } else {
        stored_hash == pin_input
    }
}

fn resolve_drawer_authorization(
    conn: &rusqlite::Connection,
    input: &OpenDrawerAuthorizedInput,
    auth_mode: &str,
) -> AppResult<(Option<i64>, String)> {
    if auth_mode == "reason_only" {
        return Ok((Some(input.cashier_user_id), input.cashier_name.trim().to_string()));
    }

    check_drawer_rate_limit()?;

    let pin_clean = input.pin.as_deref().unwrap_or("").trim();
    if pin_clean.len() < 4 {
        return Err(AppError::Validation("Ingresa un PIN válido de 4 dígitos.".into()));
    }

    if auth_mode == "supervisor_pin" {
        let mut stmt = conn.prepare(
            "SELECT id, full_name, pin_hash, COALESCE(role, ''), COALESCE(erp_role_code, ''), COALESCE(permissions, '[]') \
             FROM users WHERE active = 1 AND pin_hash IS NOT NULL AND TRIM(pin_hash) != ''",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;

        for row in rows.flatten() {
            let (uid, full_name, pin_hash, role, erp_role, perms) = row;
            if user_can_authorize_drawer(&role, &erp_role, &perms)
                && verify_user_pin(pin_clean, &pin_hash)
            {
                reset_drawer_pin_failures();
                return Ok((Some(uid), full_name));
            }
        }

        record_drawer_pin_failure()?;
        return Err(AppError::Auth(
            "PIN incorrecto o el usuario no tiene permiso de Supervisor/Admin para abrir el cajón."
                .into(),
        ));
    }

    // Modo B por defecto: "active_cashier_pin" (Re-confirmación con PIN del Cajero Activo)
    let row: Option<(i64, String, Option<String>)> = conn
        .query_row(
            "SELECT id, full_name, pin_hash FROM users WHERE id = ?1 AND active = 1",
            params![input.cashier_user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    let (uid, full_name, pin_hash_opt) = match row {
        Some(r) => r,
        None => {
            record_drawer_pin_failure()?;
            return Err(AppError::Auth("El cajero activo no existe o está inactivo.".into()));
        }
    };

    let pin_hash = match pin_hash_opt {
        Some(h) if !h.trim().is_empty() => h,
        _ => {
            return Err(AppError::Auth(
                "El cajero activo no tiene un PIN configurado para autorizar la apertura.".into(),
            ));
        }
    };

    if !verify_user_pin(pin_clean, &pin_hash) {
        record_drawer_pin_failure()?;
        return Err(AppError::Auth(
            "PIN incorrecto. Ingresa el PIN del cajero activo para abrir el cajón.".into(),
        ));
    }

    reset_drawer_pin_failures();
    Ok((Some(uid), full_name))
}

/// Abre el cajón monedero de forma segura validando PIN según política configurada y registrando auditoría.
#[tauri::command]
pub fn open_cash_drawer_authorized(
    db: State<'_, Db>,
    input: OpenDrawerAuthorizedInput,
) -> AppResult<DrawerOpenEventDto> {
    let reason_clean = input.reason.trim();
    if reason_clean.is_empty() {
        return Err(AppError::Validation(
            "Selecciona o escribe un motivo para abrir el cajón.".into(),
        ));
    }
    let reason_final: String = reason_clean.chars().take(180).collect();

    let conn = db.conn()?;
    let auth_mode: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'drawer_security_mode'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| matches!(s.as_str(), "active_cashier_pin" | "supervisor_pin" | "reason_only"))
        .unwrap_or_else(|| "active_cashier_pin".to_string());

    let (authorized_by_user_id, authorized_by_name) =
        resolve_drawer_authorization(&conn, &input, &auth_mode)?;

    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, false)?;

    let mut pulse_bytes = Vec::with_capacity(12);
    append_drawer_pulse(&mut pulse_bytes);

    dispatch_escpos_payload(&cfg, &pulse_bytes, "Apertura Autorizada Cajon Metahabi POS")
        .map_err(|e| AppError::Validation(format!("Error abriendo cajón vía '{}': {}", cfg.target, e)))?;

    let effective_session_id = input.session_id.or_else(|| {
        conn.query_row(
            "SELECT id FROM cash_sessions WHERE status = 'open' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .ok()
    });

    let cashier_name_clean = if input.cashier_name.trim().is_empty() {
        authorized_by_name.clone()
    } else {
        input.cashier_name.trim().to_string()
    };

    conn.execute(
        "INSERT INTO drawer_open_events \
         (session_id, cashier_user_id, cashier_name, authorized_by_user_id, authorized_by_name, auth_mode, reason) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            effective_session_id,
            input.cashier_user_id,
            cashier_name_clean,
            authorized_by_user_id,
            authorized_by_name,
            auth_mode,
            reason_final,
        ],
    )?;

    let event_id = conn.last_insert_rowid();
    let created_at: String = conn
        .query_row(
            "SELECT created_at FROM drawer_open_events WHERE id = ?1",
            params![event_id],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| chrono_or_fallback_time());

    Ok(DrawerOpenEventDto {
        id: event_id,
        session_id: effective_session_id,
        cashier_user_id: Some(input.cashier_user_id),
        cashier_name: cashier_name_clean,
        authorized_by_user_id,
        authorized_by_name,
        auth_mode,
        reason: reason_final,
        created_at,
    })
}

/// Lista el historial de aperturas manuales de cajón (por turno o las más recientes).
#[tauri::command]
pub fn list_drawer_open_events(
    db: State<'_, Db>,
    session_id: Option<i64>,
    limit: Option<i64>,
) -> AppResult<Vec<DrawerOpenEventDto>> {
    let conn = db.read_conn()?;
    let lim = limit.unwrap_or(50).clamp(1, 200);
    let mut events = Vec::new();

    if let Some(sid) = session_id {
        let mut stmt = conn.prepare(
            "SELECT id, session_id, cashier_user_id, cashier_name, authorized_by_user_id, authorized_by_name, auth_mode, reason, created_at \
             FROM drawer_open_events WHERE session_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![sid, lim], |r| {
            Ok(DrawerOpenEventDto {
                id: r.get(0)?,
                session_id: r.get(1)?,
                cashier_user_id: r.get(2)?,
                cashier_name: r.get(3)?,
                authorized_by_user_id: r.get(4)?,
                authorized_by_name: r.get(5)?,
                auth_mode: r.get(6)?,
                reason: r.get(7)?,
                created_at: r.get(8)?,
            })
        })?;
        for row in rows.flatten() {
            events.push(row);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, session_id, cashier_user_id, cashier_name, authorized_by_user_id, authorized_by_name, auth_mode, reason, created_at \
             FROM drawer_open_events ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![lim], |r| {
            Ok(DrawerOpenEventDto {
                id: r.get(0)?,
                session_id: r.get(1)?,
                cashier_user_id: r.get(2)?,
                cashier_name: r.get(3)?,
                authorized_by_user_id: r.get(4)?,
                authorized_by_name: r.get(5)?,
                auth_mode: r.get(6)?,
                reason: r.get(7)?,
                created_at: r.get(8)?,
            })
        })?;
        for row in rows.flatten() {
            events.push(row);
        }
    }

    Ok(events)
}

/// Envía el pulso directo de apertura de gaveta (RJ11 ESC/POS) a la impresora configurada (uso técnico en F7)
#[tauri::command]
pub fn test_open_drawer(db: State<'_, Db>) -> AppResult<String> {
    let conn = db.conn()?;
    let cfg = load_printer_config(&conn);
    ensure_printer_ready(&cfg, false)?;

    let mut pulse_bytes = Vec::with_capacity(12);
    append_drawer_pulse(&mut pulse_bytes);

    dispatch_escpos_payload(&cfg, &pulse_bytes, "Apertura Cajon Metahabi POS")
        .map_err(|e| AppError::Validation(format!("Error abriendo cajón vía '{}': {}", cfg.target, e)))?;

    Ok(format!("Pulso de apertura de cajón enviado exitosamente vía '{}'", cfg.target))
}

fn chrono_or_fallback_time() -> String {
    use std::time::SystemTime;
    match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => {
            let secs = d.as_secs();
            format!("UNIX {}", secs)
        }
        Err(_) => "Hora del sistema".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escpos_spanish_encoding_and_padding() {
        let encoded = encode_escpos_text("Cigarrería Bogotá ¡Gracias!");
        assert!(!encoded.contains(&0xC3));
        assert!(!encoded.contains(&0xC2));
        assert!(encoded.contains(&0xA1));
        assert!(encoded.contains(&0xA0));
        assert!(encoded.contains(&0xAD));

        let line = pad_cols("TOTAL:", "$4,500.00", 32);
        assert_eq!(line.chars().count(), 32);
        assert!(line.starts_with("TOTAL:"));
        assert!(line.ends_with("$4,500.00"));
    }

    #[test]
    fn test_build_shift_escpos_payload_includes_full_z_report() {
        use crate::commands::customers::{record_customer_payment_in_conn, RecordCustomerPaymentInput};
        use crate::commands::sales::create_sale_in_conn;
        use crate::commands::shifts::{close_shift_in_conn, open_shift_in_conn};
        use crate::models::sale::{CartItemInput, CreateSaleInput, PaymentInput};
        use crate::models::shift::{CloseShiftInput, CloseShiftPaymentInput, OpenShiftInput};

        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Brian Krou', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (50, 'Cliente Z', '900111', 5000000, 1000000, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payment_methods (id, code, erp_code, name, type, active, terminal_enabled, open_drawer)
             VALUES ('pm-nequi-z', 'NEQUI', 'NEQUI', 'Nequi', 'DIGITAL', 1, 1, 0)",
            [],
        )
        .unwrap();

        let opened = open_shift_in_conn(
            &conn,
            1,
            &OpenShiftInput {
                opening_cents: 5000000, // $50,000.00
                notes: Some("Base inicial".into()),
            },
        )
        .unwrap();

        create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: None,
                    sku: None,
                    barcode: Some("VAR".into()),
                    description: "Producto Prueba Z".into(),
                    quantity: 1.0,
                    unit_price_cents: 1500000, // $15,000.00
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(0),
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 1500000,
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        // Abono por medio digital (no efectivo) debe aparecer en el ticket Z
        record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 50,
                user_id: 1,
                payment_method_id: Some("pm-nequi-z".into()),
                method: "Nequi".into(),
                amount_cents: 400000, // $4,000.00
                reference: Some("NQ-01".into()),
                notes: None,
                client_tx_id: None,
            },
        )
        .unwrap();

        let closed = close_shift_in_conn(
            &mut conn,
            &CloseShiftInput {
                declared_cents: 6500000, // $65,000.00 exacto (Nequi no infla efectivo)
                notes: Some("Turno entregado sin novedad".into()),
                payment_reconciliation: vec![CloseShiftPaymentInput {
                    code: "NEQUI".into(),
                    declared_cents: 400000,
                    notes: None,
                }],
            },
        )
        .unwrap();

        let (folio, payload) = build_shift_escpos_payload(&conn, closed.id, 32, true, false).unwrap();
        assert_eq!(folio, opened.folio);
        let text = String::from_utf8_lossy(&payload);
        assert!(text.contains("CIERRE DE CAJA (Z)"));
        assert!(text.contains("ARQUEO DE EFECTIVO EN CAJA"));
        assert!(text.contains("CONTADO FISICO:"));
        assert!(text.contains("$65,000.00"));
        assert!(text.contains("CONCILIACION DE OTROS MEDIOS"));
        assert!(text.contains("Verificado:"));
        assert!(text.contains("TOTAL VENTAS:"));
        assert!(text.contains("$15,000.00"));
        assert!(text.contains("Abonos Otros Medios:"));
        assert!(text.contains("$4,000.00"));
        assert!(text.contains("Turno entregado sin novedad"));
    }

    #[test]
    fn test_build_customer_payment_escpos_payload_includes_balances_and_method() {
        use crate::commands::customers::{record_customer_payment_in_conn, RecordCustomerPaymentInput};

        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Cartera', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-CAJA-015', 1, 1000000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO customers (id, name, tax_id, credit_limit_cents, current_balance_cents, is_credit_blocked, active)
             VALUES (15, 'Carlos Restrepo', '10203040', 10000000, 4800000, 0, 1)",
            [],
        )
        .unwrap();

        let pay = record_customer_payment_in_conn(
            &mut conn,
            RecordCustomerPaymentInput {
                customer_id: 15,
                user_id: 1,
                payment_method_id: Some("cash".into()),
                method: "Efectivo".into(),
                amount_cents: 2000000,
                reference: Some("M12345".into()),
                notes: Some("Abono quincenal".into()),
                client_tx_id: None,
            },
        )
        .unwrap();

        let (folio, payload) =
            build_customer_payment_escpos_payload(&conn, pay.id, 32, true, true).unwrap();
        assert_eq!(folio, pay.folio);
        let text = String::from_utf8_lossy(&payload);
        assert!(text.contains("COMPROBANTE DE ABONO CARTERA"));
        assert!(text.contains("Carlos Restrepo"));
        assert!(text.contains("$48,000.00"));
        assert!(text.contains("$20,000.00"));
        assert!(text.contains("$28,000.00"));
        assert!(text.contains("M12345"));
    }

    #[test]
    fn test_sale_requires_drawer_respects_payment_method_config() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payment_methods (id, code, erp_code, name, type, active, terminal_enabled, open_drawer)
             VALUES ('pm-cash', 'EFECTIVO', 'EFECTIVO', 'Efectivo', 'EFECTIVO', 1, 1, 1),
                    ('pm-nequi', 'NEQUI', 'NEQUI', 'Nequi', 'DIGITAL', 1, 1, 0)",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO sales (id, folio, user_id, subtotal_cents, discount_cents, tax_cents, total_cents, paid_cents, change_cents, status)
             VALUES (101, 'V-101', 1, 10000, 0, 0, 10000, 10000, 0, 'completed')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payments (sale_id, method, payment_method_id, amount_cents) VALUES (101, 'NEQUI', 'pm-nequi', 10000)",
            [],
        )
        .unwrap();
        assert!(!sale_requires_drawer(&conn, 101, 0));

        conn.execute(
            "INSERT INTO sales (id, folio, user_id, subtotal_cents, discount_cents, tax_cents, total_cents, paid_cents, change_cents, status)
             VALUES (102, 'V-102', 1, 15000, 0, 0, 15000, 15000, 0, 'completed')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO payments (sale_id, method, payment_method_id, amount_cents)
             VALUES (102, 'NEQUI', 'pm-nequi', 10000),
                    (102, 'EFECTIVO', 'pm-cash', 5000)",
            [],
        )
        .unwrap();
        assert!(sale_requires_drawer(&conn, 102, 0));

        conn.execute("UPDATE payment_methods SET open_drawer = 1 WHERE id = 'pm-nequi'", [])
            .unwrap();
        assert!(sale_requires_drawer(&conn, 101, 0));
    }

    #[test]
    fn test_sale_ticket_reprint_disables_drawer_shows_discount_and_hides_placeholder_header() {
        use crate::commands::sales::create_sale_in_conn;
        use crate::models::sale::{CartItemInput, CreateSaleInput, PaymentInput};

        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-01', 1, 100000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        // Simular otra empresa distinta a Megalider con header semilla de migración 0003
        conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('empresa_nombre', 'TIENDA EL SOL')", []).unwrap();
        conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('empresa_nit', '900888777-2')", []).unwrap();

        let receipt = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: None,
                    sku: None,
                    barcode: None,
                    description: "Cafe Molido".into(),
                    quantity: 2.0,
                    unit_price_cents: 500000, // $5,000 c/u
                    tax_rate_bp: Some(0),
                        impoconsumo_rate_bp: None,
                    tax_fixed_cents: Some(0),
                    discount_cents: Some(100000), // $1,000 desc
                }],
                payments: vec![PaymentInput {
                    method: "cash".into(),
                    amount_cents: 2000000, // $20,000 entregado -> $11,000 vueltas
                    reference: None,
                }],
                client_tx_id: None,
            },
        )
        .unwrap();

        // Reimpresión: open_drawer = false, force_reprint_label = true
        let payload = build_sale_escpos_payload_from_receipt(&conn, &receipt, 32, true, false, true);
        // No debe contener el pulso de cajón ESC p
        assert!(!payload.windows(2).any(|w| w == b"\x1B\x70"));
        let text = String::from_utf8_lossy(&payload);
        assert!(text.contains("TIENDA EL SOL"));
        assert!(!text.contains("901.234.567-1"), "No debe filtrar el encabezado semilla de Megalider");
        assert!(text.contains("COPIA DE TICKET #1"));
        assert!(text.contains("Descuento:"));
        assert!(text.contains("-$1,000.00"));
        assert!(text.contains("$20,000.00"), "Debe mostrar efectivo entregado coherente con Total Pagado");
        assert!(text.contains("$11,000.00"), "Debe mostrar cambio/vueltas");
    }

    #[test]
    fn test_sale_return_and_customer_statement_escpos_payloads() {
        use crate::commands::sales::{create_sale_in_conn, create_sale_return_in_conn};
        use crate::models::sale::{
            CartItemInput, CreateSaleInput, CreateSaleReturnInput, CreateSaleReturnItemInput, PaymentInput,
        };

        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero', 'cashier', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cash_sessions (id, folio, user_id, opening_cents, status, opened_at) VALUES (1, 'T-01', 1, 100000, 'open', datetime('now'))",
            [],
        )
        .unwrap();
        conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('empresa_nombre', 'FERRETERIA NORTE')", []).unwrap();
        conn.execute(
            "INSERT INTO customers (id, erp_id, name, tax_id, credit_limit_cents, current_balance_cents, active)
             VALUES (12, 'erp-12', 'Laura Gomez', '554433', 10000000, 0, 1)",
            [],
        )
        .unwrap();

        let sale = create_sale_in_conn(
            &mut conn,
            CreateSaleInput {
                user_id: Some(1),
                dian_doc_type: None,
                customer_id: Some(12),
                items: vec![CartItemInput {
                    product_id: None,
                    sku: None,
                    barcode: None,
                    description: "Martillo Acero".into(),
                    quantity: 2.0,
                    unit_price_cents: 1000000,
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
        )
        .unwrap();

        let ret = create_sale_return_in_conn(
            &mut conn,
            CreateSaleReturnInput {
                sale_id: sale.id,
                user_id: Some(1),
                reason: "Producto defectuoso".into(),
                refund_method: "credit_balance".into(),
                notes: None,
                items: vec![CreateSaleReturnItemInput {
                    sale_item_id: sale.items[0].id,
                    quantity: 1.0,
                    inventory_disposition: Some("merma".into()),
                }],
            },
        )
        .unwrap();

        // 1. Verificar ticket de devolución / Nota Crédito (no debe abrir cajón por cruce de cartera)
        let (ret_folio, ret_payload) =
            build_sale_return_escpos_payload(&conn, ret.id, 32, true, true).unwrap();
        assert_eq!(ret_folio, ret.folio);
        assert!(!ret_payload.windows(2).any(|w| w == b"\x1B\x70"));
        let ret_text = String::from_utf8_lossy(&ret_payload);
        assert!(ret_text.contains("FERRETERIA NORTE"));
        assert!(ret_text.contains("NOTA CREDITO / DEVOLUCION"));
        assert!(ret_text.contains("Martillo Acero"));
        assert!(ret_text.contains("Cruce de Cartera"));
        assert!(ret_text.contains("$10,000.00"));

        // 2. Verificar estado de cuenta usa empresa_nombre + incluye abonos remotos cacheados + FS . + CP850
        let cached_remote = serde_json::json!({
            "currentBalanceCents": 1000000,
            "creditLimitCents": 10000000,
            "isCreditBlocked": false,
            "creditSales": [],
            "payments": [
                { "id": "rp-1", "folio": "REC-CAJA02-0099", "amountCents": 300000, "method": "Efectivo", "createdAt": "2026-12-10T10:00:00Z", "notes": null }
            ]
        });
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('customer_remote_movements_12', ?1)",
            params![cached_remote.to_string()],
        )
        .unwrap();

        let (cust_name, stmt_payload) =
            build_customer_statement_escpos_payload(&conn, 12, 48, true).unwrap();
        assert_eq!(cust_name, "Laura Gomez");
        assert!(stmt_payload.starts_with(b"\x1B\x40\x1C\x2E\x1B\x74\x02"));
        let stmt_text = String::from_utf8_lossy(&stmt_payload);
        assert!(stmt_text.contains("FERRETERIA NORTE"));
        assert!(!stmt_text.contains("Mi Negocio"));
        assert!(stmt_text.contains("REC-CAJA02-0099"));
    }
}
