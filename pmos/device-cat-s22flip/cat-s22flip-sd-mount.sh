#!/bin/sh
# Cat S22 Flip automatic external microSD (7864900.mmc) mount/unmount helper.
# Triggered by udev (99-cat-s22flip.rules) on card insert/removal and at boot (`scan`).
# Strictly filters to controller 7864900.mmc so internal eMMC (7824900.mmc) is NEVER touched.
# Supports single-partition (/media/sdcard) and multi-partition (/media/sdcard/<LABEL|pN>)
# cards with FAT32 (vfat), exFAT (fuse-exfat), NTFS (ntfs-3g), and ext4/ext3/ext2.

set -u

SD_UID=10000
SD_GID=10000
SD_HOST="7864900.mmc"
BASE_MNT="/media/sdcard"
HOME_LINK="/home/cat/SDCard"

is_external_sd() {
	name=$(basename "$1")
	case "$name" in
		*boot*|*rpmb*) return 1 ;;
	esac
	syspath=$(readlink -f "/sys/class/block/$name" 2>/dev/null || true)
	case "$syspath" in
		*"/$SD_HOST/"*) return 0 ;;
		*) return 1 ;;
	esac
}

base_disk_of() {
	name=$(basename "$1")
	printf '%s' "$name" | sed 's/p[0-9]*$//'
}

count_parts() {
	disk="$1"
	n=0
	for p in /dev/"${disk}"p*; do
		[ -b "$p" ] && n=$((n + 1))
	done
	printf '%s' "$n"
}

sanitize_label() {
	printf '%s' "$1" | tr -cd 'A-Za-z0-9._-' | cut -c1-32
}

mount_one() {
	dev="$1"
	[ -b "$dev" ] || return 1
	is_external_sd "$dev" || return 0

	name=$(basename "$dev")
	disk=$(base_disk_of "$name")
	nparts=$(count_parts "$disk")

	# Skip raw disk node if it has partitions
	if [ "$name" = "$disk" ] && [ "$nparts" -gt 0 ]; then
		return 0
	fi
	# Already mounted?
	if grep -q "^${dev} " /proc/mounts 2>/dev/null; then
		return 0
	fi

	fstype=$(blkid -o value -s TYPE "$dev" 2>/dev/null || true)
	[ -n "$fstype" ] || return 0
	case "$fstype" in
		swap|linux_raid_member|LVM2_member|crypto_LUKS) return 0 ;;
	esac

	if [ "$nparts" -le 1 ]; then
		mnt="$BASE_MNT"
	else
		raw_lbl=$(blkid -o value -s LABEL "$dev" 2>/dev/null || true)
		lbl=$(sanitize_label "$raw_lbl")
		part_suffix="${name#${disk}}"
		[ -n "$lbl" ] || lbl="part${part_suffix#p}"
		mnt="${BASE_MNT}/${lbl}"
		if mountpoint -q "$mnt" 2>/dev/null; then
			mnt="${BASE_MNT}/${lbl}-${part_suffix}"
		fi
	fi

	mkdir -p "$BASE_MNT" "$mnt"
	chown "${SD_UID}:${SD_GID}" "$BASE_MNT" 2>/dev/null || true
	modprobe fuse >/dev/null 2>&1 || true

	case "$fstype" in
		exfat)
			mount.exfat-fuse -o "uid=${SD_UID},gid=${SD_GID},umask=0002,nonempty" "$dev" "$mnt" 2>/dev/null || \
			mount -t exfat -o "uid=${SD_UID},gid=${SD_GID},umask=0002" "$dev" "$mnt" 2>/dev/null || { rmdir "$mnt" 2>/dev/null || true; return 1; }
			;;
		vfat|msdos|fat32|fat16)
			mount -t vfat -o "uid=${SD_UID},gid=${SD_GID},umask=0002,utf8,shortname=mixed" "$dev" "$mnt" 2>/dev/null || { rmdir "$mnt" 2>/dev/null || true; return 1; }
			;;
		ntfs|ntfs3)
			mount.ntfs-3g -o "uid=${SD_UID},gid=${SD_GID},umask=0002" "$dev" "$mnt" 2>/dev/null || \
			mount -t ntfs3 -o "uid=${SD_UID},gid=${SD_GID},umask=0002" "$dev" "$mnt" 2>/dev/null || { rmdir "$mnt" 2>/dev/null || true; return 1; }
			;;
		ext4|ext3|ext2)
			mount -t "$fstype" -o rw,noatime "$dev" "$mnt" 2>/dev/null || { rmdir "$mnt" 2>/dev/null || true; return 1; }
			;;
		*)
			mount -o rw "$dev" "$mnt" 2>/dev/null || { rmdir "$mnt" 2>/dev/null || true; return 1; }
			;;
	esac

	if [ -d /home/cat ]; then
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
	if ! grep -q " ${BASE_MNT}" /proc/mounts 2>/dev/null; then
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
		for d in /dev/mmcblk[0-9]p* /dev/mmcblk[0-9]; do
			[ -b "$d" ] || continue
			is_external_sd "$d" || continue
			mount_one "$d" && found=1
		done
		if [ "$found" = "0" ] && ! grep -q " ${BASE_MNT}" /proc/mounts 2>/dev/null; then
			rm -f "$HOME_LINK" 2>/dev/null || true
		fi
		;;
	*)
		echo "Usage: $0 {add <dev>|remove <dev>|scan}" >&2
		exit 1
		;;
esac
