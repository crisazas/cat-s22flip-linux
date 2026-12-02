# Mainline Linux on the Cat S22 Flip (`cat-s22flip` / QM215)

[![Build Mainline Kernel & Shell](https://github.com/crisazas/cat-s22flip-linux/actions/workflows/ci.yml/badge.svg)](https://github.com/crisazas/cat-s22flip-linux/actions/workflows/ci.yml)
[![Pre-Release](https://img.shields.io/github/v/release/crisazas/cat-s22flip-linux?include_prereleases&label=pre-release)](https://github.com/crisazas/cat-s22flip-linux/releases)

A reproducible **Mainline Linux 7.0.0 (`arm64`) + postmarketOS (`edge`)** port and custom native Rust Wayland mobile shell for the **Cat S22 Flip** rugged flip phone (Qualcomm QM215 / Snapdragon 215, Adreno 308 GPU, 2.8" `480×640` MIPI DSI main display, 1.44" `128×128` SPI outer cover screen, 5×5 physical matrix keypad + touchscreen).

Booting autonomously via `lk2nd` + `extlinux.conf` with hardware-accelerated Sway (`WLR_RENDERER=gles2`), full PipeWire audio, 5 MP rear / 2 MP front cameras, cellular modem, Wi-Fi, Bluetooth, microSD automount, J2ME + RetroArch gaming, and a keypad-first native Rust desktop/app suite.

> **Pre-built flashable images** (`lk2nd`, `vbmeta`, and compressed postmarketOS rootfs `.img.xz`) with step-by-step `fastboot` flashing instructions are available on the [Releases page](https://github.com/crisazas/cat-s22flip-linux/releases).

---

## Screenshots (Captured Live on Device)

| Home (`Rugged Amber`) | Quick Settings | `Nokia 3310` + `XL` Scale | 15 Themes (`Cyberpunk 2077`) |
| :---: | :---: | :---: | :---: |
| ![Home Rugged Amber](docs/images/home-amber.png) | ![Quick Settings](docs/images/quick-settings.png) | ![Nokia 3310 XL](docs/images/home-nokia3310-xl.png) | ![Themes Cyberpunk](docs/images/themes-cyberpunk.png) |

| Home (`Matrix Terminal`) | Files (`Internal + Data + SD`) | FreeJ2ME-Plus (Live) | YouTube (`ytc` GLES2) |
| :---: | :---: | :---: | :---: |
| ![Home Matrix](docs/images/home-matrix.png) | ![Files Manager](docs/images/files-manager.png) | ![FreeJ2ME Live](docs/images/j2me-live.png) | ![YouTube Live](docs/images/youtube-ytc.png) |

---

## Hardware Support Matrix

All items marked **Working** have been measured and verified live on hardware (`Linux 7.0.0-msm8916 arm64`):

| Subsystem | Hardware / Driver | Status |
| :--- | :--- | :--- |
| **Bootloader** | `lk2nd` (Android Boot v2 + `extlinux.conf`, `ARM64: available`) | **Working** |
| **Main Display** | 2.8" `480×640 @ 60 Hz` 2-lane MIPI DSI (`panel-cat-s22flip-st7701s`) + PM8916 PWM backlight | **Working** |
| **Outer Cover Screen** | 1.44" `128×128` RGB565 SPI (`cat-s22flip-cover`, auto clock on lid close + camera selfie preview) | **Working** |
| **GPU** | Adreno 308 (`a306a`, `drm/msm` + Mesa Freedreno GLES2, `WLR_RENDERER=gles2`) | **Working** |
| **Touchscreen** | Chipsemi `CHSC5448` (`chipsemi-chsc5x` on I2C3 `0x2e`) | **Working** |
| **Physical Keypad** | 5×5 GPIO matrix (`cat-s22flip-keypad`) + `cat-s22flip-multitap` (`abc`/`ABC`/`123` + hold-to-repeat nav) | **Working** |
| **Hinge / Side / Vol** | Hall sensor `SW_LID` (GPIO44), fast `pactl` hold-repeat Volume, `Vol+`+`Vol-` Screenshot, Side Key Quick toggle | **Working** |
| **Audio** | QDSP6 + PM8916 codec + `AW88194A` SmartPA (Speaker / Earpiece / Headset / Mic via PipeWire & UCM2) | **Working** |
| **Wi-Fi** | `wcn36xx` (`wlan0`, `power_save: off`, up to `135 MBit/s MCS 7`) | **Working** |
| **Bluetooth** | `btqcomsmd` (`hci0`, BlueZ + `obexd` file send/receive) | **Working** |
| **Cellular Modem** | `4080000.remoteproc` + `rmtfs` + `tqftpserv` + `qcom_bam_dmux` (`wwan0`) + ModemManager SMS/Voice | **Working** |
| **Cameras** | Rear 5 MP `GC5035` (`2592×1944`) + Front 2 MP `GC02M2` (`1280×720`) via `cci` + `qcom-camss` + 10-bit C ISP | **Working** |
| **Storage & microSD** | 16 GB eMMC (`HS400`, `/home/cat/Storage` +3.6 GB reclaimed) + UHS-I `SDR104` microSD (`vfat`/`exfat`/`ntfs`/`ext4` automount) | **Working** |
| **Battery & Power** | `pm8916-bms-vm` fuel gauge, `pm8916-lbc-chgr` charger, `s2idle` suspend, `wusb3801` USB-C, Flashlight torch | **Working** |

---

## Native Rust Mobile Shell & App Suite (`ui/cat-s22flip-shell`)

A single static `2.1 MB` musl-linked Rust binary (`tiny-skia` + `fontdue` + raw Wayland `layer-shell`/`xdg-shell`) designed specifically for a `480×640` flip phone with full **physical D-pad/keypad + touchscreen** parity:

- **3×4 Home Grid & Persistent Status Bar:** Direct shortcuts to Camera, Phone, Messages, Browser, YouTube, Files, Gallery, RetroArch, FreeJ2ME, Clock, Calc, Apps, plus Flashlight, Alerts, and hardware Multitask switcher.
- **Native Apps Included:**
  - **5 MP Camera & Gallery:** Live viewfinder + full-resolution 5 MP / HD RAW10 Bayer demosaiced stills (`cat-s22flip-camcap`), 3-column Gallery grid, and Bluetooth sharing.
  - **Phone, SMS Messages & Contacts:** Dialer, ModemManager SMS inbox/composer, and persistent address book with 1-tap Call & SMS.
  - **Clock:** Alarms, Timer, and Stopwatch with audio chimes.
  - **File Manager & USB File Share:** Live hotplug microSD (`SD`) + Internal (`Data`) browsing, cross-filesystem Copy/Move/Paste, Bluetooth OBEX send, local `.apk` & `.jar` launching, and plug-and-play USB HTTP transfer (`http://172.16.42.1:8080`).
  - **Date, Time & Region Settings:** Auto NTP (`chronyd`), GeoIP auto-region detection, 25-region timezone picker, 12h/24h format, and manual Date/Time + RTC write.
  - **6-Game Native Arcade:** Snake, 2048, Flappy, Dino Run, Space Invaders, and InkSpill (MIT port of `lframosferreira/bevy-games`).
- **Integrated Third-Party Apps (Keypad-Adapted):**
  - **Falkon** (Qt6 WebEngine with D-pad spatial navigation, AdBlock, and dynamic UI/font scaling).
  - **YouTube (`ytc`)** (Adreno 308 GLES2 + `libmpv` `rgba8` dumb-mode + PipeWire audio + full keypad & touch patch).
  - **RetroArch** (Adreno 308 GLES2 + 9 `aarch64` cores: NES, SNES, GB/GBC, GBA, Genesis, PS1, Arcade/FBNeo, PC Engine, Atari 2600).
  - **FreeJ2ME-Plus** (Native Wayland frontend for classic `.jar` J2ME games with 1:1 keypad, sound, touch, and vibration).
- **Deep Personalization:** **15 handcrafted themes** (synced automatically across Shell, Bar, Apps, Dunst notifications, Volume OSD, Virtual Keyboard, and Outer 1.44" Cover Screen), **4 font families** (`DejaVu Sans` default, `Adwaita Sans`, `Mono Tech`, `Classic Serif`), **5 Text Sizes (`Small`..`XXL`)**, **5 UI Scales (`Compact`..`XXL`)**, sharp/round corners, optional UI sound effects, Performance/Balanced toggle, Sound Profiles (`Ring`/`Vibrate`/`Silent`), and manual 4-way screen rotation (`0°`/`90°`/`180°`/`270°`).

---

## Reproducible Build & Deployment

Every kernel patch, driver, Device Tree, native binary, udev rule, and postmarketOS package is versioned in this repository and regenerated by scripts:

```bash
# 1. Verify pinned upstream sources (Linux, lk2nd, pmaports)
./scripts/verify-sources.sh

# 2. Cross-compile Mainline Linux 7.0.0 arm64 + out-of-tree drivers + DTB
./scripts/build-kernel.sh

# 3. Cross-compile native Rust shell (aarch64-unknown-linux-musl)
./scripts/build-shell.sh

# 4. Sync kernel + device-cat-s22flip + shell + camcap into local pmaports
./scripts/pmos-sync.sh

# 5. Deploy live shell & session updates to a USB-connected phone (172.16.42.1)
CATS22_PASS=<your-pass> ./scripts/deploy-shell.sh
```

See [`docs/00-INDEX.md`](docs/00-INDEX.md), [`PLAN.md`](PLAN.md), [`docs/04-environment.md`](docs/04-environment.md), and [`docs/09-logbook.md`](docs/09-logbook.md) for the complete bringup walkthrough and measurements.

---

## Next Phase (Pending Kernel & Hardware Work)

- **Full `a306a` GPU reset / GDSC recovery in `drm/msm`:** Extend `a3xx_recover()` (`drivers/gpu/drm/msm/adreno/a3xx_gpu.c`) to cycle the QM215 GPU GDSC / GCC BCR reset so an isolated ringbuffer hang recovers cleanly without requiring a reboot.
- **Qualcomm Venus (`qcom-venus`) hardware video decoder:** Add the `venus` Device Tree node and firmware binding in `kernel/qm215-cat-s22flip.dts` (`CONFIG_VIDEO_QCOM_VENUS=m` is already compiled) to offload H.264/VP8 decoding from the CPU.
- **DMA-BUF heaps + camera sensor crop ioctls (`libcamera` SoftwareISP):** Enable `CONFIG_DMABUF_HEAPS_SYSTEM=y` and add `get_selection` ioctls to `gc5035.c` / `gc02m2.c` for future `libcamera` `SoftwareISP` pipelines.
- **I2C accelerometer DT node:** Bind the board accelerometer on I2C in `kernel/qm215-cat-s22flip.dts` to enable hardware-driven auto-rotation.

---

## Project Rules, Credits & License

- **Reproducible or it does not count:** Every technical claim is backed by live hardware measurements or cited sources, and every image artifact is rebuilt from scripts.
- **Never flash without a verified backup:** Keep verified partition dumps in `dumps/` (gitignored) checked with `sha256sum -c dumps/SHA256SUMS`.
- **Attribution:** See [`CREDITS.md`](CREDITS.md) for full third-party credits and licenses (Linux/MSM, postmarketOS, lk2nd, Sway, Mesa Freedreno, FreeJ2ME-Plus, `ytc`, RetroArch, `bevy-games`, `cat-shit22-kernel`).
- **Disclaimer:** Unlocking the bootloader and flashing device partitions carries brick risk and wipes user data.
- **License:** Documentation is licensed under CC BY-SA 4.0; kernel drivers/DTS/scripts/packaging are GPL-2.0-only or MIT where noted.
