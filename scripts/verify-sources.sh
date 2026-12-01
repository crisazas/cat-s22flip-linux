#!/bin/sh
# Comprueba que out/src/* está en el commit exacto de sources.lock y que los
# binarios de referencia tienen el sha256 esperado. Sale != 0 si algo no cuadra.
#
# Uso: scripts/verify-sources.sh   (desde la raíz del repo)
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
lock="$root/sources.lock"
fail=0

[ -f "$lock" ] || { echo "falta $lock" >&2; exit 1; }

while IFS=' ' read -r kind name value extra; do
	case "$kind" in
	'' | '#'*) continue ;;
	repo) ;;
	esac

	dir="$root/out/src/$name"
	if [ ! -d "$dir/.git" ]; then
		echo "FALTA  $name (clónalo en out/src/$name)" >&2
		fail=1
		continue
	fi

	have=$(git -C "$dir" rev-parse HEAD)
	if [ "$have" != "$value" ]; then
		echo "DISTINTO $name: $have, sources.lock pide $value" >&2
		fail=1
		continue
	fi
	echo "ok     $name $value"

	if [ -n "${extra:-}" ]; then
		set -- $extra
		file="$1"
		sum="$2"
		if ! printf '%s  %s\n' "$sum" "$dir/$file" | sha256sum -c --status -; then
			echo "SHA    $name/$file no coincide" >&2
			fail=1
		fi
	fi
done <"$lock"

[ "$fail" -eq 0 ] && echo 'fuentes verificadas'
exit "$fail"
