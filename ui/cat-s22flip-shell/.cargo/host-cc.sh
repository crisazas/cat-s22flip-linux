#!/bin/sh
# Host linker wrapper for build scripts when /usr/lib/x86_64-linux-gnu/libm.so is absent
d="$(dirname "$0")/../../../out/host-link"
mkdir -p "$d"
[ -e "$d/libm.so" ] || ln -sf /usr/lib/x86_64-linux-gnu/libm.so.6 "$d/libm.so"
[ -e "$d/libc.so" ] || [ -e /usr/lib/x86_64-linux-gnu/libc.so ] || ln -sf /usr/lib/x86_64-linux-gnu/libc.so.6 "$d/libc.so"
exec cc -L"$d" "$@"
