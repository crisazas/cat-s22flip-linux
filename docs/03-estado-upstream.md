# Estado upstream (lo que ya está hecho)

Documentado el 2026-12-01. Esto define cuánto hay que inventar: menos de lo que
parece, pero no poco.

## Plataforma en Linux mainline

- La familia MSM8917 tiene soporte en el árbol `msm8916-mainline/linux` (rama
  `master`), con `msm8917.dtsi`, `pm8937.dtsi` y al menos un dispositivo
  (`msm8917-xiaomi-riva.dts`, Redmi 5A). [fuente: `arch/arm64/boot/dts/qcom/Makefile`
  del árbol, 2026-12-01]
- El `dtsi` ya cubre: CPUs y PSCI, RPM/reguladores base, `tlmm`, MDSS/DSI (display),
  Adreno 306.32, WCNSS (Wi-Fi/BT), USB, SDHCI, IOMMU, `tsens` y `pshold`.
  [fuente: `msm8917.dtsi`, 2026-12-01]
- El estado de mainline de la plataforma en el proyecto `linux-msm` marca varias
  piezas de MSM8917 como disponibles y otras como `WIP`/`N`. [fuente:
  linux-msm.github.io/mainline-status, 2026-12-01]

## Bootloader secundario (lk2nd)

- `lk2nd` ya lista el aparato: "Cat S22 Flip (S22FLIP)" bajo `lk2nd-msm8952`.
  [fuente: `Documentation/devices.md`, 2026-12-01]
- El emparejamiento está en `lk2nd/device/dts/msm8952/qm215-mtp.dts`: `msm-id`
  `QCOM_ID_QM215`, `board-id` `MTP`, `compatible = "cat,s22flip"`, y un nodo de
  panel `cat,s22flip-boe-jd9161z` con `lk2nd,match-panel`. [fuente: ese fichero,
  2026-12-01]
- El mismo fichero deja el hueco abierto: `// FIXME: lk2nd,dtb-files =
  "qm215-cat-s22flip";`. Es decir, el DT de Linux del dispositivo **no existe**.
  [fuente: mismo fichero, 2026-12-01]
- `lk2nd` usa el objetivo `msm8952` (rama LA.UM) para MSM8917. [fuente:
  `Documentation/targets.md`, 2026-12-01]

## Árbol de dispositivo Android (TWRP)

`twrpdtgen/android_device_cat_S22FLIP` es un árbol generado por twrpdtgen (2024) a
partir del propio aparato. Aporta, sin tocar el teléfono:

- `recovery.fstab` con los puntos de montaje y las particiones reales.
- `BoardConfig.mk` con plataforma, tamaños de `boot`/`recovery`/`super`, offsets y
  el cmdline de fábrica.
- `prebuilt/kernel` (9,4 MB), `prebuilt/dtb.img` (6,3 MB) y `prebuilt/dtbo.img`
  (2,1 MB): el DT de fábrica completo, del que se sacan GPIO y configuración.
- `init.recovery.qcom.rc` con el brillo (`panel0-backlight`) y el manejo de USB.

[fuente: árbol citado, 2026-12-01]. Los binarios son de fábrica, no libres: sirven
de referencia, no se reutilizan en el kernel de Linux.

## postmarketOS y Nura

- Existe página de dispositivo y paquete de kernel
  `linux-postmarketos-qcom-msm8917` ("Mainline kernel fork for Qualcomm
  QM215/MSM8917 devices"), versión 6.4_rc4_git20230719 en v25.06. [fuente:
  pkgs.postmarketos.org y Repology, 2026-12-01]
- La wiki de Nura marca el aparato como **"not booting"** y mainline como **no**; el
  paquete figura sin mantenedor: el port está a medias y estancado. [fuente:
  wikis de Nura y pmOS, 2026-12-01]
- Existe un intento externo de port a un MSM8917 (SM-T380) que documenta los
  problemas de TrustZone y de reparto de memoria del SoC; sirve de lectura previa.
  [fuente: `sapphicdisaster/t380-linux`, 2026-12-01]

## Consecuencia para el plan

El trabajo real no es "traer el SoC" sino el **DT del aparato** (panel, táctil,
tecado, bisagra, batería, sensores, cámara, audio) y los drivers que falten. Eso es
la fase 3 y siguientes de [`../PLAN.md`](../PLAN.md).
