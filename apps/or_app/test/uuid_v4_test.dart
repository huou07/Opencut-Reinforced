// The page's own id generator, held to the rule the core parses by.
//
// `crates/or_core/src/project.rs::validate_v4` refuses anything that is not a version 4 UUID,
// so a generator that forgot the version nibble would make every split and every new marker
// fail at runtime with `INVALID_CLIP_ID` — a refusal that reads like a permissions problem.
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/uuid_v4.dart';

class _Fixed implements Random {
  _Fixed(this._bytes);

  final List<int> _bytes;
  int _at = 0;

  @override
  int nextInt(int max) => _bytes[_at++ % _bytes.length];

  @override
  bool nextBool() => false;

  @override
  double nextDouble() => 0;
}

void main() {
  test('the bits are a version 4 UUID with the RFC 4122 variant', () {
    for (var index = 0; index < 200; index += 1) {
      final id = uuidV4();
      expect(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ).hasMatch(id),
        isTrue,
        reason: '$id is not a version 4 UUID in the core\'s spelling',
      );
    }
  });

  test('a fixed source formats the bytes the core would read back', () {
    // 0x00..0x0f, so the version and variant bits are the only ones changed.
    final id = uuidV4(_Fixed(List<int>.generate(16, (index) => index)));
    expect(id, '00010203-0405-4607-8809-0a0b0c0d0e0f');
  });

  test('two calls are different, which is the point of generating one', () {
    final ids = {for (var index = 0; index < 1000; index += 1) uuidV4()};
    expect(ids, hasLength(1000));
  });
}
