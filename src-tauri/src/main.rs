#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chat_ax;
mod server;
mod state;
mod ui;
mod watcher;

use tauri::Manager;
use tauri_plugin_autostart::MacosLauncher;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .invoke_handler(tauri::generate_handler![
            ui::show_context_menu,
            ui::get_snapshot,
            ui::set_size,
            ui::ack_pet,
            ui::open_size_window
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let settings = ui::load_settings(&handle);
            app.manage(state::Shared::new(settings.clone()));

            ui::setup(&handle, &settings)?;
            ui::init_window(&handle);

            server::spawn(handle.clone());
            state::spawn_timer(handle.clone());
            watcher::spawn(handle.clone());
            chat_ax::spawn(handle);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running claude-pet");
}
