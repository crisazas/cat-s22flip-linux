#!/bin/sh
# Reproducibly build TASEmulators/freej2me-plus (GPL-3.0-or-later) into
# out/freej2me_plus-lr.jar using Java 8 bytecode compatibility.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/out/src/freej2me-plus"

if [ ! -d "$src/.git" ]; then
	mkdir -p "$root/out/src"
	git clone --depth 1 https://github.com/TASEmulators/freej2me-plus.git "$src"
fi

cd "$src"
rm -rf build
mkdir -p build/classes

find src/org/objectweb/asm -name "*.java" > build/asm.list
javac --release 8 -encoding utf-8 -nowarn -d build/classes @build/asm.list

find src -name "*.java" \
	! -path "src/org/objectweb/*" \
	! -path "src/libretro/*" \
	! -path "src/win32pad/*" > build/main.list
javac --release 8 -encoding utf-8 -nowarn -cp build/classes -d build/classes @build/main.list

cp -r resources/* build/classes/
printf "Manifest-Version: 1.0\nMain-Class: org.recompile.freej2me.Libretro\nImplementation-Title: FreeJ2ME-Plus\n" > build/MANIFEST.MF
jar cfm "$root/out/freej2me_plus-lr.jar" build/MANIFEST.MF -C build/classes .
ls -lh "$root/out/freej2me_plus-lr.jar"
