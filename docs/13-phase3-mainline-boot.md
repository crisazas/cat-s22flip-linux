# Phase 3: Mainline Linux `arm64` Boot & USB Console

Session 2026-12-01.

## Why Direct Boot Under Stock `aboot` Failed Earlier

Before `lk2nd` was working, direct mainline `boot.img` tests failed in stock
`aboot` due to: corrupted v1/v2 header fields (`header_size = 0`), uncompressed
19 MiB `Image` overlapping `ramdisk_addr = 0x81000000`, and stock `aboot`
trying to apply Android `dtbo` overlay `#27` onto a mainline DTB.

## Mainline Bringup via `lk2nd` (`fastboot boot`)

With `lk2nd` active (`DTBO_DISABLED=1`), mainline Linux **7.0.0 `arm64`** boots
directly via `fastboot boot` (`Image.gz-dtb`, `header_version = 0`) and
autonomously via `/extlinux/extlinux.conf`.

### Key Fixes That Made It Work

1. **Missing MSM8917/QM215 Kconfig options** (`msm8916_defconfig` only targets
   MSM8916/8939), now versioned in [`kernel/cat-s22flip.config`](../kernel/cat-s22flip.config):
   - `CONFIG_MSM_GCC_8917=y`, `CONFIG_PINCTRL_MSM8917=y`,
     `CONFIG_PHY_QCOM_USB_HS_28NM=y`, `CONFIG_INTERCONNECT_QCOM=y`,
     `CONFIG_INTERCONNECT_QCOM_SMD_RPM=y`, `CONFIG_INTERCONNECT_QCOM_MSM8937=y`.
   - Disabled `CONFIG_USB_DUMMY_HCD` (which previously shadowed `ci_hdrc.0` as
     `dummy_udc.0`).
   - Enabled `CONFIG_USB_CONFIGFS_ACM`, `ECM`, `RNDIS`, `NCM`, `DRM_SIMPLEDRM`,
     `FRAMEBUFFER_CONSOLE`, `PSTORE_RAM`, `PSTORE_CONSOLE`.
2. **Board Device Tree** ([`kernel/qm215-cat-s22flip.dts`](../kernel/qm215-cat-s22flip.dts)):
   - `vreg_disp_vdda` marked `regulator-boot-on` / `regulator-always-on` with
     `output-high` so Linux does not power off the display panel during boot.
   - `usb_hs_phy` supplies wired from stock DTB (`vdd = pm8937_l2`,
     `vdda1p8 = pm8937_l7`, `vdda3p3 = pm8937_l13`, with `regulator-allow-set-load`).
   - Added PMIC VBUS extcon `pm8916_usbin: usb-detect@1300` (`qcom,pm8941-misc`,
     IRQ `<0x0 0x13 1 IRQ_TYPE_EDGE_BOTH>`, `usb_vbus`) verified from
     `out/dt-live/` and attached to `&usb` via `extcon = <&pm8916_usbin>;` so
     `ci_hdrc.0` asserts D+ pull-up on the host.
   - Decoded full `5×5` physical matrix keypad (all 25 keys) and hinge `SW_LID`
     on GPIO44 inside `gpio-keys`.
3. **Debug initramfs & packaging**:
   - [`scripts/mk-initramfs-debug.sh`](../scripts/mk-initramfs-debug.sh): static
     `aarch64` C `/init` bringing up `/dev/tty0`, `/dev/kmsg`, and USB ACM
     console (`/dev/ttyGS0`).
   - [`scripts/mk-lk2nd-boot.sh`](../scripts/mk-lk2nd-boot.sh): packages
     `Image.gz-dtb` with `lk2nd.pass-ramoops=zap` for full `ramoops` log
     capture via `fastboot oem ramoops console`.

### Verified Live Results

- **Kernel:** `Linux cat-s22flip 7.0.0-msm8916-gea3a5c52f8f6-dirty #4 SMP PREEMPT aarch64`.
- **Display:** `simpledrm` (`fb0`, `480×640`, `r8g8b8`) at `0x90001000`.
- **USB serial & networking:** `/dev/ttyACM0` (`1d6b:0104`) verified in debug
  initramfs; USB RNDIS (`usb0`, `172.16.42.1`) + SSH verified in postmarketOS.
- **Hardware probed cleanly (`out/dmesg-mainline-1.txt`, `out/dmesg-mainline-2.txt`, live SSH):**
  4× Cortex-A53 SMP (`cpufreq`), 2 GiB RAM, eMMC `mmcblk0` HS400 (56 partitions),
  microSD `mmcblk1` SDR104, SPMI + PMIC regulators `s1..l23`, RTC `rtc0`,
  `keypad` (`event0`, 25 keys), `pm8941_pwrkey` (`event1`), `pm8941_resin`
  (`event2`), `gpio-keys` (`event3`, Vol+ and `SW_LID`), I2C3, WCNSS
  (`a204000.remoteproc`), `ramoops@bff80000`.

## Status

**Phase 3 closed** (and Phase 4 `simpledrm` + Phase 5 postmarketOS `sxmo-de-sway`
booting autonomously on `userdata`).
