# Glossary

- **ABOOT / ABL**: Qualcomm primary application bootloader (LK-based on QM215).
  Verifies and boots `boot`/`recovery`.
- **AVB**: Android Verified Boot signature chain checked by `aboot`.
- **DSI**: MIPI Display Serial Interface driving the main LCD panel.
- **DTB / DTBO / DTS**: Device Tree Blob, Overlay, and Source.
- **lk2nd**: Secondary Little Kernel bootloader (`msm8916-mainline/lk2nd`) that
  chainloads mainline Linux via `fastboot boot` or `extlinux.conf`.
- **MDSS / MDP**: Qualcomm Mobile Display Subsystem and display processor.
- **pmOS**: postmarketOS (Alpine-based Linux distribution for mobile devices).
- **PON / SBL1**: Primary SoC power-on and secondary boot loader stages.
- **pstore / ramoops**: Persistent RAM ring buffer storing Linux kernel console
  and panic logs across soft reboots.
- **QM215**: Commercial SoC name (Snapdragon 215), treated as `msm8917` family
  in mainline Linux.
- **RPM**: Resource Power Manager handling SoC regulators and clocks via SMD.
- **simple-framebuffer (`simpledrm`)**: Early/generic DRM driver reusing the
  bootloader's continuous splash framebuffer without a native DSI panel driver.
- **ST7701S / JD9161Z**: MIPI DSI display panel controllers found in Cat S22
  Flip stock device trees (`st7701s_vga` is fitted on this unit).
- **TrustZone (TZ)**: ARM Secure World (EL3); enforces XPU memory regions and
  handles SMC calls such as switching EL1 to AArch64.
- **WCNSS**: Qualcomm Wireless Connectivity Subsystem (Wi-Fi / Bluetooth).
