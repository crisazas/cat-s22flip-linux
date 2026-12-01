# Risks and Recovery

## Risk Matrix

| Risk | Impact | Mitigation |
|---|---|---|
| Bad `boot`/`aboot` write | Unbootable device | Never touch `aboot`/`sbl1`/`tz`; keep verified `dumps/` and test kernels via `lk2nd` `fastboot boot` in RAM first |
| Corrupt `persist` | Lost MAC addresses & calibration | Verified dump in `dumps/persist.img` before any destructive action |
| Missing display driver | Black screen | `simpledrm` continuous splash works at `0x90001000`; keep `clk_ignore_unused pd_ignore_unused` until native DSI driver is ready |
| TrustZone / memory map conflict | Silent reboot | Match `reserved-memory` to stock DTB; use `lk2nd.pass-ramoops=zap` + `fastboot oem ramoops console` |
| No accessible UART | Blind debugging | `simpledrm` framebuffer console (`console=tty0`), `ramoops`, and USB gadget console/SSH |
| Modem bringup failure | No cellular calls/data | Keep modem last (Phase 6); preserve `modem`/`modemst1`/`modemst2`/`fsg` dumps |
| Erasing `recovery` | Loss of TWRP / `fastbootd` | Keep TWRP in `recovery` and do not touch `super` outside `fastbootd` |

## Recovery Paths

- **Recover `lk2nd` / `boot`:** enter stock fastboot (Vol− + Power or
  `fastboot reboot bootloader` from `lk2nd`) and flash `out/lk2nd/lk2nd-v2.img`
  or stock `dumps/boot.img`.
- **Exit TWRP boot loop:** `fastboot erase misc`.
- **Inspect kernel crashes without USB/display:** reboot to `lk2nd` (hold Power
  ~10 s without removing the battery) and run:
  ```sh
  fastboot oem ramoops console
  fastboot get_staged out/ramoops.txt
  ```

## Abandonment Criterion

If native display bringup (Phase 4) had failed to produce a stable image after
two sessions, the port would be frozen. (`simpledrm` already provides a stable
display running `sway` + `sxmo`.)
