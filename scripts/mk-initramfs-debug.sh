#!/bin/sh
# Build a minimal static aarch64 C /init binary (no /bin/sh dependency) that:
#   1. Mounts /dev, /proc, /sys, and /sys/kernel/config.
#   2. Prints boot status to /dev/tty0 (simpledrm) and /dev/kmsg (ramoops).
#   3. Binds the USB ACM gadget (ttyGS0, VID 0x1d6b PID 0x0104, skipping
#      dummy_udc) and serves an interactive debug prompt over /dev/ttyGS0.
# Output: out/initramfs-debug.cpio.gz
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
work="$root/out/initramfs-debug"
out="$root/out/initramfs-debug.cpio.gz"

rm -rf "$work"
mkdir -p "$work/dev" "$work/proc" "$work/sys" "$work/mnt"

cat > "$work/init.c" <<'EOF'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/reboot.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/reboot.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/utsname.h>
#include <termios.h>
#include <unistd.h>

static int kmsg_fd = -1;
static int tty0_fd = -1;

static void log_both(const char *fmt, ...)
{
	char buf[1024];
	va_list ap;
	va_start(ap, fmt);
	int n = vsnprintf(buf, sizeof(buf), fmt, ap);
	va_end(ap);
	if (n <= 0)
		return;
	if (n >= (int)sizeof(buf))
		n = sizeof(buf) - 1;
	if (tty0_fd >= 0)
		(void)write(tty0_fd, buf, n);
	if (kmsg_fd >= 0)
		(void)write(kmsg_fd, buf, n);
}

static int write_str(const char *path, const char *s)
{
	int fd = open(path, O_WRONLY | O_TRUNC);
	if (fd < 0)
		return -1;
	ssize_t r = write(fd, s, strlen(s));
	close(fd);
	return r < 0 ? -1 : 0;
}

static void list_dir_to(int outfd, const char *path)
{
	DIR *d = opendir(path);
	if (!d) {
		dprintf(outfd, "%s: %s\n", path, strerror(errno));
		return;
	}
	struct dirent *e;
	int count = 0;
	while ((e = readdir(d)) != NULL) {
		if (e->d_name[0] == '.')
			continue;
		dprintf(outfd, "  %s\n", e->d_name);
		count++;
	}
	if (!count)
		dprintf(outfd, "  (empty)\n");
	closedir(d);
}

static void dump_file_to(int outfd, const char *path, size_t max_bytes)
{
	int fd = open(path, O_RDONLY);
	if (fd < 0) {
		dprintf(outfd, "%s: %s\n", path, strerror(errno));
		return;
	}
	char buf[1024];
	size_t total = 0;
	ssize_t n;
	while ((n = read(fd, buf, sizeof(buf))) > 0) {
		if (max_bytes && total + (size_t)n > max_bytes)
			n = (ssize_t)(max_bytes - total);
		(void)write(outfd, buf, (size_t)n);
		total += (size_t)n;
		if (max_bytes && total >= max_bytes)
			break;
	}
	close(fd);
}

static int find_first_udc(char *out, size_t outsz)
{
	DIR *d = opendir("/sys/class/udc");
	if (!d)
		return -1;
	struct dirent *e;
	while ((e = readdir(d)) != NULL) {
		if (e->d_name[0] == '.')
			continue;
		if (strncmp(e->d_name, "dummy", 5) == 0)
			continue;
		snprintf(out, outsz, "%.*s", (int)outsz - 1, e->d_name);
		closedir(d);
		return 0;
	}
	closedir(d);
	return -1;
}

static int setup_usb_acm(char *udc_out, size_t udc_sz)
{
	if (mount("none", "/sys/kernel/config", "configfs", 0, NULL) < 0 && errno != EBUSY)
		log_both("init: mount configfs: %s\n", strerror(errno));

	const char *g = "/sys/kernel/config/usb_gadget/s22";
	mkdir(g, 0755);
	write_str("/sys/kernel/config/usb_gadget/s22/idVendor", "0x1d6b\n");
	write_str("/sys/kernel/config/usb_gadget/s22/idProduct", "0x0104\n");
	write_str("/sys/kernel/config/usb_gadget/s22/bcdDevice", "0x0100\n");
	write_str("/sys/kernel/config/usb_gadget/s22/bcdUSB", "0x0200\n");

	mkdir("/sys/kernel/config/usb_gadget/s22/strings/0x409", 0755);
	write_str("/sys/kernel/config/usb_gadget/s22/strings/0x409/manufacturer", "Cat\n");
	write_str("/sys/kernel/config/usb_gadget/s22/strings/0x409/product", "S22 Flip Linux\n");
	write_str("/sys/kernel/config/usb_gadget/s22/strings/0x409/serialnumber", "s22-mainline\n");

	mkdir("/sys/kernel/config/usb_gadget/s22/configs/c.1", 0755);
	mkdir("/sys/kernel/config/usb_gadget/s22/configs/c.1/strings/0x409", 0755);
	write_str("/sys/kernel/config/usb_gadget/s22/configs/c.1/strings/0x409/configuration", "ACM\n");

	mkdir("/sys/kernel/config/usb_gadget/s22/functions/acm.usb0", 0755);
	symlink("/sys/kernel/config/usb_gadget/s22/functions/acm.usb0",
		"/sys/kernel/config/usb_gadget/s22/configs/c.1/acm.usb0");

	for (int i = 0; i < 15; i++) {
		if (find_first_udc(udc_out, udc_sz) == 0)
			break;
		sleep(1);
	}
	if (!udc_out[0])
		return -1;

	char line[128];
	snprintf(line, sizeof(line), "%s\n", udc_out);
	return write_str("/sys/kernel/config/usb_gadget/s22/UDC", line);
}

static void handle_cmd(int fd, char *line)
{
	while (*line == ' ' || *line == '\t')
		line++;
	size_t len = strlen(line);
	while (len > 0 && (line[len - 1] == '\n' || line[len - 1] == '\r' || line[len - 1] == ' '))
		line[--len] = '\0';
	if (!len)
		return;

	if (!strcmp(line, "help")) {
		dprintf(fd, "commands: uname, dmesg, ls <dir>, cat <file>, reboot, bootloader\n");
	} else if (!strcmp(line, "uname")) {
		struct utsname u;
		if (uname(&u) == 0)
			dprintf(fd, "%s %s %s %s %s\n", u.sysname, u.nodename, u.release, u.version, u.machine);
	} else if (!strcmp(line, "dmesg")) {
		char *buf = malloc(131072);
		if (buf) {
			long n = syscall(SYS_syslog, 3 /* SYSLOG_ACTION_READ_ALL */, buf, 131072);
			if (n > 0)
				(void)write(fd, buf, (size_t)n);
			free(buf);
		}
	} else if (!strncmp(line, "ls", 2)) {
		const char *p = line[2] == ' ' ? line + 3 : "/";
		list_dir_to(fd, p);
	} else if (!strncmp(line, "cat ", 4)) {
		dump_file_to(fd, line + 4, 65536);
	} else if (!strcmp(line, "reboot")) {
		dprintf(fd, "rebooting...\n");
		sync();
		reboot(LINUX_REBOOT_CMD_RESTART);
	} else if (!strcmp(line, "bootloader")) {
		dprintf(fd, "rebooting to bootloader...\n");
		sync();
		syscall(SYS_reboot, LINUX_REBOOT_MAGIC1, LINUX_REBOOT_MAGIC2,
			LINUX_REBOOT_CMD_RESTART2, "bootloader");
	} else {
		dprintf(fd, "unknown: %s (type 'help')\n", line);
	}
}

int main(void)
{
	mount("devtmpfs", "/dev", "devtmpfs", 0, NULL);
	mount("proc", "/proc", "proc", 0, NULL);
	mount("sysfs", "/sys", "sysfs", 0, NULL);

	kmsg_fd = open("/dev/kmsg", O_WRONLY);
	tty0_fd = open("/dev/tty0", O_WRONLY);

	struct utsname u;
	memset(&u, 0, sizeof(u));
	uname(&u);

	log_both("\n========================================\n");
	log_both("  CAT S22 FLIP - LINUX MAINLINE ARM64\n");
	log_both("  %s %s (%s)\n", u.sysname, u.release, u.machine);
	log_both("========================================\n");

	char udc[96] = {0};
	log_both("UDCs (/sys/class/udc):\n");
	if (tty0_fd >= 0)
		list_dir_to(tty0_fd, "/sys/class/udc");
	if (kmsg_fd >= 0)
		list_dir_to(kmsg_fd, "/sys/class/udc");
	if (setup_usb_acm(udc, sizeof(udc)) == 0) {
		log_both("USB ACM active on UDC: %s\n", udc);
	} else {
		log_both("USB ACM: no real UDC available (udc='%s')\n", udc);
		mount("none", "/sys/kernel/debug", "debugfs", 0, NULL);
		log_both("Deferred devices:\n");
		if (kmsg_fd >= 0)
			dump_file_to(kmsg_fd, "/sys/kernel/debug/devices_deferred", 8192);
	}

	log_both("Block devices (/sys/class/block):\n");
	if (tty0_fd >= 0)
		list_dir_to(tty0_fd, "/sys/class/block");
	log_both("Input (/dev/input):\n");
	if (tty0_fd >= 0)
		list_dir_to(tty0_fd, "/dev/input");

	for (;;) {
		int gfd = open("/dev/ttyGS0", O_RDWR);
		if (gfd < 0) {
			sleep(2);
			continue;
		}
		struct termios tio;
		if (tcgetattr(gfd, &tio) == 0) {
			cfmakeraw(&tio);
			tio.c_oflag |= OPOST | ONLCR;
			tcsetattr(gfd, TCSANOW, &tio);
		}
		dprintf(gfd, "\nCat S22 Flip Linux (%s %s) - type 'help'\n# ", u.release, u.machine);
		char line[256];
		size_t pos = 0;
		char c;
		while (read(gfd, &c, 1) == 1) {
			if (c == '\r' || c == '\n') {
				(void)write(gfd, "\n", 1);
				line[pos] = '\0';
				handle_cmd(gfd, line);
				pos = 0;
				dprintf(gfd, "# ");
			} else if (pos + 1 < sizeof(line)) {
				line[pos++] = c;
				(void)write(gfd, &c, 1);
			}
		}
		close(gfd);
		sleep(1);
	}
	return 0;
}
EOF

aarch64-linux-gnu-gcc -static -Os -Wall -Wextra "$work/init.c" -o "$work/init"
rm -f "$work/init.c"
chmod +x "$work/init"

(cd "$work" && find . -print0 | cpio --null -ov --format=newc 2>/dev/null | gzip -9 > "$out")
ls -la "$out" "$work/init"
