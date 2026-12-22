#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod i18n;
mod launcher_paths;
mod models;
mod platform;
mod services;
mod state;
mod store;
mod tools;
mod ui;

fn main() {
    if let Err(e) = app::run_app() {
        eprintln!("DaenLauncher 启动失败: {e}");
    }
}
