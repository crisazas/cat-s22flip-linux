# Device

## Identity

| Field | Value | Source |
|---|---|---|
| Commercial name | Cat S22 Flip | — |
| Model / bootloader name | `S22FLIP` | [source: `lk2nd` `Documentation/devices.md` and `twrpdtgen/android_device_cat_S22FLIP`, 2026-12-01] |
| Codenames | `cat-s22-flip` (pmOS/Nura), `cat,s22flip` (lk2nd/DT) | [source: Nura/pmOS wikis, `lk2nd` `qm215-mtp.dts`, 2026-12-01] |
| Stock build | `RKQ1.210416.002`, `LTE_S02113.11_N_S22Flip_0.030.03` | [source: `getprop` on device, 2026-12-01] |
| Manufacturer | Bullitt Group for Caterpillar | [source: Wikipedia, Cat phones, 2026-12-01] |
| Release | September 2021 | [source: spec sheets, 2026-12-01] |

## Hardware

| Subsystem | Value | Source |
|---|---|---|
| SoC | Qualcomm QM215 (Snapdragon 215), 28 nm (`qcom,msm-id = <0x182 0x0>`) | [source: `cat-phones.com` & `dumps/boot.img` `DTB[12]`, 2026-12-01] |
| Android platform string | `msm8937` (`variant = QRD eMMC`, `hw_plat = 11`, `subtype = 4`) | [source: `fastboot getvar` & `out/dmesg-factory.txt.gz`, 2026-12-01] |
| CPU | 4× ARM Cortex-A53 (`0x410fd034`, ARMv8-A 64-bit; stock Android runs 32-bit ARMv7, TZ supports ARM64) | [source: `lk2nd` `ARM64: available` & `out/dmesg-factory.txt.gz`, 2026-12-01] |
| GPU | Adreno 308 (listed as Adreno 306.32 in mainline `msm8917.dtsi`) | [source: official spec & `msm8917.dtsi`, 2026-12-01] |
| RAM | 2 GiB (`0x80000000`–`0xffffffff`) | [source: `out/dmesg-mainline-1.txt`, 2026-12-01] |
| Storage | 16 GB eMMC 5.1 (`HAG4a2`, HS400) + dedicated microSD (`sdhc_2`, SDR104) | [source: `out/dmesg-mainline-1.txt`, 2026-12-01] |
| Main display | 2.8" TFT LCD 480×640, 60 Hz, 24 bpp, 4-lane DSI video (`st7701s_vga` on this unit; `jd9161z` also exists in stock DT) | [source: `out/dmesg-factory.txt.gz` & `lk2nd` `oem log`, 2026-12-01] |
| External display | 1.44" 128×128 | [source: Nura wiki, 2026-12-01] |
| Backlight | `lcd-backlight` (`panel0-backlight`, LED, 1–4095) | [source: `out/dt-live/` & TWRP `init.recovery.qcom.rc`, 2026-12-01] |
| Touchscreen | `chipsemi,chsc_cap_touch` on I2C3 `0x2e` (IRQ GPIO65, reset GPIO64) | [source: `out/dt-live/soc/i2c@78b7000/`, 2026-12-01] |
| Physical keypad | 5×5 GPIO matrix (`gpio-matrix-keypad`, 25 keys) + Volume Up (GPIO91) + PMIC Power/Vol− | [source: `out/dt-live/soc/matrix_keypad/`, 2026-12-01] |
| Hinge switch | Hall sensor (`SW_LID`) on GPIO44 active low | [source: `out/dt-live/soc/hall/`, 2026-12-01] |
| Battery | 2000 mAh removable | [source: official spec, 2026-12-01] |
| Cameras | 5 MP rear, 2 MP front | [source: official spec, 2026-12-01] |
| Audio / USB I2C5 | `fsa4480@42` audio switch, `aw88xxx_smartpa@34` amp, `wusb3801@60` Type-C, `nq@28` NFC | [source: `out/dt-live/soc/i2c@7af5000/`, 2026-12-01] |
| Stock OS | Android 11 Go (32-bit kernel `4.9.227-perf`) | [source: `out/dmesg-factory.txt.gz`, 2026-12-01] |

See [11-phase1-measured.md](11-phase1-measured.md) for all raw on-device
measurements and [03-upstream-status.md](03-upstream-status.md) for upstream
platform support.
