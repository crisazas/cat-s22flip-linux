#!/bin/sh
# Deploy compiled Image.gz, qm215-cat-s22flip.dtb, and stripped kernel modules
# directly to a running Cat S22 Flip running postmarketOS over USB SSH.
# Usage: scripts/deploy-ssh.sh [user@host]   (default: cat@172.16.42.1)
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
target=${1:-cat@172.16.42.1}
kd="$root/out/src/linux"
mod_out="$root/out/kernel-modules/lib/modules"
img="$kd/arch/arm64/boot/Image.gz"
dtb="$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb"
krel_file="$kd/include/config/kernel.release"

[ -f "$img" ] || { echo "missing $img (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$dtb" ] || { echo "missing $dtb (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$krel_file" ] || { echo "missing $krel_file" >&2; exit 1; }
[ -d "$mod_out" ] || { echo "missing $mod_out (run scripts/build-kernel.sh)" >&2; exit 1; }

krel=$(cat "$krel_file")
tarball="$root/out/deploy-kernel.tar.gz"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/boot/dtbs/qcom" "$stage/usr/lib/modules"
cp "$img" "$stage/boot/vmlinuz"
cp "$dtb" "$stage/boot/qm215-cat-s22flip.dtb"
cp "$dtb" "$stage/boot/dtbs/qcom/qm215-cat-s22flip.dtb"
cp -a "$mod_out/$krel" "$stage/usr/lib/modules/"

tar -C "$stage" -czf "$tarball" boot usr
echo "Staged $(du -h "$tarball" | awk '{print $1}') -> $tarball (krel=$krel)"
echo "Deploy with: scp $tarball $target:/tmp/ && ssh $target 'sudo tar -C / -xzf /tmp/deploy-kernel.tar.gz && sudo depmod $krel && rm -f /tmp/deploy-kernel.tar.gz'"
