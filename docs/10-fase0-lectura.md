# Fase 0: lectura de fuentes

Sesión del 2026-12-01, sin teléfono. Resultado: qué se reutiliza, qué hay que
escribir desde cero y qué queda por medir.

## Fuentes ancladas

`sources.lock` fija `lk2nd` (`09fb57e`), `linux` (`ea3a5c5`) y el árbol TWRP
(`4bd7289`) con `sha256` de sus tres binarios. `scripts/verify-sources.sh` los
comprueba.

## Lo que se reutiliza tal cual

- `arch/arm64/boot/dts/qcom/msm8917.dtsi`: CPUs, PSCI, RPM, `tlmm`, MDSS/DSI,
  Adreno 306.32, WCNSS, USB, SDHCI, IOMMU, `tsens`, `pshold`. [fuente: out/src/linux,
  2026-12-01]
- `pm8937.dtsi`: `resin`, `gpios` y `pwm`; los reguladores se declaran en el DT del
  aparato, como hace `msm8917-xiaomi-riva.dts`. [fuente: out/src/linux, 2026-12-01]
- `lk2nd` `qm215-mtp.dts`: emparejamiento `cat,s22flip` y panel `cat,s22flip-boe-jd9161z`.
  [fuente: out/src/lk2nd, 2026-12-01]

## Lo que hay que escribir desde cero

1. **Panel**: driver DRM para BOE JD9161Z. Los parámetros están en el overlay 00
   (`fragment@23`) del `dtbo` de fábrica: 640×480, 60 Hz, vídeo, 4 carriles, timings
   (hfp 160, hbp 60, hpw 20, vbp 12, vfp 24, vpw 4), secuencia de reset
   `1/120ms, 0/120ms, 1/120ms`, comandos `on`/`off` y PWM de retroiluminación
   (MPP4, 100 Hz, `bl_ctrl_pwm`, 1–4095). Reset GPIO60, TE GPIO24, enable GPIO98.
   [fuente: out/dt/ovl/00.dts y fragment@28, 2026-12-01]
2. **Táctil**: driver para Synaptics DSX v26 en I2C3 (`0x22`), IRQ GPIO65 (pull-up),
   reset GPIO64, reguladores `pm8937_l10`/`l5` (1,8 V). El kernel de fábrica trae
   `synaptics_dsx_i2c`/`synaptics_dsxv26`; mainline no tiene nada equivalente.
   [fuente: out/dt/ovl/02.dts, out/dt/ovl/05.dts y `strings` del kernel de fábrica,
   2026-12-01]
3. **Teclas**: `gpio-keys` con enfoque (GPIO128, `KEY_CAMERA_FOCUS` 0x210), disparador
   (GPIO127, `KEY_CAMERA_SNAPSHOT` 0x2fe), volumen+ (GPIO91, 0x73) y home (GPIO86,
   0x66). Falta el resto del teclado físico y volumen- (en `riva` es `resin`).
   [fuente: out/dt/ovl/00.dts `fragment@1`, 2026-12-01]
4. **Bisagra**: no aparece en el DT de fábrica (ni `hall` ni `lid`); hay que
   encontrarla en el teléfono por GPIO y escribir su driver/evento.
5. **Reguladores**: bloque `rpm_requests` completo con los `vdd_l*` del `riva`
   ajustados a este aparato; sin él no arrancan táctil, panel ni SD.
6. **Sensores, cámara y audio**: sin nodos en el DT de fábrica (los overlays solo
   traen cámaras en `fragment@0` con GPIO 26/35/36/40/50/54/55 y CCI 0/1).
   [fuente: out/dt/ovl/00.dts, 2026-12-01]

## Lo que hay que medir en el teléfono (pasa a la fase 1)

- `msm-id`/`board-id` reales: el `dtb` de fábrica es la plantilla APQ8016
  (`model = "Qualcomm Technologies, Inc. APQ 8016 SBC"`), no el DT del aparato.
- GPIO de la bisagra, del resto del teclado y de los LEDs.
- Qué panel de los 22 del overlay 00 corresponde al `dtbo_idx=27` real.
- Contenido de `persist` (calibración del táctil y de los sensores).

## Hallazgos que corrigen supuestos

- El `dtb.img` del árbol TWRP **no** es el DT del S22: es la plantilla APQ8016 con
  display `dsi@1a98000` y PHY `28nm-lp`. El hardware real está en el `dtbo`.
- (Corregido en la fase 1) El panel real es `st7701s_vga`, no `jd9161z`, y el
  táctil es `chipsemi,chsc_cap_touch` en `0x2e`, no Synaptics. Ver
  [11-fase1-medido.md](11-fase1-medido.md).
- El kernel de fábrica es `4.9.227-perf` (clang 10.0.7, 2022-06-08), no 5.x.
- La wiki de Nura marca `not booting`: no hay ningún arranque previo que copiar.
