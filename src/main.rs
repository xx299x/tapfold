#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod applications;
mod controls;
#[cfg(any(test, target_os = "macos"))]
mod mac_keys;
#[cfg(target_os = "macos")]
mod macos;
mod sidebar;
mod startup;
mod studio;
mod update;
mod windows;

mod backend;
mod catalog;
mod cloud;
mod config;
mod desktop;
mod fullscreen;
#[cfg(target_os = "linux")]
mod launch;
mod profile;

mod capture;
mod cli;

fn main() -> std::process::ExitCode {
    match cli::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{}", serde_json::json!({"error":format!("{err:#}")}));
            std::process::ExitCode::FAILURE
        }
    }
}
