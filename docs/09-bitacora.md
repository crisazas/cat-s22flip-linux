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
