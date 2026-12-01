# Logbook

## 2026-12-01 — Session 1: Documentation and Plan

- Created the port repository in `~/cats22` (`main`) with initial documentation.
- Collected Cat S22 Flip specifications and upstream status (`lk2nd`,
  `msm8916-mainline/linux`, postmarketOS).
- Incorporated the TWRP device tree `twrpdtgen/android_device_cat_S22FLIP` and
  Nura wiki references (marked **not booting**).
- No device connected yet (`adb devices` empty).

## 2026-12-01 — Session 2: Phase 0 (Source Reading)

- Cloned and pinned `lk2nd` (`09fb57e`), `linux` (`ea3a5c5`), and the TWRP tree
  (`4bd7289`) in `sources.lock` with binary `sha256` hashes; `verify-sources.sh`
  passes.
- Decompiled stock DT (`scripts/dump-factory-dt.sh`): `dtb.img` is the APQ8016
  template; real board hardware lives in the 30 `dtbo` overlays.
- Closed Phase 0 ([10-phase0-reading.md](10-phase0-reading.md)).

## 2026-12-01 — Session 3: Phase 1 Partial (Non-Root)

- Connected device `S226000921048135`; confirmed bootloader already unlocked
  (`verifiedbootstate=orange`, `flash.locked=0`).
- Identified 58 GPT entries, touchscreen on I2C3 `0x2e`, hall hinge switch
  (`SW_LID`), matrix keypad, `aw881xx_smartpa`, and `wusb3801`.
- Blocked on dumps and live DT due to non-root `adb shell`.

## 2026-12-01 — Session 4: Phase 1 Closed via Temporary TWRP

- Stock `aboot` does not support `fastboot fetch`; booted temporary TWRP in
  `recovery` (enabling `adb` after disabling MTP in Mount).
- Captured 10 verified partition dumps (`dumps/`, passing `sha256sum -c`),
  GPT, cmdline, `dmesg`, and live `/sys/firmware/devicetree/base` (`out/`).
- Corrected Phase 0 assumptions: real panel is `st7701s_vga` (not `jd9161z`)
  and touchscreen is `chipsemi,chsc_cap_touch` on I2C3 `0x2e` (not Synaptics).
  Confirmed `soc:hall` GPIO44, 5×5 matrix keypad GPIOs, and GPIO33 flash LED.
- Closed Phase 1 ([11-phase1-measured.md](11-phase1-measured.md)).

## 2026-12-01 — Session 5: `lk2nd` v2, Mainline Linux 7.0.0 `arm64`, and postmarketOS

- **Root-caused Phase 2/3 `aboot` rejection:** stock `dumps/boot.img` is Android
  Boot Image Header v2 (`header_version = 2`, 2048-byte pages, 27 concatenated
  FDTs, `DTB[12]` = QM215 `qcom,msm-id = <0x182 0x0>`, 32-bit `zImage`).
  Stock `lk2nd-msm8952.img` failed because it used legacy QCDT (`dt_size = 6144`
  in the `header_version` slot).
- Created `scripts/mk-lk2nd-v2.sh` packaging `lk.bin` (ARM32) + stock `DTB[12]`
  as Android Boot Header v2 (`out/lk2nd/lk2nd-v2.img`, 504 KiB). Flashed to
  `boot`: **`lk2nd-msm8952` (`23.1-next-09fb57ef`) booted on the first try.**
- Confirmed live in `lk2nd`:
  - Display menu active; **`ARM64: available`** (TrustZone supports AArch64).
  - `lk2nd:panel: qcom,mdss_dsi_st7701s_vga_video`.
  - Continuous splash: `pipe RGB_0, base: 0x90001000, stride: 1440, 480x640, bpp: 3`.
  - `boot` split into `lk2nd` (512 KiB) + sub-`boot` (63.5 MiB); microSD `mmc2`
    detected; `fastboot boot` and `oem ramoops` working.
- Enabled missing MSM8917/QM215 kernel drivers (`MSM_GCC_8917`,
  `PINCTRL_MSM8917`, `PHY_QCOM_USB_HS_28NM`, `INTERCONNECT_QCOM_MSM8937`),
  disabled `USB_DUMMY_HCD`, fixed `vreg_disp_vdda` (`regulator-always-on`),
  wired `usb_hs_phy` regulators (`l2`/`l7`/`l13`), and added PMIC VBUS extcon
  `pm8916_usbin: usb-detect@1300` (`qcom,pm8941-misc`, IRQ `usb_vbus`) verified
  from `out/dt-live/`.
- **First mainline Linux 7.0.0 `arm64` boot via `lk2nd` `fastboot boot`:**
  4× Cortex-A53 SMP, 2 GiB RAM, `simpledrm` (`fb0`, `60×40`), eMMC HS400
  (`mmcblk0`, 56 partitions), microSD SDR104 (`mmcblk1`), PMIC regulators, RTC,
  I2C3, `ramoops@bff80000`, and live bidirectional USB console `/dev/ttyACM0`.
  Closed Phases 2 and 3 ([12-phase2-lk2nd.md](12-phase2-lk2nd.md),
  [13-phase3-mainline-boot.md](13-phase3-mainline-boot.md)).
- Decoded all 25 keys of the `5×5` physical matrix keypad and hinge `SW_LID`
  (GPIO44) from `out/dt-live/`. Versioned `kernel/qm215-cat-s22flip.dts`,
  `kernel/cat-s22flip.config`, and `scripts/build-kernel.sh`.
- Installed `pmbootstrap` 3.12.1 + `pmaports` (`edge`), created versioned
  `pmos/device-cat-s22flip` and `pmos/linux-postmarketos-cat-s22flip` packages
  (`scripts/pmos-sync.sh`, `scripts/pmb.sh`), built a 1.9 GiB postmarketOS
  `sxmo-de-sway` image, verified `dumps/SHA256SUMS`, and flashed `userdata`.
- **Verified autonomous postmarketOS boot (no PC required):**
  - `lk2nd` boots `/extlinux/extlinux.conf` from `userdata` straight into
    `Linux cat-s22flip 7.0.0-msm8916-gea3a5c52f8f6-dirty #4 SMP PREEMPT aarch64`.
  - `sway` + `sxmo` (`sxmobar`, `swaybg`, `conky`, `bonsaid`) running on
    `simpledrm` (`WLR_RENDERER=pixman`).
  - USB networking (`usb0`, `172.16.42.1`) and `ssh cat@172.16.42.1` verified.
  - All physical inputs active: `keypad` (`event0`, 25 keys), `pm8941_pwrkey`
    (`event1`), `pm8941_resin` (`event2`), `gpio-keys` (`event3`, Vol+ and `SW_LID`).
- Standardized entire repository, documentation, scripts, and git history to
  English with author `crisazas`.

Pending for next session: enable Wi-Fi (`CONFIG_WCN36XX` + `msm-firmware-loader`
for `wcnss.mdt`), bring up touchscreen (`chipsemi,chsc_cap_touch` on I2C3
`0x2e`), write native DSI panel driver (`st7701s_vga`) + backlight + Adreno 306
GPU, and test audio/battery.
