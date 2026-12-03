// SPDX-License-Identifier: GPL-2.0
/*
 * GalaxyCore GC02M2 2MP MIPI CSI-2 image sensor driver
 *
 * Copyright (C) 2020 Rockchip Electronics Co., Ltd.
 * Ported from cringeops/gc02m2 to Linux 7.0 V4L2 subdev API for Cat S22 Flip.
 */

#include <linux/clk.h>
#include <linux/delay.h>
#include <linux/device.h>
#include <linux/gpio/consumer.h>
#include <linux/i2c.h>
#include <linux/module.h>
#include <linux/of.h>
#include <linux/of_graph.h>
#include <linux/pinctrl/consumer.h>
#include <linux/pm_runtime.h>
#include <linux/property.h>
#include <linux/regulator/consumer.h>
#include <linux/slab.h>
#include <media/media-entity.h>
#include <media/v4l2-async.h>
#include <media/v4l2-ctrls.h>
#include <media/v4l2-fwnode.h>
#include <media/v4l2-subdev.h>

#define GC02M2_MIPI_LINK_FREQ		336000000ULL
#define GC02M2_PIXEL_RATE		(GC02M2_MIPI_LINK_FREQ * 2ULL * 1ULL / 10ULL)
#define GC02M2_XVCLK_FREQ		24000000UL

#define GC02M2_CHIP_ID			0x02f0
#define GC02M2_REG_CHIP_ID_H		0xf0
#define GC02M2_REG_CHIP_ID_L		0xf1
#define GC02M2_SENSOR_ID(_msb, _lsb)	(((_msb) << 8) | (_lsb))

#define GC02M2_PAGE_SELECT		0xfe
#define GC02M2_MODE_SELECT		0x3e
#define GC02M2_MODE_SW_STANDBY		0x00
#define GC02M2_MODE_STREAMING		0x90

#define GC02M2_REG_EXPOSURE_H		0x03
#define GC02M2_REG_EXPOSURE_L		0x04
#define GC02M2_EXPOSURE_MIN		4
#define GC02M2_EXPOSURE_STEP		1
#define GC02M2_VTS_MAX			0x7fff

#define GC02M2_ANALOG_GAIN_REG		0xb6
#define GC02M2_PREGAIN_H_REG		0xb1
#define GC02M2_PREGAIN_L_REG		0xb2
#define GC02M2_GAIN_MIN			0x40
#define GC02M2_GAIN_MAX			0x300
#define GC02M2_GAIN_STEP		1
#define GC02M2_GAIN_DEFAULT		0x80

#define GC02M2_REG_VTS_H		0x41
#define GC02M2_REG_VTS_L		0x42

#define GC02M2_MIRROR_FLIP_REG		0x17
#define GC02M2_FETCH_MIRROR(val, en)	((en) ? ((val) | 0x01) : ((val) & 0xfe))
#define GC02M2_FETCH_FLIP(val, en)	((en) ? ((val) | 0x02) : ((val) & 0xfd))

#define GC02M2_NAME			"gc02m2"
#define REG_NULL			0xff

static const char * const gc02m2_supply_names[] = {
	"dovdd",	/* Digital I/O power (1.8V) */
	"avdd",		/* Analog power (2.8V) */
	"dvdd",		/* Digital core power (1.2V) */
};

#define GC02M2_NUM_SUPPLIES		ARRAY_SIZE(gc02m2_supply_names)

struct regval {
	u8 addr;
	u8 val;
};

struct gc02m2_mode {
	u32 bus_fmt;
	u32 width;
	u32 height;
	struct v4l2_fract max_fps;
	u32 hts_def;
	u32 vts_def;
	u32 exp_def;
	const struct regval *reg_list;
};

struct gc02m2 {
	struct i2c_client *client;
	struct clk *xvclk;
	struct gpio_desc *reset_gpio;
	struct gpio_desc *pwdn_gpio;
	struct regulator_bulk_data supplies[GC02M2_NUM_SUPPLIES];
	struct pinctrl *pinctrl;
	struct pinctrl_state *pins_default;
	struct v4l2_subdev subdev;
	struct media_pad pad;
	struct v4l2_ctrl_handler ctrl_handler;
	struct v4l2_ctrl *exposure;
	struct v4l2_ctrl *anal_gain;
	struct v4l2_ctrl *hblank;
	struct v4l2_ctrl *vblank;
	struct mutex mutex;
	bool streaming;
	const struct gc02m2_mode *cur_mode;
	unsigned int lane_num;
	u64 pixel_rate;
};

static inline struct gc02m2 *to_gc02m2(struct v4l2_subdev *sd)
{
	return container_of(sd, struct gc02m2, subdev);
}

/*
 * Xclk 24 MHz, 1 MIPI lane, 336 MHz link frequency (672 Mbps), 1280x720 RAW10
 */
static const struct regval gc02m2_1280x720_regs[] = {
	/* System */
	{0xfc, 0x01},
	{0xf4, 0x41},
	{0xf5, 0xe3},
	{0xf6, 0x44},
	{0xf8, 0x38},
	{0xf9, 0x82},
	{0xfa, 0x00},
	{0xfd, 0x80},
	{0xfc, 0x81},
	{0xfe, 0x03},
	{0x01, 0x0b},
	{0xf7, 0x01},
	{0xfc, 0x80},
	{0xfc, 0x80},
	{0xfc, 0x80},
	{0xfc, 0x8e},
	/* CISCTL */
	{0xfe, 0x00},
	{0x87, 0x09},
	{0xee, 0x72},
	{0xfe, 0x01},
	{0x8c, 0x90},
	{0xfe, 0x00},
	{0x90, 0x00},
	{0x03, 0x04},
	{0x04, 0x7d},
	{0x41, 0x04},
	{0x42, 0xf4},
	{0x05, 0x04},
	{0x06, 0x48},
	{0x07, 0x00},
	{0x08, 0x18},
	{0x9d, 0x18},
	{0x09, 0x00},
	{0x0a, 0x02},
	{0x0d, 0x04},
	{0x0e, 0xbc},
	{0x17, 0x80},
	{0x19, 0x04},
	{0x24, 0x00},
	{0x56, 0x20},
	{0x5b, 0x00},
	{0x5e, 0x01},
	/* Analog register width */
	{0x21, 0x3c},
	{0x44, 0x20},
	{0xcc, 0x01},
	/* Analog mode */
	{0x1a, 0x04},
	{0x1f, 0x11},
	{0x27, 0x30},
	{0x2b, 0x00},
	{0x33, 0x00},
	{0x53, 0x90},
	{0xe6, 0x50},
	/* Analog voltage */
	{0x39, 0x07},
	{0x43, 0x04},
	{0x46, 0x4a},
	{0x7c, 0xa0},
	{0xd0, 0xbe},
	{0xd1, 0x40},
	{0xd2, 0x40},
	{0xd3, 0xb3},
	{0xde, 0x1c},
	/* Analog current */
	{0xcd, 0x06},
	{0xce, 0x6f},
	/* CISCTL reset */
	{0xfc, 0x88},
	{0xfe, 0x10},
	{0xfe, 0x00},
	{0xfc, 0x8e},
	{0xfe, 0x00},
	{0xfe, 0x00},
	{0xfe, 0x00},
	{0xfe, 0x00},
	{0xfc, 0x88},
	{0xfe, 0x10},
	{0xfe, 0x00},
	{0xfc, 0x8e},
	{0xfe, 0x04},
	{0xe0, 0x01},
	{0xfe, 0x00},
	/* ISP */
	{0xfe, 0x01},
	{0x53, 0x54},
	{0x87, 0x53},
	{0x89, 0x03},
	/* Gain */
	{0xfe, 0x00},
	{0xb0, 0x74},
	{0xb1, 0x04},
	{0xb2, 0x00},
	{0xb6, 0x00},
	{0xfe, 0x04},
	{0xd8, 0x00},
	{0xc0, 0x40},
	{0xc0, 0x00},
	{0xc0, 0x00},
	{0xc0, 0x00},
	{0xc0, 0x60},
	{0xc0, 0x00},
	{0xc0, 0xc0},
	{0xc0, 0x2a},
	{0xc0, 0x80},
	{0xc0, 0x00},
	{0xc0, 0x00},
	{0xc0, 0x40},
	{0xc0, 0xa0},
	{0xc0, 0x00},
	{0xc0, 0x90},
	{0xc0, 0x19},
	{0xc0, 0xc0},
	{0xc0, 0x00},
	{0xc0, 0xd0},
	{0xc0, 0x2f},
	{0xc0, 0xe0},
	{0xc0, 0x00},
	{0xc0, 0x90},
	{0xc0, 0x39},
	{0xc0, 0x00},
	{0xc0, 0x01},
	{0xc0, 0x20},
	{0xc0, 0x04},
	{0xc0, 0x20},
	{0xc0, 0x01},
	{0xc0, 0xe0},
	{0xc0, 0x0f},
	{0xc0, 0x40},
	{0xc0, 0x01},
	{0xc0, 0xe0},
	{0xc0, 0x1a},
	{0xc0, 0x60},
	{0xc0, 0x01},
	{0xc0, 0x20},
	{0xc0, 0x25},
	{0xc0, 0x80},
	{0xc0, 0x01},
	{0xc0, 0xa0},
	{0xc0, 0x2c},
	{0xc0, 0xa0},
	{0xc0, 0x01},
	{0xc0, 0xe0},
	{0xc0, 0x32},
	{0xc0, 0xc0},
	{0xc0, 0x01},
	{0xc0, 0x20},
	{0xc0, 0x38},
	{0xc0, 0xe0},
	{0xc0, 0x01},
	{0xc0, 0x60},
	{0xc0, 0x3c},
	{0xc0, 0x00},
	{0xc0, 0x02},
	{0xc0, 0xa0},
	{0xc0, 0x40},
	{0xc0, 0x80},
	{0xc0, 0x02},
	{0xc0, 0x18},
	{0xc0, 0x5c},
	{0xfe, 0x00},
	{0x9f, 0x10},
	/* BLK */
	{0xfe, 0x00},
	{0x26, 0x20},
	{0xfe, 0x01},
	{0x40, 0x22},
	{0x46, 0x7f},
	{0x49, 0x0f},
	{0x4a, 0xf0},
	{0xfe, 0x04},
	{0x14, 0x80},
	{0x15, 0x80},
	{0x16, 0x80},
	{0x17, 0x80},
	/* Anti-blooming */
	{0xfe, 0x01},
	{0x41, 0x20},
	{0x4c, 0x00},
	{0x4d, 0x0c},
	{0x44, 0x08},
	{0x48, 0x03},
	/* Window 1280x720 */
	{0xfe, 0x01},
	{0x90, 0x01},
	{0x91, 0x00},
	{0x92, 0x06},
	{0x93, 0x00},
	{0x94, 0x06},
	{0x95, 0x02},
	{0x96, 0xd0},
	{0x97, 0x05},
	{0x98, 0x00},
	/* MIPI */
	{0xfe, 0x03},
	{0x01, 0x23},
	{0x03, 0xce},
	{0x04, 0x48},
	{0x15, 0x01},
	{0x21, 0x10},
	{0x22, 0x05},
	{0x23, 0x20},
	{0x25, 0x20},
	{0x26, 0x08},
	{0x29, 0x06},
	{0x2a, 0x0a},
	{0x2b, 0x08},
	/* Output */
	{0xfe, 0x01},
	{0x8c, 0x10},
	{REG_NULL, 0x00},
};

static const struct gc02m2_mode supported_modes[] = {
	{
		.width = 1280,
		.height = 720,
		.max_fps = {
			.numerator = 10000,
			.denominator = 300000,
		},
		.bus_fmt = MEDIA_BUS_FMT_SRGGB10_1X10,
		.exp_def = 0x0475,
		.hts_def = 0x0448 * 2,
		.vts_def = 0x04f4,
		.reg_list = gc02m2_1280x720_regs,
	},
};

static const s64 link_freq_menu_items[] = {
	GC02M2_MIPI_LINK_FREQ,
};

static const u32 gc02m2_agc_param[17][2] = {
	{ 64, 0 },
	{ 96, 1 },
	{ 127, 2 },
	{ 157, 3 },
	{ 198, 4 },
	{ 227, 5 },
	{ 259, 6 },
	{ 287, 7 },
	{ 318, 8 },
	{ 356, 9 },
	{ 392, 10 },
	{ 420, 11 },
	{ 451, 12 },
	{ 480, 13 },
	{ 513, 14 },
	{ 646, 15 },
	{ 0xffff, 16 },
};

static int gc02m2_write_reg(struct i2c_client *client, u8 reg, u8 val)
{
	struct i2c_msg msg;
	u8 buf[2] = { reg, val };
	int ret;

	msg.addr = client->addr;
	msg.flags = client->flags;
	msg.buf = buf;
	msg.len = sizeof(buf);

	ret = i2c_transfer(client->adapter, &msg, 1);
	if (ret == 1)
		return 0;

	dev_err(&client->dev, "write reg(0x%02x=0x%02x) failed: %d\n",
		reg, val, ret);
	return ret < 0 ? ret : -EIO;
}

static int gc02m2_write_array(struct i2c_client *client,
			      const struct regval *regs)
{
	u32 i;
	int ret = 0;

	for (i = 0; ret == 0 && regs[i].addr != REG_NULL; i++)
		ret = gc02m2_write_reg(client, regs[i].addr, regs[i].val);

	return ret;
}

static int gc02m2_read_reg(struct i2c_client *client, u8 reg, u8 *val)
{
	struct i2c_msg msg[2];
	u8 buf = reg;
	int ret;

	msg[0].addr = client->addr;
	msg[0].flags = client->flags;
	msg[0].buf = &buf;
	msg[0].len = 1;

	msg[1].addr = client->addr;
	msg[1].flags = client->flags | I2C_M_RD;
	msg[1].buf = &buf;
	msg[1].len = 1;

	ret = i2c_transfer(client->adapter, msg, 2);
	if (ret == 2) {
		*val = buf;
		return 0;
	}

	dev_err(&client->dev, "read reg 0x%02x failed: %d\n", reg, ret);
	return ret < 0 ? ret : -EIO;
}

static int gc02m2_set_fmt(struct v4l2_subdev *sd,
			  struct v4l2_subdev_state *sd_state,
			  struct v4l2_subdev_format *fmt)
{
	struct gc02m2 *gc02m2 = to_gc02m2(sd);
	const struct gc02m2_mode *mode = &supported_modes[0];
	s64 h_blank, vblank_def;

	mutex_lock(&gc02m2->mutex);

	fmt->format.code = mode->bus_fmt;
	fmt->format.width = mode->width;
	fmt->format.height = mode->height;
	fmt->format.field = V4L2_FIELD_NONE;
	fmt->format.colorspace = V4L2_COLORSPACE_SRGB;

	if (fmt->which == V4L2_SUBDEV_FORMAT_TRY) {
		*v4l2_subdev_state_get_format(sd_state, fmt->pad) = fmt->format;
	} else {
		gc02m2->cur_mode = mode;
		h_blank = mode->hts_def - mode->width;
		__v4l2_ctrl_modify_range(gc02m2->hblank, h_blank,
					 h_blank, 1, h_blank);
		vblank_def = mode->vts_def - mode->height;
		__v4l2_ctrl_modify_range(gc02m2->vblank, vblank_def,
					 GC02M2_VTS_MAX - mode->height,
					 1, vblank_def);
	}

	mutex_unlock(&gc02m2->mutex);
	return 0;
}

static int gc02m2_get_fmt(struct v4l2_subdev *sd,
			  struct v4l2_subdev_state *sd_state,
			  struct v4l2_subdev_format *fmt)
{
	struct gc02m2 *gc02m2 = to_gc02m2(sd);
	const struct gc02m2_mode *mode = gc02m2->cur_mode;

	mutex_lock(&gc02m2->mutex);
	if (fmt->which == V4L2_SUBDEV_FORMAT_TRY) {
		fmt->format = *v4l2_subdev_state_get_format(sd_state, fmt->pad);
	} else {
		fmt->format.width = mode->width;
		fmt->format.height = mode->height;
		fmt->format.code = mode->bus_fmt;
		fmt->format.field = V4L2_FIELD_NONE;
		fmt->format.colorspace = V4L2_COLORSPACE_SRGB;
	}
	mutex_unlock(&gc02m2->mutex);
	return 0;
}

static int gc02m2_enum_mbus_code(struct v4l2_subdev *sd,
				 struct v4l2_subdev_state *sd_state,
				 struct v4l2_subdev_mbus_code_enum *code)
{
	struct gc02m2 *gc02m2 = to_gc02m2(sd);

	if (code->index != 0)
		return -EINVAL;

	code->code = gc02m2->cur_mode->bus_fmt;
	return 0;
}

static int gc02m2_enum_frame_sizes(struct v4l2_subdev *sd,
				   struct v4l2_subdev_state *sd_state,
				   struct v4l2_subdev_frame_size_enum *fse)
{
	if (fse->index >= ARRAY_SIZE(supported_modes))
		return -EINVAL;

	if (fse->code != supported_modes[0].bus_fmt)
		return -EINVAL;

	fse->min_width = supported_modes[fse->index].width;
	fse->max_width = supported_modes[fse->index].width;
	fse->min_height = supported_modes[fse->index].height;
	fse->max_height = supported_modes[fse->index].height;
	return 0;
}

static int gc02m2_get_frame_interval(struct v4l2_subdev *sd,
				     struct v4l2_subdev_state *sd_state,
				     struct v4l2_subdev_frame_interval *fi)
{
	struct gc02m2 *gc02m2 = to_gc02m2(sd);

	mutex_lock(&gc02m2->mutex);
	fi->interval = gc02m2->cur_mode->max_fps;
	mutex_unlock(&gc02m2->mutex);
	return 0;
}

static int gc02m2_enum_frame_interval(struct v4l2_subdev *sd,
				      struct v4l2_subdev_state *sd_state,
				      struct v4l2_subdev_frame_interval_enum *fie)
{
	if (fie->index >= ARRAY_SIZE(supported_modes))
		return -EINVAL;

	fie->code = supported_modes[fie->index].bus_fmt;
	fie->width = supported_modes[fie->index].width;
	fie->height = supported_modes[fie->index].height;
	fie->interval = supported_modes[fie->index].max_fps;
	return 0;
}

static int gc02m2_init_state(struct v4l2_subdev *sd,
			     struct v4l2_subdev_state *sd_state)
{
	struct v4l2_subdev_format fmt = {
		.which = V4L2_SUBDEV_FORMAT_TRY,
		.format = {
			.width = supported_modes[0].width,
			.height = supported_modes[0].height,
		},
	};

	return gc02m2_set_fmt(sd, sd_state, &fmt);
}

static int __gc02m2_power_on(struct gc02m2 *gc02m2)
{
	struct device *dev = &gc02m2->client->dev;
	int ret;

	if (!IS_ERR_OR_NULL(gc02m2->pins_default)) {
		ret = pinctrl_select_state(gc02m2->pinctrl,
					   gc02m2->pins_default);
		if (ret < 0)
			dev_err(dev, "could not set default pins\n");
	}

	ret = regulator_bulk_enable(GC02M2_NUM_SUPPLIES, gc02m2->supplies);
	if (ret < 0) {
		dev_err(dev, "Failed to enable regulators: %d\n", ret);
		return ret;
	}
	usleep_range(2000, 3000);

	ret = clk_set_rate(gc02m2->xvclk, GC02M2_XVCLK_FREQ);
	if (ret < 0)
		dev_warn(dev, "Failed to set xvclk rate (24MHz)\n");

	ret = clk_prepare_enable(gc02m2->xvclk);
	if (ret < 0) {
		dev_err(dev, "Failed to enable xvclk: %d\n", ret);
		regulator_bulk_disable(GC02M2_NUM_SUPPLIES, gc02m2->supplies);
		return ret;
	}
	usleep_range(1000, 2000);

	if (!IS_ERR_OR_NULL(gc02m2->reset_gpio))
		gpiod_set_value_cansleep(gc02m2->reset_gpio, 1);
	if (!IS_ERR_OR_NULL(gc02m2->pwdn_gpio))
		gpiod_set_value_cansleep(gc02m2->pwdn_gpio, 0);
	usleep_range(2000, 3000);

	if (!IS_ERR_OR_NULL(gc02m2->reset_gpio))
		gpiod_set_value_cansleep(gc02m2->reset_gpio, 0);
	usleep_range(3000, 5000);

	return 0;
}

static void __gc02m2_power_off(struct gc02m2 *gc02m2)
{
	if (!IS_ERR_OR_NULL(gc02m2->pwdn_gpio))
		gpiod_set_value_cansleep(gc02m2->pwdn_gpio, 1);
	usleep_range(500, 1000);
	clk_disable_unprepare(gc02m2->xvclk);
	if (!IS_ERR_OR_NULL(gc02m2->reset_gpio))
		gpiod_set_value_cansleep(gc02m2->reset_gpio, 1);
	regulator_bulk_disable(GC02M2_NUM_SUPPLIES, gc02m2->supplies);
}

static int __gc02m2_start_stream(struct gc02m2 *gc02m2)
{
	struct device *dev = &gc02m2->client->dev;
	int ret;

	ret = gc02m2_write_array(gc02m2->client, gc02m2->cur_mode->reg_list);
	if (ret) {
		dev_err(dev, "failed to write mode regs: %d\n", ret);
		return ret;
	}

	ret = __v4l2_ctrl_handler_setup(&gc02m2->ctrl_handler);
	if (ret) {
		dev_err(dev, "failed to setup controls: %d\n", ret);
		return ret;
	}

	ret = gc02m2_write_reg(gc02m2->client, GC02M2_PAGE_SELECT, 0x00);
	if (ret)
		return ret;
	ret = gc02m2_write_reg(gc02m2->client, GC02M2_MODE_SELECT,
			       GC02M2_MODE_STREAMING);
	if (ret)
		return ret;
	return gc02m2_write_reg(gc02m2->client, GC02M2_PAGE_SELECT, 0x00);
}

static int __gc02m2_stop_stream(struct gc02m2 *gc02m2)
{
	int ret;

	ret = gc02m2_write_reg(gc02m2->client, GC02M2_PAGE_SELECT, 0x00);
	if (ret)
		return ret;
	ret = gc02m2_write_reg(gc02m2->client, GC02M2_MODE_SELECT,
			       GC02M2_MODE_SW_STANDBY);
	if (ret)
		return ret;
	return gc02m2_write_reg(gc02m2->client, GC02M2_PAGE_SELECT, 0x00);
}

static int gc02m2_s_stream(struct v4l2_subdev *sd, int on)
{
	struct gc02m2 *gc02m2 = to_gc02m2(sd);
	struct i2c_client *client = gc02m2->client;
	int ret = 0;

	mutex_lock(&gc02m2->mutex);
	on = !!on;
	if (on == gc02m2->streaming)
		goto unlock_and_return;

	if (on) {
		ret = pm_runtime_get_sync(&client->dev);
		if (ret < 0) {
			pm_runtime_put_noidle(&client->dev);
			goto unlock_and_return;
		}

		ret = __gc02m2_start_stream(gc02m2);
		if (ret) {
			dev_err(&client->dev, "start stream failed: %d\n", ret);
			pm_runtime_put(&client->dev);
			goto unlock_and_return;
		}
	} else {
		__gc02m2_stop_stream(gc02m2);
		pm_runtime_put(&client->dev);
	}

	gc02m2->streaming = on;

unlock_and_return:
	mutex_unlock(&gc02m2->mutex);
	return ret;
}

static int gc02m2_runtime_resume(struct device *dev)
{
	struct i2c_client *client = to_i2c_client(dev);
	struct v4l2_subdev *sd = i2c_get_clientdata(client);
	struct gc02m2 *gc02m2 = to_gc02m2(sd);

	return __gc02m2_power_on(gc02m2);
}

static int gc02m2_runtime_suspend(struct device *dev)
{
	struct i2c_client *client = to_i2c_client(dev);
	struct v4l2_subdev *sd = i2c_get_clientdata(client);
	struct gc02m2 *gc02m2 = to_gc02m2(sd);

	__gc02m2_power_off(gc02m2);
	return 0;
}

static const struct dev_pm_ops gc02m2_pm_ops = {
	SET_SYSTEM_SLEEP_PM_OPS(pm_runtime_force_suspend,
				pm_runtime_force_resume)
	SET_RUNTIME_PM_OPS(gc02m2_runtime_suspend,
			   gc02m2_runtime_resume, NULL)
};

static const struct v4l2_subdev_internal_ops gc02m2_internal_ops = {
	.init_state = gc02m2_init_state,
};

static const struct v4l2_subdev_video_ops gc02m2_video_ops = {
	.s_stream = gc02m2_s_stream,
};

static const struct v4l2_subdev_pad_ops gc02m2_pad_ops = {
	.enum_mbus_code = gc02m2_enum_mbus_code,
	.enum_frame_size = gc02m2_enum_frame_sizes,
	.enum_frame_interval = gc02m2_enum_frame_interval,
	.get_frame_interval = gc02m2_get_frame_interval,
	.get_fmt = gc02m2_get_fmt,
	.set_fmt = gc02m2_set_fmt,
};

static const struct v4l2_subdev_ops gc02m2_subdev_ops = {
	.video = &gc02m2_video_ops,
	.pad = &gc02m2_pad_ops,
};

static const struct media_entity_operations gc02m2_subdev_entity_ops = {
	.link_validate = v4l2_subdev_link_validate,
};

#define DIGITAL_GAIN_BASE 1024
static int gc02m2_set_gain_reg(struct gc02m2 *gc02m2, u32 total_gain)
{
	int ret, i;
	u32 dgain;

	if (total_gain < 0x40)
		total_gain = 0x40;

	for (i = 15; i >= 0; i--) {
		if (total_gain >= gc02m2_agc_param[i][0] &&
		    total_gain < gc02m2_agc_param[i + 1][0])
			break;
	}
	if (i < 0)
		i = 0;

	ret = gc02m2_write_reg(gc02m2->client, GC02M2_PAGE_SELECT, 0x00);
	ret |= gc02m2_write_reg(gc02m2->client, GC02M2_ANALOG_GAIN_REG,
				gc02m2_agc_param[i][1]);
	dgain = total_gain * DIGITAL_GAIN_BASE / gc02m2_agc_param[i][0];
	ret |= gc02m2_write_reg(gc02m2->client, GC02M2_PREGAIN_H_REG,
				(dgain >> 8) & 0xff);
	ret |= gc02m2_write_reg(gc02m2->client, GC02M2_PREGAIN_L_REG,
				dgain & 0xff);
	return ret;
}

static int gc02m2_set_ctrl(struct v4l2_ctrl *ctrl)
{
	struct gc02m2 *gc02m2 = container_of(ctrl->handler,
					     struct gc02m2, ctrl_handler);
	struct i2c_client *client = gc02m2->client;
	s64 max;
	int ret = 0;
	u32 vts;
	u8 val = 0;

	switch (ctrl->id) {
	case V4L2_CID_VBLANK:
		max = gc02m2->cur_mode->height + ctrl->val - 16;
		__v4l2_ctrl_modify_range(gc02m2->exposure,
					 gc02m2->exposure->minimum, max,
					 gc02m2->exposure->step,
					 gc02m2->exposure->default_value);
		break;
	}

	if (!pm_runtime_get_if_in_use(&client->dev))
		return 0;

	switch (ctrl->id) {
	case V4L2_CID_EXPOSURE:
		ret = gc02m2_write_reg(client, GC02M2_PAGE_SELECT, 0x00);
		ret |= gc02m2_write_reg(client, GC02M2_REG_EXPOSURE_H,
					(ctrl->val >> 8) & 0x3f);
		ret |= gc02m2_write_reg(client, GC02M2_REG_EXPOSURE_L,
					ctrl->val & 0xff);
		break;
	case V4L2_CID_ANALOGUE_GAIN:
		ret = gc02m2_set_gain_reg(gc02m2, ctrl->val);
		break;
	case V4L2_CID_VBLANK:
		vts = ctrl->val + gc02m2->cur_mode->height;
		ret = gc02m2_write_reg(client, GC02M2_PAGE_SELECT, 0x00);
		ret |= gc02m2_write_reg(client, GC02M2_REG_VTS_H,
					(vts >> 8) & 0x3f);
		ret |= gc02m2_write_reg(client, GC02M2_REG_VTS_L,
					vts & 0xff);
		break;
	case V4L2_CID_HFLIP:
		ret = gc02m2_write_reg(client, GC02M2_PAGE_SELECT, 0x00);
		ret |= gc02m2_read_reg(client, GC02M2_MIRROR_FLIP_REG, &val);
		ret |= gc02m2_write_reg(client, GC02M2_MIRROR_FLIP_REG,
					GC02M2_FETCH_MIRROR(val, ctrl->val));
		break;
	case V4L2_CID_VFLIP:
		ret = gc02m2_write_reg(client, GC02M2_PAGE_SELECT, 0x00);
		ret |= gc02m2_read_reg(client, GC02M2_MIRROR_FLIP_REG, &val);
		ret |= gc02m2_write_reg(client, GC02M2_MIRROR_FLIP_REG,
					GC02M2_FETCH_FLIP(val, ctrl->val));
		break;
	default:
		ret = -EINVAL;
		break;
	}

	pm_runtime_put(&client->dev);
	return ret;
}

static const struct v4l2_ctrl_ops gc02m2_ctrl_ops = {
	.s_ctrl = gc02m2_set_ctrl,
};

static int gc02m2_check_sensor_id(struct gc02m2 *gc02m2,
				  struct i2c_client *client)
{
	struct device *dev = &gc02m2->client->dev;
	u8 pid = 0, ver = 0;
	u16 id;
	int ret;

	ret = gc02m2_read_reg(client, GC02M2_REG_CHIP_ID_H, &pid);
	if (ret)
		return ret;

	ret = gc02m2_read_reg(client, GC02M2_REG_CHIP_ID_L, &ver);
	if (ret)
		return ret;

	id = GC02M2_SENSOR_ID(pid, ver);
	if (id != GC02M2_CHIP_ID) {
		dev_err(dev,
			"Unrecognized front camera chip ID 0x%04x (reg 0xf0=0x%02x, 0xf1=0x%02x; expected GC02M2 0x%04x; possible GC02M1/variant)\n",
			id, pid, ver, GC02M2_CHIP_ID);
		return -ENODEV;
	}

	dev_info(dev, "Detected GC02M2 sensor (chip_id=0x%04x)\n", id);
	return 0;
}

static int gc02m2_configure_regulators(struct gc02m2 *gc02m2)
{
	unsigned int i;

	for (i = 0; i < GC02M2_NUM_SUPPLIES; i++)
		gc02m2->supplies[i].supply = gc02m2_supply_names[i];

	return devm_regulator_bulk_get(&gc02m2->client->dev,
				       GC02M2_NUM_SUPPLIES,
				       gc02m2->supplies);
}

static int gc02m2_parse_of(struct gc02m2 *gc02m2)
{
	struct device *dev = &gc02m2->client->dev;
	struct device_node *endpoint;
	struct fwnode_handle *fwnode;
	int rval;

	endpoint = of_graph_get_next_endpoint(dev->of_node, NULL);
	if (!endpoint) {
		dev_err(dev, "Failed to get endpoint\n");
		return -EINVAL;
	}
	fwnode = of_fwnode_handle(endpoint);
	rval = fwnode_property_count_u32(fwnode, "data-lanes");
	of_node_put(endpoint);
	if (rval <= 0) {
		dev_err(dev, "Failed to get MIPI lane count\n");
		return -EINVAL;
	}

	gc02m2->lane_num = rval;
	if (gc02m2->lane_num != 1) {
		dev_err(dev, "Unsupported lane_num(%u)\n", gc02m2->lane_num);
		return -EINVAL;
	}

	gc02m2->cur_mode = &supported_modes[0];
	gc02m2->pixel_rate = GC02M2_PIXEL_RATE;
	return 0;
}

static int gc02m2_initialize_controls(struct gc02m2 *gc02m2)
{
	const struct gc02m2_mode *mode = gc02m2->cur_mode;
	struct v4l2_ctrl_handler *handler = &gc02m2->ctrl_handler;
	struct v4l2_ctrl *ctrl;
	s64 exposure_max, vblank_def;
	u32 h_blank;
	int ret;

	ret = v4l2_ctrl_handler_init(handler, 8);
	if (ret)
		return ret;
	handler->lock = &gc02m2->mutex;

	ctrl = v4l2_ctrl_new_int_menu(handler, NULL, V4L2_CID_LINK_FREQ,
				      0, 0, link_freq_menu_items);
	if (ctrl)
		ctrl->flags |= V4L2_CTRL_FLAG_READ_ONLY;

	v4l2_ctrl_new_std(handler, NULL, V4L2_CID_PIXEL_RATE,
			  0, GC02M2_PIXEL_RATE, 1, GC02M2_PIXEL_RATE);

	h_blank = mode->hts_def - mode->width;
	gc02m2->hblank = v4l2_ctrl_new_std(handler, NULL, V4L2_CID_HBLANK,
					   h_blank, h_blank, 1, h_blank);
	if (gc02m2->hblank)
		gc02m2->hblank->flags |= V4L2_CTRL_FLAG_READ_ONLY;

	vblank_def = mode->vts_def - mode->height;
	gc02m2->vblank = v4l2_ctrl_new_std(handler, &gc02m2_ctrl_ops,
					   V4L2_CID_VBLANK, vblank_def,
					   GC02M2_VTS_MAX - mode->height,
					   1, vblank_def);

	exposure_max = mode->vts_def - 16;
	gc02m2->exposure = v4l2_ctrl_new_std(handler, &gc02m2_ctrl_ops,
					     V4L2_CID_EXPOSURE,
					     GC02M2_EXPOSURE_MIN,
					     exposure_max, GC02M2_EXPOSURE_STEP,
					     mode->exp_def);

	gc02m2->anal_gain = v4l2_ctrl_new_std(handler, &gc02m2_ctrl_ops,
					      V4L2_CID_ANALOGUE_GAIN,
					      GC02M2_GAIN_MIN, GC02M2_GAIN_MAX,
					      GC02M2_GAIN_STEP,
					      GC02M2_GAIN_DEFAULT);

	v4l2_ctrl_new_std(handler, &gc02m2_ctrl_ops, V4L2_CID_HFLIP,
			  0, 1, 1, 0);
	v4l2_ctrl_new_std(handler, &gc02m2_ctrl_ops, V4L2_CID_VFLIP,
			  0, 1, 1, 0);

	if (handler->error) {
		ret = handler->error;
		dev_err(&gc02m2->client->dev, "Failed to init controls(%d)\n",
			ret);
		v4l2_ctrl_handler_free(handler);
		return ret;
	}

	gc02m2->subdev.ctrl_handler = handler;
	return 0;
}

static int gc02m2_probe(struct i2c_client *client)
{
	struct device *dev = &client->dev;
	struct gc02m2 *gc02m2;
	struct v4l2_subdev *sd;
	int ret;

	gc02m2 = devm_kzalloc(dev, sizeof(*gc02m2), GFP_KERNEL);
	if (!gc02m2)
		return -ENOMEM;

	gc02m2->client = client;
	gc02m2->cur_mode = &supported_modes[0];

	gc02m2->xvclk = devm_clk_get(dev, "xvclk");
	if (IS_ERR(gc02m2->xvclk))
		return dev_err_probe(dev, PTR_ERR(gc02m2->xvclk),
				     "Failed to get xvclk\n");

	gc02m2->reset_gpio = devm_gpiod_get_optional(dev, "reset",
						     GPIOD_OUT_HIGH);
	if (IS_ERR(gc02m2->reset_gpio))
		return dev_err_probe(dev, PTR_ERR(gc02m2->reset_gpio),
				     "Failed to get reset-gpios\n");

	gc02m2->pwdn_gpio = devm_gpiod_get_optional(dev, "powerdown",
						    GPIOD_OUT_HIGH);
	if (IS_ERR(gc02m2->pwdn_gpio))
		return dev_err_probe(dev, PTR_ERR(gc02m2->pwdn_gpio),
				     "Failed to get powerdown-gpios\n");

	ret = gc02m2_parse_of(gc02m2);
	if (ret)
		return ret;

	gc02m2->pinctrl = devm_pinctrl_get(dev);
	if (!IS_ERR(gc02m2->pinctrl))
		gc02m2->pins_default = pinctrl_lookup_state(gc02m2->pinctrl,
							    PINCTRL_STATE_DEFAULT);

	ret = gc02m2_configure_regulators(gc02m2);
	if (ret)
		return dev_err_probe(dev, ret, "Failed to get regulators\n");

	mutex_init(&gc02m2->mutex);

	sd = &gc02m2->subdev;
	v4l2_i2c_subdev_init(sd, client, &gc02m2_subdev_ops);

	ret = gc02m2_initialize_controls(gc02m2);
	if (ret)
		goto err_destroy_mutex;

	ret = __gc02m2_power_on(gc02m2);
	if (ret)
		goto err_free_handler;

	ret = gc02m2_check_sensor_id(gc02m2, client);
	if (ret) {
		dev_err_probe(dev, ret, "Sensor ID check failed\n");
		goto err_power_off;
	}

	sd->internal_ops = &gc02m2_internal_ops;
	sd->flags |= V4L2_SUBDEV_FL_HAS_DEVNODE;
	sd->entity.ops = &gc02m2_subdev_entity_ops;
	sd->entity.function = MEDIA_ENT_F_CAM_SENSOR;
	gc02m2->pad.flags = MEDIA_PAD_FL_SOURCE;
	ret = media_entity_pads_init(&sd->entity, 1, &gc02m2->pad);
	if (ret < 0)
		goto err_power_off;

	ret = v4l2_async_register_subdev_sensor(sd);
	if (ret) {
		dev_err(dev, "v4l2 async register subdev failed: %d\n", ret);
		goto err_clean_entity;
	}

	pm_runtime_set_active(dev);
	pm_runtime_enable(dev);
	pm_runtime_idle(dev);

	return 0;

err_clean_entity:
	media_entity_cleanup(&sd->entity);
err_power_off:
	__gc02m2_power_off(gc02m2);
err_free_handler:
	v4l2_ctrl_handler_free(&gc02m2->ctrl_handler);
err_destroy_mutex:
	mutex_destroy(&gc02m2->mutex);
	return ret;
}

static void gc02m2_remove(struct i2c_client *client)
{
	struct v4l2_subdev *sd = i2c_get_clientdata(client);
	struct gc02m2 *gc02m2 = to_gc02m2(sd);

	v4l2_async_unregister_subdev(sd);
	media_entity_cleanup(&sd->entity);
	v4l2_ctrl_handler_free(&gc02m2->ctrl_handler);
	mutex_destroy(&gc02m2->mutex);

	pm_runtime_disable(&client->dev);
	if (!pm_runtime_status_suspended(&client->dev))
		__gc02m2_power_off(gc02m2);
	pm_runtime_set_suspended(&client->dev);
}

static const struct of_device_id gc02m2_of_match[] = {
	{ .compatible = "galaxycore,gc02m2" },
	{ }
};
MODULE_DEVICE_TABLE(of, gc02m2_of_match);

static struct i2c_driver gc02m2_i2c_driver = {
	.driver = {
		.name = GC02M2_NAME,
		.pm = &gc02m2_pm_ops,
		.of_match_table = gc02m2_of_match,
	},
	.probe = gc02m2_probe,
	.remove = gc02m2_remove,
};
module_i2c_driver(gc02m2_i2c_driver);

MODULE_DESCRIPTION("GalaxyCore GC02M2 2MP image sensor driver");
MODULE_LICENSE("GPL");
