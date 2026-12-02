#!/bin/sh
# Switch Cat S22 Flip CPU + Adreno 308 GPU performance profile (balanced | performance).
set -eu
mode="${1:-balanced}"

case "$mode" in
	performance|perf)
		cpu_gov="performance"
		gpu_gov="performance"
		;;
	*)
		cpu_gov="schedutil"
		gpu_gov="simple_ondemand"
		;;
esac

for g in /sys/devices/system/cpu/cpufreq/policy*/scaling_governor; do
	[ -w "$g" ] && echo "$cpu_gov" > "$g" 2>/dev/null || true
done
if [ -w /sys/class/devfreq/1c00000.gpu/governor ]; then
	echo "$gpu_gov" > /sys/class/devfreq/1c00000.gpu/governor 2>/dev/null || true
fi
echo "$mode"
