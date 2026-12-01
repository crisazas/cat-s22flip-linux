// SPDX-License-Identifier: GPL-2.0-only
/*
 * Driver for Chipsemi CHSC5x capacitive touchscreens (CHSC5448/CHSC5472/CHSC5816).
 *
 * Protocol reverse-engineered from Cat S22 Flip stock firmware (CHSC driver v3.0):
 * - 32-bit big-endian register address sent as a standalone I2C write message,
 *   followed by a standalone I2C read message (max 128 bytes per chunk).
 * - Startup info at 0x20000014 (16 bytes): boot_ver (le16), "CHSC" signature
 *   at +4 (0x43534843 LE), vid_pid at +8 (le32).
 * - Touch report at 0x2000002c (28 bytes): 2-byte header + 5 x 5-byte points.
 */

#include <linux/delay.h>
#include <linux/gpio/consumer.h>
#include <linux/i2c.h>
#include <linux/input.h>
#include <linux/input/mt.h>
#include <linux/input/touchscreen.h>
#include <linux/interrupt.h>
#include <linux/module.h>
#include <linux/of.h>
#include <linux/pm.h>
#include <linux/regulator/consumer.h>
#include <linux/unaligned.h>

#define CHSC5X_REG_STARTUP		0x20000014
#define CHSC5X_REG_PROBE		0x20000018
#define CHSC5X_REG_REPORT		0x2000002c
#define CHSC5X_REG_CHIP_INFO		0x20000080

#define CHSC5X_SIGNATURE		0x43534843 /* "CHSC" little-endian */
#define CHSC5X_MAX_XFER			128
#define CHSC5X_MAX_POINTS		5
#define CHSC5X_POINT_SIZE		5
#define CHSC5X_REPORT_LEN		28
#define CHSC5X_EVENT_UP			0x04
#define CHSC5X_INVALID_ID		0x0f

#define CHSC5X_DEFAULT_MAX_X		480
#define CHSC5X_DEFAULT_MAX_Y		640

struct chsc5x_ts {
	struct i2c_client *client;
	struct input_dev *input;
	struct touchscreen_properties prop;
	struct gpio_desc *reset_gpio;
	struct regulator_bulk_data supplies[2];
};

static int chsc5x_read_bytes(struct i2c_client *client, u32 addr,
			     u8 *buf, size_t len)
{
	while (len > 0) {
		size_t chunk = min_t(size_t, len, CHSC5X_MAX_XFER);
		__be32 reg_be = cpu_to_be32(addr);
		int ret;

		/*
		 * Stock firmware uses two separate single-message I2C transfers
		 * (STOP between the 4-byte address write and data read).
		 */
		ret = i2c_master_send(client, (const char *)&reg_be,
				      sizeof(reg_be));
		if (ret != sizeof(reg_be))
			return ret < 0 ? ret : -EIO;

		ret = i2c_master_recv(client, buf, chunk);
		if (ret != chunk)
			return ret < 0 ? ret : -EIO;

		addr += chunk;
		buf += chunk;
		len -= chunk;
	}

	return 0;
}

static void chsc5x_reset(struct chsc5x_ts *ts)
{
	u8 dummy[4];
	int i;

	if (ts->reset_gpio) {
		gpiod_set_value_cansleep(ts->reset_gpio, 1);
		msleep(5);
		gpiod_set_value_cansleep(ts->reset_gpio, 0);
		msleep(10);
	}

	for (i = 0; i < 3; i++) {
		if (!chsc5x_read_bytes(ts->client, CHSC5X_REG_PROBE,
				       dummy, sizeof(dummy)))
			break;
		msleep(10);
	}

	msleep(50);
}

static const char *chsc5x_ic_name(u8 ic_type)
{
	switch (ic_type) {
	case 0x00:
		return "CHSC5472";
	case 0x01:
		return "CHSC5448";
	case 0x10:
		return "CHSC5816";
	default:
		return "CHSC5x";
	}
}

static int chsc5x_identify(struct chsc5x_ts *ts)
{
	struct device *dev = &ts->client->dev;
	u8 startup[16];
	u8 info[8];
	u32 sig = 0, vid_pid;
	u16 boot_ver;
	int ret = -ENODEV, attempt, retry;

	for (attempt = 0; attempt < 2; attempt++) {
		for (retry = 0; retry < 15; retry++) {
			ret = chsc5x_read_bytes(ts->client, CHSC5X_REG_STARTUP,
						startup, sizeof(startup));
			if (!ret) {
				sig = get_unaligned_le32(startup + 4);
				if (sig == CHSC5X_SIGNATURE)
					goto identified;
			}
			msleep(10);
		}
		if (attempt == 0)
			chsc5x_reset(ts);
	}

	if (ret) {
		dev_err(dev, "failed to read startup info: %d\n", ret);
		return ret;
	}

	dev_err(dev, "unexpected signature 0x%08x (raw 0x20000014: %16ph)\n",
		sig, startup);
	return -ENODEV;

identified:
	boot_ver = get_unaligned_le16(startup + 0);
	vid_pid = get_unaligned_le32(startup + 8);

	if (!chsc5x_read_bytes(ts->client, CHSC5X_REG_CHIP_INFO,
			       info, sizeof(info))) {
		dev_info(dev, "%s: boot=0x%04x cfg=0x%02x vid_pid=0x%08x (vid=%u pid=%u)\n",
			 chsc5x_ic_name(info[0]), boot_ver, info[1], vid_pid,
			 info[4], get_unaligned_le16(info + 2));
	} else {
		dev_info(dev, "CHSC5x: boot=0x%04x vid_pid=0x%08x\n",
			 boot_ver, vid_pid);
	}

	return 0;
}

static void chsc5x_release_all(struct chsc5x_ts *ts)
{
	int i;

	for (i = 0; i < CHSC5X_MAX_POINTS; i++) {
		input_mt_slot(ts->input, i);
		input_mt_report_slot_state(ts->input, MT_TOOL_FINGER, false);
	}
	input_mt_sync_frame(ts->input);
	input_sync(ts->input);
}

static irqreturn_t chsc5x_irq_handler(int irq, void *dev_id)
{
	struct chsc5x_ts *ts = dev_id;
	u8 buf[CHSC5X_REPORT_LEN];
	u8 num_points;
	int i, ret;

	ret = chsc5x_read_bytes(ts->client, CHSC5X_REG_REPORT,
				buf, sizeof(buf));
	if (ret) {
		dev_err_ratelimited(&ts->client->dev,
				    "failed to read touch report: %d\n", ret);
		chsc5x_release_all(ts);
		return IRQ_HANDLED;
	}

	/*
	 * Header bytes 0xfc..0xfe denote non-touch packets (proximity/ESD/gesture);
	 * 0xff is a normal touch report (matches stock: (u8)(buf[0] + 4) < 3).
	 */
	if (buf[0] >= 0xfc && buf[0] <= 0xfe)
		return IRQ_HANDLED;

	num_points = buf[1] & 0x0f;
	if (num_points == 0) {
		chsc5x_release_all(ts);
		return IRQ_HANDLED;
	}

	for (i = 0; i < CHSC5X_MAX_POINTS; i++) {
		const u8 *p = buf + 2 + i * CHSC5X_POINT_SIZE;
		u8 id = p[4] & 0x0f;
		u8 event = (p[4] >> 4) & 0x0f;
		bool active = (event != CHSC5X_EVENT_UP);
		u16 x, y;

		if (id == CHSC5X_INVALID_ID || id >= CHSC5X_MAX_POINTS)
			continue;

		input_mt_slot(ts->input, id);
		input_mt_report_slot_state(ts->input, MT_TOOL_FINGER, active);

		if (active) {
			x = p[0] | ((p[3] & 0x0f) << 8);
			y = p[1] | ((p[3] & 0xf0) << 4);
			touchscreen_report_pos(ts->input, &ts->prop, x, y, true);
			input_report_abs(ts->input, ABS_MT_TOUCH_MAJOR, p[2]);
			input_report_abs(ts->input, ABS_MT_WIDTH_MAJOR, p[2]);
		}
	}

	input_mt_sync_frame(ts->input);
	input_sync(ts->input);

	return IRQ_HANDLED;
}

static void chsc5x_power_off(void *data)
{
	struct chsc5x_ts *ts = data;

	if (ts->reset_gpio)
		gpiod_set_value_cansleep(ts->reset_gpio, 1);
	regulator_bulk_disable(ARRAY_SIZE(ts->supplies), ts->supplies);
}

static int chsc5x_probe(struct i2c_client *client)
{
	struct device *dev = &client->dev;
	struct chsc5x_ts *ts;
	struct input_dev *input;
	int ret;

	if (!i2c_check_functionality(client->adapter, I2C_FUNC_I2C))
		return -EOPNOTSUPP;

	ts = devm_kzalloc(dev, sizeof(*ts), GFP_KERNEL);
	if (!ts)
		return -ENOMEM;

	ts->client = client;
	i2c_set_clientdata(client, ts);

	ts->supplies[0].supply = "vdd";
	ts->supplies[1].supply = "vio";
	ret = devm_regulator_bulk_get(dev, ARRAY_SIZE(ts->supplies),
				      ts->supplies);
	if (ret)
		return dev_err_probe(dev, ret, "failed to get regulators\n");

	ts->reset_gpio = devm_gpiod_get_optional(dev, "reset", GPIOD_OUT_HIGH);
	if (IS_ERR(ts->reset_gpio))
		return dev_err_probe(dev, PTR_ERR(ts->reset_gpio),
				     "failed to get reset gpio\n");

	ret = regulator_bulk_enable(ARRAY_SIZE(ts->supplies), ts->supplies);
	if (ret)
		return dev_err_probe(dev, ret, "failed to enable regulators\n");

	ret = devm_add_action_or_reset(dev, chsc5x_power_off, ts);
	if (ret)
		return ret;

	msleep(10);
	chsc5x_reset(ts);

	ret = chsc5x_identify(ts);
	if (ret)
		return ret;

	input = devm_input_allocate_device(dev);
	if (!input)
		return -ENOMEM;

	input->name = "Chipsemi CHSC5x Touchscreen";
	input->id.bustype = BUS_I2C;
	ts->input = input;

	input_set_abs_params(input, ABS_MT_POSITION_X, 0,
			     CHSC5X_DEFAULT_MAX_X - 1, 0, 0);
	input_set_abs_params(input, ABS_MT_POSITION_Y, 0,
			     CHSC5X_DEFAULT_MAX_Y - 1, 0, 0);
	input_set_abs_params(input, ABS_MT_TOUCH_MAJOR, 0, 255, 0, 0);
	input_set_abs_params(input, ABS_MT_WIDTH_MAJOR, 0, 255, 0, 0);

	touchscreen_parse_properties(input, true, &ts->prop);

	ret = input_mt_init_slots(input, CHSC5X_MAX_POINTS,
				  INPUT_MT_DIRECT | INPUT_MT_DROP_UNUSED);
	if (ret)
		return dev_err_probe(dev, ret, "failed to init MT slots\n");

	ret = input_register_device(input);
	if (ret)
		return dev_err_probe(dev, ret, "failed to register input dev\n");

	ret = devm_request_threaded_irq(dev, client->irq, NULL,
					chsc5x_irq_handler,
					IRQF_ONESHOT, dev_name(dev), ts);
	if (ret)
		return dev_err_probe(dev, ret, "failed to request irq %d\n",
				     client->irq);

	return 0;
}

static int chsc5x_suspend(struct device *dev)
{
	struct chsc5x_ts *ts = dev_get_drvdata(dev);

	disable_irq(ts->client->irq);
	chsc5x_release_all(ts);

	if (ts->reset_gpio)
		gpiod_set_value_cansleep(ts->reset_gpio, 1);
	regulator_bulk_disable(ARRAY_SIZE(ts->supplies), ts->supplies);

	return 0;
}

static int chsc5x_resume(struct device *dev)
{
	struct chsc5x_ts *ts = dev_get_drvdata(dev);
	int ret;

	ret = regulator_bulk_enable(ARRAY_SIZE(ts->supplies), ts->supplies);
	if (ret) {
		dev_err(dev, "failed to re-enable regulators on resume: %d\n",
			ret);
		return ret;
	}

	msleep(10);
	chsc5x_reset(ts);
	enable_irq(ts->client->irq);

	return 0;
}

static DEFINE_SIMPLE_DEV_PM_OPS(chsc5x_pm_ops, chsc5x_suspend, chsc5x_resume);

static const struct of_device_id chsc5x_of_match[] = {
	{ .compatible = "chipsemi,chsc5x" },
	{ .compatible = "chipsemi,chsc_cap_touch" },
	{ }
};
MODULE_DEVICE_TABLE(of, chsc5x_of_match);

static const struct i2c_device_id chsc5x_id_table[] = {
	{ "chsc5x" },
	{ }
};
MODULE_DEVICE_TABLE(i2c, chsc5x_id_table);

static struct i2c_driver chsc5x_driver = {
	.driver = {
		.name = "chipsemi-chsc5x",
		.of_match_table = chsc5x_of_match,
		.pm = pm_sleep_ptr(&chsc5x_pm_ops),
	},
	.probe = chsc5x_probe,
	.id_table = chsc5x_id_table,
};
module_i2c_driver(chsc5x_driver);

MODULE_AUTHOR("crisazas");
MODULE_DESCRIPTION("Chipsemi CHSC5x I2C touchscreen driver");
MODULE_LICENSE("GPL");
