mod cover;
mod gfx;
mod lock;
mod sway;
mod sys;
mod theme;
mod ui_apps;
mod ui_bar;
mod ui_calc;
mod ui_camera;
mod ui_clock;
mod ui_contacts;
mod ui_files;
mod ui_gallery;
mod ui_games;
mod ui_j2me;
mod ui_maps;
mod ui_messages;
mod ui_notes;
mod ui_notifs;
mod ui_recorder;
mod ui_sensors;
mod ui_shell;
mod ui_terminal;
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
        "--gallery" | "--photos" => ui_gallery::run_gallery(args.next()),
        "--files" => ui_files::run_files(),
        "--calc" => ui_calc::run_calc(),
        "--apps" | "--store" => ui_apps::run_apps(),
        "--terminal" | "--term" => ui_terminal::run_terminal(),
        "--notifs" | "--notifications" => ui_notifs::run_notifs(),
        "--games" | "--arcade" => ui_games::run_games(),
        "--j2me" | "--freej2me" => ui_j2me::run_j2me(args.next()),
        "--messages" | "--sms" => ui_messages::run_messages(),
        "--clock" | "--alarm" => ui_clock::run_clock(),
        "--contacts" => ui_contacts::run_contacts(),
        "--maps" | "--gps" => ui_maps::run_maps(),
        "--notes" => ui_notes::run_notes(),
        "--recorder" | "--voice" => ui_recorder::run_recorder(),
        "--sensors" | "--level" => ui_sensors::run_sensors(),
        _ => ui_shell::run_shell(Tab::Home, false),
    }
}
