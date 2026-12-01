# Bitácora

## 2026-12-01 — Sesión 1: documentación y plan

- Se crea el repo en `~/cats22` (rama `main`) con la documentación inicial.
- Se recogen especificaciones (ficha oficial de Cat) y el estado upstream (lk2nd,
  `msm8916-mainline/linux`, pmOS).
- Hallazgo: el aparato ya está en `lk2nd` con emparejamiento por panel BOE
  `jd9161z`, y el DT de Linux queda como FIXME. El hueco es el DT del aparato.
- No se toca el teléfono. Sin conexión: `adb devices` vacío.

Pendiente de la siguiente sesión: fase 0 (lectura de fuentes) y preparar el
`fastboot`/dump de la fase 1.
