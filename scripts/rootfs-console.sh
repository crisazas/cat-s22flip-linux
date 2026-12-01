#!/bin/sh
# Prepara en un rootfs arm64 el enganche de consola por USB gadget (ACM + ECM)
# y un getty en ttyGS0. Uso: scripts/rootfs-console.sh <raiz>
set -eu

root=${1:?uso: rootfs-console.sh <raiz>}

mkdir -p "$root/usr/local/sbin" "$root/etc/init.d" "$root/etc/systemd/system/getty.target.wants"

cat > "$root/usr/local/sbin/usb-console" <<'EOF'
#!/bin/sh
# Engancha el gadget USB: una consola serie (ttyGS0) y una red (usb0).
set -eu
G=/sys/kernel/config/usb_gadget/s22
[ -d "$G" ] || mkdir -p "$G"
cd "$G"
echo 0x18d1 > idVendor
echo 0x4ee7 > idProduct
echo 0x0100 > bcdDevice
echo 0x0200 > bcdUSB
mkdir -p strings/0x409
printf 'cat' > strings/0x409/manufacturer
printf 'S22 Flip' > strings/0x409/product
printf '%s' "$(cat /proc/sys/kernel/random/uuid 2>/dev/null || echo s22)" > strings/0x409/serialnumber
mkdir -p configs/c.1/strings/0x409
printf 'console' > configs/c.1/strings/0x409/configuration
mkdir -p functions/acm.usb0 functions/ecm.usb0
ln -sf functions/acm.usb0 configs/c.1/ 2>/dev/null || true
ln -sf functions/ecm.usb0 configs/c.1/ 2>/dev/null || true
udc=$(ls /sys/class/udc | head -1)
[ -n "$udc" ] && echo "$udc" > UDC
EOF
chmod +x "$root/usr/local/sbin/usb-console"

cat > "$root/etc/init.d/S30usbconsole" <<'EOF'
#!/bin/sh
case "$1" in
start) /usr/local/sbin/usb-console || true ;;
esac
EOF
chmod +x "$root/etc/init.d/S30usbconsole"

echo 'ttyGS0::respawn:/sbin/getty -L ttyGS0 115200 vt100' >> "$root/etc/inittab" 2>/dev/null || true
ln -sf /lib/systemd/system/serial-getty@.service \
	"$root/etc/systemd/system/getty.target.wants/serial-getty@ttyGS0.service" 2>/dev/null || true

echo "consola USB preparada en $root (ttyGS0, 115200)"
