# Fase 1: lo medido en el teléfono

Sesión del 2026-12-01, aparato `S226000921048135`. Primero por `adb` en Android
(sin root, que bloqueó casi todo) y después con TWRP temporal, con root, para los
dumps y el DT vivo.

## Estado del arranque

| Dato | Valor | Fuente |
|---|---|---|
| `ro.boot.verifiedbootstate` | `orange` | `getprop` |
| `ro.boot.flash.locked` | `0` | `getprop` |
| `unlocked` (bootloader) | `yes` | `fastboot getvar` |
| `variant` | `QRD eMMC` | `fastboot getvar` |
| `ro.boot.dtb_idx` / `dtbo_idx` | `12` / `27` | `getprop` y cmdline |
| Build | `RKQ1.210416.002` / `LTE_S02113.11_N_S22Flip_0.030.03` | `getprop` |
| Kernel | `4.9.227-perf` clang 10.0.7, 2022-06-08 | `cat /proc/version` |

Bootloader ya desbloqueado: no se borró nada.

## Dumps (verificados, en `dumps/`)

`boot`, `recovery`, `dtbo`, `vbmeta`, `vbmeta_system`, `persist`, `modem`,
`modemst1`, `modemst2`, `fsg`. Cada uno con `sha256` comparado entre la partición y
la copia dentro del teléfono, y `SHA256SUMS` local que pasa `sha256sum -c`.

## GPT

58 entradas (56 usadas). `boot` p51 y `recovery` p52 de 65536 KiB, `dtbo` p45 de
8192 KiB, `super` p55 de 3905536 KiB, `userdata` p56 de 10654720 KiB. `misc` p27.
[fuente: `out/gpt.bin.gz`]

## Panel (corrige la fase 0)

El panel real **no es** `jd9161z`: el cmdline de arranque de este equipo pide
`qcom,mdss_dsi_st7701s_vga_video` y el `dmesg` lo confirma (`mdss_dsi_panel_init:
Panel Name = st7701s_vga video dsi panel`). `jd9161z` existe en el DT como otra
opción. [fuente: `out/cmdline-factory.txt.gz` y `out/dmesg-factory.txt.gz`]

Nodo vivo `qcom,mdss_dsi_st7701s_vga_video`:

- 480×640, 60 Hz, vídeo, 24 bpp, 4 carriles, `lane_map_0123`, `burst_mode`.
- hfp 160, hbp 60, hpw 20, vfp 44, vbp 82, vpw 4.
- `t-clk-post` 4, `t-clk-pre` 27, timings `8b1f1400 454a1923 23030400`.
- Reset `1/120ms, 0/120ms, 1/120ms`; comandos on/off completos en el nodo.
- Brillo 1–4095 por `lcd-backlight` (LED, no PWM), y `disp_vdda_eldo1` como
  regulador del panel (1,2 V).
- Reset GPIO60, TE GPIO24. [fuente: `out/dt-live/soc/qcom,mdss_mdp@1a00000/`]

## Táctil (corrige la fase 0 otra vez)

El táctil **sí es** de este equipo y el nodo vivo está en I2C3 `0x2e`:
`compatible = "chipsemi,chsc_cap_touch"`, IRQ GPIO65, reset GPIO64,
`vdd`/`vio`, resolución 480×640, 5 slots. En el `dmesg` se ve `semi_touch`
(chipsemi) y también `fts_ts` (FocalTech `0x38`), que falla al leer el chip, y un
`goodix_ts@14` y `tsc@24` sin driver activo. [fuente: `out/dt-live/soc/i2c@78b7000/`
y `out/dmesg-factory.txt.gz`]

## Teclado

`soc:matrix_keypad`, filas GPIO126, 127, 45, 97, 62; columnas GPIO96, 99, 90, 89,
129. Keymap de 8 entradas: `2:0` = 7, `1:6` = 105, `1:7` = 9, `2:1` = 2,
`2:4:10` = 10, `3:2` = 14, `4:0` = 158, `4:3:13` = 13. [fuente:
`out/dt-live/soc/matrix_keypad/`]

`gpio_keys` solo tiene `vol_up` (GPIO91). [fuente: `out/dt-live/soc/gpio_keys/`]

## Bisagra

`soc:hall`, `linux,gpio-int` = GPIO44 activo bajo, IRQ 44, `SW_LID`; `dmesg`:
`duke hall_driver_probe`. [fuente: `out/dt-live/soc/hall/`]

## I2C5

`fsa4480@42` (conmutador de audio), `aw88xxx_smartpa@34` (amplificador),
`wusb3801@60` (conmutador USB), `nq@28` (NFC). [fuente:
`out/dt-live/soc/i2c@7af5000/`]

## Flash

`gpio-flash` en GPIO33 (`qcom,leds-gpio-flash`). [fuente:
`out/dt-live/soc/gpio-flash/`]

## Ficheros de esta fase

- `out/gpt.bin.gz`, `out/partitions.txt.gz`, `out/dt-live.tar.gz`,
  `out/dmesg-factory.txt.gz`, `out/cmdline-factory.txt.gz`,
  `out/cmdline-twrp.txt.gz` (ignorados por git; se regeneran con
  `scripts/dump-partitions.sh` y `scripts/dump-live.sh`).
- `dumps/*.img` + `dumps/SHA256SUMS`.
