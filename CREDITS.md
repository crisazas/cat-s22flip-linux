# Open-Source Credits & Attribution

The **cats22** mainline Linux port and native Rust mobile shell for the Cat S22 Flip
are built upon the work of many free and open-source software projects and contributors.

## Kernel, Firmware & Hardware Enablement

- **Linux Kernel (`v7.0`) & `msm8916-mainline` community** — ARM64 kernel, Qualcomm
  QM215 / MSM8917 SoC support, `drm/msm` Adreno 3xx & MDP5 display drivers, `qcom-camss`
  camera subsystem, `wcn36xx` Wi-Fi, `btqcomsmd` Bluetooth, `qcom_q6v5_mss` / `qcom_q6v5_adsp`
  remoteproc, `qcom-smd-rpm`, `rpmpd`, `pm8916-bms-vm`, and `pm8916-lbc-chgr` (GPL-2.0).
- **lk2nd (`msm8916-mainline/lk2nd`)** — Secondary Little Kernel bootloader enabling
  64-bit ARM64 mainline Linux boot on the Cat S22 Flip (BSD-3-Clause).
- **Mesa & Freedreno** — Open-source OpenGL ES 2.0/3.0 Gallium3D driver (`FD308`) for
  Qualcomm Adreno 308 (MIT).
- **Qualcomm Linux Firmware (`linux-firmware`)** — Adreno `a300_pm4.fw` / `a300_pfp.fw`
  microcode and WCNSS/QDSP6 firmware infrastructure.
- **GalaxyCore Camera Drivers & Community References:**
  - `gc5035` rear 5 MP sensor driver (GPL-2.0).
  - `gc02m2` front 2 MP sensor driver reference ([`cringeops/gc02m2`](https://github.com/cringeops/gc02m2) & Rockchip Linux kernel, GPL-2.0).
- **Cat S22 Flip Keypad & Device Research:**
  - Matrix keypad pinout & bring-up reference ([`axelwar716/cat-shit22-kernel`](https://github.com/axelwar716/cat-shit22-kernel), GPL-2.0).
  - Chipsemi `chsc5x` capacitive touchscreen protocol & Awinic `aw88194` SmartPA codec bring-up.

## Distribution, Compositor & Userspace Engines

- **postmarketOS (`pmaports`, `soc-qcom-msm89x7`)** — Mobile Linux distribution, device
  packaging, UCM2 audio integration, and official Adreno 308 Freedreno/GTK4 quirk
  research (`FD_MESA_DEBUG=inorder`, `GSK_RENDERER=cairo`) (GPL-3.0 / BSD-3-Clause).
- **Alpine Linux & musl libc** — Lightweight, secure root filesystem, `apk` package
  manager, OpenRC init, and static musl toolchain (MIT).
- **Sway & wlroots** — Lightweight Wayland tiling compositor, IPC protocol, and native
  flip-lid / hardware keybind support (MIT).
- **Falkon (KDE / Qt6 WebEngine)** (`falkon.org`) — Lightweight, full-featured Qt6 WebEngine web browser with built-in AdBlock and spatial navigation for physical D-pad browsing (GPL-3.0).
- **Chromium** — Optional full Wayland web browser fallback (BSD-3-Clause).
- **BadWolf & WebKitGTK** (`hacktivis.me/projects/badwolf`) — Optional minimalist fallback web browser (BSD-3-Clause / LGPL-2.1).
- **OpenJDK 17 (`openjdk17-jre`)** — Java Virtual Machine runtime powering FreeJ2ME-Plus (GPL-2.0 with Classpath Exception).
- **SDL2 (`libsdl2`)** — Native Wayland + OpenGL ES 2.0 media/UI layer powering `ytc` (Zlib).
- **mpv & FFmpeg** — Hardware/software video and audio playback engine (GPL-2.0+ / LGPL-2.1+).
- **dunst (`dunst` / `dunstctl`)** — Lightweight Wayland notification daemon backing the
  native Rust Notification Center (BSD-3-Clause).
- **wvkbd (`wvkbd-mobintl`)** — Minimalist Wayland on-screen keyboard (GPL-3.0).
- **PipeWire, WirePlumber, ModemManager, NetworkManager, BlueZ (`bluez-obexd`), `rmtfs`, `qrtr`, `tqftpserv`** —
  Core audio, cellular modem, networking, and Bluetooth/OBEX Object Push file transfer services.
- **tremor, grim, swayidle, swaybg** — Haptic vibration motor helper, Wayland screenshot
  capture, idle management, and background utilities.
- **DejaVu Fonts** — Crisp sans-serif (`DejaVuSans`) and monospace (`DejaVuSansMono`)
  typography (Bitstream Vera / Public Domain).

## Native Rust Mobile Shell (`ui/cat-s22flip-shell`) Crates

- **`wayland-client`, `wayland-protocols`, `wayland-protocols-wlr` (`wayland-rs`)** —
  Pure-Rust Wayland client & layer-shell / xdg-shell protocol bindings (MIT).
- **`tiny-skia`** — Fast, safe 2D vector rasterizer (BSD-3-Clause).
- **`fontdue`** — Fast pure-Rust TrueType font rasterizer (MIT / Apache-2.0 / Zlib).
- **`jpeg-encoder`** — Pure-Rust JPEG encoder for dual-camera photo capture (MIT / Apache-2.0).
- **`zune-jpeg` & `zune-core`** — High-speed pure-Rust JPEG decoder for Gallery (MIT / Apache-2.0 / Zlib).
- **`png`** — Pure-Rust PNG decoder for Gallery (MIT / Apache-2.0).
- **`libc`** — Raw POSIX / Linux PTY, `statvfs`, and `ioctl` bindings (MIT / Apache-2.0).

## Arcade Games Suite (`ui/cat-s22flip-shell/src/ui_games.rs`)

- **[`lframosferreira/bevy-games`](https://github.com/lframosferreira/bevy-games)** —
  Copyright © 2023 `lframosferreira` (**MIT License**). All 6 finished arcade games
  (**Snake**, **2048**, **Flappy Bird**, **Chrome Dino**, **Space Invaders**, and
  **InkSpill**) were adapted and ported to our native `tiny-skia` Wayland engine so they
  run at 60 FPS with physical keypad + touch controls on Adreno 308.
- **Al Sweigart (`inventwithpython.com`)** — Original InkSpill flood-fill game concept
  credited by `lframosferreira/bevy-games`.

## YouTube Client (`ytc`) & J2ME Emulator (`FreeJ2ME-Plus`)

- **[`christopher-roelofs/ytc`](https://github.com/christopher-roelofs/ytc)** —
  Native SDL2 + `libmpv` YouTube client for handheld/keypad devices.
  - **Required Notice: Copyright (c) 2026 Christopher Roelofs**
  - Licensed under the **PolyForm Noncommercial License 1.0.0**
    (<https://polyformproject.org/licenses/noncommercial/1.0.0>) — permitted for
    noncommercial/personal use, modification, and sharing; commercial use is prohibited
    without a separate commercial license from the copyright holder.
- **[`TASEmulators/freej2me-plus`](https://github.com/TASEmulators/freej2me-plus)** —
  J2ME (Java ME) phone game emulator integrated natively with the Cat S22 Flip 5×5
  physical keypad, 480×640 display, and PipeWire/ALSA audio.
  - Licensed under the **GNU General Public License v3.0 or later (GPL-3.0-or-later)**.
  - Includes third-party components: **JLayer** (LGPL-2.1), **ObjectWeb ASM**
    (BSD-3-Clause), and **MascotME / MascotCapsuleV3** by Roman Lahin (`rmn20`, MIT).

## RetroArch & Libretro Emulation Cores

- **[RetroArch & Libretro](https://www.libretro.com/)** — Open-source emulation frontend
  running on native Wayland with Adreno 308 OpenGL ES 2.0 (`video_driver = "gl"`),
  PipeWire audio, and 1:1 Cat S22 Flip keypad mapping (GPL-3.0).
- **Pre-installed 60-FPS Libretro Cores** (Alpine `edge` `aarch64`):
  - **FCEUmm** (NES / Famicom, GPL-2.0)
  - **Snes9x** (Super Nintendo / SNES, non-commercial / Snes9x license)
  - **Gambatte** (Game Boy / Game Boy Color, GPL-2.0)
  - **mGBA** (Game Boy Advance, MPL-2.0)
  - **Genesis Plus GX** (Sega Genesis / Mega Drive / Master System / Game Gear, non-commercial)
  - **PCSX ReARMed** (PlayStation 1 ARM-optimized, GPL-2.0)
  - **FinalBurn Neo (FBNeo)** (Arcade / CPS1-3 / Neo Geo, non-commercial)
  - **Beetle PCE Fast** (PC Engine / TurboGrafx-16, GPL-2.0)
  - **Stella 2014** (Atari 2600, GPL-2.0)
