#!/bin/sh
udevadm control --reload-rules >/dev/null 2>&1 || :
for node in /sys/class/hidraw/hidraw*; do
  case "$(basename "$(readlink -f "$node/device")")" in
    *054C:0CE6* | *054C:0DF2*) udevadm trigger --action=change "$node" >/dev/null 2>&1 || : ;;
  esac
done
exit 0
