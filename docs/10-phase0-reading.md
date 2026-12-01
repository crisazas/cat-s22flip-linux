# Phase 0: Source Reading

Session 2026-12-01 (no phone connected). Identified what can be reused from
upstream vs. what must be written for the Cat S22 Flip.

## Pinned Sources

`sources.lock` pins `lk2nd` (`09fb57e`), `linux` (`ea3a5c5`), and the TWRP tree
(`4bd7289`) with `sha256` hashes for reference binaries. Verified by
`scripts/verify-sources.sh`.

## Reused As-Is

- `arch/arm64/boot/dts/qcom/msm8917.dtsi`: CPUs, PSCI, RPM, `tlmm`, MDSS/DSI,
  Adreno 306.32, WCNSS, USB, SDHCI, IOMMU, `tsens`, `pshold`.
  [source: `out/src/linux`, 2026-12-01]
- `pm8937.dtsi`: `resin`, `gpios`, `pwm`, SPMI bus.
  [source: `out/src/linux`, 2026-12-01]
- `lk2nd` `qm215-mtp.dts`: baseline `cat,s22flip` matching reference.
  [source: `out/src/lk2nd`, 2026-12-01]

## Initial Findings & Corrections from Phase 1

- `prebuilt/dtb.img` in the TWRP tree is the generic APQ8016 template; real
  board hardware lives in the `dtbo` overlays (`out/dt/ovl/`).
- Initial static reading of overlay `00` showed `jd9161z` and Synaptics DSX
  v26, **later corrected in Phase 1** via live device measurements: this unit
  uses panel `st7701s_vga` and touchscreen `chipsemi,chsc_cap_touch` on I2C3
  `0x2e` (see [11-phase1-measured.md](11-phase1-measured.md)).
- Stock kernel is `4.9.227-perf` (clang 10.0.7, 2022-06-08), 32-bit ARMv7.
- Nura wiki listed the device as `not booting`.
