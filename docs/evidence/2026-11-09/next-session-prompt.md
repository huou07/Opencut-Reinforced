# Prompt for the next session — local-perfection pass, part 2

Copy the block below into a new session verbatim.

---

## NHIỆM VỤ

Tiếp tục goal `goal-cf6a8457-045c-4f3c-afa5-3250bf56f145` (đang `paused`,
`activation: disarmed` — gọi `get_goal` rồi `update_goal action=resume` ngay khi
bắt đầu). Đây là phiên tiếp nối của cùng một nhiệm vụ, không phải mission mới,
không làm lại phần đã PASS.

Đọc trước, theo thứ tự:
1. `docs/evidence/2026-11-09/local-perfection-handover.md` — trạng thái tree,
   14 commit local, số benchmark, job đang chạy, bẫy.
2. `docs/evidence/2026-11-09/local-perfection-checkpoint.md` — thiết kế SVG,
   bảng "Platform technology layer".
3. `AGENTS.md` (routing) rồi chỉ đọc những file nó trỏ tới cho việc đang làm:
   `docs/features/external-tools.md`, `docs/reference/export-performance.md`,
   `docs/reference/hardware-profiles.md`, `docs/operations/local-lab.md`,
   `docs/operations/ui-harness.md`, `docs/reference/quality.md`,
   `docs/reference/verification.md`.

Bắt buộc dùng skills: `using-aegis` (goal/subgoal/acceptance/checkpoint),
`ui-ux-pro-max` + `or-ui-ux` (mọi thay đổi UI), `rust-best-practices` +
`rust-review` (mọi thay đổi Rust), `or-dev-loop` (build/verify trên macOS),
`or-media-render` (export/benchmark).

## MỤC TIÊU (6 item, giữ nguyên thứ tự ưu tiên)

1. **SVG native trong app** — DONE (`3131a8f5`). Không làm lại; nếu đụng vào thì
   chỉ để sửa bug có bằng chứng.
2. **Companion UI đầy đủ** — còn thiếu: **start / stop / chạy nền** cho
   companion dài hạn (cần bản ghi `CompanionProcess` phía Rust + nút trong
   `apps/or_app/lib/updates/external_tools_panel.dart`), và trạng thái "đã cài"
   phải nói được tool dùng để làm gì. Yêu cầu của chủ: một cú nhấp là cài/setup
   xong, có nút bật/tắt, chạy nền, trợ lý gọi được qua CLI, gỡ cài đặt được —
   **không ai phải đọc tài liệu hay gõ lệnh terminal**.
3. **Native technology layer** — DONE và đã ghi bằng chứng. Chỉ còn việc rà lại
   copy UI không nhắc tên engine chưa đo.
4. **Rà toàn app như người dùng thật trên macOS, Debian, Windows** — CHƯA làm ở
   vòng này. 22 journey trước thuộc revision `bd6f6f11`; các commit local đã đổi
   tools panel, motion panel, vector import, thông báo lỗi export, nên phải đi
   lại. UI/UX bất tiện = bug phải sửa. Mỗi fix phải có journey PASS + screenshot
   khi bố cục là vấn đề.
5. **Benchmark project thật `/Users/meomeo/Movies/13.orproj` trên 3 máy** — đã
   có macOS (MP4 89,9 · WebM 12,7 Quality / 14,4 Speed · FFV1 13,0 fps) và
   Debian MP4 77,3 fps. Còn: Debian WebM + FFV1 (job `/tmp/deb_proj.sh` đang
   chạy, log `/tmp/pbdeb-*.log`), và cả cột Windows. Phải chốt được kết luận có
   bằng chứng cho từng format, không chỉ ghi số.
6. **Local only** — không push, không tag, không GitHub release cho tới khi chủ
   nói kết quả local đã hoàn hảo.

## QUY TRÌNH ĐÚNG (đỡ mò lại)

**Vòng làm việc một increment:**
1. `git -C "<repo>" log --oneline -3`, `git status --short` — xác nhận HEAD local
   và tree sạch trước khi tin bất kỳ mô tả nào.
2. Viết subgoal Aegis với acceptance criteria đo được (journey nào PASS, số
   benchmark nào, test nào xanh) TRƯỚC khi sửa code.
3. Tái hiện bug **trên UI thật** bằng harness; nếu là export/benchmark thì tái
   hiện bằng chính project của chủ, không bằng fixture khác.
4. Sửa tối thiểu, đúng nguyên nhân; ghi lý do vào doc comment/commit message.
5. Chạy gate: `cargo fmt --all -- --check`, `cargo clippy -q --workspace
   --all-targets -- -D warnings`, `cargo test -q -p or_media -p or_core -p
   or_tools -p or_cli`, `flutter analyze --no-pub`, `flutter test --no-pub`,
   `bash scripts/check-repo.sh`.
6. Chứng minh bằng UI: `python3 scripts/or_ui.py --target macos --report-dir
   /tmp/or-<việc> run scripts/ui_scenarios/<kịch bản>.json` → phải thấy
   `RESULT: OR_UI=PASS`, không chỉ "test xanh".
7. Commit local, message nói nguyên nhân và hệ quả. Không push.
8. Cập nhật checkpoint + `docs/reference/export-performance.md` khi có số mới.

**Quy tắc bằng chứng:** PASS chỉ khi dùng được qua UI thật và ra kết quả đúng.
Có Rust API / CLI verb / widget không tính là PASS. Trạng thái dùng đúng 5 từ:
PASS, FAIL, BLOCKED, UNVERIFIED, DEFERRED — không có "gần xong".

**Chờ tiến trình:** không `sleep` dài cố định. Giữ PID/exit code, poll có điều
kiện dừng (grep dấu `EXIT_*`, `RESULT: OR_UI=`), timeout rõ ràng. Không chạy 2
job nặng cùng lúc vì làm sai số benchmark.

**Ba máy:**
- macOS: repo `/Users/meomeo/Documents/vibecode projects/Opencut Reinforced`;
  FFmpeg của bundle ở `~/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib`
  (export `DYLD_FALLBACK_LIBRARY_PATH`, vì macOS strip `DYLD_*` khi chạy qua
  binary được bảo vệ).
- Debian `ssh debian`, repo `~/or-mission`; harness cần
  `PATH=$HOME/.cargo/bin:$HOME/or-build/flutter/bin:$PATH` (KHÔNG phải
  `$HOME/flutter`), `LD_LIBRARY_PATH`/`FFMPEG_INSTALL_PREFIX=$HOME/or-build/ffmpeg-8.1.3-install`;
  media benchmark đã copy ở `/home/huou07/bench-media/build/`, project đã rewrite
  path ở `/home/huou07/bench-media/13-debian.orproj`.
- Windows `ssh win11` (session 0). Muốn GUI: `schtasks /Create /TN <tên> /TR
  "pwsh -NoProfile -ExecutionPolicy Bypass -File C:\Users\hp\<script>.ps1"
  /SC ONCE /ST 23:59 /IT /F` + `schtasks /Run`; PATH phải có Python312 + MSVC
  `bin\Hostx64\x64` + `.cargo\bin` + `C:\orb\flutter\bin` + msys64 clang64/usr +
  ffmpeg bin, kèm `FFMPEG_INSTALL_PREFIX`, `LIBCLANG_PATH`, `OR_PYTHON`.
  `cmd.exe` không có `tail`, `> /dev/null` lỗi — dùng `> NUL`. Không dùng `cd C:\…`
  trong nháy đơn.
- Đồng bộ giữa máy bằng bundle local: `git bundle create /tmp/x.bundle HEAD` →
  scp → `git fetch /tmp/x.bundle HEAD && git merge --ff-only FETCH_HEAD` (bundle
  từ HEAD không có ref `main`).

## BẪY ĐÃ TỐN THỜI GIAN — ĐỪNG MẮC LẠI

- Benchmark project thật in tiền tố `OR_EXPORT_PROJECT`, KHÔNG phải
  `OR_PROJECT_BENCH`; grep sai tiền tố sẽ tưởng job im lặng (đã mất 2 vòng).
  Biến môi trường mới là `OR_PROJECT_BENCH*`. Test là `#[ignore]` nên phải
  `-- --ignored --nocapture export_project_benchmark`.
- Repo build mặc định 1920×1080; muốn đo 4K phải đặt `OR_BENCH_OUT_W/H=3840/2160`
  và đọc đúng dòng stage (`_RENDER`, `_DECODE`, `_ENCODE`).
- `br#"…"#` kết thúc ở `"#` trong thuộc tính SVG — dùng `br##"…"##`.
- Tuyệt đối không regex-strip instrumentation khỏi thân hàm: đã xoá mất 2 bộ lọc
  packet và phải restore file. Sửa lại từ file sạch thay vì cắt chuỗi.
- `git checkout -- <path>` bị safety net chặn — dùng `git stash push <path>`.
- Journey fail với `Failed to foreground app; open returned 1` khi app đã cài ở
  `/Applications` đang mở; hai journey chạy song song sẽ khoá
  `XCBuildData/build.db` → chạy tuần tự.
- Harness: `expect` so khớp nhãn chính xác, `wait_label` so khớp chuỗi con;
  regex chỉ có ở `label_regex` trong `wait_label`. `enter_text` cần `value`.
  Fixture phải là chuỗi `copy:<path>`; file `.orproj` copy vào fixture sẽ được mở
  như project của kịch bản.
- Dart không được `dart format` thì `release-gate` fail dù `cargo fmt` sạch.
- `git push -f` bị chặn; nhánh `main` có ruleset đòi check `release-gate` trên
  đúng SHA → đi qua nhánh tạm + PR rồi `git push origin <sha>:refs/heads/main`.

## TIÊU CHÍ CHẤT LƯỢNG OR PHẢI ĐẠT

- **Không còn bug đã biết**: mỗi lỗi phải có nguyên nhân được chứng minh, test
  hồi quy (hoặc journey), và bằng chứng trước/sau. Thông báo lỗi phải nói được
  việc gì xảy ra, ở đâu, và người dùng làm gì tiếp — không được nói sai sự thật
  (ví dụ "máy không có encoder H.264" khi máy vừa encode được).
- **Mọi format export phải chạy thật**: MP4 H.264/AAC, WebM VP9/Opus, FFV1/PCM
  đều phải xuất được từ UI, kiểm bằng `ffprobe` (codec + số frame + duration) và
  phát lại được. Không format nào được phép "chỉ có trong benchmark".
- **Hiệu năng có số và có kết luận**: mỗi máy có baseline cho project thật; nêu
  rõ đâu là trần của encoder phần cứng/phần mềm, đâu là chi phí pipeline; tối ưu
  chỉ khi có phép đo trước/sau. Không hứa "sẽ nhanh hơn" mà không đo.
- **UI/UX:** mỗi tính năng tìm thấy được từ chỗ người dùng đang đứng, số bước hợp
  lý, có trạng thái loading/error/empty/disabled, chạy được bằng bàn phím, mục
  tiêu chạm ≥44pt/48dp, không tràn layout ở 320 px và 1440 px, nhãn nói đúng
  hành động.
- **Tính nhất quán đa nền tảng**: cùng bộ tính năng và cùng UI trên ba máy; khác
  nhau chỉ ở lớp công nghệ native (Metal/VideoToolbox · VAAPI/Vulkan/OpenGL ·
  Media Foundation/DXVA/NVENC) và điều đó phải nói đúng trong UI.
- **Trung thực trong báo cáo**: dùng PASS/FAIL/BLOCKED/UNVERIFIED/DEFERRED; nêu
  rõ phần chưa kiểm và vì sao; không gộp "chưa làm" vào "hoàn thành".

## ĐIỀU KIỆN HOÀN THÀNH (chỉ khi đủ tất cả)

- Item 2 có start/stop/chạy nền + uninstall hoạt động qua UI, có journey.
- Item 4 đã đi lại toàn app trên 3 máy, các lỗi tìm được đã sửa và có bằng chứng.
- Item 5 có bảng 3 máy × 3 format cho project thật, kèm kết luận bottleneck.
- Gate xanh trên cả ba máy tại cùng một revision.
- Checkpoint + `export-performance.md` cập nhật; goal mới được đánh dấu complete
  và chỉ release khi chủ đồng ý.
