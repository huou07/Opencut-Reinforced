import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/library/project_templates.dart';
import 'package:or_app/library/shortcut_rows.dart';
import 'package:or_app/library/sound_library.dart';
import 'package:or_app/library/text_presets.dart';
import 'package:or_app/library/usage_guide.dart';

/// The catalogue is data, so it is checked as data: every entry must be usable
/// by the command path without a human noticing a typo at click time.
void main() {
  group('project templates', () {
    test('every template has a unique id and a usable canvas', () {
      final ids = <String>{};
      for (final template in projectTemplates) {
        expect(
          ids.add(template.id),
          isTrue,
          reason: 'duplicate ${template.id}',
        );
        expect(template.name.trim(), isNotEmpty);
        expect(template.summary.trim(), isNotEmpty);
        expect(template.suggestedName.trim(), isNotEmpty);
        expect(template.canvas.width, greaterThan(0));
        expect(template.canvas.height, greaterThan(0));
        expect(template.canvas.width.isEven, isTrue);
        expect(template.canvas.height.isEven, isTrue);
        expect(template.frameRate.numerator, greaterThan(0));
        expect(template.frameRate.denominator, greaterThan(0));
        expect(template.nextSteps, isNotEmpty);
      }
    });

    test('every starter overlay resolves to a text preset', () {
      for (final template in projectTemplates) {
        for (final overlay in template.overlays) {
          expect(
            textPresetById(overlay.presetId),
            isNotNull,
            reason: '${template.id} names ${overlay.presetId}',
          );
          expect(overlay.text.trim(), isNotEmpty);
          expect(overlay.durationMilliseconds, greaterThan(0));
          expect(overlay.startMilliseconds, greaterThanOrEqualTo(0));
          expect(overlay.start.denominator, 1000);
        }
      }
    });

    test('lookup by id round-trips and an unknown id is null', () {
      for (final template in projectTemplates) {
        expect(projectTemplateById(template.id)?.id, template.id);
        expect(template.canvasLabel, contains('×'));
        expect(template.frameRateLabel, contains('fps'));
      }
      expect(projectTemplateById('no-such-template'), isNull);
    });
  });

  group('text presets', () {
    test('has unique ids and legal formatting', () {
      final ids = <String>{};
      for (final preset in textPresets) {
        expect(ids.add(preset.id), isTrue, reason: 'duplicate ${preset.id}');
        expect(preset.sample.trim(), isNotEmpty);
        expect(preset.useCase.trim(), isNotEmpty);
        final formatting = preset.formatting;
        expect(formatting.sizeMilliPoints, greaterThanOrEqualTo(8000));
        expect(formatting.sizeMilliPoints, lessThanOrEqualTo(400000));
        expect(formatting.opacityBasisPoints, inInclusiveRange(0, 10000));
      }
    });

    test('lookup by id round-trips and an unknown id is null', () {
      for (final preset in textPresets) {
        expect(textPresetById(preset.id)?.id, preset.id);
      }
      expect(textPresetById('no-such-preset'), isNull);
    });
  });

  group('sound effects', () {
    test('has unique ids, names and file names', () {
      final ids = <String>{};
      final files = <String>{};
      for (final effect in soundEffects) {
        expect(ids.add(effect.id), isTrue, reason: 'duplicate ${effect.id}');
        expect(files.add(effect.fileName), isTrue);
        expect(effect.fileName, endsWith('.wav'));
        expect(effect.durationMilliseconds, inInclusiveRange(20, 10000));
        expect(effect.description.trim(), isNotEmpty);
      }
    });

    test('every effect carries a catalogue id this build renders', () {
      // The bytes are not made here any more: `or_audio::sfx` renders them and
      // `or_core::asset_catalog` records their digests, which is what lets
      // `or assets render --id or-sfx-tick` write the same file this tab
      // inserts. These ids are the contract between the three, so they are
      // pinned rather than derived — a rename on either side has to reach this
      // list and fail here, not produce a second sound under a new name.
      expect(
        [for (final effect in soundEffects) effect.id],
        [
          'or-sfx-tick',
          'or-sfx-click',
          'or-sfx-pop',
          'or-sfx-whoosh',
          'or-sfx-riser',
          'or-sfx-impact',
          'or-sfx-chime',
        ],
      );
      for (final effect in soundEffects) {
        expect(
          effect.fileName,
          '${effect.id}.wav',
          reason:
              'the file name is derived from the id, so both writers '
              'agree on one spelling',
        );
      }
    });

    test('lookup by id round-trips and an unknown id is null', () {
      for (final effect in soundEffects) {
        expect(soundEffectById(effect.id)?.id, effect.id);
      }
      expect(soundEffectById('no-such-sound'), isNull);
    });

    test('the tab and the renderer name the same seven sounds', () {
      // The bytes are rendered in Rust and the tab is drawn in Dart, so the two
      // tables are the same list written twice. This lane reads the Rust table
      // and compares it with the Dart one: a label, a summary or a length that
      // drifts on one side would otherwise show one thing and insert another,
      // which is exactly what the deleted second renderer used to do.
      final source = File('../../crates/or_audio/src/sfx.rs')
          .readAsStringSync();
      final rust = <String, (String, String, int)>{};
      for (final match in RegExp(
        r'id: "(or-sfx-[a-z]+)",\s*'
        r'label: "([^"]+)",\s*'
        r'summary: "([^"]+)",\s*'
        r'tags: &\[[^\]]*\],\s*'
        r'shape: SfxShape::\w+,\s*'
        r'duration_milliseconds: ([0-9_]+),',
      ).allMatches(source)) {
        rust[match.group(1)!] = (
          match.group(2)!,
          match.group(3)!,
          int.parse(match.group(4)!.replaceAll('_', '')),
        );
      }
      expect(rust.length, soundEffects.length, reason: 'sfx.rs parsed');
      for (final effect in soundEffects) {
        final rendered = rust[effect.id];
        expect(rendered, isNotNull, reason: '${effect.id} is not in sfx.rs');
        expect(effect.name, rendered!.$1, reason: '${effect.id} label');
        expect(effect.description, rendered.$2, reason: '${effect.id} summary');
        expect(
          effect.durationMilliseconds,
          rendered.$3,
          reason: '${effect.id} length',
        );
      }
    });

    test('the catalogue describes every sound this tab inserts', () {
      // A row that inserts a file the catalogue does not describe would be a
      // sound with no licence and no digest, so the catalogue is the register
      // and this tab is a view of it.
      final source = File('../../crates/or_core/src/asset_catalog.rs')
          .readAsStringSync();
      final recorded = <String, int>{};
      for (final match in RegExp(
        r'id: "(or-sfx-[a-z]+)",[\s\S]*?'
        r'sha256: "([0-9a-f]{64})",\s*'
        r'bytes: ([0-9_]+),',
      ).allMatches(source)) {
        recorded[match.group(1)!] = int.parse(
          match.group(3)!.replaceAll('_', ''),
        );
      }
      expect(recorded.length, soundEffects.length, reason: 'catalogue parsed');
      for (final effect in soundEffects) {
        expect(
          recorded.containsKey(effect.id),
          isTrue,
          reason: '${effect.id} has no digest in the catalogue',
        );
        expect(
          recorded[effect.id],
          greaterThan(44),
          reason: '${effect.id} claims a file shorter than a WAV header',
        );
      }
    });
  });

  group('usage guide', () {
    test('has unique sections and every section explains something', () {
      final ids = <String>{};
      for (final section in usageGuide) {
        expect(ids.add(section.id), isTrue, reason: 'duplicate ${section.id}');
        expect(section.title.trim(), isNotEmpty);
        expect(section.summary.trim(), isNotEmpty);
        expect(section.steps, isNotEmpty);
        for (final step in section.steps) {
          expect(step.title.trim(), isNotEmpty);
          expect(step.detail.trim(), isNotEmpty);
        }
      }
      expect(usageGuide.length, greaterThanOrEqualTo(8));
    });

    test('the zoom step names the chords that zoom, and not the ones that do not', () {
      // The guide told a first-time user to "zoom with the timeline controls or
      // the bracket keys" while `[` and `]` seek five seconds; the sheet had it
      // right all along, which is what a second table buys you. The step has to
      // name the keys `_editingShortcuts` really binds to ZoomTimelineIntent and
      // may not claim a key that seeks.
      final step = guideSectionById('edit')!.steps
          .firstWhere((step) => step.title == 'Snapping and zoom');
      expect(step.detail, contains('F5'));
      expect(step.detail, contains('='));
      expect(step.detail, contains('['));
      expect(
        RegExp(r'brackets?[^.]*\bzooms?\b').hasMatch(step.detail),
        isFalse,
        reason: 'the bracket keys seek five seconds; they do not zoom',
      );
    });

    test('the guide keeps no shortcut table of its own', () {
      // GuideSection has no `shortcuts` field any more: a second copy of the
      // chord list is a compile error, not a review comment. The rows the guide
      // draws come from lib/library/shortcut_rows.dart, which the `?` sheet also
      // reads, and the list below is that one list.
      expect(guideSectionById('shortcuts'), isNotNull);
      expect(orShortcutGroups, isNotEmpty);
      for (final group in orShortcutGroups) {
        expect(group.title.trim(), isNotEmpty);
        expect(group.rows, isNotEmpty);
        for (final row in group.rows) {
          expect(row.keys.trim(), isNotEmpty);
          expect(row.action.trim(), isNotEmpty);
          expect(row.keys, isNot(startsWith('Cmd+')));
          expect(row.keys, isNot(startsWith('Ctrl+')));
        }
      }
      // Two different chords may share a purpose (Shift+arrows and , . both step
      // a frame), so only the KEY spelling has to be unique.
      final spellings = <String>{};
      for (final group in orShortcutGroups) {
        for (final row in group.rows) {
          expect(
            spellings.add(row.keys),
            isTrue,
            reason: '${row.keys} is listed twice',
          );
        }
      }
    });

    test('lookup by id round-trips and an unknown id is null', () {
      for (final section in usageGuide) {
        expect(guideSectionById(section.id)?.id, section.id);
      }
      expect(guideSectionById('no-such-section'), isNull);
    });
  });
}
