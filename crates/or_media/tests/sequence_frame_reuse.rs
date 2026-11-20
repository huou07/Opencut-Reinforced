// Reusing a frame from a previous sequence, which is what makes a partial
// re-render more than an idea.

use or_media::PngSequenceExportWriter;

fn scratch(name: &str) -> std::path::PathBuf {
    let unique = format!(
        "or-sequence-reuse-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default()
    );
    std::env::temp_dir().join(unique)
}

/// A real PNG the codec will accept, so the lane exercises the decode path rather
/// than a byte copy that would pass for a file no viewer can open.
fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        pixels.extend_from_slice(&rgba);
    }
    pixels
}

#[test]
fn a_reused_frame_is_the_pixels_it_was_instead_of_a_new_render() {
    let first = scratch("first");
    let second = scratch("second");
    {
        let mut writer = PngSequenceExportWriter::create(&first, 4, 3).expect("open");
        writer
            .write_video_frame(&solid(4, 3, [12, 34, 56, 200]), 4, 3, 0)
            .expect("write");
        writer.finish().expect("publish");
    }
    let source = first.join("frame_000001.png");
    assert!(
        source.is_file(),
        "the first sequence must exist to reuse from"
    );

    let mut writer = PngSequenceExportWriter::create(&second, 4, 3).expect("open");
    writer.reuse_video_frame(&source, 0).expect("reuse");
    writer.finish().expect("publish");

    // Read the published copy back with the codec the writer uses, so the
    // assertion is about the PIXELS a consumer would see.
    let copied = std::fs::read(second.join("frame_000001.png")).expect("the reused frame");
    let decoder = png::Decoder::new(std::io::Cursor::new(copied));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).expect("decodes");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!((info.width, info.height), (4, 3));
    assert_eq!(
        &buffer[..info.buffer_size()],
        solid(4, 3, [12, 34, 56, 200]),
        "a reused frame must carry the alpha it was given, not an opaque copy"
    );
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
}

#[test]
fn a_file_that_is_not_png_is_refused_rather_than_turned_into_black() {
    let folder = scratch("broken");
    std::fs::create_dir_all(&folder).expect("scratch");
    let fake = folder.join("frame_000001.png");
    std::fs::write(&fake, b"not a png at all").expect("write");
    let destination = scratch("out");
    let mut writer = PngSequenceExportWriter::create(&destination, 2, 2).expect("open");
    let error = writer
        .reuse_video_frame(&fake, 0)
        .expect_err("a file that is not a PNG must be refused");
    assert!(
        error.to_string().contains("not a PNG"),
        "the refusal must name what is wrong with the frame: {error}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&destination);
}

#[test]
fn a_reused_frame_of_the_wrong_size_is_refused_by_the_writer_that_already_knows_its_size() {
    let first = scratch("small");
    {
        let mut writer = PngSequenceExportWriter::create(&first, 2, 2).expect("open");
        writer
            .write_video_frame(&solid(2, 2, [1, 2, 3, 255]), 2, 2, 0)
            .expect("write");
        writer.finish().expect("publish");
    }
    let source = first.join("frame_000001.png");
    let destination = scratch("bigger");
    let mut writer = PngSequenceExportWriter::create(&destination, 8, 8).expect("open");
    let error = writer
        .reuse_video_frame(&source, 0)
        .expect_err("a 2x2 frame cannot fill an 8x8 sequence");
    assert!(
        error.to_string().contains("is 2x2"),
        "the refusal must name both sizes: {error}"
    );
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&destination);
}

#[test]
fn a_sequence_reports_the_frames_it_holds_by_plan_index() {
    let folder = scratch("inspect");
    {
        let mut writer = PngSequenceExportWriter::create(&folder, 2, 2).expect("open");
        for index in 0..3 {
            writer
                .write_video_frame(&solid(2, 2, [1, 2, 3, 255]), 2, 2, index)
                .expect("write");
        }
        writer.finish().expect("publish");
    }
    let contents = or_media::inspect_sequence(&folder);
    assert_eq!(
        contents.size,
        Some((2, 2)),
        "the inspector must report the shape it read, or a reuse cannot be weighed"
    );
    // Zero-based indices, because the plan counts frames from zero while the
    // file names start at one. Getting that off by one would reuse the wrong
    // frame for every frame.
    assert_eq!(contents.present, vec![0, 1, 2]);
    assert!(contents.unreadable.is_empty());
    assert!(contents.same_shape_as((2, 2)));
    assert!(
        !contents.same_shape_as((2, 3)),
        "a folder of a different shape cannot stand in for this render"
    );
    assert!(contents.covers(3), "three frames of a three-frame render");
    assert!(
        !contents.covers(4),
        "a four-frame render is not covered by three files"
    );
    assert!(
        !contents.covers(2),
        "a folder holding MORE frames than asked for is from a longer version"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_folder_that_is_not_there_explains_itself_instead_of_looking_empty() {
    let missing = scratch("absent");
    let contents = or_media::inspect_sequence(&missing);
    assert!(contents.present.is_empty());
    assert_eq!(
        contents.unreadable.len(),
        1,
        "an absent folder and an empty one are different answers"
    );
    assert!(!contents.covers(0), "an unreadable folder covers nothing");
}

#[test]
fn a_stray_entry_is_named_rather_than_ignored() {
    let folder = scratch("stray");
    std::fs::create_dir_all(&folder).expect("scratch");
    std::fs::write(folder.join("frame_000001.png"), b"x").expect("write");
    std::fs::write(folder.join("frame_abc.png"), b"x").expect("write");
    std::fs::write(folder.join("notes.txt"), b"x").expect("write");
    let contents = or_media::inspect_sequence(&folder);
    assert_eq!(contents.present, vec![0]);
    assert_eq!(contents.unreadable, vec!["frame_abc.png".to_owned()]);
    assert!(
        !contents.covers(1),
        "a folder with an entry nobody can read covers nothing"
    );
    let _ = std::fs::remove_dir_all(&folder);
}
