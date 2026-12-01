/*
 * Cat S22 Flip live V4L2 MPLANE capture & MIPI RAW10 -> RGB24 ISP demosaicer
 * for both cameras:
 *   - rear:  GalaxyCore GC5035 5MP (1296x972 SRGGB10P -> 486x648 RGB24,
 *            rotated 90 deg CCW to match MountAngle=90 portrait orientation)
 *   - front: GalaxyCore GC02M2 2MP (1280x720 SRGGB10P -> 360x640 RGB24,
 *            rotated 90 deg CW + horizontally mirrored for selfie preview)
 *
 * Usage:
 *   cat-s22flip-camcap <rear|front> [video_dev] [subdev]
 *
 * Streams raw RGB24 frames to stdout.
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
#define BLACK_LEVEL 16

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

int main(int argc, char **argv)
{
	int is_front = 0;
	const char *vdev = "/dev/video0";
	const char *sdev = "/dev/v4l-subdev14";

	if (argc > 1 && strcmp(argv[1], "front") == 0) {
		is_front = 1;
		sdev = "/dev/v4l-subdev15";
	} else if (argc > 1 && strcmp(argv[1], "rear") != 0 && argv[1][0] == '/') {
		/* Backwards-compatible positional args: <vdev> <sdev> */
		vdev = argv[1];
		if (argc > 2)
			sdev = argv[2];
		goto args_done;
	}
	if (argc > 2)
		vdev = argv[2];
	if (argc > 3)
		sdev = argv[3];

args_done:
	signal(SIGINT, on_sig);
	signal(SIGTERM, on_sig);
	signal(SIGPIPE, on_sig);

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

	/* Exposure & analogue gain limits per sensor */
	int exposure = is_front ? 800 : 900;
	int exp_min = 40;
	int exp_max = is_front ? 1220 : 1900;
	int exp_step = is_front ? 120 : 180;
	int again = is_front ? 180 : 6;
	int gain_min = is_front ? 64 : 0;
	int gain_max = is_front ? 640 : 18;
	int gain_step = is_front ? 48 : 2;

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
		if (xioctl(vfd, VIDIOC_QUERYBUF, &buf) < 0) {
			perror("VIDIOC_QUERYBUF");
			return 1;
		}
		lens[i] = planes[0].length;
		maps[i] = mmap(NULL, lens[i], PROT_READ | PROT_WRITE, MAP_SHARED,
			       vfd, planes[0].m.mem_offset);
		if (maps[i] == MAP_FAILED) {
			perror("mmap");
			return 1;
		}
		if (xioctl(vfd, VIDIOC_QBUF, &buf) < 0) {
			perror("VIDIOC_QBUF");
			return 1;
		}
	}

	/* True sRGB transfer LUT (linear 0..255 -> sRGB 0..255, with linear toe) */
	uint8_t srgb_lut[256];
	for (int i = 0; i < 256; i++) {
		double v = (double)i / 255.0;
		double s;
		if (v <= 0.0031308)
			s = 12.92 * v;
		else
			s = 1.055 * pow(v, 1.0 / 2.4) - 0.055;
		int q = (int)(s * 255.0 + 0.5);
		srgb_lut[i] = (uint8_t)clamp255(q);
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

	/* Initial daylight AWB gains (applied AFTER black-level subtraction) */
	double gain_r = 1.32, gain_b = 1.48;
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

		/*
		 * Unpack top 8 bits of MIPI RAW10 (5 bytes -> 4 pixels) in pairs
		 * of RGGB Bayer rows, subtract black level (16) BEFORE AWB and
		 * CCM, then rotate into portrait orientation:
		 *   rear  (MountAngle=90, 90 deg CCW):      ox = by, oy = bin_w - 1 - bx
		 *   front (MountAngle=270, 90 CW + mirror): ox = by, oy = bx
		 */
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
				int r0 = (int)row0[bx * 2] - BLACK_LEVEL;
				int g0 = (((int)row0[bx * 2 + 1] + (int)row1[bx * 2]) >> 1) - BLACK_LEVEL;
				int b0 = (int)row1[bx * 2 + 1] - BLACK_LEVEL;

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

				/* Scale linear 0..(255-16) and apply AWB gains */
				int rw = (r0 * gr_fp) >> 8;
				int gw = g0;
				int bw = (b0 * gb_fp) >> 8;

				/* Mild sRGB Color Correction Matrix (fixed-point /256) */
				int cr = clamp255((320 * rw - 38 * gw - 26 * bw) >> 8);
				int cg = clamp255((-26 * rw + 308 * gw - 26 * bw) >> 8);
				int cb = clamp255((-13 * rw - 51 * gw + 320 * bw) >> 8);

				int oy = is_front ? bx : (bin_w - 1 - bx);
				size_t oidx = ((size_t)oy * (size_t)out_w + (size_t)ox) * 3;
				out[oidx]     = srgb_lut[cr];
				out[oidx + 1] = srgb_lut[cg];
				out[oidx + 2] = srgb_lut[cb];
			}
		}

		xioctl(vfd, VIDIOC_QBUF, &buf);

		/* Smooth Grey-World AWB + Auto-Exposure every 3 frames */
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
					if (tr > 2.00) tr = 2.00;
					if (tb < 0.85) tb = 0.85;
					if (tb > 2.20) tb = 2.20;
					gain_r = gain_r * 0.72 + tr * 0.28;
					gain_b = gain_b * 0.72 + tb * 0.28;
				}
			}

			double luma = (double)luma_sum / (double)(bin_w * bin_h);
			if (luma < 42.0) {
				if (exposure < exp_max) {
					exposure += exp_step;
					if (exposure > exp_max) exposure = exp_max;
					set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
				} else if (again < gain_max) {
					again += gain_step;
					if (again > gain_max) again = gain_max;
					set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);
				}
			} else if (luma > 105.0) {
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
	if (sfd >= 0)
		close(sfd);
	close(vfd);
	return 0;
}
