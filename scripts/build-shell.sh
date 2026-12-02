#!/bin/sh
# Reproducibly cross-compile the native Rust Wayland shell (cat-s22flip-shell)
# statically for aarch64-unknown-linux-musl -> out/cat-s22flip-shell.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/out"

cd "$root/ui/cat-s22flip-shell"

if [ "${ONLINE:-0}" = "1" ]; then
	cargo build --release --target aarch64-unknown-linux-musl
else
	cargo build --release --offline --target aarch64-unknown-linux-musl
fi

cp target/aarch64-unknown-linux-musl/release/cat-s22flip-shell "$root/out/cat-s22flip-shell"
chmod 0755 "$root/out/cat-s22flip-shell"
ls -lh "$root/out/cat-s22flip-shell"
