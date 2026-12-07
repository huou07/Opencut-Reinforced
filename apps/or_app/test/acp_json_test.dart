import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/assistant/acp_json.dart';

/// The conversions both assistant files used to carry.
///
/// The client that speaks ACP and the controller that interprets what came back
/// each had its own `_asMap`, identical to the character, and the controller had
/// its own `_integer` beside it. A harness is free to send `{"used": 42.0}` where
/// the protocol says a count, or a map whose keys arrived as numbers, and a field
/// that is missing has to degrade one panel rather than throw inside a stream
/// listener where nothing catches it.
void main() {
  test('a JSON object is handed back as it arrived', () {
    final source = <String, Object?>{
      'id': 'm1',
      'nested': {'a': 1},
    };
    expect(identical(asObjectMap(source), source), isTrue);
  });

  test('a map with non-string keys is re-keyed rather than refused', () {
    expect(asObjectMap({1: 'one', 'two': 2}), {'1': 'one', 'two': 2});
  });

  test('anything that is not a map answers an empty one', () {
    for (final value in <Object?>[
      null,
      'text',
      4,
      <Object?>[1, 2],
      true,
    ]) {
      expect(asObjectMap(value), isEmpty, reason: 'for $value');
    }
  });

  test('a list of maps keeps the maps and drops the rest', () {
    expect(
      asObjectMapList([
        {'kind': 'one'},
        'not a map',
        7,
        {'kind': 'two'},
      ]),
      [
        {'kind': 'one'},
        {'kind': 'two'},
      ],
    );
  });

  test('a list of maps is never null and never a throw', () {
    expect(asObjectMapList(null), isEmpty);
    expect(asObjectMapList('text'), isEmpty);
    expect(asObjectMapList(<Object?>[]), isEmpty);
  });

  test('a fractional count is truncated the way a byte count is', () {
    expect(asInt(42), 42);
    expect(asInt(42.7), 42, reason: 'a harness may send a double for a count');
    expect(asInt(42.9), 42);
    expect(asInt(-1.5), -1);
  });

  test('anything that is not a number counts as zero', () {
    for (final value in <Object?>[null, '42', true, <Object?>[], {}]) {
      expect(asInt(value), 0, reason: 'for $value');
    }
  });

  test('text is a string or nothing', () {
    expect(asText('hello'), 'hello');
    expect(asText(null), '');
    expect(asText(4), '');
  });
}
