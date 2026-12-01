# Bitácora

## 2026-12-01 — Sesión 1: documentación y plan

- Se crea el repo en `~/cats22` (rama `main`) con la documentación inicial.
- Se recogen especificaciones (ficha oficial de Cat) y el estado upstream (lk2nd,
  `msm8916-mainline/linux`, pmOS).
- Hallazgo: el aparato ya está en `lk2nd` con emparejamiento por panel BOE
  `jd9161z`, y el DT de Linux queda como FIXME. El hueco es el DT del aparato.
- No se toca el teléfono. Sin conexión: `adb devices` vacío.

## 2026-12-01 — Sesión 1 (cont.): fuentes aportadas por el usuario

- El usuario aporta el árbol TWRP `twrpdtgen/android_device_cat_S22FLIP` y la wiki de
  Nura. Se incorporan como fuentes: tabla de particiones completa (56), tamaño de
  `boot`/`recovery`/`super`, plataforma declarada `msm8937`, chip táctil `hbtp_vm`,
  build de fábrica y cmdline.
- La wiki de Nura marca el aparato como **not booting**: nadie ha arrancado Linux en
  él todavía, así que este repo no repite un camino hecho.
- Nuevo dato de vuelta: OTA de fábrica v0.029.04 / v0.030.03 y procedimiento en XDA.
- Las wikis de pmOS y Nura están tras Anubis: se leen con el navegador real
  (`browse`), no con `curl`.

Pendiente de la siguiente sesión: fase 0 (lectura de fuentes, incluido el
`dtb.img` del árbol TWRP) y preparar el `fastboot`/dump de la fase 1.

## 2026-12-01 — Sesión 2: fase 0

- Clonados y anclados `lk2nd` (`09fb57e`), `linux` (`ea3a5c5`) y el árbol TWRP
  (`4bd7289`) en `sources.lock`, con `sha256` de sus binarios; `verify-sources.sh`
  los comprueba y pasa.
- Descompilado el DT de fábrica (`dump-factory-dt.sh`): el `dtb.img` es la plantilla
  APQ8016; el hardware real está en el `dtbo` (30 overlays). El 00 trae el panel BOE
  `jd9161z` (fragment@23), las teclas (fragment@1) y el GPIO del panel
  (reset 60, TE 24, enable 98, PWM MPP4).
- El táctil es Synaptics DSX v26 en I2C3 `0x22`, IRQ 65, reset 64, reguladores
  l10/l5; el kernel de fábrica (`4.9.227-perf`) lo lleva como `synaptics_dsx_i2c` y
  mainline no tiene driver equivalente.
- Sin bisagra ni sensores en el DT de fábrica: pasan a medirse en el teléfono.
- Resultado y piezas por escribir: `docs/10-fase0-lectura.md`.

Fase 0 cerrada. Siguiente: fase 1, que necesita el teléfono conectado.

## 2026-12-01 — Sesión 3: fase 1 parcial (sin root)

- Teléfono conectado (`S226000921048135`), bootloader ya **desbloqueado** (`orange`,
  `flash.locked=0`): no hay que desbloquear ni borrar datos.
- Medido y en `docs/11-fase1-medido.md`: 58 particiones, táctil **Goodix GT1X**
  (`semi_touch`, i2c-3 `0x2e`), bisagra `hall_sensor`/`SW_LID`, teclado en matriz,
  amplificador `aw881xx_smartpa` y `wusb3801`.
- Corregido de la fase 0: el táctil no es Synaptics y la bisagra sí existe; el
  `dtbo_idx=27` real no es el overlay 00.
- Bloqueo: sin root no hay `dmesg`, `/proc/cmdline`, DT vivo ni `dd` sobre
  particiones (0 bytes). Fase 1 **no cerrada**: faltan dumps y GPIO.

Siguiente: root (Magisk o `su` de depuración) o, en su defecto, `fastboot fetch`
con el teléfono en bootloader.

## 2026-12-01 — Sesión 4: fase 1 con TWRP (sin root instalado)

- `fastboot fetch` no existe en este `abl`; se elige el método de la guía: TWRP
  temporal en `recovery` y vuelta con `recoveryV29` o `fastboot erase misc`.
- `adb` en TWRP solo aparece tras desactivar MTP en Mount (paso 7 de la guía).
- Con root de TWRP: 10 dumps verificados por `sha256` (en `dumps/`), GPT, cmdline,
  `dmesg` y DT vivo (`out/`). Scripts `dump-partitions.sh` y `dump-live.sh`.
- Corregido: panel `st7701s_vga` (no `jd9161z`) y táctil `chipsemi,chsc_cap_touch`
  en I2C3 `0x2e` (no Synaptics). Bisagra `soc:hall` GPIO44, teclado matricial
  GPIO126/127/45/97/62 × 96/99/90/89/129, flash GPIO33.
- Fase 1 cerrada (ver `docs/11-fase1-medido.md`). El teléfono sigue en TWRP.
