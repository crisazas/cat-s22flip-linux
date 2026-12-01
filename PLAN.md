# Plan

Status: **Mainline Linux 7.0.0 (`arm64`) + postmarketOS (`sxmo-de-sway`) booting autonomously via `lk2nd` + `extlinux.conf`.**

Each phase has a clear exit criterion. Full context lives in
[`docs/00-INDEX.md`](docs/00-INDEX.md).

## Phase 0 — Source Reading (No Phone)

Inspect `lk2nd`'s `qm215-mtp.dts`, the SM-T380 bringup notes, `msm8917.dtsi`,
`lk2nd`'s `devices.md`, and the TWRP tree `twrpdtgen/android_device_cat_S22FLIP`
(especially `prebuilt/dtb.img` and `prebuilt/dtbo.img`). Output: list of reusable
components vs. components to write from scratch, and `sources.lock` pinning
commits and hashes.

**Exit criterion:** `sources.lock` with pinned commits and `sha256`, plus a
concrete list of missing pieces.

**Closed 2026-12-01:** `sources.lock`, `scripts/verify-sources.sh`,
`scripts/dump-factory-dt.sh`, and [`docs/10-phase0-reading.md`](docs/10-phase0-reading.md).

## Phase 1 — On-Device Reconnaissance (Read-Only)

Verify bootloader unlock state, capture device identity (`getprop`), GPT and
partition list, stock DT, GPIOs, and I2C chips via `dmesg` and live sysfs. Take
verified dumps of `boot`, `dtbo`, `vbmeta`, `persist`, and modem partitions with
versioned `sha256` checksums.

**Exit criterion:** `dumps/SHA256SUMS` verified and hardware measurements recorded
in [`docs/11-phase1-measured.md`](docs/11-phase1-measured.md).

**Closed 2026-12-01:** 10 verified dumps in `dumps/` (`sha256sum -c` OK), live
DT, `dmesg`, GPT, and corrected panel/touch/keypad/hinge hardware map in
[`docs/11-phase1-measured.md`](docs/11-phase1-measured.md).

## Phase 2 — Secondary Bootloader (`lk2nd`) & Recovery Check

Verify stock `boot.img` write/boot round-trip, then boot `lk2nd` from `boot` so
we gain `fastboot boot` (RAM boot), `ramoops`, and `extlinux.conf` support.

**Exit criterion:** reliable `lk2nd` boot with recovery path verified.

**Closed 2026-12-01:** `lk2nd` boots cleanly when packaged as Android Boot Image
Header v2 with stock `DTB[12]` (`scripts/mk-lk2nd-v2.sh`), reporting
`ARM64: available`, continuous splash at `0x90001000`, `fastboot boot`, and
`ramoops`. User opted out of Android dual-boot (see
[`docs/07-decisions.md`](docs/07-decisions.md) and
[`docs/12-phase2-lk2nd.md`](docs/12-phase2-lk2nd.md)).

## Phase 3 — Board Device Tree & Mainline Boot

Write `kernel/qm215-cat-s22flip.dts` and `kernel/cat-s22flip.config` from Phase 1
measurements and boot mainline Linux `arm64` via `lk2nd` to a live USB console.

**Exit criterion:** DT compiles (`make dtbs` / `dtc`) and boots via `lk2nd` with
interactive USB console.

**Closed 2026-12-01:** Linux 7.0.0 mainline `arm64` boots via `lk2nd`
(`scripts/build-kernel.sh`, `scripts/mk-initramfs-debug.sh`,
`scripts/mk-lk2nd-boot.sh`) with bidirectional USB serial (`/dev/ttyACM0`) and
`simpledrm` framebuffer console on screen
([`docs/13-phase3-mainline-boot.md`](docs/13-phase3-mainline-boot.md)).

## Phase 4 — Display

Bring up `simple-framebuffer` (`simpledrm`) from `lk2nd`'s continuous splash;
then write/generate the native MIPI DSI panel driver (`st7701s_vga`) and
backlight control.

**Exit criterion:** stable image on the main display. If two sessions fail to
produce a stable display, freeze the port ([risks](docs/05-risks.md)).

**In progress (2026-12-01):** `simpledrm` (`fb0`, `480×640`, `r8g8b8` at
`0x90001000`) is stable and running `sway` + `sxmo`. Native `st7701s_vga` DSI
panel driver, backlight control, and Adreno 306/308 GPU remain pending.

## Phase 5 — Rootfs & Input

Install a real `arm64` rootfs (postmarketOS `sxmo-de-sway` on `userdata`), SSH
over USB, physical matrix keypad, hinge switch (`SW_LID`), and touchscreen.

**Exit criterion:** session usable directly on the phone.

**In progress (2026-12-01):** postmarketOS (`edge`, `sxmo-de-sway`, `aarch64`)
installed on `userdata` (`mmcblk0p56`) booting autonomously from `lk2nd` via
`/extlinux/extlinux.conf`. Working live: `sway` + `sxmo`, USB networking + SSH
(`cat@172.16.42.1`), **Wi-Fi (`wlan0` via `wcn36xx`)**, **Bluetooth (`hci0` via
`btqcomsmd` / BlueZ)**, full `5×5` physical matrix keypad (`event0`), Power/Vol
buttons (`event1`..`event3`), and hinge `SW_LID` (GPIO44). Pending: touchscreen
driver (`chipsemi,chsc_cap_touch` on I2C3 `0x2e`).

## Phase 6 — Remaining Hardware

Wi-Fi/Bluetooth (WCNSS), audio (`aw88xxx_smartpa` + `fsa4480`), battery/charger,
cameras, sensors, suspend, and finally modem (highest risk of failure).

**Exit criterion:** measured working/broken hardware matrix.

## Phase 7 — Upstream

Split changes into clean patch series and submit to Linux mainline, `lk2nd`
(remove the FIXME), and postmarketOS `pmaports`.

**Exit criterion:** patches/MRs submitted and linked in the logbook.
