mod cover;
mod gfx;
mod sway;
mod sys;
mod theme;
mod ui_bar;
mod ui_camera;
mod ui_shell;
mod wayland;

use ui_shell::Tab;

fn main() {
    let mut args = std::env::args().skip(1);
    let arg1 = args.next().unwrap_or_default();
    match arg1.as_str() {
        "--bar" => ui_bar::run_bar(),
        "--btn" => {
            let btn = args.next().unwrap_or_default();
            sway::handle_hardware_button(&btn);
        }
        "--cover" => {
            let sub = args.next().unwrap_or_else(|| "show".into());
            if sub == "off" {
                cover::cover_off();
            } else {
                let secs = args.next().and_then(|s| s.parse::<u32>().ok());
                cover::run_cover_show(secs);
            }
        }
        "--settings" | "--quick" => ui_shell::run_shell(Tab::Quick, false),
        "--themes" => ui_shell::run_shell(Tab::Quick, true),
        "--dialer" | "--phone" => ui_shell::run_shell(Tab::Phone, false),
        "--system" | "--power" => ui_shell::run_shell(Tab::System, false),
        "--tasks" | "--recents" => ui_shell::run_shell(Tab::Tasks, false),
        "--camera" => ui_camera::run_camera(),
        _ => ui_shell::run_shell(Tab::Home, false),
    }
}
