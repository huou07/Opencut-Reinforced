#!/usr/bin/env bash
# Fresh-machine .deb install and runtime smoke for the Linux release CI lane.
# Runs inside a disposable debian:trixie-slim container with the repository and
# downloaded release assets mounted at /work. It installs NO compiler or
# toolchain: only the package under test plus headless GUI/Vulkan runtime deps.
set -euo pipefail

work="${1:-/work}"
fixture="${2:-$work/fixtures/ci-smoke-1s}"
download="${3:-$work/download}"
out="${4:-$work/out-ci-deb}"
project="$fixture/ci-smoke-1s.orproj"
export DEBIAN_FRONTEND=noninteractive
mkdir -p "$out" /work/.ci-shared
export HOME="${HOME:-/root}"
export XDG_RUNTIME_DIR="/tmp/xdg-runtime-$$"
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

apt-get update
deps_log="$out/apt-deps.log"
apt-get install -y --no-install-recommends \
  ca-certificates curl python3 xvfb xauth mesa-vulkan-drivers libvulkan1 \
  desktop-file-utils 2>&1 | tee "$deps_log"
echo "apt runtime deps download: $(grep -h 'Need to get' "$deps_log" | tail -1 || true)"

deb="$(find "$download" -maxdepth 1 -name '*.deb' -print -quit)"
test -s "$deb"
deb_log="$out/apt-deb.log"
apt-get install -y --no-install-recommends "$deb" 2>&1 | tee "$deb_log"
echo "apt package+depends download: $(grep -h 'Need to get' "$deb_log" | tail -1 || true)"
dpkg-query -W -f='installed: ${Package} ${Version} ${Status}\n' opencut-reinforced

# Package payload: icons, desktop file, metainfo, CLI and media runtime.
files="$(dpkg-query -L opencut-reinforced)"
for entry in \
  /opt/opencut-reinforced/or_app \
  /opt/opencut-reinforced/or \
  /opt/opencut-reinforced/ffmpeg \
  /opt/opencut-reinforced/ffprobe \
  /opt/opencut-reinforced/data/web/index.html \
  /opt/opencut-reinforced/data/web/main.dart.js \
  /usr/share/applications/io.github.huou07.or_app.desktop \
  /usr/share/metainfo/io.github.huou07.or_app.metainfo.xml \
  /usr/share/icons/hicolor/256x256/apps/io.github.huou07.or_app.png \
  /usr/share/doc/opencut-reinforced/copyright \
  /usr/share/doc/opencut-reinforced/SOURCE.txt; do
  grep -Fx "$entry" <<<"$files"
done
desktop-file-validate /usr/share/applications/io.github.huou07.or_app.desktop
appstreamcli validate --no-net /usr/share/metainfo/io.github.huou07.or_app.metainfo.xml 2>/dev/null || true

# Shared libraries resolve cleanly through the package's own RUNPATH.
for binary in /opt/opencut-reinforced/or_app /opt/opencut-reinforced/or \
              /opt/opencut-reinforced/ffmpeg /opt/opencut-reinforced/ffprobe \
              /opt/opencut-reinforced/lib/libor_app_bridge.so; do
  echo "ldd $binary"
  if ldd "$binary" | grep -F 'not found'; then
    echo "missing shared library for $binary" >&2
    exit 1
  fi
done
or=/opt/opencut-reinforced/or
ffmpeg=/opt/opencut-reinforced/ffmpeg
ffprobe=/opt/opencut-reinforced/ffprobe
"$or" version
"$or" health --json | python3 -c 'import json,sys; assert json.load(sys.stdin)["status"]=="ok"'

# Fixture validation (100% synthetic, portable project_file media).
"$or" project validate --file "$project" --json > "$out/validate.json"
python3 - "$out/validate.json" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))["project_validate"]
assert report["ok"], report
assert report["errors"] == [] and report["missing_media"] == [], report
assert report["duration"] == {"numerator": 1, "denominator": 1}, report["duration"]
assert (report["canvas_width"], report["canvas_height"]) == (640, 360), report
PY
"$or" timeline overview --project "$project" --json > "$out/overview.json"
python3 - "$out/overview.json" <<'PY'
import json, sys
overview = json.load(open(sys.argv[1]))["timeline_overview"]
assert overview["duration"] == {"numerator": 1, "denominator": 1}, overview["duration"]
assert overview["frame_rate"] == {"numerator": 30, "denominator": 1}, overview["frame_rate"]
kinds = [track["kind"] for track in overview["tracks"]]
assert kinds.count("video") == 5 and kinds.count("audio") == 3, kinds
assert "text" in kinds and "caption" in kinds, kinds
clips = [clip for track in overview["tracks"] for clip in track["clips"]]
assert len(clips) >= 11, len(clips)
print("fixture: 1s/30fps/640x360, tracks", kinds, "clips", len(clips))
PY

# Software/no-GPU export path: start the session host with hardware encode
# disabled and verify the frozen MachineProfile chooses libx264.
descriptor="$out/session.json"
rm -f "$descriptor"
env OR_DISABLE_HW_ENCODE=1 LIBGL_ALWAYS_SOFTWARE=1 \
  "$or" session serve --file "$project" --descriptor "$descriptor" \
  > "$out/session.log" 2>&1 &
session_pid=$!
cleanup() {
  if kill -0 "$session_pid" 2>/dev/null; then
    "$or" session shutdown --attach "$descriptor" --discard-unsaved --json >/dev/null 2>&1 || kill "$session_pid" 2>/dev/null || true
    wait "$session_pid" 2>/dev/null || true
  fi
}
trap cleanup EXIT
for _ in $(seq 1 120); do
  [[ -s "$descriptor" ]] && break
  sleep 0.25
done
test -s "$descriptor"

export_dest="$out/ci-smoke.mp4"
"$or" export start --attach "$descriptor" --destination "$export_dest" \
  --profile mp4 --quality quality --json > "$out/export-mp4.json"
python3 - "$out/export-mp4.json" <<'PY'
import json, sys
answer = json.load(open(sys.argv[1]))
job = answer["job"]
assert job["state"] == "succeeded", job
assert job["progress"]["completed"] == 30, job["progress"]
detail = job.get("detail") or ""
assert "libx264" in detail, f"expected software libx264 lane, got: {detail}"
print("MP4 export:", detail)
PY
test -s "$export_dest"
test -s "$export_dest.delivery.json"
test -s "$export_dest.snapshot.json"
"$ffprobe" -v error -count_frames -select_streams v:0 \
  -show_entries stream=codec_name,pix_fmt,width,height,nb_read_frames,color_space,color_range \
  -show_entries format=duration -of json "$export_dest" > "$out/mp4-probe.json"
"$ffprobe" -v error -select_streams a:0 \
  -show_entries stream=codec_name,channels,sample_rate -of json "$export_dest" > "$out/mp4-audio-probe.json"
python3 - "$out/mp4-probe.json" "$out/mp4-audio-probe.json" <<'PY'
import json, sys
video = json.load(open(sys.argv[1]))
stream = video["streams"][0]
assert stream["codec_name"] == "h264", stream
assert stream["pix_fmt"] == "yuv420p", stream
assert (stream["width"], stream["height"]) == (640, 360), stream
assert int(stream["nb_read_frames"]) == 30, stream
assert stream["color_space"] == "bt709" and stream["color_range"] == "tv", stream
duration = float(video["format"]["duration"])
assert abs(duration - 1.0) <= 0.05, duration
audio = json.load(open(sys.argv[2]))["streams"][0]
assert audio["codec_name"] == "aac" and audio["channels"] == 2, audio
print(f"MP4 verified: 30 frames, {duration:.3f}s, h264/yuv420p/bt709/tv + AAC stereo")
PY
"$ffmpeg" -hide_banner -loglevel error -y -i "$export_dest" -vn -c:a pcm_s16le "$out/mp4-audio.wav"
python3 - "$out/mp4-audio.wav" <<'PY'
import math, sys, wave
with wave.open(sys.argv[1], "rb") as wav:
    frames = wav.readframes(wav.getnframes())
    width = wav.getsampwidth()
assert width == 2 and frames, (width, len(frames))
samples = [int.from_bytes(frames[i:i+2], "little", signed=True) for i in range(0, len(frames), 2)]
peak = max(abs(s) for s in samples) / 32768.0
rms = math.sqrt(sum(s * s for s in samples) / len(samples)) / 32768.0
mean_db = 20 * math.log10(max(rms, 1e-9))
max_db = 20 * math.log10(max(peak, 1e-9))
assert max_db > -40.0 and mean_db > -60.0, (max_db, mean_db)
print(f"MP4 audio above silence: mean={mean_db:.1f} dB max={max_db:.1f} dB")
PY

wav="$out/ci-smoke.wav"
"$or" export start --attach "$descriptor" --destination "$wav" --profile wav --json > "$out/export-wav.json"
python3 - "$wav" <<'PY'
import math, sys, wave
with wave.open(sys.argv[1], "rb") as wav:
    frames = wav.readframes(wav.getnframes())
samples = [int.from_bytes(frames[i:i+2], "little", signed=True) for i in range(0, len(frames), 2)]
peak = max(abs(s) for s in samples) / 32768.0
rms = math.sqrt(sum(s * s for s in samples) / len(samples)) / 32768.0
assert peak > 0.01 and rms > 0.001, (peak, rms)
print(f"WAV mix above silence: rms={20 * math.log10(rms):.1f} dB peak={20 * math.log10(peak):.1f} dB")
PY

seq="$out/frames.png"
"$or" export start --attach "$descriptor" --destination "$seq" --profile png --json > "$out/export-png.json"
seq_count="$(find "$out/frames.png" -maxdepth 1 -name 'frame_*.png' | wc -l)"
test "$seq_count" -eq 30
echo "PNG sequence: $seq_count frames"
cleanup
trap - EXIT

# Headless app + Web surface: health, machine profile, export capability, clean
# Web boot (the host runs the browser probe while this script waits).
app_log="$out/app.log"
env DISPLAY=:99 OR_OPEN_PROJECT="$project" OR_RECOVERY=discard \
  LIBGL_ALWAYS_SOFTWARE=1 GDK_BACKEND=x11 OR_WEB_BIND=127.0.0.1 \
  xvfb-run -a -s '-screen 0 1440x900x24' \
  /opt/opencut-reinforced/or_app > "$app_log" 2>&1 &
app_pid=$!
app_cleanup() {
  kill "$app_pid" 2>/dev/null || true
  wait "$app_pid" 2>/dev/null || true
}
trap app_cleanup EXIT
for _ in $(seq 1 120); do
  if curl -sf --max-time 2 http://127.0.0.1:8737/api/health > "$out/health.json"; then
    break
  fi
  if ! kill -0 "$app_pid" 2>/dev/null; then
    cat "$app_log" >&2
    echo "installed app exited before serving /api/health" >&2
    exit 1
  fi
  sleep 0.5
done
grep -F '"status":"ok"' "$out/health.json"
curl -sf http://127.0.0.1:8737/api/machine/profile > "$out/machine.json"
curl -sf http://127.0.0.1:8737/api/export/capabilities > "$out/capabilities.json"
curl -sf http://127.0.0.1:8737/ > "$out/index.html"
grep -F 'main.dart.js' "$out/index.html" >/dev/null || grep -F 'flutter_bootstrap.js' "$out/index.html" >/dev/null
python3 - "$out/machine.json" "$out/capabilities.json" <<'PY'
import json, sys
profile = json.load(open(sys.argv[1]))
assert profile["adapter_id"] == "deb-x86", profile["adapter_id"]
assert profile["render_adapter"], profile
assert isinstance(profile["encoders"], list) and profile["encoders"], profile
assert profile.get("display_server") in ("x11", "xwayland"), profile
h264 = [e for e in profile["encoders"] if e["codec"] == "h264" and e["bit_depth"] == 8]
assert h264 and h264[0]["encoder"] == "libx264", h264
cap = json.load(open(sys.argv[2]))
for key in ("h264_encoder", "mp4_available", "h264_hardware", "h264_10bit_hardware"):
    assert key in cap, key
assert cap["mp4_available"], cap
print("headless machine profile:", profile["render_adapter"], "h264=", h264[0]["encoder"],
      "display=", profile["display_server"], "dri=", profile["dri_accessible"])
PY
# Tell the host runner the Web UI is up; it runs the Chrome boot probe.
rm -f "$work/.ci-web-probe-done"
: > "$work/.ci-web-ready"
for _ in $(seq 1 120); do
  [[ -f "$work/.ci-web-probe-done" ]] && break
  sleep 0.5
done
test -f "$work/.ci-web-probe-done"
if grep -Eiq 'could not start its Rust bridge|error while loading shared libraries' "$app_log"; then
  cat "$app_log" >&2
  exit 1
fi
echo "headless Web surface and browser boot smoke passed"
app_cleanup
trap - EXIT
rm -f "$work/.ci-web-ready" "$work/.ci-web-probe-done"

# Clean removal/purge must succeed.
apt-get purge -y opencut-reinforced > "$out/purge.log" 2>&1
test ! -e /opt/opencut-reinforced/or_app
if dpkg-query -W -f='${Status}' opencut-reinforced >/dev/null 2>&1; then
  echo 'package remains registered after purge' >&2
  exit 1
fi
echo "clean apt purge passed"
