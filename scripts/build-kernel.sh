#!/bin/sh
# Apply the versioned DTS and kernel config fragment from kernel/ onto
# out/src/linux, build Image.gz, qm215-cat-s22flip.dtb, and stripped modules,
# and verify the DTB with dtc.
# Pass --reconfig to force regenerating .config from msm8916_defconfig.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
kd="$root/out/src/linux"
dts_src="$root/kernel/qm215-cat-s22flip.dts"
cfg_frag="$root/kernel/cat-s22flip.config"
dts_dst="$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dts"
qcom_mk="$kd/arch/arm64/boot/dts/qcom/Makefile"
mod_out="$root/out/kernel-modules"
cfg_stamp="$root/out/.kernel-config.sha256"

reconfig=0
if [ "${1:-}" = "--reconfig" ]; then
	reconfig=1
fi

[ -d "$kd" ] || { echo "missing $kd" >&2; exit 1; }
[ -f "$dts_src" ] || { echo "missing $dts_src" >&2; exit 1; }
[ -f "$cfg_frag" ] || { echo "missing $cfg_frag" >&2; exit 1; }

cp "$dts_src" "$dts_dst"
if ! grep -q 'qm215-cat-s22flip.dtb' "$qcom_mk"; then
	sed -i '/msm8917-xiaomi-riva.dtb/a dtb-$(CONFIG_ARCH_QCOM) += qm215-cat-s22flip.dtb' "$qcom_mk"
fi

# Out-of-tree drivers versioned in kernel/drivers/
ts_src="$root/kernel/drivers/chipsemi-chsc5x.c"
ts_dir="$kd/drivers/input/touchscreen"
if [ -f "$ts_src" ]; then
	cp "$ts_src" "$ts_dir/chipsemi-chsc5x.c"
	if ! grep -q 'CONFIG_TOUCHSCREEN_CHIPSEMI_CHSC5X' "$ts_dir/Makefile"; then
		printf 'obj-$(CONFIG_TOUCHSCREEN_CHIPSEMI_CHSC5X)\t+= chipsemi-chsc5x.o\n' >> "$ts_dir/Makefile"
	fi
	if ! grep -q 'TOUCHSCREEN_CHIPSEMI_CHSC5X' "$ts_dir/Kconfig"; then
		sed -i '/^endif$/i \
config TOUCHSCREEN_CHIPSEMI_CHSC5X\
\ttristate "Chipsemi CHSC5x I2C touchscreen"\
\tdepends on I2C\
\thelp\
\t  Driver for Chipsemi CHSC5x capacitive touchscreens.\
' "$ts_dir/Kconfig"
	fi
fi

panel_src="$root/kernel/drivers/panel-cat-s22flip-st7701s.c"
panel_dir="$kd/drivers/gpu/drm/panel"
if [ -f "$panel_src" ]; then
	cp "$panel_src" "$panel_dir/panel-cat-s22flip-st7701s.c"
	if ! grep -q 'CONFIG_DRM_PANEL_CAT_S22FLIP_ST7701S' "$panel_dir/Makefile"; then
		printf 'obj-$(CONFIG_DRM_PANEL_CAT_S22FLIP_ST7701S)\t+= panel-cat-s22flip-st7701s.o\n' >> "$panel_dir/Makefile"
	fi
	if ! grep -q 'DRM_PANEL_CAT_S22FLIP_ST7701S' "$panel_dir/Kconfig"; then
		sed -i '/^endmenu$/i \
config DRM_PANEL_CAT_S22FLIP_ST7701S\
\ttristate "Cat S22 Flip ST7701S 480x640 DSI panel"\
\tdepends on OF && DRM_MIPI_DSI && BACKLIGHT_CLASS_DEVICE\
\thelp\
\t  DRM panel driver for the Cat S22 Flip Sitronix ST7701S DSI panel.\
' "$panel_dir/Kconfig"
	fi
fi

kbd_src="$root/kernel/drivers/cat-s22flip-keypad.c"
kbd_dir="$kd/drivers/input/keyboard"
if [ -f "$kbd_src" ]; then
	cp "$kbd_src" "$kbd_dir/cat-s22flip-keypad.c"
	if ! grep -q 'CONFIG_KEYBOARD_CAT_S22FLIP' "$kbd_dir/Makefile"; then
		printf 'obj-$(CONFIG_KEYBOARD_CAT_S22FLIP)\t+= cat-s22flip-keypad.o\n' >> "$kbd_dir/Makefile"
	fi
	if ! grep -q 'KEYBOARD_CAT_S22FLIP' "$kbd_dir/Kconfig"; then
		sed -i '/^endif$/i \
config KEYBOARD_CAT_S22FLIP\
\ttristate "Cat S22 Flip debounced GPIO matrix keypad"\
\tdepends on OF && GPIOLIB\
\tselect INPUT_MATRIXKMAP\
\thelp\
\t  Debounced GPIO matrix keypad driver for the Cat S22 Flip.\
' "$kbd_dir/Kconfig"
	fi
fi

pa_src="$root/kernel/drivers/aw88194.c"
pa_dir="$kd/sound/soc/codecs"
if [ -f "$pa_src" ]; then
	cp "$pa_src" "$pa_dir/aw88194.c"
	if ! grep -q 'CONFIG_SND_SOC_AW88194' "$pa_dir/Makefile"; then
		printf 'snd-soc-aw88194-y := aw88194.o\nobj-$(CONFIG_SND_SOC_AW88194)\t+= snd-soc-aw88194.o\n' >> "$pa_dir/Makefile"
	fi
	if ! grep -q 'SND_SOC_AW88194' "$pa_dir/Kconfig"; then
		sed -i '/^endmenu$/i \
config SND_SOC_AW88194\
\ttristate "Awinic AW88194/AW88194A SmartPA speaker amplifier"\
\tdepends on I2C\
\thelp\
\t  ASoC codec driver for the Awinic AW88194/AW88194A SmartPA.\
' "$pa_dir/Kconfig"
	fi
fi

cover_src="$root/kernel/drivers/cat-s22flip-cover.c"
cover_dir="$kd/drivers/gpu/drm/tiny"
if [ -f "$cover_src" ]; then
	cp "$cover_src" "$cover_dir/cat-s22flip-cover.c"
	if ! grep -q 'CONFIG_TINYDRM_CAT_S22FLIP_COVER' "$cover_dir/Makefile"; then
		printf 'obj-$(CONFIG_TINYDRM_CAT_S22FLIP_COVER)\t+= cat-s22flip-cover.o\n' >> "$cover_dir/Makefile"
	fi
	if ! grep -q 'TINYDRM_CAT_S22FLIP_COVER' "$cover_dir/Kconfig"; then
		cat >> "$cover_dir/Kconfig" << 'EOF'

config TINYDRM_CAT_S22FLIP_COVER
	tristate "Cat S22 Flip 128x128 SPI cover display"
	depends on DRM && SPI
	select DRM_CLIENT_SELECTION
	select DRM_GEM_DMA_HELPER
	select DRM_KMS_HELPER
	select DRM_MIPI_DBI
	help
	  DRM driver for the Cat S22 Flip 1.44" 128x128 SPI outer cover display.
EOF
	fi
fi

gc_src="$root/kernel/drivers/gc5035.c"
gc_dir="$kd/drivers/media/i2c"
if [ -f "$gc_src" ]; then
	cp "$gc_src" "$gc_dir/gc5035.c"
	if ! grep -q 'CONFIG_VIDEO_GC5035' "$gc_dir/Makefile"; then
		printf 'obj-$(CONFIG_VIDEO_GC5035)\t+= gc5035.o\n' >> "$gc_dir/Makefile"
	fi
	if ! grep -q 'VIDEO_GC5035' "$gc_dir/Kconfig"; then
		sed -i '/^endmenu$/i \
config VIDEO_GC5035\
\ttristate "GalaxyCore GC5035 sensor support"\
\tdepends on I2C && VIDEO_DEV\
\tselect MEDIA_CONTROLLER\
\tselect VIDEO_V4L2_SUBDEV_API\
\tselect V4L2_FWNODE\
\thelp\
\t  Video4Linux2 sensor driver for GalaxyCore GC5035 5MP camera.\
' "$gc_dir/Kconfig"
	fi
fi

gc2_src="$root/kernel/drivers/gc02m2.c"
if [ -f "$gc2_src" ]; then
	cp "$gc2_src" "$gc_dir/gc02m2.c"
	if ! grep -q 'CONFIG_VIDEO_GC02M2' "$gc_dir/Makefile"; then
		printf 'obj-$(CONFIG_VIDEO_GC02M2)\t+= gc02m2.o\n' >> "$gc_dir/Makefile"
	fi
	if ! grep -q 'VIDEO_GC02M2' "$gc_dir/Kconfig"; then
		sed -i '/^endmenu$/i \
config VIDEO_GC02M2\
\ttristate "GalaxyCore GC02M2 sensor support"\
\tdepends on I2C && VIDEO_DEV\
\tselect MEDIA_CONTROLLER\
\tselect VIDEO_V4L2_SUBDEV_API\
\tselect V4L2_FWNODE\
\thelp\
\t  Video4Linux2 sensor driver for GalaxyCore GC02M2 2MP front camera.\
' "$gc_dir/Kconfig"
	fi
fi

for p in "$root"/kernel/patches/*.patch; do
	[ -f "$p" ] || continue
	if patch -d "$kd" -p1 -N --dry-run --silent < "$p" >/dev/null 2>&1; then
		patch -d "$kd" -p1 -N < "$p"
	fi
done

cd "$kd"
export ARCH=arm64
export CROSS_COMPILE=aarch64-linux-gnu-

cur_sha=$(sha256sum "$cfg_frag" | awk '{print $1}')
prev_sha=$(cat "$cfg_stamp" 2>/dev/null || true)

if [ "$reconfig" -eq 1 ] || [ ! -f .config ]; then
	make msm8916_defconfig
	./scripts/kconfig/merge_config.sh -m .config "$cfg_frag"
	make olddefconfig
	printf '%s\n' "$cur_sha" > "$cfg_stamp"
elif [ "$cur_sha" != "$prev_sha" ]; then
	./scripts/kconfig/merge_config.sh -m .config "$cfg_frag"
	make olddefconfig
	printf '%s\n' "$cur_sha" > "$cfg_stamp"
fi

make -j"$(nproc)" Image.gz qcom/qm215-cat-s22flip.dtb modules

rm -rf "$mod_out"
mkdir -p "$mod_out"
make modules_install INSTALL_MOD_PATH="$mod_out" INSTALL_MOD_STRIP=1
rm -f "$mod_out"/lib/modules/*/build "$mod_out"/lib/modules/*/source

# Round-trip DTB verification (AGENTS.md)
dtc -I dtb -O dts arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb >/dev/null
echo "OK: Image.gz, qm215-cat-s22flip.dtb, and modules built and verified"
ls -la arch/arm64/boot/Image.gz arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb
