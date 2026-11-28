//! An image sequence is only useful if it is complete and numbered.
//!
//! Three things have to hold, and each fails differently:
//!
//! - **Every frame exists**, numbered from one without gaps, because a reader
//!   (`ffmpeg -i frame_%06d.png`) stops at the first gap and silently produces a
//!   shorter clip.
//! - **The pixels are the pixels**, alpha included, because a sequence is what a
//!   compositor or a matte pass consumes.
//! - **A failed export publishes nothing**, because a folder of frames that stops
//!   halfway looks finished to anyone who has not counted them.

use or_media::PngSequenceExportWriter;
use std::path::PathBuf;

/// A destination inside a folder of its own.
///
/// Each test gets its own parent rather than sharing one: the cancelled-export
/// lane counts staging folders beside the destination, and a shared parent would
/// make it count another test's leftovers. That is exactly what happened first —
/// the lane reported `.mismatch.or-sequence-…` alongside its own, because the
/// mutant run before it had left one behind.
fn scratch(name: &str) -> or_scratch::Scratch {
    // The guard IS the parent now, and it removes itself; the lane returns
    // `guard.join("sequence")` from it. The old version created a fixed folder under
    // `/tmp` and never removed it, so the suite left `or-png-sequence-lane` behind
    // forever.
    or_scratch::Scratch::new(name)
}

/// A frame whose every pixel is distinguishable, so a swapped or lost frame
/// cannot pass.
fn frame(frame_index: u8, width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.push(frame_index);
            pixels.push(u8::try_from(x % 256).unwrap_or(0));
            pixels.push(u8::try_from(y % 256).unwrap_or(0));
            // Alpha varies too: a sequence that dropped it would still look
            // plausible in a preview and be useless in a compositor.
            pixels.push(255 - frame_index);
        }
    }
    pixels
}

/// The sequence is complete and numbered from one without a gap.
#[test]
fn every_frame_is_written_and_numbered_from_one() {
    let home = scratch("complete");
    let destination = home.join("sequence");
    let frames = 7_u64;
    let mut writer = PngSequenceExportWriter::create(&destination, 8, 4).expect("the writer opens");
    for index in 0..frames {
        let pixels = frame(u8::try_from(index).unwrap_or(0), 8, 4);
        writer
            .write_video_frame(&pixels, 8, 4, index)
            .expect("the frame writes");
    }
    let written = writer.finish().expect("the sequence publishes");
    assert_eq!(written, frames);
    let mut names: Vec<String> = std::fs::read_dir(&destination)
        .expect("the folder exists")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
        .collect();
    names.sort();
    let expected: Vec<String> = (1..=frames)
        .map(|number| format!("frame_{number:06}.png"))
        .collect();
    assert_eq!(
        names, expected,
        "the sequence must be frame_000001.png onward"
    );
}

/// The pixels round-trip, alpha included.
#[test]
fn the_written_pixels_are_the_pixels_and_the_alpha_survives() {
    let home = scratch("pixels");
    let destination = home.join("sequence");
    let mut writer = PngSequenceExportWriter::create(&destination, 5, 3).expect("the writer opens");
    let source = frame(200, 5, 3);
    writer
        .write_video_frame(&source, 5, 3, 0)
        .expect("the frame writes");
    writer.finish().expect("the sequence publishes");

    let bytes = std::fs::read(destination.join("frame_000001.png")).expect("the frame exists");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("the PNG opens");
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).expect("the PNG decodes");
    assert_eq!(info.color_type, png::ColorType::Rgba, "alpha must survive");
    assert_eq!(info.width, 5);
    assert_eq!(info.height, 3);
    assert_eq!(&buffer[..info.buffer_size()], &source[..]);
}

/// A cancelled export leaves nothing at the destination.
///
/// Proven by dropping the writer through a scope that exits without `finish`,
/// which is what a cancelled job does.
#[test]
fn a_sequence_that_never_finishes_publishes_nothing() {
    let home = scratch("cancelled");
    let destination = home.join("sequence");
    {
        let mut writer =
            PngSequenceExportWriter::create(&destination, 4, 4).expect("the writer opens");
        writer
            .write_video_frame(&frame(1, 4, 4), 4, 4, 0)
            .expect("the frame writes");
        // No `finish`: this is a cancelled export.
    }
    assert!(
        !destination.exists(),
        "a cancelled sequence must not leave a folder that looks finished"
    );
    // The first draft of this lane stopped at the line above, and it was
    // vacuous: the destination never exists until `finish` renames the staging
    // folder into place, so the assertion held even with the cleanup deleted.
    // What a cancelled export actually leaks is the staging folder, so that is
    // what has to be counted.
    let parent = destination.parent().expect("the scratch parent exists");
    let leaked: Vec<String> = std::fs::read_dir(parent)
        .expect("the scratch parent reads")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
        .collect::<Vec<String>>()
        .into_iter()
        .filter(|name: &String| name.contains(".or-sequence-"))
        .collect();
    assert!(
        leaked.is_empty(),
        "a cancelled sequence must not leave staging frames behind: {leaked:?}"
    );
}

/// A folder that already holds a sequence is refused rather than mixed into.
#[test]
fn an_occupied_destination_is_refused() {
    let home = scratch("occupied");
    let destination = home.join("sequence");
    let mut writer = PngSequenceExportWriter::create(&destination, 4, 4).expect("the writer opens");
    writer
        .write_video_frame(&frame(1, 4, 4), 4, 4, 0)
        .expect("the frame writes");
    writer.finish().expect("the sequence publishes");
    let error = match PngSequenceExportWriter::create(&destination, 4, 4) {
        Ok(_) => panic!("a second export into a full folder must be refused"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("not empty"),
        "the refusal must say why: {error}"
    );
}

/// A frame of the wrong size is refused instead of written.
#[test]
fn a_mismatched_frame_is_refused() {
    let home = scratch("mismatch");
    let destination = home.join("sequence");
    let mut writer = PngSequenceExportWriter::create(&destination, 4, 4).expect("the writer opens");
    let error = writer
        .write_video_frame(&frame(1, 4, 3), 4, 3, 0)
        .expect_err("a 4x3 frame in a 4x4 sequence must be refused");
    assert!(
        error.to_string().contains("4x3"),
        "the refusal must name the sizes: {error}"
    );
}
