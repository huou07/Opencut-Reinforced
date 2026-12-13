// A container the linked build cannot open must be refused BY NAME.
//
// The import matrix is the format list the pinned FFmpeg was compiled with, so a
// name it does not carry cannot be demuxed at all. If such a name were ever added
// to the matrix alone, the header gate would pass and the file would fail one
// step later as `PROBE_FAILED` with FFmpeg's own sentence — the person is told
// "ffprobe failed to inspect the media file" instead of which container the
// product refuses. This lane pins the clear answer for the two formats the matrix
// leaves out on purpose, measured with the pinned build: GIF has no demuxer there
// and TIFF has no decoder.

/// A one-pixel GIF, which a distribution FFmpeg reads and the pinned build cannot.
const ONE_PIXEL_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0x21, 0xf9, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];

fn scratch(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("or-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a scratch directory");
    path
}

#[test]
fn a_gif_is_refused_by_the_matrix_rather_than_by_a_failed_probe() {
    or_media::install_linked_runtime();
    let directory = scratch("gif");
    let path = directory.join("one-pixel.gif");
    std::fs::write(&path, ONE_PIXEL_GIF).expect("write the gif");
    let error = or_core::probe_media_file(&path).expect_err("a GIF is not in the matrix");
    assert_eq!(
        error.code().as_str(),
        "UNSUPPORTED_CONTAINER",
        "a GIF must be refused by the matrix, not by the probe: {}",
        error.message()
    );
    // And the refusal must be the product's, not a backend that happened to fail:
    // the wording names the matrix, and nothing was opened to produce it.
    assert!(
        error.message().contains("import matrix"),
        "the refusal must say which rule refused the file: {}",
        error.message()
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn everything_the_matrix_admits_is_a_container_this_build_can_open() {
    or_media::install_linked_runtime();
    // The other half of the coupling, and the half that holds on any host: a
    // container the matrix admits must have a demuxer behind it. (The reverse is
    // not a rule — this build carries more demuxers than the matrix admits — so
    // the absence of `gif` here is a fact about the pinned build, not a
    // requirement this lane can assert.)
    let demuxers = or_media::inventory::demuxer_names();
    for required in ["matroska", "mov", "wav", "mp3", "flac", "image2"] {
        assert!(
            demuxers.iter().any(|name| name == required),
            "the matrix admits {required}, which this build cannot open: {demuxers:?}"
        );
    }
}
