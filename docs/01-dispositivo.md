# Dispositivo

## Identidad

| Campo | Valor | Fuente |
|---|---|---|
| Nombre comercial | Cat S22 Flip | — |
| Modelo / nombre en bootloader | `S22FLIP` | [fuente: `lk2nd` `Documentation/devices.md`, 2026-12-01] |
| Codenames usados | `cat-s22-flip` (pmOS), `cat,s22flip` (lk2nd) | [fuente: wiki pmOS y `qm215-mtp.dts` de lk2nd, 2026-12-01] |
| Fabricante | Bullitt Group para Caterpillar | — |
| Lanzamiento | septiembre de 2021 | [fuente: fichas de especificaciones, 2026-12-01] |

## Hardware

| Bloque | Dato | Fuente |
|---|---|---|
| SoC | Qualcomm QM215 (Snapdragon 215), 28 nm | [fuente: ficha oficial cat-phones.com, 2026-12-01] |
| CPU | 4× Cortex-A53 @ 1.3 GHz | [fuente: ficha oficial, 2026-12-01] |
| GPU | Adreno 308 (en el `dtsi` de mainline figura como Adreno 306.32) | [fuente: ficha oficial y `msm8917.dtsi`, 2026-12-01] |
| RAM | 2 GB | [fuente: ficha oficial, 2026-12-01] |
| Almacenamiento | 16 GB eMMC 5.1 + microSD dedicada | [fuente: ficha oficial, 2026-12-01] |
| Pantalla principal | 2.8" TFT LCD 480×640, táctil con guantes y dedo mojado, Gorilla Glass 5 | [fuente: ficha oficial, 2026-12-01] |
| Pantalla externa | 1.44" 128×128 | [fuente: wiki pmOS, 2026-12-01] |
| Panel (cmdline de fábrica) | `mdss_dsi_jd9161z_boe_ips_video` (BOE JD9161Z, vídeo) | [fuente: cmdline citado en la wiki pmOS, 2026-12-01] |
| Batería | 2000 mAh extraíble | [fuente: ficha oficial, 2026-12-01] |
| Cámaras | 5 MP trasera, 2 MP frontal | [fuente: ficha oficial, 2026-12-01] |
| Sensores | acelerómetro, proximidad, barómetro | [fuente: ficha de khaleejitech, 2026-12-01] |
| Extras | IP68, teclado físico, bisagra, radio FM, jack 3.5 mm | [fuente: ficha oficial, 2026-12-01] |
| Software de fábrica | Android 11 Go | [fuente: ficha oficial, 2026-12-01] |

El teclado físico y la bisagra son la razón de ser del aparato y a la vez el mayor
trabajo específico de entrada: no hay driver, hay que escribir uno.

## Lo que falta medir en el teléfono (fase 1)

Nada de esto se sabe aún por medición propia; todo lo de arriba viene de terceros.

- `ro.product.device`, `ro.board.platform`, `ro.boot.hardware`.
- `qcom,msm-id` y `qcom,board-id` reales (en el DT de fábrica y en `bootloader`).
- Mapa de GPIO del táctil, teclado, bisagra (hall), LEDs, cámaras y sensores.
- Chip táctil (fabricante y modelo), chip de carga y de combustible.
- Índices `dtb_idx`/`dtbo_idx` reales y contenido de `dtbo`.
- Versión de bootloader y si admite `fastboot flashing unlock`.

## Precedente de plataforma

El S22 comparte familia con MSM8917/MSM8920/MSM8937, ya soportada en mainline y en
`lk2nd`. Ver [03-estado-upstream.md](03-estado-upstream.md).
