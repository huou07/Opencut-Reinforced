import 'dart:async';

import 'package:flutter/foundation.dart';

import '../project/export_profile.dart';
import '../project/project_error_message.dart';
import '../project/project_file_picker.dart';
import '../project/project_gateway.dart';
import 'export_flow.dart';

enum ExportQueueStatus { queued, running, succeeded, failed, cancelled }

class ExportQueueJob {
  ExportQueueJob({
    required this.id,
    required this.session,
    required this.projectName,
    required this.profile,
    required this.quality,
    required this.destination,
    this.shortSide,
    this.performanceProfile,
    this.preferredH264Encoder,
    this.transparentBackground,
  });

  final String id;
  final ProjectSessionHandle session;
  final String projectName;
  final ExportProfile profile;
  final ExportQuality quality;
  final String destination;
  final int? shortSide;
  final String? performanceProfile;
  final String? preferredH264Encoder;
  final bool? transparentBackground;

  ExportQueueStatus status = ExportQueueStatus.queued;
  BigInt? completed;
  BigInt? total;
  String detail = '';
  String error = '';
  String? engineJobId;
  bool cancelRequested = false;

  bool get isActive =>
      status == ExportQueueStatus.running || status == ExportQueueStatus.queued;

  double? get fraction {
    final done = completed;
    final all = total;
    if (done == null || all == null || all <= BigInt.zero) return null;
    return (done.toDouble() / all.toDouble()).clamp(0.0, 1.0);
  }

  String get stateWord => switch (status) {
    ExportQueueStatus.queued => 'queued',
    ExportQueueStatus.running => 'running',
    ExportQueueStatus.succeeded => 'succeeded',
    ExportQueueStatus.failed => 'failed',
    ExportQueueStatus.cancelled => 'cancelled',
  };

  String get summaryWords {
    if (status == ExportQueueStatus.failed) {
      return error.isEmpty ? '$projectName export failed' : error;
    }
    if (status == ExportQueueStatus.cancelled) {
      return '$projectName export cancelled';
    }
    if (status == ExportQueueStatus.queued) {
      return '$projectName · ${profile.label} · waiting';
    }
    if (status == ExportQueueStatus.succeeded) {
      return '$projectName · ${profile.label} · ${destination.split(RegExp(r'[/\\]')).last}';
    }
    if (completed != null && total != null && total! > BigInt.zero) {
      final percent = (fraction! * 100).round();
      return '$projectName · ${profile.label} · $percent%';
    }
    return detail.isEmpty ? '$projectName · ${profile.label}' : detail;
  }
}

/// A small sequential export queue over the existing single-export engine.
///
/// Jobs are isolated values (session, options, destination) and run one at a
/// time. Each job reads its own project summary/revision before starting and
/// never shares a mutable options object with another job.
class ExportQueueController extends ChangeNotifier {
  ExportQueueController({
    required this.gateway,
    required this.picker,
    required this.onProjectSummary,
  });

  final ProjectGateway gateway;
  final ProjectFilePicker picker;
  final void Function(ProjectSessionHandle session, ProjectReadModel current)
  onProjectSummary;

  final List<ExportQueueJob> _jobs = [];
  int _sequence = 0;
  bool _running = false;
  bool _disposed = false;

  List<ExportQueueJob> get jobs => List.unmodifiable(_jobs);
  bool get isRunning => _running;
  bool get hasActive => _jobs.any((job) => job.isActive);

  bool activeForSession(ProjectSessionHandle session) =>
      _jobs.any((job) => identical(job.session, session) && job.isActive);

  ExportQueueJob? jobById(String id) {
    for (final job in _jobs) {
      if (job.id == id) return job;
    }
    return null;
  }

  ExportQueueJob enqueue({
    required ProjectSessionHandle session,
    required String projectName,
    required ExportProfile profile,
    required ExportQuality quality,
    required String destination,
    int? shortSide,
    String? performanceProfile,
    String? preferredH264Encoder,
    bool? transparentBackground,
  }) {
    final job = ExportQueueJob(
      id: 'queue-${++_sequence}',
      session: session,
      projectName: projectName,
      profile: profile,
      quality: quality,
      destination: destination,
      shortSide: shortSide,
      performanceProfile: performanceProfile,
      preferredH264Encoder: preferredH264Encoder,
      transparentBackground: transparentBackground,
    );
    _jobs.add(job);
    _notify();
    unawaited(_runNext());
    return job;
  }

  /// Removes every queued job for a session that is closing, cancelling one
  /// that is already running so a closed project never keeps encoding.
  Future<void> removeForSession(ProjectSessionHandle session) async {
    final removed = _jobs
        .where((job) => identical(job.session, session))
        .toList(growable: false);
    for (final job in removed) {
      if (job.status == ExportQueueStatus.running) {
        await cancel(job.id);
      } else if (job.status == ExportQueueStatus.queued) {
        job.status = ExportQueueStatus.cancelled;
        job.error = 'Project closed before this job ran.';
      }
    }
    _jobs.removeWhere(
      (job) =>
          identical(job.session, session) &&
          !job.isActive &&
          job.status != ExportQueueStatus.running,
    );
    _notify();
  }

  Future<void> cancel(String id) async {
    final job = jobById(id);
    if (job == null) return;
    if (job.status == ExportQueueStatus.queued) {
      job.status = ExportQueueStatus.cancelled;
      job.cancelRequested = true;
      job.error = 'Cancelled before it started.';
      _notify();
      return;
    }
    if (job.status != ExportQueueStatus.running) return;
    job.cancelRequested = true;
    job.detail = 'Cancelling…';
    _notify();
    final engineJob = job.engineJobId;
    if (engineJob != null && engineJob.isNotEmpty) {
      try {
        final current = await gateway.summary(job.session);
        final result = await gateway.cancelExport(
          job.session,
          current,
          engineJob,
        );
        if (result.state == 'cancelled') {
          job.status = ExportQueueStatus.cancelled;
          job.error = 'Cancelled.';
        }
      } catch (_) {
        // The job may have finished between the request and the cancel call;
        // the poll loop will record its final state.
      }
      if (job.status == ExportQueueStatus.running) {
        _notify();
      }
    }
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  Future<void> _runNext() async {
    if (_running || _disposed) return;
    ExportQueueJob? next;
    for (final job in _jobs) {
      if (job.status == ExportQueueStatus.queued) {
        next = job;
        break;
      }
    }
    if (next == null) return;
    _running = true;
    await _runJob(next);
    _running = false;
    _notify();
    if (!_disposed) unawaited(_runNext());
  }

  Future<void> _runJob(ExportQueueJob job) async {
    job.status = ExportQueueStatus.running;
    job.detail = 'Starting export…';
    job.error = '';
    _notify();
    var publishedDestination = false;
    try {
      final current = await gateway.summary(job.session);
      onProjectSummary(job.session, current);
      if (job.cancelRequested) {
        job.status = ExportQueueStatus.cancelled;
        job.error = 'Cancelled before it started.';
        _notify();
        return;
      }
      final result = await gateway.startExport(
        job.session,
        current,
        job.destination,
        quality: job.profile.hasQualityChoice ? job.quality.wireName : null,
        shortSide: job.shortSide,
        performanceProfile: job.performanceProfile,
        preferredH264Encoder: job.preferredH264Encoder,
        profile: job.profile.wireName,
        transparentBackground: job.transparentBackground,
      );
      if (!result.succeeded) {
        job.status = job.cancelRequested
            ? ExportQueueStatus.cancelled
            : ExportQueueStatus.failed;
        final failure = result.failureMessage ?? '';
        job.error = failure.isNotEmpty ? failure : exportJobLabel(result);
        _notify();
        if (job.status == ExportQueueStatus.failed) {
          await _discard(job.destination);
        }
        return;
      }
      job.engineJobId = result.jobId;
      _applyJob(job, result);
      if (!result.isActive) {
        if (result.state == 'succeeded') {
          await _publish(job);
        } else if (result.state == 'failed' || result.state == 'cancelled') {
          if (result.state == 'cancelled') {
            job.status = ExportQueueStatus.cancelled;
          }
          await _discard(job.destination);
        }
        return;
      }
      await _pollUntilFinished(job);
    } on ProjectGatewayException catch (error) {
      job.status = job.cancelRequested
          ? ExportQueueStatus.cancelled
          : ExportQueueStatus.failed;
      job.error = projectErrorMessage(error);
      if (job.status == ExportQueueStatus.failed && !publishedDestination) {
        await _discard(job.destination);
      }
      _notify();
    } catch (_) {
      job.status = job.cancelRequested
          ? ExportQueueStatus.cancelled
          : ExportQueueStatus.failed;
      job.error = job.cancelRequested
          ? 'Cancelled.'
          : 'The queued export could not run.';
      if (job.status == ExportQueueStatus.failed && !publishedDestination) {
        await _discard(job.destination);
      }
      _notify();
    }
  }

  void _applyJob(ExportQueueJob job, ProjectExportJob result) {
    job.completed = result.progressCompleted;
    job.total = result.progressTotal;
    job.detail = exportJobLabel(result);
    if (result.detail != null && result.detail!.isNotEmpty) {
      job.detail = result.detail!;
    }
    job.engineJobId = result.jobId;
  }

  Future<void> _pollUntilFinished(ExportQueueJob job) async {
    var failures = 0;
    while (!_disposed && job.status == ExportQueueStatus.running) {
      await Future<void>.delayed(const Duration(milliseconds: 300));
      if (_disposed) return;
      if (job.cancelRequested && job.engineJobId != null) {
        // cancel() already asked the engine; keep polling for its final word.
      }
      try {
        final current = await gateway.summary(job.session);
        final status = await gateway.exportStatus(
          job.session,
          current,
          job.engineJobId!,
        );
        failures = 0;
        _applyJob(job, status);
        if (!status.succeeded || !status.isActive) {
          if (status.state == 'succeeded') {
            job.detail = 'Saving export…';
            _notify();
            await _publish(job);
          } else if (status.state == 'cancelled') {
            job.status = ExportQueueStatus.cancelled;
            job.error = 'Cancelled.';
            await _discard(job.destination);
            _notify();
          } else {
            job.status = ExportQueueStatus.failed;
            final failure = status.failureMessage ?? '';
            job.error = failure.isNotEmpty ? failure : exportJobLabel(status);
            await _discard(job.destination);
            _notify();
          }
          return;
        }
        _notify();
      } catch (_) {
        failures += 1;
        if (failures >= 5) {
          job.status = ExportQueueStatus.failed;
          job.error = 'Export status unavailable.';
          await _discard(job.destination);
          _notify();
          return;
        }
        job.detail = 'Status unavailable, retrying…';
        _notify();
      }
    }
  }

  Future<void> _publish(ExportQueueJob job) async {
    try {
      await picker.publishExportPath(job.destination);
      job.status = ExportQueueStatus.succeeded;
      job.detail = 'Export complete';
      _notify();
    } on ProjectSafStorageException catch (error) {
      job.status = ExportQueueStatus.failed;
      job.error = error.message;
      await _discard(job.destination);
      _notify();
    } catch (_) {
      job.status = ExportQueueStatus.failed;
      job.error = 'The export could not be saved to its destination.';
      await _discard(job.destination);
      _notify();
    }
  }

  Future<void> _discard(String destination) async {
    try {
      await picker.discardExportPath(destination);
    } catch (_) {}
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
