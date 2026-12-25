import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/assistant/acp_client.dart';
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

  test('new ACP models objects become one model config option', () {
    final config = acpSessionConfig({
      'sessionId': 's',
      'models': {
        'currentModelId': 'opus',
        'availableModels': [
          {'modelId': 'default', 'name': 'Default (recommended)'},
          {'modelId': 'opus', 'name': 'Opus', 'description': 'Most capable'},
        ],
      },
    });
    expect(config.usesModelMethod, isTrue);
    final model = config.options.singleWhere(
      (option) => option['id'] == 'model',
    );
    expect(model['currentValue'], 'opus');
    expect((model['options']! as List).length, 2);
    expect((model['options']! as List).first['value'], 'default');
    expect((model['options']! as List).last['name'], 'Opus');
  });

  test('harnesses with configOptions keep their existing model source', () {
    final config = acpSessionConfig({
      'sessionId': 's',
      'configOptions': [
        {
          'id': 'model',
          'currentValue': 'commandcode/deepseek/deepseek-v4.1-flash',
          'options': [
            {
              'value': 'commandcode/deepseek/deepseek-v4.1-flash',
              'name': 'DeepSeek V4.1 Flash',
            },
          ],
        },
      ],
      'models': {
        'currentModelId': 'should-be-ignored',
        'availableModels': [
          {'modelId': 'should-be-ignored', 'name': 'Ignored'},
        ],
      },
    });
    expect(config.usesModelMethod, isFalse);
    expect(config.options.length, 1);
    expect(
      config.options.single['currentValue'],
      'commandcode/deepseek/deepseek-v4.1-flash',
    );
  });

  test('empty or malformed models objects create no choices', () {
    for (final created in <Map<String, Object?>>[
      {'models': <String, Object?>{}},
      {
        'models': {'availableModels': 'bad'},
      },
      {
        'models': {
          'availableModels': [
            'not-a-map',
            {'modelId': 4, 'name': 'wrong'},
          ],
        },
      },
    ]) {
      final config = acpSessionConfig(created);
      expect(config.options, isEmpty, reason: '$created');
      expect(config.usesModelMethod, isFalse);
    }
  });
}
