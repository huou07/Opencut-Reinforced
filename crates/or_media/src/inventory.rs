//! What the FFmpeg this process links can read and write.
//!
//! The product used to answer "what can OR export" by spawning an `ffmpeg` and
//! reading its `-muxers`/`-encoders` tables. That answer describes whichever
//! program the host happened to have, while an export runs through the libraries
//! linked into this process — two different builds, and on a host with a
//! distribution FFmpeg they disagree. Here the tables come from `avformat` and
//! `avcodec` directly, so the report and the writer cannot drift.
//!
//! The lists are the runtime's own names, unsorted and unfiltered: sorting and
//! the product's own classification live in `or_core`, which is where the
//! question "which of these can the export dialog offer" belongs.

use ffmpeg::ffi;
use ffmpeg_the_third as ffmpeg;
use std::ffi::CStr;

/// Every container this build carries a writer for.
pub fn muxer_names() -> Vec<String> {
    let mut names = Vec::new();
    // SAFETY: `opaque` is a null pointer that ffmpeg fills in on the first call
    // and advances on each subsequent one; the loop stops when the runtime
    // returns null, and every returned format is a static descriptor whose
    // `name` lives for the process's lifetime.
    unsafe {
        let _ = ffmpeg::init();
        let mut opaque: *mut core::ffi::c_void = std::ptr::null_mut();
        loop {
            let muxer = ffi::av_muxer_iterate(&mut opaque);
            if muxer.is_null() {
                break;
            }
            let name = (*muxer).name;
            if name.is_null() {
                continue;
            }
            if let Ok(text) = CStr::from_ptr(name).to_str() {
                names.push(text.to_owned());
            }
        }
    }
    names
}

/// Every encoder this build carries, video and audio alike.
pub fn encoder_names() -> Vec<String> {
    let mut names = Vec::new();
    // SAFETY: as above — a null seed that the runtime advances, and static codec
    // descriptors whose names outlive the loop.
    unsafe {
        let _ = ffmpeg::init();
        let mut opaque: *mut core::ffi::c_void = std::ptr::null_mut();
        loop {
            let codec = ffi::av_codec_iterate(&mut opaque);
            if codec.is_null() {
                break;
            }
            if ffi::av_codec_is_encoder(codec) == 0 {
                continue;
            }
            let name = (*codec).name;
            if name.is_null() {
                continue;
            }
            if let Ok(text) = CStr::from_ptr(name).to_str() {
                names.push(text.to_owned());
            }
        }
    }
    names
}

/// Every container this build can OPEN, with a demuxer's comma-separated aliases
/// split into their own names.
///
/// This is the list the import matrix has to stay inside. A matrix entry with no
/// demuxer here is not a format the product refuses with a clear code — the file
/// fails to open first, and the person is told "ffprobe failed to inspect the
/// media file" instead of which container was refused.
pub fn demuxer_names() -> Vec<String> {
    let mut names = Vec::new();
    // SAFETY: `opaque` is a null pointer that ffmpeg fills in on the first call
    // and advances on each subsequent one; the loop stops when the runtime
    // returns null, and every returned format is a static descriptor whose
    // `name` lives for the process's lifetime.
    unsafe {
        let _ = ffmpeg::init();
        let mut opaque: *mut core::ffi::c_void = std::ptr::null_mut();
        loop {
            let demuxer = ffi::av_demuxer_iterate(&mut opaque);
            if demuxer.is_null() {
                break;
            }
            let name = (*demuxer).name;
            if name.is_null() {
                continue;
            }
            if let Ok(text) = CStr::from_ptr(name).to_str() {
                names.extend(text.split(',').map(|alias| alias.trim().to_owned()));
            }
        }
    }
    names
}
