#!/bin/sh
# Cat S22 Flip RetroArch launcher with Adreno 308 OpenGL ES 2.0 GPU rendering,
# PipeWire audio, and 1:1 physical keypad controls.

export SDL_VIDEODRIVER=wayland
export FD_MESA_DEBUG=inorder

CFG_DIR="$HOME/.config/retroarch"
CFG="$CFG_DIR/retroarch.cfg"
ROM_DIR="$HOME/Storage/Games/ROMs"
[ ! -d "$HOME/Storage" ] && ROM_DIR="$HOME/Games/ROMs"

mkdir -p "$CFG_DIR" \
	"$ROM_DIR/NES" "$ROM_DIR/SNES" "$ROM_DIR/GBC" "$ROM_DIR/GBA" \
	"$ROM_DIR/Genesis" "$ROM_DIR/PS1" "$ROM_DIR/Arcade" "$ROM_DIR/PCE" "$ROM_DIR/Atari2600"

if [ ! -f "$CFG" ]; then
	cat > "$CFG" <<EOF
video_driver = "gl"
video_context_driver = "wayland"
video_fullscreen = "true"
video_vsync = "true"
video_smooth = "false"
video_threaded = "true"
audio_driver = "pipewire"
audio_enable = "true"
menu_driver = "rgui"
rgui_aspect_ratio = "0"
rgui_browser_directory = "$ROM_DIR"
libretro_directory = "/usr/lib/libretro"
libretro_info_path = "/usr/share/libretro/info"
input_driver = "wayland"
input_player1_up = "up"
input_player1_down = "down"
input_player1_left = "left"
input_player1_right = "right"
input_player1_a = "num5"
input_player1_b = "num4"
input_player1_x = "num2"
input_player1_y = "num8"
input_player1_l = "num1"
input_player1_r = "num3"
input_player1_start = "enter"
input_player1_select = "num0"
input_menu_toggle = "f1"
input_exit_emulator = "escape"
EOF
fi

printf 'dial\n' > /run/cat-s22flip-mode-req 2>/dev/null || true
trap 'printf "abc\n" > /run/cat-s22flip-mode-req 2>/dev/null || true' EXIT INT TERM

retroarch -c "$CFG" "$@"
