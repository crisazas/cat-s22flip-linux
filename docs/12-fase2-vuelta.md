# Fase 2: ensayo de vuelta

Sesión del 2026-12-01. Objetivo: poder escribir `boot` y volver, y arrancar `lk2nd`.

## Lo que se probó

1. Escritura del `boot` de fábrica sobre sí mismo (`dd` en TWRP), `sha256`
   idéntico antes y después. Reinicio: Android arranca.
2. Vuelta desde TWRP: con TWRP puesta el teléfono solo arranca TWRP; se rompe con
   `fastboot erase misc` y arranca Android. **Funciona** (probado dos veces).
3. `lk2nd-msm8952` compilado (arm-none-eabi-gcc 13.2.1, `09fb57e`): 333840 bytes,
   sha256 `071c1555093f295d2d72a43c528ddd7150a1f0b8c187a428cbf999eb8ce3b961`.
4. `fastboot flash boot lk2nd.img` y `fastboot flash:raw boot lk2nd.img`: escriben
   bien, pero el teléfono cae al bootloader al reiniciar.
5. `fastboot boot lk2nd.img`: falla con `FAILED (remote: 'unknown reason')`.
6. Binario oficial de Releases 23.1 (`lk2nd-msm8952.img`, 329744 bytes, sha256
   `938d35fa5b2a6702af56b5082d19be2e3196bfec1a17bbc598b75614a9f63b05`): mismo
   resultado que el compilado.
7. `boot` de fábrica restaurado (`flash:raw`, `sha256` de `dumps/boot.img`): Android
   arranca.

## Bloqueo

El `abl` de este equipo no arranca un `boot` de lk2nd, ni compilado ni oficial, ni
por partición ni por RAM. `getvar product` sigue devolviendo `msm8937` (respuesta de
`abl`), así que lk2nd no llega a ejecutarse. El `boot` de Android sí arranca.

## Hipótesis a probar

- El `abl` valida el contenido de `boot` más allá de la cabecera (tamaño real,
  ramdisk vacío en lk2nd, `dtb` embebido).
- `lk2nd` deja `boot` con un kernel de 323 KB: probar relleno hasta el tamaño de
  fábrica o un `boot.img` con ramdisk real.
- Probar `lk1st` o escribir por EDL.

## Estado al cerrar

Android activo, bootloader desbloqueado, dumps intactos (`sha256sum -c` OK).
