# Build Environment

Goal: allow anyone on a clean Linux x86_64 host to reproduce every artifact.

## Host Requirements

- Linux x86_64 with `git`, `make`, `gcc`, `bc`, `bison`, `flex`, `libssl-dev`,
  `dtc`, `python3`, `aarch64-linux-gnu-gcc`, `arm-none-eabi-gcc`, `qemu-aarch64-static`,
  `e2fsprogs` (`mkfs.ext2`/`mkfs.ext4`), `parted`, `mtools`, `adb`, and `fastboot`.
- On this workstation, `fastboot` lives at
  `~/Android/Sdk/platform-tools/fastboot`.

## Pinned Sources (`sources.lock`)

- Kernel: `msm8916-mainline/linux` pinned in `sources.lock`, cloned into
  `out/src/linux`.
- Bootloader: `msm8916-mainline/lk2nd` pinned in `sources.lock`, cloned into
  `out/src/lk2nd`.
- Stock DT reference: `twrpdtgen/android_device_cat_S22FLIP` pinned in
  `sources.lock`, cloned into `out/src/android_device_cat_S22FLIP`.
- postmarketOS tooling: `pmbootstrap` (3.12.1) and `pmaports` (`edge`) cloned
  into `out/src/pmbootstrap` and `out/src/pmaports`, isolated via
  `scripts/pmb.sh` using `out/pmbootstrap/`.

## Build Workflow

1. Verify pinned sources: `scripts/verify-sources.sh`
2. Build `lk2nd` v2 boot image: `scripts/mk-lk2nd-v2.sh`
3. Build deterministic mainline kernel & verified DTB: `scripts/build-kernel.sh`
4. Sync packages into local `pmaports`: `scripts/pmos-sync.sh`
5. Build APK packages & postmarketOS image:
   - `scripts/pmb.sh -y build --arch=aarch64 linux-postmarketos-cat-s22flip device-cat-s22flip`
   - `scripts/pmb.sh -y install --no-firewall --password <your-pass>`
   - `scripts/pmb.sh shutdown`
6. Flash to `userdata` via `lk2nd` fastboot:
   `fastboot -S 256M flash userdata out/pmbootstrap/chroot_native/home/pmos/rootfs/cat-s22flip.img`

## Rules

- All scripts live in `scripts/` and must be idempotent.
- Generated artifacts live in `out/` (gitignored).
- Device partition dumps live in `dumps/` (gitignored); verify with
  `(cd dumps && sha256sum -c SHA256SUMS)` before flashing.
