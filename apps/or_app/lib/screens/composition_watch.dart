import 'dart:async';

/// Polls the composition folder and reads the list again when it has moved.
///
/// A TIMER rather than a filesystem watcher. A watcher on Linux is inotify, whose
/// coverage differs per platform and per mount, and the answer already exists as a
/// stat-based fingerprint the engine computes; polling is what both hosts can do with
/// one code path and no platform channel.
///
/// The fingerprint answers "has anything moved", NOT "is the render current": two
/// pictures of the same length written inside one clock tick share a fingerprint,
/// which is why the state itself still reads the bytes. This decides when to ask, and
/// nothing more.
///
/// A class rather than a method body because the interesting behaviour is the pair of
/// refusals below, and neither is reachable from a build: a poll that runs when nothing
/// moved would re-read the folder every two seconds forever, and a poll that treats an
/// unreadable ledger as "unchanged" would freeze the panel on its last answer.
///
/// The interval is slow on purpose. Nothing here is a preview: the read it guards
/// re-renders a panel, so a person needs to be told "an image moved" within a breath,
/// not within a frame — and a folder polled at 60 Hz would stat every image of every
/// render fifteen times a second to learn nothing. A host starts one when the Levels
/// panel opens and stops it when that panel closes or the screen does.
class CompositionWatch {
  CompositionWatch({
    required this.readFingerprint,
    required this.reload,
    this.interval = const Duration(seconds: 2),
  });

  /// The stat-based fingerprint of the ledger and every file it names.
  final Future<int?> Function() readFingerprint;

  /// Reads the list again. Awaited, so the fingerprint is taken after it.
  final Future<void> Function() reload;
  final Duration interval;

  Timer? _timer;
  bool _running = false;

  /// What the last read of the list was against.
  ///
  /// Null means "not known yet", which is deliberately NOT the same as "unchanged":
  /// the first poll always reads, so a folder that moved while nobody was looking is
  /// picked up rather than assumed still.
  int? _fingerprint;

  /// How many times the list has been read because the folder moved.
  int get reloads => _reloads;
  int _reloads = 0;

  bool get isRunning => _running;

  /// Starts polling. Calling it twice is one watch, not two.
  void start() {
    if (_running) return;
    _running = true;
    _timer = Timer.periodic(interval, (_) => unawaited(poll()));
  }

  /// Stops polling. The last fingerprint is kept, so the next [start] compares against
  /// what the panel last showed rather than reading once for nothing.
  void stop() {
    _timer?.cancel();
    _timer = null;
    _running = false;
  }

  /// One poll. Public so a test can drive it without waiting on a clock.
  ///
  /// An unreadable fingerprint is not an unchanged one: the read is retried, because a
  /// ledger that cannot be read now may be readable on the next tick, and skipping it
  /// would leave the panel on an answer that may have stopped being true.
  Future<void> poll() async {
    // The TIMER drives this through `unawaited`, so a throw here would become an
    // unhandled async error inside a callback nothing is waiting on — the kind that
    // surfaces as a red screen in a widget test and as a logged stack in the product,
    // both far from the file that caused it. A poll that failed changes nothing and is
    // retried on the next tick, which is exactly the behaviour a folder that is briefly
    // unreadable needs.
    try {
      final fingerprint = await readFingerprint();
      if (fingerprint != null && fingerprint == _fingerprint) return;
      _reloads += 1;
      await reload();
      // Recorded AFTER the reload, using a fresh read: a file that moved while the list
      // was being read must be seen on the next poll, not swallowed by a fingerprint
      // taken before it.
      _fingerprint = await readFingerprint() ?? fingerprint;
    } on Object {
      // Counted rather than swallowed: the watch changes nothing on a failure and is
      // retried on the next tick, and a bare `catch` with no record would make "it has
      // been failing for an hour" indistinguishable from "nothing ever moved".
      failures += 1;
    }
  }

  /// How many polls did not finish. Zero is the normal answer.
  ///
  /// Public so a lane can assert the timer's path is not the path that throws: an
  /// `unawaited` callback that throws is an unhandled async error, which in a widget
  /// test is a failing test in a different file from the one that caused it.
  int failures = 0;

  /// Records the fingerprint a list someone else read is current against.
  ///
  /// Used when the panel loads through its own button: the list on screen is now the
  /// folder's answer, so the watch must not read again to discover what it already
  /// shows.
  void observe(int? fingerprint) => _fingerprint = fingerprint;

  void dispose() => stop();
}
