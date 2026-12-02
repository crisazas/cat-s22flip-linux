/*
 * Cat S22 Flip live V4L2 MPLANE capture & high-quality MIPI RAW10 -> RGB24 ISP
 * for both cameras:
 *   - rear / still-rear:
 *       GalaxyCore GC5035 5MP
 *       - preview:    1296x972  SRGGB10P -> 486x648   RGB24 (90 deg CCW)
 *       - still-rear: 2592x1944 SRGGB10P -> 1944x2592 RGB24 (full 5MP bilinear + unsharp!)
 *   - front / still-front:
 *       GalaxyCore GC02M2 2MP
 *       - preview:     1280x720 SRGGB10P -> 360x640   RGB24 (90 deg CW + mirror)
 *       - still-front: 1280x720 SRGGB10P -> 720x1280  RGB24 (full HD bilinear + unsharp!)
 *
 * Usage:
 *   cat-s22flip-camcap <rear|front|still-rear|still-front> [video_dev] [subdev]
 */

#include <errno.h>
#include <fcntl.h>
#include <linux/videodev2.h>
#include <math.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

#define NBUFS 4
#define BLACK_LEVEL_8 16
#define BLACK_LEVEL_10 64
#define AE_STATE_FILE "/tmp/cat-s22flip-cam.ae"

static volatile sig_atomic_t g_stop = 0;

static void on_sig(int sig)
{
	(void)sig;
	g_stop = 1;
}

static int xioctl(int fd, unsigned long req, void *arg)
{
	int r;
	do {
		r = ioctl(fd, req, arg);
	} while (r == -1 && errno == EINTR);
	return r;
}

static void set_ctrl(int fd, uint32_t id, int32_t val)
{
	struct v4l2_control c = { .id = id, .value = val };
	if (fd >= 0)
		xioctl(fd, VIDIOC_S_CTRL, &c);
}

static int write_all(int fd, const uint8_t *buf, size_t len)
{
	while (len > 0) {
		ssize_t n = write(fd, buf, len);
		if (n < 0) {
			if (errno == EINTR)
				continue;
			return -1;
		}
		buf += n;
		len -= (size_t)n;
	}
	return 0;
}

static inline int clamp255(int v)
{
	if (v < 0)
		return 0;
	if (v > 255)
		return 255;
	return v;
}

static inline int clamp1023(int v)
{
	if (v < 0)
		return 0;
	if (v > 1023)
		return 1023;
	return v;
}

static void build_srgb_lut10(uint8_t lut[1024])
{
	/* True sRGB transfer + gentle photographic contrast curve */
	for (int i = 0; i < 1024; i++) {
		double v = (double)i / 1023.0;
		double s = (v <= 0.0031308) ? (12.92 * v) : (1.055 * pow(v, 1.0 / 2.4) - 0.055);
		/* Subtle S-curve for deeper blacks and punchy midtones */
		double c = s + 0.045 * sin(2.0 * 3.141592653589793 * s) * (-1.0);
		int q = (int)(c * 255.0 + 0.5);
		lut[i] = (uint8_t)clamp255(q);
	}
}

static void save_ae_state(int is_front, int exp, int again, double gr, double gb)
{
	FILE *f = fopen(AE_STATE_FILE, "w");
	if (f) {
		fprintf(f, "%d %d %d %.4f %.4f\n", is_front, exp, again, gr, gb);
		fclose(f);
	}
}

static int load_ae_state(int is_front, int *exp, int *again, double *gr, double *gb)
{
	FILE *f = fopen(AE_STATE_FILE, "r");
	if (!f)
		return 0;
	int sf = -1, se = 0, sg = 0;
	double r = 1.32, b = 1.48;
	int ok = (fscanf(f, "%d %d %d %lf %lf", &sf, &se, &sg, &r, &b) == 5 && sf == is_front);
	fclose(f);
	if (ok) {
		*exp = se;
		*again = sg;
		*gr = r;
		*gb = b;
	}
	return ok;
}

/* Unpack 10-bit MIPI RAW10 (5 bytes -> 4 pixels) into uint16_t array */
static void unpack_raw10(const uint8_t *src, uint32_t stride, int w, int h, uint16_t *dst)
{
	for (int y = 0; y < h; y++) {
		const uint8_t *p = src + (size_t)y * stride;
		uint16_t *d = dst + (size_t)y * w;
		for (int g = 0, x = 0; x < w; g += 5, x += 4) {
			uint8_t lsb = p[g + 4];
			d[x]     = ((uint16_t)p[g]     << 2) | ((lsb >> 0) & 3);
			d[x + 1] = ((uint16_t)p[g + 1] << 2) | ((lsb >> 2) & 3);
			d[x + 2] = ((uint16_t)p[g + 2] << 2) | ((lsb >> 4) & 3);
			d[x + 3] = ((uint16_t)p[g + 3] << 2) | ((lsb >> 6) & 3);
		}
	}
}

/* Mild 3x3 unsharp mask in-place on RGB24 image (enhances lens crispness without noise blowup) */
static void sharpen_rgb24(uint8_t *img, int w, int h)
{
	uint8_t *copy = malloc((size_t)w * (size_t)h * 3);
	if (!copy)
		return;
	memcpy(copy, img, (size_t)w * (size_t)h * 3);

	for (int y = 1; y < h - 1; y++) {
		for (int x = 1; x < w - 1; x++) {
			size_t idx = ((size_t)y * (size_t)w + (size_t)x) * 3;
			size_t up  = idx - (size_t)w * 3;
			size_t dn  = idx + (size_t)w * 3;
			for (int c = 0; c < 3; c++) {
				int ctr = copy[idx + c];
				int avg = (copy[up + c] + copy[dn + c] + copy[idx - 3 + c] + copy[idx + 3 + c]) >> 2;
				int diff = ctr - avg;
				/* Threshold small sensor noise (|diff| < 4) so flat areas stay clean */
				if (diff > 3 || diff < -3) {
					int v = ctr + ((diff * 110) >> 8);
					img[idx + c] = (uint8_t)clamp255(v);
				}
			}
		}
	}
	free(copy);
}

static int run_still(int is_front, const char *vdev, const char *sdev)
{
	const int src_w = is_front ? 1280 : 2592;
	const int src_h = is_front ? 720 : 1944;
	const int out_w = src_h; /* 1944 rear, 720 front */
	const int out_h = src_w; /* 2592 rear, 1280 front */

	int vfd = open(vdev, O_RDWR);
	if (vfd < 0) {
		perror("open video");
		return 1;
	}
	int sfd = open(sdev, O_RDWR);

	int exposure = is_front ? 800 : 900;
	int again = is_front ? 180 : 6;
	double gain_r = 1.32, gain_b = 1.48;
	load_ae_state(is_front, &exposure, &again, &gain_r, &gain_b);

	/* On GC5035 full 2592x1944, line time is ~1x vs binned; keep exposure safely clamped */
	int exp_max = is_front ? 1240 : 1980;
	if (exposure < 40) exposure = 40;
	if (exposure > exp_max) exposure = exp_max;
	set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
	set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);

	struct v4l2_format fmt;
	memset(&fmt, 0, sizeof(fmt));
	fmt.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	fmt.fmt.pix_mp.width = (uint32_t)src_w;
	fmt.fmt.pix_mp.height = (uint32_t)src_h;
	fmt.fmt.pix_mp.pixelformat = V4L2_PIX_FMT_SRGGB10P;
	fmt.fmt.pix_mp.field = V4L2_FIELD_NONE;
	fmt.fmt.pix_mp.num_planes = 1;
	if (xioctl(vfd, VIDIOC_S_FMT, &fmt) < 0) {
		perror("VIDIOC_S_FMT still");
		close(vfd);
		if (sfd >= 0) close(sfd);
		return 1;
	}
	uint32_t stride = fmt.fmt.pix_mp.plane_fmt[0].bytesperline;
	if (stride < (uint32_t)((src_w * 5) / 4))
		stride = (uint32_t)((src_w * 5) / 4);

	struct v4l2_requestbuffers req;
	memset(&req, 0, sizeof(req));
	req.count = 3;
	req.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	req.memory = V4L2_MEMORY_MMAP;
	if (xioctl(vfd, VIDIOC_REQBUFS, &req) < 0 || req.count < 2) {
		perror("VIDIOC_REQBUFS still");
		close(vfd);
		if (sfd >= 0) close(sfd);
		return 1;
	}

	uint8_t *maps[NBUFS] = { 0 };
	size_t lens[NBUFS] = { 0 };
	for (uint32_t i = 0; i < req.count; i++) {
		struct v4l2_buffer buf;
		struct v4l2_plane planes[1];
		memset(&buf, 0, sizeof(buf));
		memset(planes, 0, sizeof(planes));
		buf.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
		buf.memory = V4L2_MEMORY_MMAP;
		buf.index = i;
		buf.m.planes = planes;
		buf.length = 1;
		if (xioctl(vfd, VIDIOC_QUERYBUF, &buf) < 0)
			return 1;
		lens[i] = planes[0].length;
		maps[i] = mmap(NULL, lens[i], PROT_READ | PROT_WRITE, MAP_SHARED,
			       vfd, planes[0].m.mem_offset);
		if (maps[i] == MAP_FAILED)
			return 1;
		if (xioctl(vfd, VIDIOC_QBUF, &buf) < 0)
			return 1;
	}

	enum v4l2_buf_type type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	if (xioctl(vfd, VIDIOC_STREAMON, &type) < 0) {
		perror("VIDIOC_STREAMON still");
		return 1;
	}

	uint16_t *raw = malloc((size_t)src_w * (size_t)src_h * sizeof(uint16_t));
	uint8_t *out = malloc((size_t)out_w * (size_t)out_h * 3);
	if (!raw || !out)
		return 1;

	/* Discard 3 warm-up frames so sensor exposure/gain settle cleanly */
	int got_frame = 0;
	for (int f = 0; f < 4; f++) {
		struct v4l2_buffer buf;
		struct v4l2_plane planes[1];
		memset(&buf, 0, sizeof(buf));
		memset(planes, 0, sizeof(planes));
		buf.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
		buf.memory = V4L2_MEMORY_MMAP;
		buf.m.planes = planes;
		buf.length = 1;
		if (xioctl(vfd, VIDIOC_DQBUF, &buf) < 0)
			break;
		if (f == 3) {
			unpack_raw10(maps[buf.index], stride, src_w, src_h, raw);
			got_frame = 1;
		}
		xioctl(vfd, VIDIOC_QBUF, &buf);
	}

	xioctl(vfd, VIDIOC_STREAMOFF, &type);
	for (uint32_t i = 0; i < req.count; i++) {
		if (maps[i] && maps[i] != MAP_FAILED)
			munmap(maps[i], lens[i]);
	}
	if (sfd >= 0) close(sfd);
	close(vfd);

	if (!got_frame) {
		free(raw);
		free(out);
		return 1;
	}

	/* Refine Grey-World AWB directly on full-res 10-bit RAW frame */
	uint64_t sr = 0, sg = 0, sb = 0, cnt = 0;
	for (int y = 0; y < src_h - 1; y += 2) {
		const uint16_t *r0 = raw + (size_t)y * src_w;
		const uint16_t *r1 = raw + (size_t)(y + 1) * src_w;
		for (int x = 0; x < src_w - 1; x += 2) {
			int rv = (int)r0[x] - BLACK_LEVEL_10;
			int gv = (((int)r0[x + 1] + (int)r1[x]) >> 1) - BLACK_LEVEL_10;
			int bv = (int)r1[x + 1] - BLACK_LEVEL_10;
			if (rv > 16 && gv > 16 && bv > 16 && rv < 880 && gv < 880 && bv < 880) {
				sr += (uint64_t)rv;
				sg += (uint64_t)gv;
				sb += (uint64_t)bv;
				cnt++;
			}
		}
	}
	if (cnt > 8000) {
		double mr = (double)sr / (double)cnt;
		double mg = (double)sg / (double)cnt;
		double mb = (double)sb / (double)cnt;
		if (mr > 8.0 && mg > 8.0 && mb > 8.0) {
			double tr = mg / mr;
			double tb = mg / mb;
			if (tr < 0.85) tr = 0.85;
			if (tr > 2.05) tr = 2.05;
			if (tb < 0.85) tb = 0.85;
			if (tb > 2.25) tb = 2.25;
			gain_r = gain_r * 0.35 + tr * 0.65;
			gain_b = gain_b * 0.35 + tb * 0.65;
		}
	}

	uint8_t srgb_lut[1024];
	build_srgb_lut10(srgb_lut);
	const int gr_fp = (int)(gain_r * 256.0 + 0.5);
	const int gb_fp = (int)(gain_b * 256.0 + 0.5);

	/* Full-resolution bilinear RGGB Bayer demosaicing + CCM + rotation */
	for (int y = 0; y < src_h; y++) {
		int ym = (y > 0) ? y - 1 : y + 1;
		int yp = (y + 1 < src_h) ? y + 1 : y - 1;
		const uint16_t *rm = raw + (size_t)ym * src_w;
		const uint16_t *rc = raw + (size_t)y * src_w;
		const uint16_t *rp = raw + (size_t)yp * src_w;
		int ox = y;

		for (int x = 0; x < src_w; x++) {
			int xm = (x > 0) ? x - 1 : x + 1;
			int xp = (x + 1 < src_w) ? x + 1 : x - 1;
			int r, g, b;

			if ((y & 1) == 0) {
				if ((x & 1) == 0) {
					/* R pixel */
					r = rc[x];
					g = (rc[xm] + rc[xp] + rm[x] + rp[x]) >> 2;
					b = (rm[xm] + rm[xp] + rp[xm] + rp[xp]) >> 2;
				} else {
					/* Gr pixel */
					r = (rc[xm] + rc[xp]) >> 1;
					g = rc[x];
					b = (rm[x] + rp[x]) >> 1;
				}
			} else {
				if ((x & 1) == 0) {
					/* Gb pixel */
					r = (rm[x] + rp[x]) >> 1;
					g = rc[x];
					b = (rc[xm] + rc[xp]) >> 1;
				} else {
					/* B pixel */
					r = (rm[xm] + rm[xp] + rp[xm] + rp[xp]) >> 2;
					g = (rc[xm] + rc[xp] + rm[x] + rp[x]) >> 2;
					b = rc[x];
				}
			}

			r -= BLACK_LEVEL_10; if (r < 0) r = 0;
			g -= BLACK_LEVEL_10; if (g < 0) g = 0;
			b -= BLACK_LEVEL_10; if (b < 0) b = 0;

			/* Normalize full dynamic range (1023 - 64 -> 1023) + AWB */
			int rw = ((r * 273) >> 8);
			int gw = ((g * 273) >> 8);
			int bw = ((b * 273) >> 8);
			rw = (rw * gr_fp) >> 8;
			bw = (bw * gb_fp) >> 8;

			/* Photographic sRGB CCM (rich natural saturation) */
			int cr = clamp1023((330 * rw - 44 * gw - 30 * bw) >> 8);
			int cg = clamp1023((-28 * rw + 314 * gw - 30 * bw) >> 8);
			int cb = clamp1023((-16 * rw - 54 * gw + 326 * bw) >> 8);

			int oy = is_front ? x : (src_w - 1 - x);
			size_t oidx = ((size_t)oy * (size_t)out_w + (size_t)ox) * 3;
			out[oidx]     = srgb_lut[cr];
			out[oidx + 1] = srgb_lut[cg];
			out[oidx + 2] = srgb_lut[cb];
		}
	}

	sharpen_rgb24(out, out_w, out_h);
	int rc_w = write_all(STDOUT_FILENO, out, (size_t)out_w * (size_t)out_h * 3);
	free(raw);
	free(out);
	return rc_w < 0 ? 1 : 0;
}

int main(int argc, char **argv)
{
	int is_front = 0;
	int is_still = 0;
	const char *vdev = "/dev/video0";
	const char *sdev = "/dev/v4l-subdev14";

	if (argc > 1) {
		if (strcmp(argv[1], "still-rear") == 0) {
			is_still = 1;
			is_front = 0;
			sdev = "/dev/v4l-subdev14";
		} else if (strcmp(argv[1], "still-front") == 0) {
			is_still = 1;
			is_front = 1;
			sdev = "/dev/v4l-subdev15";
		} else if (strcmp(argv[1], "front") == 0) {
			is_front = 1;
			sdev = "/dev/v4l-subdev15";
		} else if (strcmp(argv[1], "rear") != 0 && argv[1][0] == '/') {
			vdev = argv[1];
			if (argc > 2) sdev = argv[2];
			goto args_done;
		}
	}
	if (argc > 2) vdev = argv[2];
	if (argc > 3) sdev = argv[3];

args_done:
	signal(SIGINT, on_sig);
	signal(SIGTERM, on_sig);
	signal(SIGPIPE, on_sig);

	if (is_still)
		return run_still(is_front, vdev, sdev);

	const int src_w = is_front ? 1280 : 1296;
	const int src_h = is_front ? 720 : 972;
	const int bin_w = src_w / 2;
	const int bin_h = src_h / 2;
	const int out_w = bin_h; /* 486 rear, 360 front */
	const int out_h = bin_w; /* 648 rear, 640 front */

	int vfd = open(vdev, O_RDWR);
	if (vfd < 0) {
		perror("open video");
		return 1;
	}
	int sfd = open(sdev, O_RDWR);

	int exposure = is_front ? 800 : 900;
	int exp_min = 32;
	int exp_max = is_front ? 1240 : 1960;
	int exp_step = is_front ? 110 : 160;
	int again = is_front ? 180 : 6;
	int gain_min = is_front ? 64 : 0;
	int gain_max = is_front ? 640 : 18;
	int gain_step = is_front ? 44 : 2;
	double gain_r = 1.32, gain_b = 1.48;
	load_ae_state(is_front, &exposure, &again, &gain_r, &gain_b);

	set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
	set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);

	struct v4l2_format fmt;
	memset(&fmt, 0, sizeof(fmt));
	fmt.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	fmt.fmt.pix_mp.width = (uint32_t)src_w;
	fmt.fmt.pix_mp.height = (uint32_t)src_h;
	fmt.fmt.pix_mp.pixelformat = V4L2_PIX_FMT_SRGGB10P;
	fmt.fmt.pix_mp.field = V4L2_FIELD_NONE;
	fmt.fmt.pix_mp.num_planes = 1;
	if (xioctl(vfd, VIDIOC_S_FMT, &fmt) < 0) {
		perror("VIDIOC_S_FMT");
		close(vfd);
		return 1;
	}
	uint32_t stride = fmt.fmt.pix_mp.plane_fmt[0].bytesperline;
	if (stride < (uint32_t)((src_w * 5) / 4))
		stride = (uint32_t)((src_w * 5) / 4);

	struct v4l2_requestbuffers req;
	memset(&req, 0, sizeof(req));
	req.count = NBUFS;
	req.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	req.memory = V4L2_MEMORY_MMAP;
	if (xioctl(vfd, VIDIOC_REQBUFS, &req) < 0 || req.count < 2) {
		perror("VIDIOC_REQBUFS");
		close(vfd);
		return 1;
	}

	uint8_t *maps[NBUFS] = { 0 };
	size_t lens[NBUFS] = { 0 };
	for (uint32_t i = 0; i < req.count; i++) {
		struct v4l2_buffer buf;
		struct v4l2_plane planes[1];
		memset(&buf, 0, sizeof(buf));
		memset(planes, 0, sizeof(planes));
		buf.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
		buf.memory = V4L2_MEMORY_MMAP;
		buf.index = i;
		buf.m.planes = planes;
		buf.length = 1;
		if (xioctl(vfd, VIDIOC_QUERYBUF, &buf) < 0)
			return 1;
		lens[i] = planes[0].length;
		maps[i] = mmap(NULL, lens[i], PROT_READ | PROT_WRITE, MAP_SHARED,
			       vfd, planes[0].m.mem_offset);
		if (maps[i] == MAP_FAILED)
			return 1;
		if (xioctl(vfd, VIDIOC_QBUF, &buf) < 0)
			return 1;
	}

	uint8_t srgb_lut[256];
	for (int i = 0; i < 256; i++) {
		double v = (double)i / 255.0;
		double s = (v <= 0.0031308) ? (12.92 * v) : (1.055 * pow(v, 1.0 / 2.4) - 0.055);
		double c = s - 0.04 * sin(2.0 * 3.141592653589793 * s);
		srgb_lut[i] = (uint8_t)clamp255((int)(c * 255.0 + 0.5));
	}

	const size_t frame_bytes = (size_t)out_w * (size_t)out_h * 3;
	uint8_t *out = malloc(frame_bytes);
	uint8_t *row0 = malloc((size_t)src_w);
	uint8_t *row1 = malloc((size_t)src_w);
	if (!out || !row0 || !row1)
		return 1;

	enum v4l2_buf_type type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	if (xioctl(vfd, VIDIOC_STREAMON, &type) < 0) {
		perror("VIDIOC_STREAMON");
		return 1;
	}

	int frame_no = 0;
	while (!g_stop) {
		struct v4l2_buffer buf;
		struct v4l2_plane planes[1];
		memset(&buf, 0, sizeof(buf));
		memset(planes, 0, sizeof(planes));
		buf.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
		buf.memory = V4L2_MEMORY_MMAP;
		buf.m.planes = planes;
		buf.length = 1;

		if (xioctl(vfd, VIDIOC_DQBUF, &buf) < 0) {
			if (errno == EAGAIN)
				continue;
			break;
		}

		const uint8_t *src = maps[buf.index];
		uint64_t sum_r = 0, sum_g = 0, sum_b = 0, awb_cnt = 0;
		uint64_t luma_sum = 0;

		const int gr_fp = (int)(gain_r * 256.0 + 0.5);
		const int gb_fp = (int)(gain_b * 256.0 + 0.5);

		for (int by = 0; by < bin_h; by++) {
			const uint8_t *p0 = src + (size_t)(by * 2) * stride;
			const uint8_t *p1 = src + (size_t)(by * 2 + 1) * stride;
			int ox = by;

			for (int g = 0, x = 0; x < src_w; g += 5, x += 4) {
				row0[x]     = p0[g];
				row0[x + 1] = p0[g + 1];
				row0[x + 2] = p0[g + 2];
				row0[x + 3] = p0[g + 3];
				row1[x]     = p1[g];
				row1[x + 1] = p1[g + 1];
				row1[x + 2] = p1[g + 2];
				row1[x + 3] = p1[g + 3];
			}

			for (int bx = 0; bx < bin_w; bx++) {
				int r0 = (int)row0[bx * 2] - BLACK_LEVEL_8;
				int g0 = (((int)row0[bx * 2 + 1] + (int)row1[bx * 2]) >> 1) - BLACK_LEVEL_8;
				int b0 = (int)row1[bx * 2 + 1] - BLACK_LEVEL_8;

				if (r0 < 0) r0 = 0;
				if (g0 < 0) g0 = 0;
				if (b0 < 0) b0 = 0;

				luma_sum += (uint64_t)g0;
				if (g0 > 6 && g0 < 215 && r0 < 215 && b0 < 215) {
					sum_r += (uint64_t)r0;
					sum_g += (uint64_t)g0;
					sum_b += (uint64_t)b0;
					awb_cnt++;
				}

				int rw = (r0 * gr_fp) >> 8;
				int gw = g0;
				int bw = (b0 * gb_fp) >> 8;

				int cr = clamp255((330 * rw - 44 * gw - 30 * bw) >> 8);
				int cg = clamp255((-28 * rw + 314 * gw - 30 * bw) >> 8);
				int cb = clamp255((-16 * rw - 54 * gw + 326 * bw) >> 8);

				int oy = is_front ? bx : (bin_w - 1 - bx);
				size_t oidx = ((size_t)oy * (size_t)out_w + (size_t)ox) * 3;
				out[oidx]     = srgb_lut[cr];
				out[oidx + 1] = srgb_lut[cg];
				out[oidx + 2] = srgb_lut[cb];
			}
		}

		xioctl(vfd, VIDIOC_QBUF, &buf);

		frame_no++;
		if ((frame_no % 3) == 0) {
			if (awb_cnt > 2000) {
				double mr = (double)sum_r / (double)awb_cnt;
				double mg = (double)sum_g / (double)awb_cnt;
				double mb = (double)sum_b / (double)awb_cnt;
				if (mr > 4.0 && mg > 4.0 && mb > 4.0) {
					double tr = mg / mr;
					double tb = mg / mb;
					if (tr < 0.85) tr = 0.85;
					if (tr > 2.05) tr = 2.05;
					if (tb < 0.85) tb = 0.85;
					if (tb > 2.25) tb = 2.25;
					gain_r = gain_r * 0.72 + tr * 0.28;
					gain_b = gain_b * 0.72 + tb * 0.28;
				}
			}

			double luma = (double)luma_sum / (double)(bin_w * bin_h);
			if (luma < 46.0) {
				if (exposure < exp_max) {
					exposure += exp_step;
					if (exposure > exp_max) exposure = exp_max;
					set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
				} else if (again < gain_max) {
					again += gain_step;
					if (again > gain_max) again = gain_max;
					set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);
				}
			} else if (luma > 108.0) {
				if (again > gain_min) {
					again -= gain_step;
					if (again < gain_min) again = gain_min;
					set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);
				} else if (exposure > exp_min) {
					exposure = (exposure * 3) / 4;
					if (exposure < exp_min) exposure = exp_min;
					set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
				}
			}
			save_ae_state(is_front, exposure, again, gain_r, gain_b);
		}

		if (write_all(STDOUT_FILENO, out, frame_bytes) < 0)
			break;
	}

	xioctl(vfd, VIDIOC_STREAMOFF, &type);
	for (uint32_t i = 0; i < req.count; i++) {
		if (maps[i] && maps[i] != MAP_FAILED)
			munmap(maps[i], lens[i]);
	}
	free(out);
	free(row0);
	free(row1);
	if (sfd >= 0) close(sfd);
	close(vfd);
	return 0;
}
