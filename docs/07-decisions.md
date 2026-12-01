# Decisions

Append-only log. One entry per decision with date and rationale; do not rewrite
past entries, append superseding ones.

## 2026-12-01 — Dedicated repository, not home directory

`~` is already a dotfiles repository. The port lives in its own repository
(`~/cats22`) so commits stay isolated to this project.

## 2026-12-01 — Mainline Linux with `lk2nd`, not downstream Android kernel

Target `lk2nd` + `msm8916-mainline/linux` because `lk2nd` already lists the
device and mainline already has `msm8917.dtsi`. The stock downstream kernel
(`4.9.227-perf`) is used strictly as read-only hardware reference.

## 2026-12-01 — Documentation and verified dumps first

No partition is flashed until device specs, partitions, risks, and verified
dumps (`dumps/SHA256SUMS`) are in place.

## 2026-12-01 — Read stock hardware from `dtbo` and live DT, not `dtb.img`

`prebuilt/dtb.img` in the TWRP tree is the generic APQ8016 template; real Cat
S22 Flip hardware lives in `dtbo` overlays and the live `/sys/firmware/devicetree/base`
tree captured from the device.

## 2026-12-01 — Use temporary TWRP for Phase 1 root dumps

Stock Android `adb shell` runs unprivileged and stock `aboot` lacks
`fastboot fetch`. Temporary TWRP in `recovery` provides root for verified
partition dumps and live DT extraction without modifying Android.

## 2026-12-01 — Package `lk2nd` as Android Boot Image Header v2

Stock Android 11 `aboot` rejects legacy QCDT boot images (`header_version = 6144`)
and attempts to apply stock `dtbo` overlay #27 onto the base DTB. Packaging
`lk2nd` (`lk.bin`, ARM32) as Android Boot Header v2 with stock `DTB[12]`
(`scripts/mk-lk2nd-v2.sh`) boots `lk2nd` cleanly on stock `aboot`.

## 2026-12-01 — Drop Android dual-boot requirement

User confirmed Android return / dual-boot is not needed. Verified stock dumps
remain in `dumps/` as a brick safety net, while Phase 2 is closed with `lk2nd`
running and work proceeds directly on mainline Linux `arm64`.

## 2026-12-01 — postmarketOS (`sxmo-de-sway`) on `userdata` via `lk2nd` + `extlinux.conf`

Choose postmarketOS (`edge`, `aarch64`, `sxmo-de-sway`) installed on `userdata`
(`mmcblk0p56`, 10.4 GiB eMMC) for autonomous boot without touching the user's
microSD (`mmcblk1`). DTS, kernel config fragment, and `pmbootstrap` packages
are versioned under `kernel/` and `pmos/`.

## 2026-12-01 — Repository language and author identity

Standardize the entire repository (documentation, comments, scripts, and all
git commits) in English with git author `crisazas <114834266+crisazas@users.noreply.github.com>`.
