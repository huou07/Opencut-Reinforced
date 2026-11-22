import 'dart:typed_data';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

/// What to do with the bytes a renderer handed back for one catalogue entry.
///
/// The renderer lives in Rust (`or_audio::sfx` for sounds) and proves itself: it
/// returns the digest of what it produced beside the digest the catalogue records.
/// A build whose synthesised bytes no longer match its own catalogue describes a
/// file it cannot produce, so writing it anyway would put an unverifiable file in
/// a project — the one thing an "integrity check against the hash" is for.
///
/// This decision is separated from the file write so it can be checked without a
/// filesystem, a project or a Rust runtime, which is how the lanes below drive it.
class AssetBytesWrite {
  const AssetBytesWrite.write({required this.fileName, required this.bytes})
    : refusal = null;

  const AssetBytesWrite.refused(this.refusal)
    : fileName = null,
      bytes = null;

  /// The name the bytes belong under, taken from the renderer so the app, the
  /// CLI and the catalogue spell one file the same way.
  final String? fileName;

  /// The complete file, or null when nothing should be written.
  final Uint8List? bytes;

  /// Why nothing should be written, in words a person can act on.
  final String? refusal;

  bool get writes => bytes != null;
}

/// Decides whether [rendered] may be written as the file for the entry called
/// [label] and [id].
AssetBytesWrite planAssetBytesWrite({
  required String id,
  required String label,
  required rust.AssetBytesView? rendered,
}) {
  if (rendered == null) {
    return AssetBytesWrite.refused('This build does not produce "$label".');
  }
  if (rendered.id != id) {
    return AssetBytesWrite.refused(
      'The renderer answered for "${rendered.id}" instead of "$label", so '
      'nothing was written.',
    );
  }
  if (rendered.bytes.isEmpty) {
    return AssetBytesWrite.refused(
      'The renderer produced an empty file for "$label".',
    );
  }
  if (rendered.matches == false) {
    return AssetBytesWrite.refused(
      'The file this build renders is not the one the library describes, so it '
      'was not written. Reinstall the app to repair it.',
    );
  }
  return AssetBytesWrite.write(
    fileName: rendered.fileName,
    bytes: rendered.bytes,
  );
}
