#!/bin/sh
# Isolated pmbootstrap wrapper storing config and chroots under out/pmbootstrap/.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
pmb="$root/out/src/pmbootstrap/pmbootstrap.py"
work="$root/out/pmbootstrap"
aports="$root/out/src/pmaports"
cfg="$root/out/pmbootstrap_v3.cfg"

mkdir -p "$root/out" "$work"
if [ ! -f "$work/version" ]; then
	echo 9 > "$work/version"
fi

if [ ! -f "$cfg" ]; then
	cat > "$cfg" <<EOF
[pmbootstrap]
aports = $aports
work = $work
device = cat-s22flip
ui = sxmo-de-sway
user = cat
hostname = cat-s22flip
boot_size = 512
extra_packages = i2c-tools,evtest,usbutils,nano
ssh_keys = False
sudo_timer = True
ui_extras = False
EOF
fi

exec python3 "$pmb" -c "$cfg" -w "$work" -p "$aports" "$@"
