//! Desktop shell entry point (TASK 001b).
//!
//! The shell is a thin presentation adapter: every feature goes through
//! application commands backed by `abc-application` (handbook §9). For now
//! that is exactly one command — `ping` — proving the
//! frontend → application-command path. Library features land here as
//! commands delegating to `abc-library` services.

#![forbid(unsafe_code)]

/// Liveness probe: resolves in the application layer (`abc_application::ping`).
#[tauri::command]
fn ping() -> String {
    abc_application::ping().to_string()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![ping])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
