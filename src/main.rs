#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    let start_hidden = std::env::args().any(|a| a == "--autostart");
    cloudfile::ui::run(start_hidden);
}
