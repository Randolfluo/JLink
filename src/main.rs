#![windows_subsystem = "windows"]
mod app;
mod driver;
mod probe;
mod startup;
mod ui;
fn main() {
    // Also available in the single-file build. No GUI, profile or network access.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--notices") {
        use std::io::Write;
        const NOTICES: &str = concat!(
            include_str!("../LICENSE"),
            "\nThird-party notices\n\n",
            include_str!("../assets/third-party.txt"),
        );
        let _ = std::io::stdout().write_all(NOTICES.as_bytes());
        return;
    }
    if let Err(message) = ui::run() {
        ui::alert(message)
    }
}
