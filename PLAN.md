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

Audio (`aw88194` SmartPA + PM8916 codec + ADSP QDSP6), external 1.44" SPI cover
display, cameras (`cci` + `camss` + `gc5035`), sensors, USB-C role (`wusb3801`),
flashlight torch, suspend, keypad multitap text input, and cellular modem.

**Completed hardware matrix (2026-12-01):**
- **Working & verified live on hardware:** native DSI display (`st7701s_vga`),
  PWM backlight, Adreno 308 GPU (Freedreno GLES2), `CHSC5448` touchscreen,
  debounced 5×5 keypad (`cat-s22flip-keypad`) + `abc/ABC/123` multitap daemon,
  hinge `SW_LID` + automatic 1.44" SPI cover-screen clock (`cat-s22flip-cover`),
  flashlight torch (`white:torch`), Wi-Fi (`wcn36xx`), Bluetooth (`btqcomsmd`),
  battery fuel gauge & LBC charger, USB-C port controller (`wusb3801`), full
  QDSP6 + PM8916 + `AW88194A` loudspeaker / earpiece / microphone audio via
  ALSA UCM2 & PipeWire, real suspend (`s2idle` / `rtcwake`), cellular modem
  (`4080000.remoteproc` + `rmtfs` + `qcom_bam_dmux` `wwan0` + `ModemManager`
  2G/3G/4G LTE), and rear 5 MP camera (`cci` + `qcom-camss` + `gc5035`
  `2592×1944`).
- **Remaining / deferred to Phase 7 or follow-ups:** live SIM card cellular
  call/data + `q6voiced` voice routing test, front 2 MP `GC02M2` sensor driver,
  Hexagon ADSP SSC sensor bridge (`iio-sensor-proxy`), NFC (`nq@28`), and
  `fsa4480` USB-C analog audio switch.

**Exit criterion:** measured working/broken hardware matrix. — **Met 2026-12-01.**

## Phase 7 — Next Phase (Kernel & Hardware Refinements) & Upstream

### Next Phase — Kernel, Power & Device Tree Work

- **Full `a306a` GPU reset / GDSC recovery in `drm/msm` (Done 2026-12-02):** Implemented full `OXILI_GX_GDSC` power-collapse recovery in `a3xx_recover()` (`kernel/patches/08-drm-msm-a3xx-gdsc-recovery.patch`), mirroring upstream `a6xx_recover()`. Built and verified live (`oxili_gx_gdsc` collapses cleanly to `off-0`, `HANGS=0`).
- **Idle power management, powered-off charging & brightness persistence (Done 2026-12-02):** Added real auto-suspend (`mem`/`s2idle`) + Wi-Fi `power_save on` + `schedutil` drop + explicit WLED `0` on screen-off (`cat-s22flip-power.sh`, `cat-s22flip-lid-close`/`open`), early-boot PM8916 PON-based powered-off charger mode (`cat-s22flip-charger.py` + OpenRC service), and exact user brightness preservation across suspend/wake (`sys.rs` + lid handlers). Verified live (`25 -> 0 -> 25`, `rtcwake -m mem` `suspend_stats/success: 0 -> 1`).
- **DMA-BUF system heap (Done 2026-12-02) + camera sensor crop ioctls (Pending):** Enabled `CONFIG_DMABUF_HEAPS=y` / `CONFIG_DMABUF_HEAPS_SYSTEM=y` (`/dev/dma_heap/system` verified live). `get_selection` crop ioctls in `gc5035.c` / `gc02m2.c` remain pending for `libcamera` `SoftwareISP`.
- **Qualcomm Venus (`qcom-venus`) hardware video decoder (Investigated / Blocked on TZ PAS `-22`):** Added `qcom,msm8917-venus` (`HFI_VERSION_3XX`) driver support (`kernel/patches/09-media-qcom-venus-msm8917.patch`) and `venus` DT node (`status = "disabled"` in `kernel/qm215-cat-s22flip.dts` to avoid clock refcount leaks). Measured live: `venus.mdt` loads to `venus_mem` (`0x8d000000`, 4 MiB aligned) and `qcom_scm_pas_supported(9)=1`, but `qcom_scm_pas_auth_and_reset(9)` fails with `-22` (`-EINVAL`) in QM215 TrustZone.
- **Accelerometer & hardware auto-rotation (Done 2026-12-02):** Bypassed XPU-locked `blsp1_i2c4` (`0x78b8000`) cleanly using `i2c-gpio` on physical TLMM `GPIO14` (SDA) / `GPIO15` (SCL) (`i2c_sensors` in `kernel/qm215-cat-s22flip.dts`) with `stk8ba50/58` @ `0x18` (`kernel/patches/10-iio-accel-stk8ba50-of.patch`). Verified live `/sys/bus/iio/devices/iio:device1` (`stk8ba50`) 3-axis gravity readout (`x=16 y=-41 z=240`) and wired hardware auto-rotation watcher + `Rotate: Auto` Quick tile in `cat-s22flip-shell`.
- **Multi-partition microSD, FreeJ2ME fullscreen/keypad, Files/Clock keypad & Cellular/SIM UI (Done 2026-12-02; `bam-dmux` `wwan0` netdev pending):** Fixed `sdhc_2` `cd-gpios` polarity to `GPIO_ACTIVE_HIGH` per factory DTBO (`out/dt/ovl/27.dts`), pinned `mmc0`/`mmc1` DT aliases, and verified 3-partition 55.3 GiB SDXC automount (`/media/sdcard/{BOOT,root,EASYROMS}`). Cleared stale `bootonce-bootloader` from `misc` BCB (backed up in `dumps/misc.img`). Implemented true `480×640` fullscreen + 1:1 raw keypad + Call/Hang-up L/R-Soft mapping in FreeJ2ME, full keypad navigation in `Files` & `Clock` (with real Alarm Editor + background alarm checker), separate Auto-Rotate ON/OFF toggle with fixed landscape polarity, and live top-bar `4G` signal bars. Verified live 4G LTE SIM registration (`UNEFON`, `-74 dBm`, `CS/PS attached`); `qcom_bam_dmux` `wwan0` netdev (needed by `ModemManager` for calls/mobile data) remains pending.

### Upstream Submissions

Split changes into clean patch series and submit to Linux mainline, `lk2nd`
(remove the FIXME), and postmarketOS `pmaports`.

**Exit criterion:** patches/MRs submitted and linked in the logbook.
