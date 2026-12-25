# OR — Final 3D Cinematic Showcase: 60 giây đua xe

Showcase này được sản xuất bằng chính OR: scene là **một scene3d native động** trong một project `.orproj` có thể mở lại/chỉnh sửa, không phải video bake hay primitive ghép rời.

## Bàn giao

| Thành phần | Đường dẫn |
|---|---|
| Project authoring hoàn chỉnh | `racing60.orproj` |
| Video bàn giao 60.000 s | `racing60.mp4` (1920×1080, 30 fps, 1800 frame, H.264, 68 MB, không audio) |
| Bản OR export gốc (có silent AAC padding 60.010 s container) | `racing60.or-export.mp4` |
| Scene source / generator / manifest / credits / shot plan | `sources/` |
| Storyboard + contact sheet + frame trích từ video cuối | `storyboard/` |

`racing60.mp4` được tạo bằng `or export start` (release, `libx264`, quality), sau đó **remux lossless** bỏ track AAC im lặng để container đúng 60.000000 s; video stream giữ nguyên 1800 frame / 60.000 s.

## Nội dung phim

- **Xe xanh “Blue Comet GT”** — Assistant tự dựng: thân lofted mesh, kính tối, mui/cột, fender, splitter, side skirt, cánh gió, gương, lưới, đèn trước/sau, ống xả; 4 bánh có nhóm steer/spin riêng, vành 5 spoke tối + marker cam để thấy chiều quay.
- **Xe vàng “Lampião 32”** — model CC0 tải từ Internet, giữ nguyên hình học/bộ phận/texture/màu; bản gốc `rally_coupe_lampiao_original.glb` được đóng gói trong Authoring Bundle; bản runtime thêm animation quay/đánh lái bánh vào các node `Wheel_FL/FR/RL/RR`, bỏ plane shadow giả.
- **Đường đua tự dựng** — 1705.6 m: thẳng xuất phát, cua quét, S-curve, cua tóc, thẳng về đích; asphalt, vạch làn, dashed center, gravel, barrier/rail, biển tài trợ, start/finish checkered, start/finish gantry, khán đài, podium, núi/đồi/rừng cây.
- **Ánh sáng thực** — environment keyframes đổi hướng/màu/cường độ mặt trời, ambient, sky, ground, fog, exposure từ sáng → trưa → hoàng hôn; shadow map tính lại theo hướng mới mỗi frame.
- **Animation xe/bánh** — xe bám đường theo arc-length + curvature; tăng/giảm tốc; thân nghiêng/nhún nhẹ; bánh quay đúng `quãng đường / bán kính` (blue R=0.32 m, yellow R=0.30 m); bánh trước đánh lái theo `atan(wheelbase × curvature)`.
- **Stickman khớp nối** — 17 nhóm khớp động (root, pelvis, chest, neck, head, shoulder/elbow/wrist ×2, hip/knee/ankle ×2), limb capsule nối đúng khớp. Đứng chờ → reo hò giơ tay vẫy → nhảy → chạy qua lại 56–60 s với pha bước chân tích phân theo quãng đường; giữ vẫy tay khi ăn mừng.
- **13 shot / 333 camera keyframes** trong một scene, hard cut bằng key trùng timestamp; object không teleport. Shot plan chi tiết ở `sources/shot_plan.md`.

## Hai xe cán đích cùng thời điểm

Track `finish_s = 1585.612 m`. Cả hai xe dùng cùng base speed profile từ giới hạn curvature (`v_top=42 m/s`, lateral 8.5 m/s², accel 7, brake 11) scale để chạm `finish_s` đúng **54.500 s**; chênh lệch racing ±3.2 m dùng `sin²` có đạo hàm 0 tại hai đầu nên về 0 đúng tại đích. Generator assert cả hai `progress(54.5) == finish_s` và `< finish_s` tại 54.3 s. Sau đích cả hai phanh cùng lúc (30 m/s²) và dừng ~36.8 m sau vạch.

## Kiểm chứng đã chạy

- `or 3d validate` → hợp lệ, 139+ object, ~135 mesh, ~39.7k tam giác (trước khi thêm source model ẩn).
- `or 3d manifest-validate` → `ok: true`, mọi requirement đạt (2 xe, track, finish line, gantry, stickman, wheels, environment).
- Preview thực tế các shot và trích frame từ chính MP4 cuối (xem `storyboard/final-contact-sheet.png`, `storyboard/final-frames/`).
- `ffprobe racing60.mp4`: h264, 1920×1080, 30/1 fps, 1800 frames, video/full duration 60.000000 s.
- `or project validate`: OK; canvas 1920×1080, frame rate 30/1, duration 60/1, không missing media.
- `or project bundle verify`: `integrity_ok=true`, `portable_complete=true`, `source_count=3`, `missing_dependency_count=0`, `external_media_count=0`; bundle chứa scene3d document, derived GLB và original GLB.
- Copy **chỉ file `.orproj`** sang thư mục mới rồi mở `ProjectFileSession`: tự khôi phục 2 model từ bundle ra thư mục project (regression test `copied_project_restores_bundled_model_on_open`).
- Test: `or_core` scene3d+portable 23 pass; `or_render` scene3d lib 23 pass; GPU `scene3d_gate` 1, `scene3d_models` 4, `scene3d_optimization` 2 pass; CLI `scene3d_workflow` 3, `portable` 2 pass.

## Lỗi gốc đã sửa để hoàn thành showcase

1. Scene3D chưa có keyframe transform cho object hay environment → thêm `ObjectAnimation`/`ObjectKeyframe`, `EnvironmentKeyframe`, `transform_at`, `environment_at`; thêm easing `constant`; nới validation rotation nhiều vòng cho bánh xe.
2. Renderer rebuild toàn bộ scene mỗi frame khi có object động → cache GPU riêng cho top-level tĩnh, chỉ rebuild/upload xe + stickman.
3. Shadow frustum fit toàn scene làm bóng xe kém và scene nhỏ panic `clamp(12, radius)` → fit theo camera target + sửa clamp.
4. Scene lớn bị vượt 8 MiB do serialize pretty trong `prepare_scene_for_project` và CLI preview/render-views override camera → dùng JSON compact (`to_json_compact`).
5. Project copy chỉ có `.orproj` chưa tự khôi phục model từ Authoring Bundle → restore model/dependency/texture còn thiếu khi mở project, không ghi đè file sẵn có.

## Nguồn & license xe import

- **Model**: Lampião 32 — *Rally Cars Low Poly 3D Models*
- **Tác giả**: Kayque Rotondo
- **License**: CC0-1.0 (public domain)
- **Repo**: https://github.com/kayquer/rally-cars-low-poly-3d-models
- **File gốc**: https://raw.githubusercontent.com/kayquer/rally-cars-low-poly-3d-models/main/models/rally_coupe_lampiao.glb
- **Thay đổi**: bỏ node Shadow khỏi scene roots; thêm animation quay/đánh lái bánh; giữ nguyên geometry, hierarchy, materials, texture.
- Chi tiết ở `sources/credits.json`, `car_yellow.source` trong scene và Agent Context của project.

## Mở lại / chỉnh sửa / render lại

```bash
# xem cấu trúc project
or project summary --file showcase/racing-60s/racing60.orproj --json
or project context --file showcase/racing-60s/racing60.orproj --json
or project bundle verify --file showcase/racing-60s/racing60.orproj --json

# trích source đã đóng gói
or project source extract --file showcase/racing-60s/racing60.orproj --to /tmp/racing-extract --json

# regenerate scene/derived GLB từ nguồn gốc
python3 showcase/racing-60s/sources/generate_showcase.py

# render lại (headless)
or session serve --file showcase/racing-60s/racing60.orproj --descriptor /tmp/r.json --json &
or export start --attach /tmp/r.json --destination "$PWD/showcase/racing-60s/racing60.mp4" \
  --profile mp4 --quality quality --encoder libx264 --json
```

Chỉnh sửa trực tiếp được trong scene source: `car_blue`/`car_yellow` (transform/keyframe/xe), `stickman` (từng khớp), `camera.keyframes` (từng shot/fov/cut), `environment.keyframes` (ánh sáng), material/geometry từng part; hoặc dùng panel **Scene** trong 3D workspace của app.

## Giới hạn thực tế còn lại

- Phong cách hình ảnh là low-poly stylized (đúng ngôn ngữ renderer hiện tại), không phải PBR photoreal.
- Chưa có motion blur; ở tốc độ cao, spoke bánh xe 30 fps có thể bị aliasing/strobing (đã thêm marker cam phi đối xứng để vẫn thấy chiều quay).
- Video bàn giao là phim câm (không soundtrack); bản OR export có track AAC im lặng nhưng bị bỏ khi remux để container đúng 60.000 s.
- `generate_showcase.py` là công cụ authoring phụ nằm cạnh project trong `sources/`; dữ liệu runtime/authoring thực sự (scene3d JSON với toàn bộ hierarchy/keyframe/camera/material/source, model animated, model gốc, texture, dependency) nằm trong Authoring Bundle của `.orproj`.
- Shadow map focus theo camera target để giữ bóng sắc nét ở shot gần; vật thể rất xa ngoài vùng focus có thể không đổ bóng.
- Chạy bộ stickman là xấp xỉ animation thủ công có chu kỳ bước theo quãng đường, không có IK/foot-lock vật lý.
