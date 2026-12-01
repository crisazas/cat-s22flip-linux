/*
 * Cat S22 Flip live V4L2 MPLANE capture & MIPI RAW10 -> RGB24 demosaicer
 * for the GalaxyCore GC5035 5MP rear camera (1296x972 SRGGB10P -> 486x648 RGB24
 * rotated 90 deg CW to match MountAngle=90 and the 480x640 portrait screen).
 *
 * Streams raw RGB24 frames (486 * 648 * 3 = 944784 bytes each) to stdout.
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

#define SRC_W 1296
#define SRC_H 972
#define BIN_W (SRC_W / 2) /* 648 */
#define BIN_H (SRC_H / 2) /* 486 */
#define OUT_W BIN_H       /* 486 (rotated 90 deg CW) */
#define OUT_H BIN_W       /* 648 */
#define NBUFS 4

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

int main(int argc, char **argv)
{
	const char *vdev = (argc > 1) ? argv[1] : "/dev/video0";
	const char *sdev = (argc > 2) ? argv[2] : "/dev/v4l-subdev14";

	signal(SIGINT, on_sig);
	signal(SIGTERM, on_sig);
	signal(SIGPIPE, on_sig);

	int vfd = open(vdev, O_RDWR);
	if (vfd < 0) {
		perror("open video");
		return 1;
	}
	int sfd = open(sdev, O_RDWR);

	/* Start with reasonable indoor exposure & moderate analogue gain */
	int exposure = 900;
	int again = 6;
	set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
	set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);

	struct v4l2_format fmt;
	memset(&fmt, 0, sizeof(fmt));
	fmt.type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	fmt.fmt.pix_mp.width = SRC_W;
	fmt.fmt.pix_mp.height = SRC_H;
	fmt.fmt.pix_mp.pixelformat = V4L2_PIX_FMT_SRGGB10P;
	fmt.fmt.pix_mp.field = V4L2_FIELD_NONE;
	fmt.fmt.pix_mp.num_planes = 1;
	if (xioctl(vfd, VIDIOC_S_FMT, &fmt) < 0) {
		perror("VIDIOC_S_FMT");
		close(vfd);
		return 1;
	}
	uint32_t stride = fmt.fmt.pix_mp.plane_fmt[0].bytesperline;
	if (stride < (SRC_W * 5) / 4)
		stride = (SRC_W * 5) / 4;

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

	/* Build sRGB gamma LUT (black level subtracted, 0..255 -> 0..255) */
	uint8_t gamma_lut[256];
	for (int i = 0; i < 256; i++) {
		double v = (i > 12) ? ((double)(i - 12) / (255.0 - 12.0)) : 0.0;
		double g = pow(v, 1.0 / 2.2) * 255.0;
		if (g > 255.0)
			g = 255.0;
		gamma_lut[i] = (uint8_t)(g + 0.5);
	}

	uint8_t *out = malloc((size_t)OUT_W * OUT_H * 3);
	uint8_t *row0 = malloc(SRC_W);
	uint8_t *row1 = malloc(SRC_W);
	if (!out || !row0 || !row1)
		return 1;

	enum v4l2_buf_type type = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
	if (xioctl(vfd, VIDIOC_STREAMON, &type) < 0) {
		perror("VIDIOC_STREAMON");
		return 1;
	}

	double gain_r = 1.35, gain_g = 1.0, gain_b = 1.45;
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
		uint64_t sum_r = 0, sum_g = 0, sum_b = 0;

		/*
		 * Unpack top 8 bits of MIPI RAW10 (5 bytes -> 4 pixels) in pairs
		 * of Bayer rows (R G / G B) and write 90 deg CW rotated RGB24:
		 *   (bx, by) -> out_x = (BIN_H - 1 - by), out_y = bx
		 */
		for (int by = 0; by < BIN_H; by++) {
			const uint8_t *p0 = src + (size_t)(by * 2) * stride;
			const uint8_t *p1 = src + (size_t)(by * 2 + 1) * stride;
			int ox = BIN_H - 1 - by;

			for (int g = 0, x = 0; x < SRC_W; g += 5, x += 4) {
				row0[x]     = p0[g];
				row0[x + 1] = p0[g + 1];
				row0[x + 2] = p0[g + 2];
				row0[x + 3] = p0[g + 3];
				row1[x]     = p1[g];
				row1[x + 1] = p1[g + 1];
				row1[x + 2] = p1[g + 2];
				row1[x + 3] = p1[g + 3];
			}

			for (int bx = 0; bx < BIN_W; bx++) {
				int r0 = row0[bx * 2];
				int g0 = ((int)row0[bx * 2 + 1] + (int)row1[bx * 2]) >> 1;
				int b0 = row1[bx * 2 + 1];

				sum_r += (uint64_t)r0;
				sum_g += (uint64_t)g0;
				sum_b += (uint64_t)b0;

				int r = (int)(r0 * gain_r);
				int gr = (int)(g0 * gain_g);
				int b = (int)(b0 * gain_b);
				if (r > 255) r = 255;
				if (gr > 255) gr = 255;
				if (b > 255) b = 255;

				size_t oidx = ((size_t)bx * OUT_W + (size_t)ox) * 3;
				out[oidx]     = gamma_lut[r];
				out[oidx + 1] = gamma_lut[gr];
				out[oidx + 2] = gamma_lut[b];
			}
		}

		xioctl(vfd, VIDIOC_QBUF, &buf);

		/* Smooth Grey-World AWB + simple Auto-Exposure every 3 frames */
		frame_no++;
		if ((frame_no % 3) == 0) {
			double npix = (double)(BIN_W * BIN_H);
			double mr = (double)sum_r / npix;
			double mg = (double)sum_g / npix;
			double mb = (double)sum_b / npix;

			if (mr > 8.0 && mg > 8.0 && mb > 8.0) {
				double tr = mg / mr;
				double tb = mg / mb;
				if (tr < 0.8) tr = 0.8;
				if (tr > 2.2) tr = 2.2;
				if (tb < 0.8) tb = 0.8;
				if (tb > 2.4) tb = 2.4;
				gain_r = gain_r * 0.7 + tr * 0.3;
				gain_b = gain_b * 0.7 + tb * 0.3;
			}

			double luma = mg;
			if (luma < 58.0) {
				if (exposure < 1800) {
					exposure += 180;
					if (exposure > 1900) exposure = 1900;
					set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
				} else if (again < 16) {
					again += 2;
					set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);
				}
			} else if (luma > 125.0) {
				if (again > 0) {
					again -= 2;
					if (again < 0) again = 0;
					set_ctrl(sfd, V4L2_CID_ANALOGUE_GAIN, again);
				} else if (exposure > 60) {
					exposure = (exposure * 3) / 4;
					if (exposure < 40) exposure = 40;
					set_ctrl(sfd, V4L2_CID_EXPOSURE, exposure);
				}
			}
		}

		if (write_all(STDOUT_FILENO, out, (size_t)OUT_W * OUT_H * 3) < 0)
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
