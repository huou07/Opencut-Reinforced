import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/library/asset_bytes_write.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

/// The bytes of a sound are produced by one renderer in Rust, and the app only
/// writes what that renderer proved. These lanes check the decision, not the
/// synthesis: a file the catalogue cannot vouch for must not reach a project.
void main() {
  rust.AssetBytesView rendered({
    String id = 'or-sfx-tick',
    List<int> bytes = const [82, 73, 70, 70, 0, 0, 0, 0],
    bool? matches = true,
    String fileName = 'or-sfx-tick.wav',
  }) => rust.AssetBytesView(
    id: id,
    bytes: Uint8List.fromList(bytes),
    sha256: 'a' * 64,
    recordedSha256: 'a' * 64,
    matches: matches,
    fileName: fileName,
  );

  test('the renderer names the file and its bytes are written', () {
    final plan = planAssetBytesWrite(
      id: 'or-sfx-tick',
      label: 'Tick',
      rendered: rendered(),
    );
    expect(plan.writes, isTrue);
    expect(plan.refusal, isNull);
    expect(plan.fileName, 'or-sfx-tick.wav');
    expect(plan.bytes, [82, 73, 70, 70, 0, 0, 0, 0]);
  });

  test('a digest the catalogue does not recognise stops the write', () {
    final plan = planAssetBytesWrite(
      id: 'or-sfx-tick',
      label: 'Tick',
      rendered: rendered(matches: false),
    );
    expect(plan.writes, isFalse);
    expect(plan.bytes, isNull);
    expect(plan.refusal, contains('not the one the library describes'));
  });

  test(
    'an id this build does not render says so instead of writing nothing',
    () {
      final plan = planAssetBytesWrite(
        id: 'or-sfx-tick',
        label: 'Tick',
        rendered: null,
      );
      expect(plan.writes, isFalse);
      expect(plan.refusal, contains('Tick'));
    },
  );

  test('bytes answered for another sound are refused, not renamed', () {
    // Writing these bytes under the tick's name would put the wrong sound in a
    // project with the right title on it.
    final plan = planAssetBytesWrite(
      id: 'or-sfx-tick',
      label: 'Tick',
      rendered: rendered(id: 'or-sfx-chime'),
    );
    expect(plan.writes, isFalse);
    expect(plan.refusal, contains('or-sfx-chime'));
  });

  test('an empty file is refused rather than imported as silence', () {
    final plan = planAssetBytesWrite(
      id: 'or-sfx-tick',
      label: 'Tick',
      rendered: rendered(bytes: const []),
    );
    expect(plan.writes, isFalse);
    expect(plan.refusal, contains('empty'));
  });
}
