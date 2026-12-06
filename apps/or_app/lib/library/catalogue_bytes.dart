import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

/// A catalogue entry a file's bytes turned out to be.
class CatalogueMatch {
  const CatalogueMatch({required this.id, required this.label});

  /// The stable id a project records.
  final String id;

  /// The name a person reads, or the id when the catalogue cannot name it.
  final String label;
}

/// Whether an entry could describe a file of [fileBytes] bytes at all.
///
/// The size is the cheap half of the question and it is asked FIRST, so a relink of
/// a four-gigabyte recording never reads four gigabytes to learn that the catalogue
/// holds no file that size. An entry with no recorded digest describes no single
/// file — a template is a recipe the editor applies — so it is never a candidate,
/// whatever the size says.
bool catalogueEntryCouldDescribe({
  required String recordedSha256,
  required int recordedBytes,
  required int fileBytes,
}) => recordedSha256.isNotEmpty && recordedBytes == fileBytes;

/// Which catalogue entry a file's own bytes are, read from this build.
///
/// The licence question a relink asks is which entry the replacement bytes are,
/// and the catalogue is the only thing that can answer it: a file's name is
/// whatever a person typed, and its folder is wherever they kept a copy.
///
/// The LENGTH decides whether there is anything to ask. Every catalogue entry that
/// describes a file records its size, so a replacement whose size matches none of
/// them cannot be one, and its bytes are never read — a relink of a four-gigabyte
/// recording must not hash four gigabytes to learn that the catalogue holds no such
/// file. When a size does match, the digest decides: the rule that both recorded
/// facts must agree lives in the core
/// (`or_app_bridge::api::asset_library::catalogue_entry_for_digest`), so nothing
/// here re-states it.
///
/// Null means no entry describes these bytes, which covers three situations a
/// caller acts on identically: an ordinary recording, a re-encode that changed the
/// bytes, and a file this process could not read. A relink must not fail because a
/// hash could not be taken.
Future<CatalogueMatch?> catalogueEntryForFile(String path) async {
  try {
    final file = File(path);
    if (!await file.exists()) return null;
    final length = await file.length();
    final entries = await rust.searchAssetLibrary(
      query: rust.AssetQuery(text: '', kind: '', commercialOnly: false),
    );
    final candidates = [
      for (final entry in entries)
        if (catalogueEntryCouldDescribe(
          recordedSha256: entry.sha256,
          recordedBytes: entry.bytes.toInt(),
          fileBytes: length,
        ))
          entry,
    ];
    if (candidates.isEmpty) return null;
    final digest = (await sha256.bind(file.openRead()).first).toString();
    final id = await rust.catalogueEntryForDigest(
      sha256: digest,
      bytes: BigInt.from(length),
    );
    if (id == null) return null;
    for (final entry in candidates) {
      if (entry.id == id) {
        return CatalogueMatch(
          id: id,
          label: entry.label.isEmpty ? id : entry.label,
        );
      }
    }
    return CatalogueMatch(id: id, label: id);
  } on Object {
    // A file this process cannot read and a bridge this build cannot reach both
    // say the same thing about the bytes — nothing — and a relink must not fail
    // because of either. The command then runs as it always did.
    return null;
  }
}
