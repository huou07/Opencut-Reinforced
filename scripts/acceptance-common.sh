#!/usr/bin/env bash
# Shared prologue for the five acceptance-project builders.
#
# Each builder (acceptance_audio, acceptance_cinematic, acceptance_compositing,
# acceptance_code_video, acceptance_full_production) repeated the same ten lines:
# resolve the repository root, locate the debug `or`, pick a scratch directory,
# find FFmpeg, parse `--keep` and refuse to run without a built CLI. Five copies
# drifted in small ways — one created the work directory before checking the
# binary, another after — so the rules live here once.
#
# Source it, do not execute it:
#
#   source "$(dirname "${BASH_SOURCE[0]}")/acceptance-common.sh"
#   require_ffmpeg          # only in the builders that shell out to FFmpeg
#
# It defines: root, or, work, ffmpeg, keep, and exits 1 when the debug CLI is
# missing, because every builder needs it.

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
or="${OR_ACCEPTANCE_OR:-$root/target/debug/or}"
work="${OR_ACCEPTANCE_DIR:-$(mktemp -d)}"
ffmpeg="${FFMPEG:-$(command -v ffmpeg || true)}"
keep=0
for argument in "$@"; do
  # shellcheck disable=SC2034  # keep is read by the builder that sources this file
  [[ "$argument" == "--keep" ]] && keep=1
done

if [[ ! -x "$or" ]]; then
  echo "FAIL: build the CLI first (cargo build -p or_cli)" >&2
  exit 1
fi
mkdir -p "$work"

# A builder that measures a decoded file needs a real FFmpeg; one that only
# drives the CLI does not, so this is opt-in rather than part of the prologue.
require_ffmpeg() {
  if [[ -z "$ffmpeg" ]]; then
    echo "FAIL: no ffmpeg on PATH; set FFMPEG=/path/to/ffmpeg" >&2
    exit 1
  fi
}
