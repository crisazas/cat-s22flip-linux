#!/bin/sh
# Build a RAM-bootable Android boot image (for `fastboot boot` under lk2nd)
# bundling the mainline Image.gz (with the built-in 4-panel unified driver),
# qm215-cat-s22flip.dtb, and postmarketOS initramfs so users with alternative
# Cat S22 Flip panel variants can test live without flashing any partition.
#
# Output: out/boot-test-variants.img
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
img_gz="$root/out/src/linux/arch/arm64/boot/Image.gz"
dtb="$root/out/src/linux/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb"
ramdisk="${1:-$root/out/initramfs-pmos}"
mkb="$root/out/src/lk2nd/lk2nd/scripts/mkbootimg"
zimg_dtb="$root/out/Image.gz-dtb"
outimg="$root/out/boot-test-variants.img"

[ -f "$img_gz" ] || { echo "missing $img_gz (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$dtb" ] || { echo "missing $dtb (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$ramdisk" ] || { echo "missing $ramdisk (pull /boot/initramfs or pass path as \$1)" >&2; exit 1; }
[ -f "$mkb" ] || { echo "missing $mkb" >&2; exit 1; }

cat "$img_gz" "$dtb" > "$zimg_dtb"

python3 "$mkb" \
	--kernel "$zimg_dtb" \
	--ramdisk "$ramdisk" \
	--base 0x80000000 \
	--kernel_offset 0x00008000 \
	--ramdisk_offset 0x01000000 \
	--second_offset 0x00000000 \
	--tags_offset 0x00000100 \
	--pagesize 2048 \
	--cmdline "console=tty0 console=ttyMSM0,115200 clk_ignore_unused pd_ignore_unused lk2nd.pass-ramoops=zap" \
	--output "$outimg"

ls -la "$outimg"
sha256sum "$outimg"
