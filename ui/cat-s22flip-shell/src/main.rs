mod gfx;
mod sys;
mod theme;
mod ui_bar;
mod ui_camera;
mod ui_shell;
mod wayland;

use ui_shell::Tab;

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    match arg.as_str() {
        "--bar" => ui_bar::run_bar(),
        "--settings" | "--quick" => ui_shell::run_shell(Tab::Quick, false),
        "--themes" => ui_shell::run_shell(Tab::Quick, true),
        "--dialer" | "--phone" => ui_shell::run_shell(Tab::Phone, false),
        "--system" | "--power" => ui_shell::run_shell(Tab::System, false),
        "--tasks" | "--recents" => ui_shell::run_shell(Tab::Tasks, false),
        "--camera" => ui_camera::run_camera(),
        _ => ui_shell::run_shell(Tab::Home, false),
    }
}
