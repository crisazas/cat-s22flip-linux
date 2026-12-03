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

- Connected device `<device-serial>`; confirmed bootloader already unlocked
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

## 2026-12-01 — Session 6: Kernel Modules, Wi-Fi (`wcn36xx`), and Bluetooth (`btqcomsmd`)

- Verified `msm-firmware-loader` mounts `modem` (`mmcblk0p1`), `dsp` (`p23`),
  and `persist` (`p26`) automatically and populates `/run/msm-firmware-loader/target`
  including stock `WCNSS_qcom_wlan_nv.bin` and `wcnss.mdt`.
- Updated `scripts/build-kernel.sh` to build and strip all `.ko` modules into
  `out/kernel-modules/` (with config hash caching), updated
  `pmos/linux-postmarketos-cat-s22flip/APKBUILD` and `scripts/pmos-sync.sh` to
  package `modules.tar.gz`, and added `scripts/deploy-ssh.sh` for fast live
  kernel/module deployment over USB SSH.
- Deployed modules live to `cat@172.16.42.1`, ran `depmod`, and loaded
  `i2c-dev`, `qcom_wcnss_pil`, `wcnss_ctrl`, `wcn36xx`, and `btqcomsmd`:
  - **Wi-Fi (`wlan0`) up and working:** `wcnss.mdt` booted (`WCNSS Version 1.5 1.2`,
    `CNSS-PR-4-0-3-0000314`), MAC `02:00:12:00:24:98`; `nmcli dev wifi list`
    returned 13 live 2.4 GHz networks at up to 100% signal.
  - **Bluetooth (`hci0`) up and working:** `bluetoothctl list` reports
    `Controller 02:00:12:00:24:99 BlueZ 5.88 [default]`.
  - **`/dev/i2c-0` active:** `0x2e` (touchscreen) does not ACK yet because no
    driver currently enables `pm8937_l10` (`vdd`) and deasserts reset GPIO64.
- Confirmed `pm8916_bms_vm.ko` and `pm8916_lbc.ko` compiled cleanly and
  recorded measured charger/battery limits from `out/dt-live/` (`vddmax=4325 mV`,
  `ibatsafe=1400 mA`, `max-voltage=4200000 uV`).

Pending for next block: touchscreen driver (`chipsemi,chsc_cap_touch` on I2C3
`0x2e`, `pid_vid 0x06007306`), native DSI panel (`st7701s_vga` via
`panel-sitronix-st7701.c` / generated DSI driver) + backlight + Adreno 306 GPU,
battery/charger (`pm8916_bms_vm` + `pm8916_lbc`), and audio.

## 2026-12-01 — Session 7: Battery/Charger, Chipsemi CHSC5448 Touchscreen, Native ST7701S DSI Panel & Adreno 308 GPU

Completed all three hardware bringup blocks live on the Cat S22 Flip (closing
Phases 4 and 5):

- **Block 2 — PM8916 Battery, LBC Charger & MPP4 PWM Backlight (commit `b58eb89`):**
  - Enabled `CONFIG_CHARGER_PM8916_LBC=y` and `CONFIG_BATTERY_PM8916_BMS_VM=y`.
  - Added `simple-battery` node with the exact 31-point 25 °C OCV table from
    stock `qcom,Q2805-batterydata`, `pm8916_charger` (`qcom,pm8916-lbc`, also
    providing USB VBUS `extcon`), `pm8916_bms` (`qcom,pm8916-bms-vm`), and
    `pwm-backlight` on PM8916 MPP4 (`&pm8937_pwm 0 100000`, `qcom,dtest = <1>`).
  - Verified live on kernel `#5`: `pm8916-bms-vm` (`Battery`, `Charging`,
    `56%` → `61%`, `3.843 V`), `pm8916-lbc-chgr` (`USB`, `online=1`), and
    `/sys/class/backlight/backlight` (`200/255`).
- **Block 1 — Chipsemi CHSC5448 I2C Touchscreen (commit `343b2e3`):**
  - Disassembled `out/stock-vmlinux.bin` (`semi_touch_read_bytes`,
    `i2c_read_bytes`, `semi_touch_start_up_check`, `semi_touch_reset`,
    `semi_touch_irq_init`, and touch report parser at `0x8f8b68`): confirmed
    32-bit big-endian register address sent as two separate 1-msg I2C transfers
    (STOP between write and read), startup signature `"CHSC"` (`0x43534843` LE)
    at `0x20000014 + 4` (requiring post-reset polling), chip info at
    `0x20000080`, and 28-byte touch reports at `0x2000002c` (5× 5-byte slots,
    falling-edge IRQ on GPIO65).
  - Implemented `kernel/drivers/chipsemi-chsc5x.c` (`CONFIG_TOUCHSCREEN_CHIPSEMI_CHSC5X=m`)
    and wired it in `scripts/build-kernel.sh` and `kernel/qm215-cat-s22flip.dts`.
  - Verified live on hardware:
    `chipsemi-chsc5x 0-002e: CHSC5448: boot=0x8020 cfg=0x06 vid_pid=0x06007306 (vid=6 pid=115)`,
    registered as `/dev/input/event4`.
- **Block 3 — Native Sitronix ST7701S 2-Lane MIPI DSI Panel & Adreno 308 GPU:**
  - Extracted exact 45-command LP init sequence, 2-command HS off sequence,
    2-lane configuration (`lane-0-state`, `lane-1-state`), `480×640 @ 60 Hz`
    (`33264 kHz`, `43×58 mm`), reset sequence (`1/120ms, 0/120ms, 1/120ms`),
    and regulator mapping (`pm8937_l6` 1.8 V, `pm8937_l17` 2.85 V) from
    `out/dt-live/soc/qcom,mdss_mdp@1a00000/qcom,mdss_dsi_st7701s_vga_video` and
    `out/dt-live/soc/qcom,mdss_dsi@0`.
  - Implemented `kernel/drivers/panel-cat-s22flip-st7701s.c`
    (`CONFIG_DRM_PANEL_CAT_S22FLIP_ST7701S=m`), removed `simple-framebuffer`
    from `chosen`, and enabled `&mdss`, `&mdss_dsi0`, `&mdss_dsi0_phy`, and
    `&gpu` (`qcom,adreno-306.32`, `chipid 0x3000620`).
  - Verified live on kernel `#7`:
    - `drm/msm 1.13.0` (MDP5 v1.15) bound `1a94000.dsi` + `1c00000.gpu`,
      `card0-DSI-1` `connected` (`480x640`), `fb0: msmdrmfb`, backlight linked
      (`200/255`, `bl_power=0`).
    - Adreno 308 loaded `qcom/a300_pm4.fw` and `qcom/a300_pfp.fw`, exposing
      `/dev/dri/renderD128`.
    - Removed `/etc/profile.d/50-cat-s22flip-simpledrm.sh` (`WLR_RENDERER=pixman`)
      on device and restarted `tinydm`; `sway` + `sxmo` started cleanly on
      Mesa Freedreno (`msm_dri.so`) hardware acceleration with zero GPU errors.
  - Updated `pmos/device-cat-s22flip` (removed pixman workaround, added
    `mesa-dri-gallium` and `deviceinfo_modules_initfs`) and synced `pmaports`.
- **Live visual verification & fixes (Session 7 follow-up):**
  - Reading live SPMI regmap registers revealed why the main screen initially
    stayed dark: PM8916 PWM (`0xbc00`) routes output to **`DTEST2`**
    (`0xbce3 = 0x02`, `0xbce2 = 0x00`), whereas `mpp4` was listening on
    `DTEST1`. Updated `mpp4` to `qcom,dtest = <2>` and `&pm8937_pwm` to
    `qcom,dtest = <2 0x2>`.
  - Fixed `&pm8937_gpios` override to `compatible = "qcom,pm8916-gpio"` (4
    GPIOs), eliminating `read 0x4 failed` and bringing `disp_vdda_eldo1`
    (1200 mV) online.
  - Added DCS `0x0a` (`MIPI_DCS_GET_POWER_MODE`) check to
    `panel-cat-s22flip-st7701s.c`; confirmed `0x9c` both at boot and after
    DPMS off/on cycles. Main display confirmed visually showing Sway/Sxmo.
  - Verified live Chipsemi CHSC5448 touchscreen interrupts (`332` IRQs on
    GPIO65 `0-002e`) and `Flip Lid` (`SW_LID` on GPIO44, `in high` when open).
  - Created `pmos/device-cat-s22flip/sxmo_deviceprofile_cat,s22flip.sh`
    (`DSI-1`, `Chipsemi_CHSC5x_Touchscreen`, `pm8941_pwrkey`, `gpio-keys`,
    `pm8941_resin`) so `lisgd` and `bonsaid` attach cleanly with no missing
    profile warning, and fixed Sway's `lid:off` wake handler via
    `/usr/local/bin/cat-s22flip-lid-open` (0.7 s retry).
  - Enabled `gpio-leds` (`white:kbd_backlight` on GPIO130 default ON,
    `white:ext_backlight` on GPIO12 default OFF to silence the uninitialized
    external screen) and `pm8916_vib` (`vibrator@c000`, `pm8xxx_vib_ffmemless`).

## Session 8 — Phase 6 Block 1: Keypad Pinctrl, I2C5 + WUSB3801 USB-C, and Hexagon ADSP

- **5×5 physical keypad (`gpio-matrix-keypad`):**
  - Root-caused 0 interrupts on the matrix keypad: `keypad_default` applied
    `bias-pull-up` to both row and column pins while `matrix-keypad` drove
    `GPIO_ACTIVE_HIGH` columns, leaving rows constantly high.
  - Split into `keypad_rows_default` (`gpio45, 62, 97, 126, 127` with
    `bias-pull-down`) and `keypad_cols_default` (`gpio89, 90, 96, 99, 129`
    with `bias-disable`).
  - Verified live via `/sys/kernel/debug/gpio` (`rows = in low pull down`,
    `cols = out high no pull`) and `/proc/interrupts` (`gpio97`, `gpio127`,
    `gpio62` firing edge interrupts and quiet when idle). Physical keymap
    verification on device is pending.
- **BLSP2 I2C1 (`7af5000.i2c`) & Willsemi WUSB3801 USB-C CC controller:**
  - Enabled `&blsp2_i2c1` (`clock-frequency = <400000>`, `gpio18/19`) with
    `typec@60` (`willsemi,wusb3801`, IRQ GPIO17) and added `CONFIG_TYPEC=m`,
    `CONFIG_TYPEC_WUSB3801=m`.
  - Verified live: `i2c-1` bound `0x60` (`UU`) and exposed
    `/sys/class/typec/port0` + `port0-partner`.
- **Hexagon ADSP (`remoteproc@c200000`) & APR audio DSP services:**
  - Enabled `&adsp_mem` (`0x8d700000`, 17 MiB) and added `lpass: remoteproc@c200000`
    (`qcom,msm8953-adsp-pil`, `smd-edge`, `apr`, `q6core`, `q6afe`, `q6asm`,
    `q6adm`) with `CONFIG_QCOM_Q6V5_PAS=m`.
  - Diagnosed `-EBUSY` on `0x8d700000-0x8e7fffff` (`devm_ioremap_resource_wc()`
    collides with `no-map` reserved memory in `/proc/iomem`). Versioned patch
    `kernel/patches/qcom_q6v5_pas-ioremap-wc.patch` (`devm_ioremap_wc()`,
    matching `qcom_wcnss.c`) in `scripts/build-kernel.sh`.
  - Verified live: `remoteproc1: remote processor adsp is now up` (`adsp.mdt`
    via `msm-firmware-loader` in 308 ms) and APR registered `q6core` (`4:3`),
    `q6afe` (`4:4`), `q6asm` (`4:7`), and `q6adm` (`4:8`).

## Session 9 — Phase 6 Block 2: Debounced S22 Keypad Driver & QDSP6 ALSA Audio

- **Debounced 5×5 matrix keypad driver (`kernel/drivers/cat-s22flip-keypad.c`):**
  - Ported the Cat S22 Flip `matrix_keypad` rework from
    [source: https://github.com/axelwar716/cat-shit22-kernel (`stock-stable-5`,
    `Copyright (C) 2026 cat-s22`, GPL-2.0)] to mainline Linux 7.0 (`gpiod`,
    `hrtimer_setup`, `sched_set_fifo`, `DEFINE_SIMPLE_DEV_PM_OPS`).
  - Features: `SCHED_FIFO` scan kthread + `hrtimer` (1 ms settle / 5 ms hold),
    accumulated-contact press confirmation (`6 ms`) and release hysteresis
    (`30 ms`), vendor column follow-low check (`high & ~still_high`) with
    all-columns anti-ghost discard, and direct TLMM `GPIO_CFG`/`GPIO_IN_OUT`
    row bias control + 1 µs active row discharge (restoring pull-down in
    suspend).
  - Measured live on hardware: with `row_pull=0` (floating) idle `irq_no_key`
    drifted at ~8.5 IRQs/s; switching default to `row_pull=2` (TLMM keeper)
    dropped idle interrupts to **0 across all 5 rows** (`irq_no_key = 0`) while
    avoiding the stock pull-down divider penalty on worn domes.
  - Tunables exposed in `/sys/module/cat_s22flip_keypad/parameters/`.
- **QDSP6 ALSA audio (`pm8916_codec` + `lpass_codec` + `sound@c051000`):**
  - Enabled `lpass_codec` (`0x0c0f0000`, `qcom,msm8916-wcd-digital-codec`),
    `pm8916_codec` (`pmic@1` `0xf000`, `qcom,pm8916-wcd-analog-codec`,
    `PMIC REV: 1 CODEC Version: 1`), `cdc_pdm_default`/`cdc_pdm_sleep`
    (`gpio69..74`), and `sound@c051000` (`qcom,msm8916-qdsp6-sndcard`).
  - Measured that QM215 ADSP returns `error = 0x3` (`ADSP_EUNSUPPORTED`) on
    `0x100f4` (`LPASS_HW_DCODEC_VOTE`), so `lpass_codec` uses `ahbix-clk = <&xo_board>`
    and `mclk = <&q6afecc LPASS_CLK_ID_INTERNAL_DIGITAL_CODEC_CORE>` assigned to
    `9.6 MHz`.
  - Diagnosed `-EIO` playback timeout (`wait_for_avail` 1.1 s): mainline `q6afe`
    used the legacy v1 MI2S clock API whereas QM215 ADSP requires v2
    (`AFE_PARAM_ID_CLOCK_SET`). Integrated the 3 upstream-style patches from
    Otto Pflüger [source: https://github.com/msm89x7-mainline/linux]:
    - `kernel/patches/01-q6core-adsp-version.patch`
    - `kernel/patches/02-q6afe-clock-api-version.patch`
    - `kernel/patches/03-apq8016-sbc-quinary-mi2s.patch`
  - Verified live on hardware:
    - `card 0: cats22flip [cat-s22flip]`: `MultiMedia1` (RX), `MultiMedia2` (TX),
      `MultiMedia3` (RX), plus `cat-s22flip Headset Jack` (`input6`).
    - Playback: `speaker-test -D hw:0,0 -c 2 -r 48000 -t sine -f 660 -l 1`
      routed via `PRI_MI2S_RX` -> `RX1` -> `EAR_S` completed cleanly (`rc=0`,
      zero dmesg errors).
    - Capture: `arecord -D hw:0,1 -f S16_LE -r 48000 -c 1 -d 1 /tmp/mic2.wav`
      routed via `TERT_MI2S_TX` -> `DEC1` -> `ADC1` captured `48000` live PCM
      frames (`96044` bytes, `min=-343 max=299 rms=52.8`).

## Session 10 — Phase 6 Block 3: Awinic AW88194A Speaker Amp & ALSA UCM2

- **Awinic AW88194 / AW88194A SmartPA (`kernel/drivers/aw88194.c`):**
  - Mounted stock `vendor` read-only from `super` (offset `1048576` bytes) to
    extract `/vendor/firmware/aw881xx*` (including `aw881xx_acf.bin`, 6352 B)
    to `/lib/firmware/` and verify routing in `/vendor/etc/mixer_paths_mtp.xml`
    (`QUIN_MI2S_RX` -> `aw881xx`, `PRI_MI2S_RX` -> `handset`/`headphones`,
    `TERT_MI2S_TX` -> `adc1`/`adc2`/`adc3`).
  - Wrote Linux 7.0 ASoC I2C codec driver `kernel/drivers/aw88194.c`
    (`CONFIG_SND_SOC_AW88194=m`), implementing the ACF v1.0.0.0 `aw88194`/`aw88194A`
    dataset filtering and first-start DSP PID (`0x1f80`) check with I2S running
    documented in [source: https://github.com/axelwar716/cat-shit22-kernel
    (`stock-stable-5`, `Copyright (C) 2026 cat-s22`, GPL-2.0)].
  - Wired `aw88194@34` (`reset-gpios = <&tlmm 66 GPIO_ACTIVE_LOW>`) on
    `&blsp2_i2c1` (`7af5000.i2c`) and `backend2-dai-link` (`QUINARY_MI2S_RX`,
    `quin-iomux = 0x0c052000`, `pri_mi2s` GPIO85–88) in `qm215-cat-s22flip.dts`.
  - Verified live on hardware:
    - `aw88194 1-0034: Awinic AW88194 detected: chipid=0x1806 pid=0x03 (aw88194A)`
    - `ACF [aw88194A]: reg=140B fw=2040B cfg=924B`, `DSP PID=0x6e90 -> pid=0x03`
    - `speaker amp started (SYSST=0x4395 WDT=0x0065)` — DSP watchdog running on
      first attempt with zero reloads.
- **ALSA UCM2 & PipeWire integration (`pmos/device-cat-s22flip/{cat-s22flip,HiFi}.conf`):**
  - Added UCM2 profile exposing `Main Speaker` (`hw:0,0` `MultiMedia1` ->
    `QUIN_MI2S_RX`), `Earpiece` & `Headphones` (`hw:0,2` `MultiMedia3` ->
    `PRI_MI2S_RX`), and `Internal Microphone` / `Headset Microphone` (`hw:0,1`
    `MultiMedia2` -> `TERT_MI2S_TX`).
  - Verified live: `wpctl status` exposes `Built-in Audio Main Speaker` and
    `Built-in Audio Internal Microphone` as default PipeWire sink/source;
    `speaker-test -D default -c 2 -r 48000 -t sine -f 523 -l 1` streamed cleanly
    through PipeWire -> AW88194 (`Time per period = 5.015542`).

## Session 11 — Phase 6 Block 4: 128×128 SPI Outer Cover Display & Flashlight Torch LED

- **External 1.44" 128×128 SPI cover display (`kernel/drivers/cat-s22flip-cover.c`):**
  - Decoded exact 21-command `qcom,mdss-spi-on-command` and 2-command off
    sequence from `out/dt-live/soc/qcom,mdss_mdp@1a00000/qcom,mdss_spi_st7789v2_qvga_cmd`
    (Sitronix ST7735S/ST7789V2 compatible 128×128 RGB565, column offset +2,
    row offset +3, `MADCTL=0xcc`, reset `1/10ms, 0/20ms, 1/120ms`).
  - Enabled `&blsp2_spi2` (`7af6000.spi`) with custom `blsp2_spi2_s22_default`
    (`gpio20..23` `blsp_spi6`, avoiding `gpio47`) and wired
    `cat,s22flip-cover-display` (`dc-gpios` GPIO68, `reset-gpios` GPIO125,
    `vdd` `pm8937_l17`, `vddio` `pm8937_l6`, 25 MHz SPI).
  - Implemented `kernel/drivers/cat-s22flip-cover.c` (`CONFIG_TINYDRM_CAT_S22FLIP_COVER=m`,
    Linux 7.0 `drm_mipi_dbi`).
  - Pinned `WLR_DRM_DEVICES=/dev/dri/by-path/platform-1a01000.display-controller-card`
    in `sxmo_deviceprofile_cat,s22flip.sh` and `/etc/profile.d/50-cat-s22flip-drm.sh`
    so Sway always targets the main 480×640 Adreno+ST7701S display even when
    the SPI cover DRM driver probes first (`card0` / `fb0`).
  - Verified live on hardware: `cat-s22flip-cover spi0.0` registered `128x128`
    16 bpp RGB565 framebuffer with zero SPI/DRM errors; Sway stayed on `DSI-1`
    `480x640`; drew 4-quadrant RGBY test pattern onto `/dev/fb0` with
    `white:ext_backlight=1`.
- **Flashlight torch LED (`white:torch`):**
  - Added `led-torch` (`gpio33` `FL_EN`, `default-state = "off"`) to `gpio-leds`
    based on hardware pin measurement in
    [source: https://github.com/axelwar716/cat-shit22-kernel (`stock-stable-5`)].
  - Verified `/sys/class/leds/white:torch/brightness` live on hardware.
- **Sensors / Cameras / Modem survey (`out/dt-live/`):**
  - All IMU/prox/light sensors run on the Hexagon ADSP SSC
    (`qcom,msm-ssc-sensors`, no APPS I2C sensor buses enabled).
  - Cameras use CCI (`1b0c000`) + CSIPHY (`1b34000`, `1b35000`) + CSID (`1b30000..800`) + 2 camera nodes (`0`, `1`).
  - Modem uses `qcom,mss@4080000` (`pil-q6v55-mss`) + `smp2p-modem`.

Pending for Phase 6: visual confirmation of cover display + torch LED,
cameras (`camss`/`cci`), real suspend (`mem`/`s2idle`), and modem (`mpss`
`4080000.remoteproc`).

## Session 12 — Phase 6 Blocks 5–7: Cellular Modem, Real Suspend, Cover Clock, Multitap Keypad & Rear Camera

- **Cellular modem (`mpss` `4080000` + `qcom_bam_dmux` + `rmtfs` + `ModemManager`):**
  - Inspected `modem.mdt` ELF32 program headers (`0x86800000..0x8b800000`, 80 MiB relocatable) and factory `modem_region@0` (85 MiB at `0x86800000`), and added `mpss_mem: mpss@86800000` (`0x5500000`) + enabled `&mba_mem` and `&bam_dmux_dma`.
  - Added `kernel/patches/04-qcom-q6v5-mss-qm215.patch` (ported from `msm89x7-mainline/linux`, branch `barni2000/msm89x7/7.3-develop`) adding `qcom,qm215-mss-pil` (`QDSP6SS_ACC_OVERRIDE_VAL_9607 = 0x80800000` + 6-bit reverse memory power-up to avoid inrush current, matching stock `qcom,override-acc-1` and `qcom,qdsp6v56-1-8-inrush-current`).
  - Switched `&rpmpd` to `qcom,qm215-rpmpd` (`s1a` VDDCX / `l2a` VDDMX) and fixed a resulting Wi-Fi `wcn36xx` `hal_start err=-5` regression by adding `pm8937_l3` (`1.2–1.35 V`) and wiring `&wcnss` (`vddpx` L7) and `&wcnss_iris` (`vddrfa` L3, `vdddig` L7, `vddxo` L7, `vddpa` L9) to match stock `out/dt-live/soc/qcom,wcnss-wlan@a000000`.
  - Installed `qrtr`, `rmtfs` (`rmtfs_avoid_writing="true"`), `tqftpserv`, `qmi-utils`, `msm-modem`, `msm-modem-wwan-port`, and `msm-modem-uim-selection` on the phone (also fixed upstream Alpine `/etc/init.d/msm-modem-wwan-port` typo that invoked `msm-modem-uim-selection` instead of `msm-modem-wwan-port`, and fixed OpenRC clock-skew mtime on `/etc/runlevels/default/*`).
  - Verified live on hardware:
    - `remoteproc0` (`4080000.remoteproc`) boots `mba.mbn` + `modem.mdt` in 1.14 s.
    - All QMI services live on `qrtr-lookup` (Voice, NAS, WDS, DMS, WMS, UIM, Location, DPM, RMTFS).
    - `wwan0` (BAM-DMUX raw-IP data netdev) + `wwan0at0`/`wwan0at1` attached.
    - `mmcli -m 0` reports `QUALCOMM INCORPORATED`, `MPSS.JO.3.3-00078-SDM439_GENNS_PACK-1`, `AMX_Mexico_Commercial`, `cdma-evdo, gsm-umts, lte`, full 2G/3G/4G bands, IMEI `351486510761352` (`sim-missing` with empty SIM slot).
- **Real suspend (`CONFIG_SUSPEND=y`) & automatic lid cover-screen clock:**
  - Enabled `CONFIG_SUSPEND=y` in `kernel/cat-s22flip.config`, exposing `/sys/power/state` (`freeze mem`) and `/sys/power/mem_sleep` (`[s2idle]`).
  - Verified live 5 s `rtcwake -m freeze -s 5` using PM8916 RTC (`/dev/rtc0`): entered `s2idle`, woke cleanly on alarm with `ST7701S` DSI panel (`power mode 0x9c`), touch, keypad, modem, and USB SSH intact.
  - Added pure-Python `pmos/device-cat-s22flip/cat-s22flip-cover-clock.py` + `cat-s22flip-lid-close` / `cat-s22flip-lid-open` + `99-cat-s22flip.rules` and hooked Sway `bindswitch lid:on/off`: closing the lid turns off keypad backlight and main display and shows `HH:MM`, date, and battery gauge on `/dev/fb0` for 8 s; opening the lid turns `white:ext_backlight` off immediately and restores keypad backlight, DSI display, and touch.
- **Physical 5×5 keypad multitap input daemon (`pmos/device-cat-s22flip/cat-s22flip-multitap.py`):**
  - Added pure-Python `uinput` daemon + OpenRC service (`cat-s22flip-multitap`) grabbing `Cat S22 Flip Keypad` and exposing `Cat S22 Flip Multitap Keypad` inside Sway: short `#` cycles `abc` -> `ABC` -> `123` (written to `/run/cat-s22flip-input-mode`), 800 ms multitap timeout on `0–9`/`*`, long-press `0–9`/`#` (≥ 500 ms) types literal digit/`#`, `RIGHT` commits early, and all nav/control keys pass through directly.
- **Rear 5 MP camera (`GC5035`) + CCI + MSM8917 CAMSS:**
  - Identified exact camera modules from read-only stock `vendor` (`camera_config.xml` + `libmmcamera_*.so`): rear 5 MP GalaxyCore `GC5035` (`0x37` on `cci_i2c0`, chip ID `0x5035`, `DW9714` actuator, 2-lane CSIPHY0, MCLK0 GPIO26, reset GPIO36, pwdn GPIO35, VDIG GPIO25, AVDD `pm8937_l16` 2.8 V, IOVDD `pm8937_l6` 1.8 V) and front 2 MP GalaxyCore `GC02M2` (`0x37` on `cci_i2c1`, chip ID `0x02f0`, 1-lane CSIPHY1, MCLK2 GPIO28, reset GPIO40, pwdn GPIO39).
  - Integrated `kernel/patches/05-camss-msm8917.patch` (Otto Pflüger & Barnabás Czémán, `msm89x7-mainline/linux`) and `kernel/drivers/gc5035.c` (Bitland Inc. / Google LLC, GPL-2.0, from `msm89x7-mainline/linux`), fixed `pm8937_l16` voltage (`2.696–2.840 V`), and wired `cci@1b0c000`, `camss@1b34000`, `camera_vdig` (GPIO25), and `camera@37` (`galaxycore,gc5035`).
  - Verified live on hardware: `gc5035 2-0037` probed cleanly over CCI I2C0 (`0x5035` ID match), bound into `qcom-camss` (`/dev/media0`, `/dev/v4l-subdev0..14`, `/dev/video0..5`), and `VIDIOC_SUBDEV_G_FMT` returned `2592x1944 mbus_code=0x300f` (`SRGGB10_1X10`).

Pending (post-Phase 6 / Phase 7): live SIM card cellular call/data + `q6voiced` voice audio routing test, front `GC02M2` camera sensor driver, Hexagon ADSP SSC sensor daemon, NFC (`nq@28`), and upstreaming clean patch series.

## Session 13 — Custom Cat S22 Flip Keypad-First Sway UI & Live GC5035 Camera Capture

- **CAMSS VFE/ISPIF fix & live GC5035 frame capture:**
  - Added `kernel/patches/06-camss-ispif-vfe-fix.patch` and
    `kernel/patches/07-camss-vfe-clk-rates.patch` (ported from
    `msm89x7-mainline/linux`, Yassine Oudjana & Barnabás Czémán) plus
    `vdda-supply = <&pm8937_l2>` on `camss@1b34000`, fixing a NULL pointer
    dereference in `vfe_pm_domain_off` (`device_link_del`) during `STREAMON`.
  - Verified live capture from rear 5 MP `gc5035 2-0037` via `media-ctl` +
    `v4l2-ctl` (`1296x972` `V4L2_PIX_FMT_SRGGB10P`, stride `1624 B`, 3 frames =
    `4,735,584 B`, non-zero live pixels `min=14 max=251 avg=52.0`) and
    `libcamera` `cam -l` (`'gc5035'`).
  - Wrote static `aarch64` V4L2 MPLANE capture & MIPI RAW10 -> 90° CW rotated
    RGB24 demosaicer (`pmos/device-cat-s22flip/ui/cat-s22flip-camcap.c`, with
    grey-world AWB, auto-exposure, and sRGB gamma LUT), verified live at
    `0.23 s/frame` (`944,784 B` = `486x648` RGB24).
- **Custom Cat S22 Flip Wayland Shell (`pmos/device-cat-s22flip/ui/`):**
  - Replaced Sxmo/lisgd/hkdm with a dedicated keypad + touch Sway shell
    (`cat-s22flip-session` wrapped in `dbus-run-session`, `sway-config`,
    `cat-s22flip-statusbar.py`, `cat-s22flip-osd.sh`, `dunstrc`, `foot.ini`)
    with full hardware button mapping (`Vol+/-` real PipeWire volume + `dunst`
    OSD bar, `Home`, `Back`, `AppSelect`/`Softkey A` -> Settings, `Softkey B`
    -> touch OSK `wvkbd-mobintl`, `Phone` -> Dialer, `MicMute` -> Flashlight
    torch, `Power` -> screen toggle, `Lid` -> cover clock).
  - Installed `py3-gobject3`, `py3-cairo`, `netsurf`, `galculator`, `pcmanfm`,
    and `libcamera-tools`, and added four native GTK3 mobile apps tailored to
    `480x640` (2.8") with full D-pad + touch support:
    - `cat-s22flip-home.py`: 3×3 app grid + hero clock + live torch badge +
      1–9 direct launch shortcuts.
    - `cat-s22flip-settings.py`: brightness, volume, Speaker/Earpiece/Headset
      routing, torch, keypad light, Wi-Fi scan/connect (`nmcli`), Bluetooth,
      cover clock preview, and Suspend/Reboot/Power Off.
    - `cat-s22flip-camera.py`: live `GC5035` viewfinder, `OK`/shutter JPEG
      capture to `~/Pictures/`, flash toggle, and Gallery launcher (`imv-wayland`).
    - `cat-s22flip-dialer.py`: flip-phone dialpad + live `mmcli -m any` status.
  - Replaced blocking OpenRC `msm-modem-wwan-port` (`qmicli -p`) with
    non-blocking `/etc/local.d/50-cat-s22flip-modem.start`, and added
    `/etc/elogind/logind.conf.d/50-cat-s22flip.conf` + backlight udev rule.
  - Verified live on hardware: Sway shell, `dunst`, `cat-s22flip-statusbar`,
    `cat-s22flip-home`, `cat-s22flip-multitap`, `wlan0`, `wwan0`, `ModemManager`,
    and `cat-s22flip-camcap` all running cleanly together.

## Session 14 — Dual Camera Bring-Up (GC5035 ISP Fix + Front GC02M2) & Catacomb Mobile Shell

- **Rear 5 MP `GC5035` color/orientation & reliability fixes:**
  - Fixed `pm8937_l16` AVDD voltage to exact stock `2.80 V` (`2800000 uV`, matching
    `out/dt-live/soc/qcom,cci@1b0c000/qcom,camera@1` `0x2ab980`) and increased
    power-on settle delays in `kernel/drivers/gc5035.c` (`gc5035_runtime_resume`),
    eliminating intermittent `-ENXIO` I2C NACKs on cold stream start.
  - Verified `GC5035` native Bayer phase (`RGGB`) directly from hardware color
    bars (`v4l2-ctl -c test_pattern=1`, `1296x972` `SRGGB10P`). Root-caused the
    color cast in `cat-s22flip-camcap.c`: AWB gains were multiplied *before*
    subtracting the sensor black-level pedestal (`16` in top 8 bits, `0x40` in
    10-bit). Fixed `cat-s22flip-camcap.c` to subtract black level first, apply
    grey-world AWB on non-saturated pixels, run a 3×3 fixed-point sRGB CCM, and
    apply a true sRGB transfer LUT with linear toe.
  - Fixed 180° inverted preview orientation by switching `GC5035` rotation from
    90° CW to 90° CCW (`MountAngle=90`).
- **Front 2 MP `GC02M2` camera bring-up (`kernel/drivers/gc02m2.c`):**
  - Ported the GPL-2.0 GalaxyCore `GC02M2` driver (Copyright 2020 Rockchip
    Electronics Co., Ltd., `cringeops/gc02m2`) to Linux 7.0 V4L2 subdev API
    (`v4l2_subdev_state_get_format`, `init_state`, `get_frame_interval`,
    `module_i2c_driver`), moving register-array programming into
    `__gc02m2_start_stream()` so `qcom_camss` works without legacy `s_power()`.
  - Wired `camera@37` (`galaxycore,gc02m2`) on `cci_i2c1` (`MCLK2` GPIO28,
    `reset` GPIO40 active-low, `powerdown` GPIO39 active-low, `dovdd` L6 1.8 V,
    `avdd` L16 2.8 V, `dvdd` `camera_vdig` GPIO25 1.2 V, 1 data lane `<0>`,
    336 MHz link frequency) and `camss/ports/port@1` (`csiphy1_ep`) in
    `kernel/qm215-cat-s22flip.dts`, enabled `CONFIG_VIDEO_GC02M2=m`.
  - Verified live on hardware: `gc02m2 3-0037: Detected GC02f0 sensor`, streaming
    `1280x720` `SRGGB10P` (`1,152,000 B` frames). Discovered that routing both
    `msm_csiphy0` (rear) and `msm_csiphy1` (front) through `msm_csid1 -> msm_ispif0 -> msm_vfe0_rdi0`
    (`/dev/video0`) avoids an MSM8917 `ISPIF for VFE0 reset timeout` when
    switching cameras; verified 6 consecutive Rear ↔ Front live captures with
    zero errors.
  - Upgraded `cat-s22flip-camcap.c` and `cat-s22flip-camera.py` to support live
    Rear (`486x648`) ↔ Front (`360x640`, selfie-mirrored) switching and JPEG
    capture to `~/Pictures/`.
- **Catacomb Rust Wayland Mobile Shell (`pmos/device-cat-s22flip/catacomb/`):**
  - Installed `catacomb` 1.7.1, `epitaph` 1.5.0, `tzompantli` 1.2.0, `gorm`
    1.2.2, `tabula` 1.0.2, `tremor` 1.1.0, `squeekboard`, and `feedbackd`.
  - Added udev rule in `99-cat-s22flip.rules` tagging `cat-s22flip-cover`
    (`card0`, 128×128 SPI cover screen) off `seat0` (`ID_SEAT="cover", TAG-="seat"`)
    so Catacomb/Smithay binds exclusively to `msm` `DSI-1` (`card1`, 480×640,
    281.44 PPI, Adreno 308 GPU) while keeping `/dev/fb0` cover clock working.
  - Configured POSIX `/etc/catacomb/initrc` (`scale 1.25`, portrait lock,
    `tabula` wallpaper, `epitaph` status bar & quick settings, `dunst` OSD,
    `wvkbd-mobintl` OSK, `swayidle`, hardware `Power`/`Vol+/-`/`MicMute` torch/
    `Home` -> `tzompantli`, and `cat-s22flip-lid-watch` Hall-switch daemon for
    the outer SPI cover clock), plus custom vector `.svg` icons and `.desktop`
    launchers for `tzompantli`.
  - Verified live via `grim` screenshots on hardware: `catacomb`, `epitaph`,
    `tabula`, `tzompantli` (all crisp SVG icons), and dual-camera app running
    cleanly on `DSI-1`.

## Session 15 — Phosh 0.59 Mobile Shell on Cat S22 Flip

- **Installed & configured Phosh 0.59 (`phosh`, `phoc`, `gnome-control-center`, `phosh-mobile-settings`, `phosh-wallpapers`, `squeekboard`, `openrc-settingsd`, `upower`, `polkit-elogind`):**
  - Added Cat S22 Flip Phosh configuration under `pmos/device-cat-s22flip/phosh/`:
    - `phoc.ini`: pins `DSI-1` (`480x640`) to `scale = 1.25` (`384x512` logical),
      `rotate = 0`, `xwayland = false`.
    - `10_cat-s22flip-phosh.gschema.override`: pins Phone, Camera, NetSurf, and
      GNOME Settings to favorites, sets `app-filter-mode = []` so all apps
      appear in the home grid, enables `prefer-dark` and `screen-keyboard-enabled`,
      and disables automatic suspend while active.
    - `phosh-cat-s22flip-session` + `phosh-cat-s22flip.desktop`: wraps
      `phosh-session` in `dbus-run-session`, exports `WLR_DRM_DEVICES` to
      `platform-1a01000.display-controller-card` (`DSI-1`), and launches
      `cat-s22flip-lid-watch` and `squeekboard`.
  - Enabled `openrc-settingsd`, `polkit`, `modemmanager`, `bluetooth`, and
    `networkmanager`, and switched `/var/lib/tinydm/default-session.desktop` to
    `phosh-cat-s22flip.desktop`.
  - Verified live on hardware: `Phosh ready after 3.05s`, only `251 MiB` RAM
    used out of `1847 MiB` (`1.48 GiB` available), crisp `grim` lockscreen
    rendering with SIM, Wi-Fi, Bluetooth, and battery charging indicators on
    Adreno 308 GPU.


## Session 16 — Native Rust Wayland Shell (`cat-s22flip-shell`) on Catacomb

- **Why:** Phosh 0.59 on Adreno 308 / QM215 suffered from GTK4 GL GPU lockups
  (`hangcheck detected gpu lockup rb 0`) and launcher stutter, while stock
  Catacomb (`tabula` + `epitaph` + `tzompantli`) left an empty desktop and
  included an `epitaph` display-scale slider that could be dragged to `0`.
- **Built 100% Native Rust Wayland Mobile Shell (`ui/cat-s22flip-shell/`):**
  - Cross-compiled statically for `aarch64-unknown-linux-musl` (`rustc 1.100.0`,
    `rust-lld` + `+crt-static`, `1.3 MiB` stripped static ELF, zero Python/GTK
    runtime dependencies).
  - Pure Rust `wayland-client 0.31` + `wlr-layer-shell` + `xdg-shell` +
    double-buffered `memfd_create` `wl_shm` (`XRGB8888`), anti-aliased
    `tiny-skia 0.11` vector graphics/icons, `fontdue 0.9` TTF rendering
    (`/usr/share/fonts/dejavu/DejaVuSans{,-Bold}.ttf`), and pure-Rust
    `jpeg-encoder 0.6` photo saving.
  - Modes:
    - `--bar`: `wlr-layer-shell` `Layer::Top` `480x36` (`exclusive_zone = 36`)
      live status bar (clock, `[abc/ABC/123]` multitap indicator, torch badge,
      volume, Bluetooth, Wi-Fi, and battery `%` + charging state from
      `/sys/class/power_supply/pm8916-bms-vm`). Tap left for Home, tap right
      for Quick Settings.
    - `--home` / `--settings` / `--dialer` / `--system`: Single-instance
      `xdg-shell` fullscreen shell (`480x604` at native `catacomb msg scale 1`)
      with 4 bottom navigation tabs:
      - **Home:** Hero clock/date/Wi-Fi/Torch/Battery card + 3×3 tactile &
        D-pad/1–9 app grid (`Camera`, `Phone`, `Settings`, `Browser`/`netsurf`,
        `Files`/`pcmanfm`, `Photos`/`imv`, `Terminal`/`foot`, `Calc`/`galculator`,
        `Torch`).
      - **Quick Settings:** Safe-minimum brightness slider (`20..255`), PipeWire
        volume slider, 3-way audio port switcher (`Speaker`/`Earpiece`/`Headset`),
        Wi-Fi ON/OFF + built-in network scanner & password dialog, Bluetooth
        ON/OFF + device scanner, Flashlight, Keypad Backlight, and Outer Cover
        Clock preview.
      - **Phone:** Touch + physical keypad dialer + ANSI-clean `mmcli -m any -K`
        4G modem status.
      - **System:** Live kernel/RAM/battery/CPU temp/uptime/IPs/camera status +
        2-tap confirmed Suspend, Reboot, and Power Off.
    - `--camera`: Native Wayland dual-camera viewfinder streaming directly from
      `cat-s22flip-camcap` (`Rear 5MP GC5035` ↔ `Front 2MP GC02M2`), LED torch
      toggle, instant JPEG save to `~/Pictures/`, gallery (`imv`), and Back.
- **Catacomb Integration (`pmos/device-cat-s22flip/catacomb/`):**
  - Updated `/etc/catacomb/initrc` to native `scale 1` (`480x640`), replacing
    `tabula` + `epitaph` + `tzompantli` with `cat-s22flip-shell --bar` and
    `cat-s22flip-shell --home`, and binding `XF86HomePage`/bottom corner swipes
    to `--home`, `XF86Phone` to `--dialer`, and `XF86PowerOff` hold to
    `--system` (short tap toggles DPMS with brightness `>= 25` and `scale 1`
    guard).
  - Added `GSK_RENDERER=cairo` to `catacomb-session` to protect against Adreno
    308 GTK4 GL hangs in any third-party GTK4 app.
- **Live Hardware Verification (`cat@172.16.42.1`, `tinydm` -> `catacomb-cat-s22flip.desktop`):**
  - Verified live via `grim` screenshots of all views (`Home`, `Quick Settings`,
    `Phone`, `System`, `Camera`): crisp 1:1 `480x640` rendering, `+100%` live
    battery charging indicator, `4G Modem (No SIM)` ANSI-free status, live rear
    `GC5035` viewfinder, `362 MiB` used / `1385 MiB` available RAM (`free -m`),
    zero flicker, zero GPU hangs.
- **Pending:**
  - Verify live voice call audio and SIM registration once a SIM card is
    inserted.
  - Package `cat-s22flip-shell` + Catacomb session cleanly into `APKBUILD` for
    reproducible `pmbootstrap` builds.

- **Shell UX Polish, Themes, Animations & Physical Navigation (follow-up):**
  - Added full theme & personalization engine (`ui/cat-s22flip-shell/src/theme.rs`,
    persisted to `~/.config/cat-s22flip/prefs.conf` and live-synced across
    `--bar`, main shell, and `--camera`): **Rugged Amber**, **Matrix Terminal**
    (with animated falling green digital rain), **Classic LCD** (retro
    monochrome olive backlit LCD, no copyrighted branding), **Arctic Ice**, and
    **Tactical Red**, plus 24h/12h clock, Animations, Haptics, and Text Size toggles.
  - Added smooth 60 fps active-only animations (tab horizontal slide, gliding
    bottom-nav indicator, gliding D-pad focus ring, tap/press highlight pulse)
    dropping back to idle low-CPU polling when settled.
  - Added full **D-pad + Enter + Back + Softkey** physical keyboard navigation
    across every tab and subview (Home, Quick Settings sliders/toggles, Wi-Fi,
    Bluetooth, Themes, Dialer, System, and Multitask).
  - Upgraded `cat-s22flip-multitap.py` with `/run/cat-s22flip-mode-req` and a
    dedicated `dial` mode (auto-activated when entering **Phone** so physical
    `0–9`, `*`, and `#` dial immediately and the top bar shows `[123]`,
    auto-restoring `abc` on exit).
  - Wired all physical navigation buttons in `pmos/device-cat-s22flip/catacomb/initrc`:
    - **Back (`XF86Back`)**: native back in our shell & NetSurf; returns Home
      from apps that ignore `XF86Back` (`foot`, `imv`, `galculator`, `pcmanfm`).
    - **Home (`XF86HomePage`)**: zero-flicker return to Home.
    - **Multitask (`XF86AppSelect`)**: toggles native Rust **Multitask** app
      switcher (`--tasks`, live RAM bar + running GUI apps + close/close-all).
    - **Side Yellow (`XF86AudioMicMute`)**: toggles **Quick Settings ↔ Home**.
    - **Red Hang-up / Power (`XF86PowerOff`)**: short tap wakes screen only if
      DPMS is off, otherwise hangs up active calls and returns Home (no longer
      blanks the screen — closing the flip lid blanks the screen via
      `cat-s22flip-lid-watch`); hold `0.6s` opens **System / Power**.
  - Added zero-flicker file IPC (`/tmp/cat-s22flip-shell.ipc`), map-before-replace
    window transitions (preventing Catacomb from jumping into Overview), zombie-free
    detached app spawning, and automatic Home respawn in `--bar` if Catacomb ever
    becomes empty.
  - Verified live on hardware via `grim` screenshots (`Rugged Amber`, `Matrix
    Terminal`, `Classic LCD`, `Themes & Style`, `Multitask`, `Phone` with
    `PHONE_MODE=123` -> `HOME_MODE=abc`): `319 MiB` used / `1441 MiB` available
    RAM, zero zombies, zero flicker.


## Session 17 — Sway 1.12 Compositor Migration, Real Multitask & Themed Outer Cover Screen

- **Migrated Native Rust Shell (`cat-s22flip-shell`) from Catacomb to Sway 1.12:**
  - Replaced Catacomb (which lacked `focus` IPC and `zwlr_foreign_toplevel_v1`
    and fought our UI with its built-in Overview/gesture handle) with a clean
    borderless **Sway 1.12** session (`pmos/device-cat-s22flip/sway/`):
    - `sway.conf`: `output DSI-1 scale 1`, `default_border none`, permanent
      Home shell on `workspace 1`, dedicated full-screen workspaces `2..7` for
      Camera, NetSurf, PCManFM, Foot, Galculator, and imv, native Hall-switch
      `bindswitch --locked lid:on/off`, and global hardware button bindings via
      `cat-s22flip-shell --btn <home|tasks|back|quick|phone|power-tap|system>`.
    - `sway-cat-s22flip-session`: pins `WLR_DRM_DEVICES` to `DSI-1` (`card1`)
      and exports **`WLR_RENDERER=pixman`** + `WLR_DRM_NO_ATOMIC=1` +
      `GSK_RENDERER=cairo`, eliminating Adreno 308 Freedreno `hangcheck detected
      gpu lockup rb 0` stalls completely (`NEW_GPU_HANGS=0` under live Camera +
      `grim` stress testing).
  - **Real Sway IPC Multitask (`ui/cat-s22flip-shell/src/sway.rs`):**
    - Zero-dependency JSON parser queries `swaymsg -t get_tree` / `get_workspaces`
      / `get_outputs`.
    - Launching or selecting an already-open app focuses its exact existing
      `con_id` (`swaymsg '[con_id=N] focus'`) with **zero duplicate processes**;
      closing apps uses `swaymsg '[con_id=N] kill'`; pressing Multitask or the
      side yellow button toggles `workspace back_and_forth` cleanly from any
      external app; closing the last window on workspaces `2..7` automatically
      returns to `workspace 1` (Home).
- **Native Rust 1.44" Outer Cover Screen Engine (`ui/cat-s22flip-shell/src/cover.rs`):**
  - Renders themed `128x128` RGB565 faces directly to `/dev/fb0` +
    `/sys/class/leds/white:ext_backlight/brightness` (`--cover show [secs] | off`),
    eliminating the 10 MiB Python `cat-s22flip-lid-watch` daemon.
  - Added **Outer Cover 1.44"** personalization screen (`Quick -> Outer Screen >`
    or `Themes -> Outer >`) with live miniature preview, independent **Outer
    Theme** (`Follow Main` or any of the 5 themes), **Clock Style** (`Digital`,
    `Retro LCD`, `Minimal`, `Info HUD`), **Lid Display Time** (`5s / 8s / 15s / 30s`),
    **Camera Outer Preview** default toggle, and live **"Show on Outer Screen Now"**.
  - Added optional **Live Camera Outer Preview (`Cover` toggle pill in Camera HUD
    or `Left/Right` D-pad)**: streams live square-cropped RGB24 frames (mirrored
    for rear 5MP selfies!) directly to `/dev/fb0` at `128x128` RGB565 and turns
    off the outer backlight cleanly on toggle-off or camera exit.
- **Reproducibility & Packaging:**
  - Added `scripts/build-shell.sh` and `scripts/deploy-shell.sh`, updated
    `pmos/device-cat-s22flip/APKBUILD` (`pkgrel=2`) and `scripts/pmos-sync.sh`
    to package Sway 1.12 configs and `cat-s22flip-shell` reproducibly.
- **Live Hardware Verification (`cat@172.16.42.1`, `sway-cat-s22flip.desktop`):**
  - Verified live via `grim` screenshots (`Home`, `Outer Cover 1.44"`, `Multitask`,
    and fullscreen `Camera` with `Cover` toggle), real `/dev/fb0` outer backlight
    cycle (`COVER_BL_ON=1 -> COVER_BL_OFF=0`), zero-duplicate Multitask focus
    toggle (`TOGGLED_BACK_TO_FOOT_WS=V[foot]`, single `foot` PID), auto-return
    to Home on app close, `NEW_GPU_HANGS=0`, and `1406 MiB` available RAM.
- **Follow-up UX & Hardware Fixes:**
  - Fixed 2-column D-pad navigation in **Quick Settings** (`Left/Right` switches
    columns `3<->4`, `5<->6`, `7<->8`; `Up/Down` steps vertically by column;
    `Enter` opens Wi-Fi/Bluetooth lists where `Left` toggles radio ON/OFF and
    `Right` scans) and **Themes & Style** (`Left/Right` on 2×2 preference toggles,
    `Right` on themes opens `Outer Cover 1.44"`).
  - Rotated the live 1.44" outer cover camera preview `180°` in `cover.rs` so
    it is upright (with true selfie mirroring on rear 5MP) when the clamshell
    lid is unfolded.
- **Adreno 308 Hardware GPU Compositing (`WLR_RENDERER=gles2`) Restored & Verified:**
  - Root-caused the prior `hangcheck detected gpu lockup rb 0` (`adreno_recover:
    gpu hw init failed: -22`) to abrupt `pkill -9 -x sway` mid-frame during
    session restarts; updated `scripts/deploy-shell.sh` to send graceful
    `SIGTERM` first so Adreno 308 drains its ringbuffer cleanly.
  - Restored `WLR_RENDERER=gles2` in `pmos/device-cat-s22flip/sway/sway-cat-s22flip-session`
    (keeping `GSK_RENDERER=cairo` for GTK4 and `tiny-skia` for our Rust shell,
    while exposing full `linux-dmabuf` Adreno 308 OpenGL ES 2/3 acceleration to
    all GPU applications).
  - Verified after clean cold reboot on live hardware: `a300_pm4.fw` +
    `a300_pfp.fw` loaded cleanly, `HANGS_BOOT=0`, `HOME_GRIM=OK`, `TOGGLED_WS=V[foot]`,
    `CAM_GRIM=OK` (with `Cover ON` live outer preview active), `HANGS_AFTER=0`,
    and only **`236 MiB` RAM used / `1528 MiB` available** (`free -m`).

## Session 18 — 2026-12-01 (Adreno 308 GPU Root-Cause Fix, Fused Native Rust App Suite, Notification Center, BadWolf & Cleanup)

- **Adreno 308 (QM215 / `a306a`) Hardware GPU Lockup Root-Cause Investigation & Fix:**
  - Reproduced the `hangcheck detected gpu lockup rb 0` (`adreno_recover: gpu hw init failed: -22`) triggered by `imv-wayland` and `es2gears_wayland`, and isolated **four compounding root causes** across DT, kernel clocks/power domains, and Mesa/wlroots:
    1. `kernel/qm215-cat-s22flip.dts` inherited `&gcc { compatible = "qcom,gcc-msm8917"; }` instead of `"qcom,gcc-qm215"`, using the wrong `gfx3d_clk_src` PLL parent mux (`P_GPLL0 = 1, P_GPLL6 = 3` instead of QM215's `5` and `6`).
    2. `&gcc` had no `power-domains = <&rpmpd RPMPD_VDDCX>;` and `&gpu_opp_table` had no `required-opps`, leaving `cx` (`RPMPD_VDDCX`) stuck at performance level `0` while Adreno 308 ran at `598 MHz` (factory `out/dmesg-factory.txt.gz` requires `384` `RPM_SMD_LEVEL_TURBO`).
    3. Upstream `drivers/clk/qcom/gcc-msm8917.c` omits `.width = 4` on `gpll3` (`clk_alpha_pll_postdiv`), causing dynamic `GPLL3` OPPs (`484.8 / 523.2 / 598 MHz`) to clamp `gpll3_early` to `700 MHz` (`350 MHz` output) and glitch `gfx3d_clk_src` on devfreq/resume transitions (`devfreq 1c00000.gpu: Couldn't update frequency transition information`).
    4. wlroots/Mesa on Adreno 308 needed `WLR_DRM_NO_MODIFIERS=1` plus official postmarketOS `soc-qcom-msm89x7` workarounds (`FD_MESA_DEBUG=inorder`, `GSK_RENDERER=cairo`, `WEBKIT_DISABLE_DMABUF_RENDERER=1`).
  - **Fix applied:**
    - Updated `kernel/qm215-cat-s22flip.dts` (`&gcc { compatible = "qcom,gcc-qm215"; power-domains = <&rpmpd RPMPD_VDDCX>; };`, wired `required-opps` on `19.2 / 270 / 400 MHz`, and removed the broken dynamic `GPLL3` OPPs via `/delete-node/`). Verified `make ARCH=arm64 qcom/qm215-cat-s22flip.dtb` + `dtc -I dtb -O dts` round-trip and deployed to `/boot/qm215-cat-s22flip.dtb`.
    - Verified live `/sys/kernel/debug/pm_genpd/pm_genpd_summary` shows `oxili_gx_gdsc` attached as a subdomain of `cx` scaling dynamically (`0 -> 256` at `400 MHz`), `available_frequencies: 19200000 270000000 400000000`, and `es2gears_wayland` runs `1,855+` consecutive hardware `FD308` 3D frames with `0` hangs.
    - Persisted `pmos/device-cat-s22flip/90-cat-s22flip-adreno.sh` and updated `sway-cat-s22flip-session` with `WLR_RENDERER=gles2`, `WLR_DRM_NO_ATOMIC=1`, `WLR_DRM_NO_MODIFIERS=1`, `FD_MESA_DEBUG=inorder`, `GSK_RENDERER=cairo`, and `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- **Fused Native Rust App Suite & Real Notification Center (`ui/cat-s22flip-shell/`, `1.8 MB` static `aarch64-musl`):**
  - **`--notifs` (`ui_notifs.rs`) + Top Bar badge (`ui_bar.rs`):** Real Notification Center backed by `dunstctl history`, live unread badge `[! N]` & `DND` indicator in the top status bar, Home hero `ALERTS` button, DND toggle, per-item dismiss, Clear All, and test alert trigger.
  - **`--gallery` (`ui_gallery.rs`):** Pure-Rust JPEG (`zune-jpeg`) + PNG (`png`) decoder with background thumbnail worker, 3-column media grid (`~/Pictures`, `~/Videos`, `~/Downloads`), fullscreen viewer (Zoom `1x/2x`, Rotate `90°`, Delete confirm, Prev/Next), and `mpv` video playback. Replaces `imv`.
  - **`--files` (`ui_files.rs`):** Directory browser with `Home | Pics | DLs | SD | /` shortcuts, live `statvfs` disk usage bar, hidden files toggle, built-in text viewer, `+ Folder`, `Copy/Paste`, `Delete`, and Gallery/`mpv` integration. Replaces `pcmanfm`.
  - **`--calc` (`ui_calc.rs`):** Auto-`[123]` keypad mode, recursive-descent expression parser (`+ - * / % ^ () sqrt sin cos tan ln log pi ans`), live preview, Sci toggle, and history. Replaces `galculator`.
  - **`--apps` (`ui_apps.rs`):** 2-tab App Manager (`Installed` `.desktop` launcher + `Store (apk)` with curated catalog, live `apk search`, and passwordless `sudo -n apk add|del` via `/etc/sudoers.d/cat-s22flip-apk`).
  - **`--terminal` (`ui_terminal.rs`):** Real Linux PTY (`libc::openpty` + `/bin/sh`) with `DejaVuSansMono`, ANSI/VT100 CSI + 16-color SGR parser, blinking cursor, physical keypad input, and 2-row mobile quick-key toolbar (`ESC | TAB | CTRL | UP | DN | LT | RT` + `/ | - | ~ | | | ; | OSK | EXIT`).
  - **Modern Lightweight Browser:** Installed `badwolf-1.4.0` (WebKitGTK) and `mpv-0.42.0`, wired into Home tile `4 Browser` and Sway workspace `3`.
- **System & Repo Cleanup + Open-Source Attribution:**
  - Purged 24 obsolete Phosh, GNOME, Catacomb, and legacy GTK packages (`phosh`, `phoc`, `catacomb`, `epitaph`, `gorm`, `tabula`, `tzompantli`, `squeekboard`, `gnome-control-center`, `gnome-session`, `gnome-settings-daemon`, `imv`, `pcmanfm`, `galculator`, `netsurf`) on live hardware.
  - Removed obsolete `pmos/device-cat-s22flip/phosh/`, `catacomb/`, and legacy Python GTK `ui/` directories; organized `.desktop` files under `pmos/device-cat-s22flip/apps/`, bumped `APKBUILD` to `pkgrel=3`, and ran `scripts/pmos-sync.sh`.
  - Added full open-source attribution in `CREDITS.md` and in the `System` tab.
  - **Live hardware verification:** Visually verified live `grim` screenshots of Home, Notifications (with `[! 2]` unread badge), Gallery (6 decoded camera JPEGs), Files, Calculator (auto `[123]`), Apps & Store (`Installed (18)` + `Store (apk)`), Terminal (`cat-s22flip:~$`), and BadWolf (`https://example.com/`) with **`FINAL_HANGS=0`** on Adreno 308 `WLR_RENDERER=gles2`.

## Session 19 — 2026-12-01 (Keypad UX Polish, Screenshots, BT OBEX Share, Performance Mode & 6-Game Arcade Suite)

- **Keypad & Navigation Polish (`ui_shell.rs`, `ui_calc.rs`, `wayland.rs`, `sway.rs`):**
  - Added D-pad access to Home hero **`FLASH`** (`home_focus = 9`) and **`ALERTS`** (`home_focus = 10`) pills (`Up` from top tile row -> `ALERTS` -> `FLASH`).
  - Added keyboard-only close in **Multitask (`Tab::Tasks`)**: `Left`/`Right` toggles focus between the app card and its red **`X`** close button (plus **`Close All`** at the end of the list), highlighted with a solid red fill and gliding accent border; `Enter` closes the app or all apps.
  - Added `InputEvent::FocusGained` / `FocusLost` on `wl_keyboard::Event::Enter/Leave` in `wayland.rs`; `ui_calc.rs` now automatically activates `[123]` numeric keypad mode on every focus gain, while `ui_shell.rs` avoids clobbering input mode when launching external apps.
  - Fixed `Apps & Store` (`ui_apps.rs`) desktop launcher to resolve exact `cat-s22flip-*` app_ids/workspaces (`Files`, `Calculator`, `Camera`, `Gallery`, `Terminal`, `Notifications`, `Arcade Games`, `Settings`, `Phone`, `BadWolf`), and filtered out self (`cat-s22flip-apps.desktop`), `conky`, and obsolete `sxmo-*` / GNOME helper entries (`Installed (11)` clean list).
  - Wired hardware `Back` IPC (`send_app_ipc` / `take_app_ipc`) for Gallery, Files, and Arcade Games so physical `Back` exits sub-views (BT picker -> 1×1 Viewer -> 3-column Grid -> Home; Game -> Arcade Menu -> Home) instead of abruptly jumping to Home.
- **Screenshots, Performance Mode & Bluetooth OBEX File Sharing:**
  - Added `pmos/device-cat-s22flip/sway/cat-s22flip-shot.sh`: bound to **Hold Side Key (`XF86AudioMicMute`, 0.55s)** in `sway.conf` and to the Quick Settings **`Screenshot`** tile; saves `~/Pictures/SCR_YYYYMMDD_HHMMSS.png` with haptic feedback and a `dunst` alert.
  - Added `pmos/device-cat-s22flip/sway/cat-s22flip-perf.sh` + `cat-s22flip-apk.sudoers` rule + Quick Settings **`BALANCED` / `PERFORMANCE`** toggle (persisted in `prefs.conf` and applied at shell startup), switching CPU (`schedutil` <-> `performance`) and Adreno 308 GPU (`simple_ondemand` <-> `performance`).
  - Installed `bluez-obexd` (`depends` in `APKBUILD`, `pkgrel=4`), auto-started `/usr/lib/bluetooth/obexd -a -r "$HOME/Downloads"` in `sway.conf`, added `cat-s22flip-bt-share.sh` (`gdbus` `org.bluez.obex` `ObjectPush1.SendFile`), and added **`BT`** share buttons + shared paired-device picker modal to both **Files (`ui_files.rs`)** and **Gallery (`ui_gallery.rs`)**.
- **Native 6-Game Arcade Suite (`ui/cat-s22flip-shell/src/ui_games.rs`, `cat-s22flip-games.desktop`):**
  - Ported all 6 finished MIT-licensed games from **`lframosferreira/bevy-games`** (`Copyright © 2023 lframosferreira`, MIT License) — **Snake**, **2048**, **Flappy**, **Dino Run**, **Space Invaders**, and **InkSpill** — onto our 60 FPS `tiny-skia` engine with full 5-theme sync, persistent high scores (`~/.config/cat-s22flip/scores.conf`), physical keypad (`D-pad + Enter + 1..6`) + touch controls, and full attribution in `CREDITS.md` and the Arcade footer.
- **Live Hardware Verification (`cat@172.16.42.1`, `1.9 MB` static binary):**
  - Verified `/usr/lib/bluetooth/obexd -a -r /home/cat/Downloads` running live.
  - Verified passwordless `sudo -n /usr/local/bin/cat-s22flip-perf performance` (`PERF_CPU=performance`, `PERF_GPU=performance`) and `balanced` (`BAL_CPU=schedutil`, `BAL_GPU=simple_ondemand`).
  - Verified `/usr/local/bin/cat-s22flip-shot` saved `/home/cat/Pictures/SCR_20261202_040859.png` and appeared immediately at slot #1 of `Gallery (7)` 3-column grid.
  - Verified `CALC_LIVE_MODE=123` on Calculator focus and `HOME_LIVE_MODE=abc` on Home focus.
  - Visually verified live `grim` screenshots of `Home`, `Quick Settings` (`BALANCED` + `Screenshot`), `Files` (`BT` toolbar), `Gallery (7)` grid, `Calculator` (`123`), `Apps & Store` (`Installed (11)`), `Arcade Games` (6 games + MIT credit), and `Multitask` (`5 active` with red `X` buttons), with **`FINAL_HANGS=0`** and `1266 MiB` available RAM.
- **Follow-up Hardware Shortcut & Local/Repo `.apk` Installer Fixes:**
  - **Volume Chord Screenshot (`Vol+` + `Vol-` together):** Replaced the Side Key hold shortcut with a simultaneous `Vol+` + `Vol-` chord detector in `sway.conf` + `cat-s22flip-osd.sh` (`vol-up-press`/`release`, `vol-down-press`/`release`), restoring the Side Key to an instant Quick Settings toggle and keeping single volume presses unaffected.
  - **Fixed `Apps & Store` `apk` Installer + Added `Local .apk` Storage Browser:** Diagnosed why `2048-c` failed (`2048-c` and `snes9x` do not exist in Alpine `edge`, and Alpine usrmerge maps `/sbin/apk` to `/usr/bin/apk`). Replaced missing entries with 16 live-verified Alpine `edge` packages, expanded `cat-s22flip-apk.sudoers` (`/sbin/apk, /usr/sbin/apk, /usr/bin/apk`), wired `Sync` to `sudo -n /sbin/apk update`, added a prominent colored status banner showing exact `apk` errors/successes, and added a 3rd **`Local .apk`** storage-browser tab (`DLs | Home | SD | /`) that installs local Alpine `.apk` files via `sudo -n /sbin/apk add --allow-untrusted` while clearly detecting Android ZIP `.apk` files (`PK\x03\x04`).
  - **Direct `.apk` Installation in File Manager (`ui_files.rs`):** Added `APK` file badges and an interactive **`Install Package (.apk)?`** modal (`Cancel` / `Install`, keyboard + touch) for installing local `.apk` files straight from any folder.
  - **Live verification (`cat@172.16.42.1`):** Verified `Vol+` + `Vol-` chord (`SHOTS_BEFORE=3 -> SHOTS_AFTER=4`), live repo install/remove (`APK_ADD_OK=1`, `APK_DEL_OK=1` for `nano`), live local storage `.apk` install (`LOCAL_APK_INSTALL_OK=1` for `~/Downloads/nano-9.3-r0.apk`), live screenshots of `Quick Settings` (`Vol+ & Vol-`) and 3-tab `Apps & Store`, and `FINAL_HANGS=0`.

## Session 20 — 2026-12-01 (Open-Lid Suspend Wake Fix, +3.6 GB Storage Expansion, Chromium Spatial-Nav Browser, ytc & FreeJ2ME-Plus)

- **Open-Lid Suspend / Idle Wake Freeze Fix (`cat-s22flip-lid-open`, `cat-s22flip-lid-close`, `sway.conf`, `sys.rs`, `sway.rs`):**
  - Root-caused the blank/unresponsive screen after open-lid idle timeout or S3 suspend: `swayidle resume` only sent a single `swaymsg output DSI-1 power on`, whereas the QM215 MDP5/DSI panel requires the double-commit `power on` + backlight floor restore + `input type:touch events enabled` + frame repaint sequence used by `cat-s22flip-lid-open`.
  - Wired `swayidle` (`timeout`, `resume`, `before-sleep`, `after-resume`), `power-tap`, and `power_action("suspend")` (post-resume) to use `cat-s22flip-lid-close --idle` and `cat-s22flip-lid-open` with automatic `SWAYSOCK` discovery.
- **Linux Storage Expansion (+3.6 GB Reclaimed from Android `super`, Verified Backup First):**
  - Verified existing `dumps/SHA256SUMS`, streamed a full compressed dump of `/dev/mmcblk0p55` (`super`, `3814 MiB`) to `dumps/super.img.gz` (`1.8 GiB`), and verified its SHA-256 (`super.img.gz: OK`).
  - Formatted `/dev/mmcblk0p55` as `ext4` (`LABEL=cats22-storage`), added `/etc/fstab` auto-mount at `/home/cat/Storage` (`3.6G` total, `3.4G` available alongside `9.4G` `/` -> **`9.6 GiB` free Linux storage** across `13.0 GiB` usable eMMC without altering GPT or reflashing), and wired `Files` / `Apps -> Local .apk` / `FreeJ2ME-Plus` to discover `/home/cat/Storage`.
- **Full Web Browser with Physical D-Pad Navigation (`cat-s22flip-browser.sh`, `chromium-158.0.8127.88`):**
  - Replaced `badwolf` with **Chromium 158** running on native Wayland with **`--enable-spatial-navigation`** (physical D-pad arrows jump directly between links, buttons, and fields), mobile user-agent, and `--disable-seccomp-filter-sandbox --disable-gpu-sandbox` (needed on Linux 7.0 `aarch64` seccomp).
  - Measured GPU behavior honestly: Chromium 158's ANGLE backend rejects ES 2.0-only GPUs (`eglCreateContext ES 3.0 failed ... ES version fallback is disabled`), so Chromium composites through its Wayland/ANGLE fallback path while Sway itself composites on Adreno 308 GLES2 with **`FINAL_HANGS=0`**; verified live browsing (`DuckDuckGo` & `Google`) via `grim` screenshot.
- **Native YouTube Client (`christopher-roelofs/ytc`, PolyForm Noncommercial 1.0.0):**
  - Compiled `yt_ui` (`1.6 MB`) natively on the Cat S22 Flip against Alpine's system `sdl2-2.32.10`, `mesa` Adreno 308 `glesv2`, `libmpv` (`mpv-libs`), `libavformat/ffmpeg`, and `libcurl`; cleaned up temporary `-dev`/compiler packages afterwards (`scripts/build-ytc.sh`, `cat-s22flip-ytc.sh`, `cat-s22flip-ytc.desktop`).
  - Verified live via `grim`: `480×640` Adreno 308 GLES2 hardware-accelerated grid (`43 results` with crisp thumbnails, `10` languages, D-pad navigation, `libmpv` playback, `FINAL_HANGS=0`).
- **Native FreeJ2ME-Plus J2ME Emulator (`TASEmulators/freej2me-plus`, GPL-3.0-or-later):**
  - Compiled `freej2me_plus-lr.jar` (`1.7 MB`, `--release 8` via `scripts/build-freej2me.sh`), installed `openjdk17-jre`, and built a dedicated native Rust Wayland frontend & game library (`ui/cat-s22flip-shell/src/ui_j2me.rs`, `--j2me`, WS 12) communicating directly with `freej2me_plus-lr.jar` over its 5-byte pipe protocol (`J2ME_READY=+READY` verified live!).
  - Full 1:1 Cat S22 Flip hardware integration: `240×320 -> 480×640` crisp pixel scaling (`176×220`, `128×160`, `360×640` selectable), automatic `dial` raw-digit mode (`0-9`, `*`, `#`, D-pad, `OK`, `SoftLeft`, `SoftRight`, `CLR`), touch pointer forwarding + softkey bar, `tremor` vibration, native Java MIDI/PCM sound to PipeWire/ALSA, and direct `.jar` launching from `Files`.
  - Updated `CREDITS.md` (with exact PolyForm `Required Notice: Copyright (c) 2026 Christopher Roelofs` and GPL-3.0-or-later FreeJ2ME-Plus attribution), `APKBUILD` (`pkgrel=5`), `scripts/deploy-shell.sh`, and `scripts/pmos-sync.sh`.

## Session 21 — Audio Fix, Wi-Fi Speedup, Falkon, RetroArch, SMS, USB File Share, 9 Themes & Patched `ytc` Keypad

- **Audio Restored (`sway-cat-s22flip-session`):**
  - Root-caused "no sound": ALSA `card 0: cats22flip` + UCM2 (`HiFi.conf`) + `/usr/sbin/{pipewire,pipewire-pulse,wireplumber,pw-play}` were healthy, but `sway-cat-s22flip-session` never launched the PipeWire/WirePlumber user daemons inside `dbus-run-session`.
  - Updated `sway-cat-s22flip-session` to start `pipewire`, `pipewire-pulse`, and `wireplumber` and unmute `@DEFAULT_AUDIO_SINK@` to `75%`; verified live via `wpctl status` (`* 49. Built-in Audio Main Speaker`, `* 51. Built-in Audio Internal Microphone`) and `pw-play` (`PW_PLAY_OK=1`).
- **Wi-Fi Speed Fix (`90-cat-s22flip-wifi.conf`, `iw`):**
  - Measured `iw dev wlan0 get power_save` -> **`Power save: on`** (`rx bitrate: 81.0 MBit/s`); disabling power save via NetworkManager (`wifi.powersave = 2`) raised link negotiation to **`135.0 MBit/s MCS 7 40MHz`** (`Power save: off`), `HTTPS_TIME_NAMELOOKUP=0.049s`, `CONNECT=0.099s`, `TOTAL=0.93s` (`576–788 KB/s`).
- **Falkon Web Browser (`falkon-26.08.3`, `cat-s22flip-browser.sh`):**
  - Tested Qt6 WebEngine (`qt6-qtwebengine-6.140.0`) live on Adreno 308 (`FD306A`): forcing `--ignore-gpu-blocklist` + Skia ES3.0 GPU rasterization/compositing triggers an unrecoverable Freedreno a3xx `hangcheck detected gpu lockup rb 0!`, whereas running **Falkon** on native Wayland (`QT_QPA_PLATFORM=wayland` composited by Sway on Adreno 308 GLES2) with `--enable-spatial-navigation --disable-seccomp-filter-sandbox --disable-gpu-sandbox --disable-gpu-compositing` renders full HTTPS pages cleanly (`v-falkon-https.png`, `262 MiB` RSS) with **`0` GPU hangs**, built-in AdBlock, mobile UA, and D-pad spatial navigation.
- **RetroArch + 9 60-FPS Libretro Cores (`cat-s22flip-retroarch.sh`, WS 15):**
  - Installed `retroarch-1.22.2` + `libretro-core-info` + 9 verified `aarch64` cores (`fceumm`, `snes9x`, `gambatte`, `mgba`, `genesis-plus-gx`, `pcsx-rearmed`, `fbneo`, `beetle-pce-fast`, `stella2014`).
  - Configured native Wayland + **Adreno 308 OpenGL ES 2.0 (`video_driver = "gl"`)** + `audio_driver = "pipewire"` + `rgui` crisp 480×640 menu + 1:1 Cat S22 Flip keypad (`dial` mode) + ROM folders under `~/Storage/Games/ROMs/*`; verified live via `grim` (`170 MiB` RSS, `0` GPU hangs).
- **Patched `ytc` for Cat S22 Flip Physical Keypad & Touch (`patches/ytc-cats22-keypad.patch`, `scripts/build-ytc.sh`, `cat-s22flip-ytc.sh`):**
  - Patched `src/main_ui.cpp` so every keyboard-only action works directly on the 5×5 keypad (in auto `dial` mode) and touchscreen: `*` = Main Menu, `#` = Video Options, `0` = Search, `1`/`3` = Prev/Next Tab, `2/4/6/8/5` = D-Pad/OK, `7` = Sort, `9` = Toggle View, plus `SDL_FINGERDOWN` tap zones; rebuilt natively on phone (`yt_ui`, `99 MiB` RSS) and verified live via `grim` (`0` GPU hangs).
- **FreeJ2ME-Plus Config Keypad Navigation (`ui_j2me.rs`):**
  - Added full 2D D-pad + Enter focus across all 4 config pills (`Screen`, `Sound`, `Target FPS`, `Phone`) and the `.jar` games list with bright accent focus highlight; verified live via `grim`.
- **Native Rust SMS Messages App (`ui_messages.rs`, `--messages`, WS 14):**
  - Built native ModemManager (`mmcli`) SMS Inbox/Sent reader, reply, delete, and composer with automatic `dial`/`abc` keypad switching + OSK toggle, plus a quick `SMS >` button in the `Phone` tab and `cat-s22flip-messages.desktop`; verified live via `grim`.
- **9 Themes, Corner Style & Optional UI Sound Effects (`theme.rs`, `sys.rs`, `ui_shell.rs`):**
  - Expanded from 5 to **9 themes** (`Rugged Amber`, `Matrix Terminal`, `Classic LCD`, `Arctic Ice`, `Crimson Ops`, `Synthwave Neon`, `Tactical Forest`, `Daylight Paper`, `E-Ink Mono`) with scrollable 4-row picker + `2×3` toggles (`Clock`, `Animations`, `Haptics`, `UI Sounds`, `Text Size`, `Corners: Round/Sharp`) and pure-Rust synthesized WAV UI tones via `pw-play`; verified live via `grim`.
- **USB Cable File Sharing (`cat-s22flip-usb-share.py`, `System` tab):**
  - Built zero-driver multi-threaded HTTP USB File Transfer server (`http://172.16.42.1:8080` over the existing plug-and-play `ncm.usb0` link) supporting upload, download, mkdir, and delete across `Home`, `Storage`, `Pictures`, `Downloads`, `J2ME Games`, and `RetroArch ROMs`, toggled directly from the `System` tab; verified live from the host PC over USB (`curl http://172.16.42.1:8080/` returned full HTML UI) and `FINAL_HANGS=0`.
  - Updated `APKBUILD` (`pkgrel=6`), `CREDITS.md`, `scripts/deploy-shell.sh`, and `scripts/pmos-sync.sh`.

## Session 22 — 2026-12-02 (5 MP Camera ISP, Hold-to-Repeat & Fluidity, 4-Way Rotation, Clock & Contacts, 3×4 Home, Theme-Synced Dunst/OSD, BT Fix, `ytc` Video & Touch Fix, Multitask Kill, Real In-App Back, Falkon 1.25×)

- **Native 5 MP Rear / HD Front Camera Still Pipeline (`cat-s22flip-camcap.c`, `ui_camera.rs`):**
  - Root-caused low camera sharpness: previous capture saved the `486×648` (`0.31 MP`) 2×2 binned live viewfinder directly. Upgraded `cat-s22flip-camcap` (`aarch64-linux-gnu-gcc -O3 -static`, `758 KB`, 0 warnings) with dedicated `still-rear` (`2592×1944` -> `1944×2592` = **5.04 MP** on `gc5035`) and `still-front` (`1280×720` -> `720×1280` = **HD** on `gc02m2`) modes using 10-bit bilinear Bayer demosaicing, Gray-World AWB, sRGB color matrix, S-curve gamma, 3×3 unsharp mask, and JPEG quality 95.
  - Verified live on hardware: `cat-s22flip-camcap still-rear /dev/video0 /dev/v4l-subdev14` produced exact **`15,116,544` bytes** (`1944×2592×3`), visually confirmed legible fine print in indoor lighting.
- **UI Fluidity, Key-Repeat & Background Daemon Cleanup (`wayland.rs`, `ui_bar.rs`, `sys.rs`, `sway.conf`, OpenRC):**
  - Implemented client-side Wayland key-repeat (`260ms` delay / `65ms` rate) in `WaylandWindow::poll_events` for `Up`/`Down`/`Left`/`Right`/`Backspace` across all native Rust apps, plus snappier animation curves.
  - Reduced background polling overhead by ~80% (`spawn_bar_poller` 5s interval, Sway guard 1.5s, deduplicated `obexd`, `exec` in `cat-s22flip-ytc.sh`/`cat-s22flip-retroarch.sh`, removed failing `iio-sensor-proxy` from OpenRC `default` runlevel).
  - Measured idle memory: `321 MiB` used / `1847 MiB` total (`1437 MiB` available), `obexd=1`.
- **Manual 4-Way Screen Rotation (`0° / 90° / 180° / 270°`, `sys.rs`, `ui_shell.rs`, `ui_bar.rs`):**
  - Confirmed `/sys/bus/iio/devices/` only exposes `pmic:adc` (no I2C accelerometer node bound in `qm215-cat-s22flip.dts` yet). Added instant 4-way rotation toggle (`swaymsg output DSI-1 transform ...` + `input type:touch map_to_output DSI-1`) in Quick Settings and automatic instant `ui_bar` resize on landscape configure; verified live `transform: "90"` -> **`640×480`** via `grim` and `swaymsg -t get_outputs` with `0` GPU hangs.
- **Home 3×4 Grid (12 Apps) & Feature-Phone Essentials (`ui_shell.rs`, `ui_clock.rs`, `ui_contacts.rs`):**
  - Expanded Home screen to a 3×4 grid placing **Messages**, **YouTube**, **RetroArch**, **FreeJ2ME**, and **Clock** directly on Home alongside Camera, Phone, Browser, Files, Gallery, Calc, and Apps.
  - Added native **Clock** (`--clock`, WS 16: Alarms, Timer, Stopwatch with `pw-play` chime), native **Contacts** (`--contacts`, WS 17: persistent TSV address book with 1-tap Call & SMS), and **Sound Profile (`Ring / Vibrate / Silent`)** in Quick Settings.
- **Theme-Synced Notifications & Volume OSD + Font / Text / UI Scale (`theme.rs`, `gfx.rs`, `ui_notifs.rs`, `sway.conf`):**
  - Added `FontStyle` (`DejaVu Sans` default, `Adwaita Sans`, `Mono Tech`, `Classic Serif`), `text_scale` (`Small/Normal/Large/XL`), and `ui_scale` (`Compact/Normal/Large`).
  - `Prefs::save()` dynamically generates `~/.config/cat-s22flip/dunstrc` and `~/.config/dunst/dunstrc` matching the active theme colors/font/radius and reloads `dunst`; `sway.conf` exports `WAYLAND_DISPLAY` via `dbus-update-activation-environment`; `ui_notifs.rs` reloads theme & fonts on focus. Visually verified live themed `Volume 95%` OSD matching `Matrix Terminal` (`#00ff41` border, dark green surface, sharp corners).
- **Keyboard-Only Wi-Fi & Bluetooth Submenus + Fixed Bluetooth Discovery (`ui_shell.rs`, `sys.rs`):**
  - Added focusable `[ON/OFF]` + `[Scan]` top action pills in both `WifiList` and `BtList`.
  - Root-caused 0 BT devices: `bt_scan_start` ran `scan on` while `hci0` was `Powered: no`. Fixed `bt_scan_start` (`rfkill unblock bluetooth` + `bluetoothctl power on` + `discoverable on` + `--timeout 8 scan on`) and `bt_connect` (`pair` + `trust` + `connect`); verified live **`BT_DEVICES=4`** discovered nearby.
- **Fixed `ytc` Black Video & Touch + Multitask Close + Real In-App Back + Falkon `1.25×` (`patches/ytc-cats22-keypad.patch`, `cat-s22flip-multitap.py`, `sway.rs`, `cat-s22flip-browser.sh`):**
  - Root-caused `ytc` black video AND the Adreno 308 ringbuffer lockup loop: unpatched `libmpv` on Adreno 308 GLES2 tried unsupported FBO formats/shaders and inherited dirty GL state from `ytc`'s UI renderer; once `a306a` hangs, mainline `a3xx_recover()` only toggles `REG_A3XX_RBBM_SW_RESET_CMD` without cycling the GPU GDSC/BCR, wedging `rb 0` until reboot.
  - Patched `ytc` (`player.cpp`: `gpu-dumb-mode=yes`, `fbo-format=rgba8`, `opengl-pbo=no`, bilinear scalers, explicit GL state reset before `mpv_render_context_render`; `main_ui.cpp`: touch swipe scrolling + accurate tap zones + `SDL_HINT_TOUCH_MOUSE_EVENTS=0`; `cat-s22flip-ytc.sh`: `YTC_MAXHEIGHT=480` + `exec`) and rebuilt natively on device.
  - Verified **live online YouTube playback** (`Big Buck Bunny`, `aqz-KE-bpKQ`, `854×480`, `PipeWire 44100Hz stereo`, `201` frames, `Using FBO format rgba8`, `Enabling dumb mode`): visually confirmed crisp full-color video frames via `grim` with **`HANGS=0`**!
  - Fixed Multitask close (`sway_kill_window_pid` sends Sway kill + `SIGTERM`/`SIGKILL` fallback; verified `yt_ui remaining after close: 0`).
  - Wired physical **Back (`XF86Back`)** to real in-app navigation (`/run/cat-s22flip-inject`: `alt-left` for browsers, `esc` for `ytc`/`RetroArch`/`mpv`, IPC `back` for native Rust apps) while physical **Home** always returns to Home.
  - Scaled Falkon up (`QT_SCALE_FACTOR=1.25`, `--force-device-scale-factor=1.25`, `DefaultFontSize=19`, `MinimumFontSize=14`, `DefaultZoomLevel=12`) and visually verified live via `grim`.
  - Updated `APKBUILD` (`pkgrel=7`), `scripts/deploy-shell.sh`, and `scripts/pmos-sync.sh`.

## Session 23 — 2026-12-02 (microSD Automount & exFAT/NTFS, Volume Hold-Repeat, OSK Auto-Popup/Dismiss Fix, Multitap `dial_mode` Escape, Regional Time & Timezone Settings)

- **External microSD Automount, exFAT/NTFS Support & Cross-FS Copy/Move (`cat-s22flip-sd-mount.sh`, `99-cat-s22flip.rules`, `ui_files.rs`, `cat-s22flip-usb-share.py`):**
  - Confirmed mainline `sdhci_msm 7864900.mmc` (`mmc1`) + `cd-gpios = <&tlmm 67 GPIO_ACTIVE_LOW>` is healthy (`gpio67: in high` when empty; previously verified UHS-I SDR104 55.3 GiB SDXC in `out/dmesg-mainline-1.txt`), while userspace lacked automount and exFAT/NTFS drivers.
  - Installed `fuse-exfat`, `exfatprogs`, and `ntfs-3g`, enabled `fuse` kernel module at boot (`/etc/modules-load.d/cats22-sd.conf`), and added udev automount rules (`mmcblk1*` add/remove) + `/usr/local/bin/cat-s22flip-sd-mount` mounting FAT32/exFAT/NTFS/ext4 read-write as `uid=10000,gid=10000` at `/media/sdcard` (with `/home/cat/SDCard` symlink while mounted).
  - Upgraded `ui_files.rs` with live `/proc/mounts` microSD detection (replacing static `/media/cdrom` bug), 6 shortcut pills (`Home | Pics | DLs | Data | SD | /`), and cross-filesystem `Move` (`m`/`x`) + `Copy` (`c`) + `Paste` (`v`) between internal storage and microSD; exposed `/media/sdcard` dynamically in `cat-s22flip-usb-share.py`.
- **Volume Hold-to-Repeat (`cat-s22flip-osd.sh`):**
  - Added token-guarded background hold-repeater (`320 ms` delay, `110 ms` repeat interval) on `vol-up-press`/`vol-down-press` while keeping single-tap `±5%` and simultaneous `Vol+ + Vol-` screenshot chord intact; verified live **`VOL_HOLD: 70% -> 60%`**.
- **Virtual Keyboard (`wvkbd-mobintl`) Auto-Popup Removal & Universal Back Dismiss (`sys.rs`, `sway.rs`, `ui_messages.rs`, `ui_contacts.rs`, `ui_shell.rs`, `ui_apps.rs`):**
  - Removed automatic `toggle_osk()` calls when tapping text boxes (OSK now opens ONLY on explicit `OSK` button / `SoftRight` and matches the active theme).
  - Added `hide_osk()` and wired physical **Back (`XF86Back`)** in `sway.rs` to dismiss `wvkbd-mobintl` first in any app (`OSK_BEFORE=1 -> OSK_AFTER_BACK=0` verified live), plus auto-hide on Home/tab/focus changes.
- **Physical Keypad Multitap Hardening (`cat-s22flip-multitap.py`, `cat-s22flip-browser.sh`, `sway.rs`):**
  - Fixed `dial_mode` (`123`) trapping the keypad to 1 physical digit per key after using Calculator/YouTube/RetroArch/Phone: long-press `#` (`>= 500 ms`) in `dial_mode` now escapes back to `abc`, `sway.rs` and `cat-s22flip-browser.sh` restore `abc` when switching out of dial/game apps, `COMMIT_TIMEOUT` raised to `0.90 s` with an `8 ms` settle gap after `KEY_BACKSPACE`, and key-repeat stays strictly limited to navigation + Backspace + Volume.
- **Regional Timezone & Auto/Manual Date & Time Settings (`cat-s22flip-time.sh`, `cat-s22flip-apk.sudoers`, `sys.rs`, `ui_shell.rs`):**
  - Built passwordless `/usr/local/bin/cat-s22flip-time` (`tz`, `auto on|off`, `sync`, `set`, `geoip`), added `sync_process_tz()` so musl `localtime_r` updates immediately on live timezone changes, and added `Date, Time & Region` inside `System` with Auto NTP toggle, GeoIP auto-detect, 25-region scrollable timezone picker, 12h/24h toggle, and manual Year/Month/Day/Hour/Minute editor.
  - Verified live on hardware: GeoIP auto-detection switched system & top bar clock immediately from GMT to local timezone (`CST -06:00`), visually verified live `System` and `Files` screenshots with **`HANGS=0`**.
  - Updated `APKBUILD` (`pkgrel=8`), `scripts/deploy-shell.sh`, and `scripts/pmos-sync.sh`.

## Session 24 — 2026-12-02 (Multitap Reset Root Fix, Blazing-Fast `pactl` Volume Hold, FreeJ2ME Launch Fix, Global Text/UI Scaling, 15 Themes, README Gallery & Privacy Audit)

- **Physical Keypad Multitap Root Fix (`cat-s22flip-multitap.py`, `sys.rs`):**
  - Root-caused repeated same-letter output (`aaa` instead of `a -> b -> c`): `ui_shell.rs` called `sync_input_mode()` on every keypress, writing `"abc\n"` to `/run/cat-s22flip-mode-req`, which caused `cat-s22flip-multitap.py::poll_mode_req()` to unconditionally call `reset_multitap()` every 40 ms even when already in `abc` mode.
  - Fixed `poll_mode_req()` to treat redundant `abc` requests in non-dial mode as a no-op (preserving active multitap state and manual `#` toggles), deduplicated `sys.rs::set_input_mode_req()` with a `Mutex<Option<String>>`, and added a `2 ms` press/release settle inside `tap_key()`.
- **Fast `pactl` Volume Hold-Repeat (`cat-s22flip-osd.sh`):**
  - Benchmarked `wpctl` (`~1.01 s` per call due to D-Bus RTKit retries) vs `pactl` (`0.03 s` — **33× faster**). Switched volume stepping to `pactl` (`0.18 s` hold delay, `7%` every `0.055 s`, non-blocking `dunstify &`), verified live **`FAST_PACTL_VOL_HOLD: 80% -> 59%` in `0.60 s`**.
- **FreeJ2ME-Plus Game Launch Root Fix (`ui_j2me.rs`):**
  - Root-caused three blockers on live `.jar` games: (1) missing `-Dfile.encoding=ISO_8859_1` caused `Libretro.java` to request a restart and sleep forever, (2) settings (`case 12`) were sent before jar load (`case 10`), and (3) `FJ2ME_LR_OPTS` was off by 1 token so `cfgtokens[42]` (`numsynths`) was `0`, throwing `ArrayIndexOutOfBoundsException: Index -1` in `Manager.prepareMediaEngine()`.
  - Fixed all three (`-Dfile.encoding=ISO_8859_1`, `-Xmx256m`, `11 -> 10 -> 12 -> 13` sequence, exact 44-token `opts` with `numsynths=1`); verified **Diamond Rush** rendering live full-color pixel graphics on screen (`docs/images/j2me-live.png`, `HANGS=0`).
- **Real Global Text/UI Scaling & 15 Themes (`gfx.rs`, `theme.rs`, `ui_shell.rs`, `sys.rs`, `cat-s22flip-browser.sh`, `APKBUILD` `pkgrel=9`):**
  - Added lock-free global `set_global_scale(text_mult, icon_mult)` in `gfx.rs` applied across all 12 native Rust apps (text + vector icons), Dunst notifications, `wvkbd` height, and Falkon (`QT_SCALE_FACTOR` + `DefaultFontSize`), expanding both `Text` (`Small..XXL`) and `UI Size` (`Compact..XXL`) to 5 levels.
  - Added 6 new handcrafted themes (**15 total**): `Nokia 3310`, `OLED Cyan`, `Cyberpunk 2077`, `GameBoy DMG`, `Solarized Dark`, and `Sunset Sakura`.
  - Packaged `cat-s22flip-camcap` in `APKBUILD` + `scripts/pmos-sync.sh` for 100% reproducible image builds.
- **Public Repository Preparation (`README.md`, `PLAN.md`, `.gitignore`, `docs/images/`):**
  - Rewrote `README.md` in English with 8 live on-device screenshots in `docs/images/`, complete hardware matrix, reproducible build steps, and Next Phase kernel roadmap (also recorded in `PLAN.md`).
  - Updated `.gitignore` to exclude `AGENTS.md` and private/local files, untracked `AGENTS.md`, and scrubbed device serial numbers, hardcoded test passwords, and local network/city strings from tracked files.

## Session 25 — 2026-12-02 (Green Mainline Kernel CI, Clean `pmbootstrap` Pre-Release Image `v0.1.0-alpha.1` & Publishing)

- **GitHub Actions Mainline Kernel & Shell CI Verified Live (`.github/workflows/ci.yml`, Run `#46838685378`):**
  - Published repository to `https://github.com/crisazas/cat-s22flip-linux` (`main`) with a two-job CI pipeline that cross-compiles both the static Rust shell + 5 MP camera C ISP (`1m 08s`) and the real Mainline Linux 7.0.0 `arm64` kernel + `qm215-cat-s22flip.dtb` + out-of-tree drivers + modules (`11m 37s`, verified `dtc` round-trip). Both jobs passed 100% green on first run.
- **Self-Contained `device-cat-s22flip` (`pkgrel=10`) & Clean Sway-Only `pmbootstrap` Image:**
  - Added `pmos/device-cat-s22flip/device-cat-s22flip.post-install` to automatically pin `/var/lib/tinydm/default-session.desktop -> /usr/share/wayland-sessions/sway-cat-s22flip.desktop`, enable required OpenRC services (`cat-s22flip-multitap`, `bluetooth`, `chronyd`, `local`, `modemmanager`, `networkmanager`, `rmtfs`, `seatd`, `tinydm`, `tqftpserv`), and disable `iio-sensor-proxy`.
  - Updated `pmos/device-cat-s22flip/APKBUILD` (`pkgrel=10`, `options="!check !archcheck !fhs !strip !tracedeps"` for `abuild 3.18.0`), added all runtime dependencies (`alsa-utils`, `bluez`, `bluez-openrc`, `chrony`, `chrony-openrc`, `curl`, `glib`, `libnotify`, `modemmanager`, `modemmanager-openrc`, `networkmanager`, `networkmanager-cli`, `pipewire`, `pipewire-pulse`, `polkit`, `pulseaudio-utils`, `python3`, `tzdata`, `v4l-utils`, `wireplumber`, `xdg-user-dirs`), packaged `50-cat-s22flip-logind.conf`, `50-cat-s22flip-modem.start`, `/etc/modules-load.d/cats22-sd.conf`, and `freej2me_plus-lr.jar`, renamed `sxmo_deviceprofile_cat,s22flip.sh` -> `sxmo_deviceprofile_cat_s22flip.sh` (comma forbidden by `abuild 3.18.0`), and updated `scripts/pmos-sync.sh` to emit basename `sha512sums`.
  - Switched `scripts/pmb.sh` from `ui = sxmo-de-sway` to pure `ui = sway` (eliminating Sxmo bloat and Alpine `edge`'s broken `yt-dlp` -> `py3-pycryptodomex` dependency).
  - Built pristine flashable image via `./scripts/pmb.sh -y install --no-firewall --password 147147` (`3.82 GiB` MBR image with `487M` `pmOS_boot` + `3.3G` `pmOS_root`, verified `/boot/vmlinuz`, `/boot/initramfs`, `/boot/qm215-cat-s22flip.dtb`, `/boot/extlinux/extlinux.conf`, `tinydm` symlink, OpenRC runlevels, binaries, and empty `/home/cat`).
- **Pre-Release `v0.1.0-alpha.1` Compressed Assets (`out/release-v0.1.0-alpha.1/`):**
  - `cat-s22flip-pmos-v0.1.0-alpha.1.img.xz` (`737 MB`, `xz -T0 -6`, `xz -t` OK, sha256 `dcb3c5ad...`)
  - `lk2nd-cat-s22flip-v0.1.0-alpha.1.img` (`504 KB`, sha256 `5b9a18b1...`)
  - `vbmeta-disabled-cat-s22flip.img` (`64 KB`, sha256 `f6435d87...`)
  - Verified `sha256sum -c SHA256SUMS` (`OK` on all three assets) and published as GitHub pre-release `v0.1.0-alpha.1`.







## Session 26 — 2026-12-02 (Standby Power Management, Powered-Off Charging, Brightness Restore Fix, Adreno `a306a` GDSC Recovery, Venus & Accelerometer Bringup Findings)

- **Idle Power Drain Root-Cause & Fix (`cat-s22flip-power.sh`, `cat-s22flip-lid-close`, `cat-s22flip-lid-open`, `cat-s22flip-apk.sudoers`):**
  - Measured live causes of overnight battery drain: (1) `/sys/power/suspend_stats/success` was `0` (lid-close and `swayidle` only blanked `DSI-1` without ever entering kernel suspend), (2) user `prefs.conf` had `perf_mode=1` pinning all 4 CPUs at `1.40 GHz` (`performance`) 24/7, (3) `wlan0` kept `power_save: off` while blanked, and (4) `swaymsg output DSI-1 power off` left `/sys/class/backlight/backlight/brightness` non-zero.
  - Verified live that QM215 TrustZone PSCIv1.0 does **not** support `cpu-idle-states` (`0x40000003`): forcing PSCI cpuidle in DT caused an early boot crash at `t = 0.256 s` (confirmed via `lk2nd` `fastboot oem ramoops console` and factory `cmdline` `lpm_levels.sleep_disabled=1`). Kept architectural WFI + real kernel `mem` (`s2idle`) suspend.
  - Added `/usr/local/bin/cat-s22flip-power` (`sleep-prep`, `wake-restore`, `suspend`) with sudoers NOPASSWD entry and updated `cat-s22flip-lid-close` / `cat-s22flip-lid-open` to explicitly zero WLED brightness, switch CPU to `schedutil` and GPU to `simple_ondemand`, enable `iw dev wlan0 set power_save on`, and enter kernel `mem` suspend on battery once cover clock finishes (skipping suspend when charging, playing PipeWire audio, in a voice call, or sharing USB).
  - Verified live on hardware: `iw dev wlan0 get power_save` transitions `on` -> `off`, `rtcwake -m mem -s 4` incremented `suspend_stats/success` `0 -> 1` and resumed cleanly with USB networking intact, and CPU governor runs `schedutil` (`perf_mode=0`).
- **Powered-Off Charging Mode (`cat-s22flip-charger.py`, `cat-s22flip-charger.initd`, `device-cat-s22flip.post-install`):**
  - Added early-boot OpenRC service `cat-s22flip-charger` (`before tinydm networkmanager modemmanager bluetooth wpa_supplicant`) that reads `androidboot.mode=charger` or PM8916 PON registers (`/sys/kernel/debug/regmap/0-00/registers`: `0x0808` `USB_CHG` bit `0x10` set, `KPDPWR_N`/`HARD_RESET`/`SMPL` `0x83` clear, `0x080a`/`0x080b` zero, `pm8916-lbc-chgr/online == 1`).
  - On pure cold USB-charger boot: switches CPUs to `powersave`, keeps main/keypad backlights off, displays battery % on the 1.44" outer cover screen on plug-in / short Power tap / lid flip, resumes normal OS boot on Power hold `>= 1.5 s`, and runs `os.sync()` + `poweroff -f` on charger unplug (preventing reboot/brownout).
  - Verified live on normal reboot: `rc-status default` shows `cat-s22flip-charger [ started ]` and `/usr/local/bin/cat-s22flip-charger --status` reported `charger_boot=0 reason=normal(pon1=0x11,w1=0x00,w2=0x00)` (correctly ignoring `USB_CHG | HARD_RESET`).
- **Exact Brightness Restore Fix (`ui/cat-s22flip-shell/src/sys.rs`, `cat-s22flip-lid-close`, `cat-s22flip-lid-open`):**
  - Root-caused brightness resetting to ~55% (`140/255`) on every wake: old `cat-s22flip-lid-open` checked `[ "$bl" -lt 25 ] && echo 140`.
  - Lowered `sys.rs::set_brightness()` floor from `20` to `8`, persisted exact raw brightness to `/tmp/cat-s22flip-saved-bl` and `~/.config/cat-s22flip/brightness`, and restored exact saved brightness across both `swaymsg output DSI-1 power on` passes.
  - Verified live on hardware: `set_bl=25 -> blanked_bl=0 saved_bl=25 -> restored_bl=25 -> post_suspend_bl=25`.
- **Adreno `a306a` Full GDSC Reset Recovery (`kernel/patches/08-drm-msm-a3xx-gdsc-recovery.patch`) & DMA-BUF System Heap (`kernel/cat-s22flip.config`):**
  - Implemented full `OXILI_GX_GDSC` power-collapse recovery in `a3xx_recover()` (`drivers/gpu/drm/msm/adreno/a3xx_gpu.c`): asserts `REG_A3XX_RBBM_SW_RESET_CMD`, disables runtime-PM autosuspend, drops `active_submits` + `recover_worker` runtime-PM references via `pm_runtime_put_sync()` to collapse `OXILI_GX_GDSC`, sleeps `10–15 ms`, resumes runtime PM, and re-initializes hardware via `msm_gpu_hw_init()`.
  - Enabled `CONFIG_DMABUF_HEAPS=y` and `CONFIG_DMABUF_HEAPS_SYSTEM=y`; verified `/dev/dma_heap/system` and `oxili_gx_gdsc` live on kernel `#15` (`HANGS=0`).
- **Qualcomm Venus (`qcom-venus`) & Accelerometer (`STK8BA50/58`) Hardware Measurements (`kernel/patches/09-media-qcom-venus-msm8917.patch`, `kernel/patches/10-iio-accel-stk8ba50-of.patch`, `kernel/qm215-cat-s22flip.dts`):**
  - Added `qcom,msm8917-venus` (`HFI_VERSION_3XX`, 3 factory clocks `"core", "iface", "bus"`, `venus.mdt`) driver support and `venus` DT node (`venus_mem` 4 MiB aligned at `0x8d000000`). Measured live: `qcom_scm_pas_supported(9)=1`, `venus.mdt` + `venus.b00..b04` load cleanly, `qcom_scm_pas_init_image` & `qcom_scm_pas_mem_setup` pass, but `qcom_scm_pas_auth_and_reset(9)` fails after `~11 ms` with `-22` (`-EINVAL`) in QM215 TrustZone. Left `&venus` `status = "disabled"` in DTB so failed probes do not leak `VENUS_GDSC` / clock refcounts (`venus_gdsc: off-0` verified live).
  - Extracted exact factory sensor wiring from `dumps/super.img.gz` (`sensor_def_qcomdev.conf`): Sensortek `stk8ba50/58` @ `0x18` and ALS/PS @ `0x48` on `i2c_bus = 4` (`blsp1_i2c4` `0x78b8000`). Added OF match table to `stk8ba50.c` (`CONFIG_STK8BA50=m`, `CONFIG_I2C_CHARDEV=m`). Live test confirmed `blsp1_i2c4` (disabled in factory DT `factory-dtb12.dtb` + `dtbo` Entry 27) is TZ/XPU-locked to Hexagon ADSP and hangs the bus if probed by Linux APPS. Removed `&blsp1_i2c4` from DTS. Verified via `qrtr-lookup` that ADSP (`Node 7`) already exposes **`Service 256` (`Sensor Manager service` / `SNS_SMGR`) on Port 1**; enabling ADSP accelerometer access requires an AP-side `sns-reg` (QMI service 271) registry daemon + `qcom_smgr` IIO bridge.
- **Packaging (`APKBUILD` `pkgrel=11`, `scripts/deploy-shell.sh`, `scripts/pmos-sync.sh`):**
  - Packaged `cat-s22flip-power.sh`, `cat-s22flip-charger.py`, and `cat-s22flip-charger.initd`, updated `device-cat-s22flip.post-install` to enable `cat-s22flip-charger` in OpenRC `default` runlevel, verified all patches `08..10` with `patch -R --dry-run`, `make ARCH=arm64 dtbs` + `dtc` round-trip, and `scripts/pmos-sync.sh`.

## 2026-12-02 — Session 27: `i2c-gpio` Accelerometer Auto-Rotation, Multi-Partition microSD Fix, FreeJ2ME Fullscreen & Exact Keypad, Cellular/SIM UI

- **I2C Accelerometer (`STK8BA58`) via `i2c-gpio` & Hardware Auto-Rotation (`kernel/qm215-cat-s22flip.dts`, `ui/cat-s22flip-shell/src/{sys.rs,theme.rs,ui_shell.rs}`):**
  - Confirmed via `fastboot oem ramoops console` that probing hardware `blsp1_i2c4` (`0x78b8000`) triggers an immediate TZ XPU reset at `t = 0.256 s`, whereas its physical TLMM pins `GPIO14` (SDA) and `GPIO15` (SCL) remain free `func0` GPIOs with external PCB I2C pull-ups.
  - Added `i2c_sensors: i2c-sensors` (`compatible = "i2c-gpio"`, `CONFIG_I2C_GPIO=y`) on `tlmm 14`/`15` with child `accelerometer@18 { compatible = "sensortek,stk8ba58", "sensortek,stk8ba50"; reg = <0x18>; };`.
  - Verified live on hardware: `i2c-gpio i2c-sensors: using lines 526 (SDA) and 527 (SCL)`, `i2cdetect -y -r 0` detects `0x18` (`UU`, bound to `stk8ba50`), `0x48` (ALS/PS), and `0x63`. `/sys/bus/iio/devices/iio:device1` (`stk8ba50`) reads live gravity (`x=16 y=-41 z=240`, `scale=0.038400`, ~`9.2 m/s²` flat).
  - Implemented `spawn_auto_rotate_watcher()` in `sys.rs` (550 ms poll when awake and `prefs.auto_rotate == true`, 2-sample hysteresis) and added `Auto` rotation cycling to Quick Settings (`Rotate: Auto` -> `0°` -> `90°` -> `180°` -> `270°` -> `Auto`).
- **Multi-Partition microSD Card Detection & Automount (`kernel/qm215-cat-s22flip.dts`, `cat-s22flip-sd-mount.sh`, `99-cat-s22flip.rules`, `sys.rs`):**
  - Added `aliases { mmc0 = &sdhc_1; mmc1 = &sdhc_2; serial0 = &blsp1_uart1; };` so internal eMMC is permanently `mmcblk0` and external microSD is permanently `mmcblk1`.
  - Root-caused microSD non-detection from factory DTBO overlay `out/dt/ovl/27.dts` (`qcom,board-id = <0x1000b 0x04>`, line 457): Cat S22 Flip wires `sdhc_2` card-detect as `cd-gpios = <&tlmm 67 GPIO_ACTIVE_HIGH>` (`0x00`), not `GPIO_ACTIVE_LOW` (`0x01`). Fixed `cd-gpios` in `kernel/qm215-cat-s22flip.dts`.
  - Hardened `cat-s22flip-sd-mount.sh` and `99-cat-s22flip.rules` to strictly match controller `7864900.mmc` (never touching internal eMMC `7824900.mmc`), mounting single-partition cards at `/media/sdcard` and multi-partition cards under `/media/sdcard/<LABEL|partN>` with `/home/cat/SDCard -> /media/sdcard`.
  - Verified live on inserted 55.3 GiB UHS-I SDR104 multi-partition SDXC card: `mmcblk1p1` -> `/media/sdcard/BOOT` (`vfat`, 68.7 MiB free), `mmcblk1p2` -> `/media/sdcard/root` (`ext4`, 4.1 GiB free), `mmcblk1p3` -> `/media/sdcard/EASYROMS` (`exfat/fuseblk`, 41.4 GiB free); `mmcblk0` (eMMC 14.7 GiB) untouched.
- **FreeJ2ME Fullscreen & Exact Cat S22 Flip Keypad Mapping (`cat-s22flip-multitap.py`, `wayland.rs`, `sway.rs`, `ui_j2me.rs`):**
  - Added raw 1:1 `"game"` passthrough mode in `cat-s22flip-multitap.py` for `0-9`, `*`, `#`, physical `C` (`KEY_BACKSPACE` -> J2ME `CLR` index `19`), D-pad, and `OK` with real press/hold/release events.
  - Added native `xdg_toplevel::set_fullscreen` / `unset_fullscreen` in `wayland.rs` plus `[app_id=cat-s22flip-j2me] fullscreen enable/disable` in `ui_j2me.rs`, hiding the `Layer::Top` status bar and removing the bottom `"L-Soft | OK | R-Soft | Exit"` strip so games render full `480×640` edge-to-edge.
  - Scoped Green Call (`--btn phone` -> `softleft` / `NOKIA_SOFT1`) and short-tap Red Hang-up (`--btn power-tap` -> `softright` / `NOKIA_SOFT2`) ONLY while `cat-s22flip-j2me` is focused and `/tmp/cat-s22flip-j2me.ingame` exists; physical `Back` exits the game cleanly and restores the status bar and `abc` mode.
  - Verified live on `snake_iii_155969.jar` (`fullscreen_mode: 1`, `grim` screenshot confirmed full `480×640` with zero bars, `--btn phone` / `--btn power-tap` stayed in-game, `--btn back` cleanly exited and restored `abc`, `HANGS=0`).
- **SIM & Cellular Network Management (`cat-s22flip-cellular.sh`, `50-cat-s22flip-modem.start`, `ui_shell.rs`, `sys.rs`, `cat-s22flip-apk.sudoers`, `APKBUILD` `pkgrel=12`):**
  - Built root helper `cat-s22flip-cellular` (`status`, `radio on|off`, `sim-reset`, `pin <PIN>`, `mode auto|lte|3g|2g`, `apn <apn>`, `data on|off`) and native **SIM & Cellular** panel accessible from `System -> SIM & Cellular` and from the `Phone` dialer status pill.
  - Updated `50-cat-s22flip-modem.start` to bring modem online at boot (`--dms-set-operating-mode=online`), and aligned `pm8937_l14` max voltage to `3050000 uV` without `regulator-always-on`.
  - **Measured live:** modem RF radio boots cleanly to `mode=online`, locks onto `Telcel 3G UMTS` (`MCC 334, MNC 20`) at `-67 dBm` (`80%` signal), IMEI intact. **Pending:** Slot 1 still reports `Card state: 'error: no-atr-received (3)'` (`gpio54: in high func1 pull up`, MPSS detects card presence and attempts reset but receives no ATR bytes — physical SIM orientation/seating/contact check needed on device) and `qcom_bam_dmux` `wwan0` netdev / `ModemManager` enumeration remains to be verified once a valid SIM ATR succeeds.
  - Verified `make ARCH=arm64 dtbs`, `dtc` round-trip, `scripts/build-shell.sh` (zero warnings), `scripts/pmos-sync.sh`, and backed up verified DTB to `/boot/qm215-cat-s22flip.dtb.bak`.

## 2026-12-02 — Session 28: `misc` BCB Boot Loop Fix, Live 4G LTE SIM Indicator, Auto-Rotation Fixes, Full Keypad Navigation in `Files` & `Clock`

- **`lk2nd` Boot Loop Root Cause & Fix (`misc` partition BCB):**
  - Diagnosed repeated boots into the `lk2nd` menu (`ramoops` empty, `/boot` `e2fsck -fn` clean): `/dev/disk/by-partlabel/misc` (`mmcblk0p27`) contained a stale `bootonce-bootloader` BCB string at offset `0x00..0x20`.
  - Dumped `misc` to `dumps/misc.img` (`sha256: 9017e7c77c741c3c30afc26ecb51c76805675224d0fc41d1d0fa086cafe3ea31`), appended to `dumps/SHA256SUMS` and verified with `sha256sum -c`, then zeroed bytes `0..32` of `misc`. Confirmed clean boot via `lk2nd` into Linux `#15` with all 3 microSD partitions (`/media/sdcard/{BOOT,root,EASYROMS}`), `stk8ba50` accelerometer (`x=14 y=-40 z=239`), and `0` GPU hangs.
- **Live 4G LTE SIM Registration & Top-Bar Signal Indicator (`ui/cat-s22flip-shell/src/{sys.rs,ui_bar.rs,ui_shell.rs}`):**
  - After re-seating the nano-SIM, `qmicli -d qrtr://0` reports `Card state: 'present'`, USIM `ready`, `Registration state: 'registered'` (`CS: attached`, `PS: attached`), **`4G LTE` `UNEFON` (`MCC 334, MNC 50`) at `-74..-79 dBm`**.
  - Added QMI fallback in `sys.rs` (`spawn_shell_poller` & `spawn_bar_poller`) and a live **4-bar cellular signal meter + `4G`/`3G`/`2G` badge** in `ui_bar.rs`, plus live carrier/signal readout in `Phone` (`UNEFON 4G LTE (-74 dBm)`) and Quick Settings (`UNEFON 4G >`); visually verified live via `grim`.
  - **Pending:** `qcom_bam_dmux` (`4080000.remoteproc:bam-dmux`, `dma:rx -> dma0chan5`) receives `0` BAM DMA interrupts (`GIC-0 194`), so `wwan0` netdev is not yet created and `ModemManager` rejects `qcom-soc` (`Failed to find a net port in the QMI modem`), blocking `mmcli` voice calls and mobile data until BAM-DMUX channel open is resolved.
- **Hardware Auto-Rotation Fixes (`sys.rs`, `ui_shell.rs`):**
  - Fixed inverted landscape directions in `sys.rs::accel_to_rotation()` (`x > 0 -> 270°`, `x < 0 -> 90°`) while keeping both vertical orientations (`0°`, `180°`) intact.
  - Separated Quick Settings into two independent tiles: **`Auto-Rot: ON/OFF`** (`toggle_auto_rotate`) and **`Rotate: 0°/90°/180°/270°`** (`cycle_manual_rotation`), plus a direct `SIM & Cell` tile.
- **Full Keypad Navigation in `Files` (`ui/cat-s22flip-shell/src/ui_files.rs`) & `Clock` + Real Alarm Editor (`ui/cat-s22flip-shell/src/ui_clock.rs`):**
  - Added zone-based D-pad + OK navigation (`Header`, `Shortcuts`, `List`, `Actions`) to `Files` so every button (`< Home`, `.Hidden`, `Home/Pics/DLs/Data/SD//`, file list, `Up/Move/Copy-Paste/BT/Del`) is reachable without touch.
  - Rewrote `Clock` (`ui_clock.rs`) with full keypad navigation across Header, Tabs (`Alarms/Timer/Stopwatch`), presets, and buttons, plus a real **Alarm Editor modal** (exact `00..23` hour and `00..59` minute via D-pad or 4-digit `HHMM` keypad entry, ON/OFF, Save/Delete), timezone-synced `local_ymd_hm()`, and background alarm monitoring in `spawn_bar_poller` (`dunstify` + haptic + sound + auto-open `--clock` even when Clock is closed).

## 2026-12-02 — Session 29: `qcom-smsm` / `bam-dmux` `wwan0` + ModemManager Fix, Calls/SMS/GPS Bringup, PM8916 RTC Closed-Lid Alarms, 21 Themes & 4 New Native Apps

- **Cellular Calls, SMS, `wwan0` & Hardware GNSS Root Cause & Fix (`50-cat-s22flip-modem.start`, `cat-s22flip-cellular.sh`, `sys.rs`):**
  - Root-caused missing `wwan0` netdev (`ModemManager`: `Failed to find a net port in the QMI modem`): `qcom-smsm` probes early (`0.25 s`) before `b011000.mailbox` (`apcs`), and `smsm_parse_mbox()` silently falls through `-EPROBE_DEFER` leaving `smsm->hosts[1].mbox_chan = NULL`, so `bam-dmux` never delivered outbound `pc`/`pc-ack` kicks to MPSS.
  - Added safe post-boot `smsm` rebind + `bam-dmux` runtime resume sequence to `50-cat-s22flip-modem.start` and `cat-s22flip-cellular.sh` (`sim-reset`).
  - **Measured live:** `bam-dmux` received `pc ack` in `0.118 ms`, opened channel 1 (`GIC-0 194 bam_dma` IRQ fired, `wwan0` raw-IP netdev registered), and `ModemManager` enumerated `/org/freedesktop/ModemManager1/Modem/1` (`qcom-soc`, ports `qrtr0 (qmi), wwan0 (net), wwan0at0 (at), wwan0at1 (at)`, `state: registered`, `lte`, `home`, `packet service state: attached`).
  - Verified live non-root `mmcli` voice call creation/deletion (`--voice-create-call` / `--voice-delete-call`), SMS messaging status (`sm, me`), and fixed `sys.rs::modem_dial()` to both start outgoing calls (`mmcli -m any -o <CID> --start`) and accept incoming `ringing-in` calls (`--accept`), plus background incoming-call polling in `spawn_bar_poller`.
  - **Verified live hardware GNSS:** `mmcli -m any --location-enable-3gpp --location-enable-gps-raw --location-enable-gps-nmea --location-set-gps-refresh-rate=2` outputs live NMEA sentences (`$GPGGA`, `$GPRMC`, `$GPGSA`, `$GPVTG`) and 3GPP cell info (`MCC 334, MNC 050`), with A-GPS XTRA support.
  - **Note / pending for voice audio:** `aplay -l` exposes `MultiMedia1/2/3` (`q6voiced` installed); wiring the QDSP6 `CS-Voice` DAI link in DT/UCM2 remains pending for in-ear voice call audio routing.
- **Closed-Lid / Suspend-Safe PM8916 RTC Alarms & Full Customization (`cat-s22flip-alarm.sh`, `cat-s22flip-lid-close`, `cat-s22flip-apk.sudoers`, `ui_clock.rs`, `cover.rs`, `sys.rs`):**
  - Built root alarm & wake engine `cat-s22flip-alarm` (`sync`, `status`, `check-due`, `ring`, `preview`, `snooze`, `stop`) computing relative `rtc0` delta (`since_epoch + delta`) so `/sys/class/rtc/rtc0/wakealarm` arms accurately even when PM8916 RTC counts from 1970 independently of NTP wall time.
  - Hooked `cat-s22flip-lid-close` to arm RTC before suspend, never suspend while ringing, and immediately call `cat-s22flip-alarm check-due` upon wake; added bold `"ALARM!"` face to `cover.rs` for the 1.44" outer cover screen when the lid is closed.
  - Upgraded `ui_clock.rs` with Alert Modes (`Sound + Vib`, `Sound Only`, `Vibrate Only`), 5 synthesized built-in melodies (`Classic Bell`, `Digital Beep`, `Morning Chime`, `Retro 8-Bit`, `Radar Pulse`), an in-app **Audio File Picker** scanning `~/Music`, `~/Downloads`, `~/Recordings`, `~/Storage`, and `/media/sdcard`, live `Test Sound / Vib` preview, live `RTC Wake Armed` status bar, and `Snooze +5m` / `Dismiss` overlay.
  - **Measured live:** `cat-s22flip-alarm sync` armed `rtc0/wakealarm` accurately (`rtc0 now=1921 -> wakealarm=1927` for `+6s` test and `39024` for `07:45` alarm), synthesized `chime.wav` (`100 KB`), and `rtcwake -m freeze -s 3` woke cleanly from kernel `s2idle` on `/dev/rtc0`.
- **Green Call Direct Dialing & Deeper Personalization (`sway.rs`, `theme.rs`, `ui_shell.rs`):**
  - Pressing physical Green Call while already in the Dialer (`Tab::Phone`) sends `"phone-call"` IPC to immediately dial the entered number (or answer a ringing incoming call).
  - Expanded `theme.rs` from 15 to **21 themes** (added `CAT Industrial`, `Gruvbox Retro`, `Dracula Night`, `Nordic Frost`, `Warm Espresso`, `Desert Sunset`) and upgraded `Themes & Style` to a 2×6 (12-option) personalization panel adding **Custom Accent Override** (7 colors), **Background Pattern** (`Solid / Grid / Dots / Scanline`), and **Border Weight** (`Normal / Bold`).
- **4 New Native Mobile Apps (`ui_maps.rs`, `ui_notes.rs`, `ui_recorder.rs`, `ui_sensors.rs`, `APKBUILD` `pkgrel=13`):**
  - **Maps & GPS (`--maps`, WS 18):** OpenStreetMap 256×256 tile renderer with offline disk cache (`~/.cache/cat-s22flip/maptiles`), live ModemManager GNSS NMEA telemetry + A-GPS XTRA inject, Nominatim place search, D-pad/touch pan & `*`/`#` zoom.
  - **Notes (`--notes`, WS 19):** Native UTF-8 memo editor backed by `~/Notes/` with keypad multitap & OSK support.
  - **Voice Recorder (`--recorder`, WS 20):** Real PipeWire (`pw-record` / `pw-play`) microphone recorder saving to `~/Recordings/` (directly selectable as custom Alarm Tones).
  - **Sensors & Level (`--sensors`, WS 21):** Live `STK8BA58` I2C 2D bullseye spirit level (`Roll/Pitch/G`, zero calibration) plus live battery voltage, CPU clock/thermal, RAM, and GNSS readout.
  - Built release `cat-s22flip-shell` (`2.4 MB`, zero warnings), deployed via `scripts/deploy-shell.sh`, synced `scripts/pmos-sync.sh`, and visually verified `Themes & Style`, `Clock`, `Maps & GPS`, `Sensors & Level`, and `Voice Recorder` via live `grim` captures (`HANGS=0`).

## 2026-12-02 — Session 30: Live In-Call Controls UI, Clean Transient OSD & Incoming SMS Alerts, Maps/Sensors/App-Focus Fixes, Customizable Home Grids/Organizer/Icons & Clean-Install Reproducibility Audit

- **Live In-Call Controls UI (`ui/cat-s22flip-shell/src/{sys.rs,ui_shell.rs}`):**
  - Added `ActiveCall` tracking with a dedicated 1.2 s ModemManager voice-call poller (`poll_active_call`), contact lookup (`lookup_contact_name`), `call_answer()`, `call_send_dtmf()`, `call_toggle_mic_mute()`, `call_start_record()` / `call_stop_record()` (`arecord` WAV to `~/Recordings/call-*.wav`), and immediate state updates on `modem_dial()` / `modem_hangup()`.
  - Built full in-call screen in `Tab::Phone` (`draw_active_call`, `handle_active_call_tap`, `handle_active_call_key`): Answer / Decline for incoming `ringing-in` calls, and Speaker / Mute Mic / Record Call / DTMF Keypad / Hang Up + live `MM:SS` duration timer for active/dialing calls, navigable by both touch and D-pad.
- **Transient Volume OSD, Live Incoming SMS Notifications & Clean Notification Center (`cat-s22flip-osd.sh`, `dunstrc`, `theme.rs`, `ui_notifs.rs`, `sys.rs`):**
  - Tagged Volume/Flashlight popups with `dunstify -a "OSD" -h int:transient:1`, added `[osd_transient] appname = "OSD" / history_ignore = yes` to `dunstrc` and `Prefs::sync_dunst_theme()`, filtered OSD entries in `ui_notifs.rs`, and completely removed the `"Send Test Alert"` button.
  - Added incoming SMS monitoring (`check_incoming_sms` in `spawn_bar_poller`, persisted seen IDs in `/tmp/cat-s22flip-seen-sms.ids`) that dispatches real `dunstify -a Messages "SMS: <sender>" "<body>"` + haptic + chime notifications; tapping/OK on SMS/Phone alerts opens `--messages` or `Phone`.
  - **Measured live:** `dunstctl history-clear && cat-s22flip-osd vol-up && dunstctl history` returned `data: [ [] ]` (0 sticky Volume entries); `grim` confirmed clean `Alerts (0)` without any test button.
- **Fixed Foreground Focus for New Native Apps, Online Maps Tiles & Live `STK8BA58` Level (`ui_apps.rs`, `sway.conf`, `ui_maps.rs`, `ui_sensors.rs`, `lk2nd`):**
  - Added `--maps`, `--notes`, `--recorder`, and `--sensors` to `ui_apps.rs::launch_desktop_exec()` (`sway_launch_or_focus`) and added `for_window [app_id="^cat-s22flip-(...)$"] focus` in `sway.conf`; verified live via `grim` that all four apps open directly in foreground focus.
  - Upgraded `ui_maps.rs` with CartoDB Voyager fallback alongside OpenStreetMap, automatic 5 s retry of failed tiles & IP geolocation once network connects, clear offline banner, and clean HUD spacing; verified live full-color street tiles loaded over Wi-Fi (`v15-maps.png`, 186 KB, `HTTP/2 200` on OSM & CartoDB) alongside active GNSS + Cell ID (`334-050`).
  - Root-caused `Sensors & Level` stuck at `0.00 / 0.00 / 1.00 g` and `lk2nd` fastboot menu loop: `lk2nd` partition still held debug `lk2nd-v2-fb.img` and phone was still running recovery kernel `#14` (pre-`stk8ba50`). Verified `dumps/SHA256SUMS` (12/12 `OK`), flashed auto-booting `out/lk2nd/lk2nd-v2.img` to `lk2nd`, and confirmed autonomous cold boot into **Linux 7.0.0 `#15`**:
    - `iio:device1: stk8ba50 x=13 y=-39 z=238 scale=0.038400` (`Roll +2.7°  Pitch -8.9°  0.93 g`, live bubble + `CPU 51°C` verified via `grim`).
    - `wwan0` + `ModemManager` auto-registered on cold boot (`state: registered`, `lte`, `47%`, `AT&T 334050`, `packet service state: attached`) and `wlan0` auto-connected (`0` GPU hangs).
    - Rebuilt clean `qm215-cat-s22flip.dtb` (`52,108` bytes, `dtc` round-trip verified) and refreshed `out/boot-recover-pmos.img` from kernel `#15`.
- **Customizable Home Grid, App Organizer, Dedicated Vector Icons & Icon Styles/Shapes (`theme.rs`, `gfx.rs`, `ui_shell.rs`):**
  - Replaced static 12-app Home array with persisted `~/.config/cat-s22flip/home_apps.tsv` containing all **18 native apps** paginated across customizable grids (**`1×1`, `2×2`, `3×3`, `3×4`, `4×4`**).
  - Built `QuickSub::HomeEdit` (`My Home` reorder `Up/Dn`, `Hide/Show`, `Del`, `Reset` + `+ Add App` scanner for all installed system `.desktop` apps), accessible from Home `Edit` and `Themes & Style -> Home Apps`.
  - Added dedicated vector icons in `gfx.rs` for every app (`camera`, `phone`, `messages`, `maps`, `browser`, `youtube`, `files`, `gallery`, `clock`, `contacts`, `notes`, `recorder`, `sensors`, `calc`, `retroarch`, `j2me`, `terminal`, `apps`, `music`, `bell`, `settings`) plus **5 icon shapes** (`Circle`, `Squircle`, `Square`, `Hexagon`, `Minimal`) and **5 icon styles** (`Glow`, `Solid`, `Outline`, `Mono`, `Glass`); visually verified live on hardware across `3×4` Circle/Glow, `2×2` Squircle/Solid, `4×4` Hexagon/Outline, and `1×1` Circle/Glass (`0` warnings, `0` GPU hangs).
- **Clean-Install Reproducibility Audit (`pmos/device-cat-s22flip/APKBUILD` `pkgrel=14`, `device-cat-s22flip.post-install`, `pmos/linux-postmarketos-cat-s22flip/APKBUILD` `pkgrel=3`, `scripts/pmos-sync.sh`):**
  - Audited every live file, OpenRC runlevel service, and package on the working device against `APKBUILD` and `post-install`. Added all 21 missing runtime dependencies (`adwaita-fonts`, `alsa-plugins-pulse`, `callaudiod`, `dbus-x11`, `elogind`, `elogind-openrc`, `msm-modem-uim-selection`, `msm-modem-uim-selection-openrc`, `networkmanager-openrc`, `networkmanager-wifi`, `pipewire-tools`, `polkit-elogind`, `rmtfs-udev`, `seatd`, `seatd-openrc`, `sudo`, `tinydm`, `tinydm-openrc`, `wpa_supplicant`, `wpa_supplicant-openrc`, `yt-dlp`), enabled `dbus`, `elogind`, `msm-modem-uim-selection`, and `wpa_supplicant` in `device-cat-s22flip.post-install`, and synced `pmaports` with `scripts/pmos-sync.sh` (ready for clean `pmbootstrap install` image build).

## 2026-12-03 — Session 31: Swipeable Home (No Footer), Full-Screen Scrollable Pull-Down Quick Shade + Dedicated Settings App, Animation Styles, QDSP6 CS-Voice Hardware Call Audio, BeaconDB Maps & Notes/OSD Fixes

- **QDSP6 `CS-Voice` Hardware Call Audio, Active-Call Persistence & CSFB Diagnostics (`kernel/qm215-cat-s22flip.dts`, `cat-s22flip-voice-audio.py`, `sys.rs`, `ui_bar.rs`, `ui_shell.rs`):**
  - Diagnosed `*264` vs `*611` live over UNEFON/AT&T MX (`MCC 334, MNC 050`): `*264` (Telcel short code) is rejected by the carrier after CSFB (`umts`), whereas `*611` transitions `lte -> umts` CSFB and connects live to `state: active`. Confirmed `qmicli --imsa-get-ims-registration-status` returns `InvalidOperation` (no open-source Qualcomm `imsdaemon` SIP stack / VoLTE IMS on mainline Linux; voice uses automatic 3G UMTS CSFB).
  - Enabled QDSP6 voice services (`q6mvm` with `q6voicedai`, `q6cvs`, `q6cvp`, and `CS-Voice` frontend3 DAI link) in `kernel/qm215-cat-s22flip.dts`; compiled (`52,452` bytes) and `dtc -I dtb -O dts` round-trip verified.
  - **Measured live after reboot:** `aplay -l` and `arecord -l` expose `card 0: cats22flip, device 3: CS-Voice`, `lsmod` loads `q6voice_dai`, `q6voice`, `q6mvm`, `q6cvp`, `q6cvs`, and `amixer -c 0 controls` exposes `PRI_MI2S_RX Voice Mixer CS-Voice`, `QUIN_MI2S_RX Voice Mixer CS-Voice`, and `CS-Voice Capture Mixer TERT_MI2S_TX`.
  - Discovered `CS-Voice` is a hostless PCM (`aplay`/`arecord` `write()`/`read()` return `-EINVAL`); wrote `cat-s22flip-voice-audio.py` using `libasound.so.2` (`stop_threshold = boundary`, `start_threshold = 0`, `snd_pcm_prepare` + `snd_pcm_start`) with live `SIGUSR1` (Earpiece) / `SIGUSR2` (Speaker) routing and clean `SIGTERM` teardown.
  - **Measured live during `*611` call:** `/proc/asound/card0/pcm3p/sub0/status` and `pcm3c/sub0/status` both entered `state: RUNNING` automatically during the call and returned to `closed` on hangup (`0` GPU hangs). Added bright green `CALL <number>` return-to-call banner to `ui_bar.rs` (visually verified via `grim` `v-call-banner.png`) so minimizing a call never loses it.
- **Home Screen Redesign, Separate Full-Screen Pull-Down Quick Shade, Classic Quick Tab, Dedicated Settings App & System Animation Styles (`theme.rs`, `ui_shell.rs`, `ui_bar.rs`, `sway.rs`, `ui_apps.rs`):**
  - Removed the `< Prev | Page X/Y | Next > | Edit` footer completely from Home; Home apps now scroll smoothly via touch drag or D-pad with configurable **Vertical scroll** (default, right-edge scrollbar thumb) or **Horizontal swipe** (centered page dots) in Settings.
  - Built a dedicated **`Settings` app** (`QuickSub::SettingsHub`, icon on Home + `cat-s22flip-settings.desktop`) grouping `Themes, Icons & Grid`, `Home Apps Organizer`, `Wi-Fi Networks`, `Bluetooth Devices`, `SIM, Cellular & Data`, `Outer Cover Screen`, `Date, Time & Region`, and `System & Power`.
  - Split Quick Settings into two clean experiences:
    1. **Full-Screen Scrollable Pull-Down Shade (`quick-shade`)**: invoked by pulling/tapping the top bar or pressing the hardware Quick button, slides top-down without the bottom navigation bar, scrolls smoothly via finger drag or D-pad through Brightness, Volume, Audio Output, `Wi-Fi | Mobile Data | Bluetooth`, `Flashlight | Keys Light`, `Auto-Rot | Rotate`, `Performance | Mode`, and the full live **`ALERTS`** panel (`DND | Clear | All>`).
    2. **Classic `Quick` Tab**: remains in the fixed bottom bar (`Home | Quick | Phone | System`) with its classic left-to-right slide animation.
  - Added **6 customizable system animation styles** (`Smooth`, `Snappy`, `Spring` damped overshoot physics, `Gentle`, `Minimal`, `Off`) persisted in `prefs.conf` (`anim_style=`) and selectable with live preview under `Settings -> Themes, Icons & Grid`.
- **Maps `#` Zoom + BeaconDB Indoor Geolocation, Notes Layout Fix & Stuck Volume OSD Root-Cause Fix (`ui_maps.rs`, `ui_notes.rs`, `cat-s22flip-osd.sh`, `sway-cat-s22flip-session`):**
  - Fixed `#` zoom in `ui_maps.rs` by switching multitap to `dial` (`123`) while browsing the map (verified `123` indicator in `test-maps.png`), and added **BeaconDB (`https://api.beacondb.net/v1/geolocate`)** Cell+Wi-Fi geolocation alongside live GNSS NMEA + A-GPS XTRA (live-verified `50 m` indoor accuracy from serving LTE tower).
  - Fixed broken `Notes` editor (`ui_notes.rs`) with font-measured line wrapping (`wrap_lines_measured`), scaled line height for Large/XL/XXL text, D-pad navigable bottom action bar (`Save | Enter | OSK | Delete`), and live `"Saved!"` status pill.
  - Root-caused sticky `Volume 0%` OSD overlay: `spawn_vol_repeater` in `cat-s22flip-osd.sh` had an uncapped `while` loop if a volume key-release was missed. Capped repeater to 22 steps, added 0%/100% bounds exit, and cleared stale `/tmp/cat-s22flip-vol-*` on session start (`dunstify_count=0`).
- **Build, Verification & Clean-Install Sync (`APKBUILD` `pkgrel=15`, `linux-postmarketos-cat-s22flip` `pkgrel=4`):**
  - Built release `cat-s22flip-shell` (`2.6 MB`, 0 warnings), deployed via `scripts/deploy-shell.sh`, visually verified Home, Pull-Down Shade, Classic Quick Tab, Settings Hub, Themes & Style, Maps, Notes, and in-call top-bar banner via live `grim` screenshots (`0` GPU hangs), and synced `pmaports` via `scripts/pmos-sync.sh`.

## 2026-12-03 — Session 32: Keyless IPv4-First Maps, IPv6-Aware Mobile Data Toggle, CS-Voice Live Earpiece/Speaker Rebind, Fast Offline-Charger Wake, 33 Trademark-Safe Themes + 8 Icon Packs & Split Personalization Studio

- **Maps `"API KEY REQUIRED"` Fix (`ui/cat-s22flip-shell/src/ui_maps.rs`):**
  - Root-caused `"API KEY REQUIRED"` tiles: `tile.openstreetmap.org` timed out over carrier IPv6 captive route and fell back to `a.basemaps.cartocdn.com`, which now serves a 2,049-byte `"API KEY REQUIRED"` placeholder PNG.
  - Replaced CartoDB with keyless OpenStreetMap PNG mirrors (`tile.openstreetmap.org`, `a.tile.openstreetmap.fr/hot`, `tile.openstreetmap.de`), enforced `-4` (IPv4-first) on `curl` tile/BeaconDB/IP-geo fetches, and auto-purged legacy 2,049-byte placeholder tiles from `~/.cache/cat-s22flip/maptiles/`.
  - **Measured live:** `curl -4` returned `HTTP 200` (`11,415` bytes) on OSM; live `grim` capture (`v2-maps.png`, `207 KB`) verified full-color street tiles + BeaconDB `Cell/Wi-Fi ~50m` pin + `123` (`dial`) mode for `#` zoom.
- **Mobile Data Toggle & IPv6-Only Carrier Detection (`cat-s22flip-cellular.sh`, `ui/cat-s22flip-shell/src/sys.rs`):**
  - Root-caused non-responsive `Data` toggle: `sys.rs` checked only IPv4 (`ip -4 addr show wwan0`), always evaluating `false` on IPv6-only carriers (AT&T/UNEFON MX), while `cat-s22flip-cellular.sh` defaulted APN to `internet.itelcel.com` and left `nmcli radio wwan` / `autoconnect` enabled on `data off`.
  - Added MCC/MNC carrier APN auto-detection, wired `nmcli radio wwan on/off` + `connection.autoconnect yes/no`, and updated `is_mobile_data_live()` to check `nmcli radio wwan`, `gsm:connected`, and IPv4/global IPv6 addresses.
  - **Measured live:** `cat-s22flip-cellular data off` -> `nmcli radio wwan = disabled`; `data on` -> `enabled` + `gsm:connected` + `Data ON UNEFON 4G LTE` rendered live in Quick Shade (`v2-shade.png`).
- **QDSP6 `CS-Voice` Live Earpiece ↔ Speaker Switching (`cat-s22flip-voice-audio.py`):**
  - Root-caused silent speaker switching: `q6cvp_session_create()` binds `rx_port` only at `snd_pcm_open()`, so updating mixers via `SIGUSR1`/`SIGUSR2` without reopening `hw:0,3` never started `QUINARY_MI2S_RX` or the `AW88194A` speaker amp, and competing `MultiMedia1/2/3` media mixers stayed connected.
  - Updated `cat-s22flip-voice-audio.py` to disconnect `MultiMedia1/2/3` mixers during active calls (restoring them on exit), set high voice gains (`RX1 Digital Volume = 96`, `Speaker Playback Volume = 96`), and close/reopen `hw:0,3` on `SIGUSR1`/`SIGUSR2`.
  - **Measured live:** `ear_pcm3p/c = state: RUNNING` -> `kill -USR2` -> `spk_pcm3p/c = state: RUNNING` with kernel `aw88194 2-0034: speaker amp started (SYSST=0x43d5 WDT=0x0074)` -> `SIGTERM` -> `closed`.
- **Offline Charging Wake Feedback (`cat-s22flip-charger.py`):**
  - Lowered Power-hold boot threshold from `1.5s` to `0.8s` with immediate keypad LED illumination on press and haptic + main backlight restore on boot continuation so powering on while plugged in never looks unresponsive.
- **33 Trademark-Safe Themes, 8 Icon Packs, Split Themes vs Personalization Studio, Auto-Populated Home Apps & Transparent Shade Handle (`theme.rs`, `gfx.rs`, `ui_shell.rs`):**
  - Renamed trademarked theme names (`Brick 2000 LCD`, `Pocket DMG-89`, `Neon 2077`, `Rugged Yellow`) and added 12 new inspired themes for both Main and Outer Cover screens (`Liquid Glass`, `Frutiger Aero`, `Skeuo 2010`, `Flat Obsidian`, `Classic 95`, `Bliss Meadow`, `Aero Glass 7`, `Series 60 Blue`, `Xeno Mothership`, `Vapor Miami`, `Swiss E-Ink`, `Holo Dark 2012` — **33 themes total**).
  - Added **8 mixable Icon Packs** (`Auto (Theme)`, `Classic Gloss`, `Liquid Crystal`, `Frutiger Bubble`, `Retro 95`, `Series Metal`, `Xeno Neon`, `Minimal Ink`) in `gfx.rs::draw_icon_badge()`.
  - Split `Settings` into a spacious 7-card **Themes** gallery (`QuickSub::Themes`) and a dedicated 2×8 **Personalization** mix-and-match studio (`QuickSub::Customize`) with a one-tap `Defaults` reset.
  - Removed the text/bar from the Pull-Down Quick Shade bottom handle (leaving only a sleek centered pill line over transparent space) and auto-merged all newly installed `.desktop` apps onto Home by default (tracking user removals in `home_removed.txt`).
  - Built release `cat-s22flip-shell` (`2.6 MB`, 0 warnings), deployed via `scripts/deploy-shell.sh`, visually verified via `grim` (`GPU_HANGS=0`), bumped `device-cat-s22flip` to `pkgrel=16`, and synced `pmaports` via `scripts/pmos-sync.sh`.


## 2026-12-03 — Session 33: Live QDSP6 `VoiceMMode1` Call Audio Fix + Hardware Call Volume, Call History, 4 BlackBerry Themes & Classic Icons, `STK3310` In-Call Ear Guard, Optional Privacy Lock Screen & 4-Panel Multi-Variant Support

- **Cellular Voice Call Audio Breakthrough (`kernel/patches/11-q6voice-voicemmode1.patch`, `cat-s22flip-voice-audio.py`, `cat-s22flip-osd.sh`):**
  - Root-caused silent cellular calls despite `CS-Voice` `RUNNING`: stock QM215 Android (`audio_platform_info.xml` from `dumps/super.img.gz`) attaches multimode calls to `USECASE_VOICEMMODE1_CALL` (`"11C05000"`) via `q6mvm` on `APR_DOMAIN_ADSP` (`4:9`), AND Qualcomm MVM matches variable-length session names using `pkt_size - APR_HDR_SIZE` (`28` bytes exact without trailing NUL padding, whereas upstream `q6mvm.c` sent `sizeof(cmd) = 40`).
  - Updated `q6mvm.c` to open `"11C05000"` with exact `pkt_size = APR_HDR_SIZE + len` (`28`), kept `q6mvm` on `lpass` (`4:9`, since `APR_DOMAIN_MODEM` `3:9` returns `error 22` = `APR_ENOSERVICE`), and wired live in-call hardware volume buttons (`cat-s22flip-osd.sh` -> `amixer cset name="Speaker Playback Volume"` / `name="RX1 Digital Volume"` persisted in `~/.config/cat-s22flip/call_vol`).
  - **Measured live on real `*611` speaker call:** acoustic microphone RMS jumped from `rms=10, peak=44` (silence) to **`rms=1102, peak=7596`** (`MVM session '11C05000' pkt_size=28 handle=39`, `aw88194 SYSST=0x77d5`), and `amixer -c 0 cget` confirmed live hardware volume control (`Speaker Playback Volume` / `RX1 Digital Volume`).
  - **Initial-attach CSFB race fix (`cat-s22flip-voice-audio.py`):** Live call `dmesg` showed `command 0x110ff failed with error 2` during the first `0.75 s` of dialing while the modem completes `4G LTE -> 3G UMTS` CSFB before creating `"11C05000"`, causing the old 5-try startup loop to give up until the user toggled Speaker -> Earpiece. Updated `cat-s22flip-voice-audio.py` to retry `open_pair()` cleanly every `0.40 s` while `p_play`/`p_cap` are unattached (plus explicit `RX1 Mute = 0`) so earpiece audio attaches automatically as soon as CSFB completes.
- **Unified 4-Panel Multi-Variant Display Driver, `lk2nd` MTP/QRD Update & RAM-Bootable Variant Test Image (`kernel/drivers/panel-cat-s22flip-st7701s.c`, `kernel/qm215-cat-s22flip.dts`, `kernel/cat-s22flip.config`, `boot/lk2nd-cat-s22flip-panels.patch`, `boot/qm215-qrd.dts`, `scripts/mk-boot-test.sh`):**
  - Parsed all 4 factory DSI panels byte-for-byte from `out/dt-live/soc/qcom,mdss_mdp@1a00000/` respecting exact MIPI DSI packet types (`0x05`, `0x15`, `0x29`, `0x39`), waits, reset sequences, and exact 60 Hz pixel clocks:
    - `st7701s_vga` (`480×640`, `720×770`, `33264 kHz`, reset `[120, 120, 120]`, `on=45`, `off=2`)
    - `jd9161z_boe_ips` (`480×640`, `720×680`, `29376 kHz`, reset `[120, 120, 120]`, `on=23`, `off=2`)
    - `gc9503v_jutai_vga` (`480×640`, `720×770`, `33264 kHz`, reset `[10, 10, 120]`, `on=44`, `off=33`)
    - `rouxian_st7701s_boe` (`480×640`, `720×770`, `33264 kHz`, reset `[120, 120, 120]`, `on=44`, `off=2`)
  - Unified `panel-cat-s22flip-st7701s.c` into a built-in (`CONFIG_DRM_PANEL_CAT_S22FLIP_ST7701S=y`) 4-panel table with dual auto-detection (DTB `compatible` patched by `lk2nd` + `mdss_mdp.panel=...` from `/chosen/bootargs` and `saved_command_line` + `st7701s_vga` fallback) logging detected panel and `0x0a` power mode.
  - Updated `lk2nd` for both `QM215` MTP and QRD (`boot/qm215-qrd.dts`, `boot/lk2nd-cat-s22flip-panels.patch`) with direct Android Boot Header v2 panel compatible patching in `lk2nd/device/panel.c` (`out/lk2nd/lk2nd-v2.img`, `516,096` bytes, `sha256: eba17fca68db024bf88c2200136df5973d48ad5187141f10928c44082c74ae15`).
  - Added clear unrecognized Chip ID variant diagnostics in `kernel/drivers/gc02m2.c` (expected `0x02f0`, notes possible `GC02M1`) and `kernel/drivers/aw88194.c` (expected `0x1806`, notes possible `AW883xx`).
  - **Measured live on `st7701s_vga` unit:** `Cat S22 Flip panel selected: st7701s_vga (480x640@60Hz clock=33264kHz)`, `st7701s_vga: power mode (0x0a) = 0x9c` on initial boot AND again at `t=256.05s` after full `DSI-1` DPMS off/on resume (`0` GPU hangs), `aw88194 chipid=0x1806 pid=0x03`, `gc02m2 chip_id=0x02f0`.
  - Built self-contained RAM-bootable variant test image `out/boot-test-variants.img` (`17,696,768` bytes, `sha256: c61c359da5b41925dc59126694cbb9e23ac9a890ad36c84b1a8266f5a15a2176`) via `scripts/mk-boot-test.sh` for non-destructive `fastboot boot` testing on other hardware batches.
- **Hardware `STK3310`/`STK3335` Proximity & Light Sensor + In-Call Ear Guard (`kernel/qm215-cat-s22flip.dts`, `kernel/cat-s22flip.config`, `sys.rs`, `ui_shell.rs`):**
  - Enabled `CONFIG_STK3310=m` and bound `proximity@48 { compatible = "sensortek,stk3335", "sensortek,stk3310"; reg = <0x48>; };` under `i2c_sensors`.
  - **Measured live:** `/sys/bus/iio/devices/iio:device2` (`stk3310`) bound cleanly on first boot (`in_illuminance_raw = 7`, `in_proximity_raw = 10`, `scale = 0.100000`).
  - Wired `CallUiState::poll_ear_guard()` to blank the display and suppress cheek/ear touch events during active handset (non-speaker) calls, waking immediately on far reading or hardware keypress.
- **Optional Privacy Lock Screen, Call History, 4 BlackBerry Themes, Classic Icons, Bidirectional Personalization & Compact Empty Shade (`lock.rs`, `theme.rs`, `gfx.rs`, `sys.rs`, `ui_shell.rs`, `cat-s22flip-lid-open`):**
  - Added pure-Rust SHA-256 Lock Screen (`lock.rs`, `Settings -> Security & Lock Screen`) supporting `Off`, `Numeric PIN` (keypad + touch numpad), `Touch Pattern` (3×3 connect-the-dots + 1–9 keypad fallback), and `D-Pad Combo`, triggered on flip-lid open (`cat-s22flip-lid-open`) or `Lock Now`.
  - Added persisted **Call History** (`~/.config/cat-s22flip/call_history.tsv`, `Recents` button in `Phone`, redial/delete/clear), restored **`Classic (Original)`** as explicit Icon Pack option `1` (9 packs total), added 4 trademark-safe BlackBerry-inspired themes (`Executive OS7`, `Curve Cobalt`, `Hub Slate 10`, `Pearl Garnet` — **37 themes total**), converted `Personalization` to a scrollable bidirectional `< >` list, and shrank empty Quick Shade `Alerts` box (`220px -> 84px`).
  - Compiled `cat-s22flip-shell` (`2.7 MB`, 0 warnings), bumped `linux-postmarketos-cat-s22flip` (`pkgrel=5`) and `device-cat-s22flip` (`pkgrel=17`), fixed missing `cat-s22flip-voice-audio.py` checksum entry in `scripts/pmos-sync.sh`, synced `pmaports`, and updated `README.md`.


## 2026-12-03 — Session 34: Pristine Clean-Image Hardware Audit, `qcom-smsm` `-EPROBE_DEFER` Wi-Fi/WWAN Fix, `seat` Udev/Polkit Permissions, Cover `fb1` Unblank & `v0.2.0-alpha.1` Pre-Release Bundle

- **Pristine Clean-Image Cold-Boot Audit & Fixes (`pmos/device-cat-s22flip/`, `kernel/patches/12-soc-qcom-smsm-probe-defer.patch`, `ui/cat-s22flip-shell/src/{cover.rs,ui_bar.rs,ui_shell.rs,lock.rs}`):**
  - Verified `dumps/SHA256SUMS` (`12/12 OK`), flashed new MTP/QRD 4-panel `out/lk2nd/lk2nd-v2.img` to `boot` and pristine `cat-s22flip.img` to `userdata`, and audited every single subsystem from a fresh install (`pmOS_root` auto-expanded on first boot to **`9.3 GB`** / `5.9 GB` free inside `10.2 GB` `userdata`; `lk2nd` patched `panel@0` compatible to `cat,s22flip-st7701s`, `source=dtb`, `power mode 0x0a = 0x9c`, `0` GPU hangs).
  - **Root-caused & fixed 7 clean-install bugs discovered live:**
    1. **Wi-Fi `wcn36xx: Failed to alloc DXE ctl blocks: -12` + Polkit denial:** Userspace `qcom-smsm` unbind/rebind in `50-cat-s22flip-modem.start` and `cat-s22flip-cellular.sh` invalidated `wcn36xx`'s `qcom_smem_state` pointers, causing `qcom_smem_state_update_bits()` inside `wcn36xx_dxe_allocate_ctl_block()` to fail on `wlan0` reconnect/toggle. Added clean 2-line upstream kernel fix `kernel/patches/12-soc-qcom-smsm-probe-defer.patch` (`if (ret == -EPROBE_DEFER) goto out_put;` in `drivers/soc/qcom/smsm.c`) so `qcom-smsm` defers until `apcs` is ready, removed the userspace `qcom-smsm` unbind/rebind hack, added `coherent_pool=4M` to `kernel-cmdline.conf`, and added `/etc/polkit-1/rules.d/50-cat-s22flip.rules` granting `wheel`/`netdev` full NetworkManager/ModemManager/elogind permissions (`enable-disable-wifi`, `wifi.scan`, `network-control` -> `yes`). Verified live on kernel `#17`: simultaneous `wwan0` 4G LTE + `nmcli radio wifi off -> on -> rescan` discovering 9+ networks with **0 `wcn36xx` errors**.
    2. **Missing `AW88194A` speaker firmware (`aw881xx_acf.bin`):** Extracted `aw881xx_acf.bin` (`6,352 B`, `sha256: 8251ebfd...`) from verified `dumps/super.img.gz` (`vendor` offset `1048576`), packaged it into `device-cat-s22flip` (`/usr/lib/firmware/aw881xx_acf.bin`), and added automatic read-only `super/vendor` LP metadata fallback extraction in `50-cat-s22flip-modem.start`. Verified live: `aw88194 2-0034: ACF [aw88194A]: reg=140B fw=2040B cfg=924B`, `speaker amp started (SYSST=0x43d5)`.
    3. **Non-root `cat` hardware permissions (`ui=sway` lacks `video`/`audio`/`input`):** Updated `99-cat-s22flip.rules` to grant `seat` group `0664`/`0660` access to `backlight`, `white:*` LEDs, `fb*` (plus `/sys%p/blank`), `video4linux`, `media`, `sound`, and `pm8xxx_vib_ffmemless`, plus first-boot `addgroup` in `50-cat-s22flip-modem.start` and universal `%wheel` in `cat-s22flip-apk.sudoers`. Verified live as `cat`: `BL:OK TORCH:OK KBD_BL:OK EXT_BL:OK FB0:OK VIDEO0:OK MEDIA0:OK VOICE_PCM:OK VIB:OK TREMOR:OK`.
    4. **Outer 1.44" Cover Display blank white (`fb1` / `card1-SPI-1` stayed `disabled`):** With built-in `panel-cat-s22flip-st7701s=y`, `msmdrmfb` took `fb0` and `cat-s22flip-cov` moved to `fb1` (`blank=4`, `card1-SPI-1=disabled`). Added automatic `/sys/class/graphics/<fb>/blank = 0` unblanking in `cover.rs` (both clock & camera cover preview) and `cat-s22flip-cover-clock.py`. Verified live: `COVER_OK`, `card1-SPI-1/enabled = enabled`, `fb1/blank = 0`.
    5. **Excessive Earpiece Call Volume:** Recalibrated `RX1 Digital Volume` from `60..112` (`+17 dB` overunity!) to `52..88` (`-32 dB..+4 dB`, default `65%` = `75` = `-9 dB`) in `cat-s22flip-voice-audio.py` and `cat-s22flip-osd.sh`.
    6. **Lock Screen Lid-Open IPC, Boot-Time Lock & Setup Flow:** Fixed typo `/tmp/cat-s22flip-shell.cmd` -> `/tmp/cat-s22flip-shell.ipc` in `cat-s22flip-lid-open`, triggered `lock_ui.open_unlock()` immediately on fresh session boot when armed, upgraded `Settings -> Security & Lock` to 6 direct 1-tap rows (`Numeric PIN`, `Touch Pattern`, `D-Pad Combo`, `Disable Lock`, `Lock When Flip Opens`, `Lock Now`), and ensured `ui_camera.rs` + `sway_kill_window_pid` always call `cover_off()` on `FocusLost`/exit/kill so the outer display never stays on after leaving Camera.
    7. **Instant `#` Input-Mode Badge + Charger Boot Guard + Clean Package Packaging:** Reduced `ui_bar.rs` mode-change redraw latency from `1000 ms` to `<= 70 ms`, restricted `cat-s22flip-charger.py` strictly to explicit `androidboot.mode=charger` (eliminating `pon1=0x10` false-positive USB boot locks), added `device-cat-s22flip.post-upgrade`, and bundled clean `ytc-bundle.tar.gz` (`YTC_LDD: OK`).
  - Built final pristine packages `linux-postmarketos-cat-s22flip 7.0.0-r6` + `device-cat-s22flip 1-r20` and generated verified `out/release-v0.2.0-alpha.1/` pre-release assets.

## 2026-12-03 — Session 35: Adreno 308 Falkon Isolation, OpenRC Backlight Zero-Boot Fix, Live Timezone/NTP Sync, Clean `r22` Verification & `v0.2.0-alpha.1` Pre-Release

- **Root-Caused Adreno 308 GPU Hang in Falkon (`pmos/device-cat-s22flip/sway/cat-s22flip-browser.sh`, `sway.conf`):**
  - Measured active GPU renderer directly via EGL/GLES2 on device: `GL_VENDOR = freedreno`, `GL_RENDERER = FD306A`, `GL_VERSION = OpenGL ES 3.0 Mesa 26.3.1`, `oxili_gx_gdsc` parented under `cx`, devfreq `19.2 / 270 / 400 MHz`.
  - Confirmed Sway (`WLR_RENDERER=gles2`), RetroArch (`video_driver = "gl"`), and YouTube (`yt_ui`) run natively on `/dev/dri/renderD128` + `libgallium-26.3.1.so` with **`0` GPU hangs**.
  - Isolated the `hangcheck detected gpu lockup rb 0!` loop (`161` lockups) exclusively to `qt6-qtwebengine-6.140.0-r4` (`Chromium 140`) inside `falkon`: even with `--disable-gpu-compositing` and `MESA_GLES_VERSION_OVERRIDE=2.0`, Chromium's in-process `SharedContextState` thread still locked up `FD306A` (`HANGS_BEFORE=0 -> HANGS_AFTER=7`).
  - Scoped `--disable-gpu`, `QT_QUICK_BACKEND=software`, and `LIBGL_ALWAYS_SOFTWARE=1` strictly inside `cat-s22flip-browser.sh` (never globally, so Sway still composites Falkon on Adreno 308 and RetroArch/`ytc`/FreeJ2ME keep 100% hardware GPU), and added `for_window [...] focus` rules in `sway.conf` so Falkon, RetroArch, `yt_ui`, and `mpv` always open in foreground.
- **Root-Caused Blank Screen After Reboot (`device-cat-s22flip.post-install`, `post-upgrade`, `50-cat-s22flip-modem.start`, `sway-cat-s22flip-session`):**
  - Alpine Edge 2026's `/etc/init.d/backlight` OpenRC service saved `0` to `/var/cache/rc/backlight/backlight` whenever the device rebooted while idle-blanked, then restored `brightness = 0` on the next boot.
  - Disabled `backlight` from OpenRC `default`, deleted stale saved brightness cache, and added a startup guard ensuring non-zero visible backlight (`>= 8`, falling back to `140`) on boot and Sway session start.
- **Timezone, Automatic NTP Step & Closed-Lid RTC Alarm Verification (`cat-s22flip-time.sh`, `50-cat-s22flip-modem.start`, `ui_shell.rs`):**
  - Added `chronyc makestep` + `cat-s22flip-alarm sync` inside `apply_tz()`, manual `set`, and a boot-time background loop waiting for any default route (Wi-Fi or LTE), plus IPv4-first GeoIP fallback and live manual spinner refresh in `ui_shell.rs`.
  - Verified live via `grim`: switching timezone updated the top bar immediately (`04:11 CST -> 19:11 JST -> 04:11 CST`), and `sudo-rs` NOPASSWD helpers passed 100%.
- **Pristine Clean-Install Verification (`device-cat-s22flip 1-r22`, `linux-postmarketos-cat-s22flip 7.0.0-r6` `#17`):**
  - Verified `dumps/SHA256SUMS` (`12/12 OK`), flashed fresh `out/cat-s22flip-clean.simg` to `userdata` (`13/13` chunks), and verified cold first boot with zero manual patches: `/dev/loop0p2` auto-expanded to `9.3 GB` (`5.9 GB` free), `backlight = 200` (`backlight` service disabled), `st7701s_vga (source=dtb, 0x0a=0x9c)`, `aw88194A` speaker loaded (`SYSST=0x43d5`), `stk8ba50` + `stk3310` bound, `9/9` hardware paths writable by `cat`, `5/5` Polkit NM permissions `yes`, `10` Wi-Fi networks + `4G` simultaneous (`WCN_ERRS=0`), `yt_ui` (`YTC_LDD_OK`), Falkon/RetroArch/`yt_ui` foreground focus, Camera cover auto-off (`EXT_BL=0`), and **`FINAL_HANGS=0`**.
  - Refreshed `README.md` with 12 live-captured `v0.2.0-alpha.1` screenshots (`docs/images/`) and packaged verified `out/release-v0.2.0-alpha.1/` artifacts:
    - `cat-s22flip-pmos-v0.2.0-alpha.1.img.xz` (`795 MB`, `sha256: a98c79291f28bf95c5dd653724faf67763999063fb83598b42b44af673972ac9`, `xz -t OK`)
    - `lk2nd-cat-s22flip-v0.2.0-alpha.1.img` (`504 KB`, `sha256: eba17fca68db024bf88c2200136df5973d48ad5187141f10928c44082c74ae15`)
    - `vbmeta-disabled-cat-s22flip.img` (`64 KB`, `sha256: f6435d87696240a6a2990bc3612ddb5e711c526e477ece4a552059306e1d2f34`)
    - `boot-test-variants-v0.2.0-alpha.1.img` (`17 MB`, `sha256: 2e880dcbbb0c15edfbab5d578f56ed9f976a9c5af453cb15571092149d86e540`)
- **Pending (Post-Release):** Investigate Qualcomm `aboot`/`sbl1` blank-screen hold on reboot while USB VBUS is attached (occurs even on `fastboot reboot` before the Cat logo; briefly unplugging USB resumes boot cleanly).
- **Post-Release Hotfix (`device-cat-s22flip 1-r23`, refreshed on `v0.2.0-alpha.1`):**
  - Fixed duplicate `YouTube (ytc)` / `Web Browser` icons on Home (`ui_shell.rs`: desktop IDs are prefixed `sys:cat-s22flip-*`, so `scan_system_apps_for_home()` now skips all `cat-s22flip-*.desktop` + `foot-server`/`footclient` entries already built into `default_home_apps()`).
  - Fixed fullscreen SDL2 apps (`yt_ui` / `RetroArch`) trapping navigation keys: added `--inhibited` to all hardware keybinds in `sway.conf` (validated via `WLR_BACKENDS=headless sway -C`), added `fullscreen disable` before `workspace number 1` in `sway.rs`, and added a single-instance `pgrep -x yt_ui` focus guard in `cat-s22flip-ytc.sh` so two concurrent GLES2+`libmpv` instances can never lock up Adreno 308.
  - Rebuilt pristine `r23` `cat-s22flip-pmos-v0.2.0-alpha.1.img.xz` (`sha256: dfc1b83401d22afebff37c3fbe360474460e8dfcc8f847ae97ed0497fc7fed89`, `xz -t OK`) and updated `v0.2.0-alpha.1` assets + `SHA256SUMS` on GitHub.
