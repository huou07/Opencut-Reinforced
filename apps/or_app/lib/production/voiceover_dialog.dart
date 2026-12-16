import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../widgets/or_widgets.dart';
import '../support/browser_file_picker_stub.dart'
    if (dart.library.js_interop) '../support/browser_file_picker_web.dart';
import '../project/local_tts_engine_gateway.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import 'cloud_voice_service.dart';
import 'local_tts_server_manager.dart';
import 'local_tts_service.dart';
import 'narration_settings.dart';
import 'narration_settings_dialog.dart';
import 'record_voice_dialog.dart';
import 'voiceover_factory.dart';
import 'voiceover_service.dart';

/// Collects a script and runs offline narration into the open project.
///
/// The dialog owns the whole operation: synthesise every line, import and place
/// it, then import the matching caption cues. It pops with the applied result so
/// the editor can refresh the timeline and report what changed.
class VoiceoverDialog extends StatefulWidget {
  const VoiceoverDialog({
    super.key,
    required this.gateway,
    required this.session,
    required this.project,
    this.voiceover,
    this.settings,
    this.localTts,
  });

  final ProjectGateway gateway;
  final ProjectSessionHandle session;
  final ProjectReadModel project;

  /// The narration source, replaceable so a lane can make the installed-voice
  /// list fail the way a Linux box without `espeak-ng` does. The saved source
  /// must survive that, and a test needs to be able to say so.
  final VoiceoverService? voiceover;

  /// Where the saved narration choices come from. Same reason.
  final NarrationSettingsStore? settings;

  /// The loopback server client, replaceable so a lane does not open a socket.
  final LocalTtsService? localTts;

  @override
  State<VoiceoverDialog> createState() => _VoiceoverDialogState();
}

class _VoiceoverDialogState extends State<VoiceoverDialog> {
  final TextEditingController _script = TextEditingController();
  late final VoiceoverService _voiceover =
      widget.voiceover ?? createVoiceoverService();
  final CloudTtsService _cloud = CloudTtsService();
  late final LocalTtsService _local = widget.localTts ?? LocalTtsService();
  late final NarrationSettingsStore _settings =
      widget.settings ?? NarrationSettingsStore();
  final TextEditingController _localUrl = TextEditingController();
  final TextEditingController _localVoiceName = TextEditingController();
  final TextEditingController _localCommand = TextEditingController();
  final LocalTtsServerManager _ttsServer = LocalTtsServerManager.instance;
  String _ttsEngineId = 'vieneu';
  bool _ttsInstalled = false;
  bool _ttsChecking = false;
  late final VoiceoverApplier _applier = VoiceoverApplier(widget.gateway);

  List<VoiceOption> _voices = const [];
  List<CloudVoice> _cloudVoices = const [];
  NarrationSettings _saved = const NarrationSettings();
  String? _voice;
  String _provider = 'system';
  String _cloudVoiceId = '';

  /// The voice chosen per cloud provider in this dialog, so switching the
  /// source does not throw away a deliberate pick before Generate.
  final Map<String, String> _cloudSelections = {};
  String _azureRegion = '';
  String _localBaseUrl = LocalTtsService.defaultBaseUrl;
  String _localVoiceId = '';

  /// The local voice chosen in this dialog, including one enrolled here. It
  /// survives a switch to another source and back.
  String _localSelection = '';
  String _localReferencePath = '';
  bool _localCloneAcknowledged = false;
  List<LocalTtsVoice> _localVoices = const [];
  LocalTtsHealth? _localHealth;
  bool _localLoading = false;
  bool _localEnrolling = false;
  List<LocalTtsEngineInfo>? _hostEngines;
  String _hostEngineId = 'vieneu';
  bool _hostEngineBusy = false;
  String? _hostEngineError;
  Uint8List? _hostReferenceBytes;
  String _hostReferenceName = '';
  bool _hostEnrolling = false;
  String? _hostCloneError;
  String? _hostCloneNotice;
  String? _connectError;
  String? _cloneError;
  String? _cloneNameError;
  bool _cloudLoading = false;
  String? _cloudError;
  double _rate = 180;
  double _gapMs = 250;
  bool _busy = false;
  bool _previewing = false;
  String? _previewError;
  String _stage = '';
  double? _progress;
  String? _error;

  @override
  void initState() {
    super.initState();
    _ttsServer.addListener(_onTtsServer);
    _loadVoices();
    unawaited(_loadHostEngines());
  }

  @override
  void dispose() {
    _script.dispose();
    _localUrl.dispose();
    _localVoiceName.dispose();
    _localCommand.dispose();
    _ttsServer.removeListener(_onTtsServer);
    super.dispose();
  }

  Future<void> _loadVoices() async {
    setState(() {
      _error = null;
    });
    // The saved choices are read FIRST, before the installed voices.
    //
    // They used to be read after `listVoices()`, inside the same `try`, so a host
    // whose system voice is unavailable never got as far as them: `listVoices()`
    // throws `The system voice is unavailable (No such file or directory). Install
    // espeak-ng ...` on a Linux box without it, the catch below set `_error`, and the
    // dialog stayed on `system` with an empty picker — even when the person had
    // chosen the LOCAL server, whose URL and voice id were sitting in the file the
    // whole time. Reopening the dialog therefore threw the choice away, and
    // `scripts/ui_scenarios/voiceover-local.json` failed at its step 19 waiting for
    // `Connected` on a server that was up. Which source a person narrates through is
    // their decision, not a fact about which binary this machine has.
    NarrationSettings saved;
    try {
      saved = await _settings.load();
    } on Object {
      // A damaged or unreadable settings file must not take the voice list down
      // with it: the dialog falls back to the defaults and keeps going.
      saved = const NarrationSettings();
    }
    if (!mounted) return;
    // Adopted before the list is asked for, so the fields the dialog draws from
    // `_provider` (the local URL, the cloud region) describe the saved choice even
    // if the local catalog is the only one this machine can answer.
    setState(() {
      _saved = saved;
      // A browser cannot start or listen to a loopback TTS engine; the host owns
      // those voices. Only the host-backed installed voice source is offered on
      // the page, even if a desktop's saved preference names a local server.
      _provider = kIsWeb ? 'system' : saved.provider;
      _cloudVoiceId = saved.cloudVoiceId;
      _azureRegion = saved.azureRegion;
      _rate = saved.rate.toDouble();
      _gapMs = saved.gapMs.toDouble();
      _localBaseUrl = saved.localBaseUrl.isEmpty
          ? LocalTtsService.defaultBaseUrl
          : saved.localBaseUrl;
      _localUrl.text = _localBaseUrl;
      _localVoiceId = saved.localVoiceId;
      _localVoiceName.text = saved.localVoiceName;
      _localReferencePath = saved.localReferencePath;
      _localCloneAcknowledged = saved.localCloneAcknowledged;
    });
    // The INSTALLED voice list is one source of four, so failing to read it must
    // not stop the other three from being read. It is its own `try` for exactly
    // that reason: the block below it asks whichever source the person chose.
    try {
      final voices = await _voiceover.listVoices();
      if (!mounted) return;
      final preferred =
          NarrationSettings.preferredVoiceName(voices, saved) ??
          (voices.isEmpty ? null : voices.first.name);
      setState(() {
        _voices = voices;
        _voice = preferred;
      });
      // The page has no local engine to inspect. Calling the manager's dart:io
      // check here used to reject an unawaited future and surface as a page error.
      if (!kIsWeb) _checkTtsEngine();
    } on VoiceoverException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } on Object catch (error) {
      // Anything else must still end the load visibly instead of leaving the
      // dialog on an empty voice picker with no explanation.
      if (mounted) {
        setState(() => _error = 'The voice list could not be loaded: $error');
      }
    }
    if (!mounted) return;
    if (_provider == 'local') {
      await _loadLocalVoices();
    } else if (_provider != 'system') {
      await _loadCloudVoices();
    }
  }

  CloudVoiceProvider get _cloudProvider => _provider == 'elevenlabs'
      ? CloudVoiceProvider.elevenLabs
      : CloudVoiceProvider.azure;

  /// Every source the dialog can speak through, in review order: the
  /// installed voice first because it needs no setup at all.
  static const List<String> _voiceSources = [
    'system',
    'local',
    'elevenlabs',
    'azure',
  ];

  static String _voiceSourceLabel(String source) => switch (source) {
    'system' => 'Installed voices (offline)',
    'local' => 'Local server (clones a voice)',
    'elevenlabs' => 'ElevenLabs (cloud)',
    'azure' => 'Azure (cloud)',
    _ => source,
  };

  Future<void> _setProvider(String provider) async {
    if (provider == _provider) return;
    if (kIsWeb && provider != 'system') return;
    if (_provider == 'local' && _localVoiceId.isNotEmpty) {
      _localSelection = _localVoiceId;
    }
    if (_provider != 'system' &&
        _provider != 'local' &&
        _cloudVoiceId.isNotEmpty) {
      _cloudSelections[_cloudProvider.wireName] = _cloudVoiceId;
    }
    final nextCloud = provider == 'azure'
        ? CloudVoiceProvider.azure
        : CloudVoiceProvider.elevenLabs;
    final savedCloudId = provider == _saved.provider ? _saved.cloudVoiceId : '';
    final savedLocalId = provider == _saved.provider ? _saved.localVoiceId : '';
    setState(() {
      _provider = provider;
      _cloudVoices = const [];
      _cloudError = null;
      _previewError = null;
      _cloudVoiceId = provider == 'system'
          ? ''
          : (_cloudSelections[nextCloud.wireName] ?? savedCloudId);
      _localVoices = const [];
      _connectError = null;
      _cloneError = null;
      _cloneNameError = null;
      _localHealth = null;
      _localVoiceId = provider == 'local'
          ? (_localSelection.isNotEmpty ? _localSelection : savedLocalId)
          : '';
    });
    if (provider == 'local') {
      await _loadLocalVoices();
    } else if (provider != 'system') {
      await _loadCloudVoices();
    }
  }

  Future<void> _loadCloudVoices() async {
    if (_provider == 'system') return;
    setState(() {
      _cloudLoading = true;
      _cloudError = null;
    });
    try {
      final voices = await _cloud.listVoices(
        _cloudProvider,
        azureRegion: _azureRegion,
      );
      if (!mounted) return;
      final preferred = voices.any((voice) => voice.id == _cloudVoiceId)
          ? _cloudVoiceId
          : (voices.isEmpty ? '' : voices.first.id);
      setState(() {
        _cloudVoices = voices;
        _cloudVoiceId = preferred;
        _cloudLoading = false;
      });
    } on CloudVoiceException catch (error) {
      if (mounted) {
        setState(() {
          _cloudLoading = false;
          _cloudError = error.message;
        });
      }
    } catch (_) {
      if (mounted) {
        setState(() {
          _cloudLoading = false;
          _cloudError = 'The cloud voice list could not be loaded.';
        });
      }
    }
  }

  LocalTtsEngine get _ttsEngine => localTtsEngines.firstWhere(
    (engine) => engine.id == _ttsEngineId,
    orElse: () => localTtsEngines.first,
  );

  void _onTtsServer() {
    if (mounted) setState(() {});
  }

  LocalTtsEngineGateway? get _hostEngineGateway {
    final gateway = widget.gateway;
    return gateway is LocalTtsEngineGateway
        ? gateway as LocalTtsEngineGateway
        : null;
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
    final gateway = _hostEngineGateway;
    if (gateway == null) return;
    try {
      final engines = await gateway.fetchLocalTtsEngines();
      if (!mounted) return;
      setState(() {
        _hostEngines = engines;
        _hostEngineError = null;
        if (engines.isNotEmpty &&
            !engines.any((engine) => engine.id == _hostEngineId)) {
          _hostEngineId = engines.first.id;
        }
      });
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        setState(() => _hostEngineError = projectErrorMessage(error));
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _hostEngineError =
              'The local speech engines could not be loaded: $error';
        });
      }
    }
  }

  Future<void> _installHostEngine() async {
    final gateway = _hostEngineGateway;
    if (gateway == null || _hostEngineBusy) return;
    setState(() {
      _hostEngineBusy = true;
      _hostEngineError = null;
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
          setState(() => _hostEngineError = 'The engine is still installing.');
        }
      } else if (engine != null && engine.installError != null) {
        if (mounted) setState(() => _hostEngineError = engine.installError);
      }
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        setState(() => _hostEngineError = projectErrorMessage(error));
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _hostEngineError =
              'The local speech engine could not be installed: $error';
        });
      }
    } finally {
      if (mounted) setState(() => _hostEngineBusy = false);
    }
  }

  Future<void> _startHostEngine() async {
    final gateway = _hostEngineGateway;
    if (gateway == null || _hostEngineBusy) return;
    setState(() {
      _hostEngineBusy = true;
      _hostEngineError = null;
    });
    try {
      _applyHostEngines(
        await gateway.startLocalTtsEngine(
          _hostEngineId,
          command: _localCommand.text.trim(),
        ),
      );
      for (var attempt = 0; attempt < 180; attempt++) {
        final engine = _hostEngineInfo();
        if (engine == null || engine.error != null) break;
        if (engine.healthy) {
          await _loadVoices();
          break;
        }
        await Future<void>.delayed(const Duration(seconds: 1));
        if (!mounted) return;
        _applyHostEngines(await gateway.fetchLocalTtsEngines());
      }
      final engine = _hostEngineInfo();
      if (engine != null && engine.error != null) {
        if (mounted) setState(() => _hostEngineError = engine.error);
      } else if (engine != null && !engine.healthy) {
        if (mounted) {
          setState(() {
            _hostEngineError =
                'The local speech server did not become ready in time.';
          });
        }
      }
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        setState(() => _hostEngineError = projectErrorMessage(error));
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _hostEngineError =
              'The local speech engine could not be started: $error';
        });
      }
    } finally {
      if (mounted) setState(() => _hostEngineBusy = false);
    }
  }

  Future<void> _stopHostEngine() async {
    final gateway = _hostEngineGateway;
    if (gateway == null || _hostEngineBusy) return;
    setState(() {
      _hostEngineBusy = true;
      _hostEngineError = null;
    });
    try {
      _applyHostEngines(await gateway.stopLocalTtsEngine(_hostEngineId));
      await _loadVoices();
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        setState(() => _hostEngineError = projectErrorMessage(error));
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _hostEngineError =
              'The local speech engine could not be stopped: $error';
        });
      }
    } finally {
      if (mounted) setState(() => _hostEngineBusy = false);
    }
  }

  Future<void> _chooseHostReference() async {
    if (!kIsWeb) return;
    List<BrowserPickedFile> picked;
    try {
      picked = await pickBrowserFiles(accept: 'audio/*');
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _hostCloneError = 'The reference clip could not be selected: $error';
        });
      }
      return;
    }
    if (picked.isEmpty || !mounted) return;
    final file = picked.first;
    if (file.bytes.isEmpty) {
      setState(() => _hostCloneError = 'The chosen reference clip is empty.');
      return;
    }
    setState(() {
      _hostReferenceBytes = file.bytes;
      _hostReferenceName = file.name;
      _hostCloneError = null;
      _hostCloneNotice = null;
    });
  }

  Future<void> _enrollHostVoice() async {
    final gateway = _hostEngineGateway;
    if (gateway == null || _hostEnrolling) return;
    final name = _localVoiceName.text.trim();
    if (name.isEmpty) {
      setState(() => _hostCloneError = 'Give the cloned voice a name first.');
      return;
    }
    final clip = _hostReferenceBytes;
    if (clip == null || clip.isEmpty) {
      setState(() => _hostCloneError = 'Choose a 3–8 s reference clip first.');
      return;
    }
    if (!_localCloneAcknowledged) {
      setState(
        () => _hostCloneError =
            'Confirm you have the right to clone this voice before enrolling.',
      );
      return;
    }
    final engine = _hostEngineInfo();
    if (engine == null || !engine.healthy) {
      setState(
        () => _hostCloneError =
            'Start the local speech engine before enrolling a voice.',
      );
      return;
    }
    setState(() {
      _hostEnrolling = true;
      _hostCloneError = null;
      _hostCloneNotice = null;
    });
    try {
      await gateway.enrollLocalTtsVoice(
        engineId: engine.id,
        name: name,
        filename: _hostReferenceName,
        clip: clip,
      );
      if (!mounted) return;
      setState(() {
        _hostEnrolling = false;
        _hostCloneError = null;
        _hostCloneNotice =
            'Enrolled $name. It is ready in the installed-voice list.';
        _hostReferenceBytes = null;
        _hostReferenceName = '';
        _localCloneAcknowledged = false;
      });
      await _loadVoices();
      if (!mounted) return;
      final label = 'Local · $name';
      if (_voices.any((voice) => voice.name == label)) {
        setState(() => _voice = label);
      }
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        setState(() {
          _hostEnrolling = false;
          _hostCloneError = projectErrorMessage(error);
        });
      }
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _hostEnrolling = false;
          _hostCloneError = 'The voice could not be enrolled: $error';
        });
      }
    }
  }

  Future<void> _checkTtsEngine() async {
    final engine = _ttsEngine;
    setState(() => _ttsChecking = true);
    final installed = await _ttsServer.isInstalled(engine);
    if (!mounted) return;
    setState(() {
      _ttsInstalled = installed;
      _ttsChecking = false;
    });
  }

  Future<void> _installTtsServer() async {
    await _ttsServer.install(_ttsEngine);
    if (!mounted) return;
    await _checkTtsEngine();
  }

  Future<void> _startTtsServer() async {
    final engine = _ttsEngine;
    await _ttsServer.start(
      engine,
      command: engine.id == 'custom' ? _localCommand.text : '',
    );
    if (!mounted || !_ttsServer.running) return;
    // Give the engine a moment to bind its port before probing it; the user
    // can still press Connect if a slow first start needs longer.
    await Future<void>.delayed(const Duration(seconds: 3));
    if (mounted) await _loadLocalVoices();
  }

  Future<void> _stopTtsServer() async {
    await _ttsServer.stop();
    if (mounted) setState(() {});
  }

  Future<void> _loadLocalVoices() async {
    final base = LocalTtsService.normalizeBaseUrl(_localUrl.text);
    setState(() {
      _localLoading = true;
      _connectError = null;
    });
    try {
      final status = await _local.probe(base);
      if (!mounted) return;
      final savedId = _localVoiceId.isNotEmpty
          ? _localVoiceId
          : (_localSelection.isNotEmpty
                ? _localSelection
                : _saved.localVoiceId);
      final preferred = status.voices.any((voice) => voice.id == savedId)
          ? savedId
          : (status.voices.isEmpty ? '' : status.voices.first.id);
      setState(() {
        _localBaseUrl = base;
        _localUrl.text = base;
        _localHealth = status.health;
        _localVoices = status.voices;
        _localVoiceId = preferred;
        _localLoading = false;
      });
    } on LocalTtsException catch (error) {
      if (!mounted) return;
      setState(() {
        _localLoading = false;
        _connectError = error.message;
        // Voices on the screen belong to the server that last answered; after
        // a failed probe they no longer describe the field's URL.
        _localVoices = const [];
        _localHealth = null;
        _localVoiceId = '';
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _localLoading = false;
        _connectError = 'The local server could not be checked: $error';
      });
    }
  }

  Future<void> _enrollLocal() async {
    final name = _localVoiceName.text.trim();
    if (name.isEmpty) {
      setState(() => _cloneNameError = 'Give the cloned voice a name first.');
      return;
    }
    if (_localReferencePath.isEmpty) {
      setState(
        () => _cloneError = 'Choose or record a 3–8 s reference clip first.',
      );
      return;
    }
    if (!_localCloneAcknowledged) {
      setState(
        () => _cloneError =
            'Confirm you have the right to clone this voice before enrolling.',
      );
      return;
    }
    setState(() {
      _localEnrolling = true;
      _cloneError = null;
      _cloneNameError = null;
    });
    try {
      final id = await _local.enrollVoice(
        baseUrl: LocalTtsService.normalizeBaseUrl(_localUrl.text),
        name: name,
        referencePath: _localReferencePath,
      );
      if (!mounted) return;
      setState(() {
        _localVoiceId = id;
        _localSelection = id;
        _localEnrolling = false;
      });
      await _loadLocalVoices();
    } on LocalTtsException catch (error) {
      if (!mounted) return;
      setState(() {
        _localEnrolling = false;
        _cloneError = error.message;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _localEnrolling = false;
        _cloneError = 'The voice could not be enrolled: $error';
      });
    }
  }

  Future<void> _chooseReference() async {
    const type = XTypeGroup(
      label: 'Reference audio (3–8 s)',
      extensions: ['wav', 'mp3', 'flac', 'ogg', 'm4a'],
    );
    final file = await openFile(acceptedTypeGroups: const [type]);
    if (file == null || !mounted) return;
    setState(() => _localReferencePath = file.path);
  }

  Future<void> _recordReference() async {
    final recording = await showDialog<VoiceRecording>(
      context: context,
      builder: (context) => const RecordVoiceDialog(),
    );
    if (recording == null || !mounted) return;
    setState(() => _localReferencePath = recording.path);
  }

  Future<void> _reEnrollLocal(String base) async {
    final name = _localVoiceName.text.trim().isEmpty
        ? (_saved.localVoiceName.isEmpty ? 'cloned' : _saved.localVoiceName)
        : _localVoiceName.text.trim();
    final id = await _local.enrollVoice(
      baseUrl: base,
      name: name,
      referencePath: _localReferencePath,
    );
    _localVoiceId = id;
    // The server only remembers enrolments for the life of its process, so the
    // id it just handed back is the one the next launch must ask for. The
    // acknowledgement is not part of what enrolment learned, so it is carried
    // forward instead of being written as `true` here.
    // The change applies to what the file holds now, not to the copy this
    // dialog read when it opened: the Settings screen writes the same file, so
    // a voice pinned there since must not be replaced by this enrolment.
    _saved = await _settings.update(
      (current) => current.rememberEnrolment(
        baseUrl: base,
        voiceId: id,
        voiceName: name,
        referencePath: _localReferencePath,
      ),
    );
  }

  /// Speaks one local clip and returns its duration in milliseconds.
  ///
  /// The server keeps enrolled voices in process memory only, so after a
  /// restart it answers "unknown voice" for a voice that was fine yesterday.
  /// The saved clip heals that once — but healing is a clone, so it needs the
  /// rights acknowledgement on record. A preview is a clip too, and the same
  /// rule applies to it; both call sites go through here so they cannot drift.
  Future<int> _speakLocalLine({
    required String base,
    required String text,
    required String path,
  }) async {
    final canReEnrol = mayReEnrollClonedVoice(
      acknowledged: _localCloneAcknowledged,
      referencePath: _localReferencePath,
    );
    try {
      return await synthesizeWithVoiceRecovery(
        base: base,
        hasReferenceClip: canReEnrol,
        reEnroll: (recoveryBase) async {
          await _reEnrollLocal(recoveryBase);
          return _localVoiceId;
        },
        attempt: () => _local.synthesize(
          baseUrl: base,
          text: text,
          voiceId: _localVoiceId,
          outputPath: path,
          sampleRate: _localHealth?.sampleRate ?? 0,
        ),
      );
    } on LocalTtsException catch (error) {
      // Without consent (or without a clip) the server's "unknown voice"
      // answer is not the interesting fact: say what the run is missing.
      throw explainLocalFailure(
        error: error,
        canReEnrol: canReEnrol,
        referencePath: _localReferencePath,
      );
    }
  }

  Future<List<VoiceoverLine>> _synthesizeLocal(
    List<String> lines,
    Directory directory,
  ) async {
    // The server field is the source of truth. A URL the owner typed but has
    // not connected yet must not silently fall back to the last good server.
    final base = LocalTtsService.normalizeBaseUrl(_localUrl.text);
    if (base != _localBaseUrl) {
      await _loadLocalVoices();
      if (base != _localBaseUrl) {
        throw LocalTtsException(
          'server-unreachable',
          _connectError ?? 'The local server did not answer at $base.',
        );
      }
    }
    await directory.create(recursive: true);
    final results = <VoiceoverLine>[];
    var cursor = 0;
    for (var index = 0; index < lines.length; index += 1) {
      final text = lines[index];
      final path = '${directory.path}/local-line-${index + 1}.wav';
      final duration = await _speakLocalLine(
        base: base,
        text: text,
        path: path,
      );
      final start = cursor;
      final end = start + duration;
      results.add(
        VoiceoverLine(
          index: index + 1,
          text: text,
          caption: text,
          path: path,
          startMs: start,
          endMs: end,
        ),
      );
      cursor = end + _gapMs.round();
      if (mounted) {
        setState(() {
          _stage = 'Speaking line ${index + 1} of ${lines.length}…';
          _progress = (index + 1) / lines.length;
        });
      }
    }
    return results;
  }

  Future<List<VoiceoverLine>> _synthesizeCloud(
    List<String> lines,
    Directory directory,
  ) async {
    await directory.create(recursive: true);
    final results = <VoiceoverLine>[];
    var cursor = 0;
    for (var index = 0; index < lines.length; index += 1) {
      final text = lines[index];
      final path = '${directory.path}/line-${index + 1}.wav';
      final duration = await _cloud.synthesize(
        provider: _cloudProvider,
        voiceId: _cloudVoiceId,
        text: text,
        outputPath: path,
        azureRegion: _azureRegion,
      );
      final start = cursor;
      final end = start + duration;
      results.add(
        VoiceoverLine(
          index: index + 1,
          text: text,
          caption: text,
          path: path,
          startMs: start,
          endMs: end,
        ),
      );
      cursor = end + _gapMs.round();
      if (mounted) {
        setState(() {
          _stage = 'Speaking line ${index + 1} of ${lines.length}…';
          _progress = (index + 1) / lines.length;
        });
      }
    }
    return results;
  }

  /// The settings the dialog's inline choices currently amount to.
  ///
  /// Built from the stored settings with copyWith so a field this dialog does
  /// not edit is carried forward instead of being rebuilt by hand (a
  /// hand-built instance is how the acknowledgement went missing once).
  NarrationSettings _draftSettings({String? voice, NarrationSettings? base}) =>
      (base ?? _saved).copyWith(
        voice: voice ?? _voice ?? _saved.voice,
        locale: _localeOf(voice ?? _voice) ?? _saved.locale,
        rate: _rate.round(),
        gapMs: _gapMs.round(),
        provider: _provider,
        cloudVoiceId: _cloudVoiceId,
        azureRegion: _azureRegion,
        localBaseUrl: _localBaseUrl,
        localVoiceId: _localVoiceId,
        localVoiceName: _localVoiceName.text.trim(),
        localReferencePath: _localReferencePath,
        localCloneAcknowledged: _localCloneAcknowledged,
      );

  /// Opens the full voice surface, then adopts and persists its result.
  Future<void> _openVoiceSettings() async {
    final current = _draftSettings();
    final chosen = await showDialog<NarrationSettings>(
      context: context,
      builder: (context) => NarrationSettingsDialog(initial: current),
    );
    if (!mounted || chosen == null) return;
    final providerChanged = chosen.provider != _provider;
    setState(() {
      _saved = chosen;
      if (chosen.voice.isNotEmpty) _voice = chosen.voice;
      _rate = chosen.rate.toDouble();
      _gapMs = chosen.gapMs.toDouble();
      // The management dialog is the authority for the next run: adopt its
      // source and voice, otherwise the next Generate would persist the stale
      // inline values over the choice just made there.
      _provider = chosen.provider;
      _cloudVoiceId = chosen.cloudVoiceId;
      _azureRegion = chosen.azureRegion;
      _localBaseUrl = chosen.localBaseUrl.isEmpty
          ? LocalTtsService.defaultBaseUrl
          : chosen.localBaseUrl;
      _localUrl.text = _localBaseUrl;
      _localVoiceId = chosen.localVoiceId;
      _localSelection = chosen.localVoiceId;
      _localVoiceName.text = chosen.localVoiceName;
      _localReferencePath = chosen.localReferencePath;
    });
    if (!providerChanged) return;
    if (_provider == 'local') {
      await _loadLocalVoices();
    } else if (_provider != 'system') {
      await _loadCloudVoices();
    }
  }

  String? _localeOf(String? voice) {
    for (final option in _voices) {
      if (option.name == voice) return option.locale;
    }
    return null;
  }

  List<String> get _scriptLines =>
      _script.text.split('\n').where((line) => line.trim().isNotEmpty).toList();

  /// Speaks one sample with the chosen voice, so a source or a cloned voice
  /// can be judged before generating the whole script.
  Future<void> _previewVoice() async {
    final sample = _scriptLines.isEmpty ? '' : _scriptLines.first.trim();
    final spoken = sample.isEmpty ? 'Đây là một câu thử giọng.' : sample;
    final text = spoken.length > 240 ? spoken.substring(0, 240) : spoken;
    setState(() {
      _previewing = true;
      _previewError = null;
    });
    try {
      final directory = await _voiceover.outputDirectory();
      if (_provider == 'local') {
        if (_localVoiceId.isEmpty) {
          throw const LocalTtsException(
            'PREVIEW_NO_VOICE',
            'Choose or clone a local voice first.',
          );
        }
        final base = LocalTtsService.normalizeBaseUrl(_localUrl.text);
        final path = '${directory.path}/local-voice-preview.wav';
        // A preview is the same voice and the same recovery rule: a server
        // that forgot the enrolment heals here too, and consent still gates it.
        await _speakLocalLine(base: base, text: text, path: path);
        await _local.play(path);
      } else {
        final voice = _voice;
        if (voice == null) {
          throw const VoiceoverException('Choose a voice first.');
        }
        await _voiceover.preview(
          voice: voice,
          text: text,
          directory: directory,
          rate: _rate.round(),
        );
      }
    } on VoiceoverException catch (error) {
      if (mounted) setState(() => _previewError = error.message);
    } on LocalTtsException catch (error) {
      if (mounted) setState(() => _previewError = error.message);
    } catch (_) {
      if (mounted) {
        setState(() => _previewError = 'The preview could not play.');
      }
    } finally {
      if (mounted) setState(() => _previewing = false);
    }
  }

  Future<void> _generate() async {
    final lines = _script.text
        .split('\n')
        .map((line) => line.trim())
        .where((line) => line.isNotEmpty)
        .toList(growable: false);
    if (lines.isEmpty) {
      setState(() => _error = 'Write at least one narration line.');
      return;
    }
    final voice = _voice;
    if (_provider == 'system' && voice == null) {
      setState(() => _error = 'Choose a voice first.');
      return;
    }
    if (_provider == 'local' && _localVoiceId.isEmpty) {
      // Probe first: "choose a voice" is the wrong complaint when the server
      // the owner typed does not answer.
      await _loadLocalVoices();
      if (_localVoiceId.isEmpty) {
        if (mounted) {
          setState(
            () => _error =
                _connectError ?? 'Choose or clone a local voice first.',
          );
        }
        return;
      }
    }
    if (_provider != 'system' &&
        _provider != 'local' &&
        _cloudVoiceId.isEmpty) {
      setState(() => _error = 'Choose a cloud voice first.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _stage = 'Preparing narration…';
      _progress = null;
    });
    // The inline choices are the next run's defaults; a failed write is not a
    // reason to refuse the narration.
    try {
      await _settings.update(
        (current) => _draftSettings(voice: voice, base: current),
      );
    } catch (_) {
      // Persisting a preference is best-effort.
    }
    try {
      final directory = await _voiceover.outputDirectory();
      final List<VoiceoverLine> synthesized;
      if (_provider == 'local') {
        synthesized = await _synthesizeLocal(lines, directory);
      } else if (_provider != 'system') {
        synthesized = await _synthesizeCloud(lines, directory);
      } else {
        synthesized = await _voiceover.synthesize(
          lines: lines,
          voice: voice!,
          rate: _rate.round(),
          gapMs: _gapMs.round(),
          directory: directory,
          onProgress: (completed, total) {
            if (!mounted) return;
            setState(() {
              _stage = 'Speaking line $completed of $total…';
              _progress = total == 0 ? null : completed / total;
            });
          },
        );
      }
      if (!mounted) return;
      setState(() {
        _stage = 'Adding narration and captions to the timeline…';
        _progress = null;
      });
      final applied = await _applier.apply(
        session: widget.session,
        project: widget.project,
        lines: synthesized,
        onProgress: (stage, completed, total) {
          if (!mounted) return;
          setState(() {
            _stage = '$stage $completed of $total…';
            _progress = total == 0 ? null : completed / total;
          });
        },
      );
      if (!mounted) return;
      Navigator.of(context).pop(applied);
    } on VoiceoverException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } on CloudVoiceException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } on LocalTtsException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _error = projectErrorMessage(error));
    } catch (error) {
      if (mounted) {
        setState(() => _error = 'Voiceover could not be completed: $error');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Widget _hostLocalEnginePanel() {
    final engine = _hostEngineInfo();
    final busy = _hostEngineBusy || _busy;
    return Container(
      margin: const EdgeInsets.only(top: 12),
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        border: Border.all(color: Theme.of(context).dividerColor),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Local speech engine',
            style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
          ),
          const SizedBox(height: 6),
          if (engine == null)
            Text(_hostEngineError ?? 'Loading local engines...')
          else ...[
            DropdownButtonFormField<String>(
              key: const ValueKey('voiceover-host-engine'),
              initialValue: engine.id,
              isExpanded: true,
              decoration: const InputDecoration(
                labelText: 'Local engine',
                isDense: true,
              ),
              items: [
                for (final item in _hostEngines ?? const <LocalTtsEngineInfo>[])
                  DropdownMenuItem(value: item.id, child: Text(item.label)),
              ],
              onChanged: busy
                  ? null
                  : (value) {
                      if (value == null) return;
                      setState(() => _hostEngineId = value);
                    },
            ),
            const SizedBox(height: 6),
            Text(
              engine.description,
              style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
            ),
            if (engine.id == 'custom') ...[
              const SizedBox(height: 8),
              TextField(
                key: const ValueKey('voiceover-host-engine-command'),
                controller: _localCommand,
                enabled: !busy,
                autocorrect: false,
                decoration: const InputDecoration(
                  labelText: 'Start command',
                  hintText: 'my-tts-server --port 8000',
                  isDense: true,
                ),
              ),
            ],
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 6,
              children: [
                OutlinedButton(
                  key: const ValueKey('voiceover-host-engine-refresh'),
                  onPressed: busy ? null : _loadHostEngines,
                  child: const Text('Refresh'),
                ),
                if (engine.installable && !engine.installed)
                  FilledButton(
                    key: const ValueKey('voiceover-host-engine-install'),
                    onPressed: busy ? null : _installHostEngine,
                    child: Text(
                      engine.installing
                          ? 'Installing...'
                          : 'Download & install',
                    ),
                  ),
                if (engine.owned)
                  OutlinedButton(
                    key: const ValueKey('voiceover-host-engine-stop'),
                    onPressed: busy ? null : _stopHostEngine,
                    child: const Text('Stop server'),
                  ),
                if (!engine.owned && engine.installed && !engine.running)
                  FilledButton(
                    key: const ValueKey('voiceover-host-engine-start'),
                    onPressed: busy ? null : _startHostEngine,
                    child: const Text('Start server'),
                  ),
                if (engine.healthy && !engine.owned)
                  Text(
                    'Already running outside this window.',
                    style: TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: 12,
                    ),
                  ),
                if (engine.installing || engine.starting)
                  const SizedBox(
                    width: 16,
                    height: 16,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
              ],
            ),
            if (_hostEngineError != null) ...[
              const SizedBox(height: 6),
              Text(
                _hostEngineError!,
                key: const ValueKey('voiceover-host-engine-error'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ],
            if (engine.logTail.isNotEmpty) ...[
              const SizedBox(height: 6),
              Text(
                engine.logTail,
                key: const ValueKey('voiceover-host-engine-log'),
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontFamily: 'monospace',
                  fontSize: 11,
                ),
              ),
            ],
            const Divider(height: 24),
            Text(
              'Clone a voice',
              style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
            ),
            const SizedBox(height: 4),
            Text(
              'Pick a 3–8 s reference clip. The voice is enrolled in the running engine and then joins the installed voices.',
              style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
            ),
            const SizedBox(height: 6),
            TextField(
              key: const ValueKey('voiceover-host-clone-name'),
              controller: _localVoiceName,
              enabled: !busy && !_hostEnrolling,
              onChanged: (_) {
                if (_hostCloneError != null) {
                  setState(() => _hostCloneError = null);
                }
              },
              decoration: const InputDecoration(
                labelText: 'Voice name',
                isDense: true,
              ),
            ),
            const SizedBox(height: 6),
            Wrap(
              spacing: 8,
              runSpacing: 6,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                OutlinedButton(
                  key: const ValueKey('voiceover-host-clone-choose'),
                  onPressed: busy || _hostEnrolling
                      ? null
                      : _chooseHostReference,
                  child: Text(
                    _hostReferenceBytes == null
                        ? 'Choose clip…'
                        : 'Choose another clip…',
                  ),
                ),
                if (_hostReferenceName.isNotEmpty)
                  Text(
                    _hostReferenceName,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: 12,
                    ),
                  ),
              ],
            ),
            CheckboxListTile(
              key: const ValueKey('voiceover-host-clone-ack'),
              value: _localCloneAcknowledged,
              onChanged: busy || _hostEnrolling
                  ? null
                  : (value) => setState(
                      () => _localCloneAcknowledged = value ?? false,
                    ),
              controlAffinity: ListTileControlAffinity.leading,
              contentPadding: EdgeInsets.zero,
              dense: true,
              title: Text(
                'I have the right to use this voice and clip.',
                style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
              ),
            ),
            Wrap(
              spacing: 8,
              runSpacing: 6,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                FilledButton(
                  key: const ValueKey('voiceover-host-clone-enroll'),
                  onPressed: busy || _hostEnrolling || !engine.healthy
                      ? null
                      : _enrollHostVoice,
                  child: Text(_hostEnrolling ? 'Enrolling…' : 'Enrol voice'),
                ),
                if (!engine.healthy)
                  Text(
                    'Start the local engine before enrolling a voice.',
                    style: TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: 12,
                    ),
                  ),
                if (_hostEnrolling)
                  const SizedBox(
                    width: 16,
                    height: 16,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
              ],
            ),
            if (_hostCloneError != null) ...[
              const SizedBox(height: 6),
              Text(
                _hostCloneError!,
                key: const ValueKey('voiceover-host-clone-error'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ],
            if (_hostCloneNotice != null) ...[
              const SizedBox(height: 6),
              Text(
                _hostCloneNotice!,
                key: const ValueKey('voiceover-host-clone-notice'),
                style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
              ),
            ],
          ],
        ],
      ),
    );
  }

  Widget _localServerPanel() {
    final engine = _ttsEngine;
    final busy = _ttsServer.busy || _busy;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        DropdownButtonFormField<String>(
          key: const ValueKey('voiceover-tts-engine'),
          initialValue: engine.id,
          isExpanded: true,
          decoration: const InputDecoration(
            border: OutlineInputBorder(),
            labelText: 'Local engine',
            isDense: true,
          ),
          items: [
            for (final choice in localTtsEngines)
              DropdownMenuItem(value: choice.id, child: Text(choice.label)),
          ],
          onChanged: busy
              ? null
              : (value) {
                  if (value == null || value == _ttsEngineId) return;
                  final next = localTtsEngines.firstWhere(
                    (candidate) => candidate.id == value,
                  );
                  setState(() {
                    _ttsEngineId = value;
                    _localBaseUrl = next.baseUrl;
                    _localUrl.text = next.baseUrl;
                    _localVoices = const [];
                    _localHealth = null;
                    _connectError = null;
                  });
                  _checkTtsEngine();
                },
        ),
        const SizedBox(height: 6),
        Text(
          engine.description,
          style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
        ),
        if (_ttsChecking) const LinearProgressIndicator(minHeight: 2),
        if (engine.id == 'custom') ...[
          const SizedBox(height: 8),
          TextField(
            key: const ValueKey('voiceover-tts-command'),
            controller: _localCommand,
            enabled: !busy,
            autocorrect: false,
            decoration: const InputDecoration(
              border: OutlineInputBorder(),
              labelText: 'Start command',
              hintText: 'my-tts-server --port 8000',
              isDense: true,
            ),
          ),
        ],
        const SizedBox(height: 8),
        Wrap(
          spacing: 8,
          runSpacing: 6,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (engine.installable && !_ttsInstalled)
              OutlinedButton.icon(
                key: const ValueKey('voiceover-tts-install'),
                onPressed: busy ? null : _installTtsServer,
                icon: const Icon(Icons.download_outlined, size: 16),
                label: const Text('Download & install'),
              ),
            if (_ttsServer.running)
              OutlinedButton.icon(
                key: const ValueKey('voiceover-tts-stop'),
                onPressed: _ttsServer.busy ? null : _stopTtsServer,
                icon: const Icon(Icons.stop_circle_outlined, size: 16),
                label: const Text('Stop server'),
              )
            else
              FilledButton.icon(
                key: const ValueKey('voiceover-tts-start'),
                onPressed: busy || (engine.installable && !_ttsInstalled)
                    ? null
                    : _startTtsServer,
                icon: const Icon(Icons.play_arrow, size: 16),
                label: Text(
                  engine.installable && !_ttsInstalled
                      ? 'Start engine'
                      : 'Start server',
                ),
              ),
            if (_ttsServer.running)
              Text(
                'Running',
                style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
              ),
          ],
        ),
        if (_ttsServer.error != null) ...[
          const SizedBox(height: 6),
          Text(
            _ttsServer.error!,
            key: const ValueKey('voiceover-tts-error'),
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
        ],
        if (_ttsServer.logTail.isNotEmpty) ...[
          const SizedBox(height: 6),
          Text(
            _ttsServer.logTail,
            key: const ValueKey('voiceover-tts-log'),
            maxLines: 3,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              color: OrColors.textSecondary,
              fontFamily: 'monospace',
              fontSize: 11,
            ),
          ),
        ],
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    return PopScope(
      canPop: !_busy,
      child: AlertDialog(
        title: const Text('Generate voiceover'),
        content: SizedBox(
          width: 620,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text(
                  'Each non-empty line becomes one narration clip and one caption '
                  'at its exact duration. Narration runs offline: an installed '
                  'macOS voice, or a local speech server with voice cloning. '
                  'Nothing is uploaded.',
                ),
                const SizedBox(height: 12),
                TextField(
                  key: const ValueKey('voiceover-script'),
                  controller: _script,
                  minLines: 4,
                  maxLines: 8,
                  enabled: !_busy,
                  decoration: const InputDecoration(
                    border: OutlineInputBorder(),
                    labelText: 'Script, one line per scene',
                    hintText: 'Xin chào, đây là Opencut Reinforced.\nBạn có thể dựng phim ngay trên máy.',
                  ),
                ),
                const SizedBox(height: 12),
                Text(
                  'Voice source',
                  style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
                ),
                const SizedBox(height: 6),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    for (final source
                        in (kIsWeb ? const ['system'] : _voiceSources))
                      ChoiceChip(
                        key: ValueKey('voiceover-provider-$source'),
                        label: Text(_voiceSourceLabel(source)),
                        selected: _provider == source,
                        onSelected: _busy
                            ? null
                            : (selected) {
                                if (selected) unawaited(_setProvider(source));
                              },
                      ),
                  ],
                ),
                const SizedBox(height: 8),
                if (_provider == 'system') ...[
                  if (_voices.isEmpty)
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(
                          child: Text(
                            _error ??
                                'No installed voice was found. Add one in '
                                    'System Settings > Accessibility > '
                                    'Spoken Content, then retry.',
                          ),
                        ),
                        TextButton(
                          onPressed: _busy ? null : _loadVoices,
                          child: const Text('Retry'),
                        ),
                      ],
                    )
                  else
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(
                          child: DropdownButtonFormField<String>(
                            key: ValueKey(
                              'voiceover-voice-${_voice ?? 'none'}',
                            ),
                            initialValue: _voice,
                            isExpanded: true,
                            decoration: const InputDecoration(
                              border: OutlineInputBorder(),
                              labelText: 'Voice',
                            ),
                            items: [
                              for (final voice in _voices)
                                DropdownMenuItem(
                                  value: voice.name,
                                  child: Text(
                                    voice.label,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                            ],
                            onChanged: _busy
                                ? null
                                : (value) => setState(() => _voice = value),
                          ),
                        ),
                        const SizedBox(width: 8),
                        TextButton(
                          key: const ValueKey('voiceover-preview-voice'),
                          onPressed: _busy || _previewing
                              ? null
                              : _previewVoice,
                          child: Text(_previewing ? 'Speaking…' : 'Preview'),
                        ),
                        if (!kIsWeb)
                          TextButton(
                            key: const ValueKey('voiceover-manage-voices'),
                            onPressed: _busy ? null : _openVoiceSettings,
                            child: const Text('Voice settings…'),
                          ),
                      ],
                    ),
                  if (_hostEngineGateway != null) _hostLocalEnginePanel(),
                ] else if (_provider == 'local') ...[
                  _localServerPanel(),
                  const SizedBox(height: 12),
                  OrWordsWithAction(
                    words: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        TextField(
                          key: const ValueKey('voiceover-local-url'),
                          controller: _localUrl,
                          enabled: !_busy,
                          keyboardType: TextInputType.url,
                          autocorrect: false,
                          textInputAction: TextInputAction.done,
                          onSubmitted: (_) {
                            if (!_busy && !_localLoading) _loadLocalVoices();
                          },
                          // Health and voices belong to the server that answered
                          // them: typing a different address must not leave a stale
                          // sample rate or a voice list from another process.
                          onChanged: (value) {
                            if (LocalTtsService.normalizeBaseUrl(value) ==
                                _localBaseUrl) {
                              return;
                            }
                            setState(() {
                              _localHealth = null;
                              _localVoices = const [];
                              _connectError = null;
                            });
                          },
                          decoration: const InputDecoration(
                            border: OutlineInputBorder(),
                            labelText: 'Local server',
                            hintText: 'http://127.0.0.1:8000',
                            isDense: true,
                          ),
                        ),
                      ],
                    ),
                    action: TextButton(
                      key: const ValueKey('voiceover-local-connect'),
                      onPressed: _busy || _localLoading
                          ? null
                          : _loadLocalVoices,
                      child: Text(_localLoading ? 'Checking…' : 'Connect'),
                    ),
                    gap: 8,
                  ),
                  if (_connectError != null) ...[
                    const SizedBox(height: 6),
                    Semantics(
                      liveRegion: true,
                      child: Text(
                        _connectError!,
                        key: const ValueKey('voiceover-local-error'),
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    ),
                  ],
                  if (_localHealth != null) ...[
                    const SizedBox(height: 4),
                    Semantics(
                      liveRegion: true,
                      child: Text(
                        'Connected · ${_localHealth!.summary}',
                        key: const ValueKey('voiceover-local-health'),
                        style: TextStyle(color: OrColors.textSecondary),
                      ),
                    ),
                  ],
                  if (localVoiceHintText(
                        connected: _localHealth != null,
                        hasVoices: _localVoices.isNotEmpty,
                      )
                      case final hint?) ...[
                    const SizedBox(height: 4),
                    Text(hint, style: TextStyle(color: OrColors.textSecondary)),
                  ],
                  const SizedBox(height: 8),
                  DropdownButtonFormField<String>(
                    key: ValueKey('voiceover-local-voice-$_localVoiceId'),
                    initialValue: presentVoiceId(
                      _localVoices.map((voice) => voice.id),
                      _localVoiceId,
                    ),
                    isExpanded: true,
                    decoration: const InputDecoration(
                      border: OutlineInputBorder(),
                      labelText: 'Local voice',
                    ),
                    items: [
                      for (final voice in _localVoices)
                        DropdownMenuItem(
                          value: voice.id,
                          child: Tooltip(
                            message: voice.label,
                            child: Text(
                              voice.label,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                        ),
                    ],
                    onChanged: _busy
                        ? null
                        : (value) =>
                              setState(() => _localVoiceId = value ?? ''),
                  ),
                  const SizedBox(height: 6),
                  Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: TextButton.icon(
                      key: const ValueKey('voiceover-preview-local-voice'),
                      onPressed: _busy || _previewing ? null : _previewVoice,
                      icon: Icon(
                        _previewing ? Icons.graphic_eq : Icons.play_arrow,
                        size: 18,
                      ),
                      label: Text(_previewing ? 'Speaking…' : 'Preview voice'),
                    ),
                  ),
                  const SizedBox(height: 8),
                  Text(
                    'Voice cloning: choose or record a 3–8 s clip, name it, then '
                    'enrol. Only clone a voice you have the right to use.',
                    style: TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: 12,
                    ),
                  ),
                  const SizedBox(height: 6),
                  OrWordsWithAction(
                    words: Tooltip(
                      message: _localReferencePath.isEmpty
                          ? 'No reference clip yet.'
                          : _localReferencePath,
                      child: Text(
                        _localReferencePath.isEmpty
                            ? 'No reference clip yet.'
                            : _localReferencePath,
                        key: const ValueKey('voiceover-local-reference'),
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: 12,
                        ),
                      ),
                    ),
                    action: Wrap(
                      spacing: 8,
                      runSpacing: 4,
                      children: [
                        OutlinedButton(
                          key: const ValueKey('voiceover-local-choose-clip'),
                          onPressed: _busy || _localEnrolling
                              ? null
                              : _chooseReference,
                          child: const Text('Choose clip…'),
                        ),
                        TextButton(
                          key: const ValueKey('voiceover-local-record-clip'),
                          onPressed: _busy || _localEnrolling
                              ? null
                              : _recordReference,
                          child: const Text('Record…'),
                        ),
                      ],
                    ),
                    gap: 8,
                  ),
                  const SizedBox(height: 6),
                  CheckboxListTile(
                    key: const ValueKey('voiceover-local-clone-ack'),
                    value: _localCloneAcknowledged,
                    onChanged: _busy || _localEnrolling
                        ? null
                        : (value) => setState(
                            () => _localCloneAcknowledged = value ?? false,
                          ),
                    controlAffinity: ListTileControlAffinity.leading,
                    contentPadding: EdgeInsets.zero,
                    dense: true,
                    title: Text(
                      'I have the right to use this voice and clip.',
                      style: TextStyle(
                        color: OrColors.textSecondary,
                        fontSize: 12,
                      ),
                    ),
                  ),
                  OrWordsWithAction(
                    words: TextField(
                      key: const ValueKey('voiceover-local-clone-name'),
                      controller: _localVoiceName,
                      enabled: !_busy && !_localEnrolling,
                      onChanged: (_) {
                        if (_cloneNameError != null) {
                          setState(() => _cloneNameError = null);
                        }
                      },
                      decoration: InputDecoration(
                        border: const OutlineInputBorder(),
                        labelText: 'Clone name',
                        isDense: true,
                        errorText: _cloneNameError,
                      ),
                    ),
                    action: FilledButton.tonal(
                      key: const ValueKey('voiceover-local-enroll'),
                      onPressed: _busy || _localEnrolling ? null : _enrollLocal,
                      child: Text(
                        _localEnrolling ? 'Enrolling…' : 'Enrol voice',
                      ),
                    ),
                    gap: 8,
                  ),
                  if (_cloneError != null) ...[
                    const SizedBox(height: 6),
                    Semantics(
                      liveRegion: true,
                      child: Text(
                        _cloneError!,
                        key: const ValueKey('voiceover-local-clone-error'),
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    ),
                  ],
                ] else ...[
                  if (_cloudLoading) ...[
                    Row(
                      children: [
                        const SizedBox.square(
                          dimension: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        ),
                        const SizedBox(width: 8),
                        Flexible(
                          child: Text(
                            'Loading ${_provider == 'elevenlabs' ? 'ElevenLabs' : 'Azure'} voices…',
                            style: TextStyle(color: OrColors.textSecondary),
                          ),
                        ),
                      ],
                    ),
                  ] else if (_cloudError != null)
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          _cloudError!,
                          key: const ValueKey('voiceover-cloud-error'),
                          style: TextStyle(
                            color: Theme.of(context).colorScheme.error,
                          ),
                        ),
                        Row(
                          children: [
                            TextButton(
                              key: const ValueKey('voiceover-cloud-retry'),
                              onPressed: _busy ? null : _loadCloudVoices,
                              child: const Text('Retry'),
                            ),
                            TextButton(
                              onPressed: _busy ? null : _openVoiceSettings,
                              child: const Text('Voice settings…'),
                            ),
                          ],
                        ),
                      ],
                    )
                  else if (_cloudVoices.isEmpty)
                    Row(
                      children: [
                        const Expanded(
                          child: Text(
                            'No cloud voice is available for this key.',
                          ),
                        ),
                        TextButton(
                          onPressed: _busy ? null : _loadCloudVoices,
                          child: const Text('Retry'),
                        ),
                      ],
                    )
                  else
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(
                          child: DropdownButtonFormField<String>(
                            key: ValueKey(
                              'voiceover-cloud-voice-$_cloudVoiceId',
                            ),
                            initialValue: presentVoiceId(
                              _cloudVoices.map((voice) => voice.id),
                              _cloudVoiceId,
                            ),
                            isExpanded: true,
                            decoration: const InputDecoration(
                              border: OutlineInputBorder(),
                              labelText: 'Cloud voice',
                            ),
                            items: [
                              for (final voice in _cloudVoices)
                                DropdownMenuItem(
                                  value: voice.id,
                                  child: Text(
                                    voice.label,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                            ],
                            onChanged: _busy
                                ? null
                                : (value) => setState(
                                    () => _cloudVoiceId = value ?? '',
                                  ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        TextButton(
                          onPressed: _busy ? null : _openVoiceSettings,
                          child: const Text('Voice settings…'),
                        ),
                      ],
                    ),
                ],
                if (_previewError != null) ...[
                  const SizedBox(height: 6),
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      _previewError!,
                      key: const ValueKey('voiceover-preview-error'),
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  ),
                ],
                if (_provider == 'system') ...[
                  const SizedBox(height: 8),
                  Row(
                    children: [
                      const SizedBox(width: 96, child: Text('Rate')),
                      Expanded(
                        child: Slider(
                          key: const ValueKey('voiceover-rate'),
                          value: _rate,
                          min: 120,
                          max: 240,
                          divisions: 24,
                          label: '${_rate.round()} wpm',
                          onChanged: _busy
                              ? null
                              : (value) => setState(() => _rate = value),
                        ),
                      ),
                      SizedBox(
                        width: 72,
                        child: Text(
                          '${_rate.round()} wpm',
                          textAlign: TextAlign.end,
                          style: TextStyle(color: OrColors.textSecondary),
                        ),
                      ),
                    ],
                  ),
                ],
                const SizedBox(height: 8),
                Row(
                  children: [
                    const SizedBox(width: 96, child: Text('Gap')),
                    Expanded(
                      child: Slider(
                        key: const ValueKey('voiceover-gap'),
                        value: _gapMs,
                        min: 0,
                        max: 1000,
                        divisions: 20,
                        label: '${_gapMs.round()} ms',
                        onChanged: _busy
                            ? null
                            : (value) => setState(() => _gapMs = value),
                      ),
                    ),
                    SizedBox(
                      width: 72,
                      child: Text(
                        '${_gapMs.round()} ms',
                        textAlign: TextAlign.end,
                        style: TextStyle(color: OrColors.textSecondary),
                      ),
                    ),
                  ],
                ),
                if (_busy) ...[
                  const SizedBox(height: 8),
                  LinearProgressIndicator(value: _progress),
                  const SizedBox(height: 6),
                  Text(
                    _stage,
                    key: const ValueKey('voiceover-stage'),
                    style: TextStyle(color: OrColors.textSecondary),
                  ),
                ],
                if (_error != null) ...[
                  const SizedBox(height: 8),
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      _error!,
                      key: const ValueKey('voiceover-error'),
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: _busy ? null : () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('voiceover-generate'),
            onPressed: _busy || _previewing ? null : _generate,
            child: const Text('Generate and add'),
          ),
        ],
      ),
    );
  }
}

/// One hint explains why the local voice list is empty, and only one.
///
/// A server that never connected and a server that connected with no voice
/// are different problems; a server with voices needs no hint at all.
String? localVoiceHintText({required bool connected, required bool hasVoices}) {
  if (hasVoices) return null;
  if (connected) {
    return 'The server reported no voice. Enrol one from a clip below.';
  }
  return 'Press Connect to list the voices on this server.';
}

/// Keeps a dropdown value only while its item list still contains it.
///
/// A voice list can be replaced wholesale (provider switch, new server
/// address) while the previously chosen id lives on in settings; handing that
/// id to a dropdown whose items no longer contain it trips Flutter's
/// single-match assertion.
String? presentVoiceId(Iterable<String> ids, String candidate) =>
    ids.contains(candidate) ? candidate : null;
