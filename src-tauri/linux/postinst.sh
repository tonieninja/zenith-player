#!/bin/sh
# reguła udev działa dopiero od następnego zdarzenia, więc już podłączony pad nie dostałby uaccess
udevadm control --reload-rules >/dev/null 2>&1 || :
# zdarzenie tylko dla podłączonego DualSense, nie dla każdego urządzenia hidraw w systemie
for node in /sys/class/hidraw/hidraw*; do
  case "$(basename "$(readlink -f "$node/device")")" in
    *054C:0CE6* | *054C:0DF2*) udevadm trigger --action=change "$node" >/dev/null 2>&1 || : ;;
  esac
done
exit 0
