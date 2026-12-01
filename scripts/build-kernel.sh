#!/bin/sh
# Apply the versioned DTS and kernel config fragment from kernel/ onto
# out/src/linux, build Image.gz and qm215-cat-s22flip.dtb, and verify the DTB.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
kd="$root/out/src/linux"
dts_src="$root/kernel/qm215-cat-s22flip.dts"
cfg_frag="$root/kernel/cat-s22flip.config"
dts_dst="$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dts"
qcom_mk="$kd/arch/arm64/boot/dts/qcom/Makefile"

[ -d "$kd" ] || { echo "missing $kd" >&2; exit 1; }
[ -f "$dts_src" ] || { echo "missing $dts_src" >&2; exit 1; }
[ -f "$cfg_frag" ] || { echo "missing $cfg_frag" >&2; exit 1; }

cp "$dts_src" "$dts_dst"
if ! grep -q 'qm215-cat-s22flip.dtb' "$qcom_mk"; then
	sed -i '/msm8917-xiaomi-riva.dtb/a dtb-$(CONFIG_ARCH_QCOM) += qm215-cat-s22flip.dtb' "$qcom_mk"
fi

cd "$kd"
export ARCH=arm64
export CROSS_COMPILE=aarch64-linux-gnu-

# Deterministic .config: msm8916_defconfig + kernel/cat-s22flip.config
make msm8916_defconfig
./scripts/kconfig/merge_config.sh -m .config "$cfg_frag"
make olddefconfig

make -j"$(nproc)" Image.gz qcom/qm215-cat-s22flip.dtb

# Round-trip DTB verification (AGENTS.md)
dtc -I dtb -O dts arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb >/dev/null
echo "OK: Image.gz and qm215-cat-s22flip.dtb built and verified"
ls -la arch/arm64/boot/Image.gz arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb
