import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/library/content_credits.dart';

/// A licence row that names a path has to name one that exists.
///
/// The Guide's two font rows said `bundled at assets/fonts/inter`, which is not a
/// directory in this repository and not a directory in the shipped bundle — the
/// faces are embedded into the renderer from `crates/or_render/assets/fonts/`
/// (`crates/or_render/src/text.rs` reads them with `include_bytes!`, and the
/// bundle's `FontManifest.json` carries only the Material icons). So the one page
/// that exists to tell a person where a bundled font came from pointed at a folder
/// that does not hold it, and nothing compared the sentence to the tree.
void main() {
  final repository = Directory('../../');

  test('every font row names a folder that holds the faces it describes', () {
    expect(fontCredits, isNotEmpty);
    for (final credit in fontCredits) {
      final match = RegExp(r'bundled at (\S+?),').firstMatch(credit.source);
      expect(
        match,
        isNotNull,
        reason:
            '${credit.id} must say where the files are, and the sentence reads '
            '"${credit.source}"',
      );
      final path = match!.group(1)!;
      final directory = Directory('${repository.path}$path');
      expect(
        directory.existsSync(),
        isTrue,
        reason:
            '${credit.id} says "$path", which is not a directory in this '
            'repository',
      );
      final faces = directory
          .listSync()
          .whereType<File>()
          .where((file) => file.path.endsWith('.ttf'))
          .length;
      expect(faces, greaterThan(0), reason: '$path holds no .ttf face');
      expect(
        credit.kind,
        contains('$faces weights'),
        reason:
            '${credit.id} says "${credit.kind}" while $path holds $faces faces, '
            'so the badge counts something else',
      );
    }
  });

  test('every font row names the licence its own folder carries', () {
    for (final credit in fontCredits) {
      final match = RegExp(r'bundled at (\S+?),').firstMatch(credit.source);
      final directory = Directory('${repository.path}${match!.group(1)!}');
      final licences = directory
          .listSync()
          .whereType<File>()
          .where(
            (file) =>
                file.path.endsWith('LICENSE.txt') ||
                file.path.endsWith('OFL.txt'),
          )
          .toList();
      expect(
        licences,
        isNotEmpty,
        reason:
            '${credit.id} claims a licence but its folder carries no licence '
            'file, so nothing in the tree confirms the sentence',
      );
      final text = licences.first.readAsStringSync();
      expect(
        text,
        contains('SIL Open Font License'),
        reason: '${licences.first.path} is not the licence the row states',
      );
    }
  });
}
