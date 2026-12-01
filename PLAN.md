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

**Closed 2026-12-01:** Native `drm/msm` MDP5 v1.15 + 2-lane MIPI DSI driver
`kernel/drivers/panel-cat-s22flip-st7701s.c` (`480×640 @ 60 Hz`, `card0-DSI-1`
connected), PM8916 MPP4 PWM backlight (`/sys/class/backlight/backlight`), and
Adreno 306.32 / 308 GPU (`/dev/dri/renderD128` + `a300_pfp.fw`/`a300_pm4.fw` +
Mesa Freedreno GLES2 running `sway` without `pixman` fallback) verified live.

## Phase 5 — Rootfs & Input

Install a real `arm64` rootfs (postmarketOS `sxmo-de-sway` on `userdata`), SSH
over USB, physical matrix keypad, hinge switch (`SW_LID`), and touchscreen.

**Exit criterion:** session usable directly on the phone.

**Closed 2026-12-01:** postmarketOS (`edge`, `sxmo-de-sway`, `aarch64`)
installed on `userdata` (`mmcblk0p56`) booting autonomously from `lk2nd` via
`/extlinux/extlinux.conf`. Working live: hardware-accelerated `sway` + `sxmo`,
USB networking + SSH (`cat@172.16.42.1`), **Wi-Fi (`wlan0` via `wcn36xx`)**,
**Bluetooth (`hci0` via `btqcomsmd` / BlueZ)**, **battery & charger
(`pm8916-bms-vm` + `pm8916-lbc-chgr`)**, full `5×5` physical matrix keypad
(`event0`), Power/Vol buttons (`event1`..`event3`), hinge `SW_LID` (GPIO44),
and **Chipsemi CHSC5448 touchscreen (`chipsemi-chsc5x`, `/dev/input/event4`)**.

## Phase 6 — Remaining Hardware

Audio (`aw88xxx_smartpa` + `fsa4480` + WCD/PM8916 codec), external 1.44" OLED
display, cameras, sensors, USB-C role (`wusb3801`), NFC (`nq@28`), suspend,
and finally modem (highest risk of failure).

**In progress (2026-12-01):** Wi-Fi, Bluetooth, battery fuel gauge, LBC
charger, PWM backlight, native DSI display, Adreno 308 GPU, and touchscreen
are all verified live on hardware. Audio, external display, sensors, cameras,
suspend, and modem remain pending.

**Exit criterion:** measured working/broken hardware matrix.

## Phase 7 — Upstream

Split changes into clean patch series and submit to Linux mainline, `lk2nd`
(remove the FIXME), and postmarketOS `pmaports`.

**Exit criterion:** patches/MRs submitted and linked in the logbook.
