# Crystal Expedition — Shot Plan & Storyboard

**Brief (stored in scene.brief):** Một đoạn phim điện ảnh 3D 30 giây: trên hành tinh đỏ lúc hoàng hôn, robot thám hiểm nhỏ tiến qua thung lũng đá tới một tinh thể năng lượng cổ; nó dừng lại, đưa cánh tay chạm vào tinh thể, tinh thể thức giấc bùng sáng, các mảnh tinh thể trồi lên khi màn đêm buông xuống và ánh sáng xanh hắt lên cả thung lũng. Cần nhiều góc quay điện ảnh: establishing tilt, low tracking, close dolly, orbit, close-up, crane reveal, wide final; ánh sáng chuyển từ hoàng hôn ấm sang chạng vạng xanh; nhịp phim liền mạch.

| # | Time | Shot id | Move | Focus | Purpose |
|---|---|---|---|---|---|
| 1 | 0.0–4.5 s | `establish` | tilt (fixed canyon camera sweeping up) | crystal | Establish red canyon, dormant crystal and arriving rover at golden hour |
| 2 | 4.5–10.0 s | `rover_track` | tracking (subject space, low behind/side) | rover | Low tracking beside the rover as it rolls toward the crystal |
| 3 | 10.0–14.5 s | `rover_close` | dolly (push-in on rover side) | rover | Rover brakes, looks up and begins to raise its arm |
| 4 | 14.5–18.0 s | `crystal_orbit` | orbit (35°→165° around crystal) | crystal | Orbit the dormant crystal while the sun sets |
| 5 | 18.0–21.5 s | `reach_close` | close_up (crystal + rover arm) | crystal, rover_hand | Arm reaches and touches crystal; first glow awakens |
| 6 | 21.5–25.0 s | `ignite_crane` | crane (rise/pull back) | crystal, rover | Crystal blooms, shards rise, camera cranes up to reveal valley |
| 7 | 25.0–30.0 s | `twilight_wide` | wide (static hero frame) | crystal, rover | Blue-hour wide of glowing crystal, rover, stars |

## Blocking / animation beats
- Rover follows a cubic Bezier path from (-9.4, 10.2) to (-0.98, 0.60), arriving at 12.8 s, facing the crystal; wheels spin by arc length / 0.26 m.
- Head scans while moving, then looks up at the crystal; arm lifts at 13.2–15.5 s, reaches at 17.0–19.4 s, touches at ~19.4–20.4 s, relaxes slightly after 21.8 s.
- Crystal is dormant cyan; glow shells and ground light pool scale up from 19.6–22.6 s; six shards rise from the ground 19.8–22.4 s; crystal core rotates through 100° over the scene.
- Environment keyframes: sun elevation 23° → 16° → 10.6° → 6.2° → 2.4° → −1° → −2.1°; sun intensity 4.8 → 0.25; exposure rises 1.02 → 1.40 as twilight falls; stars scale in 19.5–24 s.

## Review iterations
- **Iteration 1** (previews/iteration1): manifest failed because it checked material on the `crystal` group instead of `crystal_core`; dolly camera entered the crystal; reach close-up was dominated by a blown-out crystal and hid the arm; final crane/wide too dark/far.
- **Iteration 2** (previews/iteration2): manifest fixed; crystal material reduced from white clip to cyan facets; night lighting brightened; camera moves widened. Remaining: arm on far side/occluded, rover stopped too far to reach crystal, rover close still too tight; review reported 2 `FOCUS_TOO_SMALL` warnings.
- **Iteration 3 / final** (previews/iteration3, copied to previews/final): arm moved to visible side and re-aimed; pedestal/stop point tightened so hand reaches crystal; dolly/reach/crane/wide reframed; `or 3d review` returned `ok:true`, 0 errors, 0 warnings; contact sheet visually inspected.
