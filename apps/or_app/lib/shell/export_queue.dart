import 'dart:async';

import 'package:flutter/foundation.dart';

import '../project/export_profile.dart';
import '../project/project_gateway.dart';

/// Presentation controller for the host-owned global export queue.
///
/// The queue itself lives in Rust so every tab, both desktop windows and the
/// Web remote see one sequential list. This controller only mirrors snapshots
/// and forwards user actions; it never runs an export or keeps a private queue.
class ExportQueueController extends ChangeNotifier {
  ExportQueueController({required this.gateway, required this.sessionProvider});

  final ProjectGateway gateway;
  final ProjectSessionHandle? Function() sessionProvider;

  /// Frame-level queue state. A progress tick only notifies [queue] listeners
  /// (the top-bar badge and the open panel), not the whole editor shell.
  final ValueNotifier<ProjectExportQueueSnapshot> queue =
      ValueNotifier<ProjectExportQueueSnapshot>(
        ProjectExportQueueSnapshot.empty,
      );

  final Map<String, ProjectSessionHandle> _sessionsByJob = {};
  Timer? _timer;
  bool _polling = false;
  bool _disposed = false;
  String _lastSignature = '';
  String _lastStructuralSignature = '';

  ProjectExportQueueSnapshot get snapshot => queue.value;
  bool get hasActive => snapshot.hasActive;

  void start() {
    if (_disposed) return;
    _timer ??= Timer.periodic(
      const Duration(milliseconds: 350),
      (_) => unawaited(refresh()),
    );
    unawaited(refresh());
  }

  /// Records which tab asked for [jobId], so its tab can show activity.
  void trackSession(ProjectSessionHandle session, String jobId) {
    if (jobId.isEmpty) return;
    _sessionsByJob[jobId] = session;
  }

  bool activeForSession(ProjectSessionHandle session) {
    bool matches(ProjectExportQueueItem item) =>
        identical(_sessionsByJob[item.jobId], session);
    final current = snapshot;
    if (current.running case final running? when matches(running)) return true;
    return current.waiting.any(matches);
  }

  Future<void> refresh() async {
    if (_polling || _disposed) return;
    final session = sessionProvider();
    if (session == null) return;
    _polling = true;
    try {
      final next = await gateway.exportQueueSnapshot(session);
      if (_disposed) return;
      applySnapshot(next);
    } on ProjectGatewayException {
      // A transient host read failure must not erase the queue the person is
      // watching; the next poll tries again.
    } catch (_) {
      // A surface whose fake/older host does not implement the queue stays idle.
    } finally {
      _polling = false;
    }
  }

  void applySnapshot(ProjectExportQueueSnapshot next) {
    if (_disposed) return;
    final signature = _snapshotSignature(next);
    if (signature == _lastSignature) return;
    _lastSignature = signature;
    final structural = _structuralSignature(next);
    final structuralChanged = structural != _lastStructuralSignature;
    _lastStructuralSignature = structural;
    queue.value = next;
    if (structuralChanged) notifyListeners();
  }

  ProjectSessionHandle? _sessionFor(String jobId) {
    final known = _sessionsByJob[jobId];
    if (known != null) return known;
    return sessionProvider();
  }

  Future<ProjectExportQueueResult?> reorder(
    String jobId,
    int newWaitingIndex,
  ) async {
    final session = _sessionFor(jobId) ?? sessionProvider();
    if (session == null) return null;
    try {
      final result = await gateway.reorderExportQueue(
        session,
        jobId,
        newWaitingIndex,
      );
      if (!_disposed) applySnapshot(result.snapshot);
      return result;
    } on ProjectGatewayException {
      await refresh();
      return null;
    } catch (_) {
      await refresh();
      return null;
    }
  }

  Future<ProjectExportQueueResult?> cancel(String jobId) async {
    final session = _sessionFor(jobId) ?? sessionProvider();
    if (session == null) return null;
    try {
      final result = await gateway.cancelExportQueue(session, jobId);
      if (!_disposed) applySnapshot(result.snapshot);
      return result;
    } on ProjectGatewayException {
      await refresh();
      return null;
    } catch (_) {
      await refresh();
      return null;
    }
  }

  Future<void> clearFinished() async {
    final session = sessionProvider();
    if (session == null) return;
    try {
      final next = await gateway.clearFinishedExportQueue(session);
      if (!_disposed) applySnapshot(next);
    } catch (_) {
      await refresh();
    }
  }

  /// Enqueues one export for a tab (batch export path).
  ///
  /// The dialog's ordinary path goes through [ExportFlow], which already owns
  /// the option picker and frame-rate prompt; this helper exists for the batch
  /// sheet that has already picked the profile and destination.
  Future<ProjectExportJob?> enqueue({
    required ProjectSessionHandle session,
    required String projectName,
    required ExportProfile profile,
    required ExportQuality quality,
    required String destination,
    int? shortSide,
    String? performanceProfile,
    String? preferredH264Encoder,
    bool? transparentBackground,
    ExportSettings? settings,
  }) async {
    try {
      final current = await gateway.summary(session);
      final result = await gateway.startExport(
        session,
        current,
        destination,
        quality: profile.hasQualityChoice ? quality.wireName : null,
        shortSide: shortSide,
        performanceProfile: performanceProfile,
        preferredH264Encoder: preferredH264Encoder,
        profile: profile.wireName,
        transparentBackground: transparentBackground,
        settings: settings,
      );
      if (result.jobId.isNotEmpty) trackSession(session, result.jobId);
      await refresh();
      return result;
    } on ProjectGatewayException {
      await refresh();
      return null;
    } catch (_) {
      await refresh();
      return null;
    }
  }

  static String _snapshotSignature(ProjectExportQueueSnapshot snapshot) {
    final buffer = StringBuffer();
    void item(ProjectExportQueueItem entry) {
      buffer
        ..write(entry.jobId)
        ..write('|')
        ..write(entry.status)
        ..write('|')
        ..write(entry.currentFrame)
        ..write('|')
        ..write(entry.totalFrames)
        ..write('|')
        ..write(entry.errorCode)
        ..write('|')
        ..write(entry.errorMessage)
        ..write('|')
        ..write(entry.detail)
        ..write('|')
        ..write(entry.codec)
        ..write('|')
        ..write(entry.bitDepth)
        ..write('|')
        ..write(entry.audioCodec)
        ..write(';');
    }

    if (snapshot.running case final running?) {
      buffer.write('R:');
      item(running);
    }
    buffer.write('W:');
    for (final entry in snapshot.waiting) {
      item(entry);
    }
    buffer.write('H:');
    for (final entry in snapshot.history) {
      item(entry);
    }
    return buffer.toString();
  }

  static String _structuralSignature(ProjectExportQueueSnapshot snapshot) {
    final buffer = StringBuffer();
    void item(ProjectExportQueueItem entry) {
      buffer
        ..write(entry.jobId)
        ..write('|')
        ..write(entry.status)
        ..write(';');
    }

    if (snapshot.running case final running?) {
      buffer.write('R:');
      item(running);
    }
    buffer.write('W:');
    for (final entry in snapshot.waiting) {
      item(entry);
    }
    buffer.write('H:');
    for (final entry in snapshot.history) {
      item(entry);
    }
    return buffer.toString();
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    _timer = null;
    queue.dispose();
    super.dispose();
  }
}
