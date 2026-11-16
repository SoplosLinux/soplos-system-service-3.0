mod commands;
mod system_theme;
mod utils;

pub use commands::privileged::run_request_file;
pub use utils::{fix_unreachable_input_method, is_running_in_vm};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![system_theme::get_system_theme, commands::environment::get_environment_info, commands::overview::get_overview, commands::services::list_services, commands::services::service_details, commands::privileged::run_action, commands::privileged::run_actions, commands::privileged::run_user_action, commands::privileged::undo_history, commands::history::history_list, commands::timers::list_timers, commands::system::get_system_info, commands::journal::get_journal_errors, commands::logs::query_logs, commands::logs::export_log, commands::optimization::scan_optimization, commands::boot::boot_analysis, commands::boot::boot_history, commands::journal_access::journal_access, commands::diagnosis::diagnose])
        .run(tauri::generate_context!())
        .expect("error while running Soplos System Service");
}
