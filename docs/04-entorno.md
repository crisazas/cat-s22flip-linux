# Entorno

Objetivo: que cualquiera reconstruya el mismo resultado en una máquina limpia.

## Anfitrión

- Linux x86_64 con `git`, `make`, `gcc`, `bc`, `bison`, `flex`, `libssl-dev`,
  `dtc`, `python3`, `adb` y `fastboot`.
- Toolchain cruzada aarch64: la que fije `scripts/toolchain.sh` (por escribir en
  fase 0). Se ancla por versión y `sha256`.

## Fuentes ancladas

- Kernel: `msm8916-mainline/linux`, rama `master`, commit anotado en
  `sources.lock` (por crear). Nada de "última versión".
- `lk2nd`: `msm8916-mainline/lk2nd`, commit anclado igual.
- DT de fábrica: `twrpdtgen/android_device_cat_S22FLIP` (`prebuilt/dtb.img`), commit
  anclado; solo lectura de referencia.
- Rootfs: la que decida la fase 5 (pmOS o Debian arm64 mínima).

## Reglas

- Todo script vive en `scripts/`, es idempotente y se puede ejecutar dos veces.
- Los artefactos van a `out/` (ignorado por git); se regeneran, no se versionan.
- Los dumps del teléfono van a `dumps/` (ignorado); su `sha256` sí se versiona en
  `dumps/SHA256SUMS` cuando existan.

## Verificación de que el entorno sirve

`scripts/check-env.sh` (por escribir) comprueba versiones y aborta si falta algo.
Un entorno que no pasa `check-env` no compila nada.
