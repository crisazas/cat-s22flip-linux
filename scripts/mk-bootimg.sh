#!/bin/sh
# Legacy Phase 3 helper: pack an Android v2 boot.img with mainline kernel and DTB.
# Superseded by scripts/mk-lk2nd-boot.sh (via lk2nd fastboot boot / extlinux).
# Output: out/boot-mainline.img. Usage: scripts/mk-bootimg.sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
kd="$root/out/src/linux"
kern="$kd/arch/arm64/boot/Image"
dtb="$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb"
factory="$root/dumps/boot.img"
mkb="$root/out/tools/mkbootimg"

[ -f "$kern" ] || { echo "missing $kern (build Image first)" >&2; exit 1; }
[ -f "$dtb" ] || { echo "missing $dtb (build dtb first)" >&2; exit 1; }
[ -f "$factory" ] || { echo "missing $factory (stock dump)" >&2; exit 1; }
[ -x "$mkb" ] || { echo "missing $mkb" >&2; exit 1; }

gzip -9 -c /dev/null > "$root/out/empty-ramdisk"

# Stock boot.img load addresses and cmdline.
exec "$mkb" \
	--kernel "$kern" \
	--ramdisk "$root/out/ramdisk.cpio.gz" \
	--dtb "$dtb" \
	--header_version 2 \
	--base 0x80000000 \
	--kernel_offset 0x00008000 \
	--ramdisk_offset 0x01000000 \
	--second_offset 0x00f00000 \
	--tags_offset 0x00000100 \
	--dtb_offset 0x01f00000 \
	--pagesize 2048 \
	--os_version 11.0.0 --os_patch_level 2021-08 \
	--cmdline "console=ttyMSM0,115200,n8 androidboot.hardware=qcom androidboot.memcg=true lpm_levels.sleep_disabled=1 earlycon=msm_hsl_uart,0x78B0000 vmalloc=300M loop.max_part=7 buildvariant=user" \
	--output "$root/out/boot-mainline.img"
