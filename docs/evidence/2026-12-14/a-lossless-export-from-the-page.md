# A lossless export from the page

`http://127.0.0.1:8737/`, 2026-12-14 05:12.

The export sheet's rows had only ever been driven for its first entry (MP4 at
1080p). This run drove the fifth: a Playwright probe opened the sheet with
`Control+E`, found the row whose text starts with "Keep every pixel", clicked it,
found the node whose text starts with "Continue", and clicked that.

The sheet closed and the host delivered: `Demo.mkv` appeared beside the project
(29,392,459 bytes). `or media probe --file Demo.mkv` reports Matroska with an
`ffv1` video stream, 1280×720, BGRA, 30 fps, and a `pcm_s16le` audio stream,
5.000 s; `Demo.mkv.delivery.json` names `matroska_ffv1_pcm_s16le` and
`"encoder": "ffv1"`.

The probe reported no download because it waited for one the page never offers on
its own: a browser export is saved from the receipt's action. An earlier run of the
MP4 row clicked that action and received a 6,576,755-byte file. The lossless
delivery was confirmed on the host, not through the browser's download manager,
so the browser's own receipt action remains unmeasured for this row.
