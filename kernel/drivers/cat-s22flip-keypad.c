// SPDX-License-Identifier: GPL-2.0-only
/*
 * Cat S22 Flip GPIO driven matrix keyboard driver
 *
 * Copyright (c) 2008 Marek Vasut <marek.vasut@gmail.com>
 * Copyright (C) 2026 cat-s22 (CAT S22 Flip debounce/scanning rework)
 *
 * Ported to mainline Linux 7.0 (gpiod / hrtimer_setup / sched_set_fifo) from
 * the CAT S22 Flip matrix_keypad rework in:
 *   https://github.com/axelwar716/cat-shit22-kernel (branch stock-stable-5)
 *
 * Why this driver exists instead of generic matrix-keypad:
 * - S22 Flip dome contacts bounce for 9-18 ms on make and open 4-22 ms
 *   mid-press; standard single-sample jiffy debounce causes doubled keys and
 *   dropped light taps.
 * - Worn domes have high contact resistance that forms a voltage divider with
 *   TLMM's internal pull-down; disabling row pull-down (row_pull=0) and
 *   actively discharging rows for 1 us via TLMM GPIO_CFG OE restores light-tap
 *   sensitivity while rejecting floating ghosts (pull-down is restored during
 *   suspend).
 * - Each column scan verifies that asserted rows follow the column low
 *   (high & ~still_high) and discards all-columns-active ghost frames.
 */

#include <linux/types.h>
#include <linux/delay.h>
#include <linux/platform_device.h>
#include <linux/input.h>
#include <linux/input/matrix_keypad.h>
#include <linux/irq.h>
#include <linux/interrupt.h>
#include <linux/hrtimer.h>
#include <linux/ktime.h>
#include <linux/kthread.h>
#include <linux/sched.h>
#include <linux/module.h>
#include <linux/gpio/consumer.h>
#include <linux/io.h>
#include <linux/of.h>
#include <linux/of_address.h>
#include <linux/slab.h>

#define MATRIX_KEYPAD_SETTLE_US_DEFAULT		1000
#define MATRIX_KEYPAD_SETTLE_US_MIN		250
#define MATRIX_KEYPAD_SETTLE_US_MAX		10000
#define MATRIX_KEYPAD_HOLD_MS_DEFAULT		5
#define MATRIX_KEYPAD_HOLD_MS_MAX		50
#define MATRIX_KEYPAD_DEBOUNCE_MS_MAX		100
#define MATRIX_KEYPAD_PRESS_MS_DEFAULT		6
#define MATRIX_KEYPAD_RELEASE_MS_DEFAULT	30

/* MSM8917/QM215 TLMM register layout (pinctrl-msm8917.c) */
#define TLMM_GPIO_REG_SIZE	0x1000
#define TLMM_GPIO_IO_OFFSET	0x4
#define TLMM_CFG_PULL_MASK	0x3
#define TLMM_CFG_OE		BIT(9)
#define TLMM_PULL_NONE		0
#define TLMM_PULL_DOWN		1
#define TLMM_PULL_KEEPER	2

#define MATRIX_KEYPAD_RESEND_US		5000
#define MATRIX_KEYPAD_FALL_US_MAX	100

static unsigned int param_press_ms;
module_param_named(press_ms, param_press_ms, uint, 0644);
MODULE_PARM_DESC(press_ms, "total closed time before DOWN, ms (0 = DT/default)");

static unsigned int param_release_ms;
module_param_named(release_ms, param_release_ms, uint, 0644);
MODULE_PARM_DESC(release_ms, "continuous open time before UP, ms (0 = DT/default)");

static unsigned int param_row_pull = TLMM_PULL_KEEPER;
module_param_named(row_pull, param_row_pull, uint, 0644);
MODULE_PARM_DESC(row_pull, "row bias: 0 none (active discharge), 1 pull-down, 2 keeper (default)");

static unsigned int param_fall_us;
module_param_named(fall_us, param_fall_us, uint, 0644);
MODULE_PARM_DESC(fall_us, "wait after dropping a column before row-follows check, us");

static unsigned int rejected_taps;
module_param(rejected_taps, uint, 0444);
MODULE_PARM_DESC(rejected_taps, "contact bursts shorter than press_ms");

static unsigned int rearm_rescans;
module_param(rearm_rescans, uint, 0444);
MODULE_PARM_DESC(rearm_rescans, "scans started by the row check after IRQ re-arm");

static unsigned int follow_fail;
module_param(follow_fail, uint, 0444);
MODULE_PARM_DESC(follow_fail, "rows that rose with their column but did not fall with it");

static unsigned int irq_no_key;
module_param(irq_no_key, uint, 0444);
MODULE_PARM_DESC(irq_no_key, "row IRQs whose scan never saw a key closed");

struct s22_keypad {
	struct device *dev;
	struct input_dev *input_dev;
	struct gpio_descs *row_gpios;
	struct gpio_descs *col_gpios;
	int *row_irqs;
	unsigned int num_rows;
	unsigned int num_cols;
	unsigned int row_shift;
	unsigned int col_scan_delay_us;
	unsigned int debounce_ms;

	DECLARE_BITMAP(wake_enabled, MATRIX_MAX_ROWS);

	uint32_t last_key_state[MATRIX_MAX_COLS];
	uint32_t raw_key_state[MATRIX_MAX_COLS];
	ktime_t *raw_since;
	u32 *press_acc;
	ktime_t last_scan;
	ktime_t edge_time;

	unsigned int press_us;
	unsigned int release_us;
	unsigned int settle_period_us;
	unsigned int hold_period_us;

	struct kthread_worker *worker;
	struct kthread_work scan_work;
	struct hrtimer scan_timer;
	spinlock_t lock;
	bool scan_pending;
	bool stopped;
	bool irqs_enabled;
	bool rearm_rescan;

	void __iomem **row_cfg;
	void __iomem **row_io;
	unsigned int row_pull;
	ktime_t rearm_time;
	bool irq_burst;
	bool burst_contact;
};

static void __activate_col(struct s22_keypad *keypad, int col, bool on)
{
	struct gpio_desc *desc = keypad->col_gpios->desc[col];

	if (on) {
		gpiod_direction_output(desc, 1);
	} else {
		gpiod_set_value_cansleep(desc, 0);
		gpiod_direction_input(desc);
	}
}

static void activate_col(struct s22_keypad *keypad, int col, bool on)
{
	__activate_col(keypad, col, on);

	if (on && keypad->col_scan_delay_us)
		udelay(keypad->col_scan_delay_us);
}

static void activate_all_cols(struct s22_keypad *keypad, bool on)
{
	int col;

	for (col = 0; col < keypad->num_cols; col++)
		__activate_col(keypad, col, on);
}

static bool row_asserted(struct s22_keypad *keypad, int row)
{
	return gpiod_get_value_cansleep(keypad->row_gpios->desc[row]) > 0;
}

static bool any_row_asserted(struct s22_keypad *keypad)
{
	int row;

	for (row = 0; row < keypad->num_rows; row++)
		if (row_asserted(keypad, row))
			return true;

	return false;
}

static uint32_t read_rows(struct s22_keypad *keypad)
{
	uint32_t rows = 0;
	int row;

	for (row = 0; row < keypad->num_rows; row++)
		if (row_asserted(keypad, row))
			rows |= 1U << row;

	return rows;
}

static void s22_keypad_set_row_pull(struct s22_keypad *keypad,
				    unsigned int pull)
{
	int row;
	u32 ctl;

	if (!keypad->row_cfg || pull == keypad->row_pull)
		return;

	for (row = 0; row < keypad->num_rows; row++) {
		ctl = readl(keypad->row_cfg[row]);
		writel((ctl & ~TLMM_CFG_PULL_MASK) | pull, keypad->row_cfg[row]);
	}
	keypad->row_pull = pull;
}

static void s22_keypad_discharge_rows(struct s22_keypad *keypad)
{
	int row;

	if (!keypad->row_cfg || keypad->row_pull == TLMM_PULL_DOWN)
		return;

	for (row = 0; row < keypad->num_rows; row++)
		writel(readl(keypad->row_cfg[row]) | TLMM_CFG_OE,
		       keypad->row_cfg[row]);
	udelay(1);
	for (row = 0; row < keypad->num_rows; row++)
		writel(readl(keypad->row_cfg[row]) & ~TLMM_CFG_OE,
		       keypad->row_cfg[row]);
}

static void enable_row_irqs(struct s22_keypad *keypad)
{
	int i;

	if (keypad->irqs_enabled)
		return;

	for (i = 0; i < keypad->num_rows; i++)
		enable_irq(keypad->row_irqs[i]);
	keypad->irqs_enabled = true;
}

static void disable_row_irqs(struct s22_keypad *keypad)
{
	int i;

	if (!keypad->irqs_enabled)
		return;

	for (i = 0; i < keypad->num_rows; i++)
		disable_irq_nosync(keypad->row_irqs[i]);
	keypad->irqs_enabled = false;
}

static bool s22_keypad_read_matrix(struct s22_keypad *keypad,
				   uint32_t *new_state, unsigned int fall_us)
{
	int col, count_state = 0;
	uint32_t high, still_high;

	activate_all_cols(keypad, false);
	memset(new_state, 0, sizeof(uint32_t) * MATRIX_MAX_COLS);

	for (col = 0; col < keypad->num_cols; col++) {
		s22_keypad_discharge_rows(keypad);
		activate_col(keypad, col, true);
		high = read_rows(keypad);
		gpiod_direction_output(keypad->col_gpios->desc[col], 0);
		if (high && fall_us)
			udelay(fall_us);
		still_high = high ? read_rows(keypad) : 0;
		new_state[col] = high & ~still_high;
		if (high & still_high)
			follow_fail += hweight32(high & still_high);
		if (new_state[col])
			count_state++;
		activate_col(keypad, col, false);
	}

	return count_state != keypad->num_cols;
}

static void s22_keypad_arm_timer(struct s22_keypad *keypad,
				 unsigned int period_us)
{
	hrtimer_start(&keypad->scan_timer,
		      ns_to_ktime((u64)period_us * NSEC_PER_USEC),
		      HRTIMER_MODE_REL);
}

enum s22_keypad_key_result {
	MKP_KEY_STABLE,
	MKP_KEY_SETTLING,
	MKP_KEY_REPORTED,
};

static enum s22_keypad_key_result
s22_keypad_update_key(struct s22_keypad *keypad, int row, int col,
		      uint32_t raw, ktime_t now, u32 dt_us,
		      unsigned int press_us, unsigned int release_us)
{
	const unsigned short *keycodes = keypad->input_dev->keycode;
	unsigned int idx = row * keypad->num_cols + col;
	ktime_t *since = &keypad->raw_since[idx];
	u32 *acc = &keypad->press_acc[idx];
	uint32_t bit = 1U << row;
	int code;

	if (raw != (keypad->raw_key_state[col] & bit)) {
		keypad->raw_key_state[col] ^= bit;
		*since = now;
	}

	if (keypad->last_key_state[col] & bit) {
		if (raw)
			return MKP_KEY_STABLE;
		if (ktime_us_delta(now, *since) < release_us)
			return MKP_KEY_SETTLING;
	} else if (raw) {
		*acc += dt_us;
		if (*acc < press_us)
			return MKP_KEY_SETTLING;
		*acc = 0;
	} else {
		if (!*acc)
			return MKP_KEY_STABLE;
		if (ktime_us_delta(now, *since) < release_us)
			return MKP_KEY_SETTLING;
		*acc = 0;
		rejected_taps++;
		return MKP_KEY_STABLE;
	}

	code = MATRIX_SCAN_CODE(row, col, keypad->row_shift);
	input_event(keypad->input_dev, EV_MSC, MSC_SCAN, code);
	input_report_key(keypad->input_dev, keycodes[code], !!raw);
	keypad->last_key_state[col] ^= bit;

	return MKP_KEY_REPORTED;
}

static void s22_keypad_scan(struct kthread_work *work)
{
	struct s22_keypad *keypad =
		container_of(work, struct s22_keypad, scan_work);
	uint32_t new_state[MATRIX_MAX_COLS];
	bool valid, settling = false, held = false, reported = false;
	bool rearmed = false;
	unsigned int period_us = 0, press_us, release_us, ms, pull;
	u32 dt_us;
	ktime_t now;
	int row, col;

	ms = READ_ONCE(param_press_ms);
	press_us = ms ? min_t(unsigned int, ms, MATRIX_KEYPAD_DEBOUNCE_MS_MAX) *
			USEC_PER_MSEC : keypad->press_us;
	ms = READ_ONCE(param_release_ms);
	release_us = ms ? min_t(unsigned int, ms, MATRIX_KEYPAD_DEBOUNCE_MS_MAX) *
			  USEC_PER_MSEC : keypad->release_us;
	pull = READ_ONCE(param_row_pull);
	if (pull > TLMM_PULL_KEEPER)
		pull = TLMM_PULL_DOWN;
	s22_keypad_set_row_pull(keypad, pull);

	valid = s22_keypad_read_matrix(keypad, new_state,
			min_t(unsigned int, READ_ONCE(param_fall_us),
			      MATRIX_KEYPAD_FALL_US_MAX));
	now = ktime_get();

	if (valid) {
		dt_us = min_t(s64, ktime_us_delta(now, keypad->last_scan),
			      2 * keypad->settle_period_us);
		keypad->last_scan = now;

		for (col = 0; col < keypad->num_cols; col++) {
			if (new_state[col]) {
				held = true;
				keypad->burst_contact = true;
			}

			for (row = 0; row < keypad->num_rows; row++) {
				uint32_t raw = new_state[col] & (1U << row);
				enum s22_keypad_key_result res;

				res = s22_keypad_update_key(keypad, row, col,
							    raw, now, dt_us,
							    press_us,
							    release_us);
				if (res == MKP_KEY_SETTLING)
					settling = true;
				else if (res == MKP_KEY_REPORTED)
					reported = true;
			}
		}
		if (reported)
			input_sync(keypad->input_dev);
	} else {
		settling = true;
	}

	if (ktime_us_delta(now, keypad->edge_time) <
	    max(press_us, release_us) + 2 * keypad->settle_period_us)
		settling = true;

	if (held)
		keypad->rearm_rescan = false;

	if (settling)
		period_us = keypad->settle_period_us;
	else if (held)
		period_us = keypad->hold_period_us;

	if (!period_us)
		s22_keypad_discharge_rows(keypad);
	activate_all_cols(keypad, true);

	spin_lock_irq(&keypad->lock);
	if (keypad->stopped) {
		/* s22_keypad_stop() finishes shutdown */
	} else if (period_us) {
		s22_keypad_arm_timer(keypad, period_us);
	} else {
		if (keypad->irq_burst && !keypad->burst_contact)
			irq_no_key++;
		keypad->irq_burst = false;
		keypad->rearm_time = ktime_get();
		keypad->scan_pending = false;
		enable_row_irqs(keypad);
		rearmed = true;
	}
	spin_unlock_irq(&keypad->lock);

	if (!rearmed || keypad->rearm_rescan)
		return;
	if (keypad->col_scan_delay_us)
		udelay(keypad->col_scan_delay_us);
	if (!any_row_asserted(keypad))
		return;

	spin_lock_irq(&keypad->lock);
	if (!keypad->scan_pending && !keypad->stopped) {
		disable_row_irqs(keypad);
		keypad->scan_pending = true;
		keypad->rearm_rescan = true;
		keypad->edge_time = ktime_get();
		rearm_rescans++;
		kthread_queue_work(keypad->worker, &keypad->scan_work);
	}
	spin_unlock_irq(&keypad->lock);
}

static enum hrtimer_restart s22_keypad_timer(struct hrtimer *timer)
{
	struct s22_keypad *keypad =
		container_of(timer, struct s22_keypad, scan_timer);

	kthread_queue_work(keypad->worker, &keypad->scan_work);
	return HRTIMER_NORESTART;
}

static irqreturn_t s22_keypad_interrupt(int irq, void *id)
{
	struct s22_keypad *keypad = id;
	unsigned long flags;

	spin_lock_irqsave(&keypad->lock, flags);
	if (unlikely(keypad->scan_pending || keypad->stopped))
		goto out;

	disable_row_irqs(keypad);
	keypad->scan_pending = true;
	keypad->rearm_rescan = false;
	keypad->edge_time = ktime_get();
	keypad->irq_burst = ktime_us_delta(keypad->edge_time,
					   keypad->rearm_time) >=
			    MATRIX_KEYPAD_RESEND_US;
	keypad->burst_contact = false;
	kthread_queue_work(keypad->worker, &keypad->scan_work);

out:
	spin_unlock_irqrestore(&keypad->lock, flags);
	return IRQ_HANDLED;
}

static int s22_keypad_start(struct input_dev *dev)
{
	struct s22_keypad *keypad = input_get_drvdata(dev);

	spin_lock_irq(&keypad->lock);
	keypad->stopped = false;
	keypad->scan_pending = true;
	keypad->edge_time = ktime_get();
	spin_unlock_irq(&keypad->lock);

	kthread_queue_work(keypad->worker, &keypad->scan_work);
	return 0;
}

static void s22_keypad_stop(struct input_dev *dev)
{
	struct s22_keypad *keypad = input_get_drvdata(dev);

	spin_lock_irq(&keypad->lock);
	keypad->stopped = true;
	spin_unlock_irq(&keypad->lock);

	hrtimer_cancel(&keypad->scan_timer);
	kthread_cancel_work_sync(&keypad->scan_work);

	s22_keypad_set_row_pull(keypad, TLMM_PULL_DOWN);
	activate_all_cols(keypad, true);

	spin_lock_irq(&keypad->lock);
	disable_row_irqs(keypad);
	keypad->scan_pending = false;
	spin_unlock_irq(&keypad->lock);
}

static int s22_keypad_suspend(struct device *dev)
{
	struct s22_keypad *keypad = dev_get_drvdata(dev);
	int i;

	s22_keypad_stop(keypad->input_dev);

	if (device_may_wakeup(dev)) {
		for (i = 0; i < keypad->num_rows; i++) {
			if (enable_irq_wake(keypad->row_irqs[i]) == 0)
				__set_bit(i, keypad->wake_enabled);
		}
	}

	return 0;
}

static int s22_keypad_resume(struct device *dev)
{
	struct s22_keypad *keypad = dev_get_drvdata(dev);
	int i;

	if (device_may_wakeup(dev)) {
		for (i = 0; i < keypad->num_rows; i++) {
			if (test_and_clear_bit(i, keypad->wake_enabled))
				disable_irq_wake(keypad->row_irqs[i]);
		}
	}

	s22_keypad_start(keypad->input_dev);
	return 0;
}

static DEFINE_SIMPLE_DEV_PM_OPS(s22_keypad_pm_ops,
				s22_keypad_suspend, s22_keypad_resume);

static int s22_keypad_map_rows(struct device *dev, struct s22_keypad *keypad)
{
	struct device_node *np = dev->of_node;
	struct device_node *tlmm_np = NULL;
	struct resource res;
	struct of_phandle_args args;
	int row, ret;

	keypad->row_pull = TLMM_PULL_DOWN;

	keypad->row_cfg = devm_kcalloc(dev, keypad->num_rows,
				       sizeof(void __iomem *), GFP_KERNEL);
	keypad->row_io = devm_kcalloc(dev, keypad->num_rows,
				      sizeof(void __iomem *), GFP_KERNEL);
	if (!keypad->row_cfg || !keypad->row_io)
		goto fail;

	for (row = 0; row < keypad->num_rows; row++) {
		u32 hw;

		ret = of_parse_phandle_with_args(np, "row-gpios", "#gpio-cells",
						 row, &args);
		if (ret)
			goto fail;

		if (!tlmm_np) {
			tlmm_np = args.np;
			if (of_address_to_resource(tlmm_np, 0, &res)) {
				of_node_put(args.np);
				goto fail;
			}
		} else if (args.np != tlmm_np) {
			of_node_put(args.np);
			goto fail;
		} else {
			of_node_put(args.np);
		}

		hw = args.args[0];
		if ((u64)(hw + 1) * TLMM_GPIO_REG_SIZE > resource_size(&res))
			goto fail;

		keypad->row_cfg[row] = devm_ioremap(dev,
				res.start + hw * TLMM_GPIO_REG_SIZE,
				TLMM_GPIO_IO_OFFSET + 4);
		if (!keypad->row_cfg[row])
			goto fail;
		keypad->row_io[row] = keypad->row_cfg[row] + TLMM_GPIO_IO_OFFSET;
	}

	of_node_put(tlmm_np);

	for (row = 0; row < keypad->num_rows; row++)
		writel(0, keypad->row_io[row]);
	keypad->row_pull = readl(keypad->row_cfg[0]) & TLMM_CFG_PULL_MASK;
	dev_info(dev, "rows at %pa, boot bias %u, row_pull %u, fall %u us\n",
		 &res.start, keypad->row_pull, param_row_pull, param_fall_us);
	return 0;

fail:
	if (tlmm_np)
		of_node_put(tlmm_np);
	keypad->row_cfg = NULL;
	keypad->row_io = NULL;
	keypad->row_pull = TLMM_PULL_DOWN;
	return -ENODEV;
}

static int s22_keypad_probe(struct platform_device *pdev)
{
	struct device *dev = &pdev->dev;
	struct device_node *np = dev->of_node;
	struct s22_keypad *keypad;
	struct input_dev *input_dev;
	u32 settle_us = MATRIX_KEYPAD_SETTLE_US_DEFAULT;
	u32 hold_ms = MATRIX_KEYPAD_HOLD_MS_DEFAULT;
	u32 press_ms = MATRIX_KEYPAD_PRESS_MS_DEFAULT;
	u32 release_ms = MATRIX_KEYPAD_RELEASE_MS_DEFAULT;
	bool wakeup;
	int i, err;

	keypad = devm_kzalloc(dev, sizeof(*keypad), GFP_KERNEL);
	if (!keypad)
		return -ENOMEM;

	keypad->dev = dev;
	keypad->row_gpios = devm_gpiod_get_array(dev, "row", GPIOD_IN);
	if (IS_ERR(keypad->row_gpios))
		return dev_err_probe(dev, PTR_ERR(keypad->row_gpios),
				     "failed to get row GPIOs\n");

	keypad->col_gpios = devm_gpiod_get_array(dev, "col", GPIOD_OUT_HIGH);
	if (IS_ERR(keypad->col_gpios))
		return dev_err_probe(dev, PTR_ERR(keypad->col_gpios),
				     "failed to get col GPIOs\n");

	keypad->num_rows = keypad->row_gpios->ndescs;
	keypad->num_cols = keypad->col_gpios->ndescs;
	if (!keypad->num_rows || !keypad->num_cols ||
	    keypad->num_rows > MATRIX_MAX_ROWS ||
	    keypad->num_cols > MATRIX_MAX_COLS)
		return -EINVAL;

	keypad->row_shift = get_count_order(keypad->num_cols);
	keypad->stopped = true;
	spin_lock_init(&keypad->lock);
	kthread_init_work(&keypad->scan_work, s22_keypad_scan);
	hrtimer_setup(&keypad->scan_timer, s22_keypad_timer,
		      CLOCK_MONOTONIC, HRTIMER_MODE_REL);

	of_property_read_u32(np, "debounce-delay-ms", &keypad->debounce_ms);
	of_property_read_u32(np, "col-scan-delay-us", &keypad->col_scan_delay_us);
	of_property_read_u32(np, "bullitt,settle-period-us", &settle_us);
	of_property_read_u32(np, "bullitt,rescan-period-ms", &hold_ms);
	of_property_read_u32(np, "bullitt,press-period-ms", &press_ms);
	of_property_read_u32(np, "bullitt,release-period-ms", &release_ms);

	keypad->debounce_ms = min_t(unsigned int, keypad->debounce_ms,
				    MATRIX_KEYPAD_DEBOUNCE_MS_MAX);
	settle_us = clamp_t(u32, settle_us, MATRIX_KEYPAD_SETTLE_US_MIN,
			    MATRIX_KEYPAD_SETTLE_US_MAX);
	hold_ms = clamp_t(u32, hold_ms, 1, MATRIX_KEYPAD_HOLD_MS_MAX);
	press_ms = clamp_t(u32, press_ms, keypad->debounce_ms,
			   MATRIX_KEYPAD_DEBOUNCE_MS_MAX);
	release_ms = clamp_t(u32, release_ms, keypad->debounce_ms,
			     MATRIX_KEYPAD_DEBOUNCE_MS_MAX);

	keypad->press_us = press_ms * USEC_PER_MSEC;
	keypad->release_us = release_ms * USEC_PER_MSEC;
	keypad->settle_period_us = settle_us;
	keypad->hold_period_us = hold_ms * USEC_PER_MSEC;

	keypad->raw_since = devm_kcalloc(dev, keypad->num_rows * keypad->num_cols,
					 sizeof(*keypad->raw_since), GFP_KERNEL);
	keypad->press_acc = devm_kcalloc(dev, keypad->num_rows * keypad->num_cols,
					 sizeof(*keypad->press_acc), GFP_KERNEL);
	keypad->row_irqs = devm_kcalloc(dev, keypad->num_rows,
					sizeof(*keypad->row_irqs), GFP_KERNEL);
	if (!keypad->raw_since || !keypad->press_acc || !keypad->row_irqs)
		return -ENOMEM;

	err = s22_keypad_map_rows(dev, keypad);
	if (err)
		dev_warn(dev, "row TLMM regs not mapped (%d): row_pull disabled\n",
			 err);

	keypad->worker = kthread_create_worker(0, "s22_keypad");
	if (IS_ERR(keypad->worker))
		return PTR_ERR(keypad->worker);
	sched_set_fifo(keypad->worker->task);

	input_dev = devm_input_allocate_device(dev);
	if (!input_dev) {
		err = -ENOMEM;
		goto err_destroy_worker;
	}
	keypad->input_dev = input_dev;
	input_dev->name = "Cat S22 Flip Keypad";
	input_dev->id.bustype = BUS_HOST;
	input_dev->open = s22_keypad_start;
	input_dev->close = s22_keypad_stop;

	err = matrix_keypad_build_keymap(NULL, NULL,
					 keypad->num_rows, keypad->num_cols,
					 NULL, input_dev);
	if (err) {
		dev_err(dev, "failed to build keymap: %d\n", err);
		goto err_destroy_worker;
	}

	if (!of_property_read_bool(np, "linux,no-autorepeat"))
		__set_bit(EV_REP, input_dev->evbit);
	input_set_capability(input_dev, EV_MSC, MSC_SCAN);
	input_set_drvdata(input_dev, keypad);

	for (i = 0; i < keypad->num_rows; i++) {
		int irq = gpiod_to_irq(keypad->row_gpios->desc[i]);

		if (irq < 0) {
			err = irq;
			goto err_destroy_worker;
		}
		keypad->row_irqs[i] = irq;
		err = devm_request_any_context_irq(dev, irq,
						   s22_keypad_interrupt,
						   IRQF_TRIGGER_RISING |
						   IRQF_TRIGGER_FALLING,
						   "s22-keypad", keypad);
		if (err < 0) {
			dev_err(dev, "failed to request row%d IRQ %d: %d\n",
				i, irq, err);
			goto err_destroy_worker;
		}
	}

	keypad->irqs_enabled = true;
	disable_row_irqs(keypad);

	err = input_register_device(input_dev);
	if (err)
		goto err_destroy_worker;

	wakeup = of_property_read_bool(np, "wakeup-source") ||
		 of_property_read_bool(np, "linux,wakeup");
	device_init_wakeup(dev, wakeup);
	platform_set_drvdata(pdev, keypad);

	dev_info(dev, "debounce %u ms, press %u ms (accum), release %u ms, settle %u us, hold %u ms\n",
		 keypad->debounce_ms, press_ms, release_ms, settle_us, hold_ms);
	return 0;

err_destroy_worker:
	kthread_destroy_worker(keypad->worker);
	return err;
}

static void s22_keypad_remove(struct platform_device *pdev)
{
	struct s22_keypad *keypad = platform_get_drvdata(pdev);

	device_init_wakeup(&pdev->dev, false);
	input_unregister_device(keypad->input_dev);
	hrtimer_cancel(&keypad->scan_timer);
	kthread_cancel_work_sync(&keypad->scan_work);
	kthread_destroy_worker(keypad->worker);
}

static const struct of_device_id s22_keypad_dt_match[] = {
	{ .compatible = "cat,s22flip-matrix-keypad" },
	{ }
};
MODULE_DEVICE_TABLE(of, s22_keypad_dt_match);

static struct platform_driver s22_keypad_driver = {
	.probe = s22_keypad_probe,
	.remove = s22_keypad_remove,
	.driver = {
		.name = "cat-s22flip-keypad",
		.pm = pm_sleep_ptr(&s22_keypad_pm_ops),
		.of_match_table = s22_keypad_dt_match,
	},
};
module_platform_driver(s22_keypad_driver);

MODULE_AUTHOR("Marek Vasut <marek.vasut@gmail.com>");
MODULE_AUTHOR("cat-s22 (axelwar716/cat-shit22-kernel)");
MODULE_DESCRIPTION("Cat S22 Flip debounced GPIO matrix keypad driver");
MODULE_LICENSE("GPL");
