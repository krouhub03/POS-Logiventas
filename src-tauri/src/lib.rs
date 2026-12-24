mod commands;
mod db;
mod erp_client;
mod error;
mod models;
pub mod security;

use tauri::{Emitter, Manager};

use crate::db::Db;
use crate::erp_client::ErpClient;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }))
            .plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("Metahabi POS");
            }
            let db_path = app.path().app_data_dir()?.join("logiventa.db");
            let db = Db::open(&db_path)?;
            app.manage(db.clone());
            app.manage(ErpClient::new());
            // 🚀 Iniciar Daemon de Sincronización Automática Continua en segundo plano
            commands::sync::start_sync_daemon(app.handle().clone(), db);
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if let Some(db) = window.try_state::<Db>() {
                        if let Ok(conn) = db.conn() {
                            let open_shifts: i64 = conn
                                .query_row(
                                    "SELECT COUNT(*) FROM cash_sessions WHERE status = 'open'",
                                    [],
                                    |r| r.get(0),
                                )
                                .unwrap_or(0);

                            if open_shifts > 0 {
                                api.prevent_close();
                                let _ = window.emit("pos://request-close-app", ());
                                return;
                            }
                        }
                    }
                }
                tauri::WindowEvent::Destroyed => {
                    if let Some(db) = window.try_state::<Db>() {
                        let db_clone = db.inner().clone();
                        tauri::async_runtime::block_on(async move {
                            commands::auth::notify_terminal_shutdown(&db_clone).await;
                        });
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::system::app_info,
            commands::system::toggle_fullscreen,
            commands::system::set_fullscreen,
            commands::system::minimize_window,
            commands::system::restart_app,
            commands::system::close_app,
            commands::products::list_products,
            commands::products::search_products_paged,
            commands::products::find_product_by_barcode,
            commands::products::get_product,
            commands::products::create_product,
            commands::products::update_product,
            commands::products::delete_product,
            commands::products::adjust_stock,
            commands::products::list_warehouses,
            commands::products::list_pos_terminals,
            commands::products::list_inventory_movements,
            commands::products::list_product_tags,
            commands::products::list_contextual_tags,
            commands::products::create_product_tag,
            commands::products::update_product_tag,
            commands::products::delete_product_tag,
            commands::products::list_categories,
            commands::products::list_categories_detailed,
            commands::products::create_category,
            commands::products::update_category,
            commands::products::delete_category,
            commands::products::get_product_components,
            commands::products::save_product_components,
            commands::excel_io::preview_products_xlsx,
            commands::excel_io::execute_products_xlsx_import,
            commands::excel_io::export_products_xlsx,
            commands::auth::get_terminal_status,
            commands::auth::validate_terminal_session,
            commands::auth::pair_terminal_code,
            commands::auth::pair_terminal_login,
            commands::auth::sync_users_from_erp,
            commands::auth::list_local_cashiers,
            commands::auth::login_cashier_pin,
            commands::auth::login_cashier_user_pin,
            commands::auth::change_cashier_pin,
            commands::auth::unpair_terminal,
            commands::auth::forget_terminal,
            commands::auth::reconnect_terminal,
            commands::auth::disconnect_terminal_temporarily,
            commands::sales::create_sale,
            commands::sales::emit_sale_dian_or_contingency,
            commands::sales::get_last_sale,
            commands::sales::get_today_summary,
            commands::sales::list_recent_sales,
            commands::sales::list_remote_sales,
            commands::sales::get_remote_sale_detail,
            commands::sales::get_sale_detail,
            commands::sales::register_sale_reprint,
            commands::sales::create_sale_return,
            commands::reports::get_sales_analytics,
            commands::settings::get_all_settings,
            commands::settings::update_settings,
            commands::printers::list_system_printers,
            commands::printers::test_print_ticket,
            commands::printers::test_open_drawer,
            commands::printers::open_cash_drawer_authorized,
            commands::printers::list_drawer_open_events,
            commands::printers::print_sale_ticket,
            commands::printers::print_sale_receipt_snapshot,
            commands::printers::print_sale_return_ticket,
            commands::printers::print_shift_ticket,
            commands::printers::print_cash_movement_ticket,
            commands::printers::print_customer_statement,
            commands::printers::print_customer_payment_ticket,
            commands::sync::verify_and_reserve_stock,
            commands::sync::release_stock_reservation,
            commands::sync::sync_catalog_from_erp,
            commands::sync::dispatch_sync_outbox,
            commands::sync::pull_inventory_deltas,
            commands::sync::get_sync_status,
            commands::sync::sync_payment_methods,
            commands::sync::get_payment_methods,
            commands::sync::toggle_payment_method_terminal_status,
            commands::sync::toggle_payment_method_open_drawer,
            commands::sync::sync_warehouses,
            commands::sync::sync_customers,
            commands::sync::query_remote_kardex,
            commands::shifts::get_active_shift,
            commands::shifts::open_shift,
            commands::shifts::get_shift_summary,
            commands::shifts::get_today_shift_open_context,
            commands::shifts::close_shift,
            commands::shifts::list_shift_cash_movements,
            commands::shifts::record_cash_movement,
            commands::shifts::void_cash_movement,
            commands::customers::get_customers,
            commands::customers::get_customer,
            commands::customers::search_customers,
            commands::customers::create_customer,
            commands::customers::update_customer,
            commands::customers::update_customer_credit,
            commands::customers::record_customer_payment,
            commands::customers::get_customer_payments,
            commands::customers::get_customer_credit_sales,
            commands::customers::get_customer_remote_movements,
            commands::images::save_product_image_local,
            commands::images::delete_product_image_local,
            commands::images::get_product_image_base64,
            commands::license::get_plan_info,
            commands::license::validate_license,
            commands::orders::sync_suppliers,
            commands::orders::list_suppliers,
            commands::orders::get_purchase_projection,
            commands::orders::get_product_sales_history,
            commands::orders::set_product_expiration_date,
            commands::orders::set_product_shelf_life_days,
            commands::orders::create_purchase_order,
            commands::orders::update_draft_purchase_order,
            commands::orders::delete_draft_purchase_order,
            commands::orders::schedule_purchase_order,
            commands::orders::receive_purchase_order,
            commands::orders::list_purchase_orders,
            commands::orders::update_purchase_order_status,
            commands::orders::get_product_suppliers,
            commands::orders::set_product_suppliers,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
