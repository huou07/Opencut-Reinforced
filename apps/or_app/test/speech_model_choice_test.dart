import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/production/speech_model_choice.dart';
import 'package:or_app/project/project_gateway.dart';

ProjectTranscriptionModel _model(
  String id, {
  bool active = false,
  bool installed = false,
}) => ProjectTranscriptionModel(
  modelId: id,
  version: '1.0',
  license: 'MIT',
  language: 'Vietnamese and English',
  sizeBytes: BigInt.from(487601967),
  source: 'https://example.invalid/model',
  installed: installed,
  providerAvailable: true,
  active: active,
);

void main() {
  const ids = ['whisper-small-multilingual', 'whisper-base', 'whisper-tiny'];

  /// A catalogue answer that dropped the row an action was about. Selecting a
  /// neighbour here is how a download turns into a promise about a different
  /// model, so the by-id answer must be null rather than a substitute.
  test('a model an answer dropped is not replaced by a neighbour', () {
    final catalog = [_model('whisper-base'), _model('whisper-tiny')];
    expect(speechModelById(catalog, 'whisper-small-multilingual'), isNull);
    expect(speechModelById(catalog, 'whisper-base')?.modelId, 'whisper-base');
  });

  test(
    'the first row is used only when the catalogue marks nothing active',
    () {
      final unmarked = [_model(ids[0]), _model(ids[1])];
      expect(activeSpeechModel(unmarked)?.modelId, ids[0]);

      final marked = [_model(ids[0]), _model(ids[1], active: true)];
      expect(
        activeSpeechModel(marked)?.modelId,
        ids[1],
        reason: 'a catalogue that marks a row must be believed over the order',
      );
    },
  );

  test('an empty catalogue has no answer at all', () {
    expect(activeSpeechModel(const []), isNull);
    expect(speechModelById(const [], ids[0]), isNull);
  });

  test('an installed model is found by id like any other', () {
    final catalog = [
      _model(ids[0], active: true),
      _model(ids[1], installed: true),
    ];
    expect(speechModelById(catalog, ids[1])?.installed, isTrue);
  });
}
