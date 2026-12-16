#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chat_ax;
mod focus;
mod hover;
mod integrations;
mod server;
mod sessions;
#[path = "shared.rs"]
mod shared;
mod state;
mod ui;
mod watcher;

use tauri::Manager;
use tauri_plugin_autostart::MacosLauncher;

fn main() {
    // Headless setup (same code the Setup window uses):
    //   ember --connect | --disconnect | --status
    if let Some(cmd) = std::env::args().nth(1) {
        let r = match cmd.as_str() {
            "--connect" => Some(integrations::connect_code_inner()),
            "--disconnect" => Some(shared::hook_uninstall()),
            "--status" => Some(Ok(
                serde_json::to_string_pretty(&shared::hook_status()).unwrap_or_default()
            )),
            _ => None,
        };
        if let Some(r) = r {
            match r {
                Ok(m) => println!("{m}"),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            ui::show_context_menu,
            ui::get_snapshot,
            ui::set_size,
            ui::ack_pet,
            ui::open_size_window,
            integrations::setup_status,
            integrations::connect_code,
            integrations::disconnect_code,
            integrations::request_accessibility,
            integrations::open_accessibility_settings,
            integrations::set_autostart,
            integrations::set_hide_details,
            integrations::set_status_text,
            integrations::set_color,
            integrations::preview_state,
            integrations::finish_setup,
            integrations::open_setup_window
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let settings = ui::load_settings(&handle);
            app.manage(state::Shared::new(settings.clone()));

            ui::setup(&handle, &settings)?;
            ui::init_window(&handle);

            integrations::self_repair(&handle);
            if !settings.onboarded {
                ui::open_setup_win(&handle);
            }

            server::spawn(handle.clone());
            state::spawn_timer(handle.clone());
            watcher::spawn(handle.clone());
            focus::spawn(handle.clone());
            hover::spawn(handle.clone());
            chat_ax::spawn(handle);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ember");
}
