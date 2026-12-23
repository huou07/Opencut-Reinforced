#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
OR="${OR:-$ROOT/target/debug/or}"
export LD_LIBRARY_PATH="$ROOT/apps/or_app/build/ui-preflight/media-runtime/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
SRC="$ROOT/showcase/crystal-expedition/sources"
SCENE="$SRC/scene.or3d"
python3 "$SRC/generate_scene.py" >/dev/null
"$OR" 3d import --file "$SCENE" --model "$SRC/imports/moon_rock_01/moon_rock_01_1k.gltf" --id rock_moon_01 --position 4.0,0,-3.2 --rotation 0,25,0 --scale 11,11,11 --author "Greg Zaal, Rico Cilliers, Jenelle van Heerden, Dario Barresi" --license "CC0-1.0" --source-url "https://polyhaven.com/a/moon_rock_01" --attribution "Moon Rock 01 — Poly Haven (CC0 1.0)" --json >/dev/null
"$OR" 3d import --file "$SCENE" --model "$SRC/imports/moon_rock_04/moon_rock_04_1k.gltf" --id rock_moon_04 --position -5.0,0,-3.6 --rotation 0,-35,0 --scale 12,12,12 --author "Greg Zaal, Rico Cilliers, Jenelle van Heerden" --license "CC0-1.0" --source-url "https://polyhaven.com/a/moon_rock_04" --attribution "Moon Rock 04 — Poly Haven (CC0 1.0)" --json >/dev/null
"$OR" 3d object-update --file "$SCENE" --id rock_moon_01 --role environment_rock --json >/dev/null
"$OR" 3d object-update --file "$SCENE" --id rock_moon_04 --role environment_rock --json >/dev/null
BRIEF="Một đoạn phim điện ảnh 3D 30 giây: trên hành tinh đỏ lúc hoàng hôn, robot thám hiểm nhỏ tiến qua thung lũng đá tới một tinh thể năng lượng cổ; nó dừng lại, đưa cánh tay chạm vào tinh thể, tinh thể thức giấc bùng sáng, các mảnh tinh thể trồi lên khi màn đêm buông xuống và ánh sáng xanh hắt lên cả thung lũng. Cần nhiều góc quay điện ảnh: establishing tilt, low tracking, close dolly, orbit, close-up, crane reveal, wide final; ánh sáng chuyển từ hoàng hôn ấm sang chạng vạng xanh; nhịp phim liền mạch."
shot() { "$OR" 3d shot-add --file "$SCENE" "$@" --json >/dev/null; }
shot --id establish --title "Red canyon at dusk" --purpose "Establish the red canyon, dormant crystal and arriving rover at golden hour" --start-ms 0 --end-ms 4500 --move tilt --subject crystal --space world --position 6.8,3.0,11.8 --target-offset -3.2,0.4,3.0 --target-height-start 0.2 --target-height-end 1.8 --fov 48 --focus crystal --sample-ms 200 --brief "$BRIEF"
shot --id rover_track --title "Rover crossing" --purpose "Low tracking beside the rover as it rolls toward the crystal" --start-ms 4500 --end-ms 10000 --move tracking --subject rover --space subject --offset -1.9,1.15,-3.1 --target-offset 0,0.62,0.55 --fov 42 --focus rover --sample-ms 150
shot --id rover_close --title "Rover stops to scan" --purpose "Push in as the rover brakes, looks up and begins to raise its arm" --start-ms 10000 --end-ms 14500 --move dolly --subject rover --space subject --offset -1.75,0.75,1.7 --offset-end -1.45,0.62,0.85 --target-offset 0,0.62,0.1 --fov 35 --focus rover --sample-ms 150
shot --id crystal_orbit --title "Dormant crystal" --purpose "Orbit the ancient crystal while the sun sets and the rover prepares to reach" --start-ms 14500 --end-ms 18000 --move orbit --subject crystal --space world --radius 4.2 --height 1.7 --angle-start 35 --angle-end 165 --target-offset 0,0.45,0 --fov 42 --focus crystal --sample-ms 150
shot --id reach_close --title "The touch" --purpose "Close on the crystal as the rover touches it and the first glow awakens" --start-ms 18000 --end-ms 21500 --move close_up --subject crystal --space world --offset 1.85,0.88,2.45 --target-offset -0.35,0.72,0.18 --fov 36 --focus crystal,rover_hand --sample-ms 150
shot --id ignite_crane --title "Crystal wakes" --purpose "The crystal blooms, shards rise and the camera cranes up to reveal the valley" --start-ms 21500 --end-ms 25000 --move crane --subject crystal --space world --offset 2.2,0.75,3.8 --offset-end 2.7,2.2,5.7 --target-offset 0,0.55,0 --fov 46 --focus crystal,rover --sample-ms 150
shot --id twilight_wide --title "Blue hour" --purpose "Wide hero frame of the glowing crystal and rover under the blue twilight sky" --start-ms 25000 --end-ms 30000 --move wide --subject crystal --space world --offset -3.9,1.9,5.6 --target-offset 0.1,0.55,0 --fov 46 --focus crystal,rover --sample-ms 200
