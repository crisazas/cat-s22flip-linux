# Phase 1: On-Device Measurements

Session 2026-12-01, unit `S226000921048135`. Initial inspection via non-root
`adb`, followed by temporary TWRP recovery with root for verified dumps and
live Device Tree extraction.

## Boot & Firmware State

| Field | Value | Source |
|---|---|---|
| `ro.boot.verifiedbootstate` | `orange` | `getprop` |
| `ro.boot.flash.locked` | `0` | `getprop` |
| `unlocked` (bootloader) | `yes` | `fastboot getvar` |
| `variant` | `QRD eMMC` | `fastboot getvar` |
| `ro.boot.dtb_idx` / `dtbo_idx` | `12` / `27` | `getprop` & cmdline |
| Build | `RKQ1.210416.002` / `LTE_S02113.11_N_S22Flip_0.030.03` | `getprop` |
| Stock kernel | `4.9.227-perf` (ARMv7 32-bit `zImage`, clang 10.0.7, 2022-06-08) | `cat /proc/version` & `dumps/boot.img` |
| `socinfo` | `id=386` (`0x182` QM215), `hw_plat=11` (QRD), `hw_plat_ver=65536`, `subtype=4` | `out/dmesg-factory.txt.gz` |

## Verified Partition Dumps (`dumps/`)

`boot`, `recovery`, `dtbo`, `vbmeta`, `vbmeta_system`, `persist`, `modem`,
`modemst1`, `modemst2`, and `fsg`. Each verified on-device against its source
partition via `sha256sum` and checked locally with `(cd dumps && sha256sum -c SHA256SUMS)`.

## GPT Summary

58 entries (56 used). `boot` (`p51`) and `recovery` (`p52`) 64 MiB each, `dtbo`
(`p45`) 8 MiB, `super` (`p55`) 3814 MiB, `userdata` (`p56`) 10405 MiB, `misc`
(`p27`) 1 MiB. [source: `out/gpt.bin.gz`]

## Display Panel (Corrects Phase 0)

Actual panel on this unit is **`st7701s_vga`** (not `jd9161z`):
`mdss_mdp.panel=1:dsi:0:qcom,mdss_dsi_st7701s_vga_video:1:none:cfg:single_dsi`.
[source: `out/cmdline-factory.txt.gz` & `out/dmesg-factory.txt.gz`]

Live node `qcom,mdss_dsi_st7701s_vga_video`:
- 480×640, 60 Hz, video mode, 24 bpp, 4 lanes, `lane_map_0123`, `burst_mode`.
- Porch timings: `hfp 160`, `hbp 60`, `hpw 20`, `vfp 44`, `vbp 82`, `vpw 4`.
- `t-clk-post 4`, `t-clk-pre 27`, PHY timings `8b1f1400 454a1923 23030400`.
- Reset sequence `1/120ms, 0/120ms, 1/120ms`; full on/off DCS commands in live DT.
- Backlight 1–4095 via `lcd-backlight` (LED, not PWM); `disp_vdda_eldo1` 1.2 V
  regulator on PMIC GPIO3.
- Reset GPIO60, TE GPIO24. [source: `out/dt-live/soc/qcom,mdss_mdp@1a00000/`]

## Touchscreen (Corrects Phase 0)

Live node on I2C3 (`78b7000.i2c`) address `0x2e`:
`compatible = "chipsemi,chsc_cap_touch"`, IRQ GPIO65, reset GPIO64,
`vdd`/`vio` (`l10`/`l5`), 480×640, 5 slots. [source: `out/dt-live/soc/i2c@78b7000/`]

## Physical Keypad & Buttons

- `soc:matrix_keypad` (`gpio-matrix-keypad`): 5 rows (GPIO 126, 127, 45, 97, 62)
  × 5 columns (GPIO 96, 99, 90, 89, 129), full 25-key keymap decoded from
  `out/dt-live/soc/matrix_keypad/linux,keymap` and implemented in
  `kernel/qm215-cat-s22flip.dts`.
- `gpio_keys`: Volume Up (GPIO91). Power and Volume Down via PMIC PON/RESIN.

## Hinge (Hall Switch)

`soc:hall`, `linux,gpio-int = <&tlmm 44 GPIO_ACTIVE_LOW>`, `SW_LID`.
[source: `out/dt-live/soc/hall/`]

## PMIC & USB VBUS Detect

`pm8916@0` on SPMI (`200f000.spmi`) includes `qcom,charger/qcom,usb-chgpth@1300`
with VBUS interrupt `<0x0 0x13 1 IRQ_TYPE_EDGE_BOTH>` (`qcom,pm8941-misc`),
required as `extcon` for ChipIdea USB peripheral enumeration.
[source: `out/dt-live/soc/qcom,spmi@200f000/pm8916@0/qcom,charger/`]

## I2C5 & Flash LED

- I2C5 (`7af5000.i2c`): `fsa4480@42` (audio switch), `aw88xxx_smartpa@34`
  (speaker amp), `wusb3801@60` (Type-C CC), `nq@28` (NFC).
- `gpio-flash`: GPIO33 (`qcom,leds-gpio-flash`).
