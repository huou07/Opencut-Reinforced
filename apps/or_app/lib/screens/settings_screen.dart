import 'dart:async';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import '../core_gateway.dart';
import '../design/or_colors.dart';
import '../design/or_typography.dart';
import '../design/or_spacing.dart';
import '../production/cloud_voice_settings_panel.dart';
import '../production/editor_settings.dart';
import '../production/editor_settings_factory.dart';
import '../production/narration_settings.dart';
import '../production/narration_settings_dialog.dart';
import '../assistant/assistant_controller.dart';
import '../assistant/assistant_settings_dialog.dart';
import '../assistant/assistant_settings.dart';
import '../project/ai_models.dart';
import '../project/local_tts_engine_gateway.dart';
import '../project/project_gateway.dart';
import '../support/web_audio_quality.dart';
import '../support/web_build_tag.dart';
import '../support/web_cache_limit.dart';
import '../support/web_preview_cache.dart';
import '../support/web_low_data.dart';
import '../support/web_preview_quality.dart';
import '../project/export_capability.dart';
import '../updates/export_capability_panel.dart';
import '../updates/performance_panel.dart';
import '../updates/system_check_panel.dart';
import '../updates/resource_center_panel.dart';
import '../updates/ai_models_panel.dart';
import '../updates/external_tools_panel.dart';
import '../updates/runtime_setup_panel.dart';
import '../widgets/or_widgets.dart';
import 'web_surface_panel.dart';

enum SettingsSection {
  resources,
  performance,
  assistant,
  appearance,
  general,
  advanced,
}

typedef _Diagnostics = ({
  AppInfo appInfo,
  HealthStatus health,
  List<Capability> capabilities,
});

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({
    super.key,
    required this.gateway,
    required this.project,
    required this.onCopyDescriptor,
    required this.onOpenEditorPreview,
    this.editorSettingsStore,
    this.exportCapabilityCache,
    this.narrationSettingsStore,
    this.initialSection = SettingsSection.appearance,
    this.onManageSpeechModels,
    this.assistant,
    this.pickCompanionInput,
    this.onImportCompanionOutput,
    this.pickModelFile,
    this.projectGateway,
    this.session,
  });

  final CoreGateway gateway;
  final ProjectReadModel? project;

  /// The gateway that owns the embedded web surface, or null when this screen is
  /// built in a test that has no project plumbing.
  final ProjectGateway? projectGateway;

  /// The session a browser would be served, or null when no project is open.
  ///
  /// The Settings row starts and stops a server over this session; it never names
  /// a project of its own.
  final ProjectSessionHandle? session;

  /// The window's one store for editor preferences.
  ///
  /// Every surface that reads or writes this file shares this instance, so a
  /// value saved here is the value the editor starts from when it is shown
  /// again; a private store per screen would put two copies of one file behind
  /// one window.
  final EditorSettingsStore? editorSettingsStore;

  /// The window's one measured export-capability cache. Passing the shell's
  /// instance keeps Settings from re-probing the encoder every time the panel
  /// is rebuilt; null falls back to a private cache (tests).
  final ExportCapabilityCache? exportCapabilityCache;

  /// The window's one store for narration preferences.
  ///
  /// Injected so a test can point it at a directory it owns; the app leaves it
  /// null and gets the store that reads the real file.
  final NarrationSettingsStore? narrationSettingsStore;
  final VoidCallback onCopyDescriptor;
  final VoidCallback onOpenEditorPreview;
  final SettingsSection initialSection;
  final VoidCallback? onManageSpeechModels;

  /// The live assistant controller, so Settings can open its dialog instead of
  /// making the user find the panel first.
  final AssistantController? assistant;

  /// The file dialog a companion job uses when it cannot start without a file.
  ///
  /// Null on a host with no picker; the companion row then says so rather than
  /// offering a button that could never finish.
  final Future<String?> Function(String label, List<String> extensions)?
  pickCompanionInput;

  /// Picks the ONNX file for an optional local AI model on this host.
  final Future<String?> Function()? pickModelFile;

  /// Imports a companion job's finished output and places it on the timeline.
  ///
  /// Null when no project is open: a render still runs and its path is shown, but
  /// there is nothing to add it to.
  final Future<void> Function(String path)? onImportCompanionOutput;

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends State<SettingsScreen> {
  SettingsSection _selected = SettingsSection.appearance;
  late Future<_Diagnostics> _diagnostics = _loadDiagnostics();
  late final NarrationSettingsStore _narrationStore =
      widget.narrationSettingsStore ?? NarrationSettingsStore();
  late final EditorSettingsStore _editorStore =
      widget.editorSettingsStore ?? defaultEditorSettingsStore();
  NarrationSettings? _narration;
  EditorSettings _editorSettings = const EditorSettings();
  PreviewCacheUsage? _remoteCacheUsage;
  bool _clearingRemoteCache = false;

  @override
  void initState() {
    super.initState();
    _selected = widget.initialSection;
    _loadNarration();
    _loadEditorSettings();
    if (kIsWeb) unawaited(_refreshRemoteCacheUsage());
  }

  Future<void> _refreshRemoteCacheUsage() async {
    final gateway = widget.projectGateway;
    if (gateway == null || gateway is! ProjectRemoteCacheGateway) return;
    final cacheGateway = gateway as ProjectRemoteCacheGateway;
    try {
      final usage = await cacheGateway.remoteCacheUsage();
      if (mounted) setState(() => _remoteCacheUsage = usage);
    } catch (_) {
      // Usage is a diagnostic row; a transient read failure leaves the last value.
    }
  }

  Future<void> _clearRemoteCache() async {
    final gateway = widget.projectGateway;
    if (gateway == null ||
        gateway is! ProjectRemoteCacheGateway ||
        _clearingRemoteCache) {
      return;
    }
    final cacheGateway = gateway as ProjectRemoteCacheGateway;
    setState(() => _clearingRemoteCache = true);
    try {
      await cacheGateway.clearRemoteCache();
      await _refreshRemoteCacheUsage();
      if (mounted) {
        OrSnackBar.show(context, 'Remote preview cache cleared.');
      }
    } catch (_) {
      if (mounted) {
        OrSnackBar.show(context, 'The remote cache could not be cleared.');
      }
    } finally {
      if (mounted) setState(() => _clearingRemoteCache = false);
    }
  }

  Future<void> _loadEditorSettings() async {
    final settings = await _editorStore.load();
    if (mounted) setState(() => _editorSettings = settings);
  }

  Future<void> _loadNarration() async {
    final settings = await _narrationStore.load();
    if (mounted) setState(() => _narration = settings);
  }

  /// Saves a change to the narration preferences, not a whole copy of them.
  ///
  /// The voiceover dialog and the installed agent tools write the same file, so
  /// the value this screen read when it opened is not what the file holds now.
  /// [NarrationSettingsStore.update] applies the change to the file's value.
  Future<void> _saveNarration(
    NarrationSettings Function(NarrationSettings current) change,
  ) async {
    setState(
      () => _narration = change(_narration ?? const NarrationSettings()),
    );
    try {
      final saved = await _narrationStore.update(change);
      if (mounted) setState(() => _narration = saved);
    } catch (_) {
      if (mounted) {
        OrSnackBar.show(context, 'The narration settings could not be saved.');
      }
    }
  }

  /// Applies a change to the editor preferences, not a whole copy of them.
  ///
  /// The editor and the Performance panel write the same file, so the value
  /// this screen read when it opened is not what the file holds now.
  /// [EditorSettingsStore.update] applies the change to the file's value.
  Future<void> _saveEditor(EditorSettingsChange change) async {
    setState(() => _editorSettings = change(_editorSettings));
    try {
      final saved = await _editorStore.update(change);
      if (mounted) setState(() => _editorSettings = saved);
    } catch (_) {
      if (mounted) {
        OrSnackBar.show(context, 'The editor preference could not be saved.');
      }
    }
  }

  Future<void> _setShowInspector(bool show) =>
      _saveEditor((current) => current.copyWith(showInspector: show));

  /// The voice surface is app-level, so it is reachable without an open
  /// project; the same file is what `tools/voiceover.mjs` follows.
  Future<void> _chooseNarrationVoice() async {
    final current = _narration ?? await _narrationStore.load();
    if (!mounted) return;
    final chosen = await showDialog<NarrationSettings>(
      context: context,
      builder: (context) => NarrationSettingsDialog(initial: current),
    );
    if (!mounted || chosen == null) return;
    setState(() => _narration = chosen);
  }

  /// Bounded: a probe that never answers used to leave the diagnostics
  /// spinner animating for the rest of the session, which also made the whole
  /// screen impossible to settle for automation.
  Future<_Diagnostics> _loadDiagnostics() async {
    try {
      final (appInfo, health, capabilities) = await (
        widget.gateway.appInfo(),
        widget.gateway.health(),
        widget.gateway.capabilities(),
      ).wait.timeout(const Duration(seconds: 5));
      return (appInfo: appInfo, health: health, capabilities: capabilities);
    } on TimeoutException {
      throw StateError('The Rust core diagnostics did not answer in time.');
    }
  }

  @override
  Widget build(BuildContext context) {
    return OrPageLayout(
      // The resources section is taller than the viewport once the companion
      // catalog is expanded, so the page names its scroll view.
      scrollKey: const ValueKey('settings-scroll'),
      title: 'Settings',
      subtitle: 'Application preferences and developer information',
      child: LayoutBuilder(
        builder: (context, constraints) {
          final compact = OrBreakpoints.isCompact(constraints.maxWidth);
          final navigation = compact
              ? SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  child: Row(
                    children: [
                      for (final section in SettingsSection.values)
                        Padding(
                          padding: const EdgeInsets.only(right: OrSpacing.x2),
                          child: _SectionButton(
                            section: section,
                            selected: section == _selected,
                            onTap: () => setState(() => _selected = section),
                            compact: true,
                          ),
                        ),
                    ],
                  ),
                )
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final section in SettingsSection.values)
                      Padding(
                        padding: const EdgeInsets.only(bottom: OrSpacing.x2),
                        child: _SectionButton(
                          section: section,
                          selected: section == _selected,
                          onTap: () => setState(() => _selected = section),
                        ),
                      ),
                  ],
                );

          final content = _sectionContent();
          if (compact) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                navigation,
                const SizedBox(height: OrSpacing.x3),
                content,
              ],
            );
          }

          return Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SizedBox(width: 184, child: navigation),
              const SizedBox(width: OrSpacing.x3),
              Expanded(child: content),
            ],
          );
        },
      ),
    );
  }

  Widget _sectionContent() => switch (_selected) {
    SettingsSection.resources => _resourcesSection(),
    SettingsSection.performance => _performanceSection(),
    SettingsSection.assistant => _assistantSection(),
    SettingsSection.appearance => _appearanceSection(),
    SettingsSection.general => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _generalSection(),
        if (widget.projectGateway != null) ...[
          const SizedBox(height: OrSpacing.x3),
          WebSurfacePanel(
            gateway: widget.projectGateway!,
            session: widget.session,
            preferredPort: _editorSettings.remoteWebPort,
            onPreferenceChanged: ({required start, required port}) {
              // Written through the store's own update so a concurrent write
              // from another surface is not overwritten by a stale copy.
              unawaited(
                _editorStore.update(
                  (current) => current.copyWith(
                    remoteWebAutoStart: start,
                    remoteWebPort: port,
                  ),
                ),
              );
            },
          ),
        ],
        const SizedBox(height: OrSpacing.x3),
        _editorPanel(),
      ],
    ),
    SettingsSection.advanced => _advancedSection(),
  };

  Widget _performanceSection() => PerformancePanel(
    gateway: widget.gateway,
    settings: _editorSettings,
    onSettingsChanged: _saveEditor,
  );

  Widget _resourcesSection() {
    return FutureBuilder<_Diagnostics>(
      future: _diagnostics,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const OrPanel(
            key: ValueKey('settings-resources'),
            title: 'Resources & updates',
            child: Row(
              children: [
                SizedBox.square(
                  dimension: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
                SizedBox(width: OrSpacing.x3),
                // The sentence takes the rest of the row rather than its own
                // natural width: a `Row` lays a non-flex child out with
                // `maxWidth: infinity`, so at a 200 % text setting this line was
                // drawn 2 270 px past a 254 px panel (measured 2026-12-07) —
                // visible as a warning stripe while the installation was read.
                Flexible(child: Text('Reading this installation…')),
              ],
            ),
          );
        }
        final version = snapshot.data?.appInfo.version ?? 'unknown';
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ResourceCenterPanel(
              currentVersion: version,
              onManageSpeechModels: widget.onManageSpeechModels,
            ),
            if (widget.projectGateway
                case final ProjectAiModelGateway models) ...[
              const SizedBox(height: OrSpacing.x3),
              AiModelsPanel(gateway: models, pickFile: widget.pickModelFile),
            ],
            const SizedBox(height: OrSpacing.x3),
            const SystemCheckPanel(),
            const SizedBox(height: OrSpacing.x3),
            ExportCapabilityPanel(capability: widget.exportCapabilityCache),
            const SizedBox(height: OrSpacing.x3),
            ExternalToolsPanel(
              pickJobInput: widget.pickCompanionInput == null
                  ? null
                  : (tool) => widget.pickCompanionInput!(
                      tool.jobInputLabel ?? 'input',
                      tool.jobInputExtensions,
                    ),
              onJobOutput: widget.onImportCompanionOutput,
            ),
            const SizedBox(height: OrSpacing.x3),
            RuntimeSetupPanel(
              hostGateway: widget.projectGateway is LocalTtsEngineGateway
                  ? widget.projectGateway! as LocalTtsEngineGateway
                  : null,
            ),
          ],
        );
      },
    );
  }

  Widget _assistantSection() {
    final assistant = widget.assistant;
    return OrPanel(
      key: const ValueKey('settings-assistant'),
      title: 'Assistant',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'The AI panel starts an ACP harness installed on this computer: '
            'DeepSeek Harness, Claude Code, Codex, OpenCode, Antigravity, Pi '
            'or a custom command. Harness choice, detection and the workspace '
            'live in the panel settings.',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
            ),
          ),
          const SizedBox(height: OrSpacing.x3),
          if (assistant == null)
            const Text(
              'Open a project to change the assistant harness.',
              key: ValueKey('settings-assistant-unavailable'),
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            )
          else
            ListenableBuilder(
              listenable: assistant,
              builder: (context, _) {
                final label = assistant.harnessLabel.isEmpty
                    ? assistant.settings.harnessKind.label
                    : assistant.harnessLabel;
                final path = assistant.harnessPath ?? 'No harness started yet.';
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      label,
                      key: const ValueKey('settings-assistant-harness'),
                      style: const TextStyle(
                        color: OrColors.text,
                        fontSize: OrType.metadataSize,
                        fontWeight: FontWeight.w500,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Text(
                      path,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x3),
                    OutlinedButton(
                      key: const ValueKey('settings-assistant-open'),
                      onPressed: () => showAssistantSettingsDialog(
                        context: context,
                        controller: assistant,
                      ),
                      child: const Text('Assistant settings…'),
                    ),
                  ],
                );
              },
            ),
        ],
      ),
    );
  }

  Widget _appearanceSection() {
    const swatches = [
      OrColors.background,
      OrColors.backgroundRaised,
      OrColors.surface,
      OrColors.border,
      OrColors.text,
      OrColors.selection,
    ];

    return OrPanel(
      key: const ValueKey('settings-appearance'),
      title: 'Appearance',
      trailing: const OrBadge('Active'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'Focused Monochrome',
            style: TextStyle(
              fontSize: OrType.sectionTitleSize,
              fontWeight: FontWeight.w600,
            ),
          ),
          const SizedBox(height: OrSpacing.x2),
          const Text(
            'The built-in appearance for this Developer Preview.',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
            ),
          ),
          const SizedBox(height: OrSpacing.x4),
          Wrap(
            spacing: OrSpacing.x2,
            children: [
              for (final color in swatches)
                Tooltip(
                  message:
                      '#${color.toARGB32().toRadixString(16).substring(2).toUpperCase()}',
                  child: Container(
                    width: 28,
                    height: 28,
                    decoration: BoxDecoration(
                      color: color,
                      border: Border.all(color: OrColors.borderStrong),
                      borderRadius: BorderRadius.circular(OrRadii.small),
                    ),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _generalSection() {
    final narration = _narration;
    final voice = narration == null || narration.voice.isEmpty
        ? 'Automatic: the first installed Vietnamese voice on this device'
        : '${narration.voice} (${narration.locale}) · ${narration.rate} wpm · ${narration.gapMs} ms gap';
    return OrPanel(
      key: const ValueKey('settings-general'),
      title: 'Narration',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'The voice the Audio tool and the assistant use for offline '
            'narration. The choice is saved for this device; no audio or text '
            'leaves the machine.',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
            ),
          ),
          const SizedBox(height: OrSpacing.x3),
          Text(
            voice,
            key: const ValueKey('settings-narration-voice-summary'),
            style: const TextStyle(fontSize: OrType.metadataSize),
          ),
          const SizedBox(height: OrSpacing.x2),
          OutlinedButton.icon(
            key: const ValueKey('settings-choose-narration-voice'),
            onPressed: _chooseNarrationVoice,
            icon: const Icon(Icons.record_voice_over_outlined, size: 16),
            label: const Text('Choose voice…'),
          ),
          const Divider(height: OrSpacing.x6),
          Text(
            'CLOUD VOICES',
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w600,
            ),
          ),
          const SizedBox(height: OrSpacing.x2),
          CloudVoiceSettingsPanel(
            settings: narration ?? const NarrationSettings(),
            onAzureRegionChanged: (region) => unawaited(
              _saveNarration(
                (current) => current.copyWith(azureRegion: region),
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// The switches that change the editor itself live with the editor, not
  /// inside the narration panel they used to trail: a preference is easier to
  /// find under the name of the thing it changes.
  Widget _editorPanel() {
    return OrPanel(
      key: const ValueKey('settings-editor'),
      title: 'Editor',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Material(
            type: MaterialType.transparency,
            child: SwitchListTile(
              key: const ValueKey('settings-guided-mode'),
              contentPadding: EdgeInsets.zero,
              title: const Text('Guided mode'),
              subtitle: const Text(
                'The editor names the next useful step and the export dialog '
                'asks what the file is for instead of which codec to use. '
                'Every advanced control stays available.',
              ),
              value: _editorSettings.simpleMode,
              onChanged: (value) => unawaited(
                _saveEditor((current) => current.copyWith(simpleMode: value)),
              ),
            ),
          ),
          Material(
            type: MaterialType.transparency,
            child: SwitchListTile(
              key: const ValueKey('settings-next-step-tips'),
              contentPadding: EdgeInsets.zero,
              title: const Text('Next-step tips'),
              subtitle: const Text(
                'The row above the timeline that suggests the next action. '
                'Turning it off keeps the rest of guided mode.',
              ),
              value: !_editorSettings.tipsDismissed,
              onChanged: _editorSettings.simpleMode
                  ? (value) => unawaited(
                      _saveEditor(
                        (current) => current.copyWith(tipsDismissed: !value),
                      ),
                    )
                  : null,
            ),
          ),
          Material(
            type: MaterialType.transparency,
            child: SwitchListTile(
              key: const ValueKey('settings-composition-guides'),
              contentPadding: EdgeInsets.zero,
              title: const Text('Composition guides'),
              subtitle: const Text(
                'Title and action safe areas, thirds and the centre mark over '
                'the viewer. Guides are a preview aid and never exported.',
              ),
              value: _editorSettings.showGuides,
              onChanged: (value) => unawaited(
                _saveEditor((current) => current.copyWith(showGuides: value)),
              ),
            ),
          ),
          Material(
            type: MaterialType.transparency,
            child: SwitchListTile(
              key: const ValueKey('settings-show-inspector'),
              contentPadding: EdgeInsets.zero,
              title: const Text('Show inspector panel'),
              subtitle: const Text(
                'Advanced clip settings. The timeline toolbar and clip dialogs '
                'carry the frequent controls, so the tab starts hidden.',
              ),
              value: _editorSettings.showInspector,
              onChanged: _setShowInspector,
            ),
          ),
          if (kIsWeb) ...[
            ListenableBuilder(
              listenable: webPreviewQuality(),
              builder: (context, _) {
                final selected = webPreviewQuality().preset;
                return Material(
                  type: MaterialType.transparency,
                  child: ListTile(
                    key: const ValueKey('settings-remote-preview-quality'),
                    contentPadding: EdgeInsets.zero,
                    title: const Text('Remote preview resolution'),
                    subtitle: Text(
                      '${selected.summary}. Encoded on the host for this '
                      'browser only; desktop previews and exports are unchanged.',
                    ),
                    trailing: DropdownButton<RemotePreviewPreset>(
                      key: const ValueKey(
                        'settings-remote-preview-quality-menu',
                      ),
                      value: selected,
                      onChanged: (value) {
                        if (value != null) {
                          unawaited(webPreviewQuality().setPreset(value));
                        }
                      },
                      items: [
                        for (final preset in RemotePreviewPreset.values)
                          DropdownMenuItem(
                            value: preset,
                            child: Text(preset.label),
                          ),
                      ],
                    ),
                  ),
                );
              },
            ),
            ListenableBuilder(
              listenable: webPreviewQuality(),
              builder: (context, _) {
                final quality = webPreviewQuality();
                final selected = quality.preset;
                final override = quality.fpsOverride;
                return Material(
                  type: MaterialType.transparency,
                  child: ListTile(
                    key: const ValueKey('settings-remote-preview-fps'),
                    contentPadding: EdgeInsets.zero,
                    title: const Text('Remote preview frame rate'),
                    subtitle: Text(
                      override == null
                          ? 'Auto uses ${selected.maxFps} fps for ${selected.label}. '
                                'Higher rates feel smoother and send more data; '
                                'heavy effects may still render slower on the host.'
                          : '${quality.effectiveFps(selected.maxFps)} fps target. '
                                'Higher rates feel smoother and send more data; '
                                'heavy effects may still render slower on the host.',
                    ),
                    trailing: DropdownButton<int>(
                      key: const ValueKey('settings-remote-preview-fps-menu'),
                      value: override ?? 0,
                      onChanged: (value) {
                        if (value == null) return;
                        unawaited(
                          quality.setFpsOverride(value == 0 ? null : value),
                        );
                      },
                      items: [
                        const DropdownMenuItem(value: 0, child: Text('Auto')),
                        for (final fps in kRemotePreviewFpsChoices)
                          DropdownMenuItem(value: fps, child: Text('$fps fps')),
                      ],
                    ),
                  ),
                );
              },
            ),
            ListenableBuilder(
              listenable: webAudioQuality(),
              builder: (context, _) {
                final selected = webAudioQuality().quality;
                return Material(
                  type: MaterialType.transparency,
                  child: ListTile(
                    key: const ValueKey(
                      'settings-remote-preview-audio-quality',
                    ),
                    contentPadding: EdgeInsets.zero,
                    title: const Text('Remote preview audio quality'),
                    subtitle: Text(
                      '${selected.summary} ${selected.estimateLabel}. '
                      'Encoded on the host for this browser only; desktop '
                      'audio and exports are unchanged.',
                    ),
                    trailing: DropdownButton<RemoteAudioQuality>(
                      key: const ValueKey(
                        'settings-remote-preview-audio-quality-menu',
                      ),
                      value: selected,
                      onChanged: (value) {
                        if (value != null) {
                          unawaited(webAudioQuality().setQuality(value));
                        }
                      },
                      items: [
                        for (final quality in RemoteAudioQuality.values)
                          DropdownMenuItem(
                            value: quality,
                            child: Text(quality.label),
                          ),
                      ],
                    ),
                  ),
                );
              },
            ),
            ListenableBuilder(
              listenable: webLowDataMode(),
              builder: (context, _) => Material(
                type: MaterialType.transparency,
                child: SwitchListTile(
                  key: const ValueKey('settings-low-data'),
                  contentPadding: EdgeInsets.zero,
                  title: const Text('Low-data mode'),
                  subtitle: const Text(
                    'Smaller thumbnails and file transfers, a smaller preview '
                    'cache, and only the next audio window prefetched while '
                    'playing over VPN.',
                  ),
                  value: webLowDataMode().enabled,
                  onChanged: (value) =>
                      unawaited(webLowDataMode().setEnabled(value)),
                ),
              ),
            ),
            ListenableBuilder(
              listenable: webCacheLimit(),
              builder: (context, _) {
                final limit = webCacheLimit();
                final selectedMb = limit.limitMb;
                final usage = _remoteCacheUsage;
                final usageText = usage == null
                    ? 'Calculating remote cache usage…'
                    : 'Using ${(usage.totalBytes / (1024 * 1024)).toStringAsFixed(1)} MB '
                          'of $selectedMb MB remote cache (RAM + IndexedDB).';
                final cacheGateway =
                    widget.projectGateway is ProjectRemoteCacheGateway
                    ? widget.projectGateway as ProjectRemoteCacheGateway
                    : null;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Material(
                      type: MaterialType.transparency,
                      child: ListTile(
                        key: const ValueKey('settings-remote-cache-limit'),
                        contentPadding: EdgeInsets.zero,
                        title: const Text('Remote cache limit'),
                        subtitle: Text(
                          '$usageText Shared by preview video and audio; '
                          'desktop previews and exports are unchanged.',
                        ),
                        trailing: DropdownButton<int>(
                          key: const ValueKey(
                            'settings-remote-cache-limit-menu',
                          ),
                          value: selectedMb,
                          onChanged: (value) {
                            if (value == null) return;
                            unawaited(limit.setLimitMb(value));
                          },
                          items: [
                            for (final mb in kRemoteCacheLimitChoicesMb)
                              DropdownMenuItem(
                                value: mb,
                                child: Text('$mb MB'),
                              ),
                          ],
                        ),
                      ),
                    ),
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: OutlinedButton.icon(
                        key: const ValueKey('settings-clear-remote-cache'),
                        onPressed: cacheGateway == null || _clearingRemoteCache
                            ? null
                            : () => unawaited(_clearRemoteCache()),
                        icon: const Icon(Icons.delete_sweep_outlined, size: 16),
                        label: Text(
                          _clearingRemoteCache
                              ? 'Clearing…'
                              : 'Clear remote cache',
                        ),
                      ),
                    ),
                  ],
                );
              },
            ),
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(
                'Web build $kOrBuildTag',
                key: const ValueKey('settings-web-build-tag'),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontFamily: 'monospace',
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _advancedSection() {
    final hasOpenProject = widget.project != null && widget.session != null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        OrPanel(
          title: hasOpenProject ? 'Editor' : 'Developer Preview',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                hasOpenProject
                    ? 'Return to the open project without closing it. Its '
                          'timeline, editor state and Assistant session stay '
                          'as you left them.'
                    : 'The editor layout is available for visual evaluation only.',
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              OutlinedButton.icon(
                key: const ValueKey('settings-open-editor-preview'),
                onPressed: widget.onOpenEditorPreview,
                icon: const Icon(Icons.view_quilt_outlined),
                label: Text(
                  hasOpenProject
                      ? 'Back to Editor'
                      : 'Open Editor Shell Preview',
                ),
              ),
            ],
          ),
        ),
        if (widget.project != null &&
            widget.project!.descriptorPath.isNotEmpty) ...[
          const SizedBox(height: OrSpacing.x4),
          OrPanel(
            title: 'Local CLI session',
            trailing: const OrBadge('Available'),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Descriptor',
                  style: TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
                const SizedBox(height: OrSpacing.x1),
                SelectableText(
                  widget.project!.descriptorPath,
                  key: const ValueKey('local-cli-descriptor-path'),
                  style: const TextStyle(fontSize: OrType.metadataCompactSize),
                ),
                const SizedBox(height: OrSpacing.x2),
                OutlinedButton.icon(
                  key: const ValueKey('copy-cli-descriptor-path'),
                  onPressed: widget.onCopyDescriptor,
                  icon: const Icon(Icons.copy_outlined, size: 16),
                  label: const Text('Copy Path'),
                ),
                const SizedBox(height: OrSpacing.x2),
                const Text(
                  'or session describe --attach "<descriptor-path>"',
                  key: ValueKey('attached-cli-example'),
                  style: TextStyle(
                    fontFamily: 'monospace',
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
                const SizedBox(height: OrSpacing.x1),
                const Text(
                  'The descriptor path is local to this device. Session credentials are never shown here.',
                  style: TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
              ],
            ),
          ),
        ],
        const SizedBox(height: OrSpacing.x4),
        OrPanel(
          title: 'Core Diagnostics',
          trailing: IconButton(
            key: const ValueKey('refresh-diagnostics'),
            tooltip: 'Refresh diagnostics',
            onPressed: () => setState(() => _diagnostics = _loadDiagnostics()),
            icon: const Icon(Icons.refresh_outlined, size: 18),
            color: OrColors.textSecondary,
          ),
          child: FutureBuilder<_Diagnostics>(
            future: _diagnostics,
            builder: (context, snapshot) {
              if (snapshot.connectionState != ConnectionState.done) {
                return const Row(
                  children: [
                    SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(
                        strokeWidth: 2,
                        color: OrColors.textSecondary,
                      ),
                    ),
                    SizedBox(width: OrSpacing.x3),
                    // Same reason as the resources placeholder above: measured
                    // 2026-12-07 at 320 wide with a 200 % text setting, this line
                    // overflowed its panel by 2 654 px because the sentence was
                    // given its natural width instead of the row's remainder.
                    Flexible(child: Text('Loading Rust core diagnostics…')),
                  ],
                );
              }
              if (snapshot.hasError) {
                return const Text(
                  'Could not load Rust core diagnostics.',
                  key: ValueKey('diagnostics-error'),
                  style: TextStyle(color: OrColors.textSecondary),
                );
              }

              return _DiagnosticsView(diagnostics: snapshot.requireData);
            },
          ),
        ),
      ],
    );
  }
}

class _SectionButton extends StatelessWidget {
  const _SectionButton({
    required this.section,
    required this.selected,
    required this.onTap,
    this.compact = false,
  });

  final SettingsSection section;
  final bool selected;
  final VoidCallback onTap;
  final bool compact;

  String get _label => switch (section) {
    SettingsSection.resources => 'Resources & updates',
    SettingsSection.performance => 'Performance',
    SettingsSection.assistant => 'Assistant',
    SettingsSection.appearance => 'Appearance',
    SettingsSection.general => 'General',
    SettingsSection.advanced => 'Advanced / Developer',
  };

  @override
  Widget build(BuildContext context) {
    return Semantics(
      selected: selected,
      button: true,
      child: InkWell(
        key: ValueKey('settings-section-${section.name}'),
        onTap: onTap,
        borderRadius: BorderRadius.circular(OrRadii.small),
        child: Container(
          constraints: BoxConstraints(minHeight: compact ? 40 : 42),
          padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x3),
          decoration: BoxDecoration(
            color: selected ? OrColors.surface : Colors.transparent,
            border: Border.all(
              color: selected ? OrColors.border : Colors.transparent,
            ),
            borderRadius: BorderRadius.circular(OrRadii.small),
          ),
          alignment: Alignment.centerLeft,
          child: Text(
            _label,
            style: TextStyle(
              color: selected ? OrColors.text : OrColors.textSecondary,
              fontSize: OrType.metadataSize,
              fontWeight: selected ? FontWeight.w500 : FontWeight.w400,
            ),
          ),
        ),
      ),
    );
  }
}

class _DiagnosticsView extends StatelessWidget {
  const _DiagnosticsView({required this.diagnostics});

  final _Diagnostics diagnostics;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _DiagnosticRow(
          label: 'Application name',
          value: diagnostics.appInfo.name,
        ),
        _DiagnosticRow(label: 'Version', value: diagnostics.appInfo.version),
        _DiagnosticRow(
          label: 'Core API version',
          value: '${diagnostics.appInfo.coreApiVersion}',
        ),
        // The licence is a fact a person may need to READ OFF THE APP, not only off the
        // repository: GPLv3 obligations belong to whoever redistributes this build, and
        // they are not in a position to answer that from the About text otherwise.
        _DiagnosticRow(label: 'Licence', value: diagnostics.appInfo.license),
        _DiagnosticRow(label: 'Health', value: diagnostics.health.status),
        const Padding(
          padding: EdgeInsets.only(top: OrSpacing.x3, bottom: OrSpacing.x2),
          child: Text(
            'Capabilities',
            style: TextStyle(
              fontSize: OrType.metadataSize,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
        for (final capability in diagnostics.capabilities)
          Padding(
            padding: const EdgeInsets.only(bottom: OrSpacing.x2),
            child: Row(
              children: [
                const Icon(
                  Icons.circle_outlined,
                  size: 5,
                  color: OrColors.textMuted,
                ),
                const SizedBox(width: OrSpacing.x2),
                Expanded(child: Text(capability.id)),
                Text(
                  'v${capability.version}',
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

class _DiagnosticRow extends StatelessWidget {
  const _DiagnosticRow({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 152,
            child: Text(
              label,
              style: const TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.metadataSize,
              ),
            ),
          ),
          Expanded(child: Text(value)),
        ],
      ),
    );
  }
}
