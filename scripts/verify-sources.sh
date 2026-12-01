#!/bin/sh
# Verify that out/src/* matches the exact commits pinned in sources.lock and
# that reference binaries match their expected sha256 hashes.
#
# Usage: scripts/verify-sources.sh   (from repository root)
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
lock="$root/sources.lock"
fail=0

[ -f "$lock" ] || { echo "missing $lock" >&2; exit 1; }

while IFS=' ' read -r kind name value extra; do
	case "$kind" in
	'' | '#'*) continue ;;
	repo) ;;
	esac

	dir="$root/out/src/$name"
	if [ ! -d "$dir/.git" ]; then
		echo "MISSING  $name (clone into out/src/$name)" >&2
		fail=1
		continue
	fi

	have=$(git -C "$dir" rev-parse HEAD)
	if [ "$have" != "$value" ]; then
		echo "MISMATCH $name: have $have, sources.lock expects $value" >&2
		fail=1
		continue
	fi
	echo "ok       $name $value"

	if [ -n "${extra:-}" ]; then
		set -- $extra
		file="$1"
		sum="$2"
		if ! printf '%s  %s\n' "$sum" "$dir/$file" | sha256sum -c --status -; then
			echo "SHA      $name/$file mismatch" >&2
			fail=1
		fi
	fi
done <"$lock"

[ "$fail" -eq 0 ] && echo 'sources verified'
exit "$fail"
