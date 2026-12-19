#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;

fn main() {
    // There is no console to print to.
    std::panic::set_hook(Box::new(|info| app::fail(&format!("Ovoz to'xtadi: {info}"))));
    if let Err(error) = app::run() {
        app::fail(&format!("Ovoz ishga tushmadi: {}", error));
    }
}
