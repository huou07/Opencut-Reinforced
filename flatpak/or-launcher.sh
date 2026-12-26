#!/bin/sh
# Expose the packaged `or` CLI through the Flatpak sandbox (`flatpak run --command=or`).
set -eu
root=/app/opencut-reinforced
export LD_LIBRARY_PATH="$root/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$root/or" "$@"
