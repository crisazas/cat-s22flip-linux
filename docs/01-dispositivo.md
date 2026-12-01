# Dispositivo

## Identidad

| Campo | Valor | Fuente |
|---|---|---|
| Nombre comercial | Cat S22 Flip | — |
| Modelo / nombre en bootloader | `S22FLIP` | [fuente: `lk2nd` `Documentation/devices.md` y árbol TWRP `twrpdtgen/android_device_cat_S22FLIP`, 2026-12-01] |
| Codenames usados | `cat-s22-flip` (pmOS/Nura), `cat,s22flip` (lk2nd) | [fuente: wikis de Nura y pmOS, `qm215-mtp.dts` de lk2nd, 2026-12-01] |
| Build de fábrica | `RKQ1.210416.002`, `LTE_S02113.11_N_S22Flip_0.030.03` | [fuente: `omni_S22FLIP.mk` del árbol TWRP, 2026-12-01] |
| Fabricante | Bullitt Group para Caterpillar | [fuente: Wikipedia, CAT phones, 2026-12-01] |
| Lanzamiento | septiembre de 2021 | [fuente: fichas de especificaciones, 2026-12-01] |

## Hardware

| Bloque | Dato | Fuente |
|---|---|---|
| SoC | Qualcomm QM215 (Snapdragon 215), 28 nm | [fuente: ficha oficial cat-phones.com, 2026-12-01] |
| Plataforma que declara Android | `msm8937` (`TARGET_BOARD_PLATFORM`, `TARGET_BOOTLOADER_BOARD_NAME`) | [fuente: `BoardConfig.mk` del árbol TWRP, 2026-12-01] |
| CPU | 4× Cortex-A53 @ 1.3 GHz | [fuente: ficha oficial, 2026-12-01] |
| GPU | Adreno 308 (en el `dtsi` de mainline figura como Adreno 306.32) | [fuente: ficha oficial y `msm8917.dtsi`, 2026-12-01] |
| RAM | 2 GB | [fuente: ficha oficial, 2026-12-01] |
| Almacenamiento | 16 GB eMMC 5.1 + microSD dedicada | [fuente: ficha oficial, 2026-12-01] |
| Pantalla principal | 2.8" TFT LCD 480×640, táctil con guantes y dedo mojado | [fuente: ficha oficial, 2026-12-01] |
| Pantalla externa | 1.44" 128×128 | [fuente: wiki de Nura, 2026-12-01] |
| Panel (cmdline de fábrica) | `mdss_dsi_jd9161z_boe_ips_video` (BOE JD9161Z, vídeo) | [fuente: cmdline citado en la wiki de Nura, 2026-12-01] |
| Retroiluminación | `panel0-backlight` (así se sube el brillo en el `init`) | [fuente: `init.recovery.qcom.rc` del árbol TWRP, 2026-12-01] |
| Chip táctil | `hbtp_vm` (excluido del input de TWRP, lo que confirma que existe) | [fuente: `TW_INPUT_BLACKLIST` en `BoardConfig.mk`, 2026-12-01] |
| Batería | 2000 mAh extraíble | [fuente: ficha oficial, 2026-12-01] |
| Cámaras | 5 MP trasera, 2 MP frontal | [fuente: ficha oficial, 2026-12-01] |
| Sensores | acelerómetro, proximidad, barómetro | [fuente: ficha de khaleejitech, 2026-12-01] |
| Extras | IP68, teclado físico, bisagra, radio FM, jack 3.5 mm, USB-C | [fuente: ficha oficial y Phone Scoop, 2026-12-01] |
| Software de fábrica | Android 11 Go | [fuente: ficha oficial, 2026-12-01] |

El teclado físico y la bisagra son la razón de ser del aparato y a la vez el mayor
trabajo específico de entrada: no hay driver, hay que escribir uno.

## Discrepancias a resolver en la fase 1

- El SoC es QM215, pero Android se declara `msm8937` y el `dtsi` de mainline es
  `msm8917`. Son la misma familia; el `msm-id` real del DT manda.
- La GPU es Adreno 308 y el `dtsi` dice Adreno 306.32.
- Un S22 del estudio de Nura iba con `verifiedbootstate=orange`: el desbloqueo es
  posible, pero **por confirmar en este equipo**.

## Lo que falta medir en el teléfono (fase 1)

Nada de esto se sabe aún por medición propia; todo lo de arriba viene de terceros.

- `ro.product.device`, `ro.board.platform`, `ro.boot.hardware`.
- `qcom,msm-id` y `qcom,board-id` reales (en el DT de fábrica y en `bootloader`).
- Mapa de GPIO del táctil, teclado, bisagra (hall), LEDs, cámaras y sensores.
- Dirección I2C y modelo exacto del táctil `hbtp_vm`, chip de carga y de combustible.
- Índices `dtb_idx`/`dtbo_idx` reales y contenido de `dtbo` (p45).
- Versión de bootloader y si admite `fastboot flashing unlock`.

## Precedente de plataforma

El S22 comparte familia con MSM8917/MSM8920/MSM8937, ya soportada en mainline y en
`lk2nd`. Ver [03-estado-upstream.md](03-estado-upstream.md).
