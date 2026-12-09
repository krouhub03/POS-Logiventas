use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use rusqlite::params;
use tauri::State;
use crate::db::Db;
use crate::error::AppResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPrinter {
    pub name: String,
    pub port: Option<String>,
    pub driver: Option<String>,
    pub is_default: bool,
    pub is_likely_pos: bool,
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

/// Envía un ticket de prueba formateado en ESC/POS con corte de papel y pulso de cajón si está configurado
#[tauri::command]
pub fn test_print_ticket(db: State<'_, Db>) -> AppResult<String> {
    let conn = db.conn()?;

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    let paper_width: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_paper_width'", [], |r| r.get(0))
        .unwrap_or_else(|_| "58mm".into());

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let drawer_on_print = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_open_on_print'", [], |r| r.get::<_, String>(0))
        .or_else(|_| conn.query_row("SELECT value FROM settings WHERE key = 'drawer_open_on_sale'", [], |r| r.get::<_, String>(0)))
        .map(|v| v != "false")
        .unwrap_or(true);

    let drawer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let empresa_nombre: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nombre'", [], |r| r.get(0))
        .unwrap_or_else(|_| "MI NEGOCIO POS".into());

    let empresa_nit: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nit'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_regimen: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_regimen'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_direccion: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_direccion'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_telefono: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_telefono'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_ciudad: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_ciudad'", [], |r| r.get(0))
        .unwrap_or_default();

    let header_text: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_header_text'", [], |r| r.get(0))
        .unwrap_or_default();

    let footer_text: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_footer_text'", [], |r| r.get(0))
        .unwrap_or_else(|_| "¡Gracias por su compra!\nConserve su ticket.".into());

    let col_width = if paper_width.contains("80") { 48 } else { 32 };
    let separator = "-".repeat(col_width);

    // Construcción del payload binario ESC/POS
    let mut payload = Vec::new();

    // 1. Inicializar impresora (ESC @), desactivar modo multibyte chino (FS .) y seleccionar tabla CP850/CP437 (ESC t 2)
    payload.extend_from_slice(b"\x1B\x40\x1C\x2E\x1B\x74\x02");

    // 2. Si el cajón está configurado para abrir al imprimir, enviar pulso eléctrico RJ11
    if drawer_enabled && drawer_on_print {
        // Pulso Pin 2 y Pin 5 (ESC p 0 25 250)
        payload.extend_from_slice(b"\x1B\x70\x00\x19\xFA");
        payload.extend_from_slice(b"\x1B\x70\x01\x19\xFA");
    }

    // 3. Encabezado centrado con negrita + doble altura (ESC a 1, ESC ! 0x18) sin deformar el ancho
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    payload.extend_from_slice(b"\x1B\x45\x01"); // Negrita ON
    payload.extend_from_slice(&encode_escpos_text("*** TICKET DE PRUEBA ***\n"));
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita (1x ancho para no estirar letras)
    payload.extend_from_slice(&encode_escpos_text(empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00\x1B\x45\x00"); // Normal

    if !empresa_nit.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", empresa_nit.trim())));
    }
    if !empresa_regimen.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_regimen.trim())));
    }
    if !empresa_direccion.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_direccion.trim())));
    }
    if !empresa_telefono.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", empresa_telefono.trim())));
    }
    if !empresa_ciudad.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_ciudad.trim())));
    }

    for line in header_text.split('\n') {
        let clean = line.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(&encode_escpos_text(clean));
            payload.push(b'\n');
        }
    }

    // 4. Cuerpo de prueba alineado a la izquierda
    payload.extend_from_slice(b"\x1B\x61\x00"); // Izquierda
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    let now_str: String = conn
        .query_row("SELECT datetime('now', 'localtime')", [], |r| r.get(0))
        .unwrap_or_else(|_| chrono_or_fallback_time());
    payload.extend_from_slice(&encode_escpos_text(&format!("Fecha: {}\n", now_str)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Impresora: {}\n", printer_target)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Ancho papel: {} ({} col)\n", paper_width, col_width)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Corte automático: {}\n", if auto_cut { "SÍ" } else { "NO" })));
    payload.extend_from_slice(&encode_escpos_text(&format!("Apertura de cajón: {}\n", if drawer_enabled && drawer_on_print { "SÍ (Pulso RJ11)" } else { "NO" })));

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("1x PRODUCTO DEMO", "$10,000.00", col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Subtotal:", "$10,000.00", col_width))));
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita (misma línea)
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("TOTAL:", "$10,000.00", col_width))));
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // 5. Pie de página centrado
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    for line in footer_text.split('\n') {
        let clean = line.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(&encode_escpos_text(clean));
            payload.push(b'\n');
        }
    }
    payload.extend_from_slice(b"\x1B\x61\x00"); // Restaurar izquierda

    // 6. Avance de papel para salida (Feed 5 líneas)
    payload.extend_from_slice(b"\n\n\n\n\n");

    // 7. Corte de papel (GS V A 0)
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x41\x00");
    }

    // Enviar al spooler nativo de Windows
    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, &payload, "Prueba Impresion Metahabi POS")
            .map_err(|e| crate::error::AppError::Validation(e))?;
    }

    let drawer_msg = if drawer_enabled && drawer_on_print { " con pulso de cajón" } else { "" };
    Ok(format!("Ticket de prueba enviado con éxito a '{}' ({}){}", printer_target, paper_width, drawer_msg))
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
            'ú' | 'ù' | 'û' => 0xA3,
            'ü' => 0x81,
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
pub(crate) fn sale_requires_drawer(conn: &rusqlite::Connection, sale_id: i64, change_cents: i64) -> bool {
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

    let rows = match stmt.query_map(rusqlite::params![sale_id], |r| r.get::<_, i64>(0)) {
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

/// Imprime un comprobante de venta real directamente en la impresora térmica configurada (ESC/POS)
#[tauri::command]
pub fn print_sale_ticket(db: State<'_, Db>, sale_id: i64) -> AppResult<String> {
    let conn = db.conn()?;

    let receipt = crate::commands::sales::build_sale_receipt(&conn, sale_id)?;

    let printer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    if !printer_enabled {
        return Err(crate::error::AppError::Validation("La impresión de tickets está deshabilitada en la configuración del POS.".into()));
    }

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    let paper_width: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_paper_width'", [], |r| r.get(0))
        .unwrap_or_else(|_| "58mm".into());

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let drawer_on_print = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_open_on_print'", [], |r| r.get::<_, String>(0))
        .or_else(|_| conn.query_row("SELECT value FROM settings WHERE key = 'drawer_open_on_sale'", [], |r| r.get::<_, String>(0)))
        .map(|v| v != "false")
        .unwrap_or(true);

    let drawer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let header_text: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_header_text'", [], |r| r.get(0))
        .unwrap_or_else(|_| "".into());

    let footer_text: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_footer_text'", [], |r| r.get(0))
        .unwrap_or_else(|_| "¡Gracias por su compra!\nConserve este ticket para devoluciones o garantías.".into());

    let empresa_nombre: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nombre'", [], |r| r.get(0))
        .unwrap_or_else(|_| "MI NEGOCIO POS".into());

    let empresa_nit: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nit'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_regimen: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_regimen'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_direccion: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_direccion'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_telefono: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_telefono'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_ciudad: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_ciudad'", [], |r| r.get(0))
        .unwrap_or_default();

    let caja_codigo: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
        .unwrap_or_else(|_| "CAJA-01".into());

    let col_width = if paper_width.contains("80") { 48 } else { 32 };
    let separator = "-".repeat(col_width);

    let mut payload = Vec::new();

    // 1. Inicializar impresora (ESC @), desactivar modo multibyte chino (FS .) y seleccionar tabla CP850/CP437 (ESC t 2)
    payload.extend_from_slice(b"\x1B\x40\x1C\x2E\x1B\x74\x02");

    // 2. Pulso de cajón monedero (solo si está activo al imprimir y algún medio de pago de la venta abre cajón)
    if drawer_enabled && drawer_on_print && sale_requires_drawer(&conn, sale_id, receipt.change_cents) {
        payload.extend_from_slice(b"\x1B\x70\x00\x19\xFA");
        payload.extend_from_slice(b"\x1B\x70\x01\x19\xFA");
    }

    // 3. Encabezado centrado con Negrita + Doble Altura (ESC ! 0x18) para máxima nitidez sin deformar el ancho
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita
    payload.extend_from_slice(&encode_escpos_text(empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal

    if !empresa_nit.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", empresa_nit.trim())));
    }
    if !empresa_regimen.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_regimen.trim())));
    }
    if !empresa_direccion.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_direccion.trim())));
    }
    if !empresa_telefono.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", empresa_telefono.trim())));
    }
    if !empresa_ciudad.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_ciudad.trim())));
    }

    if !header_text.trim().is_empty() {
        for line in header_text.split('\n') {
            let clean = line.trim();
            if !clean.is_empty() {
                payload.extend_from_slice(&encode_escpos_text(clean));
                payload.push(b'\n');
            }
        }
    }

    payload.extend_from_slice(&encode_escpos_text(&format!("Terminal: {}\n", caja_codigo)));
    payload.extend_from_slice(&encode_escpos_text(&format!("Fecha: {}\n", receipt.created_at)));
    payload.extend_from_slice(&encode_escpos_text(&format!("TICKET: {}\n", receipt.folio)));

    if let Some(ref cashier) = receipt.cashier_name {
        payload.extend_from_slice(&encode_escpos_text(&format!("Cajero: {}\n", cashier)));
    }

    // Si es reimpresión / copia
    if receipt.reprint_count > 0 {
        payload.extend_from_slice(b"\n\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text(&format!("*** COPIA DE TICKET #{} ***\n", receipt.reprint_count)));
        payload.extend_from_slice(b"\x1B\x45\x00");
        payload.extend_from_slice(&encode_escpos_text("REIMPRESIÓN SIN VALOR FISCAL ADICIONAL\n\n"));
    }

    // Cliente
    payload.extend_from_slice(b"\x1B\x61\x00"); // Alinear a la izquierda
    let cliente_str = receipt.customer_name.as_deref().unwrap_or("Consumidor Final");
    payload.extend_from_slice(&encode_escpos_text(&format!("Cliente: {}\n", cliente_str)));
    if let Some(ref nit) = receipt.customer_tax_id {
        payload.extend_from_slice(&encode_escpos_text(&format!("Doc/NIT: {}\n", nit)));
    }

    // 4. Tabla de ítems
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x01"); // Negrita encabezado
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("CANT. DESCRIPCIÓN", "TOTAL", col_width)));
    payload.extend_from_slice(b"\x1B\x45\x00\n");
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    for item in &receipt.items {
        let qty_str = if item.quantity.fract() == 0.0 {
            format!("{:.0}", item.quantity)
        } else {
            format!("{:.2}", item.quantity)
        };
        let line_item_header = format!("{} x {}", qty_str, item.description);
        payload.extend_from_slice(&encode_escpos_text(&line_item_header));
        payload.push(b'\n');

        let price_str = format!("  Precio: {}", format_money(item.unit_price_cents));
        let total_str = format_money(item.total_cents);
        payload.extend_from_slice(&encode_escpos_text(&pad_cols(&price_str, &total_str, col_width)));
        payload.push(b'\n');
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // 5. Totales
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

    // TOTAL en Negrita + Doble Altura (ESC ! 0x18) para que "TOTAL:" y el monto queden en la misma línea
    payload.extend_from_slice(b"\x1B\x21\x18");
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("TOTAL:", &format_money(receipt.total_cents), col_width)));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // 6. Formas de pago
    payload.extend_from_slice(&encode_escpos_text("FORMAS DE PAGO:\n"));
    let mut sum_payments = 0i64;
    for payment in &receipt.payments {
        sum_payments += payment.amount_cents;
        let method_label = crate::commands::sales::format_payment_method_label(&payment.method, Some(payment.method_name.clone()));
        payload.extend_from_slice(&encode_escpos_text(&pad_cols(&format!("  {}", method_label), &format_money(payment.amount_cents), col_width)));
        payload.push(b'\n');
    }

    let total_paid_display = if receipt.paid_cents > 0 {
        receipt.paid_cents
    } else {
        sum_payments
    };
    payload.extend_from_slice(&encode_escpos_text(&pad_cols("Total Pagado:", &format_money(total_paid_display), col_width)));
    payload.push(b'\n');

    if receipt.change_cents > 0 {
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text(&pad_cols("Cambio / Vueltas:", &format_money(receipt.change_cents), col_width)));
        payload.extend_from_slice(b"\x1B\x45\x00\n");
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // 7. Pie de página centrado
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    for line in footer_text.split('\n') {
        let clean = line.trim();
        if !clean.is_empty() {
            payload.extend_from_slice(&encode_escpos_text(clean));
            payload.push(b'\n');
        }
    }
    payload.extend_from_slice(b"\x1B\x61\x00"); // Izquierda

    // 8. Feed líneas y corte de papel
    payload.extend_from_slice(b"\n\n\n\n\n");
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x41\x00");
    }

    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, &payload, &format!("Ticket {}", receipt.folio))
            .map_err(|e| crate::error::AppError::Validation(e))?;
    }

    Ok(format!("Ticket {} enviado con éxito a '{}'", receipt.folio, printer_target))
}

/// Construye el payload binario ESC/POS para el Comprobante Z de Cierre de Caja
pub fn build_shift_escpos_payload(
    conn: &rusqlite::Connection,
    shift_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
    let z = crate::commands::shifts::build_shift_z_report(conn, shift_id)?;
    let shift = &z.shift;
    let summary = &z.summary;

    let empresa_nombre: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nombre'", [], |r| r.get(0))
        .unwrap_or_else(|_| "MI NEGOCIO POS".into());

    let empresa_nit: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nit'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_direccion: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_direccion'", [], |r| r.get(0))
        .unwrap_or_default();

    let empresa_telefono: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_telefono'", [], |r| r.get(0))
        .unwrap_or_default();

    let caja_codigo: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
        .unwrap_or_else(|_| "CAJA-01".into());

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::new();

    // 1. Inicializar impresora (ESC @), desactivar modo multibyte chino (FS .) y seleccionar tabla CP850/CP437 (ESC t 2)
    payload.extend_from_slice(b"\x1B\x40\x1C\x2E\x1B\x74\x02");

    if open_drawer {
        payload.extend_from_slice(b"\x1B\x70\x00\x19\xFA");
        payload.extend_from_slice(b"\x1B\x70\x01\x19\xFA");
    }

    // 2. Encabezado centrado
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita
    payload.extend_from_slice(&encode_escpos_text(empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal

    if !empresa_nit.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT/RUT: {}\n", empresa_nit.trim())));
    }
    if !empresa_direccion.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_direccion.trim())));
    }
    if !empresa_telefono.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", empresa_telefono.trim())));
    }

    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita
    payload.extend_from_slice(&encode_escpos_text("CIERRE DE CAJA (Z)\n"));
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal
    payload.extend_from_slice(double_sep.as_bytes());
    payload.push(b'\n');

    // 3. Datos generales del turno (Alineado a la izquierda)
    payload.extend_from_slice(b"\x1B\x61\x00"); // Izquierda
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &caja_codigo, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Folio:", &shift.folio, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cajero:", &summary.user_name, col_width))));
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Apertura:", &shift.opened_at, col_width))));
    let closed_str = shift.closed_at.as_deref().unwrap_or("En curso");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Cierre:", closed_str, col_width))));

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // 4. Arqueo de Efectivo en Gaveta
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
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("CONTADO FISICO:", &format_money(declared), col_width))));
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal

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

    // 5. Desglose de Ventas por Medio de Pago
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

    if summary.total_tax_cents > 0 {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Impuestos incluidos:", &format_money(summary.total_tax_cents), col_width))));
    }

    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x21\x18"); // Doble altura + Negrita
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("TOTAL VENTAS:", &format_money(summary.total_sales_cents), col_width))));
    payload.extend_from_slice(b"\x1B\x21\x00"); // Normal
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    // 5b. Detalle de Entradas y Salidas Manuales de Caja (si hubo en el turno)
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

    // 6. Observaciones y Firmas de Entrega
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

    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado para firmas
    payload.extend_from_slice(b"\n\n");
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text(&format!("Entrega: {}\n\n\n", summary.user_name)));
    payload.extend_from_slice(&encode_escpos_text("________________________\n"));
    payload.extend_from_slice(&encode_escpos_text("Recibe / Supervisor\n"));
    payload.extend_from_slice(b"\x1B\x61\x00"); // Restaurar izquierda

    // 7. Avance de papel y corte
    payload.extend_from_slice(b"\n\n\n\n\n");
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x41\x00");
    }

    Ok((shift.folio.clone(), payload))
}

/// Imprime el Comprobante Z de Cierre de Caja en la impresora térmica configurada (ESC/POS)
#[tauri::command]
pub fn print_shift_ticket(db: State<'_, Db>, shift_id: i64) -> AppResult<String> {
    let conn = db.conn()?;

    let printer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    if !printer_enabled {
        return Err(crate::error::AppError::Validation(
            "La impresión de tickets está deshabilitada en la configuración del POS.".into(),
        ));
    }

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    let paper_width: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_paper_width'", [], |r| r.get(0))
        .unwrap_or_else(|_| "58mm".into());

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let drawer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let col_width = if paper_width.contains("80") { 48 } else { 32 };
    let (folio, payload) = build_shift_escpos_payload(&conn, shift_id, col_width, auto_cut, drawer_enabled)?;

    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, &payload, &format!("Cierre Z {}", folio))
            .map_err(|e| crate::error::AppError::Validation(e))?;
    }

    Ok(format!("Comprobante Z ({}) enviado con éxito a '{}'", folio, printer_target))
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
    conn: &rusqlite::Connection,
    movement_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
    let mov = crate::commands::shifts::load_cash_movement_by_id(conn, movement_id)?;

    let empresa_nombre: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nombre'", [], |r| r.get(0))
        .unwrap_or_else(|_| "MI NEGOCIO POS".into());

    let caja_codigo: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
        .unwrap_or_else(|_| "CAJA-01".into());

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::new();
    payload.extend_from_slice(b"\x1B\x40\x1C\x2E\x1B\x74\x02");

    if open_drawer {
        payload.extend_from_slice(b"\x1B\x70\x00\x19\xFA");
        payload.extend_from_slice(b"\x1B\x70\x01\x19\xFA");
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
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_nombre.trim())));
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
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &caja_codigo, col_width))));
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

    payload.extend_from_slice(b"\n\n\n\n\n");
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x41\x00");
    }

    Ok((mov.folio, payload))
}

#[tauri::command]
pub fn print_cash_movement_ticket(
    db: State<'_, Db>,
    movement_id: i64,
    open_drawer: Option<bool>,
) -> AppResult<String> {
    let conn = db.conn()?;

    let printer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    if !printer_enabled {
        return Err(crate::error::AppError::Validation(
            "La impresión de tickets está deshabilitada en la configuración del POS.".into(),
        ));
    }

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    let paper_width: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_paper_width'", [], |r| r.get(0))
        .unwrap_or_else(|_| "58mm".into());

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let drawer_setting = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let should_open_drawer = open_drawer.unwrap_or(false) && drawer_setting;
    let col_width = if paper_width.contains("80") { 48 } else { 32 };

    let (folio, payload) =
        build_cash_movement_escpos_payload(&conn, movement_id, col_width, auto_cut, should_open_drawer)?;

    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, &payload, &format!("Vale Caja {}", folio))
            .map_err(|e| crate::error::AppError::Validation(e))?;
    }

    Ok(format!("Vale de caja ({}) enviado con éxito a '{}'", folio, printer_target))
}

/// Imprime el Estado de Cuenta / Extracto de Cartera de un Cliente en la impresora térmica configurada (ESC/POS)
#[tauri::command]
pub fn print_customer_statement(db: State<'_, Db>, customer_id: i64) -> AppResult<String> {
    let conn = db.conn()?;

    let (customer_name, tax_id, phone, credit_limit_cents, current_balance_cents, credit_days): (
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
        .map_err(|_| crate::error::AppError::Validation(format!("Cliente con ID {} no encontrado", customer_id)))?;

    let printer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    if !printer_enabled {
        return Err(crate::error::AppError::Validation(
            "La impresión de tickets está deshabilitada en la configuración del POS.".into(),
        ));
    }

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    let paper_width: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_paper_width'", [], |r| r.get(0))
        .unwrap_or_else(|_| "58mm".into());

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let col_width = if paper_width.contains("80") { 48 } else { 32 };
    let separator = "-".repeat(col_width);

    let empresa_nombre: String = conn.query_row("SELECT value FROM settings WHERE key = 'business_name'", [], |r| r.get(0)).unwrap_or_else(|_| "METAHABI POS".into());
    let empresa_nit: String = conn.query_row("SELECT value FROM settings WHERE key = 'empresa_nit'", [], |r| r.get(0)).unwrap_or_default();
    let empresa_telefono: String = conn.query_row("SELECT value FROM settings WHERE key = 'empresa_telefono'", [], |r| r.get(0)).unwrap_or_default();

    let now_str: String = conn
        .query_row("SELECT datetime('now', 'localtime')", [], |r| r.get(0))
        .unwrap_or_else(|_| chrono_or_fallback_time());

    let mut payload: Vec<u8> = Vec::with_capacity(2048);

    // Inicializar impresora y CP437
    payload.extend_from_slice(b"\x1B\x40");
    payload.extend_from_slice(b"\x1B\x74\x00");

    // Encabezado
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    payload.extend_from_slice(b"\x1B\x45\x01"); // Negrita
    payload.extend_from_slice(&encode_escpos_text(empresa_nombre.trim()));
    payload.push(b'\n');
    payload.extend_from_slice(b"\x1B\x45\x00");

    if !empresa_nit.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT: {}\n", empresa_nit.trim())));
    }
    if !empresa_telefono.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", empresa_telefono.trim())));
    }

    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text("*** ESTADO DE CUENTA CARTERA ***\n"));
    payload.extend_from_slice(b"\x1B\x45\x00");

    // Datos del cliente
    payload.extend_from_slice(b"\x1B\x61\x00"); // Izquierda
    payload.extend_from_slice(separator.as_bytes());
    payload.push(b'\n');

    payload.extend_from_slice(&encode_escpos_text(&format!("Cliente: {}\n", customer_name)));
    if let Some(ref tid) = tax_id {
        payload.extend_from_slice(&encode_escpos_text(&format!("C.C./NIT: {}\n", tid)));
    }
    if let Some(ref ph) = phone {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", ph)));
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

    // Compras a crédito recientes
    let credit_sales = crate::commands::customers::get_customer_credit_sales_in_conn(&conn, customer_id, Some(5))
        .unwrap_or_default();

    if !credit_sales.is_empty() {
        payload.extend_from_slice(b"\x1B\x45\x01");
        payload.extend_from_slice(&encode_escpos_text("ULTIMAS COMPRAS FIADAS:\n"));
        payload.extend_from_slice(b"\x1B\x45\x00");

        for cs in &credit_sales {
            let date_part = cs.created_at.split(' ').next().unwrap_or("");
            let left = format!("{} {}", cs.folio, date_part);
            let right = format_money(cs.credit_amount_cents);
            payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(&left, &right, col_width))));
            for item in cs.items.iter().take(3) {
                let desc = if item.description.len() > 18 {
                    format!("{:.18}...", item.description)
                } else {
                    item.description.clone()
                };
                let it_str = format!("  {:.1}x {}", item.quantity, desc);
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

    // Abonos recientes
    let mut pay_stmt = conn.prepare(
        "SELECT folio, amount_cents, COALESCE(datetime(created_at, 'localtime'), created_at)
         FROM customer_payments
         WHERE customer_id = ?1
         ORDER BY created_at DESC, id DESC LIMIT 5"
    )?;
    let pay_rows = pay_stmt.query_map(params![customer_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
    })?;

    let mut has_pays = false;
    for pr in pay_rows.flatten() {
        if !has_pays {
            payload.extend_from_slice(b"\x1B\x45\x01");
            payload.extend_from_slice(&encode_escpos_text("ULTIMOS ABONOS RECIBIDOS:\n"));
            payload.extend_from_slice(b"\x1B\x45\x00");
            has_pays = true;
        }
        let date_part = pr.2.split(' ').next().unwrap_or("");
        let left = format!("{} {}", pr.0, date_part);
        let right = format!("-{}", format_money(pr.1));
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols(&left, &right, col_width))));
    }
    if has_pays {
        payload.extend_from_slice(separator.as_bytes());
        payload.push(b'\n');
    }

    // Firma de conformidad
    payload.extend_from_slice(&encode_escpos_text("\n\nFirma Cliente: _________________\nC.C.:\n"));
    payload.extend_from_slice(b"\x1B\x61\x01"); // Centrado
    payload.extend_from_slice(&encode_escpos_text("Comprobante de Cartera y Fiado\n\n"));

    // Alimentar y cortar
    payload.extend_from_slice(b"\n\n\n\n");
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x42\x00");
    }

    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, &payload, &format!("Extracto {}", customer_name))
            .map_err(|e| crate::error::AppError::Validation(e))?;
    }

    Ok(format!("Estado de cuenta de '{}' enviado a '{}'", customer_name, printer_target))
}

/// Construye el payload ESC/POS para un Comprobante de Abono a Cartera
pub fn build_customer_payment_escpos_payload(
    conn: &rusqlite::Connection,
    payment_id: i64,
    col_width: usize,
    auto_cut: bool,
    open_drawer: bool,
) -> AppResult<(String, Vec<u8>)> {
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
            crate::error::AppError::Validation(format!(
                "Comprobante de abono con ID {} no encontrado",
                payment_id
            ))
        })?;

    let empresa_nombre: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nombre'", [], |r| r.get(0))
        .or_else(|_| conn.query_row("SELECT value FROM settings WHERE key = 'business_name'", [], |r| r.get(0)))
        .unwrap_or_else(|_| "METAHABI POS".into());
    let empresa_nit: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_nit'", [], |r| r.get(0))
        .unwrap_or_default();
    let empresa_direccion: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_direccion'", [], |r| r.get(0))
        .unwrap_or_default();
    let empresa_telefono: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'empresa_telefono'", [], |r| r.get(0))
        .unwrap_or_default();
    let caja_codigo: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'caja_codigo'", [], |r| r.get(0))
        .unwrap_or_else(|_| "CAJA-01".into());

    let separator = "-".repeat(col_width);
    let double_sep = "=".repeat(col_width);

    let mut payload = Vec::with_capacity(1024);
    payload.extend_from_slice(b"\x1B\x40\x1C\x2E\x1B\x74\x02");

    if open_drawer {
        payload.extend_from_slice(b"\x1B\x70\x00\x19\xFA");
        payload.extend_from_slice(b"\x1B\x70\x01\x19\xFA");
    }

    // Encabezado centrado
    payload.extend_from_slice(b"\x1B\x61\x01");
    payload.extend_from_slice(b"\x1B\x45\x01");
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_nombre.trim())));
    payload.extend_from_slice(b"\x1B\x45\x00");

    if !empresa_nit.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("NIT: {}\n", empresa_nit.trim())));
    }
    if !empresa_direccion.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", empresa_direccion.trim())));
    }
    if !empresa_telefono.trim().is_empty() {
        payload.extend_from_slice(&encode_escpos_text(&format!("Tel: {}\n", empresa_telefono.trim())));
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
    payload.extend_from_slice(&encode_escpos_text(&format!("{}\n", pad_cols("Terminal:", &caja_codigo, col_width))));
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

    payload.extend_from_slice(b"\n\n\n\n");
    if auto_cut {
        payload.extend_from_slice(b"\x1D\x56\x42\x00");
    }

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

    let printer_enabled = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    if !printer_enabled {
        return Err(crate::error::AppError::Validation(
            "La impresión de tickets está deshabilitada en la configuración del POS.".into(),
        ));
    }

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    let paper_width: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_paper_width'", [], |r| r.get(0))
        .unwrap_or_else(|_| "58mm".into());

    let auto_cut = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_auto_cut'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let drawer_setting = conn
        .query_row("SELECT value FROM settings WHERE key = 'drawer_enabled'", [], |r| r.get::<_, String>(0))
        .map(|v| v == "true")
        .unwrap_or(true);

    let should_open_drawer = open_drawer.unwrap_or(false) && drawer_setting;
    let col_width = if paper_width.contains("80") { 48 } else { 32 };

    let (folio, payload) =
        build_customer_payment_escpos_payload(&conn, payment_id, col_width, auto_cut, should_open_drawer)?;

    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, &payload, &format!("Abono {}", folio))
            .map_err(|e| crate::error::AppError::Validation(e))?;
    }

    Ok(format!("Comprobante de abono ({}) enviado a '{}'", folio, printer_target))
}

/// Envía el pulso directo de apertura de gaveta (RJ11 ESC/POS) a la impresora configurada
#[tauri::command]
pub fn test_open_drawer(db: State<'_, Db>) -> AppResult<String> {
    let conn = db.conn()?;

    let printer_target: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'printer_target'", [], |r| r.get(0))
        .unwrap_or_else(|_| "POS-58".into());

    // Comando estándar ESC/POS para apertura de cajón (Pin 2 y Pin 5)
    let pulse_bytes = b"\x1B\x70\x00\x19\xFA\x1B\x70\x01\x19\xFA";

    #[cfg(windows)]
    {
        send_raw_to_printer_spooler(&printer_target, pulse_bytes, "Apertura Cajon Metahabi POS")
            .map_err(|e| crate::error::AppError::Validation(format!("Error abriendo cajón vía '{}': {}", printer_target, e)))?;
    }

    Ok(format!("Pulso de apertura de cajón enviado exitosamente vía '{}'", printer_target))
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
        // 'í' = 0xA1, 'á' = 0xA0, '¡' = 0xAD (sin bytes UTF-8 0xC3 ni 0xC2)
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
        use crate::commands::sales::create_sale_in_conn;
        use crate::commands::shifts::{close_shift_in_conn, open_shift_in_conn};
        use crate::models::sale::{CartItemInput, CreateSaleInput, PaymentInput};
        use crate::models::shift::{CloseShiftInput, OpenShiftInput};

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Brian Krou', 'cashier', 1)",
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
                customer_id: None,
                items: vec![CartItemInput {
                    product_id: None,
                    sku: None,
                    barcode: Some("VAR".into()),
                    description: "Producto Prueba Z".into(),
                    quantity: 1.0,
                    unit_price_cents: 1500000, // $15,000.00
                    tax_rate_bp: Some(0),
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

        let closed = close_shift_in_conn(
            &mut conn,
            &CloseShiftInput {
                declared_cents: 6500000, // $65,000.00 exacto
                notes: Some("Turno entregado sin novedad".into()),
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
        assert!(text.contains("TOTAL VENTAS:"));
        assert!(text.contains("$15,000.00"));
        assert!(text.contains("Turno entregado sin novedad"));
    }

    #[test]
    fn test_build_customer_payment_escpos_payload_includes_balances_and_method() {
        use crate::commands::customers::{record_customer_payment_in_conn, RecordCustomerPaymentInput};

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrations::run(&mut conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, full_name, role, active) VALUES (1, 'cajero1', 'Cajero Cartera', 'cashier', 1)",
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
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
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

        // Venta 1: solo Nequi (open_drawer = 0) -> NO abre cajón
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

        // Venta 2: pago mixto Nequi (0) + Efectivo (1) -> SÍ abre cajón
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

        // Si el usuario habilita open_drawer = 1 para Nequi -> ahora Venta 1 SÍ abre cajón
        conn.execute("UPDATE payment_methods SET open_drawer = 1 WHERE id = 'pm-nequi'", [])
            .unwrap();
        assert!(sale_requires_drawer(&conn, 101, 0));
    }
}

