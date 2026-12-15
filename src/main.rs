#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let start_hidden = std::env::args().any(|a| a == "--autostart");
    cloudfile::ui::run(start_hidden);
}
