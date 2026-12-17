// Sin consola al abrir la app en Windows (solo en compilaciones de publicación).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> iced::Result {
    duomusic_desktop::app::run()
}
