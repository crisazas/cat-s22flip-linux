// SPDX-License-Identifier: GPL-2.0-only
/*
 * DRM MIPI-DBI SPI driver for the Cat S22 Flip 1.44" 128x128 outer cover
 * display (Sitronix ST7735S/ST7789V2 compatible controller on blsp2_spi2).
 *
 * Init sequence, offsets (col +2, row +3), and reset timings extracted from
 * the stock Cat S22 Flip device tree (qcom,mdss_spi_st7789v2_qvga_cmd).
 * Modeled after drivers/gpu/drm/sitronix/st7735r.c.
 */

#include <linux/delay.h>
#include <linux/gpio/consumer.h>
#include <linux/module.h>
#include <linux/property.h>
#include <linux/regulator/consumer.h>
#include <linux/spi/spi.h>
#include <video/mipi_display.h>

#include <drm/clients/drm_client_setup.h>
#include <drm/drm_atomic_helper.h>
#include <drm/drm_drv.h>
#include <drm/drm_fbdev_dma.h>
#include <drm/drm_gem_atomic_helper.h>
#include <drm/drm_gem_dma_helper.h>
#include <drm/drm_managed.h>
#include <drm/drm_mipi_dbi.h>
#include <drm/drm_print.h>

struct s22_cover_priv {
	struct mipi_dbi_dev dbidev;	/* Must be first */
	struct regulator *vdd;
	struct regulator *vddio;
};

static const struct drm_display_mode s22_cover_mode = {
	DRM_SIMPLE_MODE(128, 128, 26, 26),
};

static void s22_cover_pipe_enable(struct drm_simple_display_pipe *pipe,
				  struct drm_crtc_state *crtc_state,
				  struct drm_plane_state *plane_state)
{
	struct mipi_dbi_dev *dbidev = drm_to_mipi_dbi_dev(pipe->crtc.dev);
	struct s22_cover_priv *priv =
		container_of(dbidev, struct s22_cover_priv, dbidev);
	struct mipi_dbi *dbi = &dbidev->dbi;
	int ret, idx;

	if (!drm_dev_enter(pipe->crtc.dev, &idx))
		return;

	if (priv->vddio) {
		ret = regulator_enable(priv->vddio);
		if (ret)
			goto out_exit;
	}
	if (priv->vdd) {
		ret = regulator_enable(priv->vdd);
		if (ret)
			goto out_disable_vddio;
	}

	/* Stock reset sequence: high 10 ms, low 20 ms, high 120 ms */
	if (dbi->reset) {
		gpiod_set_value_cansleep(dbi->reset, 0);
		msleep(10);
		gpiod_set_value_cansleep(dbi->reset, 1);
		msleep(20);
		gpiod_set_value_cansleep(dbi->reset, 0);
		msleep(120);
	}

	/* Exact stock qcom,mdss-spi-on-command sequence */
	mipi_dbi_command(dbi, MIPI_DCS_SOFT_RESET);
	msleep(50);
	mipi_dbi_command(dbi, MIPI_DCS_EXIT_SLEEP_MODE);
	msleep(198);

	mipi_dbi_command(dbi, MIPI_DCS_SET_COLUMN_ADDRESS, 0x00, 0x02, 0x00, 0x81);
	mipi_dbi_command(dbi, MIPI_DCS_SET_PAGE_ADDRESS, 0x00, 0x03, 0x00, 0x82);
	mipi_dbi_command(dbi, 0xb1, 0x05, 0x3a, 0x3a);
	mipi_dbi_command(dbi, 0xb2, 0x05, 0x3a, 0x3a);
	mipi_dbi_command(dbi, 0xb3, 0x05, 0x3a, 0x3a, 0x05, 0x3a, 0x3a);
	mipi_dbi_command(dbi, 0xb4, 0x03);
	mipi_dbi_command(dbi, 0xc0, 0x62, 0x02, 0x04);
	mipi_dbi_command(dbi, 0xc1, 0xc0);
	mipi_dbi_command(dbi, 0xc2, 0x0d, 0x00);
	mipi_dbi_command(dbi, 0xc3, 0x8d, 0x6a);
	mipi_dbi_command(dbi, 0xc4, 0x8d, 0xee);
	mipi_dbi_command(dbi, 0xc5, 0x12);
	mipi_dbi_command(dbi, 0xe0, 0x03, 0x1b, 0x12, 0x11, 0x3f, 0x3a, 0x32,
			 0x34, 0x2f, 0x2b, 0x30, 0x3a, 0x00, 0x01, 0x02, 0x05);
	mipi_dbi_command(dbi, 0xe1, 0x03, 0x1b, 0x12, 0x11, 0x32, 0x2f, 0x2a,
			 0x2f, 0x2e, 0x2c, 0x35, 0x3f, 0x00, 0x00, 0x01, 0x05);
	mipi_dbi_command(dbi, 0xfc, 0x8c);
	mipi_dbi_command(dbi, MIPI_DCS_SET_ADDRESS_MODE, 0xcc);
	mipi_dbi_command(dbi, MIPI_DCS_SET_PIXEL_FORMAT,
			 MIPI_DCS_PIXEL_FMT_16BIT);
	mipi_dbi_command(dbi, MIPI_DCS_SET_DISPLAY_ON);
	msleep(50);

	mipi_dbi_enable_flush(dbidev, crtc_state, plane_state);
	drm_dev_exit(idx);
	return;

out_disable_vddio:
	if (priv->vddio)
		regulator_disable(priv->vddio);
out_exit:
	drm_dev_exit(idx);
}

static void s22_cover_pipe_disable(struct drm_simple_display_pipe *pipe)
{
	struct mipi_dbi_dev *dbidev = drm_to_mipi_dbi_dev(pipe->crtc.dev);
	struct s22_cover_priv *priv =
		container_of(dbidev, struct s22_cover_priv, dbidev);
	struct mipi_dbi *dbi = &dbidev->dbi;
	int idx;

	if (!drm_dev_enter(pipe->crtc.dev, &idx))
		return;

	mipi_dbi_command(dbi, MIPI_DCS_SET_DISPLAY_OFF);
	msleep(32);
	mipi_dbi_command(dbi, MIPI_DCS_ENTER_SLEEP_MODE);
	msleep(32);

	if (priv->vdd)
		regulator_disable(priv->vdd);
	if (priv->vddio)
		regulator_disable(priv->vddio);

	drm_dev_exit(idx);
}

static const struct drm_simple_display_pipe_funcs s22_cover_pipe_funcs = {
	.mode_valid = mipi_dbi_pipe_mode_valid,
	.enable = s22_cover_pipe_enable,
	.disable = s22_cover_pipe_disable,
	.update = mipi_dbi_pipe_update,
	.begin_fb_access = mipi_dbi_pipe_begin_fb_access,
	.end_fb_access = mipi_dbi_pipe_end_fb_access,
	.reset_plane = mipi_dbi_pipe_reset_plane,
	.duplicate_plane_state = mipi_dbi_pipe_duplicate_plane_state,
	.destroy_plane_state = mipi_dbi_pipe_destroy_plane_state,
};

DEFINE_DRM_GEM_DMA_FOPS(s22_cover_fops);

static const struct drm_driver s22_cover_driver = {
	.driver_features	= DRIVER_GEM | DRIVER_MODESET | DRIVER_ATOMIC,
	.fops			= &s22_cover_fops,
	DRM_GEM_DMA_DRIVER_OPS_VMAP,
	DRM_FBDEV_DMA_DRIVER_OPS,
	.debugfs_init		= mipi_dbi_debugfs_init,
	.name			= "cat-s22flip-cover",
	.desc			= "Cat S22 Flip 128x128 SPI Cover Display",
	.major			= 1,
	.minor			= 0,
};

static int s22_cover_probe(struct spi_device *spi)
{
	struct device *dev = &spi->dev;
	struct s22_cover_priv *priv;
	struct mipi_dbi_dev *dbidev;
	struct mipi_dbi *dbi;
	struct drm_device *drm;
	struct gpio_desc *dc;
	u32 rotation = 0;
	int ret;

	priv = devm_drm_dev_alloc(dev, &s22_cover_driver,
				  struct s22_cover_priv, dbidev.drm);
	if (IS_ERR(priv))
		return PTR_ERR(priv);

	dbidev = &priv->dbidev;
	dbi = &dbidev->dbi;
	drm = &dbidev->drm;

	priv->vdd = devm_regulator_get_optional(dev, "vdd");
	if (IS_ERR(priv->vdd)) {
		if (PTR_ERR(priv->vdd) == -ENODEV)
			priv->vdd = NULL;
		else
			return dev_err_probe(dev, PTR_ERR(priv->vdd),
					     "failed to get vdd supply\n");
	}

	priv->vddio = devm_regulator_get_optional(dev, "vddio");
	if (IS_ERR(priv->vddio)) {
		if (PTR_ERR(priv->vddio) == -ENODEV)
			priv->vddio = NULL;
		else
			return dev_err_probe(dev, PTR_ERR(priv->vddio),
					     "failed to get vddio supply\n");
	}

	dbi->reset = devm_gpiod_get(dev, "reset", GPIOD_OUT_HIGH);
	if (IS_ERR(dbi->reset))
		return dev_err_probe(dev, PTR_ERR(dbi->reset),
				     "failed to get reset GPIO\n");

	dc = devm_gpiod_get(dev, "dc", GPIOD_OUT_LOW);
	if (IS_ERR(dc))
		return dev_err_probe(dev, PTR_ERR(dc),
				     "failed to get dc GPIO\n");

	device_property_read_u32(dev, "rotation", &rotation);

	ret = mipi_dbi_spi_init(spi, dbi, dc);
	if (ret)
		return ret;

	dbi->read_commands = NULL;
	dbidev->left_offset = 2;
	dbidev->top_offset = 3;

	ret = mipi_dbi_dev_init(dbidev, &s22_cover_pipe_funcs,
				&s22_cover_mode, rotation);
	if (ret)
		return ret;

	drm_mode_config_reset(drm);

	ret = drm_dev_register(drm, 0);
	if (ret)
		return ret;

	spi_set_drvdata(spi, drm);
	drm_client_setup(drm, NULL);

	dev_info(dev, "Cat S22 Flip 128x128 SPI cover display registered\n");
	return 0;
}

static void s22_cover_remove(struct spi_device *spi)
{
	struct drm_device *drm = spi_get_drvdata(spi);

	drm_dev_unplug(drm);
	drm_atomic_helper_shutdown(drm);
}

static void s22_cover_shutdown(struct spi_device *spi)
{
	drm_atomic_helper_shutdown(spi_get_drvdata(spi));
}

static const struct of_device_id s22_cover_of_match[] = {
	{ .compatible = "cat,s22flip-cover-display" },
	{ }
};
MODULE_DEVICE_TABLE(of, s22_cover_of_match);

static const struct spi_device_id s22_cover_id[] = {
	{ "s22flip-cover-display" },
	{ }
};
MODULE_DEVICE_TABLE(spi, s22_cover_id);

static struct spi_driver s22_cover_spi_driver = {
	.driver = {
		.name = "cat-s22flip-cover",
		.of_match_table = s22_cover_of_match,
	},
	.id_table = s22_cover_id,
	.probe = s22_cover_probe,
	.remove = s22_cover_remove,
	.shutdown = s22_cover_shutdown,
};
module_spi_driver(s22_cover_spi_driver);

MODULE_DESCRIPTION("Cat S22 Flip 128x128 SPI cover display DRM driver");
MODULE_LICENSE("GPL");
