#!/bin/sh
# Ejecuta en el teléfono (TWRP, con root) el dump de las particiones del port y
# lo trae a dumps/. Verifica cada sha256 contra el del teléfono y aborta si no
# coincide. Uso: scripts/dump-partitions.sh [destino]   (destino por defecto dumps/)
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$root/dumps}
mkdir -p "$out"

parts="boot dtbo vbmeta vbmeta_system recovery persist modem modemst1 modemst2 fsg"

adb shell 'ls /dev/block/by-name/boot' >/dev/null 2>&1 || {
	echo 'sin adb con root (¿TWRP?)' >&2
	exit 1
}

for p in $parts; do
	echo "== $p"
	adb shell "dd if=/dev/block/by-name/$p of=/tmp/$p.img bs=4M 2>/dev/null; sha256sum /dev/block/by-name/$p /tmp/$p.img" | tee "$out/$p.sha"
	set -- $(cat "$out/$p.sha" | awk '{print $1}')
	if [ "$1" != "$2" ]; then
		echo "sha256 distinto en $p, se aborta" >&2
		exit 1
	fi
	adb pull "/tmp/$p.img" "$out/$p.img" >/dev/null
	adb shell "rm -f /tmp/$p.img"
	sha256sum "$out/$p.img"
done

(cd "$out" && sha256sum *.img > SHA256SUMS)
echo "dumps en $out; comprueba con: (cd $out && sha256sum -c SHA256SUMS)"
