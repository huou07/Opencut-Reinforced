import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/effect_kind_naming.dart';
import 'package:or_app/project/project_gateway.dart';

/// The app's effect-kind table is a copy of a list the engine owns, and it was
/// three copies that had drifted apart in the same direction: short by the last
/// kind the engine can send.
///
/// `modifiedEffects` is what tells the bridge "the caller named this effect", so
/// a Pixelate picked from the effect library filled the block-size field, marked
/// nothing, and Apply wrote nothing while answering success. The stack rows had
/// their own label table that stopped at kind 12, so every effect from Motion
/// blur onward was drawn as "Effect 13".
///
/// The lane reads the engine's `wire_name` out of source rather than restating
/// it, because restating it is how the copy fell behind.
void main() {
  /// The engine's own wire names, read from `wire_name`'s match body.
  ///
  /// Found by the effect enum's own first arm rather than by the first
  /// `wire_name` in the file: six enums in `timeline.rs` have one, and the
  /// first is the frame fit's, whose arms are "normal" and "fill".
  List<String> engineWireNames() {
    final source = File('../../crates/or_core/src/timeline.rs')
        .readAsStringSync();
    final anchor = source.indexOf('Self::Brightness { .. } => "brightness"');
    expect(
      anchor,
      greaterThan(0),
      reason: 'the engine still names its effects',
    );
    final start = source.lastIndexOf(
      "pub const fn wire_name(self) -> &'static str {",
      anchor,
    );
    expect(start, greaterThan(0), reason: 'brightness is named by wire_name');
    final body = source.substring(start, source.indexOf('\n    }\n', start));
    return RegExp(r'=> "([a-z_0-9]+)"')
        .allMatches(body)
        .map((match) => match.group(1)!)
        .toList();
  }

  test('every effect the engine can send has a kind here', () {
    final wireNames = engineWireNames();
    expect(
      wireNames.length,
      ProjectTimelineEffectKind.values.length,
      reason:
          'the engine names ${wireNames.length} effects and the app knows '
          '${ProjectTimelineEffectKind.values.length} kinds: ${wireNames.join(", ")}',
    );
    final unmapped = [
      for (final wire in wireNames)
        if (effectKindForCatalogId(wire) == null) wire,
    ];
    expect(
      unmapped,
      isEmpty,
      reason:
          'the engine can send these effects and the inspector cannot mark them, '
          'so a pick from the library writes nothing: $unmapped',
    );
  });

  test('the two directions agree for every kind, in the engine\'s order', () {
    final wireNames = engineWireNames();
    for (final kind in ProjectTimelineEffectKind.values) {
      final id = effectKindCatalogId(kind);
      expect(id, isNotNull, reason: '${kind.name} has no catalogue id');
      expect(
        effectKindForCatalogId(id!),
        kind,
        reason: 'the two directions must agree about ${kind.name}',
      );
      // The enum's index IS the kind code, so the order has to match the wire
      // order the engine reports. An off-by-one here would mark the neighbour.
      expect(
        id,
        wireNames[kind.index],
        reason:
            '${kind.name} is at index ${kind.index} and the engine calls the '
            'effect there "${wireNames[kind.index]}", not "$id"',
      );
    }
  });

  test('every kind has a name in the stack, not a code', () {
    final unnamed = [
      for (final kind in ProjectTimelineEffectKind.values)
        if (effectKindLabel(kind.index + 1).startsWith('Effect ')) kind.name,
    ];
    expect(
      unnamed,
      isEmpty,
      reason:
          'a stack row that reads "Effect 13" names the kind code, which is a '
          'number nobody chose: $unnamed',
    );
    expect(
      effectKindLabel(ProjectTimelineEffectKind.pixelate.index + 1),
      'Pixelate',
    );
    expect(
      effectKindLabel(ProjectTimelineEffectKind.motionBlur.index + 1),
      'Motion blur',
    );
    // A code from a newer build still has to draw something.
    expect(effectKindLabel(99), 'Effect 99');
  });

  test('a transition catalogue id names no effect', () {
    expect(effectKindForCatalogId('glitch_transition'), isNull);
    expect(effectKindForCatalogId('nonsense'), isNull);
  });

  // The transition half of the same rule, called from here so a `flutter test` run of
  // this file exercises it: a group declared outside `main` and never invoked is a
  // lane that looks like coverage and is not.
  mainTransitions();
}

// ---------------------------------------------------------------------------
// Transitions: the same table shape, one enum over.
//
// Two hand-written copies of the engine's transition wire names existed —
// `ProjectTimelineTransition.wireName` and a switch in
// `screens/editor_inspector_panel.dart` — and a third copy of the LABELS sat beside the
// enum. These lanes read `TransitionKind::wire_name` out of the engine's own source,
// so a kind the compositor can draw cannot go missing from the app unnoticed.
// ---------------------------------------------------------------------------

/// The engine's transition wire names, in its declaration order.
///
/// Anchored on the first arm rather than on the function name: `crates/or_core/src/
/// timeline.rs` declares several `wire_name` functions (the effect reference's has 20
/// arms, the frame fit's has `"normal"`/`"fill"`), which is the trap the effect lane
/// already records.
List<String> engineTransitionWireNames() {
  final source = File('../../crates/or_core/src/timeline.rs')
      .readAsStringSync();
  final start = source.indexOf('Self::CrossDissolve => "cross_dissolve"');
  expect(
    start,
    greaterThan(0),
    reason: 'the transition wire table is where it was',
  );
  final open = source.lastIndexOf('match self {', start);
  final end = source.indexOf('\n        }', start);
  final arms = source.substring(open, end);
  final names = <String>[];
  for (final match in RegExp(r'=> "([a-z_]+)"').allMatches(arms)) {
    names.add(match.group(1)!);
  }
  return names;
}

void mainTransitions() {
  test('every transition the engine can send is in the app table, in order', () {
    final engine = engineTransitionWireNames();
    expect(engine, isNotEmpty);
    // The TABLE's own order, not a per-enum lookup: looking a kind up by identity
    // cannot see a table that is complete but out of order, and a mutant that swapped
    // two rows survived the lookup-only version of this lane. The order is the
    // contract — `transition_from_view` numbers the kinds 1..=14 by this sequence.
    expect(
      transitionTableOrder,
      engine,
      reason:
          'the table is complete AND in the engine order, because the enum index '
          'is the code the bridge numbers (`transition_from_view` maps 1..=14)',
    );
    expect(
      transitionTableOrder.length,
      ProjectTimelineTransition.values.length - 1,
      reason: 'every kind except none, no more and no fewer',
    );
  });

  test('both directions of the catalogue id agree', () {
    for (final transition in ProjectTimelineTransition.values) {
      // `none` is the ABSENCE of a transition: the engine has no such kind, nothing
      // stores one, and the catalogue carries no entry for it. Its id is null, which
      // is a fact worth stating rather than skipping silently.
      final id = transitionCatalogId(transition);
      if (transition == ProjectTimelineTransition.none) {
        expect(id, isNull, reason: 'no transition has no catalogue entry');
        continue;
      }
      expect(id, isNotNull, reason: '$transition has an id');
      expect(transitionForCatalogId(id!), transition);
      expect(transitionCatalogId(transition), id, reason: 'round trip');
    }
    expect(transitionForCatalogId('none_transition'), isNull);
    expect(
      transitionForCatalogId('cross_dissolve'),
      isNull,
      reason: 'an effect id is not a transition id',
    );
  });

  test('every transition has a label that is not its wire name', () {
    for (final transition in ProjectTimelineTransition.values) {
      if (transition == ProjectTimelineTransition.none) continue;
      final label = transitionLabel(transition);
      expect(label, isNotNull);
      expect(label, isNotEmpty);
      expect(
        label!.contains('_'),
        isFalse,
        reason: 'a label is a word a person reads, not the wire name',
      );
    }
    expect(transitionLabel(ProjectTimelineTransition.irisCircle), 'Iris');
  });

  test('the enum getters read the table rather than a second copy', () {
    for (final transition in ProjectTimelineTransition.values) {
      if (transition == ProjectTimelineTransition.none) continue;
      expect(transition.wireName, transitionWireName(transition));
      expect(transition.label, transitionLabel(transition));
    }
  });
}
