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
