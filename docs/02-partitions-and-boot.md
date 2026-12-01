# Partitions and Boot Flow

## Stock Boot Chain

1. SoC PON → `sbl1` → `rpm` / `tz` → `aboot` (32-bit Qualcomm LK bootloader).
2. `aboot` reads Android Boot Image Header v2 (`header_version = 2`, 2048-byte
   pages, concatenated FDTs in the v2 `dtb` section) from `boot`, applies
   overlay `#27` from `dtbo` onto base `DTB[12]` (`qcom,msm-id = <0x182 0x0>`),
   and boots the 32-bit Android kernel (`zImage`).

## Mainline / postmarketOS Boot Chain (Active)

1. Stock `aboot` loads `out/lk2nd/lk2nd-v2.img` from `boot` (packaged as
   Android Boot Image Header v2 with stock `DTB[12]`, 504 KiB).
2. `lk2nd` initializes continuous splash (`0x90001000`, `480×640`, `r8g8b8`),
   splits `boot` into `lk2nd` (512 KiB) + sub-`boot` (63.5 MiB), discovers
   nested MBR subpartitions inside `userdata` (`mmcblk0p56`), reads
   `/extlinux/extlinux.conf`, switches CPU to AArch64 via TrustZone SMC, and
   boots mainline Linux 7.0.0 (`arm64`) + postmarketOS (`sxmo-de-sway`).

## Partition Table

Verified via `out/gpt.bin.gz` and `out/partitions.txt.gz` on device
`S226000921048135` (56 used GPT entries on `mmcblk0`, 14.7 GiB eMMC).

| Partition | Device | Role in port |
|---|---|---|
| `modem` | `mmcblk0p1` | Modem/WCNSS/ADSP/Venus firmware (FAT16, 84 MiB) |
| `DDR` | `p2` | — |
| `fsg` | `p3` | Modem golden backup (dumped) |
| `sec` | `p4` | — |
| `cmnlib` / `cmnlibbak` | `p5` / `p6` | — |
| `cmnlib64` / `cmnlib64bak` | `p7` / `p8` | 64-bit TrustZone common libs |
| `keymaster` / `keymasterbak` | `p9` / `p10` | — |
| `devinfo` | `p11` | Bootloader unlock state |
| `limits` | `p12` | — |
| `fsc` | `p13` | — |
| `ssd` | `p14` | — |
| `sbl1` / `sbl1bak` | `p15` / `p16` | **do not touch** |
| `rpm` / `rpmbak` | `p17` / `p18` | RPM firmware (**do not touch**) |
| `tz` / `tzbak` | `p19` / `p20` | TrustZone (**do not touch**) |
| `devcfg` / `devcfgbak` | `p21` / `p22` | — |
| `dsp` | `p23` | — |
| `modemst1` / `modemst2` | `p24` / `p25` | Radio calibration (dumped) |
| `persist` | `p26` | MAC addresses, calibration, sensors (dumped) |
| `misc` | `p27` | Bootloader commands (`fastboot erase misc` exits TWRP loop) |
| `keystore` | `p28` | — |
| `config` | `p29` | — |
| `oem` | `p30` | OEM data |
| `mota` | `p31` | Updates |
| `dip` | `p32` | — |
| `mdtp` | `p33` | — |
| `syscfg` | `p34` | — |
| `mcfg` | `p35` | Modem config |
| `apdp` / `msadp` / `dpo` | `p36`–`p38` | — |
| `splash` | `p39` | Boot logo |
| `metadata` | `p40` | Android encryption metadata |
| `cache` | `p41` | — |
| `logdump` | `p42` | Crash logs |
| `aboot` / `abootbak` | `p43` / `p44` | Primary bootloader (**do not touch**) |
| `dtbo` / `dtbobak` | `p45` / `p46` | Stock DTBO (kept intact for `lk2nd` v2 boot) |
| `vbmeta` / `vbmetabak` | `p47` / `p48` | AVB metadata (dumped) |
| `vbmeta_system` / `…bak` | `p49` / `p50` | AVB metadata (dumped) |
| `boot` | `p51` | **`lk2nd-v2.img` (64 MiB)** |
| `recovery` | `p52` | TWRP recovery (64 MiB; needed for `fastbootd`) |
| `carrier` / `factory` | `p53` / `p54` | — |
| `super` | `p55` | Android dynamic partitions (`system`/`vendor`/`product`) |
| `userdata` | `p56` | **postmarketOS image (`pmOS_boot` ext2 + `pmOS_root` ext4, 10.4 GiB)** |

## Golden Rule

Never flash `boot`, `dtbo`, `vbmeta`, `recovery`, or `userdata` without verified
dumps in `dumps/` passing `sha256sum -c dumps/SHA256SUMS`.
