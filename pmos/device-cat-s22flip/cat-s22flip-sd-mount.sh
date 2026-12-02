#!/bin/sh
# Cat S22 Flip automatic microSD (mmcblk1) mount/unmount helper.
# Triggered by udev (99-cat-s22flip.rules) on card insert/removal and at boot (`scan`).
# Supports FAT32 (vfat), exFAT (fuse-exfat), NTFS (ntfs-3g), and ext4/ext3/ext2.

set -u

SD_UID=10000
SD_GID=10000
BASE_MNT="/media/sdcard"
HOME_LINK="/home/cat/SDCard"

mount_one() {
	dev="$1"
	[ -b "$dev" ] || return 1
	name=$(basename "$dev")
	# Skip raw mmcblk1 if it has partitions (mmcblk1p1 etc.)
	if [ "$name" = "mmcblk1" ] && ls /dev/mmcblk1p* >/dev/null 2>&1; then
		return 0
	fi
	# Already mounted?
	if grep -q "^${dev} " /proc/mounts 2>/dev/null; then
		return 0
	fi

	if [ "$name" = "mmcblk1p1" ] || [ "$name" = "mmcblk1" ]; then
		mnt="$BASE_MNT"
	else
		mnt="${BASE_MNT}-${name#mmcblk1}"
	fi
	mkdir -p "$mnt"

	fstype=$(blkid -o value -s TYPE "$dev" 2>/dev/null || true)
	modprobe fuse >/dev/null 2>&1 || true

	case "$fstype" in
		exfat)
			mount.exfat-fuse -o "uid=${SD_UID},gid=${SD_GID},umask=0002,nonempty" "$dev" "$mnt" 2>/dev/null || \
			mount -t exfat -o "uid=${SD_UID},gid=${SD_GID},umask=0002" "$dev" "$mnt" 2>/dev/null || return 1
			;;
		vfat|msdos|fat32|fat16)
			mount -t vfat -o "uid=${SD_UID},gid=${SD_GID},umask=0002,utf8,shortname=mixed" "$dev" "$mnt" 2>/dev/null || return 1
			;;
		ntfs|ntfs3)
			mount.ntfs-3g -o "uid=${SD_UID},gid=${SD_GID},umask=0002" "$dev" "$mnt" 2>/dev/null || \
			mount -t ntfs3 -o "uid=${SD_UID},gid=${SD_GID},umask=0002" "$dev" "$mnt" 2>/dev/null || return 1
			;;
		ext4|ext3|ext2)
			mount -t "$fstype" -o rw,noatime "$dev" "$mnt" 2>/dev/null || return 1
			;;
		*)
			mount -o rw "$dev" "$mnt" 2>/dev/null || return 1
			;;
	esac

	if [ "$mnt" = "$BASE_MNT" ] && [ -d /home/cat ]; then
		ln -sfn "$BASE_MNT" "$HOME_LINK" 2>/dev/null || true
		chown -h "${SD_UID}:${SD_GID}" "$HOME_LINK" 2>/dev/null || true
	fi
	return 0
}

unmount_one() {
	dev="$1"
	mnt=$(awk -v d="$dev" '$1 == d {print $2; exit}' /proc/mounts 2>/dev/null || true)
	if [ -n "$mnt" ]; then
		umount -l "$mnt" 2>/dev/null || true
		rmdir "$mnt" 2>/dev/null || true
	fi
	if ! grep -q " ${BASE_MNT} " /proc/mounts 2>/dev/null; then
		rm -f "$HOME_LINK" 2>/dev/null || true
		rmdir "$BASE_MNT" 2>/dev/null || true
	fi
}

case "${1:-}" in
	add)
		[ -n "${2:-}" ] && mount_one "/dev/${2#/dev/}"
		;;
	remove)
		[ -n "${2:-}" ] && unmount_one "/dev/${2#/dev/}"
		;;
	scan)
		found=0
		for d in /dev/mmcblk1p* /dev/mmcblk1; do
			[ -b "$d" ] || continue
			mount_one "$d" && found=1
		done
		if [ "$found" = "0" ] && ! grep -q " ${BASE_MNT} " /proc/mounts 2>/dev/null; then
			rm -f "$HOME_LINK" 2>/dev/null || true
		fi
		;;
	*)
		echo "Usage: $0 {add <dev>|remove <dev>|scan}" >&2
		exit 1
		;;
esac
