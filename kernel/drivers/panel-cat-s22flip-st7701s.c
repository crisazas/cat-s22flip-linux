// SPDX-License-Identifier: GPL-2.0-only
/*
 * Unified multi-panel DRM MIPI DSI driver for the Cat S22 Flip (QM215).
 *
 * Supports all 4 factory 2.8" 480x640 2-lane video-mode DSI panel variants
 * extracted byte-for-byte from out/dt-live/soc/qcom,mdss_mdp@1a00000/:
 *   1. st7701s_vga          (Sitronix ST7701S, 720x770 @ 60 Hz, 33264 kHz)
 *   2. jd9161z_boe_ips      (Jadard JD9161Z BOE IPS, 720x680 @ 60 Hz, 29376 kHz)
 *   3. gc9503v_jutai_vga    (GalaxyCore GC9503V Jutai, 720x770 @ 60 Hz, 33264 kHz)
 *   4. rouxian_st7701s_boe  (Rouxian ST7701S BOE, 720x770 @ 60 Hz, 33264 kHz)
 *
 * Auto-detection order in probe():
 *   1. Specific DTB compatible patched by lk2nd (lk2nd,match-panel).
 *   2. mdss_mdp.panel=... parsed from /chosen/bootargs (or saved_command_line).
 *   3. Safe fallback to st7701s_vga.
 */

#include <linux/delay.h>
#include <linux/gpio/consumer.h>
#include <linux/init.h>
#include <linux/mod_devicetable.h>
#include <linux/module.h>
#include <linux/of.h>
#include <linux/regulator/consumer.h>
#include <linux/string.h>

#include <video/mipi_display.h>

#include <drm/drm_mipi_dsi.h>
#include <drm/drm_modes.h>
#include <drm/drm_panel.h>
#include <drm/drm_probe_helper.h>

struct cat_dsi_cmd {
	u8 dtype;
	u8 wait_ms;
	u16 len;
	const u8 *data;
};

struct cat_s22flip_panel_desc {
	const char *name;
	struct drm_display_mode mode;
	/* Stock qcom,mdss-dsi-reset-sequence: <1 d0 0 d1 1 d2> (active-high values) */
	u16 reset_ms[3];
	const struct cat_dsi_cmd *on_cmds;
	size_t num_on_cmds;
	const struct cat_dsi_cmd *off_cmds;
	size_t num_off_cmds;
};

struct cat_s22flip_panel {
	struct drm_panel panel;
	struct mipi_dsi_device *dsi;
	const struct cat_s22flip_panel_desc *desc;
	struct regulator_bulk_data supplies[2];
	struct gpio_desc *reset_gpio;
};

static inline struct cat_s22flip_panel *
to_cat_s22flip_panel(struct drm_panel *panel)
{
	return container_of_const(panel, struct cat_s22flip_panel, panel);
}

/* ===== st7701s_vga (qcom,mdss_dsi_st7701s_vga_video) ===== */
static const u8 st7701s_vga_on_p0[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x13 };
static const u8 st7701s_vga_on_p1[] = { 0xef, 0x08 };
static const u8 st7701s_vga_on_p2[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x10 };
static const u8 st7701s_vga_on_p3[] = { 0xc0, 0x4f, 0x00 };
static const u8 st7701s_vga_on_p4[] = { 0xc1, 0x10, 0x02 };
static const u8 st7701s_vga_on_p5[] = { 0xc2, 0x07, 0x02 };
static const u8 st7701s_vga_on_p6[] = { 0xcc, 0x10 };
static const u8 st7701s_vga_on_p7[] = { 0xb0, 0x00, 0x10, 0x17, 0x0d, 0x11, 0x06, 0x05, 0x08, 0x07, 0x1f, 0x04, 0x11, 0x0e, 0x29, 0x30, 0x1f };
static const u8 st7701s_vga_on_p8[] = { 0xb1, 0x00, 0x0d, 0x14, 0x0e, 0x11, 0x06, 0x04, 0x08, 0x08, 0x20, 0x05, 0x13, 0x13, 0x26, 0x30, 0x1f };
static const u8 st7701s_vga_on_p9[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x11 };
static const u8 st7701s_vga_on_p10[] = { 0xb0, 0x65 };
static const u8 st7701s_vga_on_p11[] = { 0xb1, 0x82 };
static const u8 st7701s_vga_on_p12[] = { 0xb2, 0x82 };
static const u8 st7701s_vga_on_p13[] = { 0xb3, 0x80 };
static const u8 st7701s_vga_on_p14[] = { 0xb5, 0x42 };
static const u8 st7701s_vga_on_p15[] = { 0xb7, 0x85 };
static const u8 st7701s_vga_on_p16[] = { 0xb8, 0x20 };
static const u8 st7701s_vga_on_p17[] = { 0xc1, 0x78 };
static const u8 st7701s_vga_on_p18[] = { 0xc2, 0x78 };
static const u8 st7701s_vga_on_p19[] = { 0xd0, 0x88 };
static const u8 st7701s_vga_on_p20[] = { 0xee, 0x42 };
static const u8 st7701s_vga_on_p21[] = { 0xe0, 0x00, 0x00, 0x02 };
static const u8 st7701s_vga_on_p22[] = { 0xe1, 0x04, 0xa0, 0x06, 0xa0, 0x05, 0xa0, 0x07, 0xa0, 0x00, 0x44, 0x44 };
static const u8 st7701s_vga_on_p23[] = { 0xe2, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };
static const u8 st7701s_vga_on_p24[] = { 0xe3, 0x00, 0x00, 0x22, 0x22 };
static const u8 st7701s_vga_on_p25[] = { 0xe4, 0x44, 0x44 };
static const u8 st7701s_vga_on_p26[] = { 0xe5, 0x0c, 0x90, 0xa0, 0xa0, 0x0e, 0x92, 0xa0, 0xa0, 0x08, 0x8c, 0xa0, 0xa0, 0x0a, 0x8e, 0xa0, 0xa0 };
static const u8 st7701s_vga_on_p27[] = { 0xe6, 0x00, 0x00, 0x22, 0x22 };
static const u8 st7701s_vga_on_p28[] = { 0xe7, 0x44, 0x44 };
static const u8 st7701s_vga_on_p29[] = { 0xe8, 0x0d, 0x91, 0xa0, 0xa0, 0x0f, 0x93, 0xa0, 0xa0, 0x09, 0x8d, 0xa0, 0xa0, 0x0b, 0x8f, 0xa0, 0xa0 };
static const u8 st7701s_vga_on_p30[] = { 0xeb, 0x00, 0x00, 0xe4, 0xe4, 0x44, 0x00, 0x40 };
static const u8 st7701s_vga_on_p31[] = { 0xed, 0xff, 0xf5, 0x47, 0x6f, 0x0b, 0xa1, 0xab, 0xff, 0xff, 0xba, 0x1a, 0xb0, 0xf6, 0x74, 0x5f, 0xff };
static const u8 st7701s_vga_on_p32[] = { 0xef, 0x08, 0x08, 0x08, 0x40, 0x3f, 0x64 };
static const u8 st7701s_vga_on_p33[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x00 };
static const u8 st7701s_vga_on_p34[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x13 };
static const u8 st7701s_vga_on_p35[] = { 0xe6, 0x16, 0x7c };
static const u8 st7701s_vga_on_p36[] = { 0xe8, 0x00, 0x0e };
static const u8 st7701s_vga_on_p37[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x00 };
static const u8 st7701s_vga_on_p38[] = { 0x11, 0x00 };
static const u8 st7701s_vga_on_p39[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x13 };
static const u8 st7701s_vga_on_p40[] = { 0xe8, 0x00, 0x0c };
static const u8 st7701s_vga_on_p41[] = { 0xe8, 0x00, 0x00 };
static const u8 st7701s_vga_on_p42[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x00 };
static const u8 st7701s_vga_on_p43[] = { 0x29, 0x00 };
static const u8 st7701s_vga_on_p44[] = { 0x35, 0x00 };
static const struct cat_dsi_cmd st7701s_vga_on[] = {
	{ 0x29, 0, 6, st7701s_vga_on_p0 },
	{ 0x29, 0, 2, st7701s_vga_on_p1 },
	{ 0x29, 0, 6, st7701s_vga_on_p2 },
	{ 0x29, 0, 3, st7701s_vga_on_p3 },
	{ 0x29, 0, 3, st7701s_vga_on_p4 },
	{ 0x29, 0, 3, st7701s_vga_on_p5 },
	{ 0x29, 0, 2, st7701s_vga_on_p6 },
	{ 0x29, 0, 17, st7701s_vga_on_p7 },
	{ 0x29, 0, 17, st7701s_vga_on_p8 },
	{ 0x29, 0, 6, st7701s_vga_on_p9 },
	{ 0x29, 0, 2, st7701s_vga_on_p10 },
	{ 0x29, 0, 2, st7701s_vga_on_p11 },
	{ 0x29, 0, 2, st7701s_vga_on_p12 },
	{ 0x29, 0, 2, st7701s_vga_on_p13 },
	{ 0x29, 0, 2, st7701s_vga_on_p14 },
	{ 0x29, 0, 2, st7701s_vga_on_p15 },
	{ 0x29, 0, 2, st7701s_vga_on_p16 },
	{ 0x29, 0, 2, st7701s_vga_on_p17 },
	{ 0x29, 0, 2, st7701s_vga_on_p18 },
	{ 0x29, 0, 2, st7701s_vga_on_p19 },
	{ 0x29, 0, 2, st7701s_vga_on_p20 },
	{ 0x29, 0, 4, st7701s_vga_on_p21 },
	{ 0x29, 0, 12, st7701s_vga_on_p22 },
	{ 0x29, 0, 13, st7701s_vga_on_p23 },
	{ 0x29, 0, 5, st7701s_vga_on_p24 },
	{ 0x29, 0, 3, st7701s_vga_on_p25 },
	{ 0x29, 0, 17, st7701s_vga_on_p26 },
	{ 0x29, 0, 5, st7701s_vga_on_p27 },
	{ 0x29, 0, 3, st7701s_vga_on_p28 },
	{ 0x29, 0, 17, st7701s_vga_on_p29 },
	{ 0x29, 0, 8, st7701s_vga_on_p30 },
	{ 0x29, 0, 17, st7701s_vga_on_p31 },
	{ 0x29, 0, 7, st7701s_vga_on_p32 },
	{ 0x29, 0, 6, st7701s_vga_on_p33 },
	{ 0x29, 0, 6, st7701s_vga_on_p34 },
	{ 0x29, 0, 3, st7701s_vga_on_p35 },
	{ 0x29, 0, 3, st7701s_vga_on_p36 },
	{ 0x29, 0, 6, st7701s_vga_on_p37 },
	{ 0x05, 120, 2, st7701s_vga_on_p38 },
	{ 0x29, 0, 6, st7701s_vga_on_p39 },
	{ 0x29, 0, 3, st7701s_vga_on_p40 },
	{ 0x29, 0, 3, st7701s_vga_on_p41 },
	{ 0x29, 0, 6, st7701s_vga_on_p42 },
	{ 0x05, 20, 2, st7701s_vga_on_p43 },
	{ 0x29, 0, 2, st7701s_vga_on_p44 },
};
static const u8 st7701s_vga_off_p0[] = { 0x28, 0x00 };
static const u8 st7701s_vga_off_p1[] = { 0x10, 0x00 };
static const struct cat_dsi_cmd st7701s_vga_off[] = {
	{ 0x05, 50, 2, st7701s_vga_off_p0 },
	{ 0x05, 120, 2, st7701s_vga_off_p1 },
};

static const struct cat_s22flip_panel_desc st7701s_vga_desc = {
	.name = "st7701s_vga",
	.mode = {
		.clock = (480 + 160 + 20 + 60) * (640 + 44 + 4 + 82) * 60 / 1000,
		.hdisplay = 480,
		.hsync_start = 480 + 160,
		.hsync_end = 480 + 160 + 20,
		.htotal = 480 + 160 + 20 + 60,
		.vdisplay = 640,
		.vsync_start = 640 + 44,
		.vsync_end = 640 + 44 + 4,
		.vtotal = 640 + 44 + 4 + 82,
		.width_mm = 43,
		.height_mm = 58,
		.type = DRM_MODE_TYPE_DRIVER,
	},
	.reset_ms = { 120, 120, 120 },
	.on_cmds = st7701s_vga_on,
	.num_on_cmds = ARRAY_SIZE(st7701s_vga_on),
	.off_cmds = st7701s_vga_off,
	.num_off_cmds = ARRAY_SIZE(st7701s_vga_off),
};

/* ===== jd9161z_boe_ips (qcom,mdss_dsi_jd9161z_boe_ips_video) ===== */
static const u8 jd9161z_boe_ips_on_p0[] = { 0xdf, 0x91, 0x62, 0xf3 };
static const u8 jd9161z_boe_ips_on_p1[] = { 0xb7, 0x10, 0x35, 0x7f, 0x00, 0x16, 0x72 };
static const u8 jd9161z_boe_ips_on_p2[] = { 0xb9, 0x43, 0x03, 0x00, 0x77 };
static const u8 jd9161z_boe_ips_on_p3[] = { 0xbb, 0x68, 0x19, 0xb2, 0xb2, 0xb2, 0x60, 0xc0, 0x40, 0x50, 0x50, 0x60 };
static const u8 jd9161z_boe_ips_on_p4[] = { 0xbc, 0x73, 0x14 };
static const u8 jd9161z_boe_ips_on_p5[] = { 0xc0, 0x26 };
static const u8 jd9161z_boe_ips_on_p6[] = { 0xc3, 0x74, 0x04, 0x04, 0x08, 0x00, 0x08, 0x04, 0x08, 0x08, 0x00, 0x08, 0x82, 0x04, 0x82 };
static const u8 jd9161z_boe_ips_on_p7[] = { 0xc4, 0x10, 0x40, 0x92, 0x0e, 0x09 };
static const u8 jd9161z_boe_ips_on_p8[] = { 0xc8, 0x7f, 0x71, 0x64, 0x5b, 0x59, 0x4b, 0x51, 0x3c, 0x54, 0x52, 0x50, 0x6c, 0x57, 0x5c, 0x4c, 0x45, 0x36, 0x24, 0x18, 0x7f, 0x71, 0x64, 0x5b, 0x59, 0x4b, 0x51, 0x3c, 0x54, 0x52, 0x50, 0x6c, 0x57, 0x5c, 0x4c, 0x45, 0x36, 0x24, 0x18 };
static const u8 jd9161z_boe_ips_on_p9[] = { 0xd0, 0x1f, 0x1f, 0x1f, 0x0b, 0x09, 0x07, 0x05, 0x1f, 0x01, 0x1f, 0x1e, 0x03, 0x1e, 0x1f, 0x1f, 0x1f };
static const u8 jd9161z_boe_ips_on_p10[] = { 0xd1, 0x1f, 0x1f, 0x1f, 0x0a, 0x08, 0x06, 0x04, 0x1f, 0x00, 0x1f, 0x1e, 0x02, 0x1e, 0x1f, 0x1f, 0x1f };
static const u8 jd9161z_boe_ips_on_p11[] = { 0xd2, 0x1f, 0x1f, 0x1f, 0x04, 0x06, 0x08, 0x0a, 0x1f, 0x02, 0x1e, 0x1f, 0x00, 0x1e, 0x1f, 0x1f, 0x1f };
static const u8 jd9161z_boe_ips_on_p12[] = { 0xd3, 0x1f, 0x1f, 0x1f, 0x05, 0x07, 0x09, 0x0b, 0x1f, 0x03, 0x1e, 0x1f, 0x01, 0x1e, 0x1f, 0x1f, 0x1f };
static const u8 jd9161z_boe_ips_on_p13[] = { 0xd4, 0x30, 0x00, 0x00, 0x00, 0x00, 0x01, 0x30, 0x00, 0x03, 0x03, 0x50, 0x03, 0x50, 0x05, 0x00, 0x00, 0x00, 0xcc, 0x2d, 0x73, 0x03, 0x03, 0x50, 0x08, 0x25, 0x00, 0x63, 0x03, 0x00 };
static const u8 jd9161z_boe_ips_on_p14[] = { 0xd5, 0x30, 0x08, 0x80, 0x10, 0x0c, 0x00, 0x00, 0x08, 0x00, 0x00, 0x06, 0x60, 0x00, 0x07, 0x50, 0x00, 0x33, 0xc0, 0x00, 0x60, 0xc0, 0x00, 0x00, 0x00, 0x03, 0x60, 0x06, 0x10, 0x00, 0x00, 0x0f, 0x4f, 0x00, 0x10, 0x1f, 0x3f };
static const u8 jd9161z_boe_ips_on_p15[] = { 0xde, 0x02 };
static const u8 jd9161z_boe_ips_on_p16[] = { 0xc1, 0x60 };
static const u8 jd9161z_boe_ips_on_p17[] = { 0xc2, 0x00, 0x18, 0x08, 0x1e, 0x25, 0x7c, 0xc7 };
static const u8 jd9161z_boe_ips_on_p18[] = { 0xde, 0x00 };
static const u8 jd9161z_boe_ips_on_p19[] = { 0xbe, 0x4e };
static const u8 jd9161z_boe_ips_on_p20[] = { 0x11, 0x00 };
static const u8 jd9161z_boe_ips_on_p21[] = { 0x29, 0x00 };
static const u8 jd9161z_boe_ips_on_p22[] = { 0x35, 0x00 };
static const struct cat_dsi_cmd jd9161z_boe_ips_on[] = {
	{ 0x29, 0, 4, jd9161z_boe_ips_on_p0 },
	{ 0x29, 0, 7, jd9161z_boe_ips_on_p1 },
	{ 0x29, 0, 5, jd9161z_boe_ips_on_p2 },
	{ 0x29, 0, 12, jd9161z_boe_ips_on_p3 },
	{ 0x29, 0, 3, jd9161z_boe_ips_on_p4 },
	{ 0x29, 0, 2, jd9161z_boe_ips_on_p5 },
	{ 0x29, 0, 15, jd9161z_boe_ips_on_p6 },
	{ 0x29, 0, 6, jd9161z_boe_ips_on_p7 },
	{ 0x29, 0, 39, jd9161z_boe_ips_on_p8 },
	{ 0x29, 0, 17, jd9161z_boe_ips_on_p9 },
	{ 0x29, 0, 17, jd9161z_boe_ips_on_p10 },
	{ 0x29, 0, 17, jd9161z_boe_ips_on_p11 },
	{ 0x29, 0, 17, jd9161z_boe_ips_on_p12 },
	{ 0x29, 0, 30, jd9161z_boe_ips_on_p13 },
	{ 0x29, 0, 37, jd9161z_boe_ips_on_p14 },
	{ 0x29, 0, 2, jd9161z_boe_ips_on_p15 },
	{ 0x29, 0, 2, jd9161z_boe_ips_on_p16 },
	{ 0x29, 0, 8, jd9161z_boe_ips_on_p17 },
	{ 0x29, 0, 2, jd9161z_boe_ips_on_p18 },
	{ 0x29, 0, 2, jd9161z_boe_ips_on_p19 },
	{ 0x05, 120, 2, jd9161z_boe_ips_on_p20 },
	{ 0x05, 20, 2, jd9161z_boe_ips_on_p21 },
	{ 0x29, 0, 2, jd9161z_boe_ips_on_p22 },
};
static const u8 jd9161z_boe_ips_off_p0[] = { 0x28, 0x00 };
static const u8 jd9161z_boe_ips_off_p1[] = { 0x10, 0x00 };
static const struct cat_dsi_cmd jd9161z_boe_ips_off[] = {
	{ 0x05, 18, 2, jd9161z_boe_ips_off_p0 },
	{ 0x05, 120, 2, jd9161z_boe_ips_off_p1 },
};

static const struct cat_s22flip_panel_desc jd9161z_boe_ips_desc = {
	.name = "jd9161z_boe_ips",
	.mode = {
		.clock = (480 + 160 + 20 + 60) * (640 + 24 + 4 + 12) * 60 / 1000,
		.hdisplay = 480,
		.hsync_start = 480 + 160,
		.hsync_end = 480 + 160 + 20,
		.htotal = 480 + 160 + 20 + 60,
		.vdisplay = 640,
		.vsync_start = 640 + 24,
		.vsync_end = 640 + 24 + 4,
		.vtotal = 640 + 24 + 4 + 12,
		.width_mm = 43,
		.height_mm = 58,
		.type = DRM_MODE_TYPE_DRIVER,
	},
	.reset_ms = { 120, 120, 120 },
	.on_cmds = jd9161z_boe_ips_on,
	.num_on_cmds = ARRAY_SIZE(jd9161z_boe_ips_on),
	.off_cmds = jd9161z_boe_ips_off,
	.num_off_cmds = ARRAY_SIZE(jd9161z_boe_ips_off),
};

/* ===== gc9503v_jutai_vga (qcom,mdss_dsi_gc9503v_jutai_vga_video) ===== */
static const u8 gc9503v_jutai_vga_on_p0[] = { 0xf0, 0x55, 0xaa, 0x52, 0x08, 0x00 };
static const u8 gc9503v_jutai_vga_on_p1[] = { 0xf6, 0x5a, 0x87 };
static const u8 gc9503v_jutai_vga_on_p2[] = { 0xc0, 0xff };
static const u8 gc9503v_jutai_vga_on_p3[] = { 0xc1, 0x28 };
static const u8 gc9503v_jutai_vga_on_p4[] = { 0xc2, 0x0e };
static const u8 gc9503v_jutai_vga_on_p5[] = { 0xc6, 0xf8 };
static const u8 gc9503v_jutai_vga_on_p6[] = { 0xcd, 0x25 };
static const u8 gc9503v_jutai_vga_on_p7[] = { 0xc9, 0x10 };
static const u8 gc9503v_jutai_vga_on_p8[] = { 0xf8, 0x8a };
static const u8 gc9503v_jutai_vga_on_p9[] = { 0xac, 0x65 };
static const u8 gc9503v_jutai_vga_on_p10[] = { 0xa7, 0x47 };
static const u8 gc9503v_jutai_vga_on_p11[] = { 0xa0, 0xdd };
static const u8 gc9503v_jutai_vga_on_p12[] = { 0x87, 0x04, 0x03, 0x66 };
static const u8 gc9503v_jutai_vga_on_p13[] = { 0x86, 0x99, 0xa3, 0xa3, 0x31 };
static const u8 gc9503v_jutai_vga_on_p14[] = { 0xfa, 0x08, 0x08, 0x00, 0x04 };
static const u8 gc9503v_jutai_vga_on_p15[] = { 0x71, 0x48 };
static const u8 gc9503v_jutai_vga_on_p16[] = { 0x72, 0x48 };
static const u8 gc9503v_jutai_vga_on_p17[] = { 0x73, 0x00, 0x44 };
static const u8 gc9503v_jutai_vga_on_p18[] = { 0xa3, 0xee };
static const u8 gc9503v_jutai_vga_on_p19[] = { 0xfd, 0x3c, 0x3c, 0x00 };
static const u8 gc9503v_jutai_vga_on_p20[] = { 0x97, 0xee };
static const u8 gc9503v_jutai_vga_on_p21[] = { 0x9a, 0x4a };
static const u8 gc9503v_jutai_vga_on_p22[] = { 0x9b, 0x22 };
static const u8 gc9503v_jutai_vga_on_p23[] = { 0x82, 0x20, 0x20 };
static const u8 gc9503v_jutai_vga_on_p24[] = { 0x80, 0x70 };
static const u8 gc9503v_jutai_vga_on_p25[] = { 0xb1, 0x10 };
static const u8 gc9503v_jutai_vga_on_p26[] = { 0x6d, 0x1e, 0x1e, 0x1e, 0x0c, 0x0b, 0x0a, 0x09, 0x1e, 0x01, 0x1f, 0x00, 0x07, 0x0d, 0x03, 0x1e, 0x1e, 0x1e, 0x1e, 0x06, 0x0e, 0x08, 0x00, 0x1f, 0x02, 0x1e, 0x11, 0x12, 0x13, 0x14, 0x1e, 0x1e, 0x1e };
static const u8 gc9503v_jutai_vga_on_p27[] = { 0x64, 0x38, 0x09, 0x02, 0xb2, 0x03, 0x03, 0x38, 0x07, 0x02, 0xb4, 0x03, 0x03, 0x7a, 0x7a, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p28[] = { 0x65, 0x38, 0x05, 0x02, 0xb6, 0x03, 0x03, 0x38, 0x03, 0x02, 0xb8, 0x03, 0x03, 0x7a, 0x7a, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p29[] = { 0x66, 0x72, 0xc6, 0x02, 0xba, 0x03, 0x03, 0x72, 0xc6, 0x02, 0xba, 0x03, 0x03, 0x7a, 0x7a, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p30[] = { 0x60, 0x38, 0x0d, 0x7a, 0x7a, 0x38, 0x0c, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p31[] = { 0x61, 0xb2, 0xba, 0x7a, 0x7a, 0xb2, 0xbb, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p32[] = { 0x62, 0xb2, 0xba, 0x7a, 0x7a, 0xb2, 0xbb, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p33[] = { 0x63, 0x38, 0x0b, 0x7a, 0x7a, 0x38, 0x0a, 0x7a, 0x7a };
static const u8 gc9503v_jutai_vga_on_p34[] = { 0x6b, 0x07 };
static const u8 gc9503v_jutai_vga_on_p35[] = { 0x7a, 0x13, 0x1a };
static const u8 gc9503v_jutai_vga_on_p36[] = { 0x7b, 0x13, 0x1a };
static const u8 gc9503v_jutai_vga_on_p37[] = { 0xd1, 0x00, 0x00, 0x00, 0x11, 0x00, 0x2c, 0x00, 0x4b, 0x00, 0x60, 0x00, 0x86, 0x00, 0xa4, 0x00, 0xd7, 0x01, 0x00, 0x01, 0x44, 0x01, 0x7d, 0x01, 0xda, 0x02, 0x29, 0x02, 0x2b, 0x02, 0x76, 0x02, 0xcb, 0x03, 0x05, 0x03, 0x53, 0x03, 0x90, 0x03, 0xb9, 0x03, 0xc8, 0x03, 0xdb, 0x03, 0xe7, 0x03, 0xf4, 0x03, 0xfb, 0x03, 0xff };
static const u8 gc9503v_jutai_vga_on_p38[] = { 0xd2, 0x00, 0x00, 0x00, 0x11, 0x00, 0x2c, 0x00, 0x4b, 0x00, 0x60, 0x00, 0x86, 0x00, 0xa4, 0x00, 0xd7, 0x01, 0x00, 0x01, 0x44, 0x01, 0x7d, 0x01, 0xda, 0x02, 0x29, 0x02, 0x2b, 0x02, 0x76, 0x02, 0xcb, 0x03, 0x05, 0x03, 0x53, 0x03, 0x90, 0x03, 0xb9, 0x03, 0xc8, 0x03, 0xdb, 0x03, 0xe7, 0x03, 0xf4, 0x03, 0xfb, 0x03, 0xff };
static const u8 gc9503v_jutai_vga_on_p39[] = { 0xd3, 0x00, 0x00, 0x00, 0x11, 0x00, 0x2c, 0x00, 0x4b, 0x00, 0x60, 0x00, 0x86, 0x00, 0xa4, 0x00, 0xd7, 0x01, 0x00, 0x01, 0x44, 0x01, 0x7d, 0x01, 0xda, 0x02, 0x29, 0x02, 0x2b, 0x02, 0x76, 0x02, 0xcb, 0x03, 0x05, 0x03, 0x53, 0x03, 0x90, 0x03, 0xb9, 0x03, 0xc8, 0x03, 0xdb, 0x03, 0xe7, 0x03, 0xf4, 0x03, 0xfb, 0x03, 0xff };
static const u8 gc9503v_jutai_vga_on_p40[] = { 0xd4, 0x00, 0x00, 0x00, 0x11, 0x00, 0x2c, 0x00, 0x4b, 0x00, 0x60, 0x00, 0x86, 0x00, 0xa4, 0x00, 0xd7, 0x01, 0x00, 0x01, 0x44, 0x01, 0x7d, 0x01, 0xda, 0x02, 0x29, 0x02, 0x2b, 0x02, 0x76, 0x02, 0xcb, 0x03, 0x05, 0x03, 0x53, 0x03, 0x90, 0x03, 0xb9, 0x03, 0xc8, 0x03, 0xdb, 0x03, 0xe7, 0x03, 0xf4, 0x03, 0xfb, 0x03, 0xff };
static const u8 gc9503v_jutai_vga_on_p41[] = { 0xd5, 0x00, 0x00, 0x00, 0x11, 0x00, 0x2c, 0x00, 0x4b, 0x00, 0x60, 0x00, 0x86, 0x00, 0xa4, 0x00, 0xd7, 0x01, 0x00, 0x01, 0x44, 0x01, 0x7d, 0x01, 0xda, 0x02, 0x29, 0x02, 0x2b, 0x02, 0x76, 0x02, 0xcb, 0x03, 0x05, 0x03, 0x53, 0x03, 0x90, 0x03, 0xb9, 0x03, 0xc8, 0x03, 0xdb, 0x03, 0xe7, 0x03, 0xf4, 0x03, 0xfb, 0x03, 0xff };
static const u8 gc9503v_jutai_vga_on_p42[] = { 0xd6, 0x00, 0x00, 0x00, 0x11, 0x00, 0x2c, 0x00, 0x4b, 0x00, 0x60, 0x00, 0x86, 0x00, 0xa4, 0x00, 0xd7, 0x01, 0x00, 0x01, 0x44, 0x01, 0x7d, 0x01, 0xda, 0x02, 0x29, 0x02, 0x2b, 0x02, 0x76, 0x02, 0xcb, 0x03, 0x05, 0x03, 0x53, 0x03, 0x90, 0x03, 0xb9, 0x03, 0xc8, 0x03, 0xdb, 0x03, 0xe7, 0x03, 0xf4, 0x03, 0xfb, 0x03, 0xff };
static const u8 gc9503v_jutai_vga_on_p43[] = { 0x11, 0x00 };
static const struct cat_dsi_cmd gc9503v_jutai_vga_on[] = {
	{ 0x29, 0, 6, gc9503v_jutai_vga_on_p0 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_on_p1 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p2 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p3 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p4 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p5 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p6 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p7 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p8 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p9 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p10 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p11 },
	{ 0x29, 0, 4, gc9503v_jutai_vga_on_p12 },
	{ 0x29, 0, 5, gc9503v_jutai_vga_on_p13 },
	{ 0x29, 0, 5, gc9503v_jutai_vga_on_p14 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p15 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p16 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_on_p17 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p18 },
	{ 0x29, 0, 4, gc9503v_jutai_vga_on_p19 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p20 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p21 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p22 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_on_p23 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p24 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p25 },
	{ 0x29, 0, 33, gc9503v_jutai_vga_on_p26 },
	{ 0x29, 0, 17, gc9503v_jutai_vga_on_p27 },
	{ 0x29, 0, 17, gc9503v_jutai_vga_on_p28 },
	{ 0x29, 0, 17, gc9503v_jutai_vga_on_p29 },
	{ 0x29, 0, 9, gc9503v_jutai_vga_on_p30 },
	{ 0x29, 0, 9, gc9503v_jutai_vga_on_p31 },
	{ 0x29, 0, 9, gc9503v_jutai_vga_on_p32 },
	{ 0x29, 0, 9, gc9503v_jutai_vga_on_p33 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_on_p34 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_on_p35 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_on_p36 },
	{ 0x29, 0, 53, gc9503v_jutai_vga_on_p37 },
	{ 0x29, 0, 53, gc9503v_jutai_vga_on_p38 },
	{ 0x29, 0, 53, gc9503v_jutai_vga_on_p39 },
	{ 0x29, 0, 53, gc9503v_jutai_vga_on_p40 },
	{ 0x29, 0, 53, gc9503v_jutai_vga_on_p41 },
	{ 0x29, 0, 53, gc9503v_jutai_vga_on_p42 },
	{ 0x05, 120, 2, gc9503v_jutai_vga_on_p43 },
};
static const u8 gc9503v_jutai_vga_off_p0[] = { 0xf0, 0x55, 0xaa, 0x52, 0x08, 0x00 };
static const u8 gc9503v_jutai_vga_off_p1[] = { 0xc1, 0x3f };
static const u8 gc9503v_jutai_vga_off_p2[] = { 0x6c, 0x60 };
static const u8 gc9503v_jutai_vga_off_p3[] = { 0xb1, 0x00 };
static const u8 gc9503v_jutai_vga_off_p4[] = { 0xfa, 0x7f, 0x00, 0x00, 0x00 };
static const u8 gc9503v_jutai_vga_off_p5[] = { 0x6c, 0x50 };
static const u8 gc9503v_jutai_vga_off_p6[] = { 0x28, 0x00 };
static const u8 gc9503v_jutai_vga_off_p7[] = { 0x10, 0x00 };
static const u8 gc9503v_jutai_vga_off_p8[] = { 0xf0, 0x55, 0xaa, 0x52, 0x08, 0x00 };
static const u8 gc9503v_jutai_vga_off_p9[] = { 0xc2, 0xce };
static const u8 gc9503v_jutai_vga_off_p10[] = { 0xc3, 0xcd };
static const u8 gc9503v_jutai_vga_off_p11[] = { 0xc6, 0xfc };
static const u8 gc9503v_jutai_vga_off_p12[] = { 0xc5, 0x03 };
static const u8 gc9503v_jutai_vga_off_p13[] = { 0xcd, 0x64 };
static const u8 gc9503v_jutai_vga_off_p14[] = { 0xc4, 0xff };
static const u8 gc9503v_jutai_vga_off_p15[] = { 0xc9, 0xcd };
static const u8 gc9503v_jutai_vga_off_p16[] = { 0xf6, 0x5a, 0x87 };
static const u8 gc9503v_jutai_vga_off_p17[] = { 0xfd, 0xaa, 0xaa, 0x0a };
static const u8 gc9503v_jutai_vga_off_p18[] = { 0xfe, 0x6a, 0x0a };
static const u8 gc9503v_jutai_vga_off_p19[] = { 0x78, 0x2a, 0xaa };
static const u8 gc9503v_jutai_vga_off_p20[] = { 0x92, 0x17, 0x08 };
static const u8 gc9503v_jutai_vga_off_p21[] = { 0x77, 0xaa, 0x2a };
static const u8 gc9503v_jutai_vga_off_p22[] = { 0x76, 0xaa, 0xaa };
static const u8 gc9503v_jutai_vga_off_p23[] = { 0x84, 0x00 };
static const u8 gc9503v_jutai_vga_off_p24[] = { 0x78, 0x2b, 0xba };
static const u8 gc9503v_jutai_vga_off_p25[] = { 0x89, 0x73 };
static const u8 gc9503v_jutai_vga_off_p26[] = { 0x88, 0x3a };
static const u8 gc9503v_jutai_vga_off_p27[] = { 0x85, 0xb0 };
static const u8 gc9503v_jutai_vga_off_p28[] = { 0x76, 0xeb, 0xaa };
static const u8 gc9503v_jutai_vga_off_p29[] = { 0x94, 0x80 };
static const u8 gc9503v_jutai_vga_off_p30[] = { 0x87, 0x04, 0x07, 0x30 };
static const u8 gc9503v_jutai_vga_off_p31[] = { 0x93, 0x27 };
static const u8 gc9503v_jutai_vga_off_p32[] = { 0xaf, 0x02 };
static const struct cat_dsi_cmd gc9503v_jutai_vga_off[] = {
	{ 0x29, 0, 6, gc9503v_jutai_vga_off_p0 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p1 },
	{ 0x29, 20, 2, gc9503v_jutai_vga_off_p2 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p3 },
	{ 0x29, 20, 5, gc9503v_jutai_vga_off_p4 },
	{ 0x29, 50, 2, gc9503v_jutai_vga_off_p5 },
	{ 0x05, 50, 2, gc9503v_jutai_vga_off_p6 },
	{ 0x05, 120, 2, gc9503v_jutai_vga_off_p7 },
	{ 0x29, 0, 6, gc9503v_jutai_vga_off_p8 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p9 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p10 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p11 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p12 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p13 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p14 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p15 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p16 },
	{ 0x29, 0, 4, gc9503v_jutai_vga_off_p17 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p18 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p19 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p20 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p21 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p22 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p23 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p24 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p25 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p26 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p27 },
	{ 0x29, 0, 3, gc9503v_jutai_vga_off_p28 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p29 },
	{ 0x29, 0, 4, gc9503v_jutai_vga_off_p30 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p31 },
	{ 0x29, 0, 2, gc9503v_jutai_vga_off_p32 },
};

static const struct cat_s22flip_panel_desc gc9503v_jutai_vga_desc = {
	.name = "gc9503v_jutai_vga",
	.mode = {
		.clock = (480 + 160 + 20 + 60) * (640 + 44 + 4 + 82) * 60 / 1000,
		.hdisplay = 480,
		.hsync_start = 480 + 160,
		.hsync_end = 480 + 160 + 20,
		.htotal = 480 + 160 + 20 + 60,
		.vdisplay = 640,
		.vsync_start = 640 + 44,
		.vsync_end = 640 + 44 + 4,
		.vtotal = 640 + 44 + 4 + 82,
		.width_mm = 43,
		.height_mm = 58,
		.type = DRM_MODE_TYPE_DRIVER,
	},
	.reset_ms = { 10, 10, 120 },
	.on_cmds = gc9503v_jutai_vga_on,
	.num_on_cmds = ARRAY_SIZE(gc9503v_jutai_vga_on),
	.off_cmds = gc9503v_jutai_vga_off,
	.num_off_cmds = ARRAY_SIZE(gc9503v_jutai_vga_off),
};

/* ===== rouxian_st7701s_boe (qcom,mdss_dsi_rouxian_st7701s_boe_video) ===== */
static const u8 rouxian_st7701s_boe_on_p0[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x13 };
static const u8 rouxian_st7701s_boe_on_p1[] = { 0xef, 0x08 };
static const u8 rouxian_st7701s_boe_on_p2[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x10 };
static const u8 rouxian_st7701s_boe_on_p3[] = { 0xc0, 0x4f, 0x00 };
static const u8 rouxian_st7701s_boe_on_p4[] = { 0xc1, 0x10, 0x0c };
static const u8 rouxian_st7701s_boe_on_p5[] = { 0xc2, 0x01, 0x14 };
static const u8 rouxian_st7701s_boe_on_p6[] = { 0xcc, 0x10 };
static const u8 rouxian_st7701s_boe_on_p7[] = { 0xb0, 0x0a, 0x18, 0x1e, 0x12, 0x16, 0x0c, 0x0e, 0x0d, 0x0c, 0x29, 0x06, 0x14, 0x13, 0x29, 0x33, 0x1c };
static const u8 rouxian_st7701s_boe_on_p8[] = { 0xb1, 0x0a, 0x19, 0x21, 0x0a, 0x0c, 0x00, 0x0c, 0x03, 0x03, 0x23, 0x01, 0x0e, 0x0c, 0x27, 0x2b, 0x1c };
static const u8 rouxian_st7701s_boe_on_p9[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x11 };
static const u8 rouxian_st7701s_boe_on_p10[] = { 0xb0, 0x5d };
static const u8 rouxian_st7701s_boe_on_p11[] = { 0xb1, 0x48 };
static const u8 rouxian_st7701s_boe_on_p12[] = { 0xb2, 0x84 };
static const u8 rouxian_st7701s_boe_on_p13[] = { 0xb3, 0x80 };
static const u8 rouxian_st7701s_boe_on_p14[] = { 0xb5, 0x4d };
static const u8 rouxian_st7701s_boe_on_p15[] = { 0xb7, 0x85 };
static const u8 rouxian_st7701s_boe_on_p16[] = { 0xb8, 0x20 };
static const u8 rouxian_st7701s_boe_on_p17[] = { 0xc1, 0x78 };
static const u8 rouxian_st7701s_boe_on_p18[] = { 0xc2, 0x78 };
static const u8 rouxian_st7701s_boe_on_p19[] = { 0xd0, 0x88 };
static const u8 rouxian_st7701s_boe_on_p20[] = { 0xe0, 0x00, 0x00, 0x02 };
static const u8 rouxian_st7701s_boe_on_p21[] = { 0xe1, 0x06, 0xa0, 0x08, 0xa0, 0x05, 0xa0, 0x07, 0xa0, 0x00, 0x44, 0x44 };
static const u8 rouxian_st7701s_boe_on_p22[] = { 0xe2, 0x20, 0x20, 0x44, 0x44, 0x96, 0xa0, 0x00, 0x00, 0x96, 0xa0, 0x00, 0x00 };
static const u8 rouxian_st7701s_boe_on_p23[] = { 0xe3, 0x00, 0x00, 0x22, 0x22 };
static const u8 rouxian_st7701s_boe_on_p24[] = { 0xe4, 0x44, 0x44 };
static const u8 rouxian_st7701s_boe_on_p25[] = { 0xe5, 0x0d, 0x91, 0x0a, 0xa0, 0x0f, 0x93, 0x0a, 0xa0, 0x09, 0x8d, 0x0a, 0xa0, 0x0b, 0x8f, 0x0a, 0xa0 };
static const u8 rouxian_st7701s_boe_on_p26[] = { 0xe6, 0x00, 0x00, 0x22, 0x22 };
static const u8 rouxian_st7701s_boe_on_p27[] = { 0xe7, 0x44, 0x44 };
static const u8 rouxian_st7701s_boe_on_p28[] = { 0xe8, 0x0c, 0x90, 0x0a, 0xa0, 0x0e, 0x92, 0x0a, 0xa0, 0x08, 0x8c, 0x0a, 0xa0, 0x0a, 0x8e, 0x0a, 0xa0 };
static const u8 rouxian_st7701s_boe_on_p29[] = { 0xe9, 0x36, 0x00 };
static const u8 rouxian_st7701s_boe_on_p30[] = { 0xeb, 0x00, 0x01, 0xe4, 0xe4, 0x44, 0x88, 0x40 };
static const u8 rouxian_st7701s_boe_on_p31[] = { 0xed, 0xff, 0x45, 0x67, 0xfa, 0x01, 0x2b, 0xcf, 0xff, 0xff, 0xfc, 0xb2, 0x10, 0xaf, 0x76, 0x54, 0xff };
static const u8 rouxian_st7701s_boe_on_p32[] = { 0xef, 0x10, 0x0d, 0x04, 0x08, 0x3f, 0x1f };
static const u8 rouxian_st7701s_boe_on_p33[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x13 };
static const u8 rouxian_st7701s_boe_on_p34[] = { 0xe6, 0x16 };
static const u8 rouxian_st7701s_boe_on_p35[] = { 0xe8, 0x00, 0x0e };
static const u8 rouxian_st7701s_boe_on_p36[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x00 };
static const u8 rouxian_st7701s_boe_on_p37[] = { 0x11, 0x00 };
static const u8 rouxian_st7701s_boe_on_p38[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x13 };
static const u8 rouxian_st7701s_boe_on_p39[] = { 0xe8, 0x00, 0x0c };
static const u8 rouxian_st7701s_boe_on_p40[] = { 0xe8, 0x00, 0x00 };
static const u8 rouxian_st7701s_boe_on_p41[] = { 0xff, 0x77, 0x01, 0x00, 0x00, 0x00 };
static const u8 rouxian_st7701s_boe_on_p42[] = { 0x29, 0x00 };
static const u8 rouxian_st7701s_boe_on_p43[] = { 0x35, 0x00 };
static const struct cat_dsi_cmd rouxian_st7701s_boe_on[] = {
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p0 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p1 },
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p2 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p3 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p4 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p5 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p6 },
	{ 0x29, 0, 17, rouxian_st7701s_boe_on_p7 },
	{ 0x29, 0, 17, rouxian_st7701s_boe_on_p8 },
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p9 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p10 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p11 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p12 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p13 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p14 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p15 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p16 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p17 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p18 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p19 },
	{ 0x29, 0, 4, rouxian_st7701s_boe_on_p20 },
	{ 0x29, 0, 12, rouxian_st7701s_boe_on_p21 },
	{ 0x29, 0, 13, rouxian_st7701s_boe_on_p22 },
	{ 0x29, 0, 5, rouxian_st7701s_boe_on_p23 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p24 },
	{ 0x29, 0, 17, rouxian_st7701s_boe_on_p25 },
	{ 0x29, 0, 5, rouxian_st7701s_boe_on_p26 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p27 },
	{ 0x29, 0, 17, rouxian_st7701s_boe_on_p28 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p29 },
	{ 0x29, 0, 8, rouxian_st7701s_boe_on_p30 },
	{ 0x29, 0, 17, rouxian_st7701s_boe_on_p31 },
	{ 0x29, 0, 7, rouxian_st7701s_boe_on_p32 },
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p33 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p34 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p35 },
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p36 },
	{ 0x05, 120, 2, rouxian_st7701s_boe_on_p37 },
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p38 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p39 },
	{ 0x29, 0, 3, rouxian_st7701s_boe_on_p40 },
	{ 0x29, 0, 6, rouxian_st7701s_boe_on_p41 },
	{ 0x05, 20, 2, rouxian_st7701s_boe_on_p42 },
	{ 0x29, 0, 2, rouxian_st7701s_boe_on_p43 },
};
static const u8 rouxian_st7701s_boe_off_p0[] = { 0x28, 0x00 };
static const u8 rouxian_st7701s_boe_off_p1[] = { 0x10, 0x00 };
static const struct cat_dsi_cmd rouxian_st7701s_boe_off[] = {
	{ 0x05, 50, 2, rouxian_st7701s_boe_off_p0 },
	{ 0x05, 120, 2, rouxian_st7701s_boe_off_p1 },
};

static const struct cat_s22flip_panel_desc rouxian_st7701s_boe_desc = {
	.name = "rouxian_st7701s_boe",
	.mode = {
		.clock = (480 + 160 + 20 + 60) * (640 + 44 + 4 + 82) * 60 / 1000,
		.hdisplay = 480,
		.hsync_start = 480 + 160,
		.hsync_end = 480 + 160 + 20,
		.htotal = 480 + 160 + 20 + 60,
		.vdisplay = 640,
		.vsync_start = 640 + 44,
		.vsync_end = 640 + 44 + 4,
		.vtotal = 640 + 44 + 4 + 82,
		.width_mm = 43,
		.height_mm = 58,
		.type = DRM_MODE_TYPE_DRIVER,
	},
	.reset_ms = { 120, 120, 120 },
	.on_cmds = rouxian_st7701s_boe_on,
	.num_on_cmds = ARRAY_SIZE(rouxian_st7701s_boe_on),
	.off_cmds = rouxian_st7701s_boe_off,
	.num_off_cmds = ARRAY_SIZE(rouxian_st7701s_boe_off),
};


static int cat_s22flip_send_cmds(struct mipi_dsi_device *dsi,
				 const struct cat_dsi_cmd *cmds, size_t count)
{
	struct mipi_dsi_multi_context dsi_ctx = { .dsi = dsi };
	size_t i;

	for (i = 0; i < count; i++) {
		const struct cat_dsi_cmd *c = &cmds[i];

		switch (c->dtype) {
		case MIPI_DSI_DCS_SHORT_WRITE: /* 0x05 */
		case MIPI_DSI_DCS_SHORT_WRITE_PARAM: /* 0x15 */
		case MIPI_DSI_DCS_LONG_WRITE: /* 0x39 */
			mipi_dsi_dcs_write_buffer_multi(&dsi_ctx, c->data, c->len);
			break;
		case MIPI_DSI_GENERIC_LONG_WRITE: /* 0x29 */
		default:
			mipi_dsi_generic_write_multi(&dsi_ctx, c->data, c->len);
			break;
		}
		if (dsi_ctx.accum_err)
			return dsi_ctx.accum_err;
		if (c->wait_ms)
			mipi_dsi_msleep(&dsi_ctx, c->wait_ms);
	}

	return dsi_ctx.accum_err;
}

static void cat_s22flip_panel_reset(struct cat_s22flip_panel *ctx)
{
	/*
	 * reset-gpios is GPIO_ACTIVE_LOW, so logical 0 = physical HIGH (inactive)
	 * and logical 1 = physical LOW (asserted reset).
	 * Stock reset-sequence = <1 d0 0 d1 1 d2>.
	 */
	gpiod_set_value_cansleep(ctx->reset_gpio, 0);
	msleep(ctx->desc->reset_ms[0]);
	gpiod_set_value_cansleep(ctx->reset_gpio, 1);
	msleep(ctx->desc->reset_ms[1]);
	gpiod_set_value_cansleep(ctx->reset_gpio, 0);
	msleep(ctx->desc->reset_ms[2]);
}

static int cat_s22flip_panel_prepare(struct drm_panel *panel)
{
	struct cat_s22flip_panel *ctx = to_cat_s22flip_panel(panel);
	struct device *dev = &ctx->dsi->dev;
	u8 pwr_mode = 0;
	int ret;

	ret = regulator_bulk_enable(ARRAY_SIZE(ctx->supplies), ctx->supplies);
	if (ret < 0) {
		dev_err(dev, "Failed to enable regulators: %d\n", ret);
		return ret;
	}

	cat_s22flip_panel_reset(ctx);

	ctx->dsi->mode_flags |= MIPI_DSI_MODE_LPM;
	ret = cat_s22flip_send_cmds(ctx->dsi, ctx->desc->on_cmds,
				    ctx->desc->num_on_cmds);
	if (ret < 0) {
		dev_err(dev, "Failed to initialize panel %s: %d\n",
			ctx->desc->name, ret);
		gpiod_set_value_cansleep(ctx->reset_gpio, 1);
		regulator_bulk_disable(ARRAY_SIZE(ctx->supplies), ctx->supplies);
		return ret;
	}

	ret = mipi_dsi_dcs_read(ctx->dsi, MIPI_DCS_GET_POWER_MODE, &pwr_mode, 1);
	if (ret < 0)
		dev_warn(dev, "%s: failed to read power mode (0x0a): %d\n",
			 ctx->desc->name, ret);
	else
		dev_info(dev, "%s: power mode (0x0a) = 0x%02x\n",
			 ctx->desc->name, pwr_mode);

	return 0;
}

static int cat_s22flip_panel_unprepare(struct drm_panel *panel)
{
	struct cat_s22flip_panel *ctx = to_cat_s22flip_panel(panel);
	struct device *dev = &ctx->dsi->dev;
	int ret;

	ctx->dsi->mode_flags &= ~MIPI_DSI_MODE_LPM;
	ret = cat_s22flip_send_cmds(ctx->dsi, ctx->desc->off_cmds,
				    ctx->desc->num_off_cmds);
	if (ret < 0)
		dev_err(dev, "Failed to un-initialize panel %s: %d\n",
			ctx->desc->name, ret);

	gpiod_set_value_cansleep(ctx->reset_gpio, 1);
	regulator_bulk_disable(ARRAY_SIZE(ctx->supplies), ctx->supplies);

	return 0;
}

static int cat_s22flip_panel_get_modes(struct drm_panel *panel,
				       struct drm_connector *connector)
{
	struct cat_s22flip_panel *ctx = to_cat_s22flip_panel(panel);

	return drm_connector_helper_get_modes_fixed(connector, &ctx->desc->mode);
}

static const struct drm_panel_funcs cat_s22flip_panel_funcs = {
	.prepare = cat_s22flip_panel_prepare,
	.unprepare = cat_s22flip_panel_unprepare,
	.get_modes = cat_s22flip_panel_get_modes,
};

static const struct cat_s22flip_panel_desc *
cat_s22flip_match_cmdline_str(const char *cmdline)
{
	const char *p;

	if (!cmdline)
		return NULL;

	p = strstr(cmdline, "mdss_mdp.panel=");
	if (!p)
		return NULL;

	/* Match most specific names first (rouxian_st7701s before st7701s) */
	if (strstr(p, "rouxian_st7701s") || strstr(p, "rouxian"))
		return &rouxian_st7701s_boe_desc;
	if (strstr(p, "jd9161z"))
		return &jd9161z_boe_ips_desc;
	if (strstr(p, "gc9503v"))
		return &gc9503v_jutai_vga_desc;
	if (strstr(p, "st7701s"))
		return &st7701s_vga_desc;

	return NULL;
}

static const struct cat_s22flip_panel_desc *
cat_s22flip_detect_panel(struct device *dev, const char **source)
{
	const struct cat_s22flip_panel_desc *desc;
	struct device_node *chosen;
	const char *bootargs = NULL;

	/* 1. Specific DTB compatible (e.g. patched by lk2nd via lk2nd,match-panel) */
	desc = of_device_get_match_data(dev);
	if (desc) {
		/*
		 * If the DTB still carries generic "cat,s22flip-panel" alongside
		 * default "cat,s22flip-st7701s", still allow cmdline override!
		 */
		if (!of_device_is_compatible(dev->of_node, "cat,s22flip-panel")) {
			*source = "dtb";
			return desc;
		}
	}

	/* 2. Parse mdss_mdp.panel=... from /chosen/bootargs (works in modules & built-in) */
	chosen = of_find_node_by_path("/chosen");
	if (chosen) {
		if (!of_property_read_string(chosen, "bootargs", &bootargs)) {
			const struct cat_s22flip_panel_desc *cmd_desc =
				cat_s22flip_match_cmdline_str(bootargs);
			if (cmd_desc) {
				of_node_put(chosen);
				*source = "bootargs";
				return cmd_desc;
			}
		}
		of_node_put(chosen);
	}

#ifndef MODULE
	{
		const struct cat_s22flip_panel_desc *cmd_desc =
			cat_s22flip_match_cmdline_str(saved_command_line);
		if (cmd_desc) {
			*source = "saved_command_line";
			return cmd_desc;
		}
	}
#endif

	/* 3. If DTB matched a concrete panel (e.g. lk2nd patched compatible + kept cat,s22flip-panel) */
	if (desc) {
		*source = "dtb-panel";
		return desc;
	}

	/* 4. Safe fallback */
	*source = "default-fallback";
	return &st7701s_vga_desc;
}

static int cat_s22flip_panel_probe(struct mipi_dsi_device *dsi)
{
	struct device *dev = &dsi->dev;
	struct cat_s22flip_panel *ctx;
	const char *source = "unknown";
	int ret;

	ctx = devm_drm_panel_alloc(dev, struct cat_s22flip_panel, panel,
				   &cat_s22flip_panel_funcs,
				   DRM_MODE_CONNECTOR_DSI);
	if (IS_ERR(ctx))
		return PTR_ERR(ctx);

	ctx->desc = cat_s22flip_detect_panel(dev, &source);
	dev_info(dev, "Cat S22 Flip panel selected: %s (source=%s, %ux%u@60Hz clock=%dkHz)\n",
		 ctx->desc->name, source,
		 ctx->desc->mode.hdisplay, ctx->desc->mode.vdisplay,
		 ctx->desc->mode.clock);

	ctx->supplies[0].supply = "vdd";
	ctx->supplies[1].supply = "vddio";
	ret = devm_regulator_bulk_get(dev, ARRAY_SIZE(ctx->supplies),
				      ctx->supplies);
	if (ret < 0)
		return dev_err_probe(dev, ret, "Failed to get regulators\n");

	ctx->reset_gpio = devm_gpiod_get(dev, "reset", GPIOD_OUT_HIGH);
	if (IS_ERR(ctx->reset_gpio))
		return dev_err_probe(dev, PTR_ERR(ctx->reset_gpio),
				     "Failed to get reset-gpios\n");

	ctx->dsi = dsi;
	mipi_dsi_set_drvdata(dsi, ctx);

	dsi->lanes = 2;
	dsi->format = MIPI_DSI_FMT_RGB888;
	dsi->mode_flags = MIPI_DSI_MODE_VIDEO | MIPI_DSI_MODE_VIDEO_BURST |
			  MIPI_DSI_CLOCK_NON_CONTINUOUS;

	ctx->panel.prepare_prev_first = true;

	ret = drm_panel_of_backlight(&ctx->panel);
	if (ret)
		return dev_err_probe(dev, ret, "Failed to get backlight\n");

	drm_panel_add(&ctx->panel);

	ret = mipi_dsi_attach(dsi);
	if (ret < 0) {
		drm_panel_remove(&ctx->panel);
		return dev_err_probe(dev, ret, "Failed to attach to DSI host\n");
	}

	return 0;
}

static void cat_s22flip_panel_remove(struct mipi_dsi_device *dsi)
{
	struct cat_s22flip_panel *ctx = mipi_dsi_get_drvdata(dsi);
	int ret;

	ret = mipi_dsi_detach(dsi);
	if (ret < 0)
		dev_err(&dsi->dev, "Failed to detach from DSI host: %d\n", ret);

	drm_panel_remove(&ctx->panel);
}

static const struct of_device_id cat_s22flip_panel_of_match[] = {
	{ .compatible = "cat,s22flip-boe-jd9161z", .data = &jd9161z_boe_ips_desc },
	{ .compatible = "cat,s22flip-jutai-gc9503v", .data = &gc9503v_jutai_vga_desc },
	{ .compatible = "cat,s22flip-boe-rouxian-st7701s", .data = &rouxian_st7701s_boe_desc },
	{ .compatible = "cat,s22flip-st7701s", .data = &st7701s_vga_desc },
	{ .compatible = "cat,s22flip-panel", .data = NULL },
	{ /* sentinel */ }
};
MODULE_DEVICE_TABLE(of, cat_s22flip_panel_of_match);

static struct mipi_dsi_driver cat_s22flip_panel_driver = {
	.probe = cat_s22flip_panel_probe,
	.remove = cat_s22flip_panel_remove,
	.driver = {
		.name = "panel-cat-s22flip-st7701s",
		.of_match_table = cat_s22flip_panel_of_match,
	},
};
module_mipi_dsi_driver(cat_s22flip_panel_driver);

MODULE_AUTHOR("crisazas");
MODULE_DESCRIPTION("Unified multi-panel DRM DSI driver for Cat S22 Flip (ST7701S/JD9161Z/GC9503V/Rouxian)");
MODULE_LICENSE("GPL");

