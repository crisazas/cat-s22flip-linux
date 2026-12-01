# Plan

Estado: **plan y documentación. El teléfono no se ha tocado.**

Cada fase es una sesión, tiene un criterio de salida y termina con el teléfono
arrancando Android o con la vuelta aplicada. Ninguna fase empieza sin la anterior
cerrada. El contexto está en [`docs/00-INDICE.md`](docs/00-INDICE.md).

## Fase 0 — Lectura, sin teléfono

Leer el `qm215-mtp.dts` de lk2nd, el intento del SM-T380, `msm8917.dtsi`, el
`devices.md` de lk2nd y el árbol TWRP `twrpdtgen/android_device_cat_S22FLIP`
(sobre todo su `prebuilt/dtb.img`, para sacar GPIO y periféricos). Salida: lista de
lo que se reutiliza y de lo que hay que escribir desde cero, y `sources.lock` con
los commits anclados.

**Criterio de salida:** `sources.lock` con commits y `sha256`, y la lista de piezas
por escribir, sin ningún "ya veremos".

**Cerrada el 2026-12-01**: `sources.lock`, `scripts/verify-sources.sh`,
`scripts/dump-factory-dt.sh` y [`docs/10-fase0-lectura.md`](docs/10-fase0-lectura.md).

## Fase 1 — Reconocimiento (solo lectura)

Desbloquear el bootloader si hace falta y volver a bloquear no es posible: se decide
aquí. Con el teléfono conectado: identidad (`getprop`), particiones
(`/dev/block/by-name`), DT de fábrica, GPIO y chips por `dmesg` e `i2c`. Dump
verificado de `boot`, `dtbo`, `vbmeta` y `persist` con `sha256` versionado.

**Criterio de salida:** `dumps/SHA256SUMS` commiteado y la ficha de
[`docs/01-dispositivo.md`](docs/01-dispositivo.md) completada con datos medidos.

## Fase 2 — Ensayo de vuelta

Escribir el `boot.img` de fábrica sobre sí mismo y comprobar que arranca; luego
`lk2nd` en `boot` por `fastboot` y arrancar Android desde su menú.

**Criterio de salida:** ida y vuelta hechas dos veces sin brick.

## Fase 3 — DT del aparato

Escribir `qm215-cat-s22flip.dts` partiendo de `msm8917-xiaomi-riva.dts` y de los
datos de la fase 1: panel BOE `jd9161z`, táctil, teclas y bisagra, batería, sensores,
Wi-Fi. Primero solo lo necesario para arrancar a consola.

**Criterio de salida:** el DT compila (`make dtbs`) y arranca en `lk2nd` con consola
por USB, sin driver de display todavía.

## Fase 4 — Pantalla

`simple-framebuffer` con el framebuffer que deje `lk2nd`; después driver de panel DSI
generado con `linux-mdss-dsi-panel-driver-generator`.

**Criterio de salida:** imagen estable en la pantalla principal. Si tras dos sesiones
no hay imagen, se congela el port ([criterio de abandono](docs/05-riesgos.md)).

## Fase 5 — Rootfs y entrada

Rootfs arm64 mínima en microSD (no toca `userdata`), consola, después táctil y teclado
físico (driver propio) y bisagra.

**Criterio de salida:** sesión usable a mano en el teléfono.

## Fase 6 — Resto de hardware

Audio, cámaras, sensores, suspend y, si se puede, módem. En ese orden; el módem al
final porque es el que más puede fallar.

**Criterio de salida:** lista de lo que funciona y lo que no, medida, no supuesta.

## Fase 7 — Upstream

Partir los cambios en commits enviables y mandarlos a la lista de Linux y a `lk2nd`
(quitar el FIXME).

**Criterio de salida:** parches enviados y enlazados en la bitácora.
