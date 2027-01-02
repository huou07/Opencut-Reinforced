import 'dart:async';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../production/local_tts_server_manager.dart';
import '../project/local_tts_engine_gateway.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';
import '../assistant/assistant_settings.dart';
import '../support/byte_size.dart';
import 'or_panel_rows.dart';
import 'github_release.dart';
import 'resource_center.dart';

/// One surface that installs and repairs everything the app does not bundle.
///
/// The three external pieces — the Whisper engine, a local speech server and
/// the assistant harness — used to need a terminal, and each one a different
/// recipe per operating system. This panel drives the same code on every host:
/// a pinned checksummed download, a folder the user already prepared, or a
/// binary they picked. Nothing is installed silently.
class RuntimeSetupPanel extends StatefulWidget {
  const RuntimeSetupPanel({
    super.key,
    this.service = const ResourceCenterService(),
    this.manager,
    this.hostGateway,
    this.assistantInstallUrl = defaultAssistantInstallUrl,
  });

  final ResourceCenterService service;
  final LocalTtsServerManager? manager;

  /// Host-side local speech engine controls on the served page. Desktop uses
  /// [manager] because it owns the child process itself.
  final LocalTtsEngineGateway? hostGateway;
  final String assistantInstallUrl;

  @override
  State<RuntimeSetupPanel> createState() => _RuntimeSetupPanelState();
}

class _RuntimeSetupPanelState extends State<RuntimeSetupPanel> {
  late Future<RuntimeSnapshot> _runtime;
  LocalTtsServerManager get _manager =>
      widget.manager ?? LocalTtsServerManager.instance;

  String? _error;
  bool _installingSpeech = false;
  bool _removingSpeech = false;
  bool _canRemoveSpeech = false;
  int _received = 0;
  int _total = 0;
  LocalTtsEngine _engine = localTtsEngines.first;
  List<LocalTtsEngineInfo>? _hostEngines;
  String _hostEngineId = 'vieneu';
  bool _hostBusy = false;
  String? _hostError;

  LocalTtsEngineGateway? get _hostGateway => widget.hostGateway;
  bool get _hostBacked => _hostGateway != null;

  @override
  void initState() {
    super.initState();
    _runtime = widget.service.inspectRuntime();
    unawaited(_readRemovable());
    if (_hostBacked) unawaited(_loadHostEngines());
  }

  void _refresh() {
    setState(() {
      _runtime = widget.service.inspectRuntime();
    });
    unawaited(_readRemovable());
  }

  Future<void> _readRemovable() async {
    final removable = await widget.service.hasSpeechInstallRecord();
    if (!mounted) return;
    setState(() => _canRemoveSpeech = removable);
  }

  Future<void> _installSpeechRuntime() async {
    if (_installingSpeech) return;
    setState(() {
      _installingSpeech = true;
      _error = null;
      _received = 0;
      _total = 0;
    });
    try {
      await widget.service.installSpeechRuntimeForPanel(
        onProgress: (received, total) {
          if (!mounted) return;
          setState(() {
            _received = received;
            _total = total;
          });
        },
      );
      if (!mounted) return;
      _refresh();
    } on GithubReleaseException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } catch (_) {
      if (mounted) {
        setState(() => _error = 'The speech engine could not be installed.');
      }
    } finally {
      if (mounted) setState(() => _installingSpeech = false);
    }
  }

  Future<void> _addRuntimeFiles() async {
    try {
      final folder = await widget.service.chooseRuntimeDirectory();
      if (folder == null || folder.isEmpty) return;
      await widget.service.addSpeechRuntimeFilesForPanel(folder);
      if (!mounted) return;
      _refresh();
    } on GithubReleaseException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } catch (_) {
      if (mounted) {
        setState(() => _error = 'Those runtime files could not be copied.');
      }
    }
  }

  Future<void> _chooseHarness() async {
    try {
      final path = await widget.service.chooseHarnessExecutable();
      if (path == null || path.isEmpty) return;
      await widget.service.saveHarnessPath(path);
      if (!mounted) return;
      _refresh();
    } on GithubReleaseException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } catch (_) {
      if (mounted) setState(() => _error = 'That harness could not be saved.');
    }
  }

  Future<void> _openUrl(String url) async {
    try {
      await widget.service.openUrl(url);
    } on GithubReleaseException catch (error) {
      if (mounted) setState(() => _error = error.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    return OrPanel(
      key: const ValueKey('settings-external-tools'),
      title: 'External tools',
      trailing: const OrBadge('Optional'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text(
            'The editor, captions and exports work without these. Install one '
            'here instead of in a terminal; each step is shown before it runs.',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
            ),
          ),
          const SizedBox(height: OrSpacing.x3),
          FutureBuilder<RuntimeSnapshot>(
            future: _runtime,
            builder: (context, snapshot) =>
                _speechRuntimeSection(snapshot.data),
          ),
          const Divider(height: OrSpacing.x5),
          _harnessSection(),
          const Divider(height: OrSpacing.x5),
          if (_hostBacked) _hostVoiceServerSection() else _voiceServerSection(),
          if (_error != null) ...[
            const SizedBox(height: OrSpacing.x3),
            Text(
              _error!,
              key: const ValueKey('tools-error'),
              style: const TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ],
        ],
      ),
    );
  }

  Future<void> _removeSpeechRuntime() async {
    if (_removingSpeech) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Remove the speech engine?'),
        content: const Text(
          'Only the files this setup installed are removed. Captions and '
          'speech-to-text stop working until you install them again, and any '
          'voiceover recordings you already made stay in their projects.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('tools-speech-remove-confirm'),
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() {
      _removingSpeech = true;
      _error = null;
    });
    try {
      final removed = await widget.service.removeSpeechRuntime();
      if (!mounted) return;
      _refresh();
      OrSnackBar.show(
        context,
        removed == 1
            ? 'Removed 1 file the setup installed.'
            : 'Removed $removed files the setup installed.',
      );
    } on GithubReleaseException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } catch (_) {
      if (mounted) {
        setState(
          () => _error =
              'The installed files could not be removed. '
              'Nothing else in the folder was touched.',
        );
      }
    } finally {
      if (mounted) setState(() => _removingSpeech = false);
    }
  }

  Widget _speechRuntimeSection(RuntimeSnapshot? runtime) {
    final ready = runtime?.speechRuntime ?? false;
    final engineInstalled = runtime?.whisperEngine ?? false;
    final detail = ready
        ? 'The Whisper engine and its adapter are installed.'
        : runtime != null && runtime.whisperEngine && !runtime.whisperProvider
        ? 'The Whisper engine is installed; the adapter that feeds captions '
              'is missing.'
        : runtime != null && !runtime.whisperEngine && runtime.whisperProvider
        ? 'The adapter is installed; the Whisper engine itself is missing.'
        : 'Not installed. Captions and speech-to-text need both files.';
    return OrIconRow(
      icon: Icons.record_voice_over_outlined,
      title: 'Speech runtime',
      detail: detail,
      action: Column(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (_installingSpeech) ...[
            SizedBox(
              width: 160,
              child: LinearProgressIndicator(
                value: _total > 0 ? _received / _total : null,
              ),
            ),
            const SizedBox(height: OrSpacing.x1),
            Text(
              transferProgressLabel(received: _received, total: _total),
              style: const TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ] else
            Wrap(
              spacing: OrSpacing.x2,
              runSpacing: OrSpacing.x2,
              alignment: WrapAlignment.end,
              children: [
                // Installing again would download the same engine over an
                // engine that is already on disk, and a recorded copy has to
                // stay removable even when the adapter it needs is missing —
                // otherwise the panel offers the same download forever and the
                // files this setup wrote can never be taken back.
                if (!ready && !_canRemoveSpeech && !engineInstalled)
                  FilledButton.icon(
                    key: const ValueKey('tools-speech-install'),
                    onPressed: _installSpeechRuntime,
                    icon: const Icon(Icons.download_outlined, size: 16),
                    label: const Text('Install engine'),
                  ),
                if (_canRemoveSpeech)
                  TextButton.icon(
                    key: const ValueKey('tools-speech-remove'),
                    onPressed: _removingSpeech ? null : _removeSpeechRuntime,
                    icon: _removingSpeech
                        ? const SizedBox(
                            width: 14,
                            height: 14,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.delete_outline, size: 16),
                    label: const Text('Remove copy'),
                  ),
                OutlinedButton.icon(
                  key: const ValueKey('tools-speech-add-files'),
                  onPressed: _addRuntimeFiles,
                  icon: const Icon(Icons.folder_open_outlined, size: 16),
                  label: const Text('Use files…'),
                ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _harnessSection() {
    return FutureBuilder<RuntimeSnapshot>(
      future: _runtime,
      builder: (context, snapshot) {
        final path = snapshot.data?.assistantPath;
        return OrIconRow(
          icon: Icons.auto_awesome_outlined,
          title: 'Assistant harness',
          detail: path == null
              ? 'Not detected on this machine. The AI panel needs a harness '
                    'running over ACP.'
              : 'Detected at $path',
          action: Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x2,
            alignment: WrapAlignment.end,
            children: [
              OutlinedButton.icon(
                key: const ValueKey('tools-harness-detect'),
                onPressed: _refresh,
                icon: const Icon(Icons.refresh_outlined, size: 16),
                label: const Text('Detect again'),
              ),
              OutlinedButton.icon(
                key: const ValueKey('tools-harness-choose'),
                onPressed: _chooseHarness,
                icon: const Icon(Icons.terminal_outlined, size: 16),
                label: const Text('Choose…'),
              ),
              OutlinedButton.icon(
                key: const ValueKey('tools-harness-get'),
                onPressed: () => _openUrl(widget.assistantInstallUrl),
                icon: const Icon(Icons.open_in_new_outlined, size: 16),
                label: const Text('Get harness'),
              ),
            ],
          ),
        );
      },
    );
  }

  LocalTtsEngineInfo? _hostEngineInfo() {
    final engines = _hostEngines;
    if (engines == null || engines.isEmpty) return null;
    for (final engine in engines) {
      if (engine.id == _hostEngineId) return engine;
    }
    return engines.first;
  }

  void _applyHostEngines(List<LocalTtsEngineInfo> engines) {
    if (!mounted) return;
    setState(() {
      _hostEngines = engines;
      if (engines.isNotEmpty &&
          !engines.any((engine) => engine.id == _hostEngineId)) {
        _hostEngineId = engines.first.id;
      }
    });
  }

  Future<void> _loadHostEngines() async {
    final gateway = _hostGateway;
    if (gateway == null) return;
    try {
      final engines = await gateway.fetchLocalTtsEngines();
      if (!mounted) return;
      setState(() {
        _hostEngines = engines;
        _hostError = null;
      });
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _hostError = projectErrorMessage(error));
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _hostError =
              'The local speech engines could not be loaded: $error',
        );
      }
    }
  }

  Future<void> _installHostEngine() async {
    final gateway = _hostGateway;
    if (gateway == null || _hostBusy) return;
    setState(() {
      _hostBusy = true;
      _hostError = null;
    });
    try {
      _applyHostEngines(await gateway.installLocalTtsEngine(_hostEngineId));
      for (var attempt = 0; attempt < 900; attempt++) {
        final engine = _hostEngineInfo();
        if (engine == null || !engine.installing) break;
        await Future<void>.delayed(const Duration(seconds: 2));
        if (!mounted) return;
        _applyHostEngines(await gateway.fetchLocalTtsEngines());
      }
      final engine = _hostEngineInfo();
      if (engine != null && engine.installing) {
        if (mounted) {
          setState(() => _hostError = 'The engine is still installing.');
        }
      } else if (engine != null && engine.installError != null) {
        if (mounted) setState(() => _hostError = engine.installError);
      }
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _hostError = projectErrorMessage(error));
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _hostError =
              'The local speech engine could not be installed: $error',
        );
      }
    } finally {
      if (mounted) setState(() => _hostBusy = false);
    }
  }

  Future<void> _startHostEngine() async {
    final gateway = _hostGateway;
    if (gateway == null || _hostBusy) return;
    setState(() {
      _hostBusy = true;
      _hostError = null;
    });
    try {
      _applyHostEngines(await gateway.startLocalTtsEngine(_hostEngineId));
      for (var attempt = 0; attempt < 180; attempt++) {
        final engine = _hostEngineInfo();
        if (engine == null || engine.error != null) break;
        if (engine.healthy) break;
        await Future<void>.delayed(const Duration(seconds: 1));
        if (!mounted) return;
        _applyHostEngines(await gateway.fetchLocalTtsEngines());
      }
      final engine = _hostEngineInfo();
      if (engine != null && engine.error != null) {
        if (mounted) setState(() => _hostError = engine.error);
      } else if (engine != null && !engine.healthy) {
        if (mounted) {
          setState(() {
            _hostError =
                'The local speech server did not become ready in time.';
          });
        }
      }
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _hostError = projectErrorMessage(error));
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _hostError =
              'The local speech engine could not be started: $error',
        );
      }
    } finally {
      if (mounted) setState(() => _hostBusy = false);
    }
  }

  Future<void> _stopHostEngine() async {
    final gateway = _hostGateway;
    if (gateway == null || _hostBusy) return;
    setState(() {
      _hostBusy = true;
      _hostError = null;
    });
    try {
      _applyHostEngines(await gateway.stopLocalTtsEngine(_hostEngineId));
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _hostError = projectErrorMessage(error));
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _hostError =
              'The local speech engine could not be stopped: $error',
        );
      }
    } finally {
      if (mounted) setState(() => _hostBusy = false);
    }
  }

  Widget _hostVoiceServerSection() {
    final engine = _hostEngineInfo();
    final installed = engine?.installed ?? false;
    final running = engine?.running ?? false;
    final busy = _hostBusy || (engine?.installing ?? false);
    final healthy = engine?.healthy ?? false;
    final error = _hostError ?? engine?.installError ?? engine?.error;
    final log = engine?.logTail ?? '';
    final description =
        engine?.description ??
        'OpenAI-compatible Vietnamese speech with voice cloning. Downloads the '
            'engine on first use; no account or key.';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Icon(
              Icons.graphic_eq_outlined,
              size: 18,
              color: OrColors.textSecondary,
            ),
            const SizedBox(width: OrSpacing.x3),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const Text(
                    'Local speech server',
                    style: TextStyle(
                      fontSize: OrType.metadataSize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    description,
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataCompactSize,
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x2),
        DropdownButtonFormField<String>(
          key: const ValueKey('tools-tts-engine'),
          isExpanded: true,
          initialValue: engine?.id ?? _hostEngineId,
          decoration: const InputDecoration(labelText: 'Engine', isDense: true),
          items: [
            for (final option in localTtsEngines)
              DropdownMenuItem(value: option.id, child: Text(option.label)),
          ],
          onChanged: busy
              ? null
              : (value) {
                  if (value == null) return;
                  setState(() => _hostEngineId = value);
                },
        ),
        const SizedBox(height: OrSpacing.x2),
        Wrap(
          spacing: OrSpacing.x2,
          runSpacing: OrSpacing.x2,
          children: [
            if (engine?.installable ?? true)
              OutlinedButton.icon(
                key: const ValueKey('tools-tts-install'),
                onPressed: busy || running || installed
                    ? null
                    : _installHostEngine,
                icon: const Icon(Icons.download_outlined, size: 16),
                label: const Text('Install engine'),
              ),
            FilledButton.icon(
              key: const ValueKey('tools-tts-start'),
              onPressed: busy || running ? null : _startHostEngine,
              icon: const Icon(Icons.play_arrow_outlined, size: 16),
              label: const Text('Start server'),
            ),
            OutlinedButton.icon(
              key: const ValueKey('tools-tts-stop'),
              onPressed: running && !_hostBusy ? _stopHostEngine : null,
              icon: const Icon(Icons.stop_outlined, size: 16),
              label: const Text('Stop'),
            ),
          ],
        ),
        if (healthy)
          const Padding(
            padding: EdgeInsets.only(top: OrSpacing.x2),
            child: Text(
              'The local speech server is running.',
              style: TextStyle(
                color: OrColors.success,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ),
        if (error != null) ...[
          const SizedBox(height: OrSpacing.x2),
          Text(
            error,
            key: const ValueKey('tools-tts-error'),
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataCompactSize,
            ),
          ),
        ],
        if (log.isNotEmpty) ...[
          const SizedBox(height: OrSpacing.x2),
          Container(
            key: const ValueKey('tools-tts-log'),
            constraints: const BoxConstraints(maxHeight: 160),
            padding: const EdgeInsets.all(OrSpacing.x2),
            decoration: BoxDecoration(
              border: Border.all(color: OrColors.border),
              borderRadius: BorderRadius.circular(OrRadii.small),
            ),
            child: SingleChildScrollView(
              child: SelectableText(
                log,
                style: const TextStyle(
                  fontFamily: 'monospace',
                  fontSize: OrType.metadataCompactSize,
                  color: OrColors.textSecondary,
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }

  Widget _voiceServerSection() {
    return AnimatedBuilder(
      animation: _manager,
      builder: (context, _) {
        final manager = _manager;
        final engine = _engine;
        final running = manager.running;
        final busy = manager.busy;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Icon(
                  Icons.graphic_eq_outlined,
                  size: 18,
                  color: OrColors.textSecondary,
                ),
                const SizedBox(width: OrSpacing.x3),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text(
                        'Local speech server',
                        style: TextStyle(
                          fontSize: OrType.metadataSize,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        engine.description,
                        style: const TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.metadataCompactSize,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
            const SizedBox(height: OrSpacing.x2),
            DropdownButtonFormField<String>(
              key: const ValueKey('tools-tts-engine'),
              // Without this the field is as wide as its widest item, and
              // "Custom OpenAI-compatible server" at a 200 % text setting is 891
              // px wider than the 230 px it was given (measured 2026-12-07).
              isExpanded: true,
              initialValue: engine.id,
              decoration: const InputDecoration(
                labelText: 'Engine',
                isDense: true,
              ),
              items: [
                for (final option in localTtsEngines)
                  DropdownMenuItem(value: option.id, child: Text(option.label)),
              ],
              onChanged: busy
                  ? null
                  : (value) {
                      if (value == null) return;
                      setState(() {
                        _engine = localTtsEngines.firstWhere(
                          (option) => option.id == value,
                        );
                      });
                      manager.selectEngine(value);
                    },
            ),
            const SizedBox(height: OrSpacing.x2),
            Wrap(
              spacing: OrSpacing.x2,
              runSpacing: OrSpacing.x2,
              children: [
                if (engine.installable)
                  OutlinedButton.icon(
                    key: const ValueKey('tools-tts-install'),
                    onPressed: busy || running
                        ? null
                        : () => manager.install(engine),
                    icon: const Icon(Icons.download_outlined, size: 16),
                    label: const Text('Install engine'),
                  ),
                FilledButton.icon(
                  key: const ValueKey('tools-tts-start'),
                  onPressed: busy || running
                      ? null
                      : () => manager.start(engine),
                  icon: const Icon(Icons.play_arrow_outlined, size: 16),
                  label: const Text('Start server'),
                ),
                OutlinedButton.icon(
                  key: const ValueKey('tools-tts-stop'),
                  onPressed: running ? manager.stop : null,
                  icon: const Icon(Icons.stop_outlined, size: 16),
                  label: const Text('Stop'),
                ),
              ],
            ),
            if (manager.error != null) ...[
              const SizedBox(height: OrSpacing.x2),
              Text(
                manager.error!,
                key: const ValueKey('tools-tts-error'),
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataCompactSize,
                ),
              ),
            ],
            if (manager.log.isNotEmpty) ...[
              const SizedBox(height: OrSpacing.x2),
              Container(
                key: const ValueKey('tools-tts-log'),
                constraints: const BoxConstraints(maxHeight: 160),
                padding: const EdgeInsets.all(OrSpacing.x2),
                decoration: BoxDecoration(
                  border: Border.all(color: OrColors.border),
                  borderRadius: BorderRadius.circular(OrRadii.small),
                ),
                child: SingleChildScrollView(
                  child: SelectableText(
                    manager.logTail,
                    style: const TextStyle(
                      fontFamily: 'monospace',
                      fontSize: OrType.metadataCompactSize,
                      color: OrColors.textSecondary,
                    ),
                  ),
                ),
              ),
            ],
          ],
        );
      },
    );
  }
}
