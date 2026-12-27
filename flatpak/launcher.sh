#!/bin/sh
# The Flutter bundle ships its own libraries and the FFmpeg runtime beside the
# executable. The launcher keeps the lookup inside the package so the host's
# libraries cannot be picked up by accident. Installed as both or_app and or.
set -eu
root=/app/opencut-reinforced
export LD_LIBRARY_PATH="$root/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
case "$(basename "$0")" in
  or) exec "$root/or" "$@" ;;
  *) exec "$root/or_app" "$@" ;;
esac
