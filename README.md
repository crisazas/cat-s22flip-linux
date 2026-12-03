# Mainline Linux on the Cat S22 Flip (`cat-s22flip` / QM215)

[![Build Mainline Kernel & Shell](https://github.com/crisazas/cat-s22flip-linux/actions/workflows/ci.yml/badge.svg)](https://github.com/crisazas/cat-s22flip-linux/actions/workflows/ci.yml)
[![Pre-Release](https://img.shields.io/github/v/release/crisazas/cat-s22flip-linux?include_prereleases&label=pre-release)](https://github.com/crisazas/cat-s22flip-linux/releases)

A reproducible **Mainline Linux 7.0.0 (`arm64`) + postmarketOS (`edge`)** port and custom native Rust Wayland mobile shell for the **Cat S22 Flip** rugged flip phone (Qualcomm QM215 / Snapdragon 215, Adreno 308 GPU, 2.8" `480×640` MIPI DSI main display, 1.44" `128×128` SPI outer cover screen, 5×5 physical matrix keypad + touchscreen).

Booting autonomously via `lk2nd` + `extlinux.conf` with hardware-accelerated Sway (`WLR_RENDERER=gles2`), full PipeWire + QDSP6 `VoiceMMode1` cellular call audio, **4-panel multi-variant DSI display auto-detection**, 5 MP rear / 2 MP front cameras, LTE/3G cellular modem (calls, SMS, data, GNSS), Wi-Fi, Bluetooth, I2C accelerometer + proximity/light sensors, microSD automount, J2ME + RetroArch gaming, and a keypad-first native Rust desktop/app suite.

> **Pre-built flashable images** (`lk2nd`, `vbmeta`, compressed postmarketOS rootfs `.img.xz`, and RAM-bootable variant test images) with step-by-step `fastboot` flashing instructions are available on the [Releases page](https://github.com/crisazas/cat-s22flip-linux/releases).

---

## Screenshots (Captured Live on Device — `v0.2.0-alpha.1`)

| Home (`Rugged Amber`) | Home (`Matrix Terminal` 3×4) | Pull-Down Quick Shade | Settings Hub |
| :---: | :---: | :---: | :---: |
| ![Home Rugged Amber](docs/images/home-amber.png) | ![Home Matrix](docs/images/home-matrix.png) | ![Quick Shade](docs/images/quick-shade.png) | ![Settings Hub](docs/images/settings-hub.png) |

| 37 Themes (`Matrix` / `E-Ink` / `LCD`) | Privacy Lock Screen (`PIN` / `Pattern`) | Phone & Voice Calls (`QDSP6`) | Sensors & Spirit Level (`STK8BA58`) |
| :---: | :---: | :---: | :---: |
| ![37 Themes](docs/images/themes-37.png) | ![Lock Screen](docs/images/lock-screen.png) | ![Phone Dialer](docs/images/phone-dialer.png) | ![Sensors & Level](docs/images/sensors-level.png) |

| Files (`Internal + Data + SD`) | RetroArch (`Adreno 308 GLES2`) | FreeJ2ME-Plus (Live) | YouTube (`ytc` GLES2) |
| :---: | :---: | :---: | :---: |
| ![Files Manager](docs/images/files-manager.png) | ![RetroArch Live](docs/images/retroarch-live.png) | ![FreeJ2ME Live](docs/images/j2me-live.png) | ![YouTube Live](docs/images/youtube-ytc.png) |

---

## Hardware Support Matrix

All items marked **Working** have been measured and verified live on hardware (`Linux 7.0.0-msm8916 arm64`):

| Subsystem | Hardware / Driver | Status |
| :--- | :--- | :--- |
| **Bootloader** | `lk2nd` (Android Boot v2 + `extlinux.conf`, QM215 MTP & QRD, automatic 4-panel compatible patching) | **Working** |
| **Main Display (Multi-Panel)** | 2.8" `480×640 @ 60 Hz` 2-lane MIPI DSI built-in unified driver (`st7701s_vga`, `jd9161z_boe_ips`, `gc9503v_jutai_vga`, `rouxian_st7701s_boe`) + PM8916 PWM backlight | **Working** (`st7701s_vga` live-verified; other 3 factory tables ready for variant testing) |
| **Outer Cover Screen** | 1.44" `128×128` RGB565 SPI (`cat-s22flip-cover`, auto clock on lid close, offline charger UI, alarm banner, camera selfie preview) | **Working** |
| **GPU** | Adreno 308 (`a306a` / `FD306A`, `drm/msm` + Mesa `26.3.1` Freedreno OpenGL ES 3.0, `WLR_RENDERER=gles2` for Sway, RetroArch, `ytc` & FreeJ2ME; Falkon WebEngine isolated cleanly with `0` GPU hangs) | **Working** |
| **Touchscreen** | Chipsemi `CHSC5448` (`chipsemi-chsc5x` on I2C3 `0x2e`) | **Working** |
| **Physical Keypad** | 5×5 GPIO matrix (`cat-s22flip-keypad`) + `cat-s22flip-multitap` (`abc`/`ABC`/`123`/raw game mode, instant `<= 70 ms` badge update + hold-to-repeat nav) | **Working** |
| **Hinge / Side / Vol** | Hall sensor `SW_LID` (GPIO44), fast `pactl` / in-call hardware Volume, `Vol+`+`Vol-` Screenshot, Side Key Quick Shade toggle | **Working** |
| **Sensors (I2C)** | Sensortek `STK8BA58` 3-axis accelerometer (`0x18`, hardware auto-rotation + spirit level) + `STK3310`/`STK3335` proximity & ambient light sensor (`0x48`, in-call ear guard) over `i2c-gpio` | **Working** |
| **Audio & Voice Calls** | QDSP6 `VoiceMMode1` (`11C05000`, auto CSFB retry, calibrated earpiece `RX1` gain) + PM8916 codec + `AW88194A` SmartPA (`aw881xx_acf.bin` bundled + `super/vendor` fallback, PipeWire/UCM2) | **Working** |
| **Wi-Fi** | `wcn36xx` (`wlan0`, `qcom-smsm` `-EPROBE_DEFER` fix + `coherent_pool=4M` + Polkit rules: simultaneous 4G LTE + Wi-Fi scan/connect with `0` DXE errors, up to `135 MBit/s MCS 7`) | **Working** |
| **Bluetooth** | `btqcomsmd` (`hci0`, BlueZ + `obexd` file send/receive) | **Working** |
| **Cellular Modem & GNSS** | `4080000.remoteproc` + `rmtfs` + `tqftpserv` + `qcom_bam_dmux` (`wwan0`) + ModemManager Voice Calls (3G CSFB), SMS, Mobile Data (IPv4/IPv6), Hardware GPS NMEA + BeaconDB | **Working** |
| **Cameras** | Rear 5 MP `GC5035` (`2592×1944`) + Front 2 MP `GC02M2` (`1280×720`) via `cci` + `qcom-camss` + 10-bit C ISP (`cat-s22flip-camcap`) + cover selfie preview with clean auto-off + variant Chip ID diagnostics | **Working** |
| **Storage & microSD** | 16 GB eMMC (`HS400`, automatic `pmOS_root` expansion to `9.3 GB` inside `userdata`) + UHS-I `SDR104` multi-partition microSD (`vfat`/`exfat`/`ntfs`/`ext4` automount) | **Working** |
| **Battery, Power & RTC** | `pm8916-bms-vm` fuel gauge, `pm8916-lbc-chgr` charger, `s2idle` kernel suspend, safe offline-charging guard, automatic NTP `chronyc makestep` + PM8916 RTC closed-lid alarm wake, Flashlight torch | **Working** |

---

## Native Rust Mobile Shell & App Suite (`ui/cat-s22flip-shell`)

A single static `2.7 MB` musl-linked Rust binary (`tiny-skia` + `fontdue` + raw Wayland `layer-shell`/`xdg-shell`) designed specifically for a `480×640` flip phone with full **physical D-pad/keypad + touchscreen** parity:

- **Swipeable Home Grid, Persistent Status Bar & Dual Quick Panels:**
  - Customizable Home grids (`1×1`, `2×2`, `3×3`, `3×4`, `4×4`) with vertical or horizontal scrolling, auto-populated installed apps, and a built-in **Home Apps Organizer**.
  - **Full-Screen Pull-Down Quick Shade** (pull down top bar or press hardware Quick key) with Brightness/Volume sliders, Audio Output, Wi-Fi/Data/Bluetooth, Flashlight/Keypad Light, Auto-Rotate/Rotate, Performance/Sound Profile, and compact live **Alerts** center — plus the classic bottom-bar `Quick` tab.
  - Dedicated **Settings** app organizing Themes, Personalization & Icons, Home Apps, Wi-Fi, Bluetooth, SIM/Cellular/Data, Outer Cover Screen, Date/Time/Region, **Security & Lock Screen**, and System/Power.
- **Native Apps Included:**
  - **Phone, Live Calls & Call History:** Dialer, persisted `Recents` call log (1-tap redial/delete/clear), live in-call UI (Answer/Decline, Speaker/Earpiece live switch, Mute Mic, Call Recording, DTMF keypad, hardware Vol+/Vol- call volume, automatic `STK3310` proximity/light ear-touch guard, and persistent green return-to-call top banner).
  - **SMS Messages & Contacts:** ModemManager SMS inbox/composer with real-time incoming SMS notifications, plus persistent address book with 1-tap Call & SMS.
  - **Optional Privacy Lock Screen:** Configurable under `Settings -> Security & Lock Screen` with **Numeric PIN** (keypad + touch numpad), **Touch Pattern** (3×3 connect-the-dots + 1–9 keypad fallback), or **D-Pad Combo**, automatically armed when opening the flip lid or via `Lock Now` (salted SHA-256 local verification).
  - **Maps & GPS:** Keyless OpenStreetMap tile renderer with offline disk cache, live hardware GNSS NMEA + BeaconDB Cell/Wi-Fi indoor geolocation, Nominatim search, and D-pad/touch pan + `*`/`#` zoom.
  - **5 MP Camera & Gallery:** Live viewfinder + full-resolution 5 MP / HD RAW10 Bayer demosaiced stills (`cat-s22flip-camcap`), 3-column Gallery grid, and Bluetooth sharing.
  - **Clock & Closed-Lid RTC Alarms:** Multi-alarm scheduler with PM8916 `rtc0/wakealarm` suspend wake, 5 built-in chimes + custom audio file picker, outer cover `"ALARM!"` face, Timer, and Stopwatch.
  - **Notes, Voice Recorder & Sensors/Level:** UTF-8 memo editor (`~/Notes/`), PipeWire microphone recorder (`~/Recordings/`), and live 2D spirit level + telemetry dashboard.
  - **File Manager & USB File Share:** Live hotplug multi-partition microSD (`SD`) + Internal (`Data`) browsing, cross-filesystem Copy/Move/Paste, Bluetooth OBEX send, local `.apk` & `.jar` launching, and plug-and-play USB HTTP transfer (`http://172.16.42.1:8080`).
  - **6-Game Native Arcade:** Snake, 2048, Flappy, Dino Run, Space Invaders, and InkSpill (MIT port of `lframosferreira/bevy-games`).
- **Integrated Third-Party Apps (Keypad-Adapted & Foreground-Focused):**
  - **Falkon** (Qt6 WebEngine with D-pad spatial navigation, AdBlock, dynamic UI/font scaling, automatic Sway foreground focus, and isolated WebEngine software backend so Chromium 140's `SharedContextState` never locks up Adreno 308 while Sway composites on GPU).
  - **YouTube (`ytc`)** (bundled out of the box in `/usr/local/lib/ytc/`, Adreno 308 GLES2 + `libmpv` `rgba8` dumb-mode + PipeWire audio + full keypad & touch patch).
  - **RetroArch** (Adreno 308 GLES2 `/dev/dri/renderD128` + 9 `aarch64` cores: NES, SNES, GB/GBC, GBA, Genesis, PS1, Arcade/FBNeo, PC Engine, Atari 2600).
  - **FreeJ2ME-Plus** (Native fullscreen `480×640` Wayland frontend for classic `.jar` J2ME games with 1:1 keypad, sound, touch, and vibration).
- **Deep Personalization:** **37 handcrafted trademark-safe themes** (including Classic OS, Liquid Glass, Frutiger Aero, Retro 95/XP/7, Series 60, BlackBerry-inspired Executive/Curve/Hub/Pearl, Matrix, Cyberpunk/Neon, OLED, and E-Ink — synced across Shell, Bar, Apps, Dunst, OSD, Virtual Keyboard, and Outer 1.44" Cover Screen), **9 mixable Icon Packs** (including `Classic (Original)`), **5 Icon Shapes & 5 Icon Styles**, **6 System Animation Styles** (`Smooth`/`Snappy`/`Spring`/`Gentle`/`Minimal`/`Off`), **4 Font Families**, **5 Text Sizes (`Small`..`XXL`)**, **5 UI Scales (`Compact`..`XXL`)**, accent overrides, background textures, and bidirectional `< >` customization controls.

---

## Reproducible Build & Deployment

Every kernel patch, driver, Device Tree, native binary, udev rule, and postmarketOS package is versioned in this repository and regenerated by scripts:

```bash
# 1. Verify pinned upstream sources (Linux, lk2nd, pmaports)
./scripts/verify-sources.sh

# 2. Cross-compile Mainline Linux 7.0.0 arm64 + built-in 4-panel driver + modules + DTB
./scripts/build-kernel.sh

# 3. Cross-compile native Rust shell (aarch64-unknown-linux-musl)
./scripts/build-shell.sh

# 4. Sync kernel + device-cat-s22flip + shell + camcap into local pmaports
./scripts/pmos-sync.sh

# 5. Build RAM-bootable variant test image (for `fastboot boot` under lk2nd)
./scripts/mk-boot-test.sh

# 6. Deploy live shell & session updates to a USB-connected phone (172.16.42.1)
CATS22_PASS=<your-pass> ./scripts/deploy-shell.sh
```

See [`docs/00-INDEX.md`](docs/00-INDEX.md), [`PLAN.md`](PLAN.md), [`docs/04-environment.md`](docs/04-environment.md), and [`docs/09-logbook.md`](docs/09-logbook.md) for the complete bringup walkthrough and measurements.

---

## Next Phase (Pending Kernel & Hardware Work)

- **Reboot with USB Cable Attached (Known Quirk):** On some reboots while USB VBUS is connected to a host PC (including `fastboot reboot`), Qualcomm's factory `aboot`/`sbl1` holds on a blank screen prior to the Cat logo until the USB cable is briefly disconnected. Investigating PMIC `PON_PS_HOLD_RESET_CTL` (`0x85a`) and `lk2nd` boot-chain reset behavior.
- **Live Variant Validation (Other Cat S22 Flip Batches):** Confirm `jd9161z_boe_ips`, `gc9503v_jutai_vga`, and `rouxian_st7701s_boe` panels in the wild via `fastboot boot boot-test-variants-v0.2.0-alpha.1.img`, plus collect any `gc02m1` / `aw883xx` Chip ID reports logged in `dmesg`.
- **Qualcomm Venus (`qcom-venus`) TZ PAS Authentication:** Investigate QM215 TrustZone `-EINVAL` (`-22`) on `qcom_scm_pas_auth_and_reset(9)` to unlock hardware H.264/VP8 video decoding.
- **Camera Sensor Crop Ioctls (`libcamera` SoftwareISP):** Add `get_selection` ioctls to `gc5035.c` / `gc02m2.c` (`CONFIG_DMABUF_HEAPS_SYSTEM=y` is already enabled) for future `libcamera` `SoftwareISP` pipelines.
- **VoLTE / IMS Exploration:** Investigate open-source IMS/SIP registration stacks for networks without 3G CSFB fallback.

---

## Project Rules, Credits & License

- **Reproducible or it does not count:** Every technical claim is backed by live hardware measurements or cited sources, and every image artifact is rebuilt from scripts.
- **Never flash without a verified backup:** Keep verified partition dumps in `dumps/` (gitignored) checked with `sha256sum -c dumps/SHA256SUMS`.
- **Attribution:** See [`CREDITS.md`](CREDITS.md) for full third-party credits and licenses (Linux/MSM, postmarketOS, lk2nd, Sway, Mesa Freedreno, FreeJ2ME-Plus, `ytc`, RetroArch, `bevy-games`, `cat-shit22-kernel`).
- **Disclaimer:** Unlocking the bootloader and flashing device partitions carries brick risk and wipes user data.
- **License:** Documentation is licensed under CC BY-SA 4.0; kernel drivers/DTS/scripts/packaging are GPL-2.0-only or MIT where noted.
