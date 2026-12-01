# Phase 2: `lk2nd` Bringup (Android Boot Header v2)

Session 2026-12-01.

## Initial Recovery Verification & Block

1. Verified stock `boot.img` write/boot round-trip (`dd` in TWRP, identical
   `sha256`, Android booted cleanly).
2. Verified TWRP loop exit via `fastboot erase misc` (tested twice).
3. Stock `lk2nd-msm8952.img` (both compiled from `09fb57e` and official release
   23.1) dropped straight back to stock `aboot` fastboot (`product: msm8937`).
4. Stock `aboot` also rejects `fastboot boot` with `FAILED (remote: 'unknown reason')`.

## Root Cause (Measured)

Inspecting `dumps/boot.img` vs. `out/lk2nd/lk2nd.img`:

- Stock `dumps/boot.img` uses **Android Boot Image Header v2**
  (`header_version = 2`, `page_size = 2048`, `dtb_addr = 0x81f00000`, 27
  concatenated FDTs) and a 32-bit ARM `zImage`. Active base DTB is `DTB[12]`
  (`Qualcomm Technologies, Inc. QM215`, `qcom,msm-id = <0x182 0x0>`, 220,004
  bytes), onto which stock `aboot` applies overlay `#27` from `dtbo`.
- Default `lk2nd-msm8952.img` used legacy Qualcomm **QCDT** (`dt_size = 6144`
  written into the `header_version` field), causing Android 11 `aboot` to reject
  the image.

## Solution & Live Verification

Created [`scripts/mk-lk2nd-v2.sh`](../scripts/mk-lk2nd-v2.sh) to package
`lk.bin` (ARM32, 289,608 bytes) with stock `DTB[12]` extracted from
`dumps/boot.img` as a valid Android Boot Image Header v2 (`out/lk2nd/lk2nd-v2.img`,
516,096 bytes / 504 KiB).

After `fastboot flash boot out/lk2nd/lk2nd-v2.img` and `fastboot reboot`:

- **`lk2nd-msm8952` (`23.1-next-09fb57ef`) booted on the first try** with live
  menu on screen.
- Confirmed on screen: **`ARM64: available`** (TrustZone supports AArch64 EL1).
- Confirmed via `fastboot getvar all` and `fastboot oem log`
  (`out/lk2nd/lk2nd-log.txt`):
  - `product: lk2nd-msm8952`, `serialno: S226000921048135`.
  - `lk2nd:panel: qcom,mdss_dsi_st7701s_vga_video`.
  - Continuous splash detected: `pipe RGB_0, base: 0x90001000, stride: 1440, 480x640, bpp: 3`.
  - `boot` cleanly split into `lk2nd` (512 KiB) and sub-`boot` (63.5 MiB).
  - 64 GB microSD (`mmc2`) detected.
  - Unlocked `fastboot boot` (RAM boot), `oem ramoops`, `oem log`, `oem debug`,
    `fetch:`, and `extlinux.conf` autonomous booting.

## Status

**Phase 2 closed.** User opted out of Android dual-boot (see
[07-decisions.md](07-decisions.md)); verified stock dumps remain in `dumps/`.
