# Fase 1: lo medido en el teléfono (sin root)

Sesión del 2026-12-01, teléfono `S226000921048135` conectado por USB en Android.
Solo lectura; no se escribió nada. `adb shell` corre como `shell` (uid 2000) y no hay
`su`.

## Estado del arranque

| Dato | Valor | Fuente |
|---|---|---|
| `ro.boot.verifiedbootstate` | `orange` | `getprop` |
| `ro.boot.flash.locked` | `0` | `getprop` |
| `ro.boot.dtb_idx` / `dtbo_idx` | `12` / `27` | `getprop` |
| Build | `RKQ1.210416.002` / `LTE_S02113.11_N_S22Flip_0.030.03` | `getprop` |
| Kernel | `4.9.227-perf` clang 10.0.7, 2022-06-08 | `adb shell cat /proc/version` |

**El bootloader ya está desbloqueado**: no hace falta desbloquear ni borrar datos.

## Particiones

`ls -l /dev/block/by-name` devuelve 58 enlaces y coincide con la tabla de la wiki de
Nura (`boot` p51, `dtbo` p45, `recovery` p52, `super` p55, `userdata` p56).
`userdata` está al 48 % (4,8 G de 10 G).

## Entrada (esto corrige la fase 0)

| Nodo | Nombre | Qué es |
|---|---|---|
| `/dev/input/event2` | `chsc_cap_touch` | táctil capacitivo, ABS_X 0–480, ABS_Y 0–640, 5 slots |
| `/dev/input/event3` | `hall_sensor` | bisagra, `SW_LID` |
| `/dev/input/event1` | `soc:matrix_keypad` | teclado físico (matriz) |
| `/dev/input/event4` | `soc:gpio_keys` | `KEY_VOLUMEUP` |
| `/dev/input/event0` | `qpnp_pon` | `KEY_POWER`, `KEY_VOLUMEDOWN` |

[fuente: `getevent -pl`, 2026-12-01]

Teclas de la matriz: `KEY_0`–`KEY_9`, `KEY_BACKSPACE`, `KEY_ENTER`, flechas, `KEY_BACK`,
`KEY_PHONE`, `KEY_HOMEPAGE`, `KEY_MICMUTE`, `KEY_NUMERIC_STAR`, `KEY_NUMERIC_POUND`,
`KEY_NUMERIC_A`, `KEY_NUMERIC_B`, `KEY_APPSELECT`. [fuente: `getevent -pl`]

## I2C

- `i2c-3`: `3-0014`, `3-0024`, `3-002e`, `3-0038`. En `0x2e` está el táctil con el
driver **`semi_touch`** (`soc/78b7000.i2c/i2c-3/3-002e`).
- `i2c-5`: `5-0034` amplificador `aw881xx_smartpa`, `5-0042`, `5-0060` conmutador
  USB `wusb3801`.

[fuente: `/sys/bus/i2c/devices/*/driver`, 2026-12-01]

## Config del kernel de fábrica (`/proc/config.gz`)

`CONFIG_TOUCHSCREEN_GOODIX_GT1X=y`, `CONFIG_SENSORS_HALL=y`,
`CONFIG_INPUT_MATRIXKMAP=y`, `CONFIG_TOUCHSCREEN_SYNAPTICS_DSX*=y`,
`CONFIG_BACKLIGHT_CLASS_DEVICE` **no**. Nodos de plataforma `soc:hall`,
`soc:matrix_keypad`, `soc:gpio_keys`, `soc:gpio-flash`.

## Correcciones a la fase 0

- El táctil **no es Synaptics**: es Goodix GT1X (`semi_touch`, I2C3 `0x2e`). El DT
  de fábrica declara synaptics en `0x22`, que aquí no tiene driver; el
  `dtbo_idx=27` real tampoco es el overlay 00 (ese es un QRD genérico).
- La bisagra **sí existe** y es `hall_sensor`/`SW_LID` (`CONFIG_SENSORS_HALL`), con
  nodo `soc:hall`.
- El teclado es una matriz (`matrix_keypad`), no teclas sueltas.

## Lo que no se pudo leer sin root

`dmesg`, `/proc/cmdline`, `/proc/partitions`, `/proc/bus/input/devices`,
`/sys/firmware/devicetree/*`, `/sys/class/leds`, y `dd` sobre cualquier partición
(devuelve 0 bytes). Sin eso no hay dumps ni GPIO del hall.
