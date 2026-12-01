#!/bin/sh
# Package lk2nd (ARM32 lk.bin) as an Android Boot Image Header v2 using stock
# DTB[12] (QM215) extracted from dumps/boot.img, so Cat S22 Flip's Android 11
# aboot accepts the v2 header and applies stock dtbo overlay #27 cleanly.
# Output: out/lk2nd/lk2nd-v2.img and out/lk2nd/factory-dtb12.dtb.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
lkbin="$root/out/src/lk2nd/build-lk2nd-msm8952/lk.bin"
factory="$root/dumps/boot.img"
mkb="$root/out/src/lk2nd/lk2nd/scripts/mkbootimg"
outdir="$root/out/lk2nd"
dtb12="$outdir/factory-dtb12.dtb"
ramdisk="$outdir/ramdisk-zero.img"
outimg="$outdir/lk2nd-v2.img"

[ -f "$lkbin" ] || { echo "missing $lkbin (build lk2nd-msm8952 first)" >&2; exit 1; }
[ -f "$factory" ] || { echo "missing $factory (stock boot dump)" >&2; exit 1; }
[ -f "$mkb" ] || { echo "missing $mkb" >&2; exit 1; }

mkdir -p "$outdir"

# Extract DTB[12] (QM215, qcom,msm-id = <0x182 0x00>) from v2 dtb section of dumps/boot.img.
python3 - "$factory" "$dtb12" <<'PY'
import struct, sys

factory, outpath = sys.argv[1], sys.argv[2]
with open(factory, "rb") as f:
    hdr = f.read(2048)
    magic = hdr[:8]
    assert magic == b"ANDROID!", f"unexpected magic: {magic!r}"
    ksize, kaddr, rsize, raddr, ssize, saddr, taddr, psize, hdr_ver = struct.unpack("<9I", hdr[8:44])
    assert hdr_ver == 2, f"unexpected header_version: {hdr_ver}"
    dtb_size, dtb_addr = struct.unpack("<IQ", hdr[1648:1660])
    kpages = (ksize + psize - 1) // psize
    rpages = (rsize + psize - 1) // psize
    spages = (ssize + psize - 1) // psize
    dtb_off = (1 + kpages + rpages + spages) * psize
    f.seek(dtb_off)
    blob = f.read(dtb_size)

pos = 0
target = None
for idx in range(64):
    if pos + 8 > len(blob):
        break
    fdt_magic, totalsize = struct.unpack(">II", blob[pos:pos+8])
    assert fdt_magic == 0xd00dfeed, f"corrupt FDT at idx={idx} off={pos}"
    if idx == 12:
        target = blob[pos:pos+totalsize]
        break
    pos += totalsize

assert target is not None, "DTB[12] not found in dumps/boot.img"
with open(outpath, "wb") as out:
    out.write(target)
print(f"DTB[12] extracted: {len(target)} bytes -> {outpath}")
PY

printf '\0' > "$ramdisk"

python3 "$mkb" \
	--kernel "$lkbin" \
	--ramdisk "$ramdisk" \
	--dtb "$dtb12" \
	--header_version 2 \
	--base 0x80000000 \
	--kernel_offset 0x00008000 \
	--ramdisk_offset 0x01000000 \
	--second_offset 0x00000000 \
	--tags_offset 0x00000100 \
	--dtb_offset 0x01f00000 \
	--pagesize 2048 \
	--os_version 11.0.0 \
	--os_patch_level 2021-08 \
	--cmdline "lk2nd" \
	--output "$outimg"

ls -la "$outimg"
sha256sum "$outimg"
