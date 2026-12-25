// A version 4 UUID, in the spelling the core's ids parse.
//
// The engine's `ClipId`, `TrackId`, `MarkerId` and `SequenceId` are UUID version 4 values
// parsed by the `uuid` crate and validated as v4 (`validate_v4` in
// `crates/or_core/src/project.rs`), and several commands take a NEW id from the caller:
// `timeline.clip.split` needs `new_clip_id`, `timeline.marker.add` needs `marker_id`. The
// window generates them in Rust; a browser has no Rust, so the page needs the same thing
// spelled the same way — 16 random bytes with the version and variant bits set, formatted
// 8-4-4-4-12.
//
// Not a package: one function, one rule, and a lane that pins the bits beats a dependency
// that would have to be kept in step with the core's validation.
import 'dart:math';

/// A lowercase UUID version 4, e.g. `3f2504e0-4f89-41d3-9a0c-0305e82c3301`.
///
/// [random] is for the lane: a fixed source makes the formatting checkable.
String uuidV4([Random? random]) {
  final source = random ?? Random.secure();
  final bytes = List<int>.generate(16, (_) => source.nextInt(256));
  // Version 4 in the high nibble of time_hi_and_version …
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  // … and the RFC 4122 variant in the top two bits of clock_seq_hi_and_reserved.
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  final hex = [for (final byte in bytes) byte.toRadixString(16).padLeft(2, '0')]
      .join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-${hex.substring(12, 16)}'
      '-${hex.substring(16, 20)}-${hex.substring(20)}';
}
