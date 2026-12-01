#!/bin/sh
# Extract stock DT from the TWRP reference tree: decompile dtb.img and split
# dtbo.img into individual overlay files under out/dt/ (gitignored). Idempotent.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/out/src/android_device_cat_S22FLIP/prebuilt"
out="$root/out/dt"

[ -f "$src/dtb.img" ] || { echo "missing $src/dtb.img; clone and verify sources.lock" >&2; exit 1; }

mkdir -p "$out/ovl"
dtc -I dtb -O dts -o "$out/device.dts" "$src/dtb.img" 2>/dev/null

python3 - "$src/dtbo.img" "$out/ovl" <<'EOF'
import struct, sys
src, out = sys.argv[1], sys.argv[2]
d = open(src, 'rb').read()
magic, _tot, _hs, es, cnt, eoff = struct.unpack('>IIIIII', d[:24])
if magic != 0xd7b7ab1e:
    sys.exit('dtbo missing table header')
for i in range(cnt):
    o = eoff + i * es
    sz, off, _id = struct.unpack('>III', d[o:o + 12])
    if struct.unpack('>I', d[off:off + 4])[0] == 0xd00dfeed:
        open(f'{out}/{i:02d}.dtb', 'wb').write(d[off:off + sz])
EOF

for f in "$out"/ovl/*.dtb; do
	dtc -I dtb -O dts -o "${f%.dtb}.dts" "$f" 2>/dev/null || true
done

echo "stock DT extracted to $out (device.dts and ovl/)"
