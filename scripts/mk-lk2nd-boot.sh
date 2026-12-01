#!/bin/sh
# Package mainline ARM64 kernel (Image.gz + appended qm215-cat-s22flip.dtb) and
# debug initramfs for RAM booting via `lk2nd` (`fastboot boot`).
# Output: out/boot-lk2nd-mainline.img
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
kd="$root/out/src/linux"
imggz="$kd/arch/arm64/boot/Image.gz"
dtb="$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb"
ramdisk="$root/out/initramfs-debug.cpio.gz"
mkb="$root/out/src/lk2nd/lk2nd/scripts/mkbootimg"
imgdtb="$root/out/Image.gz-dtb"
outimg="$root/out/boot-lk2nd-mainline.img"

[ -f "$imggz" ] || { echo "missing $imggz (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$dtb" ] || { echo "missing $dtb (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$ramdisk" ] || { echo "missing $ramdisk (run scripts/mk-initramfs-debug.sh)" >&2; exit 1; }
[ -f "$mkb" ] || { echo "missing $mkb" >&2; exit 1; }

cat "$imggz" "$dtb" > "$imgdtb"

# header_version 0 + Image.gz-dtb: lk2nd decompresses Image.gz, locates the
# appended DTB, and injects the ramoops node via lk2nd.pass-ramoops=zap.
python3 "$mkb" \
	--kernel "$imgdtb" \
	--ramdisk "$ramdisk" \
	--header_version 0 \
	--base 0x80000000 \
	--kernel_offset 0x00080000 \
	--ramdisk_offset 0x02000000 \
	--second_offset 0x00f00000 \
	--tags_offset 0x01e00000 \
	--pagesize 2048 \
	--cmdline "console=tty0 console=ttyMSM0,115200,n8 ignore_loglevel clk_ignore_unused pd_ignore_unused lk2nd.pass-ramoops=zap" \
	--output "$outimg"

ls -la "$imgdtb" "$outimg"
sha256sum "$outimg"
