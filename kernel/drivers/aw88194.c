// SPDX-License-Identifier: GPL-2.0-only
/*
 * Awinic AW88194 / AW88194A SmartPA I2C ASoC codec driver (Linux 7.0)
 *
 * Based on the Awinic aw881xx driver and the Cat S22 Flip ACF/DSP-PID
 * bring-up discoveries from:
 *   https://github.com/axelwar716/cat-shit22-kernel (branch stock-stable-5,
 *   Copyright (C) 2026 cat-s22, GPL-2.0)
 */

#include <linux/delay.h>
#include <linux/firmware.h>
#include <linux/gpio/consumer.h>
#include <linux/i2c.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/of.h>
#include <linux/slab.h>
#include <sound/pcm.h>
#include <sound/pcm_params.h>
#include <sound/soc.h>
#include <sound/tlv.h>

#define AW88194_REG_ID		0x00
#define AW88194_REG_SYSST	0x01
#define AW88194_REG_SYSINT	0x02
#define AW88194_REG_SYSINTM	0x03
#define AW88194_REG_SYSCTRL	0x04
#define AW88194_REG_I2SCTRL	0x05
#define AW88194_REG_I2SCFG1	0x06
#define AW88194_REG_PWMCTRL	0x08
#define AW88194_REG_HAGCCFG6	0x0f
#define AW88194_REG_SYSCTRL2	0x11
#define AW88194_REG_DSPMADD	0x40
#define AW88194_REG_DSPMDAT	0x41
#define AW88194_REG_WDT		0x42
#define AW88194_REG_PLLCTRL1	0x65
#define AW88194_REG_PRODUCT_ID	0x79

#define AW88194_CHIPID		0x1806
#define AW88194_SW_RESET	0x55aa

#define AW88194_PID_01		0x01
#define AW88194_PID_03		0x03

#define AW88194_DSP_PID_ADDR	0x1f80
#define AW88194_DSP_PID_01	0x0000
#define AW88194_DSP_PID_03	0x6e90
#define AW88194_DSP_CFG_ADDR	0x8600
#define AW88194_DSP_FW_ADDR	0x8c00

/* SYSST */
#define AW88194_SYSST_UVLOS	BIT(14)
#define AW88194_SYSST_BSTOCS	BIT(11)
#define AW88194_SYSST_BSTS	BIT(9)
#define AW88194_SYSST_SWS	BIT(8)
#define AW88194_SYSST_NOCLKS	BIT(5)
#define AW88194_SYSST_CLKS	BIT(4)
#define AW88194_SYSST_OCDS	BIT(3)
#define AW88194_SYSST_OTHS	BIT(1)
#define AW88194_SYSST_PLLS	BIT(0)

#define AW88194_IIS_CHECK_MASK \
	(AW88194_SYSST_UVLOS | AW88194_SYSST_NOCLKS | AW88194_SYSST_CLKS | \
	 AW88194_SYSST_OCDS | AW88194_SYSST_OTHS | AW88194_SYSST_PLLS)
#define AW88194_IIS_CHECK_VAL \
	(AW88194_SYSST_CLKS | AW88194_SYSST_PLLS)

#define AW88194_SYSST_CHECK_MASK \
	(AW88194_SYSST_UVLOS | AW88194_SYSST_BSTOCS | AW88194_SYSST_BSTS | \
	 AW88194_SYSST_SWS | AW88194_SYSST_NOCLKS | AW88194_SYSST_CLKS | \
	 AW88194_SYSST_OCDS | AW88194_SYSST_OTHS | AW88194_SYSST_PLLS)
#define AW88194_SYSST_CHECK_VAL \
	(AW88194_SYSST_BSTS | AW88194_SYSST_SWS | \
	 AW88194_SYSST_CLKS | AW88194_SYSST_PLLS)

/* SYSCTRL */
#define AW88194_SYSCTRL_DSP_BYPASS	BIT(2)
#define AW88194_SYSCTRL_AMPPD		BIT(1)
#define AW88194_SYSCTRL_PWDN		BIT(0)

/* PWMCTRL */
#define AW88194_PWMCTRL_HMUTE		BIT(0)

/* SYSCTRL2 */
#define AW88194_SYSCTRL2_MEMCLK_PLL	BIT(12)

/* PLLCTRL1 */
#define AW88194_PLLCTRL1_CCO_MUX	BIT(14)

/* I2SCFG1 */
#define AW88194_I2SCFG1_TXEN		BIT(0)

/* ACF v1.0.0.0 container format */
#define AW_ACF_FILE_ID		0x0a15f908
#define AW_ACF_HDR_VER_1_0_0_0	0x01000000
#define AW_ACF_DDE_DEFAULT	2
#define AW_ACF_SEC_REG		0
#define AW_ACF_SEC_DSP_CFG	2
#define AW_ACF_SEC_DSP_FW	3

struct aw_acf_hdr {
	__le32 a_id;
	char a_project[24];
	char a_custom[16];
	char a_version[4];
	__le32 a_author_id;
	__le32 a_ddt_size;
	__le32 a_ddt_num;
	__le32 a_hdr_offset;
	__le32 a_hdr_version;
	__le32 reserve[3];
} __packed;

struct aw_acf_dde_v1 {
	__le32 type;
	char dev_name[16];
	__le16 dev_index;
	__le16 dev_bus;
	__le16 dev_addr;
	__le16 dev_profile;
	__le32 data_type;
	__le32 data_size;
	__le32 data_offset;
	__le32 data_crc;
	char dev_profile_str[32];
	__le32 chip_id;
	__le32 reserve[4];
} __packed;

struct aw88194_priv {
	struct i2c_client *i2c;
	struct device *dev;
	struct gpio_desc *reset_gpio;
	struct mutex lock;

	const struct firmware *acf_fw;
	const u8 *reg_data;
	u32 reg_len;
	const u8 *dsp_fw_data;
	u32 dsp_fw_len;
	const u8 *dsp_cfg_data;
	u32 dsp_cfg_len;

	u16 chipid;
	u8 pid;
	u16 intmask;
	u8 init_vol_reg;	/* factory attenuation reg from ACF */
	int vol_step;		/* 0..100 user volume (100 = init_vol_reg) */
	bool dsp_bypass;
	bool dsp_started;
	bool dsp_pid_checked;
	bool powered;
};

static int aw88194_read(struct aw88194_priv *aw, u8 reg, u16 *val)
{
	u8 buf[2];
	struct i2c_msg msgs[2] = {
		{
			.addr = aw->i2c->addr,
			.flags = 0,
			.len = 1,
			.buf = &reg,
		},
		{
			.addr = aw->i2c->addr,
			.flags = I2C_M_RD,
			.len = 2,
			.buf = buf,
		},
	};
	int ret;

	ret = i2c_transfer(aw->i2c->adapter, msgs, 2);
	if (ret < 0)
		return ret;
	if (ret != 2)
		return -EIO;

	*val = ((u16)buf[0] << 8) | buf[1];
	return 0;
}

static int aw88194_write(struct aw88194_priv *aw, u8 reg, u16 val)
{
	u8 buf[3] = { reg, val >> 8, val & 0xff };
	int ret;

	ret = i2c_master_send(aw->i2c, buf, sizeof(buf));
	if (ret < 0)
		return ret;
	return ret == sizeof(buf) ? 0 : -EIO;
}

static int aw88194_update_bits(struct aw88194_priv *aw, u8 reg,
			       u16 mask, u16 val)
{
	u16 cur;
	int ret;

	ret = aw88194_read(aw, reg, &cur);
	if (ret)
		return ret;
	cur = (cur & ~mask) | (val & mask);
	return aw88194_write(aw, reg, cur);
}

static int aw88194_dsp_read(struct aw88194_priv *aw, u16 addr, u16 *val)
{
	u16 dummy;
	int ret;

	ret = aw88194_write(aw, AW88194_REG_DSPMADD, addr);
	if (!ret)
		ret = aw88194_read(aw, AW88194_REG_DSPMDAT, val);
	/* Clear DSP select state per Awinic reference */
	aw88194_read(aw, AW88194_REG_ID, &dummy);
	return ret;
}

static int aw88194_dsp_write_buf(struct aw88194_priv *aw, u16 base,
				 const u8 *data, u32 len)
{
	u8 chunk[1 + 64];
	u32 off;
	int ret;

	if (!data || !len || (len & 1))
		return -EINVAL;

	ret = aw88194_write(aw, AW88194_REG_DSPMADD, base);
	if (ret)
		return ret;

	/* ACF stores DSP words little-endian; I2C expects big-endian words */
	for (off = 0; off < len; ) {
		u32 n = min_t(u32, len - off, 64);
		u32 i;

		chunk[0] = AW88194_REG_DSPMDAT;
		for (i = 0; i < n; i += 2) {
			chunk[1 + i] = data[off + i + 1];
			chunk[1 + i + 1] = data[off + i];
		}

		ret = i2c_master_send(aw->i2c, chunk, 1 + n);
		if (ret < 0)
			return ret;
		if (ret != 1 + n)
			return -EIO;
		off += n;
	}
	return 0;
}

static const char *aw88194_dev_name(struct aw88194_priv *aw)
{
	return aw->pid == AW88194_PID_03 ? "aw88194A" : "aw88194";
}

static int aw88194_select_acf_set(struct aw88194_priv *aw, const char *name)
{
	const struct aw_acf_hdr *hdr;
	const struct aw_acf_dde_v1 *dde;
	u32 num, hoff, i;

	if (!aw->acf_fw || aw->acf_fw->size < sizeof(*hdr))
		return -EINVAL;

	hdr = (const struct aw_acf_hdr *)aw->acf_fw->data;
	if (le32_to_cpu(hdr->a_id) != AW_ACF_FILE_ID ||
	    le32_to_cpu(hdr->a_hdr_version) != AW_ACF_HDR_VER_1_0_0_0) {
		dev_err(aw->dev, "unsupported ACF header id=0x%x ver=0x%x\n",
			le32_to_cpu(hdr->a_id), le32_to_cpu(hdr->a_hdr_version));
		return -EINVAL;
	}

	num = le32_to_cpu(hdr->a_ddt_num);
	hoff = le32_to_cpu(hdr->a_hdr_offset);
	if (hoff + num * sizeof(*dde) > aw->acf_fw->size)
		return -EINVAL;

	dde = (const struct aw_acf_dde_v1 *)(aw->acf_fw->data + hoff);
	aw->reg_data = NULL;
	aw->dsp_fw_data = NULL;
	aw->dsp_cfg_data = NULL;

	for (i = 0; i < num; i++) {
		u32 doff, dsz, dtype;

		if (le32_to_cpu(dde[i].type) != AW_ACF_DDE_DEFAULT)
			continue;
		if (le32_to_cpu(dde[i].chip_id) != aw->chipid)
			continue;
		if (strncmp(dde[i].dev_name, name, sizeof(dde[i].dev_name)))
			continue;

		doff = le32_to_cpu(dde[i].data_offset);
		dsz = le32_to_cpu(dde[i].data_size);
		if (doff + dsz > aw->acf_fw->size)
			return -EINVAL;

		dtype = le32_to_cpu(dde[i].data_type);
		if (dtype == AW_ACF_SEC_REG) {
			aw->reg_data = aw->acf_fw->data + doff;
			aw->reg_len = dsz;
		} else if (dtype == AW_ACF_SEC_DSP_FW) {
			aw->dsp_fw_data = aw->acf_fw->data + doff;
			aw->dsp_fw_len = dsz;
		} else if (dtype == AW_ACF_SEC_DSP_CFG) {
			aw->dsp_cfg_data = aw->acf_fw->data + doff;
			aw->dsp_cfg_len = dsz;
		}
	}

	if (!aw->reg_data || !aw->dsp_fw_data || !aw->dsp_cfg_data) {
		dev_err(aw->dev, "ACF missing sections for [%s]\n", name);
		return -ENOENT;
	}

	dev_info(aw->dev, "ACF [%s]: reg=%uB fw=%uB cfg=%uB\n",
		 name, aw->reg_len, aw->dsp_fw_len, aw->dsp_cfg_len);
	return 0;
}

static int aw88194_ensure_acf(struct aw88194_priv *aw)
{
	int ret;

	if (aw->acf_fw)
		return 0;

	ret = request_firmware(&aw->acf_fw, "aw881xx_acf.bin", aw->dev);
	if (ret) {
		dev_err(aw->dev, "failed to load aw881xx_acf.bin: %d\n", ret);
		return ret;
	}

	ret = aw88194_select_acf_set(aw, aw88194_dev_name(aw));
	if (ret) {
		release_firmware(aw->acf_fw);
		aw->acf_fw = NULL;
	}
	return ret;
}

static int aw88194_apply_volume(struct aw88194_priv *aw)
{
	/* Map vol_step 0..100 -> init_vol_reg + (100 - vol_step) (0.5 dB/step) */
	u32 atten = aw->init_vol_reg + (100 - aw->vol_step);

	if (atten > 0xff)
		atten = 0xff;
	return aw88194_update_bits(aw, AW88194_REG_HAGCCFG6,
				   0xff00, (u16)(atten << 8));
}

static int aw88194_apply_regs(struct aw88194_priv *aw)
{
	u32 i;
	u16 sysctrl = 0;

	for (i = 0; i + 4 <= aw->reg_len; i += 4) {
		u16 addr = aw->reg_data[i] | ((u16)aw->reg_data[i + 1] << 8);
		u16 val = aw->reg_data[i + 2] | ((u16)aw->reg_data[i + 3] << 8);

		if (addr == AW88194_REG_SYSINTM) {
			aw->intmask = val;
			val = 0xffff;
		} else if (addr == AW88194_REG_PWMCTRL) {
			u16 cur = 0;

			aw88194_read(aw, AW88194_REG_PWMCTRL, &cur);
			val = (val & ~AW88194_PWMCTRL_HMUTE) |
			      (cur & AW88194_PWMCTRL_HMUTE);
		} else if (addr == AW88194_REG_HAGCCFG6) {
			aw->init_vol_reg = val >> 8;
		}

		aw88194_write(aw, (u8)addr, val);
	}

	aw88194_read(aw, AW88194_REG_SYSCTRL, &sysctrl);
	aw->dsp_bypass = !!(sysctrl & AW88194_SYSCTRL_DSP_BYPASS);
	return aw88194_apply_volume(aw);
}

static int aw88194_check_iis_pll(struct aw88194_priv *aw)
{
	u16 st = 0, pll = 0;
	int i;

	for (i = 0; i < 10; i++) {
		if (!aw88194_read(aw, AW88194_REG_SYSST, &st) &&
		    (st & AW88194_IIS_CHECK_MASK) == AW88194_IIS_CHECK_VAL)
			return 0;
		usleep_range(2000, 2200);
	}

	/* Mode 2 fallback: momentarily toggle CCO_MUX per Awinic reference */
	if (!aw88194_read(aw, AW88194_REG_PLLCTRL1, &pll) &&
	    (pll & AW88194_PLLCTRL1_CCO_MUX)) {
		aw88194_update_bits(aw, AW88194_REG_PLLCTRL1,
				    AW88194_PLLCTRL1_CCO_MUX, 0);
		for (i = 0; i < 5; i++) {
			if (!aw88194_read(aw, AW88194_REG_SYSST, &st) &&
			    (st & AW88194_IIS_CHECK_MASK) == AW88194_IIS_CHECK_VAL)
				break;
			usleep_range(2000, 2200);
		}
		aw88194_update_bits(aw, AW88194_REG_PLLCTRL1,
				    AW88194_PLLCTRL1_CCO_MUX,
				    AW88194_PLLCTRL1_CCO_MUX);
		usleep_range(2000, 2200);
		for (i = 0; i < 5; i++) {
			if (!aw88194_read(aw, AW88194_REG_SYSST, &st) &&
			    (st & AW88194_IIS_CHECK_MASK) == AW88194_IIS_CHECK_VAL)
				return 0;
			usleep_range(2000, 2200);
		}
	}

	dev_err(aw->dev, "I2S PLL lock failed (SYSST=0x%04x)\n", st);
	return -ETIMEDOUT;
}

static int aw88194_load_dsp(struct aw88194_priv *aw)
{
	int ret;

	ret = aw88194_apply_regs(aw);
	if (ret)
		return ret;

	/* First start with I2S running: read DSP PID at 0x1f80 to verify ACF set */
	if (!aw->dsp_pid_checked && !aw88194_check_iis_pll(aw)) {
		u16 dsp_pid = 0;

		if (!aw88194_dsp_read(aw, AW88194_DSP_PID_ADDR, &dsp_pid)) {
			u8 new_pid = aw->pid;

			if (dsp_pid == AW88194_DSP_PID_01)
				new_pid = AW88194_PID_01;
			else if (dsp_pid == AW88194_DSP_PID_03)
				new_pid = AW88194_PID_03;

			aw->dsp_pid_checked = true;
			dev_info(aw->dev, "DSP PID=0x%04x -> pid=0x%02x (%s)\n",
				 dsp_pid, new_pid,
				 new_pid == AW88194_PID_03 ? "aw88194A" : "aw88194");

			if (new_pid != aw->pid) {
				aw->pid = new_pid;
				ret = aw88194_select_acf_set(aw, aw88194_dev_name(aw));
				if (ret)
					return ret;
				ret = aw88194_apply_regs(aw);
				if (ret)
					return ret;
			}
		}
	}

	aw88194_update_bits(aw, AW88194_REG_PWMCTRL,
			    AW88194_PWMCTRL_HMUTE, AW88194_PWMCTRL_HMUTE);
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
			    AW88194_SYSCTRL_DSP_BYPASS, AW88194_SYSCTRL_DSP_BYPASS);
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL2,
			    AW88194_SYSCTRL2_MEMCLK_PLL, 0);

	ret = aw88194_dsp_write_buf(aw, AW88194_DSP_FW_ADDR,
				    aw->dsp_fw_data, aw->dsp_fw_len);
	if (ret) {
		dev_err(aw->dev, "DSP FW write failed: %d\n", ret);
		return ret;
	}

	ret = aw88194_dsp_write_buf(aw, AW88194_DSP_CFG_ADDR,
				    aw->dsp_cfg_data, aw->dsp_cfg_len);
	if (ret) {
		dev_err(aw->dev, "DSP CFG write failed: %d\n", ret);
		return ret;
	}

	aw88194_update_bits(aw, AW88194_REG_SYSCTRL2,
			    AW88194_SYSCTRL2_MEMCLK_PLL,
			    AW88194_SYSCTRL2_MEMCLK_PLL);
	return 0;
}

static int aw88194_start(struct aw88194_priv *aw)
{
	u16 st = 0, wdt = 0;
	int ret, attempt, i;

	if (aw->powered)
		return 0;

	ret = aw88194_ensure_acf(aw);
	if (ret)
		return ret;

	if (!aw->dsp_started) {
		ret = aw88194_load_dsp(aw);
		if (ret)
			return ret;
	}

	/* Power up chip */
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL, AW88194_SYSCTRL_PWDN, 0);
	usleep_range(2000, 2200);

	ret = aw88194_check_iis_pll(aw);
	if (ret)
		goto err_pdn;

	/* Power up amplifier */
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL, AW88194_SYSCTRL_AMPPD, 0);
	usleep_range(1000, 1200);

	for (i = 0; i < 10; i++) {
		if (!aw88194_read(aw, AW88194_REG_SYSST, &st) &&
		    (st & AW88194_SYSST_CHECK_MASK) == AW88194_SYSST_CHECK_VAL)
			break;
		usleep_range(2000, 2200);
	}
	if ((st & AW88194_SYSST_CHECK_MASK) != AW88194_SYSST_CHECK_VAL) {
		dev_err(aw->dev, "SYSST check failed (0x%04x)\n", st);
		ret = -ETIMEDOUT;
		goto err_pdn;
	}

	/* Start DSP and verify WDT ticks (up to 3 reloads) */
	if (!aw->dsp_bypass) {
		bool ok = false;

		for (attempt = 0; attempt < 3 && !ok; attempt++) {
			for (i = 0; i < 5; i++) {
				aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
						    AW88194_SYSCTRL_DSP_BYPASS,
						    AW88194_SYSCTRL_DSP_BYPASS);
				aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
						    AW88194_SYSCTRL_DSP_BYPASS, 0);
				usleep_range(2000, 2200);
				if (!aw88194_read(aw, AW88194_REG_WDT, &wdt) && wdt) {
					ok = true;
					break;
				}
			}
			if (!ok && attempt < 2) {
				dev_warn(aw->dev, "DSP WDT=0, reloading firmware (%d)\n",
					 attempt + 1);
				aw88194_load_dsp(aw);
				aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
						    AW88194_SYSCTRL_PWDN |
						    AW88194_SYSCTRL_AMPPD, 0);
				usleep_range(2000, 2200);
			}
		}
		if (!ok) {
			dev_err(aw->dev, "DSP watchdog failed to start\n");
			ret = -EIO;
			goto err_pdn;
		}
	}

	aw88194_update_bits(aw, AW88194_REG_I2SCFG1,
			    AW88194_I2SCFG1_TXEN, AW88194_I2SCFG1_TXEN);
	aw88194_read(aw, AW88194_REG_SYSINT, &st);
	aw88194_apply_volume(aw);
	aw88194_update_bits(aw, AW88194_REG_PWMCTRL, AW88194_PWMCTRL_HMUTE, 0);

	aw->powered = true;
	aw->dsp_started = true;
	dev_info(aw->dev, "speaker amp started (SYSST=0x%04x WDT=0x%04x)\n",
		 st, wdt);
	return 0;

err_pdn:
	aw88194_update_bits(aw, AW88194_REG_PWMCTRL,
			    AW88194_PWMCTRL_HMUTE, AW88194_PWMCTRL_HMUTE);
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
			    AW88194_SYSCTRL_AMPPD | AW88194_SYSCTRL_PWDN,
			    AW88194_SYSCTRL_AMPPD | AW88194_SYSCTRL_PWDN);
	return ret;
}

static void aw88194_stop(struct aw88194_priv *aw)
{
	if (!aw->powered)
		return;

	aw88194_update_bits(aw, AW88194_REG_PWMCTRL,
			    AW88194_PWMCTRL_HMUTE, AW88194_PWMCTRL_HMUTE);
	usleep_range(4000, 4500);
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
			    AW88194_SYSCTRL_AMPPD, AW88194_SYSCTRL_AMPPD);
	usleep_range(1000, 1200);
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
			    AW88194_SYSCTRL_PWDN, AW88194_SYSCTRL_PWDN);
	aw->powered = false;
}

static int aw88194_mute_stream(struct snd_soc_dai *dai, int mute, int direction)
{
	struct aw88194_priv *aw = snd_soc_component_get_drvdata(dai->component);
	int ret = 0;

	if (direction != SNDRV_PCM_STREAM_PLAYBACK)
		return 0;

	mutex_lock(&aw->lock);
	if (mute)
		aw88194_stop(aw);
	else
		ret = aw88194_start(aw);
	mutex_unlock(&aw->lock);

	return ret;
}

static int aw88194_vol_info(struct snd_kcontrol *kcontrol,
			    struct snd_ctl_elem_info *uinfo)
{
	uinfo->type = SNDRV_CTL_ELEM_TYPE_INTEGER;
	uinfo->count = 1;
	uinfo->value.integer.min = 0;
	uinfo->value.integer.max = 100;
	return 0;
}

static int aw88194_vol_get(struct snd_kcontrol *kcontrol,
			   struct snd_ctl_elem_value *ucontrol)
{
	struct snd_soc_component *comp = snd_kcontrol_chip(kcontrol);
	struct aw88194_priv *aw = snd_soc_component_get_drvdata(comp);

	ucontrol->value.integer.value[0] = aw->vol_step;
	return 0;
}

static int aw88194_vol_put(struct snd_kcontrol *kcontrol,
			   struct snd_ctl_elem_value *ucontrol)
{
	struct snd_soc_component *comp = snd_kcontrol_chip(kcontrol);
	struct aw88194_priv *aw = snd_soc_component_get_drvdata(comp);
	long val = clamp_t(long, ucontrol->value.integer.value[0], 0, 100);

	mutex_lock(&aw->lock);
	if (aw->vol_step == val) {
		mutex_unlock(&aw->lock);
		return 0;
	}
	aw->vol_step = val;
	if (aw->powered)
		aw88194_apply_volume(aw);
	mutex_unlock(&aw->lock);
	return 1;
}

static const DECLARE_TLV_DB_SCALE(aw88194_vol_tlv, -5000, 50, 0);

static const struct snd_kcontrol_new aw88194_controls[] = {
	{
		.iface = SNDRV_CTL_ELEM_IFACE_MIXER,
		.name = "Speaker Playback Volume",
		.access = SNDRV_CTL_ELEM_ACCESS_TLV_READ |
			  SNDRV_CTL_ELEM_ACCESS_READWRITE,
		.tlv.p = aw88194_vol_tlv,
		.info = aw88194_vol_info,
		.get = aw88194_vol_get,
		.put = aw88194_vol_put,
	},
};

static const struct snd_soc_dapm_widget aw88194_dapm_widgets[] = {
	SND_SOC_DAPM_AIF_IN("AIF_RX", "Speaker Playback", 0, SND_SOC_NOPM, 0, 0),
	SND_SOC_DAPM_OUTPUT("SPK"),
};

static const struct snd_soc_dapm_route aw88194_dapm_routes[] = {
	{ "SPK", NULL, "AIF_RX" },
};

static const struct snd_soc_dai_ops aw88194_dai_ops = {
	.mute_stream = aw88194_mute_stream,
};

static struct snd_soc_dai_driver aw88194_dai[] = {
	{
		.name = "aw88194-aif",
		.playback = {
			.stream_name = "Speaker Playback",
			.channels_min = 1,
			.channels_max = 2,
			.rates = SNDRV_PCM_RATE_8000_48000,
			.formats = SNDRV_PCM_FMTBIT_S16_LE |
				   SNDRV_PCM_FMTBIT_S24_LE |
				   SNDRV_PCM_FMTBIT_S32_LE,
		},
		.ops = &aw88194_dai_ops,
	},
};

static const struct snd_soc_component_driver aw88194_component_driver = {
	.controls = aw88194_controls,
	.num_controls = ARRAY_SIZE(aw88194_controls),
	.dapm_widgets = aw88194_dapm_widgets,
	.num_dapm_widgets = ARRAY_SIZE(aw88194_dapm_widgets),
	.dapm_routes = aw88194_dapm_routes,
	.num_dapm_routes = ARRAY_SIZE(aw88194_dapm_routes),
	.endianness = 1,
};

static int aw88194_i2c_probe(struct i2c_client *i2c)
{
	struct aw88194_priv *aw;
	u16 id = 0, prod = 0;
	int ret, tries;

	aw = devm_kzalloc(&i2c->dev, sizeof(*aw), GFP_KERNEL);
	if (!aw)
		return -ENOMEM;

	aw->i2c = i2c;
	aw->dev = &i2c->dev;
	aw->vol_step = 85;
	mutex_init(&aw->lock);
	i2c_set_clientdata(i2c, aw);

	aw->reset_gpio = devm_gpiod_get_optional(&i2c->dev, "reset",
						 GPIOD_OUT_HIGH);
	if (IS_ERR(aw->reset_gpio))
		return dev_err_probe(&i2c->dev, PTR_ERR(aw->reset_gpio),
				     "failed to get reset GPIO\n");

	if (aw->reset_gpio) {
		/* Active-low reset pulse: assert (low) 1 ms, deassert (high) 1 ms */
		gpiod_set_value_cansleep(aw->reset_gpio, 1);
		usleep_range(1000, 1200);
		gpiod_set_value_cansleep(aw->reset_gpio, 0);
		usleep_range(1000, 1200);
	}

	for (tries = 0; tries < 5; tries++) {
		ret = aw88194_read(aw, AW88194_REG_ID, &id);
		if (!ret && id == AW88194_CHIPID)
			break;
		usleep_range(2000, 2200);
	}
	if (ret || id != AW88194_CHIPID) {
		dev_err(&i2c->dev,
			"Unrecognized SmartPA chip ID 0x%04x (ret=%d; expected AW88194 0x%04x; possible AW883xx/variant)\n",
			id, ret, AW88194_CHIPID);
		return ret ? ret : -ENODEV;
	}
	aw->chipid = id;

	aw88194_write(aw, AW88194_REG_ID, AW88194_SW_RESET);
	usleep_range(1000, 1200);

	ret = aw88194_read(aw, AW88194_REG_PRODUCT_ID, &prod);
	if (!ret && (prod & 0x0f) == AW88194_PID_01)
		aw->pid = AW88194_PID_01;
	else
		aw->pid = AW88194_PID_03;

	/* Keep muted and powered down until playback starts */
	aw88194_update_bits(aw, AW88194_REG_PWMCTRL,
			    AW88194_PWMCTRL_HMUTE, AW88194_PWMCTRL_HMUTE);
	aw88194_update_bits(aw, AW88194_REG_SYSCTRL,
			    AW88194_SYSCTRL_AMPPD | AW88194_SYSCTRL_PWDN,
			    AW88194_SYSCTRL_AMPPD | AW88194_SYSCTRL_PWDN);

	dev_info(&i2c->dev, "Awinic AW88194 detected: chipid=0x%04x pid=0x%02x (%s)\n",
		 aw->chipid, aw->pid, aw88194_dev_name(aw));

	return devm_snd_soc_register_component(&i2c->dev,
					       &aw88194_component_driver,
					       aw88194_dai,
					       ARRAY_SIZE(aw88194_dai));
}

static void aw88194_i2c_remove(struct i2c_client *i2c)
{
	struct aw88194_priv *aw = i2c_get_clientdata(i2c);

	mutex_lock(&aw->lock);
	aw88194_stop(aw);
	mutex_unlock(&aw->lock);
	release_firmware(aw->acf_fw);
}

static const struct of_device_id aw88194_of_match[] = {
	{ .compatible = "awinic,aw88194" },
	{ .compatible = "awinic,aw88xxx_smartpa" },
	{ }
};
MODULE_DEVICE_TABLE(of, aw88194_of_match);

static const struct i2c_device_id aw88194_i2c_id[] = {
	{ "aw88194" },
	{ }
};
MODULE_DEVICE_TABLE(i2c, aw88194_i2c_id);

static struct i2c_driver aw88194_i2c_driver = {
	.driver = {
		.name = "aw88194",
		.of_match_table = aw88194_of_match,
	},
	.probe = aw88194_i2c_probe,
	.remove = aw88194_i2c_remove,
	.id_table = aw88194_i2c_id,
};
module_i2c_driver(aw88194_i2c_driver);

MODULE_AUTHOR("cat-s22 (axelwar716/cat-shit22-kernel)");
MODULE_DESCRIPTION("Awinic AW88194/AW88194A SmartPA ASoC driver");
MODULE_LICENSE("GPL");
