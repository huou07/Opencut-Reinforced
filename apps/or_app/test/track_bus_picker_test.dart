import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_timeline_dialogs.dart';

/// The mixer's group picker, driven the way a person drives it.
///
/// Why this lane exists at all: "back to the master" and "leave the grouping
/// alone" are both `null`, so a picker without an explicit update flag turns the
/// Master chip into a control that changes colour and nothing else. That is
/// precisely the class of defect this project keeps paying for — a control that
/// looks like it works. The assertion is on the VALUE the dialog hands back, not on
/// the chip's appearance.
final _project = ProjectReadModel(
  projectId: 'project-a',
  projectInstanceId: 'instance-a',
  revision: BigInt.zero,
  name: 'Two voices',
  dirty: false,
  descriptorPath: '/tmp/project-a.orproj',
);

ProjectTimelineTrack _track({String? bus, int sendBasisPoints = 0}) =>
    ProjectTimelineTrack(
      trackId: 'track-a',
      kind: ProjectTimelineTrackKind.audio,
      clipCount: 2,
      state: ProjectTimelineTrackState(
        locked: false,
        visible: true,
        muted: false,
        solo: false,
        bus: bus,
        sendBasisPoints: sendBasisPoints,
      ),
    );

const _buses = [
  ProjectAudioBus(
    id: 'bus-1',
    name: 'Voice room',
    summary: 'room 0.9s at 30%',
    roomDecayMilliseconds: 900,
    roomMixHundredths: 3000,
  ),
  ProjectAudioBus(id: 'bus-2', name: 'Wide', summary: ''),
];

void main() {
  testWidgets('choosing a bus hands back that bus, marked as a write', (
    tester,
  ) async {
    ProjectTimelineTrackState? written;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                track: _track(),
                label: 'Dialogue',
                buses: _buses,
                onSetState: (_, _, state) async => written = state,
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    // The picker says what the chosen group actually does, because a name alone
    // does not tell a person whether "Voice room" is a room or a delay.
    expect(find.text('Group: Master'), findsOneWidget);
    // The dialog scrolls, so the group chips sit below the fold in an 800x600 test
    // window: a tap on a widget that exists but is off-screen lands on whatever is
    // in front of it. This is the same trap the inspector lanes hit.
    final chip = find.byKey(const ValueKey('timeline-track-mix-bus-bus-1'));
    await tester.ensureVisible(chip);
    await tester.pumpAndSettle();
    await tester.tap(chip);
    await tester.pumpAndSettle();
    expect(
      find.text('Group: Voice room — room 0.9s at 30%'),
      findsOneWidget,
      reason: 'the chip must name the bus AND what it does',
    );

    final apply = find.byKey(const ValueKey('timeline-track-mix-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written, isNotNull, reason: 'Apply must write something');
    expect(written!.bus, 'bus-1');
    expect(
      written!.updateBus,
      isTrue,
      reason:
          'an update that does not say it is writing the bus would be read as '
          '"leave the grouping alone"',
    );
  });

  testWidgets('a share of the track can go to the group', (tester) async {
    ProjectTimelineTrackState? written;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                // FULLY in the group, so a drag has somewhere to go: a fixture
                // that starts at zero share passes even when the slider writes
                // nothing, which is how this lane was vacuous the first time.
                track: _track(bus: 'bus-1', sendBasisPoints: 10000),
                label: 'Dialogue',
                buses: _buses,
                onSetState: (_, _, state) async {
                  written = state;
                },
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    // A share only exists inside a group, so the control is drawn because this
    // track already feeds one.
    final slider = find.byKey(const ValueKey('timeline-track-mix-send'));
    await tester.ensureVisible(slider);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-track-mix-send-label')),
      findsOneWidget,
      reason: 'a share with no number beside it is a slider nobody can read',
    );
    // Dragging towards the left of the track: the exact pixel is the framework's
    // business, the WRITE is what this lane is about.
    await tester.drag(slider, const Offset(-40, 0));
    await tester.pumpAndSettle();
    // Read the label BEFORE Apply: Apply pops the dialog, and a widget that has
    // been popped cannot be asked what it said.
    final shown = tester
        .widget<Text>(
          find.byKey(const ValueKey('timeline-track-mix-send-label')),
        )
        .data!;
    final apply = find.byKey(const ValueKey('timeline-track-mix-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written, isNotNull, reason: 'Apply must write something');
    // The number the person READ and the number that is WRITTEN must be one
    // number. Asserting only "less than full" passed a mutant that wrote zero,
    // because zero is also less than full.
    expect(
      shown,
      'Send ${(written!.sendBasisPoints / 100).toStringAsFixed(0)}%',
      reason: 'the share on the label must be the share that is written',
    );
    expect(
      written!.sendBasisPoints,
      inExclusiveRange(0, 10000),
      reason: 'a drag inside the track must land between the ends, not on one',
    );
    expect(
      written!.updateSend,
      isTrue,
      reason:
          'an update that does not say it is writing the share would be read as '
          '"keep the share this track has"',
    );
  });

  testWidgets('the send says where it is taken from, and writing it tells the '
      'engine so', (tester) async {
    ProjectTimelineTrackState? written;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                // IN the group with a PARTIAL share, so the switch has something
                // to be about: a tap only means anything if a share leaves.
                track: _track(bus: 'bus-1', sendBasisPoints: 4000),
                label: 'Dialogue',
                buses: _buses,
                onSetState: (_, _, state) async => written = state,
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    // The default is the send every project written before this field had, and
    // the words beside the switch have to say which one is in force — a bare
    // toggle with no label is a control whose two positions look identical.
    expect(
      find.text('Tap after the fader'),
      findsOneWidget,
      reason: 'a post-fader send is what this track has, and it must say so',
    );
    expect(find.text('Tap before the fader'), findsNothing);

    final toggle = find.byKey(const ValueKey('timeline-track-mix-send-pre'));
    await tester.ensureVisible(toggle);
    await tester.pumpAndSettle();
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(
      find.text('Tap before the fader'),
      findsOneWidget,
      reason: 'flipping the switch must change what the row says',
    );

    final apply = find.byKey(const ValueKey('timeline-track-mix-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written, isNotNull, reason: 'Apply must write something');
    expect(
      written!.sendIsPreFader,
      isTrue,
      reason: 'the tap the person chose must be the tap that is written',
    );
    expect(
      written!.updateSendPreFader,
      isTrue,
      reason:
          'a write that does not claim the tap would be read as "keep where the '
          'send is taken from", and the switch would flip back on the next read',
    );
    // Turning the tap around is NOT a change of how much leaves: a control that
    // also wrote the share would silently undo a level somebody had set.
    expect(
      written!.sendBasisPoints,
      4000,
      reason: 'moving the tap must not move the level',
    );
    expect(written!.updateSend, isFalse);
  });

  testWidgets('a track outside every group is not offered a tap', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                track: _track(),
                label: 'Dialogue',
                buses: _buses,
                onSetState: (_, _, state) async {},
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // No group, no send, so nothing to take a tap from: a switch here would be
    // a control that writes a routing decision nothing routes through.
    expect(
      find.byKey(const ValueKey('timeline-track-mix-send-pre')),
      findsNothing,
      reason: 'a tap with no send is a setting with no signal',
    );
  });

  testWidgets('Master is a real choice, not "do not touch it"', (tester) async {
    ProjectTimelineTrackState? written;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                track: _track(bus: 'bus-1'),
                label: 'Dialogue',
                buses: _buses,
                onSetState: (_, _, state) async => written = state,
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Group: Voice room — room 0.9s at 30%'), findsOneWidget);

    final master = find.byKey(const ValueKey('timeline-track-mix-bus-master'));
    await tester.ensureVisible(master);
    await tester.pumpAndSettle();
    await tester.tap(master);
    await tester.pumpAndSettle();
    expect(find.text('Group: Master'), findsOneWidget);

    final apply = find.byKey(const ValueKey('timeline-track-mix-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written!.bus, isNull);
    expect(
      written!.updateBus,
      isTrue,
      reason:
          'choosing Master must be a WRITE of null; if it is not, the track keeps '
          'feeding the group it was just taken out of',
    );
  });

  testWidgets('creating a group selects the one just made', (tester) async {
    ProjectTimelineTrackState? written;
    String? created;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                track: _track(),
                label: 'Dialogue',
                buses: const [],
                onCreateBus: (_, name) async {
                  created = name;
                  return const ProjectAudioBus(
                    id: 'bus-new',
                    name: 'Group',
                    summary: 'room 0.9s at 25%',
                  );
                },
                onSetState: (_, _, state) async => written = state,
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    // With no buses the picker is still there IF it can make one: the empty state
    // has to be a way forward, not a message.
    final create = find.byKey(const ValueKey('timeline-track-mix-bus-new'));
    await tester.ensureVisible(create);
    await tester.pumpAndSettle();
    await tester.tap(create);
    await tester.pumpAndSettle();

    expect(created, isNotNull, reason: 'the control must actually create');
    expect(
      find.text('Group: Group — room 0.9s at 25%'),
      findsOneWidget,
      reason:
          'a control that creates a group and leaves the selection where it was '
          'makes the person go and find their own work',
    );
    final apply = find.byKey(const ValueKey('timeline-track-mix-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written!.bus, 'bus-new');
    expect(written!.updateBus, isTrue);
  });

  testWidgets('a project with no buses shows no picker at all', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showTrackMixDialog(
                context: context,
                project: _project,
                track: _track(),
                label: 'Dialogue',
                onSetState: (_, _, _) async {},
              ),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-track-mix-bus-master')),
      findsNothing,
      reason:
          'a group picker with nothing to pick AND no way to make one is a control '
          'a person opens once and never trusts again',
    );
    expect(
      find.byKey(const ValueKey('timeline-track-mix-bus-new')),
      findsNothing,
      reason: 'and it must not offer a create it cannot perform: onCreateBus is null',
    );
  });

  group('the room of a group a track already feeds', () {
    Future<({int decay, int mix, String bus})?> openAndSetRoom(
      WidgetTester tester,
      ProjectTimelineTrack track,
    ) async {
      ({int decay, int mix, String bus})? set;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: ElevatedButton(
                onPressed: () => showTrackMixDialog(
                  context: context,
                  project: _project,
                  track: track,
                  label: 'Dialogue',
                  buses: _buses,
                  onSetState: (_, _, _) async {},
                  onSetBusRoom: (_, busId, decay, mix) async {
                    set = (decay: decay, mix: mix, bus: busId);
                  },
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();

      final apply = find.byKey(const ValueKey('timeline-track-mix-room-apply'));
      // Absent is a real answer here: the lane's own question is whether a group with
      // no room offers a control at all, so a missing one must not throw.
      if (apply.evaluate().isEmpty) return set;
      await tester.ensureVisible(apply);
      await tester.pumpAndSettle();
      await tester.tap(apply);
      await tester.pumpAndSettle();
      return set;
    }

    testWidgets('the sliders open where the group already is', (tester) async {
      final set = await openAndSetRoom(tester, _track(bus: 'bus-1'));
      // Seeded from the group, NOT from a default: a panel that opened at 900 ms
      // would silently replace a room chosen on the command line the first time
      // somebody pressed Apply without touching a slider.
      expect(set, isNotNull);
      // PROMOTED, not null-asserted: `expect` does not promote, so the reads below
      // need the type narrowed explicitly or the analyzer is right to complain.
      final applied = set!;
      expect(applied.decay, 900);
      expect(applied.mix, 3000);
      expect(applied.bus, 'bus-1');
    });

    testWidgets('a group with no room offers no room editor', (tester) async {
      // `bus-2` carries no room, so there is nothing to edit and no slider that
      // would create one behind the person's back.
      final set = await openAndSetRoom(tester, _track(bus: 'bus-2'));
      expect(set, isNull);
      expect(
        find.byKey(const ValueKey('timeline-track-mix-room-decay')),
        findsNothing,
      );
    });

    testWidgets('a track in no group offers no room editor', (tester) async {
      final set = await openAndSetRoom(tester, _track());
      expect(set, isNull);
      expect(
        find.byKey(const ValueKey('timeline-track-mix-room-title')),
        findsNothing,
      );
    });
  });

  group('muting and auditioning the group', () {
    /// Opens the mixer and presses one of the two group switches.
    ///
    /// Mute and solo live on the GROUP because that is the work grouping saves:
    /// pulling three tracks down one at a time and putting them back is what a
    /// person groups them to avoid. The assertion is on the pair the dialog HANDS
    /// BACK, because a switch that only changes colour is this project's
    /// recurring defect.
    Future<({String bus, bool muted, bool solo})?> pressGroupSwitch(
      WidgetTester tester,
      ProjectTimelineTrack track, {
      required Key control,
    }) async {
      ({String bus, bool muted, bool solo})? sent;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: ElevatedButton(
                onPressed: () => showTrackMixDialog(
                  context: context,
                  project: _project,
                  track: track,
                  label: 'Dialogue',
                  buses: _buses,
                  onSetState: (_, _, _) async {},
                  onSetBusState: (_, busId, muted, solo) async {
                    sent = (bus: busId, muted: muted, solo: solo);
                  },
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      final target = find.byKey(control);
      await tester.ensureVisible(target);
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pumpAndSettle();
      return sent;
    }

    testWidgets('muting a group sends both flags, and only mute changed', (
      tester,
    ) async {
      final sent = await pressGroupSwitch(
        tester,
        _track(bus: 'bus-1'),
        control: const ValueKey('timeline-track-mix-bus-mute'),
      );
      expect(sent, isNotNull, reason: 'the mute switch must send something');
      // PROMOTED, not null-asserted: `expect` does not narrow the type, and the
      // reads below would each need a `!` the analyzer then calls redundant once
      // the local is promoted by the assignment.
      final applied = sent!;
      expect(applied.bus, 'bus-1');
      expect(applied.muted, isTrue, reason: 'pressing Mute must mute');
      expect(
        applied.solo,
        isFalse,
        reason:
            'a surface that sent one flag without the other would clear the '
            'other one on the way past',
      );
    });

    /// The switch must MOVE when it is pressed.
    ///
    /// The first version of this control read its `selected` from the list the
    /// dialog opened with, so pressing Mute sent the right flags and the chip
    /// stayed unlit — the recurring defect of this project, a control that looks
    /// like it did nothing. The lane taps twice and asserts the chip is lit in
    /// between, which is only true if the write is folded back into the dialog's
    /// own copy of the group.
    testWidgets('the mute switch is lit between presses', (tester) async {
      final sent = <({String bus, bool muted, bool solo})>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: ElevatedButton(
                onPressed: () => showTrackMixDialog(
                  context: context,
                  project: _project,
                  track: _track(bus: 'bus-1'),
                  label: 'Dialogue',
                  buses: _buses,
                  onSetState: (_, _, _) async {},
                  onSetBusState: (_, busId, muted, solo) async {
                    sent.add((bus: busId, muted: muted, solo: solo));
                  },
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();

      FilterChip chip() => tester.widget<FilterChip>(
        find.byKey(const ValueKey('timeline-track-mix-bus-mute')),
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('timeline-track-mix-bus-mute')),
      );
      await tester.pumpAndSettle();
      expect(chip().selected, isFalse, reason: 'the group starts unmuted');

      await tester.tap(
        find.byKey(const ValueKey('timeline-track-mix-bus-mute')),
      );
      await tester.pumpAndSettle();
      expect(
        chip().selected,
        isTrue,
        reason:
            'a switch that sends the write but never lights is a control '
            'that looks like it did nothing',
      );
      expect(sent.single.muted, isTrue);

      // The second press must send the OPPOSITE of what the chip now shows, not
      // of what the dialog opened with: otherwise a mute cannot be undone from
      // the panel that set it.
      await tester.tap(
        find.byKey(const ValueKey('timeline-track-mix-bus-mute')),
      );
      await tester.pumpAndSettle();
      expect(chip().selected, isFalse);
      expect(sent.last.muted, isFalse, reason: 'pressing again must unmute');
      expect(sent, hasLength(2));
    });

    testWidgets('the group fader sends its gain and pan for the chosen group', (
      tester,
    ) async {
      ({String bus, int gain, int pan})? sent;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: ElevatedButton(
                onPressed: () => showTrackMixDialog(
                  context: context,
                  project: _project,
                  track: _track(bus: 'bus-1'),
                  label: 'Dialogue',
                  buses: _buses,
                  onSetState: (_, _, _) async {},
                  onSetBusLevel: (_, busId, gain, pan) async {
                    sent = (bus: busId, gain: gain, pan: pan);
                  },
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      final minusSix = find.byKey(
        const ValueKey('timeline-track-mix-bus-level-−6 dB'),
      );
      await tester.ensureVisible(minusSix);
      await tester.pumpAndSettle();
      await tester.tap(minusSix);
      await tester.pumpAndSettle();
      final apply = find.byKey(
        const ValueKey('timeline-track-mix-bus-level-apply'),
      );
      await tester.ensureVisible(apply);
      await tester.pumpAndSettle();
      await tester.tap(apply);
      await tester.pumpAndSettle();
      expect(sent, isNotNull);
      expect(sent!.bus, 'bus-1');
      expect(sent!.gain, -6020);
      expect(sent!.pan, 0);
      expect(
        find.textContaining('Group level: -6.0 dB'),
        findsOneWidget,
        reason: 'the group fader must show the value it just sent',
      );
    });

    testWidgets('a group with no mute control where a track has no group', (
      tester,
    ) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: ElevatedButton(
                onPressed: () => showTrackMixDialog(
                  context: context,
                  project: _project,
                  track: _track(),
                  label: 'Dialogue',
                  buses: _buses,
                  onSetState: (_, _, _) async {},
                  onSetBusState: (_, _, _, _) async {},
                ),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('timeline-track-mix-bus-state')),
        findsNothing,
        reason: 'a track in no group has no group to mute',
      );
    });
  });
}
