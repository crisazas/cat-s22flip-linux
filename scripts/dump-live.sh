#!/bin/sh
# Con el teléfono en TWRP (root): GPT, cmdline, dmesg y DT vivo. Salida en out/.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/out"
mkdir -p "$out/dt-live"

adb shell 'ls /dev/block/by-name/boot' >/dev/null 2>&1 || { echo 'sin adb con root (¿TWRP?)' >&2; exit 1; }

adb shell 'dd if=/dev/block/mmcblk0 bs=1M count=1 2>/dev/null' > "$out/gpt.bin"
adb shell 'cat /proc/partitions' > "$out/partitions.txt"
adb shell 'cat /proc/cmdline' > "$out/cmdline.txt"
adb shell 'dmesg' > "$out/dmesg-factory.txt"
adb shell 'tar -C /sys/firmware/devicetree/base -cf - soc 2>/dev/null' > "$out/dt-live.tar"
tar -C "$out/dt-live" -xf "$out/dt-live.tar"

gzip -f "$out/gpt.bin" "$out/partitions.txt" "$out/cmdline.txt" "$out/dmesg-factory.txt" "$out/dt-live.tar"
echo "volcado vivo en $out"
