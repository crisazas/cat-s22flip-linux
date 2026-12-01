# Decisiones

Registro append-only. Una entrada por decisión, con fecha y motivo; no se reescribe
lo viejo, se añade la que lo cambia.

## 2026-12-01 — Repo propio, no el home

El home (`~`) ya es un repo de configuraciones. El port vive en su propio repo
(`~/cats22`) para que los commits sean del proyecto y no se mezclen con el escritorio.

## 2026-12-01 — Objetivo mainline con lk2nd, no un kernel de Android

Se usa `lk2nd` + el árbol `msm8916-mainline/linux` porque el aparato ya está listado
en `lk2nd` y la plataforma ya tiene `dtsi`. Un kernel downstream de Android se
descarta como objetivo, aunque sirva de referencia para sacar GPIO y configuraciones.

## 2026-12-01 — Documentación primero

Nada se flashea hasta tener ficha, particiones, riesgos y vuelta documentados. El
teléfono está en uso diario.

## 2026-12-01 — El DT de fábrica se lee del `dtbo`, no del `dtb`

El `prebuilt/dtb.img` del árbol TWRP es la plantilla APQ8016; el hardware del S22
está en los 30 overlays del `dtbo.img`. La fase 0 se hace sobre `out/dt/ovl/`, que
`scripts/dump-factory-dt.sh` regenera.

## 2026-12-01 — Sin root no se sigue la fase 1

`adb shell` va como `shell` y el aparato no trae `su`: `dmesg`, `/proc/cmdline`, el DT
vivo y `dd` sobre particiones están denegados. Los dumps y los GPIO del hall exigen
root; no se inventan. Antes de instalar nada se prueba `fastboot fetch`.

## 2026-12-01 — Identidad de commit local

`Cris <114834266+crisazas@users.noreply.github.com>`, igual que en `linux-x400`,
fijada solo en este repo (`git config` local).
