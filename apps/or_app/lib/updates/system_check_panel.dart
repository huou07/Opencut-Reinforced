import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../widgets/or_widgets.dart';
import 'machine_profile.dart';
import 'or_panel_rows.dart';
import 'system_check.dart' show HostFacts, formatBytes;

/// The machine the user is about to render on.
///
/// Live rows come from the Rust `MachineProfile` (desktop FFI, Web read-only
/// HTTP route), measured once at startup and frozen for the process. The
/// `facts` parameter keeps the original host-facts layout injectable in tests.
class SystemCheckPanel extends StatefulWidget {
  const SystemCheckPanel({super.key, this.facts, this.profile});

  /// Injected in tests so a small disk can be described without one.
  final Future<HostFacts> Function()? facts;

  /// Injected in tests or by a host that already measured this machine.
  final Future<MachineProfileData> Function()? profile;

  @override
  State<SystemCheckPanel> createState() => _SystemCheckPanelState();
}

class _SystemCheckPanelState extends State<SystemCheckPanel> {
  late final Future<HostFacts>? _facts = widget.facts?.call();
  late final Future<MachineProfileData> _profile =
      (widget.profile ?? defaultMachineProfileCache().load)();

  @override
  Widget build(BuildContext context) {
    if (_facts != null) {
      return _panel(_factsBuilder(context));
    }
    return _panel(_profileBuilder());
  }

  Widget _panel(Widget child) => OrPanel(
    key: const ValueKey('settings-system-check'),
    title: 'This machine',
    child: child,
  );

  Widget _factsBuilder(BuildContext context) => FutureBuilder<HostFacts>(
    future: _facts,
    builder: (context, snapshot) {
      if (snapshot.hasError) return _error(snapshot.error);
      final facts = snapshot.data;
      if (facts == null) return const OrLoadingLine();
      return _factsBody(facts);
    },
  );

  Widget _profileBuilder() => FutureBuilder<MachineProfileData>(
    future: _profile,
    builder: (context, snapshot) {
      if (snapshot.hasError) return _error(snapshot.error);
      final profile = snapshot.data;
      if (profile == null) return const OrLoadingLine();
      return _profileBody(profile);
    },
  );

  Widget _error(Object? error) => Text(
    'This machine could not be read: $error. The editor still works; '
    'the rows below that need it stay hidden.',
    key: const ValueKey('system-check-error'),
    style: const TextStyle(
      color: OrColors.textSecondary,
      fontSize: OrType.metadataSize,
    ),
  );

  Widget _factsBody(HostFacts facts) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Text(
        facts.summary,
        key: const ValueKey('system-check-summary'),
        style: const TextStyle(
          color: OrColors.textSecondary,
          fontSize: OrType.metadataSize,
        ),
      ),
      const SizedBox(height: OrSpacing.x2),
      _row(
        'System',
        'system-check-system',
        '${facts.platformName} · ${facts.osVersion}',
      ),
      _row('Processors', 'system-check-processors', '${facts.cpuCount}'),
      _row(
        'Memory',
        'system-check-memory',
        facts.memoryBytes == null ? 'unknown' : formatBytes(facts.memoryBytes!),
      ),
      _row(
        'Free space',
        'system-check-free space',
        facts.freeDiskBytes == null
            ? 'unknown'
            : formatBytes(facts.freeDiskBytes!),
      ),
      if (!facts.hasExportHeadroom) ...[
        const SizedBox(height: OrSpacing.x2),
        Text(
          'An export stages a copy beside the file. With less than '
          '${formatBytes(HostFacts.exportHeadroomBytes)} free, a long '
          'export may stop before it publishes. Free some space, or '
          'export a shorter range.',
          key: const ValueKey('system-check-disk-warning'),
          style: const TextStyle(
            color: OrColors.warning,
            fontSize: OrType.metadataSize,
          ),
        ),
      ],
    ],
  );

  Widget _profileBody(MachineProfileData profile) {
    final gpuList = profile.gpus.isEmpty
        ? 'none detected (software llvmpipe / CPU)'
        : profile.gpus
              .map(
                (gpu) =>
                    '${gpu.name} · ${gpu.node}'
                    '${gpu.pciBdf == null ? '' : ' · ${gpu.pciBdf}'}'
                    ' · ${gpu.accessibleRw ? 'R/W' : 'no R/W'}'
                    ' · ${gpu.discrete ? 'discrete' : 'integrated'}',
              )
              .join('\n');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          '${profile.cpuModel} · ${profile.logicalCores} threads · '
          '${formatBytes(profile.memoryBytes)} RAM',
          key: const ValueKey('system-check-summary'),
          style: const TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.metadataSize,
          ),
        ),
        const SizedBox(height: OrSpacing.x2),
        _row('CPU', 'system-check-cpu', profile.cpuSummary),
        _row('Memory', 'system-check-memory', formatBytes(profile.memoryBytes)),
        _row('GPUs', 'system-check-gpus', gpuList),
        _row(
          'Render',
          'system-check-render',
          '${profile.renderSummary} — ${profile.renderReason}',
        ),
        _row(
          'Threads',
          'system-check-threads',
          'decode ${profile.decodeThreads} · preview ${profile.previewDecodeThreads} · '
              'swscale ${profile.swscaleThreads} · PNG ${profile.pngWorkers} · '
              'audio ${profile.audioPredecodeThreads} · x264 ${profile.libx264Threads} · '
              'vp9 ${profile.libvpxThreads}',
        ),
        for (final lane in profile.encoders) _encoderRow(lane),
        _row(
          'Environment',
          'system-check-environment',
          profile.environmentSummary,
        ),
        _row('Session', 'system-check-session', profile.sessionSummary),
        _row('Sandbox', 'system-check-sandbox', profile.sandboxSummary),
        const SizedBox(height: OrSpacing.x2),
        Text(
          profile.overrides.isEmpty
              ? 'No environment override is active.'
              : 'Overrides active: ${profile.overrides.join(', ')}',
          key: const ValueKey('machine-overrides'),
          style: TextStyle(
            color: profile.overrides.isEmpty
                ? OrColors.textSecondary
                : OrColors.warning,
            fontSize: OrType.metadataSize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        const Text(
          'Applied once at startup; changing hardware or environment variables '
          'needs the app reopened.',
          key: ValueKey('machine-restart-note'),
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.metadataSize,
          ),
        ),
        for (final (index, warning) in profile.warnings.indexed) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            warning,
            key: ValueKey('system-check-warning-$index'),
            style: const TextStyle(
              color: OrColors.warning,
              fontSize: OrType.metadataSize,
            ),
          ),
        ],
      ],
    );
  }

  Widget _encoderRow(MachineEncoderLane lane) {
    final device = lane.device == null ? '' : ' · ${lane.device}';
    final kind = lane.hardware ? 'hardware' : 'software';
    final note = lane.note == null ? '' : ' — ${lane.note}';
    final label = '${lane.codec.toUpperCase()} ${lane.bitDepth}-bit';
    final value = lane.encoder == null
        ? 'unavailable — ${lane.note ?? 'not linked in this FFmpeg build'}'
        : '${lane.encoder} ($kind$device)$note';
    return _row(label, 'machine-encoder-${lane.codec}-${lane.bitDepth}', value);
  }

  Widget _row(String label, String valueKey, String value) => Padding(
    padding: const EdgeInsets.only(bottom: OrSpacing.x1),
    child: OrFactRow(
      labelWidth: 120,
      valueStyle: const TextStyle(
        color: OrColors.text,
        fontSize: OrType.bodySize,
      ),
      label: label,
      valueKey: ValueKey(valueKey),
      value: value,
    ),
  );
}
