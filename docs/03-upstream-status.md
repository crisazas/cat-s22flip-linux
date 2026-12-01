# Upstream Status

Documented 2026-12-01.

## Mainline Linux (`msm8916-mainline/linux`)

- MSM8917/QM215 base support exists in `msm8916-mainline/linux` (`msm8917.dtsi`,
  `pm8937.dtsi`, `msm8917-xiaomi-riva.dts`, `msm8937-xiaomi-land.dts`).
  [source: `out/src/linux/arch/arm64/boot/dts/qcom/`, 2026-12-01]
- Base `dtsi` provides CPUs/PSCI, RPM/SMD regulators, `tlmm`, MDSS/DSI,
  Adreno 306/308, WCNSS, ChipIdea USB + 28nm femtophy, SDHCI, IOMMU, `tsens`,
  and `pshold`.
- Note: `msm8916_defconfig` does **not** enable `MSM_GCC_8917`,
  `PINCTRL_MSM8917`, `PHY_QCOM_USB_HS_28NM`, or `INTERCONNECT_QCOM_MSM8937`;
  those are added via `kernel/cat-s22flip.config`.

## Secondary Bootloader (`lk2nd`)

- `lk2nd` lists "Cat S22 Flip (S22FLIP)" under `lk2nd-msm8952`
  (`lk2nd/device/dts/msm8952/qm215-mtp.dts`), with a `FIXME` for
  `lk2nd,dtb-files = "qm215-cat-s22flip"`.
- Upstream `qm215-mtp.dts` only matches `MTP` + `jd9161z`, whereas this unit is
  `QRD` + `st7701s_vga`, and stock Android 11 `aboot` requires Android Boot
  Image Header v2 (not legacy QCDT). Packaging `lk.bin` as boot header v2 with
  stock `DTB[12]` boots `lk2nd` cleanly (`scripts/mk-lk2nd-v2.sh`).

## Android TWRP Tree (Reference Only)

- `twrpdtgen/android_device_cat_S22FLIP` provides reference partition sizes,
  cmdline, and prebuilt `dtb.img`/`dtbo.img`. Its binaries are proprietary stock
  blobs and are only used read-only for hardware discovery.

## postmarketOS / Nura

- `pmaports` (`edge`) has `device-qcom-msm89x7`, `soc-qcom-msm89x7`, and
  `linux-postmarketos-qcom-msm89x7` as modern MSM8917/QM215 templates.
- The Nura wiki previously listed the Cat S22 Flip as **not booting**.
- This repo now includes clean `pmbootstrap` device & kernel packages under
  `pmos/` that boot postmarketOS `sxmo-de-sway` autonomously on hardware.
