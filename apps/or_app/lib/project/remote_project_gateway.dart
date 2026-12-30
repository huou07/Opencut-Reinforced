import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/foundation.dart' show visibleForTesting;

import '../screens/editor_media_preview.dart' show mediaDisplayName;
import '../library/catalogue_bytes.dart';
import '../support/uuid_v4.dart';
import '../support/web_low_data.dart';
import '../support/web_preview_quality.dart';
import '../support/web_preview_cache.dart';
import '../support/web_media_cache.dart';
import '../support/web_surface_origin.dart';
import 'project_error_message.dart';
import 'local_tts_engine_gateway.dart';
import 'ai_models.dart';
import 'audio_bus_level.dart';
import 'gif_conversion.dart';
import 'project_diagnostics.dart';
import 'export_profile.dart';
import 'project_gateway.dart';
import 'track_effect_fields.dart';
import 'web_media_import.dart';

/// The largest page the host answers.
///
/// The core refuses pages above `MAX_TIMELINE_CLIP_PAGE_SIZE` /
/// `MAX_MEDIA_PAGE_SIZE` / `MAX_TIMELINE_MARKER_PAGE_SIZE` (100 today,
/// `crates/or_core/src/application/mod.rs:63-65`) with `INVALID_ARGUMENTS`.
/// Asking for more is a refusal rather than a bigger page, and the page then
/// cannot read a track it was just able to select: every paged read here has to
/// stay at or under this number.
const _hostPageLimit = 100;

/// The channel a browser uses to reach the core running on the host.
///
/// It is an interface, not an HTTP client, so the gateway below can be tested on
/// a machine with no browser and no network: the test hands it a transport that
/// records what it was asked to send.
abstract interface class RemoteProjectTransport {
  /// Sends one request to a host path and returns the decoded JSON object.
  Future<Map<String, Object?>> post(String path, Map<String, Object?> body);

  /// Reads one host path. The handshake is the only reader today: it asks
  /// `/api/session` which project the host has open.
  Future<Map<String, Object?>> get(String path);

  /// The changes the host announces, as `/api/events` writes them.
  ///
  /// A page that only polls would draw a timeline that is right when asked and wrong
  /// in between; the window's own editor redraws from these announcements, and the page
  /// has to hear the same ones.
  Stream<Map<String, Object?>> events();
}

/// A transport that can carry bytes, which only the browser's own can.
///
/// Separate from [RemoteProjectTransport] rather than a fourth member on it: every lane
/// that replays JSON would otherwise have to answer a picture it never draws.
abstract interface class RemoteBinaryTransport {
  /// Reads one host path and returns its body unparsed.
  Future<Uint8List> getBytes(String path);
}

/// One binary reply plus the response headers this client reads.
class RemoteBinaryReply {
  const RemoteBinaryReply({required this.bytes, required this.headers});

  final Uint8List bytes;
  final Map<String, String> headers;
}

/// A binary transport that can also expose response headers.
///
/// Separate from [RemoteBinaryTransport] so test fakes that only answer bytes do
/// not have to grow an HTTP header map; the browser implementation supplies it
/// for the preview statistics readout.
abstract interface class RemoteBinaryMetaTransport {
  Future<RemoteBinaryReply> getBytesWithMeta(String path);
}

/// A binary transport that can post a combined request and read headers.
///
/// The web playback loop uses this for `/api/preview/tick-frame`: one POST
/// advances the host clock and returns the preset picture with the new state in
/// response headers, so a frame no longer waits behind a separate state read and
/// a second frame fetch.
abstract interface class RemoteBinaryPostMetaTransport {
  Future<RemoteBinaryReply> postBytesWithMeta(String path);
}

/// A binary POST transport that carries a JSON request body and returns headers.
///
/// The paused scrub path uses this for `/api/preview/seek-frame`: one POST both
/// seeks the host runtime and returns the preset JPEG with the state in headers.
abstract interface class RemoteBinaryPostJsonMetaTransport {
  Future<RemoteBinaryReply> postBytesJsonWithMeta(
    String path,
    Map<String, Object?> body,
  );
}

/// A transport that can carry a file TO the host, which only the browser's can.
///
/// The window imports a path; a page has no path to give, so it hands the bytes it
/// read from the person's own disk. Separate from [RemoteProjectTransport] for the
/// same reason [RemoteBinaryTransport] is: a lane that replays JSON should not have
/// to answer a body that is a file.
abstract interface class RemoteUploadTransport {
  /// Sends one host path whose body is [bytes], and returns its JSON answer.
  Future<Map<String, Object?>> postBytes(String path, Uint8List bytes);
}

/// A transport that can send one resumable upload chunk with PUT.
abstract interface class RemoteChunkUploadTransport {
  Future<Map<String, Object?>> putBytes(String path, Uint8List bytes);
}

/// One change the host announced: which project revision it left behind, and whether
/// anything is unsaved.
///
/// Parsed from the `data:` line of the host's server-sent events, whose body is
/// `{ "sequence": N, "kind": "project_changed" | "project_saved" | "session_closing",
/// "project_revision": M, "dirty": bool }` (`crates/or_web/src/server.rs:783`).
class RemoteHostEvent {
  const RemoteHostEvent({
    required this.sequence,
    required this.kind,
    required this.projectRevision,
    required this.dirty,
  });

  final int sequence;
  final String kind;
  final int projectRevision;
  final bool dirty;

  /// Whether this announcement still leaves the session open.
  bool get keepsSession => kind != 'session_closing';

  /// Reads one announced frame, or null when it is not one this page understands.
  ///
  /// Null rather than an exception: an event this build does not know is a newer host
  /// saying something, not a reason to stop listening.
  static RemoteHostEvent? tryParse(Object? data) {
    Object? decoded = data;
    if (data is String) {
      try {
        decoded = jsonDecode(data);
      } on FormatException {
        return null;
      }
    }
    if (decoded is! Map<String, Object?>) return null;
    final sequence = decoded['sequence'];
    final kind = decoded['kind'];
    final revision = decoded['project_revision'];
    final dirty = decoded['dirty'];
    if (sequence is! int || kind is! String || revision is! int) return null;
    return RemoteHostEvent(
      sequence: sequence,
      kind: kind,
      projectRevision: revision,
      dirty: dirty is bool ? dirty : false,
    );
  }
}

/// Asks the host which project it has open and returns a gateway pointed at it.
///
/// The three identifiers come from `/api/session`, which the host answers with the
/// flattened `project.summary` query result (`ProjectSummary` in
/// `crates/or_core/src/application/types.rs:2722`): `project_id`,
/// `project_instance_id`, `project_revision`.
Future<RemoteProjectGateway> attachToHostSurface(
  RemoteProjectTransport transport,
) async {
  final gateway = RemoteProjectGateway(transport: transport);
  await gateway.ensureAttached();
  return gateway;
}

/// What the browser hands back for a project the host has open.
///
/// It carries the gateway rather than a second copy of the identifiers, so there is
/// one place that knows which revision the next command is written against.
class RemoteProjectSession
    implements ProjectSessionHandle, ProjectLutHandle, ProjectTransitionHandle {
  const RemoteProjectSession(this.gateway, {this.id = ''});

  @override
  Future<List<String>> listLuts() => gateway.listLuts();

  @override
  Future<ProjectLutImport> importLut({
    required String path,
    String name = '',
  }) => gateway.importLut(path: path, name: name);

  @override
  Future<bool> removeLut(String name) => gateway.removeLut(name);

  @override
  Future<List<ProjectTransitionPreset>> listTransitionPresets() =>
      gateway.listTransitionPresets();

  @override
  Future<ProjectTransitionSave> saveTransitionPreset({
    required String trackId,
    required String clipId,
    required String name,
    required bool outgoing,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  }) => gateway.saveTransitionPreset(
    trackId: trackId,
    clipId: clipId,
    name: name,
    outgoing: outgoing,
    licence: licence,
  );

  @override
  Future<bool> deleteTransitionPreset(String name) =>
      gateway.deleteTransitionPreset(name);

  @override
  Future<List<ProjectShaderSummary>> listShaders() => gateway.listShaders();

  @override
  Future<ProjectActionResult> addShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required String source,
  }) => gateway.addShader(session, current, name: name, source: source);

  @override
  Future<ProjectActionResult> updateShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
    required String name,
    required String source,
  }) => gateway.updateShader(
    session,
    current,
    shaderId: shaderId,
    name: name,
    source: source,
  );

  @override
  Future<ProjectActionResult> removeShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
  }) => gateway.removeShader(session, current, shaderId: shaderId);

  final RemoteProjectGateway gateway;

  /// The project this tab names on the host.
  ///
  /// The gateway keeps one editor identity at a time because every existing
  /// method reads it; a tab carries its id so switching tabs can restore that
  /// identity without a second copy of the whole gateway.
  final String id;
}

/// One tab's host identity: which project, which run, and the next revision.
class _RemoteIdentity {
  _RemoteIdentity({
    required this.projectId,
    required this.projectInstanceId,
    required this.path,
    required this.name,
    required this.revision,
    required this.dirty,
  });

  final String projectId;
  final String projectInstanceId;
  final String path;
  final String name;
  int revision;
  bool dirty;
}

/// The [ProjectGateway] a browser uses.
///
/// The application channel is generic: `POST /api/query` and `POST /api/command`
/// carry the same `ApplicationRequest` envelopes the desktop window's own core
/// deserialises (`#[serde(tag = "kind", content = "request")]`,
/// `crates/or_core/src/application/types.rs:3242`), which is why one transport
/// can reach every command and query without a route per feature.
///
/// Everything not yet routed through [query] and [command] throws: a browser that
/// silently did nothing would look like a browser that worked, and the point of
/// this seam is that the remaining work is visible in one list.
class RemoteProjectGateway
    implements
        ProjectGateway,
        ProjectPreviewStatsGateway,
        ProjectPreviewDisplayGateway,
        WebMediaImportGateway,
        ProjectSaveAsGateway,
        LocalTtsEngineGateway,
        HostRecentProjects,
        ProjectAiGenerationGateway,
        ProjectDiagnosticsGateway,
        ProjectAiModelGateway,
        ProjectAiModelDownloadGateway,
        GifConversionGateway,
        TimelineBusLevelGateway,
        ProjectPreviewSeekFrameGateway,
        ProjectPreviewFrameGateway,
        ProjectPreviewCacheGateway,
        ProjectRemoteCacheGateway,
        ProjectPreviewAudioGateway,
        ProjectRefreshSnapshotGateway,
        TranscriptionModelHostDownloadGateway {
  RemoteProjectGateway({
    required this.transport,
    this.projectId = '',
    this.projectInstanceId = '',
    this.revision = 0,
    this.name = '',
    this.dirty = false,
    WebPreviewCache? previewCache,
  }) : previewFrameCache = previewCache ?? WebPreviewCache();

  final RemoteProjectTransport transport;

  /// Three-tier browser frame cache (decoded images, raw JPEG RAM, IndexedDB).
  final WebPreviewCache previewFrameCache;
  String _previewCacheProject = '';
  int _previewCacheRevision = -1;

  /// Which project on the host this browser is looking at. Empty until the
  /// handshake has run.
  String projectId;

  /// Which run of that project: a reopened file is a different instance, and the
  /// host refuses a revision from a run that has ended.
  String projectInstanceId;

  /// The revision the next command will be written against, as the host last
  /// reported it.
  int revision;

  /// The name the host reports, which is what the window shows too.
  String name;

  /// Where the active project lives on the host. Empty for a project the host
  /// opened from bytes.
  String path = '';

  /// Whether the host has unsaved changes, as `/api/session` reports it (the
  /// surface adds `dirty` beside the flattened summary).
  bool dirty;

  /// Whether the handshake has run.
  bool get attached => projectId.isNotEmpty;

  /// Every project this page has open, keyed by project id.
  ///
  /// A tab switch is an identity swap, not a second gateway: the shell already
  /// calls one method at a time, and keeping the map here leaves the hundred
  /// methods that read `projectId` unchanged.
  final Map<String, _RemoteIdentity> _identities = {};
  String? _currentIdentityId;

  Future<void>? _attaching;

  /// Identical reads already in flight share one HTTP round trip over a VPN.
  final Map<String, Future<Map<String, Object?>>> _inflightQueries = {};
  int? _mediaFactsCacheRevision;
  Map<String, ({String name, bool hasAudio})>? _mediaFactsCache;
  int? _sequenceNamesCacheRevision;
  Map<String, String>? _sequenceNamesCache;

  /// Reads `/api/session` once, however many calls ask at the same time.
  ///
  /// A failed attach is not remembered: the host may be starting, and a page that
  /// gave up on its first attempt would need a reload to recover.
  Future<void> ensureAttached() {
    if (attached) return Future<void>.value();
    return _attaching ??= _attach();
  }

  Future<void> _attach() async {
    try {
      await _refreshSession();
    } catch (_) {
      _attaching = null;
      rethrow;
    }
  }

  /// Reads the host's current session and adopts its identity, revision and
  /// dirty flag.
  ///
  /// The handshake copy ages: a command bumps the revision and a save clears the
  /// dirty flag, and a close flow that read the handshake's `dirty: false` skipped
  /// the unsaved-changes prompt and sent `/api/close` straight into a
  /// `WEB_UNSAVED_CHANGES` refusal. `summary()` must therefore ask again rather
  /// than repeat the first answer.
  Future<void> _refreshSession() async {
    final session = await transport.get('/api/session');
    final project = session['project_id'];
    final instance = session['project_instance_id'];
    final revision0 = session['project_revision'];
    if (project is! String ||
        project.isEmpty ||
        instance is! String ||
        revision0 is! int) {
      throw const ProjectGatewayException(
        'WEB_SESSION_UNREADABLE',
        'the host did not describe the project it has open',
      );
    }
    projectId = project;
    projectInstanceId = instance;
    revision = revision0;
    final reportedName = session['name'];
    if (reportedName is String) name = reportedName;
    final reportedPath = session['path'];
    if (reportedPath is String) path = reportedPath;
    final reportedDirty = session['dirty'];
    if (reportedDirty is bool) dirty = reportedDirty;
    if (projectId.isNotEmpty) {
      _rememberCurrent();
      _currentIdentityId = _sessionKey(
        projectId: projectId,
        projectInstanceId: projectInstanceId,
      );
    }
  }

  String _sessionKey({
    required String projectId,
    required String projectInstanceId,
  }) => projectInstanceId.isNotEmpty ? projectInstanceId : projectId;

  void _rememberCurrent() {
    if (projectId.isEmpty) return;
    _identities[_sessionKey(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
    )] = _RemoteIdentity(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
      path: path,
      name: name,
      revision: revision,
      dirty: dirty,
    );
  }

  void _applyIdentity(_RemoteIdentity identity) {
    projectId = identity.projectId;
    projectInstanceId = identity.projectInstanceId;
    path = identity.path;
    revision = identity.revision;
    name = identity.name;
    dirty = identity.dirty;
  }

  _RemoteIdentity? _identityForPath(String requestedPath) {
    for (final identity in _identities.values) {
      if (identity.path == requestedPath) return identity;
    }
    return null;
  }

  /// Makes one tab's project the identity the next request is aimed at.
  ///
  /// The host moves its own active pointer too, because preview, save and the
  /// assistant follow it. A command envelope still names its project, so an edit
  /// from a background tab cannot land on the tab in front.
  Future<void> activate(ProjectSessionHandle session) async {
    final id = session is RemoteProjectSession ? session.id : '';
    if (id.isEmpty) {
      await ensureAttached();
      return;
    }
    final identity = _identities[id];
    if (identity == null) {
      await _refreshSession();
      return;
    }
    if (id == _currentIdentityId && attached) return;
    if (id != _currentIdentityId) _resetPreviewTransfer();
    _currentIdentityId = id;
    _applyIdentity(identity);
    await transport.post('/api/projects/activate', {
      'project_id': identity.projectId,
      'project_instance_id': identity.projectInstanceId,
    });
    await _refreshSession();
  }

  /// Opens a project on the host, then attaches to it.
  ///
  /// The browser cannot read the host's disk, but the host process can. An empty
  /// [path] keeps the old meaning: attach to whatever project the window already
  /// has open. A real path asks the host to open that file, then the handshake
  /// reads the project identity the host actually created.
  @override
  Future<List<HostRecentProject>> recentHostProjects() async {
    try {
      final answer = await transport.get('/api/projects/recent');
      final raw = answer['projects'];
      if (raw is! List) return const [];
      return [
        for (final item in raw)
          if (item is Map && item['path'] is String)
            HostRecentProject(
              path: item['path'] as String,
              name:
                  item['name'] is String && (item['name'] as String).isNotEmpty
                  ? item['name'] as String
                  : (item['path'] as String),
              open: item['open'] == true,
            ),
      ];
    } catch (_) {
      return const [];
    }
  }

  @override
  Future<String> suggestedProjectPath(String name) async {
    try {
      final answer = await transport.get(
        '/api/projects/suggested-path?name=${Uri.encodeQueryComponent(name)}',
      );
      final path = answer['path'];
      if (path is String && path.isNotEmpty) return path;
    } catch (_) {}
    return name;
  }

  /// Adopts a tab the host already lists, without moving the host's active
  /// pointer. Session restore adopts every remembered tab this way, then
  /// activates only the tab that was in front.
  ProjectSessionHandle adoptOpenProject({
    required String projectId,
    required String projectInstanceId,
    required String path,
    String name = '',
  }) {
    final id = _sessionKey(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
    );
    _identities[id] = _RemoteIdentity(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
      path: path,
      name: name,
      revision: 0,
      dirty: false,
    );
    return RemoteProjectSession(this, id: id);
  }

  @override
  Future<ProjectSessionHandle> openProject(String requestedPath) async {
    if (requestedPath.isEmpty) {
      await ensureAttached();
      _rememberCurrent();
      final id = projectId.isEmpty
          ? ''
          : _sessionKey(
              projectId: projectId,
              projectInstanceId: projectInstanceId,
            );
      _currentIdentityId = id.isEmpty ? null : id;
      return RemoteProjectSession(this, id: id);
    }
    // A project already open in this page is a tab switch, not a second host.
    final known = _identityForPath(requestedPath);
    if (known != null) {
      final session = RemoteProjectSession(
        this,
        id: _sessionKey(
          projectId: known.projectId,
          projectInstanceId: known.projectInstanceId,
        ),
      );
      await activate(session);
      return session;
    }
    await transport.post('/api/projects/open', {'path': requestedPath});
    await _refreshSession();
    _rememberCurrent();
    final id = _sessionKey(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
    );
    _currentIdentityId = id;
    return RemoteProjectSession(this, id: id);
  }

  /// Creates a project on the host, then attaches to it.
  @override
  Future<ProjectSessionHandle> createProject(
    String requestedPath,
    String requestedName,
  ) async {
    final known = _identityForPath(requestedPath);
    if (known != null) {
      final session = RemoteProjectSession(
        this,
        id: _sessionKey(
          projectId: known.projectId,
          projectInstanceId: known.projectInstanceId,
        ),
      );
      await activate(session);
      return session;
    }
    await transport.post('/api/projects/create', {
      'path': requestedPath,
      'name': requestedName,
    });
    await _refreshSession();
    _rememberCurrent();
    final id = _sessionKey(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
    );
    _currentIdentityId = id;
    return RemoteProjectSession(this, id: id);
  }

  @override
  Future<void> saveProjectAs(ProjectSessionHandle session, String path) async {
    await ensureAttached();
    await transport.post('/api/projects/save-as', {'path': path});
  }

  /// Forgets which project this gateway was attached to, so the next call
  /// performs a fresh handshake instead of reusing a closed session's identity.
  void _forgetAttachment() {
    projectId = '';
    projectInstanceId = '';
    path = '';
    revision = 0;
    name = '';
    dirty = false;
    _attaching = null;
    _currentIdentityId = null;
    _inflightQueries.clear();
    _mediaFactsCacheRevision = null;
    _mediaFactsCache = null;
    _sequenceNamesCacheRevision = null;
    _sequenceNamesCache = null;
  }

  /// The timeline's tracks, as the window's own track list draws them.
  ///
  /// The answer is the version-2 shape (`timeline_tracks_v2`), which is what the same
  /// query returns over the bridge; the version is asked for explicitly because the
  /// host answers v1 for schema 1 and the two disagree about what a track carries.
  @override
  Future<ProjectTimelineTracks> listTimelineTracks(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final result = await query('timeline.tracks', const {}, 2);
    return _timelineTracksFrom(result);
  }

  ProjectTimelineTracks _timelineTracksFrom(Map<String, Object?> result) {
    final tracks = result['timeline_tracks_v2'];
    if (tracks is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_TRACKS_UNREADABLE',
        'the host did not list the timeline\'s tracks',
      );
    }
    _takeRevision(result);
    return ProjectTimelineTracks(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: BigInt.from(revision),
      items: [
        for (final value in tracks)
          if (value is Map<String, Object?>) _track(value),
      ],
    );
  }

  void _takeRevision(Map<String, Object?> result) {
    final reported = result['project_revision'];
    if (reported is int) revision = reported;
    _rememberCurrent();
  }

  ProjectTimelineTrack _track(Map<String, Object?> value) =>
      ProjectTimelineTrack(
        trackId: _string(value, 'track_id'),
        kind: _trackKind(_string(value, 'kind')),
        clipCount: _integer(value, 'clip_count'),
        state: _trackState(value['state']),
      );

  /// The states the host writes. An unknown value is an error rather than a guess:
  /// a track drawn in the wrong lane is worse than a sentence saying so.
  ProjectTimelineTrackKind _trackKind(String value) => switch (value) {
    'video' => ProjectTimelineTrackKind.video,
    'audio' => ProjectTimelineTrackKind.audio,
    'text' => ProjectTimelineTrackKind.text,
    'caption' => ProjectTimelineTrackKind.caption,
    _ => throw ProjectGatewayException(
      'WEB_TRACK_KIND_UNKNOWN',
      'the host named a track kind this page does not know: $value',
    ),
  };

  /// A v2 track state carries four flags and leaves the mix fields to the window's
  /// defaults, which is why this reads them with defaults rather than requiring them.
  ProjectTimelineTrackState _trackState(Object? value) {
    if (value is! Map<String, Object?>) {
      return ProjectTimelineTrackState.defaults;
    }
    return ProjectTimelineTrackState(
      locked: _flag(value, 'locked'),
      visible: _flag(value, 'visible', fallback: true),
      muted: _flag(value, 'muted'),
      solo: _flag(value, 'solo'),
      gainMillidecibels: _integer(value, 'gain_millidecibels', fallback: 0),
      panBasisPoints: _integer(value, 'pan_basis_points', fallback: 0),
      bus: value['bus'] is String ? value['bus']! as String : null,
      sendBasisPoints: _integer(value, 'send_basis_points', fallback: 0),
      sendIsPreFader: _flag(value, 'send_is_pre_fader'),
      effects: _trackEffects(value['effects']),
    );
  }

  /// The track's grade, in the tagged form the project stores.
  ///
  /// The map is kept verbatim beside the flat fields: a write has to hand the engine
  /// back what it read, and the parameter names are the engine's to choose.
  List<ProjectTrackEffect> _trackEffects(Object? value) {
    if (value is! List<Object?>) return const [];
    final effects = <ProjectTrackEffect>[];
    for (final entry in value) {
      if (entry is! Map<String, Object?>) continue;
      final id = _string(entry, 'kind');
      final parameters = _parameters(entry);
      final slots = trackEffectSlots(id, parameters);
      effects.add(
        ProjectTrackEffect(
          id: id,
          amountMilli: slots.amount,
          radiusMilli: slots.radius,
          levels: slots.levels,
          parameters: parameters,
        ),
      );
    }
    return effects;
  }

  Map<String, Object?> _parameters(Map<String, Object?> entry) {
    final value = entry['parameters'];
    return value is Map<String, Object?> ? value : const {};
  }

  String _string(Map<String, Object?> answer, String key, {String? fallback}) {
    final value = answer[key];
    if (value is String) return value;
    if (fallback != null) return fallback;
    throw ProjectGatewayException(
      'WEB_FIELD_MISSING',
      'the host did not report $key',
    );
  }

  int _integer(Map<String, Object?> answer, String key, {int? fallback}) {
    final value = answer[key];
    if (value is int) return value;
    if (fallback != null) return fallback;
    throw ProjectGatewayException(
      'WEB_FIELD_MISSING',
      'the host did not report $key',
    );
  }

  bool _flag(Map<String, Object?> answer, String key, {bool fallback = false}) {
    final value = answer[key];
    if (value is bool) return value;
    return fallback;
  }

  /// One page of a track's clips, in the version-2 shape the window draws.
  ///
  /// Only what a timeline strip needs is decoded here: the clip's place, its length
  /// and what it holds. The visual and audio settings are their own gateway calls
  /// (`getTimelineClipVisualSettings`, `getTimelineClipAudioSettings`) and are not
  /// carried by this page in the first place, so a clip that draws is not a promise
  /// that its inspector is routed.
  @override
  Future<ProjectTimelineClipPage> listTimelineClips(
    ProjectSessionHandle session, {
    required String trackId,
    required int offset,
    required int limit,
  }) async {
    await ensureAttached();
    final result = await query('timeline.clips', {
      'track_id': trackId,
      'offset': offset,
      // The host refuses a page above its own cap, so a caller asking for more
      // would get a refusal instead of a page.
      'limit': limit.clamp(1, _hostPageLimit),
    }, 2);
    final media = await _mediaFacts();
    var hasCompounds = false;
    final page = result['timeline_clip_page_v2'];
    if (page is Map<String, Object?>) {
      final items = page['items'];
      if (items is List<Object?>) {
        for (final row in items) {
          if (row is Map<String, Object?> &&
              row['content'] is Map<String, Object?> &&
              (row['content']! as Map<String, Object?>)['sequence'] is String) {
            hasCompounds = true;
            break;
          }
        }
      }
    }
    final sequenceNames = hasCompounds
        ? await _sequenceNames()
        : const <String, String>{};
    return _clipPageFrom(
      result,
      trackId: trackId,
      offset: offset,
      limit: limit,
      media: media,
      sequenceNames: sequenceNames,
    );
  }

  ProjectTimelineClipPage _clipPageFrom(
    Map<String, Object?> result, {
    required String trackId,
    required int offset,
    required int limit,
    required Map<String, ({String name, bool hasAudio})> media,
    required Map<String, String> sequenceNames,
  }) {
    final page = result['timeline_clip_page_v2'];
    if (page is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIPS_UNREADABLE',
        'the host did not page that track\'s clips',
      );
    }
    _takeRevision(result);
    final items = page['items'];
    final rows = <Map<String, Object?>>[
      if (items is List<Object?>)
        for (final value in items)
          if (value is Map<String, Object?>) value,
    ];
    return ProjectTimelineClipPage(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: BigInt.from(revision),
      trackId: _string(page, 'track_id', fallback: trackId),
      items: [
        for (final value in rows) _sequenceClip(value, media, sequenceNames),
      ],
      totalCount: _integer(page, 'total_count', fallback: 0),
      offset: _integer(page, 'offset', fallback: offset),
      limit: _integer(page, 'limit', fallback: limit),
      nextOffset: page['next_offset'] is int
          ? page['next_offset']! as int
          : null,
    );
  }

  /// The content kinds a version-2 clip can hold. Anything else is refused rather
  /// than drawn as media, because a caption drawn as a picture is a lie about what
  /// the timeline contains.
  ProjectTimelineClipContentKind _contentKind(String value) => switch (value) {
    'media' => ProjectTimelineClipContentKind.media,
    'text' => ProjectTimelineClipContentKind.text,
    'caption' => ProjectTimelineClipContentKind.caption,
    'sequence' || 'compound' => ProjectTimelineClipContentKind.compound,
    _ => throw ProjectGatewayException(
      'WEB_CLIP_KIND_UNKNOWN',
      'the host named a clip kind this page does not know: $value',
    ),
  };

  ProjectRationalTime _rational(Object? value) {
    if (value is Map<String, Object?>) {
      final numerator = value['numerator'];
      final denominator = value['denominator'];
      if (numerator is int && denominator is int) {
        return ProjectRationalTime(BigInt.from(numerator), denominator);
      }
    }
    throw const ProjectGatewayException(
      'WEB_TIME_UNREADABLE',
      'the host reported a time this page cannot read',
    );
  }

  ProjectRationalTime? _rationalOrNull(Object? value) =>
      value == null ? null : _rational(value);

  /// A rate as the host writes it, or null when the programme has none yet.
  ///
  /// An unpaced sequence has no rate to report, and a zero denominator would be a
  /// number the page cannot divide by; both are absent rather than invented.
  ProjectRationalRate? _rateOrNull(Object? value) {
    if (value is! Map<String, Object?>) return null;
    final numerator = value['numerator'];
    final denominator = value['denominator'];
    if (numerator is int && denominator is int && denominator > 0) {
      return ProjectRationalRate(numerator, denominator);
    }
    return null;
  }

  /// The sequence's own settings: the rate it plays at, the canvas it draws on,
  /// its shutter and its master output.
  @override
  Future<ProjectTimelineSequenceSettings> timelineSequenceSettings(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final result = await query('timeline.sequence.settings');
    final settings = result['timeline_sequence_settings'];
    if (settings is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_SETTINGS_UNREADABLE',
        'the host did not describe the sequence',
      );
    }
    _takeRevision(result);
    final rate = settings['sequence_frame_rate'];
    final canvas = settings['sequence_canvas'];
    final shutter = settings['shutter'];
    final master = settings['master'];
    final masterMap = master is Map<String, Object?>
        ? master
        : const <String, Object?>{};
    return ProjectTimelineSequenceSettings(
      sequenceFrameRate: rate is Map<String, Object?>
          ? ProjectRationalRate(
              _integer(rate, 'numerator'),
              _integer(rate, 'denominator'),
            )
          : null,
      sequenceCanvas: canvas is Map<String, Object?>
          ? ProjectSequenceCanvas(
              _integer(canvas, 'width'),
              _integer(canvas, 'height'),
            )
          : null,
      shutterBasisPoints: shutter is Map<String, Object?>
          ? _integer(shutter, 'fraction_basis_points', fallback: 0)
          : 0,
      masterGainMillidecibels: _integer(
        masterMap,
        'gain_millidecibels',
        fallback: 0,
      ),
      masterCeilingMillidecibels: masterMap['ceiling_millidecibels'] is int
          ? masterMap['ceiling_millidecibels']! as int
          : null,
    );
  }

  @override
  Future<ProjectDiagnostics> loadProjectDiagnostics(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final result = await query('project.validate');
    _takeRevision(result);
    return ProjectDiagnostics.fromQueryResult(result);
  }

  @override
  Future<ProjectAiModelCatalog> aiModels() async {
    final answer = await transport.get('/api/ai-models');
    return ProjectAiModelCatalog.fromMap(answer);
  }

  @override
  Future<ProjectAiModelActionResult> installAiModel({
    required String modelId,
    required String sourcePath,
  }) async {
    try {
      final answer = await transport.post('/api/ai-models/install', {
        'model_id': modelId,
        'source_path': sourcePath,
      });
      return parseAiModelActionResult(answer);
    } on ProjectGatewayException catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: false,
        code: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  @override
  Future<ProjectAiModelActionResult> removeAiModel(String modelId) async {
    try {
      final answer = await transport.post('/api/ai-models/remove', {
        'model_id': modelId,
      });
      return parseAiModelActionResult(answer);
    } on ProjectGatewayException catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: true,
        code: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  @override
  Future<ProjectAiModelActionResult> downloadAiModel(String modelId) async {
    try {
      final answer = await transport.post('/api/ai-models/download', {
        'model_id': modelId,
      });
      return parseAiModelActionResult(answer);
    } on ProjectGatewayException catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: false,
        code: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  Future<List<String>> listLuts() async {
    await ensureAttached();
    final answer = await transport.get('/api/luts');
    final raw = answer['luts'];
    if (raw is! List) return const [];
    return [
      for (final item in raw)
        if (item is Map<String, Object?> && item['name'] is String)
          item['name']! as String,
    ];
  }

  Future<ProjectLutImport> importLut({
    required String path,
    String name = '',
  }) async {
    try {
      await ensureAttached();
      final answer = await transport.post('/api/luts/import', {
        'path': path,
        'name': name,
      });
      return ProjectLutImport(
        ok: answer['ok'] == true,
        code: answer['code']?.toString() ?? '',
        message: answer['message']?.toString() ?? '',
        name: answer['name']?.toString() ?? '',
        size: answer['size'] is int ? answer['size']! as int : 0,
        is3d: answer['is_3d'] == true,
      );
    } on ProjectGatewayException catch (error) {
      return ProjectLutImport(
        ok: false,
        code: error.code,
        message: projectErrorMessage(error),
        name: '',
        size: 0,
        is3d: false,
      );
    }
  }

  Future<bool> removeLut(String name) async {
    await ensureAttached();
    final answer = await transport.post('/api/luts/remove', {'name': name});
    return answer['removed'] == true;
  }

  Future<List<ProjectTransitionPreset>> listTransitionPresets() async {
    await ensureAttached();
    final answer = await transport.get('/api/effects/transitions');
    final raw = answer['presets'];
    if (raw is! List) return const [];
    int intValue(Object? value) => value is int
        ? value
        : value is BigInt
        ? value.toInt()
        : int.tryParse('$value') ?? 0;
    ProjectTimelineTransitionEasing easing(Object? value) =>
        switch (intValue(value)) {
          1 => ProjectTimelineTransitionEasing.accelerating,
          2 => ProjectTimelineTransitionEasing.settling,
          3 => ProjectTimelineTransitionEasing.deliberate,
          _ => ProjectTimelineTransitionEasing.steady,
        };
    return [
      for (final item in raw)
        if (item is Map<String, Object?>)
          ProjectTransitionPreset(
            name: item['name']?.toString() ?? '',
            slug: item['slug']?.toString() ?? '',
            kind: item['kind']?.toString() ?? '',
            kindLabel: item['kind_label']?.toString() ?? '',
            duration: ProjectRationalTime(
              BigInt.from(intValue(item['duration_numerator'])),
              intValue(item['duration_denominator']) <= 0
                  ? 1
                  : intValue(item['duration_denominator']),
            ),
            summary: item['summary']?.toString() ?? '',
            easing: easing(item['easing']),
            side: ProjectTransitionSide.fromWireName(item['side']?.toString()),
            licence: item['licence']?.toString() ?? '',
            needsCredit: item['needs_credit'] == true,
            commercialUse: item['commercial_use'] == true,
            author: item['author']?.toString() ?? '',
            origin: item['origin']?.toString() ?? '',
            source: item['source']?.toString() ?? '',
            attribution: item['attribution']?.toString() ?? '',
          ),
    ];
  }

  Future<ProjectTransitionSave> saveTransitionPreset({
    required String trackId,
    required String clipId,
    required String name,
    required bool outgoing,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  }) async {
    try {
      await ensureAttached();
      final answer = await transport.post('/api/effects/transitions/save', {
        'track_id': trackId,
        'clip_id': clipId,
        'name': name,
        'outgoing': outgoing,
        'licence': licence.licence,
        'author': licence.author,
        'origin': licence.origin,
        'source': licence.source,
      });
      return ProjectTransitionSave(
        ok: answer['ok'] == true,
        code: answer['code']?.toString() ?? '',
        message: answer['message']?.toString() ?? '',
      );
    } on ProjectGatewayException catch (error) {
      return ProjectTransitionSave(
        ok: false,
        code: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  Future<bool> deleteTransitionPreset(String name) async {
    await ensureAttached();
    final answer = await transport.post('/api/effects/transitions/delete', {
      'name': name,
    });
    return answer['deleted'] == true;
  }

  Future<List<ProjectShaderSummary>> listShaders() async {
    await ensureAttached();
    final result = await query('project.shaders');
    _takeRevision(result);
    final raw = result['project_shaders'];
    if (raw is! List) return const [];
    return [
      for (final entry in raw)
        if (entry is Map<String, Object?>)
          ProjectShaderSummary(
            id: entry['id']?.toString() ?? '',
            name: entry['name']?.toString() ?? '',
            source: entry['source']?.toString() ?? '',
          ),
    ];
  }

  Future<ProjectActionResult> addShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required String source,
  }) async {
    try {
      return await _actionFromCommand('shader.add', {
        'shader_id': uuidV4(),
        'name': name,
        'source': source,
      }, session);
    } on ProjectGatewayException catch (error) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  Future<ProjectActionResult> updateShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
    required String name,
    required String source,
  }) async {
    try {
      return await _actionFromCommand('shader.update', {
        'shader_id': shaderId,
        'name': name,
        'source': source,
      }, session);
    } on ProjectGatewayException catch (error) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  Future<ProjectActionResult> removeShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
  }) async {
    try {
      return await _actionFromCommand('shader.remove', {
        'shader_id': shaderId,
      }, session);
    } on ProjectGatewayException catch (error) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
  }

  @override
  Future<ProjectAiGenerationStatus> aiGenerationSettings(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final result = await query('project.ai_generation');
    final state = result['project_ai_generation'];
    if (state is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_AI_GENERATION_UNREADABLE',
        'the host did not describe the AI generation settings',
      );
    }
    _takeRevision(result);
    final effective = state['effective'];
    if (effective is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_AI_GENERATION_UNREADABLE',
        'the host did not describe the AI generation settings',
      );
    }
    final rate = effective['frame_rate'];
    final rateMap = rate is Map<String, Object?>
        ? rate
        : const <String, Object?>{};
    final assets = <ProjectGeneratedAsset>[];
    final rawAssets = state['generated_assets'];
    if (rawAssets is List) {
      for (final raw in rawAssets) {
        if (raw is! Map<String, Object?>) continue;
        final assetRate = raw['frame_rate'];
        final assetRateMap = assetRate is Map<String, Object?>
            ? assetRate
            : const <String, Object?>{};
        final differences = raw['differences'];
        assets.add(
          ProjectGeneratedAsset(
            mediaId: raw['media_id']?.toString() ?? '',
            kind: raw['kind']?.toString() ?? '',
            source: raw['source'] is String ? raw['source']! as String : null,
            width: _integer(raw, 'width', fallback: 0),
            height: _integer(raw, 'height', fallback: 0),
            frameRateNumerator: _integer(
              assetRateMap,
              'numerator',
              fallback: 0,
            ),
            frameRateDenominator: _integer(
              assetRateMap,
              'denominator',
              fallback: 1,
            ),
            compatible: raw['compatible'] == true,
            differences: differences is List
                ? differences.map((value) => value.toString()).toList()
                : const [],
            exportNeedsRegeneration: raw['export_needs_regeneration'] == true,
          ),
        );
      }
    }
    final warning = state['export_warning'];
    return ProjectAiGenerationStatus(
      stored: state['settings'] != null,
      settings: ProjectAiGenerationSettings(
        width: _integer(effective, 'width', fallback: 1920),
        height: _integer(effective, 'height', fallback: 1080),
        frameRateNumerator: _integer(rateMap, 'numerator', fallback: 30),
        frameRateDenominator: _integer(rateMap, 'denominator', fallback: 1),
      ),
      generatedAssets: assets,
      exportWarning: warning is String ? warning : null,
    );
  }

  @override
  Future<ProjectActionResult> setAiGeneration(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int width,
    required int height,
    required int frameRateNumerator,
    required int frameRateDenominator,
  }) => _actionFromCommand('project.ai_generation.set', {
    'width': width,
    'height': height,
    'frame_rate': {
      'numerator': frameRateNumerator,
      'denominator': frameRateDenominator,
    },
  }, session);

  @override
  Future<ProjectActionResult> recordMediaGeneration(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String mediaId,
    required String kind,
    String? source,
    required int width,
    required int height,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int settingsWidth,
    required int settingsHeight,
    required int settingsFrameRateNumerator,
    required int settingsFrameRateDenominator,
  }) => _actionFromCommand('media.set_generation', {
    'media_id': mediaId,
    'generation': {
      'kind': kind,
      if (source case final String value) 'source': value,
      'width': width,
      'height': height,
      'frame_rate': {
        'numerator': frameRateNumerator,
        'denominator': frameRateDenominator,
      },
      'settings': {
        'width': settingsWidth,
        'height': settingsHeight,
        'frame_rate': {
          'numerator': settingsFrameRateNumerator,
          'denominator': settingsFrameRateDenominator,
        },
      },
    },
  }, session);

  /// One page of the project's media library.
  ///
  /// The host answers with the core's `MediaListPage`: an id, the source it points
  /// at, and the probe's metadata. The window's model carries more than that —
  /// preformatted video and audio summaries, provenance, catalogue credits — and none
  /// of it is in this answer, so those stay null here rather than being invented. What
  /// the library actually draws (the name from the source, the format list, the
  /// duration) is all present.
  @override
  Future<ProjectMediaPage> listMediaPage(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
    String? query,
  }) async {
    await ensureAttached();
    // `this.query`, because the interface's `query` argument shadows the method of
    // the same name here.
    final result = await this.query('media.list', {
      'offset': offset,
      'limit': limit.clamp(1, _hostPageLimit),
      if (query != null && query.isNotEmpty) 'query': query,
    });
    return _mediaPageFrom(result, offset: offset, limit: limit);
  }

  ProjectMediaPage _mediaPageFrom(
    Map<String, Object?> result, {
    required int offset,
    required int limit,
  }) {
    final page = result['media_page'];
    if (page is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_MEDIA_UNREADABLE',
        'the host did not page the media library',
      );
    }
    _takeRevision(result);
    final items = page['items'];
    return ProjectMediaPage(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: BigInt.from(revision),
      items: [
        if (items is List<Object?>)
          for (final value in items)
            if (value is Map<String, Object?>) _mediaItem(value),
      ],
      totalCount: _integer(page, 'total_count', fallback: 0),
      offset: _integer(page, 'offset', fallback: offset),
      limit: _integer(page, 'limit', fallback: limit),
      nextOffset: page['next_offset'] is int
          ? page['next_offset']! as int
          : null,
    );
  }

  ProjectMediaItem _mediaItem(Map<String, Object?> value) {
    final source = value['source'];
    final sourceMap = source is Map<String, Object?>
        ? source
        : const <String, Object?>{};
    final metadata = value['metadata'];
    final metadataMap = metadata is Map<String, Object?>
        ? metadata
        : const <String, Object?>{};
    final formats = metadataMap['format_names'];
    final streams = metadataMap['streams'];
    var hasVideoStream = false;
    var hasAudioStream = false;
    ProjectRationalTime? firstVideoDuration;
    ProjectRationalTime? firstAudioDuration;
    if (streams is List<Object?>) {
      for (final stream in streams) {
        if (stream is! Map<String, Object?>) continue;
        final streamMetadata = stream['metadata'];
        final streamMap = streamMetadata is Map<String, Object?>
            ? streamMetadata
            : const <String, Object?>{};
        switch (stream['kind']) {
          case 'video':
            hasVideoStream = true;
            firstVideoDuration ??= _rationalTime(streamMap['duration']);
          case 'audio':
            hasAudioStream = true;
            firstAudioDuration ??= _rationalTime(streamMap['duration']);
        }
      }
    }
    return ProjectMediaItem(
      mediaId: _string(value, 'id'),
      sourceUri: sourceMap['kind'] == 'scene3d' && sourceMap['uri'] is! String
          ? 'or-scene3d://'
          : _string(sourceMap, 'uri'),
      formatNames: [
        if (formats is List<Object?>)
          for (final format in formats)
            if (format is String) format,
      ],
      duration: _rationalText(metadataMap['duration']),
      // The window formats these from the probe's streams; the page has the streams
      // but not the sentences, and a browser that made up "1080p · h264" would be a
      // second description of the same file.
      videoDetails: null,
      audioDetails: null,
      hasVideoStream: hasVideoStream,
      hasAudioStream: hasAudioStream,
      containerDuration: _rationalTime(metadataMap['duration']),
      firstVideoDuration: firstVideoDuration,
      firstAudioDuration: firstAudioDuration,
      // The host answers `source_available` on each media row (the same walk
      // `MediaSourceRef::is_available` makes for the window's rows). A host that
      // predates the field omits it; the row then reads as available, the old
      // default, rather than showing every row as missing.
      sourceAvailable: value['source_available'] is bool
          ? value['source_available']! as bool
          : true,
    );
  }

  /// A duration the probe answered, when both sides are present and usable.
  ProjectRationalTime? _rationalTime(Object? value) {
    if (value is! Map<String, Object?>) return null;
    final numerator = value['numerator'];
    final denominator = value['denominator'];
    if (numerator is int && denominator is int && denominator > 0) {
      return ProjectRationalTime(BigInt.from(numerator), denominator);
    }
    return null;
  }

  /// The canonical `numerator/denominator` text the window's model holds, or null.
  String? _rationalText(Object? value) {
    if (value is! Map<String, Object?>) return null;
    final numerator = value['numerator'];
    final denominator = value['denominator'];
    if (numerator is int && denominator is int) {
      return '$numerator/$denominator';
    }
    return null;
  }

  /// Where the host's playhead is, whether it is running, and the size of the picture.
  ///
  /// The route carries eight numbers; the window's state carries nineteen. The meters,
  /// the scopes, the sequence rate and the content end are not in this answer, and they
  /// stay absent here rather than being filled with zeroes — a transport bar that drew
  /// a meter at silence because nobody had measured it would be lying slowly.
  @override
  Future<ProjectPreviewState> previewState(ProjectSessionHandle session) async {
    await ensureAttached();
    return _previewStateFrom(await transport.get('/api/preview/state'));
  }

  /// Says what the transport should do, and answers where it now stands.
  ///
  /// The host drives the same runtime the window drives, and answers with the same
  /// shape `GET /api/preview/state` does — which is why the parse is one function: a
  /// page that just played and a page that just asked must not be able to disagree
  /// about where the playhead is.
  Future<ProjectPreviewState> _driveTransport(Map<String, Object?> body) async {
    await ensureAttached();
    _syncPreviewCacheScope();
    // `_wire` for the same reason every command uses it: a `ProjectRationalTime` carries a
    // `BigInt`, and `dart:convert` refuses one. A seek is the verb that would have thrown.
    final state = _previewStateFrom(
      await transport.post('/api/preview/transport', _wire(body)),
    );
    // Any tick-frame already in flight belongs to the pre-seek/play generation
    // and must not overwrite this state or stream picture when it returns.
    _tickRequestSeq++;
    _previewEpoch++;
    _lastPreviewState = state;
    final at = now();
    _lastPreviewAt = at;
    _nextPreviewTickAt = null;
    _replayOriginSeconds = state.playing
        ? state.position.secondsForDisplay
        : null;
    _replayOriginAt = state.playing ? at : null;
    _replayLastKeyIndex = -1;
    _lastNetworkSequence = state.frameSequence;
    _clearStreamFrame();
    return state;
  }

  void _syncPreviewCacheScope() {
    final key = projectInstanceId.isEmpty ? projectId : projectInstanceId;
    if (_previewCacheProject.isNotEmpty &&
        (_previewCacheProject != key ||
            (_previewCacheRevision != -1 &&
                _previewCacheRevision != revision))) {
      previewFrameCache.invalidateProject(_previewCacheProject);
    }
    _previewCacheProject = key;
    _previewCacheRevision = revision;
  }

  @override
  void clearPreviewDecodedCache() => previewFrameCache.clearImages();

  @override
  void invalidatePreviewCache() {
    _tickRequestSeq++;
    _previewEpoch++;
    _clearStreamFrame();
    _lastRequestedPreset = null;
    if (_previewCacheProject.isNotEmpty) {
      previewFrameCache.invalidateProject(_previewCacheProject);
    } else {
      previewFrameCache.clearImages();
      previewFrameCache.clearBytes();
      previewFrameCache.clearAudioBuffers();
      previewFrameCache.clearAudioBytes();
    }
  }

  @override
  Future<PreviewCacheUsage> remoteCacheUsage() => previewFrameCache.usage();

  @override
  Future<void> clearRemoteCache() async {
    _tickRequestSeq++;
    _previewEpoch++;
    _clearStreamFrame();
    await previewFrameCache.clear();
  }

  @override
  Future<PreviewAudioPayload> previewAudioWindow(
    PreviewAudioWindowRequest request,
  ) async {
    await ensureAttached();
    _syncPreviewCacheScope();
    final projectKey = _previewCacheProject.isNotEmpty
        ? _previewCacheProject
        : request.projectKey;
    final revision = _previewCacheRevision >= 0
        ? _previewCacheRevision
        : request.revision;
    final key = previewAudioCacheKey(
      projectKey: projectKey,
      revision: revision,
      audioQuality: request.quality,
      format: request.format,
      startMs: request.startMs,
      durationMs: request.durationMs,
    );
    final cached = await previewFrameCache.getAudio(key);
    if (cached != null) return cached;
    final binary = transport;
    if (binary is! RemoteBinaryTransport) {
      throw const ProjectGatewayException(
        'WEB_AUDIO_UNREADABLE',
        'this transport cannot carry preview audio',
      );
    }
    final path =
        '/api/preview/audio'
        '?start_numerator=${request.startMs}&start_denominator=1000'
        '&duration_numerator=${request.durationMs}&duration_denominator=1000'
        '${request.format == 'opus' ? '&format=opus&audio_quality=${Uri.encodeQueryComponent(request.quality)}' : ''}';
    final RemoteBinaryReply reply;
    if (binary is RemoteBinaryMetaTransport) {
      reply = await (binary as RemoteBinaryMetaTransport).getBytesWithMeta(
        path,
      );
    } else {
      reply = RemoteBinaryReply(
        bytes: await (binary as RemoteBinaryTransport).getBytes(path),
        headers: const {},
      );
    }
    final contentType = reply.headers['content-type'] ?? 'audio/webm';
    final actualFormat =
        reply.headers['x-or-audio-format'] == 'opus' ||
            contentType.contains('webm')
        ? 'opus'
        : 'wav';
    final actualKey = actualFormat == request.format
        ? key
        : previewAudioCacheKey(
            projectKey: projectKey,
            revision: revision,
            audioQuality: request.quality,
            format: actualFormat,
            startMs: request.startMs,
            durationMs: request.durationMs,
          );
    final mimeType = actualFormat == 'opus' ? 'audio/webm' : 'audio/wav';
    unawaited(
      previewFrameCache.storeAudio(
        actualKey,
        reply.bytes,
        format: actualFormat,
        mimeType: mimeType,
      ),
    );
    return PreviewAudioPayload(
      key: actualKey,
      bytes: reply.bytes,
      format: actualFormat,
      mimeType: mimeType,
      buffer: null,
      source: PreviewAudioCacheSource.network,
    );
  }

  @override
  void storePreviewAudioDecodedBuffer(String key, Object? buffer) {
    previewFrameCache.putAudioBuffer(key, buffer);
  }

  int _effectivePreviewFps() {
    final rate = _lastPreviewState?.sequenceFrameRate;
    if (rate != null && rate.numerator > 0 && rate.denominator > 0) {
      final value = rate.numerator / rate.denominator;
      if (value.isFinite && value > 0) return value.round().clamp(1, 120);
    }
    return _desiredPreviewFps();
  }

  String _previewFrameKey(
    ProjectRationalTime position,
    RemotePreviewPreset preset,
  ) {
    syncScopeNoAwait();
    final key = _previewCacheProject;
    final fps = _effectivePreviewFps();
    final frameIndex = previewFrameIndexForSeconds(
      position.secondsForDisplay,
      fps,
    );
    return previewFrameCacheKey(
      projectKey: key,
      revision: revision,
      preset: preset.wireName,
      frameIndex: frameIndex,
    );
  }

  void syncScopeNoAwait() {
    final key = projectInstanceId.isEmpty ? projectId : projectInstanceId;
    if (_previewCacheProject.isNotEmpty &&
        (_previewCacheProject != key ||
            (_previewCacheRevision != -1 &&
                _previewCacheRevision != revision))) {
      previewFrameCache.invalidateProject(_previewCacheProject);
    }
    _previewCacheProject = key;
    _previewCacheRevision = revision;
  }

  ProjectPreviewState _cachedPreviewState({
    required ProjectPreviewState? previous,
    required ProjectRationalTime position,
    required bool playing,
    required int width,
    required int height,
    BigInt? frameSequence,
  }) {
    return ProjectPreviewState(
      position: position,
      playing: playing,
      generation: previous?.generation ?? BigInt.zero,
      frameSequence: frameSequence ?? previous?.frameSequence ?? BigInt.zero,
      width: width > 0 ? width : (previous?.width ?? 0),
      height: height > 0 ? height : (previous?.height ?? 0),
      presentedTime: previous?.presentedTime,
      sequenceFrameRate: previous?.sequenceFrameRate,
      contentEnd: previous?.contentEnd,
      carriesSound: previous?.carriesSound ?? true,
      errorCode: previous?.errorCode,
      errorMessage: previous?.errorMessage,
      scopes: previous?.scopes,
      trackLevels: previous?.trackLevels ?? const [],
      busLevels: previous?.busLevels ?? const [],
      masterLevels: previous?.masterLevels,
      loudness: previous?.loudness,
      spectrumDb: previous?.spectrumDb ?? const [],
      spectrumEdgesHz: previous?.spectrumEdgesHz ?? const [],
    );
  }

  void _recordServerMs(Map<String, String> headers) {
    final ms = double.tryParse(headers['x-or-server-ms'] ?? '');
    if (ms == null || !ms.isFinite || ms < 0) return;
    final budgetMs =
        _previewFrameInterval(_desiredPreviewFps()).inMicroseconds / 1000.0;
    // Keep the host pipeline fed even when one 3D render exceeds the frame
    // budget: the relay serialises renders and stale replies are rejected by
    // sequence, so a single in-flight limit only halves the achieved fps.
    _maxTickInFlight = ms < budgetMs * 1.5 ? 4 : 3;
  }

  void _recordCacheHit(
    PreviewFramePayload hit,
    RemotePreviewPreset preset,
    ProjectRationalTime position, {
    int width = 0,
    int height = 0,
  }) {
    final previous = _previewStats;
    final state = _lastPreviewState;
    final resolvedWidth = hit.width > 0
        ? hit.width
        : (width > 0 ? width : (previous?.width ?? state?.width ?? 0));
    final resolvedHeight = hit.height > 0
        ? hit.height
        : (height > 0 ? height : (previous?.height ?? state?.height ?? 0));
    _previewStats = ProjectPreviewStats(
      preset: preset.wireName,
      width: resolvedWidth,
      height: resolvedHeight,
      fps: 0,
      kbps: 0,
      totalBytes: previous?.totalBytes ?? _previewTotalBytes,
      frames: previous?.frames ?? _previewFrames,
      displayedFps: _displayedFps,
      cacheHits: previewFrameCache.cacheHits,
      cacheMisses: previewFrameCache.cacheMisses,
      cacheSavedBytes: previewFrameCache.savedBytes,
    );
  }

  (int, int) _frameDimensionsFor(
    RemotePreviewPreset preset,
    ProjectPreviewState? previous,
  ) {
    final sourceWidth = previous?.width ?? 0;
    final sourceHeight = previous?.height ?? 0;
    if (sourceWidth <= 0 || sourceHeight <= 0) return (0, 0);
    final shortSide = sourceWidth <= sourceHeight ? sourceWidth : sourceHeight;
    final targetShort = preset.shortSide < shortSide
        ? preset.shortSide
        : shortSide;
    if (targetShort >= shortSide) return (sourceWidth, sourceHeight);
    final longSide = sourceWidth <= sourceHeight ? sourceHeight : sourceWidth;
    final long = (longSide * targetShort * 2 + shortSide) ~/ (shortSide * 2);
    final safeLong = long < 1 ? 1 : long;
    return sourceWidth <= sourceHeight
        ? (targetShort, safeLong)
        : (safeLong, targetShort);
  }

  void _maybeSyncCachedPlaybackState() {
    final at = now();
    final last = _lastCacheSyncAt;
    if (last != null && at.difference(last) < const Duration(seconds: 1)) {
      return;
    }
    _lastCacheSyncAt = at;
    unawaited(() async {
      try {
        await ensureAttached();
        await transport.get('/api/preview/state');
      } catch (_) {
        // A sparse state sync is best-effort; the cached frames still play.
      }
    }());
  }

  @override
  Future<ProjectPreviewState> previewPlay(ProjectSessionHandle session) =>
      // The page plays the mix itself through `/api/preview/audio`; leaving the
      // host's own device open would sound one programme twice.
      _driveTransport(const {'action': 'play', 'host_audio': false});

  @override
  Future<ProjectPreviewState> previewPause(ProjectSessionHandle session) async {
    previewFrameCache.clearImages();
    return _driveTransport(const {'action': 'pause'});
  }

  @override
  Future<ProjectPreviewState> previewSeek(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  ) => _driveTransport({
    'action': 'seek',
    'position': {
      'numerator': position.numerator,
      'denominator': position.denominator,
    },
  });

  bool _seekFrameUnsupported = false;

  @override
  Future<ProjectPreviewSeekFrameReply?> previewSeekFrame(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  ) async {
    final binary = transport;
    if (binary is! RemoteBinaryPostJsonMetaTransport || _seekFrameUnsupported) {
      return null;
    }
    await ensureAttached();
    final preset = webPreviewQuality().preset;
    final cacheKey = _previewFrameKey(position, preset);
    final hit = await previewFrameCache.get(cacheKey);
    if (hit != null) {
      final at = now();
      final (hitWidth, hitHeight) = hit.width > 0
          ? (hit.width, hit.height)
          : _frameDimensionsFor(preset, _lastPreviewState);
      final state = _cachedPreviewState(
        previous: _lastPreviewState,
        position: position,
        playing: false,
        width: hitWidth,
        height: hitHeight,
      );
      _recordCacheHit(
        hit,
        preset,
        position,
        width: hitWidth,
        height: hitHeight,
      );
      _lastPreviewState = state;
      _lastPreviewAt = at;
      _nextPreviewTickAt = null;
      _setStreamFrame(
        RemoteBinaryReply(bytes: hit.bytes, headers: const {}),
        '${state.generation}:${state.frameSequence}',
        preset.wireName,
      );
      return ProjectPreviewSeekFrameReply(
        state: state,
        bytes: hit.bytes,
        decodedImage: hit.image,
      );
    }
    final RemoteBinaryReply reply;
    try {
      reply = await (binary as RemoteBinaryPostJsonMetaTransport)
          .postBytesJsonWithMeta(
            '/api/preview/seek-frame?preset=${preset.wireName}',
            _wire({
              'position': {
                'numerator': position.numerator,
                'denominator': position.denominator,
              },
            }),
          );
    } on ProjectGatewayException catch (error) {
      if (error.code == 'WEB_HTTP_404' ||
          error.code == 'WEB_HTTP_405' ||
          error.code == 'WEB_NOT_FOUND') {
        _seekFrameUnsupported = true;
        return null;
      }
      rethrow;
    }
    final state = _tickFrameState(reply.headers);
    final at = now();
    final width = int.tryParse(reply.headers['x-or-preview-width'] ?? '') ?? 0;
    final height =
        int.tryParse(reply.headers['x-or-preview-height'] ?? '') ?? 0;
    _recordPreviewTransfer(reply.bytes.length, width, height, preset, at);
    _recordServerMs(reply.headers);
    _lastPreviewState = state;
    _lastPreviewAt = at;
    _nextPreviewTickAt = null;
    _clearStreamFrame();
    unawaited(
      previewFrameCache.store(
        cacheKey,
        reply.bytes,
        mimeType: reply.headers['content-type'] ?? 'image/jpeg',
        width: width,
        height: height,
        warmImage: false,
      ),
    );
    return ProjectPreviewSeekFrameReply(state: state, bytes: reply.bytes);
  }

  @override
  Future<ProjectPreviewState> previewStep(
    ProjectSessionHandle session,
    ProjectPreviewFrameStep direction,
  ) => _driveTransport({
    'action': 'step',
    'forward': direction == ProjectPreviewFrameStep.next,
  });

  @override
  Future<ProjectPreviewState> previewSetSpeed(
    ProjectSessionHandle session,
    double speed,
  ) => _driveTransport({'action': 'speed', 'speed': speed});

  /// Clears the peak and loudness meters on the host's runtime.
  ///
  /// Runtime activity, like the transport verbs: the answer is the same state the transport
  /// answers, so the meters and the playhead are read by one decoder. The host does the
  /// clearing — a page cannot measure samples it never receives.
  @override
  Future<ProjectPreviewState> previewResetMeters(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    return _previewStateFrom(
      await transport.post('/api/preview/meters', const <String, Object?>{}),
    );
  }

  /// Where a dragged clip would land, if the host answered the drag.
  ///
  /// A query, not a command: snapping reads the timeline's own edges and markers and answers
  /// the time it would resolve to, so a page that computed this would need the same edges and
  /// would disagree the moment one of them moved. `target_kind` says WHAT it caught — the
  /// timeline's zero, a clip's start or end, a marker — because "snapped" alone cannot tell a
  /// person which edge they are about to align with.
  @override
  Future<ProjectTimelineSnapResult> resolveTimelineSnap(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectTimelineSnapOperation operation,
    required String clipId,
    String? targetTrackId,
    required ProjectRationalTime targetTime,
  }) async {
    await ensureAttached();
    final result = await query('timeline.snap', {
      'operation': switch (operation) {
        ProjectTimelineSnapOperation.move => 'move',
        ProjectTimelineSnapOperation.trimStart => 'trim_start',
        ProjectTimelineSnapOperation.trimEnd => 'trim_end',
      },
      'clip_id': clipId,
      'target_track_id': ?targetTrackId,
      'target_time': _timeArguments(targetTime),
    });
    final snap = result['timeline_snap'];
    if (snap is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SNAP_UNREADABLE',
        'the host did not answer where this clip would land',
      );
    }
    _takeRevision(result);
    return ProjectTimelineSnapResult(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: BigInt.from(revision),
      rawTargetTime: _rational(snap['raw_target_time']),
      resolvedTargetTime: _rational(snap['resolved_target_time']),
      snapped: snap['snapped'] == true,
      movingAnchor: switch (snap['moving_anchor']) {
        'start' => ProjectTimelineSnapMovingAnchor.start,
        'end' => ProjectTimelineSnapMovingAnchor.end,
        _ => ProjectTimelineSnapMovingAnchor.none,
      },
      targetKind: switch (snap['target_kind']) {
        'timeline_zero' => ProjectTimelineSnapTargetKind.timelineZero,
        'clip_start' => ProjectTimelineSnapTargetKind.clipStart,
        'clip_end' => ProjectTimelineSnapTargetKind.clipEnd,
        'marker' => ProjectTimelineSnapTargetKind.marker,
        _ => ProjectTimelineSnapTargetKind.none,
      },
      targetTime: _rational(snap['target_time']),
      targetTrackId: snap['target_track_id'] is String
          ? snap['target_track_id']! as String
          : null,
      targetClipId: snap['target_clip_id'] is String
          ? snap['target_clip_id']! as String
          : null,
      targetMarkerId: snap['target_marker_id'] is String
          ? snap['target_marker_id']! as String
          : null,
    );
  }

  /// Puts a piece of a media file on a track.
  ///
  /// The page names the new clip's id because the engine's answer says which revision the
  /// project reached, not which id it made; a page that did not name it could not select what
  /// it just inserted. `source_range` travels as the project stores it — `{start, duration}` —
  /// because the engine compares the span against what the file actually holds and refuses a
  /// clip that asks for more (measured: `a clip cannot use more of its source than the source
  /// has`). `mode` is the engine's own two words, passed through untouched: `insert` keeps the
  /// target range free and `overwrite` replaces it, and choosing between them is the person's.
  @override
  Future<ProjectActionResult> insertTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String mediaId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime sourceStart,
    required ProjectRationalTime duration,
    String? mode,
    String? overwriteSplitClipId,
  }) => _actionFromCommand('timeline.clip.insert', {
    'clip_id': uuidV4(),
    'track_id': trackId,
    'media_id': mediaId,
    'timeline_start': _timeArguments(timelineStart),
    'source_range': {
      'start': _timeArguments(sourceStart),
      'duration': _timeArguments(duration),
    },
    'mode': ?mode,
    'overwrite_split_clip_id': ?overwriteSplitClipId,
  }, session);

  /// Puts a title on a track, or a caption on a caption track.
  ///
  /// `timeline.clip.insert_content` rather than [insertTimelineClip]: that verb names a
  /// media id and a source range, and a text clip has neither — what it holds is words and
  /// their formatting. The id is the page's for the reason [insertTimelineClip] gives, and
  /// the settings half is the engine's own default visual document, because the command
  /// requires it and the engine's default is the shape every other writer sends.
  ///
  /// The kind travels as the person chose it. A title belongs on a text track and a caption
  /// on a caption track, and that pair rule is the engine's: a page that picked the track's
  /// kind for it would be a second voice about which pair is legal.
  @override
  Future<ProjectActionResult> insertTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) => _actionFromCommand('timeline.clip.insert_content', {
    'clip_id': uuidV4(),
    'track_id': trackId,
    'timeline_start': _timeArguments(timelineStart),
    'timeline_duration': _timeArguments(timelineDuration),
    'content': _contentArguments({
      'type': switch (content.kind) {
        ProjectTimelineClipContentKind.text => 'text',
        ProjectTimelineClipContentKind.caption => 'caption',
        _ => throw ProjectGatewayException(
          'WEB_TEXT_KIND_INVALID',
          'only a text or a caption clip carries words, and this one is '
              '${content.kind.name}',
        ),
      },
      'text': content.text,
      'formatting': _formattingArguments(content.formatting),
    }),
    'settings': _settingsArguments(const {
      'kind': 'visual',
    }, _visualDefaultSettings),
  }, session);

  /// Places a compound clip: one whose picture is a sequence the project holds.
  ///
  /// The content tag is `compound`, and the sequence travels under the key `sequence` —
  /// taken from `ClipContent::Compound` itself (`#[serde(rename = "sequence")] sequence_id`,
  /// `crates/or_core/src/timeline.rs:587`), not from the Dart field it came from, because
  /// `ClipContent` is `deny_unknown_fields` and a `sequence_id` key is a refusal rather
  /// than something ignored.
  @override
  Future<ProjectActionResult> insertTimelineCompoundClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String sequenceId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
  }) => _actionFromCommand('timeline.clip.insert_content', {
    'clip_id': uuidV4(),
    'track_id': trackId,
    'timeline_start': _timeArguments(timelineStart),
    'timeline_duration': _timeArguments(timelineDuration),
    'content': _contentArguments({'type': 'compound', 'sequence': sequenceId}),
    'settings': _settingsArguments(const {
      'kind': 'visual',
    }, _visualDefaultSettings),
  }, session);

  /// Moves several clips inside a held sequence by one signed time.
  ///
  /// One command rather than one per clip: the group moves together or not at all, and a page
  /// that sent N moves would leave a half-moved selection behind its first refusal.
  @override
  Future<ProjectActionResult> moveSequenceClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clips.move', {
    'track_id': trackId,
    'clip_ids': clipIds,
    'delta': _timeArguments(delta),
  });

  /// Sends one command to a held sequence rather than to the root timeline.
  ///
  /// Measured on 2026-12-10: a sequence edit is the WRAPPER command
  /// `timeline.sequences.command`, whose arguments are
  /// `{"sequence_id": …, "command": {"command_id": …, "arguments": {…}}}` — the inner
  /// command keeps its own id and arguments and the sequence is named once, outside them.
  /// The wrapper carries the INNER command's `schema_version`
  /// (`crates/or_app_bridge/src/api/timeline.rs:2973`), which is why this takes it rather
  /// than publishing a version of its own: the wrapper is not a second operation with a
  /// life of its own, it is the door a scoped operation walks through.
  Future<ProjectActionResult> _sequenceCommand(
    ProjectSessionHandle session,
    String sequenceId,
    String commandId,
    Map<String, Object?> arguments,
  ) => _actionFromCommand('timeline.sequences.command', {
    'sequence_id': sequenceId,
    'command': {'command_id': commandId, 'arguments': arguments},
  }, session);

  /// Adds a marker inside a held sequence at a time, with a label.
  ///
  /// The id is the page's, for the reason the root marker's is: `MarkerId::generate()`
  /// exists on the host but an FRB call cannot answer with it, and a page that never learned
  /// the id could not rename or move the marker it just made.
  @override
  Future<ProjectActionResult> addSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectRationalTime timelineTime,
    required String label,
  }) => _sequenceCommand(session, sequenceId, 'timeline.marker.add', {
    'marker_id': uuidV4(),
    'timeline_time': _timeArguments(timelineTime),
    'label': label,
  });

  /// Puts a title INSIDE a held sequence.
  ///
  /// The inner command is `timeline.clip.insert_content`, sent through the wrapper the
  /// root timeline does not need; the formatting is the engine's default
  /// (`TextFormatting::DEFAULT`), which is what the bridge's own sequence door writes
  /// (`crates/or_app_bridge/src/api/timeline.rs:2244`) — a title has nobody's font to
  /// inherit, and inventing one here would be a second definition of the default.
  @override
  Future<ProjectActionResult> insertSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.insert_content', {
    'clip_id': uuidV4(),
    'track_id': trackId,
    'timeline_start': _timeArguments(timelineStart),
    'timeline_duration': _timeArguments(timelineDuration),
    'content': _contentArguments({
      'type': 'text',
      'text': text,
      'formatting': _formattingArguments(ProjectTextFormatting.defaults),
    }),
    'settings': _settingsArguments(const {
      'kind': 'visual',
    }, _visualDefaultSettings),
  });

  /// Puts a caption clip inside a held sequence, on the caption track that holds it.
  ///
  /// The same envelope as the title with the other kind, because the difference between the
  /// two is the pair rule the engine applies and not a different document: the bridge's
  /// caption door writes the same default formatting its text door does
  /// (`crates/or_app_bridge/src/api/timeline.rs:2171`).
  @override
  Future<ProjectActionResult> insertSequenceMediaClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required String mediaId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime sourceStart,
    required ProjectRationalTime duration,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.insert', {
    'clip_id': uuidV4(),
    'track_id': trackId,
    'media_id': mediaId,
    'timeline_start': _timeArguments(timelineStart),
    'source_range': {
      'start': _timeArguments(sourceStart),
      'duration': _timeArguments(duration),
    },
  });

  @override
  Future<ProjectActionResult> insertSequenceCaptionClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.insert_content', {
    'clip_id': uuidV4(),
    'track_id': trackId,
    'timeline_start': _timeArguments(timelineStart),
    'timeline_duration': _timeArguments(timelineDuration),
    'content': _contentArguments({
      'type': 'caption',
      'text': text,
      'formatting': _formattingArguments(ProjectTextFormatting.defaults),
    }),
    'settings': _settingsArguments(const {
      'kind': 'visual',
    }, _visualDefaultSettings),
  });

  /// Moves a marker inside a held sequence to another time.
  @override
  Future<ProjectActionResult> moveSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) => _sequenceCommand(session, sequenceId, 'timeline.marker.move', {
    'marker_id': markerId,
    'timeline_time': _timeArguments(timelineTime),
  });

  /// Renames a marker inside a held sequence.
  @override
  Future<ProjectActionResult> renameSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required String label,
  }) => _sequenceCommand(session, sequenceId, 'timeline.marker.rename', {
    'marker_id': markerId,
    'label': label,
  });

  /// Deletes a marker inside a held sequence.
  @override
  Future<ProjectActionResult> deleteSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
  }) => _sequenceCommand(session, sequenceId, 'timeline.marker.delete', {
    'marker_id': markerId,
  });

  /// Adds a track inside a held sequence.
  ///
  /// The id is made here rather than by the host, for the reason the root verb makes its
  /// own: the page needs to name the track it just asked for, and a host-generated id it
  /// never learns would leave it unable to say which row is new. The bridge generates one
  /// because an FRB call cannot answer with two values; a page can.
  @override
  Future<ProjectActionResult> addSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectTimelineTrackKind kind,
  }) => _sequenceCommand(session, sequenceId, 'timeline.track.add', {
    'track_id': uuidV4(),
    'kind': kind.name,
  });

  /// Removes a track inside a held sequence, and the clips on it with it.
  @override
  Future<ProjectActionResult> removeSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
  }) => _sequenceCommand(session, sequenceId, 'timeline.track.remove', {
    'track_id': trackId,
  });

  /// Moves a track inside a held sequence to a new position.
  ///
  /// The position is an index, and the engine renumbers the rest: a page that sent the
  /// neighbours' new positions would be writing a layout the engine already owns.
  @override
  Future<ProjectActionResult> moveSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required int toIndex,
  }) => _sequenceCommand(session, sequenceId, 'timeline.track.move', {
    'track_id': trackId,
    'to_index': toIndex,
  });

  /// Moves a clip inside a held sequence to a new track and time.
  @override
  Future<ProjectActionResult> moveSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.move', {
    'clip_id': clipId,
    'track_id': trackId,
    'timeline_start': _timeArguments(timelineStart),
  });

  /// Deletes a clip inside a held sequence, leaving the gap it occupied.
  @override
  Future<ProjectActionResult> removeSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.delete', {
    'clip_id': clipId,
  });

  /// Deletes a clip inside a held sequence and closes the gap it leaves.
  @override
  Future<ProjectActionResult> rippleDeleteSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.ripple_delete', {
    'clip_id': clipId,
  });

  /// Trims one edge of a clip inside a held sequence.
  ///
  /// `ripple` travels only when it is set, the same way the root verb sends it: an end
  /// edge that closes its gap is a decision about this edit, not a mode of the project.
  @override
  Future<ProjectActionResult> trimSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String edge,
    required ProjectRationalTime timelineTime,
    required bool ripple,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.trim', {
    'clip_id': clipId,
    'edge': edge,
    'timeline_time': _timeArguments(timelineTime),
    if (ripple) 'ripple': true,
  });

  /// Splits a clip inside a held sequence, naming the new clip's id.
  ///
  /// The page makes the id because the engine needs a name for the second half and has no
  /// generator of its own — the same reason the root split takes one.
  @override
  Future<ProjectActionResult> splitSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.split', {
    'clip_id': clipId,
    'new_clip_id': uuidV4(),
    'timeline_time': _timeArguments(timelineTime),
  });

  /// Slides a clip's source window inside a held sequence.
  @override
  Future<ProjectActionResult> slipSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.slip', {
    'clip_id': clipId,
    'delta': _timeArguments(delta),
  });

  /// Moves the boundary after a clip inside a held sequence.
  @override
  Future<ProjectActionResult> rollSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.roll', {
    'clip_id': clipId,
    'delta': _timeArguments(delta),
  });

  /// Moves a clip and its neighbours' boundaries together inside a held sequence.
  @override
  Future<ProjectActionResult> slideSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) => _sequenceCommand(session, sequenceId, 'timeline.clip.slide', {
    'clip_id': clipId,
    'delta': _timeArguments(delta),
  });

  /// The largest an export of this shape is expected to be, or null when it cannot be
  /// bounded.
  ///
  /// The arithmetic belongs to the engine — the encoder's own bitrate table feeds it — so the
  /// page asks rather than carrying a copy. `null` is an answer, not a failure: an unknown
  /// duration cannot be bounded, and "looks like 0 bytes" is worse than nothing.
  @override
  Future<BigInt?> exportSizeBound({
    required String profile,
    required int width,
    required int height,
    required String quality,
    required BigInt frames,
    required BigInt frameRateNumerator,
    required BigInt frameRateDenominator,
    ExportSettings? settings,
  }) async {
    final extra = <String>[];
    if (settings != null) {
      extra.add('bit_depth=${settings.videoBitDepth}');
      extra.add('audio_sample_rate=${settings.audioSampleRate}');
      extra.add(
        'audio_bit_depth=${Uri.encodeQueryComponent(settings.audioBitDepth)}',
      );
      extra.add('audio_channels=${settings.audioChannels}');
      if (settings.videoBitrateBps != null) {
        extra.add('video_bitrate_bps=${settings.videoBitrateBps}');
      }
      if (settings.videoCrf != null) {
        extra.add('video_crf=${settings.videoCrf}');
      }
      if (settings.audioCodec != null) {
        extra.add(
          'audio_codec=${Uri.encodeQueryComponent(settings.audioCodec!)}',
        );
      }
      if (settings.audioBitrateBps != null) {
        extra.add('audio_bitrate_bps=${settings.audioBitrateBps}');
      }
    }
    final answer = await transport.get(
      '/api/export/size-bound'
      '?profile=${Uri.encodeQueryComponent(profile)}'
      '&width=$width'
      '&height=$height'
      '&quality=${Uri.encodeQueryComponent(quality)}'
      '&frames=$frames'
      '&frame_rate_numerator=$frameRateNumerator'
      '&frame_rate_denominator=$frameRateDenominator'
      '${extra.isEmpty ? '' : '&${extra.join('&')}'}',
    );
    final refusal = answer['code'];
    if (refusal is String) {
      throw ProjectGatewayException(
        refusal,
        answer['message'] as String? ?? 'The host could not bound this export.',
      );
    }
    final bound = answer['bound'];
    if (bound == null) return null;
    if (bound is! int) {
      throw const ProjectGatewayException(
        'WEB_BOUND_UNREADABLE',
        'The host answered a size this build cannot read.',
      );
    }
    return BigInt.from(bound);
  }

  /// Starts one export on the host, where the frames and the encoder live.
  ///
  /// The destination is a path on the HOST, not in the browser: the job renders the
  /// project's frames and writes beside them, so a page can only name where and ask.
  /// The finished file is handed back through `/api/export/download`, which answers
  /// only the destinations this surface started — see the route's comment.
  @override
  Future<ProjectExportJob> startExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String destination, {
    String? quality,
    int? shortSide,
    String? performanceProfile,
    String? preferredH264Encoder,
    String? profile,
    bool? transparentBackground,
    String? reuseFrom,
    ExportSettings? settings,
  }) async {
    await ensureAttached();
    final identity = _identityForSession(session);
    final performance = <String, Object?>{};
    if (performanceProfile != null) {
      performance['profile'] = performanceProfile;
    }
    if (preferredH264Encoder != null) {
      performance['preferred_h264_encoder'] = preferredH264Encoder;
    }
    final settingsJson = settings == null
        ? null
        : <String, Object?>{
            'export_frame_rate_numerator': settings.exportFrameRateNumerator,
            'export_frame_rate_denominator':
                settings.exportFrameRateDenominator,
            'custom_width': settings.customWidth,
            'custom_height': settings.customHeight,
            'video_bit_depth': settings.videoBitDepth,
            'video_bitrate_bps': settings.videoBitrateBps,
            'video_crf': settings.videoCrf,
            'encode_preset': settings.encodePreset,
            'prores_profile': settings.proresProfile,
            'audio_codec': settings.audioCodec,
            'audio_bitrate_bps': settings.audioBitrateBps,
            'audio_sample_rate': settings.audioSampleRate,
            'audio_bit_depth': settings.audioBitDepth,
            'audio_channels': settings.audioChannels,
          };
    final answer = await transport.post('/api/export/start', {
      'kind': 'export',
      'request': {
        'operation': 'start',
        'request': {
          'project_id': identity?.projectId ?? projectId,
          'project_instance_id':
              identity?.projectInstanceId ?? projectInstanceId,
          'expected_project_revision': identity?.revision ?? revision,
          'destination': destination,
          'profile': ?profile,
          'quality': ?quality,
          'short_side': ?shortSide,
          'performance': ?(performance.isEmpty ? null : performance),
          'transparent_background': ?transparentBackground,
          'reuse_from': ?reuseFrom,
          'settings': ?settingsJson,
        },
      },
    });
    final result =
        _resultOf(answer, 'export.start') ??
        (throw _missingAnswer('export.start'));
    return _exportJobFrom(result);
  }

  _RemoteIdentity? _identityForSession(ProjectSessionHandle session) {
    if (session is! RemoteProjectSession) return null;
    return _identities[session.id];
  }

  /// Asks the host where one export job has got to.
  ///
  /// The job lives on the host, not on the page: the render reads the project's frames and
  /// writes the file beside it, so a page can only ask. `POST /api/export/status` carries the
  /// `ApplicationRequest` shape the whole surface already speaks — `{"kind": "export",
  /// "request": {"operation": "status", "request": {...}}}` — which is the type's own serde
  /// tag, not a second one invented here.
  @override
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) => _exportJob('/api/export/status', 'status', session, jobId);

  /// Stops one export job between frames.
  @override
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) => _exportJob('/api/export/cancel', 'cancel', session, jobId);

  @override
  Future<ProjectExportQueueSnapshot> exportQueueSnapshot(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final answer = await transport.get('/api/export/queue');
    return _exportQueueSnapshotFrom(answer);
  }

  @override
  Future<ProjectExportQueueResult> reorderExportQueue(
    ProjectSessionHandle session,
    String jobId,
    int newWaitingIndex,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/export/queue/reorder', {
      'job_id': jobId,
      'new_waiting_index': newWaitingIndex,
    });
    return _exportQueueResultFrom(answer);
  }

  @override
  Future<ProjectExportQueueResult> cancelExportQueue(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/export/queue/cancel', {
      'job_id': jobId,
    });
    return _exportQueueResultFrom(answer);
  }

  @override
  Future<ProjectExportQueueSnapshot> clearFinishedExportQueue(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final answer = await transport.post(
      '/api/export/queue/clear-finished',
      const {},
    );
    return _exportQueueSnapshotFrom(answer);
  }

  ProjectExportQueueSnapshot _exportQueueSnapshotFrom(
    Map<String, Object?> answer,
  ) {
    final running = answer['running'];
    final waiting = answer['waiting'];
    final history = answer['history'];
    return ProjectExportQueueSnapshot(
      running: running is Map<String, Object?>
          ? _exportQueueItemFrom(running)
          : null,
      waiting: waiting is List<Object?>
          ? [
              for (final item in waiting)
                if (item is Map<String, Object?>) _exportQueueItemFrom(item),
            ]
          : const [],
      history: history is List<Object?>
          ? [
              for (final item in history)
                if (item is Map<String, Object?>) _exportQueueItemFrom(item),
            ]
          : const [],
    );
  }

  ProjectExportQueueResult _exportQueueResultFrom(Map<String, Object?> answer) {
    final snapshot = answer['snapshot'];
    return ProjectExportQueueResult(
      succeeded: answer['succeeded'] == true,
      errorCode: _string(answer, 'error_code', fallback: ''),
      message: _string(answer, 'message', fallback: ''),
      snapshot: snapshot is Map<String, Object?>
          ? _exportQueueSnapshotFrom(snapshot)
          : const ProjectExportQueueSnapshot(),
    );
  }

  ProjectExportQueueItem _exportQueueItemFrom(Map<String, Object?> value) {
    BigInt big(String key) {
      final raw = value[key];
      if (raw is BigInt) return raw;
      if (raw is int) return BigInt.from(raw);
      if (raw is num) return BigInt.from(raw.toInt());
      if (raw is String) return BigInt.tryParse(raw) ?? BigInt.zero;
      return BigInt.zero;
    }

    int count(String key) {
      final raw = value[key];
      if (raw is int) return raw;
      if (raw is num) return raw.toInt();
      if (raw is String) return int.tryParse(raw) ?? 0;
      return 0;
    }

    String? optional(String key) =>
        value[key] is String ? value[key]! as String : null;

    return ProjectExportQueueItem(
      jobId: _string(value, 'job_id', fallback: ''),
      projectId: _string(value, 'project_id', fallback: ''),
      projectInstanceId: _string(value, 'project_instance_id', fallback: ''),
      projectName: _string(value, 'project_name', fallback: ''),
      sequenceName: _string(value, 'sequence_name', fallback: ''),
      projectRevision: big('project_revision'),
      profile: _string(value, 'profile', fallback: ''),
      quality: _string(value, 'quality', fallback: ''),
      resolution: _string(value, 'resolution', fallback: ''),
      fps: _string(value, 'fps', fallback: ''),
      outputPath: _string(value, 'output_path', fallback: ''),
      status: _string(value, 'status', fallback: 'waiting'),
      currentFrame: big('current_frame'),
      totalFrames: big('total_frames'),
      positionInQueue: count('position_in_queue'),
      errorCode: optional('error_code'),
      errorMessage: optional('error_message'),
      detail: optional('detail'),
      codec: _string(value, 'codec', fallback: ''),
      videoQuality: _string(value, 'video_quality', fallback: ''),
      width: count('width'),
      height: count('height'),
      fpsNumerator: count('fps_numerator'),
      fpsDenominator: count('fps_denominator'),
      bitDepth: count('bit_depth'),
      audioCodec: _string(value, 'audio_codec', fallback: ''),
      audioBitrateBps: count('audio_bitrate_bps'),
      audioSampleRate: count('audio_sample_rate'),
      audioBitDepth: _string(value, 'audio_bit_depth', fallback: ''),
      audioChannels: count('audio_channels'),
      proresProfile: _string(value, 'prores_profile', fallback: ''),
      fpsNow: value['fps_now'] is num
          ? (value['fps_now']! as num).toDouble()
          : null,
    );
  }

  Future<ProjectExportJob> _exportJob(
    String path,
    String operation,
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    final identity = _identityForSession(session);
    final answer = await transport.post(path, {
      'kind': 'export',
      'request': {
        'operation': operation,
        'request': {
          'project_id': identity?.projectId ?? projectId,
          'project_instance_id':
              identity?.projectInstanceId ?? projectInstanceId,
          'job_id': jobId,
        },
      },
    });
    final result =
        _resultOf(answer, operation) ?? (throw _missingAnswer(operation));
    return _exportJobFrom(result);
  }

  /// One job's answer as the page's model.
  ///
  /// The job block is absent when the host refused before it started one (`ExportResponse`
  /// carries `job: None`), so every job field falls back to empty and the refusal's own code
  /// and message are what a caller reads.
  ProjectExportJob _exportJobFrom(Map<String, Object?> result) {
    final job = result['job'];
    final jobMap = job is Map<String, Object?>
        ? job
        : const <String, Object?>{};
    final progress = jobMap['progress'];
    final progressMap = progress is Map<String, Object?>
        ? progress
        : const <String, Object?>{};
    return ProjectExportJob(
      succeeded: result['succeeded'] == true,
      errorCode: _string(result, 'error_code', fallback: ''),
      message: _string(result, 'message', fallback: ''),
      jobId: _string(jobMap, 'id', fallback: ''),
      state: _string(jobMap, 'state', fallback: ''),
      progressCompleted: progressMap['completed'] is int
          ? BigInt.from(progressMap['completed']! as int)
          : null,
      progressTotal: progressMap['total'] is int
          ? BigInt.from(progressMap['total']! as int)
          : null,
      progressFps: progressMap['fps'] is num
          ? (progressMap['fps']! as num).toDouble()
          : null,
      detail: jobMap['detail'] is String ? jobMap['detail']! as String : null,
      failureMessage: jobMap['failure_message'] is String
          ? jobMap['failure_message']! as String
          : null,
    );
  }

  /// Gives a sequence its own canvas, frame rate or shutter.
  ///
  /// One gesture to a person, three commands to the engine: canvas, then frame rate, then
  /// shutter, stopping at the first refusal — the same order and the same stop as the bridge's
  /// `set_sequence_output` (`crates/or_app_bridge/src/api/timeline.rs:2020`), because a
  /// half-applied set is a state a person did not ask for and could not undo in one step. A
  /// half-stated canvas or rate is refused here, as the bridge refuses it there. Asking for
  /// nothing is not an edit, so it sends nothing and answers with the summary.
  @override
  Future<ProjectActionResult> setSequenceOutput(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    int? canvasWidth,
    int? canvasHeight,
    int? frameRateNumerator,
    int? frameRateDenominator,
    int? shutterBasisPoints,
  }) async {
    if ((canvasWidth == null) != (canvasHeight == null) ||
        (frameRateNumerator == null) != (frameRateDenominator == null)) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_SHAPE_INVALID',
        'a canvas and a frame rate are each two numbers, and half of one was left out',
      );
    }
    if (canvasWidth != null && (canvasWidth == 0 || canvasHeight == 0)) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_SHAPE_INVALID',
        'a canvas is two positive numbers',
      );
    }
    await ensureAttached();
    if (canvasWidth != null) {
      final applied = await _sequenceCommand(
        session,
        sequenceId,
        'timeline.sequence.set_canvas',
        {
          'sequence_canvas': {'width': canvasWidth, 'height': canvasHeight},
        },
      );
      if (!applied.succeeded) return applied;
    }
    if (frameRateNumerator != null) {
      final applied = await _sequenceCommand(
        session,
        sequenceId,
        'timeline.sequence.set_frame_rate',
        {
          'sequence_frame_rate': {
            'numerator': frameRateNumerator,
            'denominator': frameRateDenominator,
          },
        },
      );
      if (!applied.succeeded) return applied;
    }
    if (shutterBasisPoints != null) {
      return _sequenceCommand(
        session,
        sequenceId,
        'timeline.sequence.set_shutter',
        {'fraction_basis_points': shutterBasisPoints},
      );
    }
    return ProjectActionResult(succeeded: true, view: _snapshot());
  }

  /// Every sequence the project holds, with its name and its size.
  ///
  /// `project.sequences` is the query, and the counts come with it: a panel that showed names
  /// alone would make a person open each one to learn which has content.
  @override
  Future<ProjectSequenceList> listProjectSequences(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final result = await query('project.sequences', const {});
    final listed = result['project_sequences'];
    if (listed is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCES_UNREADABLE',
        'the host did not list this project\'s sequences',
      );
    }
    _takeRevision(result);
    return ProjectSequenceList(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: revision,
      items: [
        for (final value in listed)
          if (value is Map<String, Object?>)
            ProjectSequenceSummary(
              id: _string(value, 'id'),
              name: _string(value, 'name'),
              tracks: _integer(value, 'tracks', fallback: 0),
              clips: _integer(value, 'clips', fallback: 0),
              sequenceFrameRate: switch (value['sequence_frame_rate']) {
                final Map<String, Object?> rate => ProjectRationalRate(
                  _integer(rate, 'numerator', fallback: 1),
                  _integer(rate, 'denominator', fallback: 1),
                ),
                _ => null,
              },
              sequenceCanvas: switch (value['sequence_canvas']) {
                final Map<String, Object?> canvas => ProjectSequenceCanvas(
                  _integer(canvas, 'width', fallback: 1),
                  _integer(canvas, 'height', fallback: 1),
                ),
                _ => null,
              },
            ),
      ],
    );
  }

  /// Creates a sequence with its own name, frame rate and canvas.
  ///
  /// The id is the page's, for the reason a track's is: the command answers with the id it
  /// used, but a page that read it from the answer would have two sources for one name. The
  /// half-stated shapes are refused here as the bridge refuses them there — a canvas needs
  /// both numbers, because the other half would be a number nobody typed.
  @override
  Future<ProjectActionResult> createTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int canvasWidth,
    required int canvasHeight,
  }) {
    if (frameRateNumerator <= 0 ||
        frameRateDenominator <= 0 ||
        canvasWidth == 0 ||
        canvasHeight == 0) {
      throw ProjectGatewayException(
        'WEB_SEQUENCE_SHAPE_INVALID',
        'a sequence needs a positive frame rate and a canvas, and this one is '
            '$frameRateNumerator/$frameRateDenominator on '
            '${canvasWidth}x$canvasHeight',
      );
    }
    return _actionFromCommand('timeline.sequences.create', {
      'sequence_id': uuidV4(),
      'name': name,
      'frame_rate': {
        'numerator': frameRateNumerator,
        'denominator': frameRateDenominator,
      },
      'canvas': {'width': canvasWidth, 'height': canvasHeight},
    }, session);
  }

  /// Renames a sequence the project holds.
  ///
  /// One id and one name: the engine owns everything else about the sequence, and a page
  /// that restated it would have to invent the frame rate, the canvas and the tracks it
  /// never read.
  @override
  Future<ProjectActionResult> renameTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String name,
  }) => _actionFromCommand('timeline.sequences.rename', {
    'sequence_id': sequenceId,
    'name': name,
  }, session);

  /// Removes a sequence the project holds.
  ///
  /// The engine refuses this while a compound clip still draws the sequence, because a
  /// project that lost a sequence a clip names could not be saved. The page sends the id
  /// and shows the engine's refusal rather than predicting it: the set of clips that draw
  /// a sequence is not something the page holds.
  @override
  Future<ProjectActionResult> removeTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
  }) => _actionFromCommand('timeline.sequences.remove', {
    'sequence_id': sequenceId,
  }, session);

  /// Removes one item from the project's media library.
  ///
  /// The engine decides what a removal means — the clips that used it, the credits the
  /// project no longer owes — so this is an id and nothing else.
  @override
  Future<ProjectActionResult> removeMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) => _actionFromCommand('media.remove', {'media_id': mediaId}, session);

  /// Slides a clip's source window inside it, changing no position on the timeline.
  ///
  /// The three trim-family verbs differ in what they move and agree in what they send:
  /// one clip id and one signed time. The ENGINE clamps the result to what the clip holds
  /// and what its neighbours allow, so a page that pre-clamped would be second-guessing a
  /// boundary it cannot see.
  @override
  Future<ProjectActionResult> slipTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) => _trimFamily('timeline.clip.slip', session, clipId, delta);

  /// Moves the boundary between this clip and the one after it.
  @override
  Future<ProjectActionResult> rollTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) => _trimFamily('timeline.clip.roll', session, clipId, delta);

  /// Moves a clip and its neighbours' boundaries together, keeping the programme length.
  @override
  Future<ProjectActionResult> slideTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) => _trimFamily('timeline.clip.slide', session, clipId, delta);

  Future<ProjectActionResult> _trimFamily(
    String commandId,
    ProjectSessionHandle session,
    String clipId,
    ProjectRationalTime delta,
  ) => _actionFromCommand(commandId, {
    'clip_id': clipId,
    'delta': {'numerator': delta.numerator, 'denominator': delta.denominator},
  }, session);

  /// Lowers one clip under a voice track by the amount a person chose.
  ///
  /// The window's own path multiplies decibels by a thousand before the bridge sees
  /// them, and the command carries millidecibels, so the conversion happens here in the
  /// same place and with the same arithmetic: a duck that reached the host as decibels
  /// would be a thousand times too deep.
  @override
  Future<ProjectActionResult> duckTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String voiceTrackId,
    required int duckDecibels,
  }) => _actionFromCommand('timeline.clip.duck', {
    'track_id': trackId,
    'clip_id': clipId,
    'voice_track_id': voiceTrackId,
    'duck_millidecibels': duckDecibels * 1000,
  }, session);

  /// Deletes one clip and closes the gap it leaves on its own track.
  ///
  /// One id, because the engine reads the rest from the project: a ripple delete moves
  /// the clips after it by the deleted clip's length, and a page that sent the new
  /// positions would be computing a layout the engine already owns.
  @override
  Future<ProjectActionResult> rippleDeleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  ) => _actionFromCommand('timeline.clip.ripple_delete', {
    'clip_id': clipId,
  }, session);

  /// The credit lines this project's media owes, in the order the media appears.
  ///
  /// The rule is the catalogue's and the host's, not the page's: two assets that owe the
  /// same line owe it once, an id nobody holds is skipped, and the line itself is the
  /// catalogue's wording. A page that rebuilt those sentences would be a second statement
  /// of a legal fact — which is why this is one route rather than a decode over the media
  /// library the page already holds.
  @override
  Future<List<String>> projectAssetCredits(ProjectSessionHandle session) async {
    await ensureAttached();
    final answer = await transport.get('/api/credits');
    final refusal = answer['code'];
    if (refusal is String) {
      throw ProjectGatewayException(
        refusal,
        answer['message'] as String? ??
            'The host did not list this project\'s credits.',
      );
    }
    final credits = answer['credits'];
    if (credits is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_CREDITS_UNREADABLE',
        'The host did not list this project\'s credits.',
      );
    }
    return [
      for (final line in credits)
        if (line is String) line,
    ];
  }

  /// How far the host's mix is from a delivery target, and what would land it there.
  ///
  /// A read: the measurement is the runtime's and the master's own range is the project's,
  /// so the page cannot compute this from anything it holds. `null` means the host's meter
  /// has heard nothing worth measuring — not that the mix is on target.
  @override
  Future<ProjectLoudnessCorrection?> previewLoudnessCorrection(
    ProjectSessionHandle session, {
    ProjectLoudnessTarget target = ProjectLoudnessTarget.broadcast,
  }) async {
    await ensureAttached();
    final answer = await transport.get(
      '/api/preview/loudness?target=${target.wireName}',
    );
    final refusal = answer['code'];
    if (refusal is String) {
      throw ProjectGatewayException(
        refusal,
        answer['message'] as String? ?? 'The host did not measure this mix.',
      );
    }
    final correction = answer['correction'];
    if (correction == null) return null;
    if (correction is! Map) {
      throw const ProjectGatewayException(
        'WEB_MIX_UNREADABLE',
        'The host answered about the mix in no shape this build understands.',
      );
    }
    final fields = Map<String, Object?>.from(correction);
    final measured = fields['measured_lufs'];
    final distance = fields['distance_lu'];
    final gain = fields['gain_millidecibels'];
    final summary = fields['summary'];
    if (measured is! num ||
        distance is! num ||
        gain is! int ||
        summary is! String) {
      throw const ProjectGatewayException(
        'WEB_MIX_UNREADABLE',
        'The host answered about the mix with numbers this build cannot read.',
      );
    }
    return ProjectLoudnessCorrection(
      target: target,
      measuredLufs: measured.toDouble(),
      distanceLu: distance.toDouble(),
      gainMillidecibels: gain,
      clamped: fields['clamped'] == true,
      limiterEngaged: fields['limiter_engaged'] == true,
      actionable: fields['actionable'] == true,
      summary: summary,
    );
  }

  ProjectPreviewState _previewStateFrom(Map<String, Object?> answer) {
    // A refused verb answers `{"code": …, "message": …}` rather than a state. Raising it
    // here rather than reading on means a page that asked for a speed the window does not
    // offer is told which speed, instead of being told the host did not say where its
    // playhead is.
    final code = answer['code'];
    if (code is String) {
      final message = answer['message'];
      throw ProjectGatewayException(
        code,
        message is String ? message : 'the host refused to drive the transport',
      );
    }
    final position = answer['position'];
    if (position is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_PREVIEW_UNREADABLE',
        'the host did not say where its playhead is',
      );
    }
    return ProjectPreviewState(
      position: _rational(position),
      playing: _flag(answer, 'playing'),
      generation: BigInt.from(_integer(answer, 'generation', fallback: 0)),
      frameSequence: BigInt.from(
        _integer(answer, 'frame_sequence', fallback: 0),
      ),
      width: _integer(answer, 'width', fallback: 0),
      height: _integer(answer, 'height', fallback: 0),
      carriesSound: _flag(answer, 'carries_sound'),
      // Where the programme stops, and the rate it runs at. Both are null on a host
      // that has published no programme: the viewer already reads a null `contentEnd`
      // as "nothing to draw", which is the truth there rather than a zero.
      contentEnd: _rationalOrNull(answer['content_end']),
      sequenceFrameRate: _rateOrNull(answer['frame_rate']),
    );
  }

  /// Moves one clip on the host's timeline.
  ///
  /// The first edit a person makes on the page: a drag in the timeline. It goes through
  /// the same command the window sends (`timeline.clip.move`), with the clip, the track and
  /// the exact start time the gesture produced.
  @override
  Future<ProjectActionResult> moveTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) => _actionFromCommand('timeline.clip.move', {
    'clip_id': clipId,
    'track_id': trackId,
    'timeline_start': _timeArguments(timelineStart),
  }, session);

  /// Splits one clip at an exact time.
  ///
  /// The half that keeps playing needs a NEW clip id, and the engine takes it from the
  /// caller (`ClipId::generate` on the window's path). The page generates it here, in the
  /// spelling the core validates — a version 4 UUID — so the two surfaces name a split the
  /// same way.
  @override
  Future<ProjectActionResult> splitTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) => _actionFromCommand('timeline.clip.split', {
    'clip_id': clipId,
    'new_clip_id': uuidV4(),
    'timeline_time': _timeArguments(timelineTime),
  }, session);

  /// Adds a marker, with an id the page generates (the core validates v4).
  @override
  Future<ProjectActionResult> addTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectRationalTime timelineTime,
    required String label,
  }) => _actionFromCommand('timeline.marker.add', {
    'marker_id': uuidV4(),
    'timeline_time': _timeArguments(timelineTime),
    'label': label,
  }, session);

  @override
  Future<ProjectActionResult> detectMediaBeats(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String mediaId,
    required ProjectRationalTime timelineOffset,
    String detector = 'beat-this',
    double sensitivity = 50,
    double minConfidence = 0.5,
    bool addMarkers = true,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/beats/detect', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_revision': current.revision.toInt(),
      'media_id': mediaId,
      'detector': detector,
      'sensitivity': sensitivity,
      'min_confidence': minConfidence,
      'add_markers': addMarkers,
      'offset_numerator': timelineOffset.numerator.toInt(),
      'offset_denominator': timelineOffset.denominator,
    });
    if (answer['succeeded'] != true) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: (answer['error_code'] as String?) ?? 'BEAT_DETECTION_FAILED',
        message:
            (answer['message'] as String?) ?? 'the host refused beat detection',
      );
    }
    final view = await _refreshSummary();
    return ProjectActionResult(
      succeeded: true,
      message: (answer['message'] as String?) ?? '',
      view: view,
    );
  }

  /// Renames a marker. Its id and time do not move.
  @override
  Future<ProjectActionResult> renameTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required String label,
  }) => _actionFromCommand('timeline.marker.rename', {
    'marker_id': markerId,
    'label': label,
  }, session);

  /// Removes a marker.
  @override
  Future<ProjectActionResult> deleteTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String markerId,
  ) => _actionFromCommand('timeline.marker.delete', {
    'marker_id': markerId,
  }, session);

  /// Removes one clip from the host's timeline.
  @override
  Future<ProjectActionResult> deleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  ) => _actionFromCommand('timeline.clip.delete', {'clip_id': clipId}, session);

  /// Trims one edge of a clip to an exact time.
  ///
  /// `ripple` is a command input and never project state, exactly as on the window: it is
  /// what makes an end trim close the gap instead of leaving one, and it is only sent when
  /// the caller asked for it — an absent key is the plain trim.
  @override
  Future<ProjectActionResult> trimTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
    bool? ripple,
  }) => _actionFromCommand('timeline.clip.trim', {
    'clip_id': clipId,
    'edge': edge == ProjectTimelineTrimEdge.start ? 'start' : 'end',
    'timeline_time': _timeArguments(timelineTime),
    'ripple': ?ripple,
  }, session);

  @override
  Future<ProjectActionResult> resizeTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
  }) => _actionFromCommand('timeline.clip.resize', {
    'clip_id': clipId,
    'edge': edge == ProjectTimelineTrimEdge.start ? 'start' : 'end',
    'timeline_time': _timeArguments(timelineTime),
  }, session);

  @override
  Future<ProjectTimelineClipSnapshot> getTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    final entry = await _clipEntry(trackId, clipId);
    final content = entry['content'];
    final settings = entry['settings'];
    final duration = entry['timeline_duration'];
    if (content is! Map<String, Object?> ||
        settings is! Map<String, Object?> ||
        duration is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip this page cannot copy',
      );
    }
    return ProjectTimelineClipSnapshot(
      contentJson: jsonEncode(content),
      settingsJson: jsonEncode(settings),
      timelineDuration: _rational(duration),
    );
  }

  @override
  Future<ProjectActionResult> insertTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String contentJson,
    required String settingsJson,
  }) {
    final content = jsonDecode(contentJson);
    final settings = jsonDecode(settingsJson);
    if (content is! Map<String, Object?> ||
        settings is! Map<String, Object?> ||
        settings['kind'] is! String ||
        settings['value'] is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'INVALID_CLIP_SNAPSHOT',
        'the copied clip could not be pasted because its data is unreadable',
      );
    }
    return _actionFromCommand('timeline.clip.insert_content', {
      'clip_id': clipId,
      'track_id': trackId,
      'timeline_start': _timeArguments(timelineStart),
      'timeline_duration': _timeArguments(timelineDuration),
      'content': _contentArguments(content),
      'settings': settings,
    }, session);
  }

  /// Moves a whole selection by a delta, as one undo step.
  ///
  /// A group drag is one gesture; five separate commands would cost five undos and could
  /// stop half-applied, which is why the window sends one command too.
  @override
  Future<ProjectActionResult> moveTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  }) => _actionFromCommand('timeline.clips.move', {
    'track_id': trackId,
    'clip_ids': clipIds,
    'delta': _timeArguments(delta),
  }, session);

  /// One clip's own entry, as the host pages it.
  ///
  /// A clip write carries the whole clip (`timeline.clip.update` is
  /// `deny_unknown_fields` and replaces the lot), so the write path starts from this —
  /// the same rule the mixer follows one level up, and the reason a gain change cannot
  /// erase the crop beside it. The page walks the pages rather than assuming the first
  /// one holds the clip, because a long track does not fit in one.
  Future<Map<String, Object?>> _clipEntry(String trackId, String clipId) async {
    var offset = 0;
    while (true) {
      final result = await query('timeline.clips', {
        'track_id': trackId,
        'offset': offset,
        'limit': _hostPageLimit,
      }, 2);
      _takeRevision(result);
      final page = result['timeline_clip_page_v2'];
      if (page is! Map<String, Object?>) {
        throw const ProjectGatewayException(
          'WEB_CLIPS_UNREADABLE',
          'the host did not page that track\'s clips',
        );
      }
      final items = page['items'];
      if (items is List<Object?>) {
        for (final value in items) {
          if (value is Map<String, Object?> && value['clip_id'] == clipId) {
            return value;
          }
        }
      }
      final next = page['next_offset'];
      if (next is! int) break;
      offset = next;
    }
    throw ProjectGatewayException(
      'TIMELINE_CLIP_NOT_FOUND',
      'the host does not have a clip $clipId on track $trackId',
    );
  }

  /// The query tags a clip's content with `type`; the command wants the tag as the key.
  ///
  /// `ClipContent` carries its tag in place (`{"type": "media", ...}`), so the translation is
  /// a copy: a kind this build has never heard of still round-trips instead of being dropped,
  /// which is why this does not enumerate the variants.
  Map<String, Object?> _contentArguments(Map<String, Object?> content) {
    final tag = content['type'];
    if (tag is! String) {
      throw const ProjectGatewayException(
        'WEB_CLIP_CONTENT_TAG_MISSING',
        'the host described a clip without saying what it holds',
      );
    }
    // `ClipContent` is INTERNALLY tagged (`#[serde(tag = "type")]`,
    // `crates/or_core/src/timeline.rs:516`), so the wire form keeps the tag in place:
    // `{"type": "text", "text": …, "formatting": …}`. Wrapping it as `{text: {…}}` — the
    // shape an externally-tagged enum would take — is refused by the engine with
    // `INVALID_ARGUMENTS`, which `crates/or_web/tests/server.rs` now pins.
    return {...content};
  }

  /// The same translation for the settings, which the answer writes as `{kind, value}`.
  Map<String, Object?> _settingsArguments(
    Map<String, Object?> settings,
    Map<String, Object?> value,
  ) {
    final kind = settings['kind'];
    if (kind is! String) {
      throw const ProjectGatewayException(
        'WEB_CLIP_SETTINGS_KIND_MISSING',
        'the host described a clip\'s settings without saying which half they are',
      );
    }
    // `ClipSettings` is ADJACENTLY tagged (`#[serde(tag = "kind", content = "value")]`,
    // `crates/or_core/src/timeline.rs:4700`), so the write keeps both keys. `{visual: {…}}` is
    // the externally-tagged shape and the engine refuses it with `INVALID_ARGUMENTS`;
    // `crates/or_web/tests/server.rs` pins both answers.
    return {'kind': kind, 'value': value};
  }

  /// The audio half of a clip's settings, or an empty map when it has none.
  Map<String, Object?> _clipAudio(Map<String, Object?> entry) {
    final settings = entry['settings'];
    if (settings is! Map<String, Object?>) return const {};
    final value = settings['value'];
    if (value is! Map<String, Object?>) return const {};
    final audio = value['audio'];
    return audio is Map<String, Object?> ? audio : const {};
  }

  /// One clip's audio settings, as the panel draws them.
  @override
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    final audio = _clipAudio(await _clipEntry(trackId, clipId));
    return ProjectTimelineAudioSettings(
      gainMilliDecibels: _integer(audio, 'gain_millidecibels', fallback: 0),
      panBasisPoints: _integer(audio, 'pan_basis_points', fallback: 0),
      fadeIn: _rational(audio['fade_in']),
      fadeOut: _rational(audio['fade_out']),
      noiseReductionDecibels: _integer(
        audio,
        'noise_reduction_decibels',
        fallback: 0,
      ),
    );
  }

  /// Writes the four audio scalars a clip's panel offers, and nothing else.
  ///
  /// `timeline.clip.update` takes the whole clip, so this reads the clip the host pages
  /// and patches only the audio map: the crop, the transform, the opacity, the effect
  /// stack and the transitions go back exactly as they came. The stage fields the panel
  /// can also set — EQ, compressor, echo, the two curves, hum removal, de-essing,
  /// de-reverb, pitch — are refused by name rather than dropped, because half a write
  /// that silently loses a stage is a mix that changes with no message.
  @override
  Future<ProjectActionResult> updateTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineAudioSettings settings,
  }) async {
    final stages = <String>[
      if (settings.updateEq) 'the equaliser',
      if (settings.updateCompressor) 'the compressor',
      if (settings.updateEcho) 'the echo',
      if (settings.updateGainCurve) 'the gain curve',
      if (settings.updatePanCurve) 'the pan curve',
      if (settings.voiceEnhance != null) 'hum removal or de-essing',
      if (settings.reverb != null) 'the reverb',
      if (settings.chorus != null) 'the chorus',
      if (settings.pitch != null) 'the pitch shift',
    ];
    if (stages.isNotEmpty) {
      throw ProjectGatewayException(
        'WEB_CLIP_AUDIO_STAGE_NOT_RESTATED',
        'this page can write a clip\'s level, pan, fades and noise reduction, but not '
            '${stages.join(', ')}: those are stages with their own parameters, and the '
            'clip command replaces the whole clip',
      );
    }
    final entry = await _clipEntry(trackId, clipId);
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    if (settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_SETTINGS_UNREADABLE',
        'the host described a clip\'s settings this page cannot restate',
      );
    }
    final audio = {
      ..._clipAudio(entry),
      'gain_millidecibels': settings.gainMilliDecibels,
      'pan_basis_points': settings.panBasisPoints,
      'fade_in': _timeArguments(settings.fadeIn),
      'fade_out': _timeArguments(settings.fadeOut),
      'noise_reduction_decibels': settings.noiseReductionDecibels,
    };
    final content = entry['content'];
    if (content is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_CONTENT_UNREADABLE',
        'the host described a clip without its content',
      );
    }
    return _actionFromCommand('timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': entry['timeline_duration'],
      'content': _contentArguments(content),
      'settings': _settingsArguments(settingsWire, {
        ...valueWire,
        'audio': audio,
      }),
    }, session);
  }

  /// Sets how fast a media clip consumes its source, and the length that follows from it.
  ///
  /// The engine validates the pair: a clip's `timeline_duration` must be exactly
  /// `source_range.duration × denominator / numerator`, and it refuses the write otherwise
  /// (`playback_rate.apply(clip.timeline_duration) != Some(source_range.duration())` in
  /// `crates/or_core/src/application/timeline.rs`). So the length is computed here in exact
  /// integers and reduced, rather than left for the host to guess: measured on 2026-12-10,
  /// `or timeline set-clip-playback --rate 2/1` on a clip whose source spans `1/2` writes
  /// `timeline_duration: 1/4`.
  @override
  Future<ProjectActionResult> updateTimelineClipPlaybackRate(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalRate rate,
  }) async {
    if (rate.numerator <= 0 || rate.denominator <= 0) {
      throw ProjectGatewayException(
        'WEB_CLIP_RATE_INVALID',
        'a playback rate is two positive whole numbers, and this one is '
            '${rate.numerator}/${rate.denominator}',
      );
    }
    final entry = await _clipEntry(trackId, clipId);
    final content = entry['content'];
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    if (content is! Map<String, Object?> ||
        settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip this page cannot restate',
      );
    }
    if (content['type'] != 'media') {
      throw ProjectGatewayException(
        'WEB_CLIP_RATE_NEEDS_MEDIA',
        'a playback rate belongs to a media clip, and this one holds '
            '${content['type']}',
      );
    }
    final source = content['source_range'];
    final sourceDuration = _rational(
      source is Map<String, Object?> ? source['duration'] : null,
    );
    final numerator = sourceDuration.numerator * BigInt.from(rate.denominator);
    final denominator =
        BigInt.from(sourceDuration.denominator) * BigInt.from(rate.numerator);
    final divisor = numerator.gcd(denominator);
    return _actionFromCommand('timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': {
        'numerator': numerator ~/ divisor,
        'denominator': (denominator ~/ divisor).toInt(),
      },
      'content': _contentArguments({
        ...content,
        'playback_rate': {
          'numerator': rate.numerator,
          'denominator': rate.denominator,
        },
      }),
      'settings': _settingsArguments(settingsWire, valueWire),
    }, session);
  }

  /// Walks a clip's source backwards, or stops it doing so.
  ///
  /// `reversed` lives inside the clip's `content`, next to the source range it reverses,
  /// and `timeline.clip.update` replaces the whole clip — so the write reads the clip the
  /// project holds, patches one key, and sends it back. The rest of the document
  /// (`settings`, `timeline_duration`, the source range) travels as the host wrote it.
  @override
  Future<ProjectActionResult> setTimelineClipReversed(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool reversed,
  }) => _setContentFlag(
    session,
    trackId: trackId,
    clipId: clipId,
    key: 'reversed',
    value: reversed,
  );

  /// Holds one frame for the clip's whole duration, or releases it.
  ///
  /// The flag lives beside `reversed` in the clip's `content`, and the source range is
  /// untouched, so releasing restores the original footage from the same instants.
  @override
  Future<ProjectActionResult> setTimelineClipFrozen(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool frozen,
  }) => _setContentFlag(
    session,
    trackId: trackId,
    clipId: clipId,
    key: 'frozen',
    value: frozen,
  );

  /// Changes the words of a text or caption clip, and how they look.
  ///
  /// The whole clip travels, because `timeline.clip.update` replaces `content` and `settings`
  /// together (`crates/or_core/src/application/types.rs:602`) — so the write starts from what
  /// the project stores, the same rule `_setContentFlag` follows one level down. Only the two
  /// fields a person edited are replaced: the words, and the formatting beside them.
  ///
  /// The formatting names are measured, not guessed (`or timeline set-text` +
  /// `or timeline clips --json`, 2026-12-10): `alignment` is `start|center|end`, `anchor` is
  /// `top|center|bottom`, `weight` is `regular|medium|semibold|bold`, `font` is
  /// `bundled_inter|be_vietnam_pro`, and a background carries its opacity in the colour's
  /// alpha rather than in a field of its own.
  @override
  Future<ProjectActionResult> updateTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineTextContent content,
    required ProjectRationalTime timelineDuration,
  }) async {
    final entry = await _clipEntry(trackId, clipId);
    final stored = entry['content'];
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    if (stored is! Map<String, Object?> ||
        settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip this page cannot restate',
      );
    }
    final kind = switch (content.kind) {
      ProjectTimelineClipContentKind.text => 'text',
      ProjectTimelineClipContentKind.caption => 'caption',
      _ => throw ProjectGatewayException(
        'WEB_TEXT_KIND_INVALID',
        'only a text or a caption clip carries words, and this one is '
            '${content.kind.name}',
      ),
    };
    if (stored['type'] != kind) {
      throw ProjectGatewayException(
        'WEB_TEXT_KIND_MISMATCH',
        'the host holds this clip as ${stored['type']}, so this page cannot write it as '
            '$kind',
      );
    }
    return _actionFromCommand('timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': _timeArguments(timelineDuration),
      'content': _contentArguments({
        ...stored,
        'text': content.text,
        'formatting': _formattingArguments(content.formatting),
      }),
      'settings': _settingsArguments(settingsWire, valueWire),
    }, session);
  }

  /// Ends the session — the same teardown the window performs.
  ///
  /// One POST, because the host owns the decision: `POST /api/close` refuses a dirty project
  /// (`WEB_UNSAVED_CHANGES`, 409) unless the caller permits the loss, and answers
  /// `WEB_SESSION_CLOSING` to the second close (`crates/or_web/src/server.rs:605`). The page
  /// therefore does not decide whether the work is saved — it asks, and reports what the host
  /// said.
  ///
  /// The answer is a refusal rather than a quiet `void` when the host refuses, because a project
  /// that did NOT close must not look closed: the shell keeps the editor up and shows the reason.
  @override
  Future<void> close(
    ProjectSessionHandle session, {
    required bool discardUnsaved,
    bool discardRecoveryCheckpoint = false,
  }) async {
    final id = session is RemoteProjectSession ? session.id : '';
    final identity = _identities[id];
    final target = identity?.projectId ?? id;
    await ensureAttached();
    final answer = await transport.post('/api/close', {
      'discard_unsaved': discardUnsaved,
      'discard_recovery_checkpoint': discardRecoveryCheckpoint,
      if (target.isNotEmpty) 'project_id': target,
      if (identity != null && identity.projectInstanceId.isNotEmpty)
        'project_instance_id': identity.projectInstanceId,
    });
    if (answer['closed'] == true) {
      if (id.isNotEmpty) _identities.remove(id);
      if (id.isEmpty || id == _currentIdentityId) {
        _forgetAttachment();
        // The host brings a neighbour forward when the closed tab was in front.
        // Adopt whatever it now reports so the next request is not aimed at a
        // project that has gone.
        try {
          await _refreshSession();
        } catch (_) {
          // Closing the last project is a real Home state, not a failure.
        }
      }
      return;
    }
    throw ProjectGatewayException(
      answer['code'] is String
          ? answer['code']! as String
          : 'WEB_CLOSE_REFUSED',
      answer['message'] is String
          ? answer['message']! as String
          : 'the host did not close the project',
    );
  }

  /// What the settings row should say: the surface this page arrived on.
  ///
  /// A browser cannot ask the host about the window's surface, because on the page there is no
  /// separate surface to ask about — the socket that delivered this document IS it. The answer
  /// therefore comes from the document's own origin, and `connections` stays zero because a page
  /// has no way to count the other viewers.
  ///
  /// A document that did not arrive over HTTP (`file://`, the desktop window, a test harness)
  /// has no surface to report and answers the stopped state, so the switch is not lit in a
  /// window that is not serving anything.
  @override
  Future<ProjectWebSurfaceState> webSurfaceState(
    ProjectSessionHandle session,
  ) async {
    final origin = webSurfaceOriginOf(Uri.base);
    if (origin == null) return const ProjectWebSurfaceState.stopped();
    return ProjectWebSurfaceState(
      running: true,
      address: origin.address,
      host: origin.host,
      port: origin.port,
      connections: 0,
    );
  }

  /// Refused by name: a page cannot bind the socket it is being served from.
  ///
  /// The window's own contract says a second start while the surface is up reports the running
  /// surface (`project_gateway.dart:4335`) — but the page cannot honour a DIFFERENT host or port
  /// it was handed, and silently reporting the one in use would look like the request worked.
  @override
  Future<ProjectWebSurfaceState> startWebSurface(
    ProjectSessionHandle session, {
    required String host,
    required int port,
  }) async => throw const ProjectGatewayException(
    'WEB_SURFACE_IS_THIS_PAGE',
    'this page is already being served by the surface it would start, so the address it '
        'runs on is the one in the location bar',
  );

  /// Refused by name: a page cannot release the socket it is being served from.
  @override
  Future<ProjectWebSurfaceState> stopWebSurface(
    ProjectSessionHandle session,
  ) async => throw const ProjectGatewayException(
    'WEB_SURFACE_IS_THIS_PAGE',
    'stopping the surface would close the page asking, so it has to be done in the window',
  );

  /// One clip's visual settings, as the panel draws them.
  ///
  /// Read out of the clip's own stored settings, behind [getTimelineClipAnimation]'s rule:
  /// a clip's picture is `settings.value`, and there is no visual query of its own. The
  /// decoded value states what the clip HOLDS and sets every `update…` flag false, so an
  /// apply that changed one control writes one control.
  @override
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => _visualSettingsFrom(await _clipVisualValue(trackId, clipId));

  /// Writes a clip's picture — transform, crop, opacity, blend, mask, key, pin, curves,
  /// wheels, lookup table, shader, effects, transitions — as one whole-clip update.
  ///
  /// [ProjectTimelineVisualSettings] has no half a command could patch: `timeline.clip.update`
  /// replaces `content` and `settings` together, so the write starts from the document the
  /// project holds, states only the fields this call's `update…` flags name, and restates the
  /// rest — which is why a crop change cannot blank a grade beside it. The transform, crop and
  /// opacity are written unconditionally, because the native path writes all three whatever
  /// else was asked (`crates/or_app_bridge/src/api/project_clip_settings.rs:594`).
  ///
  /// The clip's sound is its own verb's to write ([updateTimelineClipAudioSettings]): a visual
  /// update that carries an audio value moves the level, pan, fades and noise reduction, and
  /// leaves the stages the clip already holds alone, because a stage is a parameter set this
  /// page has no verb for and dropping one silently would change the mix with no message.
  @override
  Future<ProjectActionResult> updateTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineVisualSettings settings,
  }) async {
    final entry = await _clipEntry(trackId, clipId);
    final content = entry['content'];
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    final duration = entry['timeline_duration'];
    if (content is! Map<String, Object?> ||
        settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?> ||
        duration is! Map<String, Object?> ||
        settingsWire['kind'] != 'visual') {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip this page cannot restate',
      );
    }
    return _actionFromCommand('timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': duration,
      'content': _contentArguments(content),
      'settings': _settingsArguments(
        settingsWire,
        _visualSettingsArguments(settings, valueWire),
      ),
    }, session);
  }

  /// The keyframes a clip's picture already moves by.
  ///
  /// Read out of the clip's own settings, because the animation is stored inside them
  /// (`settings.value.animation.<channel>.keyframes`, measured 2026-12-10) and there is no
  /// animation query of its own. An absent channel is an empty list, which is how the engine
  /// writes a channel nobody has touched.
  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    final value = await _clipVisualValue(trackId, clipId);
    return _animationFrom(value['animation']);
  }

  /// Writes a clip's whole animation.
  ///
  /// The clip travels with it: `timeline.clip.update` replaces `content` and `settings`
  /// together, so the animation is swapped inside the settings the project already holds
  /// rather than sent on its own.
  @override
  Future<ProjectActionResult> updateTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectClipAnimation animation,
  }) async {
    final entry = await _clipEntry(trackId, clipId);
    final content = entry['content'];
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    final duration = entry['timeline_duration'];
    if (content is! Map<String, Object?> ||
        settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?> ||
        duration is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip this page cannot restate',
      );
    }
    return _actionFromCommand('timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': duration,
      'content': _contentArguments(content),
      'settings': _settingsArguments(settingsWire, {
        ...valueWire,
        'animation': _animationArguments(animation),
      }),
    }, session);
  }

  /// A clip's visual settings, or a refusal naming what it holds instead.
  Future<Map<String, Object?>> _clipVisualValue(
    String trackId,
    String clipId,
  ) async {
    final entry = await _clipEntry(trackId, clipId);
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    if (settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?> ||
        settingsWire['kind'] != 'visual') {
      throw ProjectGatewayException(
        'WEB_CLIP_NEEDS_VISUAL',
        'only a visual clip carries a picture, and this one holds '
            '${settingsWire is Map<String, Object?> ? settingsWire['kind'] : 'nothing'}',
      );
    }
    return valueWire;
  }

  /// The engine's default visual document, as a text or compound insert sends it.
  ///
  /// `VisualSettings::default()` serialised (`crates/or_core/src/timeline.rs:3262`): the
  /// transform, the crop and the opacity carry their identity numbers, the effect stack is
  /// empty, and both transitions are `null`. Those six keys are the ones the struct does not
  /// default on the way in, so a document that omitted one would be refused; the other
  /// fields are left out exactly as the engine leaves them out.
  static const Map<String, Object?> _visualDefaultSettings = {
    'transform': {
      'x_milli_canvas': 0,
      'y_milli_canvas': 0,
      'scale_x_milli': 1000,
      'scale_y_milli': 1000,
      'rotation_milli_degrees': 0,
      'anchor_x_basis_points': 5000,
      'anchor_y_basis_points': 5000,
    },
    'crop': {
      'left_basis_points': 0,
      'top_basis_points': 0,
      'right_basis_points': 0,
      'bottom_basis_points': 0,
    },
    'opacity': {'basis_points': 10000},
    'effects': <Object?>[],
    'transition_in': null,
    'transition_out': null,
    'audio': {
      'gain_millidecibels': 0,
      'pan_basis_points': 0,
      'fade_in': {'numerator': 0, 'denominator': 1},
      'fade_out': {'numerator': 0, 'denominator': 1},
      'noise_reduction_decibels': 0,
    },
  };

  /// One clip's stored visual document, decoded for the panel.
  ///
  /// A mirror of the bridge's `visual_settings_view`
  /// (`crates/or_app_bridge/src/api/project.rs:3392`), field for field and default for
  /// default: an absent mask is no mask, an absent key is the default green one behind a
  /// `chromaKeyPresent` of false, and a missing wheel is the neutral one. The `update…`
  /// flags are all false because a read states what the clip holds — a surface that wrote
  /// back what it read must not be able to reset a field nobody touched.
  ProjectTimelineVisualSettings _visualSettingsFrom(
    Map<String, Object?> value,
  ) {
    Map<String, Object?> part(String key) {
      final under = value[key];
      return under is Map<String, Object?> ? under : const {};
    }

    int number(Map<String, Object?> under, String key, {int fallback = 0}) =>
        _integer(under, key, fallback: fallback);

    ProjectRationalTime time(Object? under) =>
        under == null ? ProjectRationalTime(BigInt.zero, 1) : _rational(under);

    final transform = part('transform');
    final crop = part('crop');
    final opacity = part('opacity');
    final mask = value['mask'];
    final key = value['chroma_key'];
    final backgroundRemoval = value['background_removal'];
    final pin = value['corner_pin'];
    final curves = part('curves');
    final wheels = value['wheels'];
    final lut = value['lut'];
    final shader = value['shader'];
    final audio = part('audio');
    final transitionIn = value['transition_in'];
    final transitionOut = value['transition_out'];

    /// A curve as the `input:output` text the panel edits, the form the bridge formats
    /// (`crates/or_app_bridge/src/api/project.rs:3751`): the stored form is the point list,
    /// and a text that was never edited has to come back identical to one nobody touched.
    String curveText(String name) {
      final curve = curves[name];
      if (curve is! Map<String, Object?>) return '';
      final points = curve['points'];
      if (points is! List<Object?>) return '';
      return [
        for (final point in points)
          if (point is Map<String, Object?>)
            '${_integer(point, 'input', fallback: 0)}:'
                '${_integer(point, 'output', fallback: 0)}',
      ].join(',');
    }

    int wheel(String name, String axis) {
      final under = wheels is Map<String, Object?> ? wheels[name] : null;
      return under is Map<String, Object?>
          ? _integer(under, axis, fallback: 0)
          : 0;
    }

    // The effects are stored tagged (`{"kind": …, "parameters": {...}}`) and the panel's
    // flat fields are a view of the same values, so the rows are read once by kind: the
    // last row of a kind wins, which is the order `visual_settings_view` walks them in.
    final stack = <int>[];
    final parameters = <int, Map<String, Object?>>{};
    final rows = value['effects'];
    if (rows is List<Object?>) {
      for (final row in rows) {
        if (row is! Map<String, Object?>) continue;
        final kind = _effectKindCode(row['kind']);
        if (kind == 0) continue;
        stack.add(kind);
        final controls = row['parameters'];
        parameters[kind] = controls is Map<String, Object?>
            ? controls
            : const {};
      }
    }
    int effect(int kind, String name, {int fallback = 0}) => _integer(
      parameters[kind] ?? const <String, Object?>{},
      name,
      fallback: fallback,
    );

    return ProjectTimelineVisualSettings(
      xMilliCanvas: number(transform, 'x_milli_canvas'),
      yMilliCanvas: number(transform, 'y_milli_canvas'),
      scaleXMilli: number(transform, 'scale_x_milli', fallback: 1000),
      scaleYMilli: number(transform, 'scale_y_milli', fallback: 1000),
      rotationMilliDegrees: number(transform, 'rotation_milli_degrees'),
      anchorXBasisPoints: number(
        transform,
        'anchor_x_basis_points',
        fallback: 5000,
      ),
      anchorYBasisPoints: number(
        transform,
        'anchor_y_basis_points',
        fallback: 5000,
      ),
      cropLeftBasisPoints: number(crop, 'left_basis_points'),
      cropTopBasisPoints: number(crop, 'top_basis_points'),
      cropRightBasisPoints: number(crop, 'right_basis_points'),
      cropBottomBasisPoints: number(crop, 'bottom_basis_points'),
      opacityBasisPoints: number(opacity, 'basis_points', fallback: 10000),
      blend: _blendFrom(value['blend']),
      adjustment: _flag(value, 'adjustment'),
      mask: mask is Map<String, Object?>
          ? ProjectTimelineMask(
              shape: _maskShapeFrom(mask['shape']),
              centreXBasisPoints: number(
                mask,
                'centre_x_basis_points',
                fallback: 5000,
              ),
              centreYBasisPoints: number(
                mask,
                'centre_y_basis_points',
                fallback: 5000,
              ),
              widthBasisPoints: number(
                mask,
                'width_basis_points',
                fallback: 10000,
              ),
              heightBasisPoints: number(
                mask,
                'height_basis_points',
                fallback: 10000,
              ),
              rotationMilliDegrees: number(mask, 'rotation_milli_degrees'),
              featherBasisPoints: number(mask, 'feather_basis_points'),
              inverted: _flag(mask, 'inverted'),
            )
          : null,
      chromaKey: key is Map<String, Object?>
          ? ProjectTimelineChromaKey(
              red: number(key, 'red'),
              green: number(key, 'green', fallback: 255),
              blue: number(key, 'blue'),
              similarityBasisPoints: number(
                key,
                'similarity_basis_points',
                fallback: 4000,
              ),
              smoothnessBasisPoints: number(
                key,
                'smoothness_basis_points',
                fallback: 1000,
              ),
              spillBasisPoints: number(
                key,
                'spill_basis_points',
                fallback: 5000,
              ),
            )
          : null,
      backgroundRemoval: backgroundRemoval is Map<String, Object?>
          ? ProjectTimelineBackgroundRemoval(
              modelId: backgroundRemoval['model_id'] is String
                  ? backgroundRemoval['model_id']! as String
                  : '',
              edgeShiftBasisPoints: number(
                backgroundRemoval,
                'edge_shift_basis_points',
              ),
              featherBasisPoints: number(
                backgroundRemoval,
                'feather_basis_points',
              ),
            )
          : null,
      cornerPin: pin is Map<String, Object?>
          ? ProjectTimelineCornerPin(
              topLeft: _cornerFrom(pin['top_left']),
              topRight: _cornerFrom(pin['top_right']),
              bottomRight: _cornerFrom(pin['bottom_right']),
              bottomLeft: _cornerFrom(pin['bottom_left']),
            )
          : null,
      curveMaster: curveText('master'),
      curveRed: curveText('red'),
      curveGreen: curveText('green'),
      curveBlue: curveText('blue'),
      updateCurves: false,
      wheelShadowsBlueAmber: wheel('shadows', 'blue_amber'),
      wheelShadowsGreenMagenta: wheel('shadows', 'green_magenta'),
      wheelShadowsLumaCodes: wheel('shadows', 'luma_codes'),
      wheelMidtonesBlueAmber: wheel('midtones', 'blue_amber'),
      wheelMidtonesGreenMagenta: wheel('midtones', 'green_magenta'),
      wheelMidtonesLumaCodes: wheel('midtones', 'luma_codes'),
      wheelHighlightsBlueAmber: wheel('highlights', 'blue_amber'),
      wheelHighlightsGreenMagenta: wheel('highlights', 'green_magenta'),
      wheelHighlightsLumaCodes: wheel('highlights', 'luma_codes'),
      updateWheels: false,
      lutName: lut is Map<String, Object?> && lut['name'] is String
          ? lut['name']! as String
          : '',
      lutAmountBasisPoints: lut is Map<String, Object?>
          ? number(lut, 'amount_basis_points', fallback: 10000)
          : 10000,
      updateLut: false,
      shaderName: shader is Map<String, Object?> && shader['name'] is String
          ? shader['name']! as String
          : '',
      shaderAmountBasisPoints: shader is Map<String, Object?>
          ? number(shader, 'amount_basis_points', fallback: 10000)
          : 10000,
      shaderParametersMilli:
          shader is Map<String, Object?> &&
              shader['parameters'] is List<Object?>
          ? [
              for (final value in shader['parameters']! as List<Object?>)
                if (value is int) value,
            ]
          : const [],
      updateShader: false,
      brightnessAmountMilli: effect(1, 'amount_milli'),
      contrastAmountMilli: effect(2, 'amount_milli', fallback: 1000),
      saturationAmountMilli: effect(3, 'amount_milli', fallback: 1000),
      gaussianBlurRadiusMilli: effect(4, 'radius_milli'),
      exposureStopsMilli: effect(5, 'stops_milli'),
      temperatureAmountMilli: effect(6, 'amount_milli'),
      tintAmountMilli: effect(7, 'amount_milli'),
      vibranceAmountMilli: effect(8, 'amount_milli'),
      vignetteAmountMilli: effect(9, 'amount_milli'),
      sharpenAmountMilli: effect(10, 'amount_milli'),
      sharpenRadiusMilli: effect(10, 'radius_milli'),
      posterizeLevels: effect(11, 'levels', fallback: 64),
      hueRotateDegreesMilli: effect(12, 'degrees_milli'),
      motionBlurDistanceMilli: effect(13, 'distance_milli'),
      motionBlurAngleMilliDegrees: effect(13, 'angle_milli_degrees'),
      spinBlurSweepMilliDegrees: effect(14, 'sweep_milli_degrees'),
      zoomBlurAmountBasisPoints: effect(15, 'amount_basis_points'),
      glowRadiusMilli: effect(16, 'radius_milli'),
      glowAmountBasisPoints: effect(16, 'amount_basis_points'),
      grainAmountBasisPoints: effect(17, 'amount_basis_points'),
      grainSizeHundredths: effect(17, 'size_hundredths', fallback: 8),
      shadowLiftBasisPoints: effect(18, 'lift_basis_points'),
      highlightRecoverBasisPoints: effect(18, 'recover_basis_points'),
      clarityAmountBasisPoints: effect(19, 'amount_basis_points'),
      clarityRadiusMilli: effect(19, 'radius_milli', fallback: 8000),
      pixelateSizeMilli: effect(20, 'size_milli', fallback: 8000),
      glitchDistanceMilli: effect(21, 'distance_milli'),
      glitchBandMilli: effect(21, 'band_milli', fallback: 60),
      edgeDetectAmountBasisPoints: effect(22, 'amount_basis_points'),
      sketchAmountBasisPoints: effect(23, 'amount_basis_points'),
      vhsChromaShiftMilli: effect(24, 'chroma_shift_milli'),
      vhsScanlineBasisPoints: effect(24, 'scanline_basis_points'),
      transitionIn: _transitionFrom(
        transitionIn is Map<String, Object?> ? transitionIn['kind'] : null,
      ),
      transitionInDuration: time(
        transitionIn is Map<String, Object?> ? transitionIn['duration'] : null,
      ),
      transitionInEasing: _transitionEasingFrom(
        transitionIn is Map<String, Object?> ? transitionIn['easing'] : null,
      ),
      transitionOut: _transitionFrom(
        transitionOut is Map<String, Object?> ? transitionOut['kind'] : null,
      ),
      transitionOutDuration: time(
        transitionOut is Map<String, Object?>
            ? transitionOut['duration']
            : null,
      ),
      transitionOutEasing: _transitionEasingFrom(
        transitionOut is Map<String, Object?> ? transitionOut['easing'] : null,
      ),
      updateTransitionIn: false,
      updateTransitionOut: false,
      modifiedEffects: const {},
      bypassedEffects: number(value, 'bypassed'),
      updateEffectBypass: false,
      effectStack: stack,
      updateEffectStack: false,
      audio: ProjectTimelineAudioSettings(
        gainMilliDecibels: number(audio, 'gain_millidecibels'),
        panBasisPoints: number(audio, 'pan_basis_points'),
        fadeIn: time(audio['fade_in']),
        fadeOut: time(audio['fade_out']),
        noiseReductionDecibels: number(audio, 'noise_reduction_decibels'),
      ),
    );
  }

  /// The whole visual document a clip update writes, built from the document it holds.
  ///
  /// `settings.value` is replaced by this map, so every key the caller did not state is the
  /// key the project already had: the stored map is the base and only the fields whose
  /// `update…` flag is set are overwritten. That is the same rule the bridge's
  /// `apply_visual_settings` follows (`crates/or_app_bridge/src/api/project_clip_settings.rs:594`),
  /// including its two clearings — an inert chroma key and an identity corner pin are stored
  /// as absence rather than as a value that draws nothing.
  Map<String, Object?> _visualSettingsArguments(
    ProjectTimelineVisualSettings settings,
    Map<String, Object?> stored,
  ) {
    final visual = <String, Object?>{
      ...stored,
      'transform': {
        'x_milli_canvas': settings.xMilliCanvas,
        'y_milli_canvas': settings.yMilliCanvas,
        'scale_x_milli': settings.scaleXMilli,
        'scale_y_milli': settings.scaleYMilli,
        'rotation_milli_degrees': settings.rotationMilliDegrees,
        'anchor_x_basis_points': settings.anchorXBasisPoints,
        'anchor_y_basis_points': settings.anchorYBasisPoints,
      },
      'crop': {
        'left_basis_points': settings.cropLeftBasisPoints,
        'top_basis_points': settings.cropTopBasisPoints,
        'right_basis_points': settings.cropRightBasisPoints,
        'bottom_basis_points': settings.cropBottomBasisPoints,
      },
      'opacity': {'basis_points': settings.opacityBasisPoints},
    };
    if (settings.updateAdjustment) {
      visual['adjustment'] = settings.adjustment;
    }
    if (settings.updateBlend) {
      visual['blend'] = settings.blend.wireName;
    }
    if (settings.updateMask) {
      final mask = settings.mask;
      visual['mask'] = mask == null
          ? null
          : {
              'shape': mask.shape.wireName,
              'centre_x_basis_points': mask.centreXBasisPoints,
              'centre_y_basis_points': mask.centreYBasisPoints,
              'width_basis_points': mask.widthBasisPoints,
              'height_basis_points': mask.heightBasisPoints,
              'rotation_milli_degrees': mask.rotationMilliDegrees,
              'feather_basis_points': mask.featherBasisPoints,
              'inverted': mask.inverted,
            };
    }
    if (settings.updateChromaKey) {
      final key = settings.chromaKey;
      // A key with no similarity and no smoothness removes nothing, which is the user
      // asking for none; the bridge stores absence for both that and a null key.
      visual['chroma_key'] = key == null || key.removesNothing
          ? null
          : {
              'red': key.red,
              'green': key.green,
              'blue': key.blue,
              'similarity_basis_points': key.similarityBasisPoints,
              'smoothness_basis_points': key.smoothnessBasisPoints,
              'spill_basis_points': key.spillBasisPoints,
            };
    }
    if (settings.updateBackgroundRemoval) {
      final removal = settings.backgroundRemoval;
      visual['background_removal'] = removal == null
          ? null
          : {
              'model_id': removal.modelId,
              'edge_shift_basis_points': removal.edgeShiftBasisPoints,
              'feather_basis_points': removal.featherBasisPoints,
            };
    }
    if (settings.updateCornerPin) {
      final pin = settings.cornerPin;
      // Refused here rather than at the engine, with the bridge's own code: a quad whose
      // corners cross has no transform, and the alternative is a project file that will not
      // load later. An adjustment layer draws no picture to warp, which is the same refusal.
      if (pin != null && !pin.isValid) {
        throw const ProjectGatewayException(
          'INVALID_CORNER_PIN',
          'the four corners must form a convex quad inside ten layer widths',
        );
      }
      if (pin != null && !pin.isIdentity && visual['adjustment'] == true) {
        throw const ProjectGatewayException(
          'INVALID_CORNER_PIN',
          'an adjustment layer has no picture to warp',
        );
      }
      visual['corner_pin'] = pin == null || pin.isIdentity
          ? null
          : {
              'top_left': {
                'x_basis_points': pin.topLeft.xBasisPoints,
                'y_basis_points': pin.topLeft.yBasisPoints,
              },
              'top_right': {
                'x_basis_points': pin.topRight.xBasisPoints,
                'y_basis_points': pin.topRight.yBasisPoints,
              },
              'bottom_right': {
                'x_basis_points': pin.bottomRight.xBasisPoints,
                'y_basis_points': pin.bottomRight.yBasisPoints,
              },
              'bottom_left': {
                'x_basis_points': pin.bottomLeft.xBasisPoints,
                'y_basis_points': pin.bottomLeft.yBasisPoints,
              },
            };
    }
    if (settings.updateCurves) {
      visual['curves'] = _curvesArguments(settings);
    }
    if (settings.updateWheels) {
      visual['wheels'] = _wheelsArguments(settings);
    }
    if (settings.updateLut) {
      final name = settings.lutName.trim();
      visual['lut'] = name.isEmpty || name == 'none'
          ? null
          : {
              'name': name,
              'amount_basis_points': settings.lutAmountBasisPoints,
            };
    }
    if (settings.updateShader) {
      final name = settings.shaderName.trim();
      visual['shader'] = name.isEmpty || name == 'none'
          ? null
          : {
              'name': name,
              'amount_basis_points': settings.shaderAmountBasisPoints,
              'parameters': settings.shaderParametersMilli,
            };
    }
    final storedEffects = stored['effects'];
    if (settings.updateEffectStack) {
      // The stack a caller states is the clip's whole order: each kind is rebuilt from the
      // same per-kind values an update would use, and a kind whose values are neutral is
      // dropped rather than stored as a no-op, exactly as `stack_from_view` does.
      final stack = <Object?>[];
      for (final kind in settings.effectStack) {
        if (stack.length >= 16) break;
        final row = _effectRow(kind, settings);
        if (row != null) stack.add(row);
      }
      visual['effects'] = stack;
    } else if (settings.modifiedEffects.isNotEmpty) {
      visual['effects'] = _effectsPatched(storedEffects, settings);
    }
    if (settings.updateEffectBypass) {
      final effects = visual['effects'];
      final carried = effects is List<Object?> ? effects.length : 0;
      if (settings.bypassedEffects >> carried != 0) {
        throw const ProjectGatewayException(
          'INVALID_EFFECT_BYPASS',
          'The effect bypass names an effect this clip does not carry.',
        );
      }
      visual['bypassed'] = settings.bypassedEffects;
    }
    if (settings.updateTransitionIn) {
      visual['transition_in'] = _transitionArguments(
        settings.transitionIn,
        settings.transitionInDuration,
        settings.transitionInEasing,
      );
    }
    if (settings.updateTransitionOut) {
      visual['transition_out'] = _transitionArguments(
        settings.transitionOut,
        settings.transitionOutDuration,
        settings.transitionOutEasing,
      );
    }
    final audio = settings.audio;
    if (audio != null) {
      final storedAudio = stored['audio'];
      visual['audio'] = {
        if (storedAudio is Map<String, Object?>) ...storedAudio,
        'gain_millidecibels': audio.gainMilliDecibels,
        'pan_basis_points': audio.panBasisPoints,
        'fade_in': _timeArguments(audio.fadeIn),
        'fade_out': _timeArguments(audio.fadeOut),
        'noise_reduction_decibels': audio.noiseReductionDecibels,
      };
    }
    return visual;
  }

  /// One effect as the engine stores it, or null when its values say "no change".
  ///
  /// The conditions and the parameter names are `effect_from_view`'s and `parameters()`'s
  /// (`crates/or_app_bridge/src/api/project.rs:3913`, `crates/or_core/src/timeline.rs:1841`):
  /// the engine reads an omitted control at its neutral value, so a row that states both
  /// halves of a kind is the same document as one that omits the neutral half, and a kind
  /// whose controls are all neutral is not stored at all — which is what makes clearing one
  /// remove it from the stack.
  Map<String, Object?>? _effectRow(
    int kind,
    ProjectTimelineVisualSettings settings,
  ) {
    Map<String, Object?> row(String name, Map<String, Object?> parameters) => {
      'kind': name,
      'parameters': parameters,
    };
    return switch (kind) {
      1 when settings.brightnessAmountMilli != 0 => row('brightness', {
        'amount_milli': settings.brightnessAmountMilli,
      }),
      2 when settings.contrastAmountMilli != 1000 => row('contrast', {
        'amount_milli': settings.contrastAmountMilli,
      }),
      3 when settings.saturationAmountMilli != 1000 => row('saturation', {
        'amount_milli': settings.saturationAmountMilli,
      }),
      4 when settings.gaussianBlurRadiusMilli != 0 => row('gaussian_blur', {
        'radius_milli': settings.gaussianBlurRadiusMilli,
      }),
      5 when settings.exposureStopsMilli != 0 => row('exposure', {
        'stops_milli': settings.exposureStopsMilli,
      }),
      6 when settings.temperatureAmountMilli != 0 => row('temperature', {
        'amount_milli': settings.temperatureAmountMilli,
      }),
      7 when settings.tintAmountMilli != 0 => row('tint', {
        'amount_milli': settings.tintAmountMilli,
      }),
      8 when settings.vibranceAmountMilli != 0 => row('vibrance', {
        'amount_milli': settings.vibranceAmountMilli,
      }),
      9 when settings.vignetteAmountMilli != 0 => row('vignette', {
        'amount_milli': settings.vignetteAmountMilli,
      }),
      10
          when settings.sharpenAmountMilli != 0 &&
              settings.sharpenRadiusMilli != 0 =>
        row('sharpen', {
          'amount_milli': settings.sharpenAmountMilli,
          'radius_milli': settings.sharpenRadiusMilli,
        }),
      11 when settings.posterizeLevels < 64 => row('posterize', {
        'levels': settings.posterizeLevels,
      }),
      12 when settings.hueRotateDegreesMilli != 0 => row('hue_rotate', {
        'degrees_milli': settings.hueRotateDegreesMilli,
      }),
      13 when settings.motionBlurDistanceMilli != 0 => row('motion_blur', {
        'distance_milli': settings.motionBlurDistanceMilli,
        'angle_milli_degrees': settings.motionBlurAngleMilliDegrees,
      }),
      14 when settings.spinBlurSweepMilliDegrees != 0 => row('spin_blur', {
        'sweep_milli_degrees': settings.spinBlurSweepMilliDegrees,
      }),
      15 when settings.zoomBlurAmountBasisPoints != 0 => row('zoom_blur', {
        'amount_basis_points': settings.zoomBlurAmountBasisPoints,
      }),
      16
          when settings.glowRadiusMilli != 0 &&
              settings.glowAmountBasisPoints != 0 =>
        row('glow', {
          'radius_milli': settings.glowRadiusMilli,
          'amount_basis_points': settings.glowAmountBasisPoints,
        }),
      17 when settings.grainAmountBasisPoints != 0 => row('grain', {
        'amount_basis_points': settings.grainAmountBasisPoints,
        'size_hundredths': settings.grainSizeHundredths,
      }),
      18
          when settings.shadowLiftBasisPoints != 0 ||
              settings.highlightRecoverBasisPoints != 0 =>
        row('shadow_highlight', {
          'lift_basis_points': settings.shadowLiftBasisPoints,
          'recover_basis_points': settings.highlightRecoverBasisPoints,
        }),
      19 when settings.clarityAmountBasisPoints != 0 => row('clarity', {
        'amount_basis_points': settings.clarityAmountBasisPoints,
        'radius_milli': settings.clarityRadiusMilli,
      }),
      20 when settings.pixelateSizeMilli > 1000 => row('pixelate', {
        'size_milli': settings.pixelateSizeMilli,
      }),
      21 when settings.glitchDistanceMilli != 0 => row('glitch', {
        'distance_milli': settings.glitchDistanceMilli,
        'band_milli': settings.glitchBandMilli,
      }),
      22 when settings.edgeDetectAmountBasisPoints != 0 => row('edge_detect', {
        'amount_basis_points': settings.edgeDetectAmountBasisPoints,
      }),
      23 when settings.sketchAmountBasisPoints != 0 => row('sketch', {
        'amount_basis_points': settings.sketchAmountBasisPoints,
      }),
      24
          when settings.vhsChromaShiftMilli != 0 ||
              settings.vhsScanlineBasisPoints != 0 =>
        row('vhs', {
          'chroma_shift_milli': settings.vhsChromaShiftMilli,
          'scanline_basis_points': settings.vhsScanlineBasisPoints,
        }),
      _ => null,
    };
  }

  /// The stack with the kinds this write names replaced, in the order it already had.
  ///
  /// `effects_from_view`'s other half (`crates/or_app_bridge/src/api/project.rs:3781`): an
  /// entry whose kind was not named keeps its stored parameters, a named one is rebuilt from
  /// the flat values (and dropped when those say neutral), and a kind that is named but not
  /// stored is appended in code order. The order is the point — it is what makes "the blur
  /// before the sharpen" a thing a caller can state.
  List<Object?> _effectsPatched(
    Object? stored,
    ProjectTimelineVisualSettings settings,
  ) {
    final existing = stored is List<Object?> ? stored : const <Object?>[];
    final modified = {
      for (final kind in settings.modifiedEffects) kind.index + 1,
    };
    final patched = <Object?>[];
    for (final row in existing) {
      final kind = row is Map<String, Object?>
          ? _effectKindCode(row['kind'])
          : 0;
      if (kind == 0 || !modified.contains(kind)) {
        patched.add(row);
        continue;
      }
      final updated = _effectRow(kind, settings);
      if (updated != null) patched.add(updated);
    }
    for (var kind = 1; kind <= 24; kind++) {
      if (!modified.contains(kind)) continue;
      final held = existing.any(
        (row) =>
            row is Map<String, Object?> && _effectKindCode(row['kind']) == kind,
      );
      if (held) continue;
      final added = _effectRow(kind, settings);
      if (added != null) patched.add(added);
    }
    return patched;
  }

  /// The engine's stable code for an effect, or `0` for a kind this build does not know.
  ///
  /// The codes are `effect_kind_code`'s (`crates/or_app_bridge/src/api/project.rs:3853`) and
  /// are never renumbered: a saved view and a stored row both carry them.
  int _effectKindCode(Object? name) => switch (name) {
    'brightness' => 1,
    'contrast' => 2,
    'saturation' => 3,
    'gaussian_blur' => 4,
    'exposure' => 5,
    'temperature' => 6,
    'tint' => 7,
    'vibrance' => 8,
    'vignette' => 9,
    'sharpen' => 10,
    'posterize' => 11,
    'hue_rotate' => 12,
    'motion_blur' => 13,
    'spin_blur' => 14,
    'zoom_blur' => 15,
    'glow' => 16,
    'grain' => 17,
    'shadow_highlight' => 18,
    'clarity' => 19,
    'pixelate' => 20,
    'glitch' => 21,
    'edge_detect' => 22,
    'sketch' => 23,
    'vhs' => 24,
    _ => 0,
  };

  /// The curve set as the engine stores it, or null when every channel is the identity.
  ///
  /// `ToneCurves` keeps one curve per channel and every one is written, so a channel whose
  /// text is empty travels as the identity line rather than as a missing key. An all-identity
  /// set is stored as absence, which is what the bridge does
  /// (`crates/or_app_bridge/src/api/project_clip_settings.rs:665`) so a project that never
  /// graded pays nothing.
  Map<String, Object?>? _curvesArguments(
    ProjectTimelineVisualSettings settings,
  ) {
    final master = _curvePoints(settings.curveMaster);
    final red = _curvePoints(settings.curveRed);
    final green = _curvePoints(settings.curveGreen);
    final blue = _curvePoints(settings.curveBlue);
    bool identity(List<Map<String, Object?>> points) =>
        points.length == 2 &&
        points.first['input'] == 0 &&
        points.first['output'] == 0 &&
        points.last['input'] == 255 &&
        points.last['output'] == 255;
    if (identity(master) &&
        identity(red) &&
        identity(green) &&
        identity(blue)) {
      return null;
    }
    return {
      'master': {'points': master},
      'red': {'points': red},
      'green': {'points': green},
      'blue': {'points': blue},
    };
  }

  /// A curve's `input:output` text as the points the engine stores.
  ///
  /// The text is the form a person types and a preset carries, and `ToneCurve::new` is the
  /// reader (`crates/or_core/src/tone_curve.rs:100`): points are sorted by input, need two to
  /// sixteen of them, and no two may share an input level. Those are refused here rather than
  /// left to the engine, because a curve that stores but cannot load is a project that will
  /// not open.
  List<Map<String, Object?>> _curvePoints(String text) {
    const identity = <(int, int)>[(0, 0), (255, 255)];
    final trimmed = text.trim();
    if (trimmed.isEmpty) {
      return [
        for (final point in identity) {'input': point.$1, 'output': point.$2},
      ];
    }
    final points = <(int, int)>[];
    for (final pair in trimmed.split(',')) {
      final value = pair.trim();
      if (value.isEmpty) continue;
      final halves = value.split(':');
      final input = halves.length == 2 ? int.tryParse(halves[0].trim()) : null;
      final output = halves.length == 2 ? int.tryParse(halves[1].trim()) : null;
      if (input == null ||
          output == null ||
          input < 0 ||
          input > 255 ||
          output < 0 ||
          output > 255) {
        throw ProjectGatewayException(
          'INVALID_CURVE',
          'a curve needs input:output pairs, like 0:0,128:150,255:255, not $value',
        );
      }
      points.add((input, output));
    }
    if (points.length < 2 || points.length > 16) {
      throw const ProjectGatewayException(
        'INVALID_CURVE',
        'A curve needs between 2 and 16 points.',
      );
    }
    points.sort((left, right) => left.$1.compareTo(right.$1));
    for (var index = 1; index < points.length; index++) {
      if (points[index].$1 == points[index - 1].$1) {
        throw const ProjectGatewayException(
          'INVALID_CURVE',
          'Two curve points cannot share the same input level.',
        );
      }
    }
    return [
      for (final point in points) {'input': point.$1, 'output': point.$2},
    ];
  }

  /// The three wheels as the engine stores them, or null when every wheel is neutral.
  ///
  /// Nine plain numbers on the panel, three nested wheels on the wire
  /// (`crates/or_core/src/colour_wheels.rs:129`), and a neutral set stored as absence so a
  /// project that never opened the grading panel carries nothing.
  Map<String, Object?>? _wheelsArguments(
    ProjectTimelineVisualSettings settings,
  ) {
    final neutral =
        settings.wheelShadowsBlueAmber == 0 &&
        settings.wheelShadowsGreenMagenta == 0 &&
        settings.wheelShadowsLumaCodes == 0 &&
        settings.wheelMidtonesBlueAmber == 0 &&
        settings.wheelMidtonesGreenMagenta == 0 &&
        settings.wheelMidtonesLumaCodes == 0 &&
        settings.wheelHighlightsBlueAmber == 0 &&
        settings.wheelHighlightsGreenMagenta == 0 &&
        settings.wheelHighlightsLumaCodes == 0;
    if (neutral) return null;
    return {
      'shadows': {
        'blue_amber': settings.wheelShadowsBlueAmber,
        'green_magenta': settings.wheelShadowsGreenMagenta,
        'luma_codes': settings.wheelShadowsLumaCodes,
      },
      'midtones': {
        'blue_amber': settings.wheelMidtonesBlueAmber,
        'green_magenta': settings.wheelMidtonesGreenMagenta,
        'luma_codes': settings.wheelMidtonesLumaCodes,
      },
      'highlights': {
        'blue_amber': settings.wheelHighlightsBlueAmber,
        'green_magenta': settings.wheelHighlightsGreenMagenta,
        'luma_codes': settings.wheelHighlightsLumaCodes,
      },
    };
  }

  /// A transition as the engine stores it, or null when the clip has none.
  ///
  /// `kind` is the engine's own word ([ProjectTimelineTransition.wireName]); `duration` is the
  /// reference's length, and the model's null means the zero time the bridge sends when it has
  /// none — a stated kind needs a positive length, because a join with no length cannot be
  /// drawn. The easing's four words are the engine's (`linear`, `ease_in`, `ease_out`,
  /// `ease_in_out`), and `steady` is `linear`.
  Map<String, Object?>? _transitionArguments(
    ProjectTimelineTransition kind,
    ProjectRationalTime? duration,
    ProjectTimelineTransitionEasing easing,
  ) {
    if (kind == ProjectTimelineTransition.none) return null;
    return {
      'kind': kind.wireName,
      'duration': _timeArguments(
        duration ?? ProjectRationalTime(BigInt.zero, 1),
      ),
      'easing': switch (easing) {
        ProjectTimelineTransitionEasing.accelerating => 'ease_in',
        ProjectTimelineTransitionEasing.settling => 'ease_out',
        ProjectTimelineTransitionEasing.deliberate => 'ease_in_out',
        ProjectTimelineTransitionEasing.steady => 'linear',
      },
    };
  }

  ProjectTimelineTransition _transitionFrom(Object? value) =>
      ProjectTimelineTransition.values.firstWhere(
        (transition) => transition.wireName == value,
        orElse: () => ProjectTimelineTransition.none,
      );

  ProjectTimelineTransitionEasing _transitionEasingFrom(Object? value) =>
      switch (value) {
        'ease_in' => ProjectTimelineTransitionEasing.accelerating,
        'ease_out' => ProjectTimelineTransitionEasing.settling,
        'ease_in_out' => ProjectTimelineTransitionEasing.deliberate,
        _ => ProjectTimelineTransitionEasing.steady,
      };

  /// The blend mode a stored document names, or normal when it names none.
  ProjectTimelineBlend _blendFrom(Object? value) =>
      ProjectTimelineBlend.values.firstWhere(
        (blend) => blend.wireName == value,
        orElse: () => ProjectTimelineBlend.normal,
      );

  /// The mask shape a stored document names, or a rectangle for an unknown word.
  ProjectMaskShape _maskShapeFrom(Object? value) =>
      ProjectMaskShape.values.firstWhere(
        (shape) => shape.wireName == value,
        orElse: () => ProjectMaskShape.rectangle,
      );

  ProjectCorner _cornerFrom(Object? value) {
    if (value is! Map<String, Object?>) return const ProjectCorner();
    return ProjectCorner(
      xBasisPoints: _integer(value, 'x_basis_points', fallback: 0),
      yBasisPoints: _integer(value, 'y_basis_points', fallback: 0),
    );
  }

  /// The eleven channels, decoded.
  ProjectClipAnimation _animationFrom(Object? value) {
    List<ProjectKeyframe> channel(String name) {
      if (value is! Map<String, Object?>) return const [];
      final entry = value[name];
      if (entry is! Map<String, Object?>) return const [];
      final keyframes = entry['keyframes'];
      if (keyframes is! List<Object?>) return const [];
      return [
        for (final keyframe in keyframes)
          if (keyframe is Map<String, Object?>)
            ProjectKeyframe(
              at: _rational(keyframe['at']),
              value: _integer(keyframe, 'value', fallback: 0),
              easing: _easingFrom(keyframe['easing']),
            ),
      ];
    }

    return ProjectClipAnimation(
      opacityBasisPoints: channel('opacity_basis_points'),
      xMilliCanvas: channel('x_milli_canvas'),
      yMilliCanvas: channel('y_milli_canvas'),
      scaleXMilli: channel('scale_x_milli'),
      scaleYMilli: channel('scale_y_milli'),
      rotationMilliDegrees: channel('rotation_milli_degrees'),
      maskCentreXBasisPoints: channel('mask_centre_x_basis_points'),
      maskCentreYBasisPoints: channel('mask_centre_y_basis_points'),
      maskWidthBasisPoints: channel('mask_width_basis_points'),
      maskHeightBasisPoints: channel('mask_height_basis_points'),
      maskRotationMilliDegrees: channel('mask_rotation_milli_degrees'),
    );
  }

  /// An easing as the engine spells it — the same six words the CLI takes.
  ProjectKeyframeEasing _easingFrom(Object? value) => switch (value) {
    'ease_in' => ProjectKeyframeEasing.easeIn,
    'ease_out' => ProjectKeyframeEasing.easeOut,
    'ease_in_out' => ProjectKeyframeEasing.easeInOut,
    'ease_out_back' => ProjectKeyframeEasing.easeOutBack,
    'ease_out_bounce' => ProjectKeyframeEasing.easeOutBounce,
    'constant' => ProjectKeyframeEasing.constant,
    _ => ProjectKeyframeEasing.linear,
  };

  /// The animation as the settings document stores it.
  ///
  /// Every channel is written even when empty, because the engine writes all eleven
  /// (measured: a clip with one opacity keyframe carried eleven channel objects, ten of them
  /// empty) and a reader that had to special-case a missing channel would be reading a shape
  /// the engine never produces.
  Map<String, Object?> _animationArguments(ProjectClipAnimation animation) {
    Map<String, Object?> channel(List<ProjectKeyframe> keyframes) => {
      'keyframes': [
        for (final keyframe in keyframes)
          {
            'at': _timeArguments(keyframe.at),
            'value': keyframe.value,
            'easing': keyframe.easing.wireName,
          },
      ],
    };

    return {
      'opacity_basis_points': channel(animation.opacityBasisPoints),
      'x_milli_canvas': channel(animation.xMilliCanvas),
      'y_milli_canvas': channel(animation.yMilliCanvas),
      'scale_x_milli': channel(animation.scaleXMilli),
      'scale_y_milli': channel(animation.scaleYMilli),
      'rotation_milli_degrees': channel(animation.rotationMilliDegrees),
      'mask_centre_x_basis_points': channel(animation.maskCentreXBasisPoints),
      'mask_centre_y_basis_points': channel(animation.maskCentreYBasisPoints),
      'mask_width_basis_points': channel(animation.maskWidthBasisPoints),
      'mask_height_basis_points': channel(animation.maskHeightBasisPoints),
      'mask_rotation_milli_degrees': channel(
        animation.maskRotationMilliDegrees,
      ),
    };
  }

  /// One held sequence's whole timeline, as the panel draws it.
  ///
  /// One query answers the sequence — its rate, canvas, shutter, markers, tracks and their
  /// clips — because a nested programme arrives in ONE answer (`SequenceTimelineView`,
  /// `crates/or_core/src/application/types.rs:2796`) and has no second query. Two things the
  /// answer does not carry are joined here, exactly as the bridge joins them host-side
  /// (`crates/or_app_bridge/src/api/project.rs:1574`): a media clip's NAME, taken from the
  /// media page's own URI with the app's `mediaDisplayName`, and whether that media has sound,
  /// from its streams. A compound clip's sequence NAME comes from the sequence list, and that
  /// read only happens when some clip actually draws a sequence.
  @override
  Future<ProjectSequenceTimeline> sequenceTimeline(
    ProjectSessionHandle session,
    String sequenceId,
  ) async {
    await ensureAttached();
    final result = await query('project.sequence.timeline', {
      'sequence_id': sequenceId,
    });
    _takeRevision(result);
    final timeline = result['sequence_timeline'];
    if (timeline is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_UNREADABLE',
        'the host did not describe that sequence',
      );
    }
    final rawTracks = timeline['tracks'];
    if (rawTracks is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_UNREADABLE',
        'the host described a sequence with no track list',
      );
    }
    final media = await _mediaFacts();
    final drawings = <String>{};
    for (final track in rawTracks) {
      if (track is! Map<String, Object?>) continue;
      final clips = track['clips'];
      if (clips is! List<Object?>) continue;
      for (final clip in clips) {
        if (clip is Map<String, Object?>) {
          final content = clip['content'];
          if (content is Map<String, Object?> &&
              content['type'] == 'compound' &&
              content['sequence'] is String) {
            drawings.add(content['sequence']! as String);
          }
        }
      }
    }
    final sequenceNames = drawings.isEmpty
        ? const <String, String>{}
        : await _sequenceNames();
    final markers = timeline['markers'];
    return ProjectSequenceTimeline(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: revision,
      sequenceId: _string(timeline, 'sequence_id', fallback: sequenceId),
      name: _string(timeline, 'name'),
      tracks: [
        for (final track in rawTracks)
          if (track is Map<String, Object?>)
            ProjectSequenceTrack(
              trackId: _string(track, 'track_id'),
              kind: _trackKind(_string(track, 'kind')),
              state: _trackState(track['state']),
              clips: [
                for (final clip
                    in track['clips'] is List<Object?>
                        ? track['clips']! as List<Object?>
                        : const <Object?>[])
                  if (clip is Map<String, Object?>)
                    _sequenceClip(clip, media, sequenceNames),
              ],
            ),
      ],
      markers: [
        for (final marker
            in markers is List<Object?> ? markers : const <Object?>[])
          if (marker is Map<String, Object?>)
            ProjectTimelineMarker(
              markerId: _string(marker, 'marker_id'),
              timelineTime: _rational(marker['timeline_time']),
              label: _string(marker, 'label'),
            ),
      ],
      sequenceFrameRate: _rateOrNull(timeline['sequence_frame_rate']),
      sequenceCanvas: _canvasOrNull(timeline['sequence_canvas']),
      shutterBasisPoints: _shutterBasisPoints(timeline['shutter']),
    );
  }

  /// One clip of a sequence, decoded from the shapes `TimelineClipState` writes.
  ///
  /// A field the engine omits IS the default (`crates/or_core/src/timeline.rs:516`), so an
  /// absent `playback_rate`, `reversed` or `frozen` is read as exactly that rather than as
  /// "unknown" — and a value the page cannot prove is left at the model's own default instead
  /// of being invented.
  ProjectTimelineClip _sequenceClip(
    Map<String, Object?> value,
    Map<String, ({String name, bool hasAudio})> media,
    Map<String, String> sequenceNames,
  ) {
    final content = value['content'];
    final contentMap = content is Map<String, Object?>
        ? content
        : const <String, Object?>{};
    final tag = contentMap['type'] is String
        ? contentMap['type']! as String
        : 'media';
    final mediaId = contentMap['media_id'] is String
        ? contentMap['media_id']! as String
        : null;
    final facts = mediaId == null ? null : media[mediaId];
    final drawn = contentMap['sequence'] is String
        ? contentMap['sequence']! as String
        : null;
    return ProjectTimelineClip(
      clipId: _string(value, 'clip_id'),
      contentKind: _contentKind(tag),
      playbackRate:
          _rateOrNull(contentMap['playback_rate']) ??
          const ProjectRationalRate(1, 1),
      reversed: contentMap['reversed'] == true,
      frozen: contentMap['frozen'] == true,
      hasAudio: facts?.hasAudio ?? false,
      mediaId: mediaId,
      mediaName: facts?.name,
      text: contentMap['text'] is String ? contentMap['text']! as String : null,
      formatting: contentMap['formatting'] is Map<String, Object?>
          ? _formattingFrom(
              contentMap['formatting']! as Map<String, Object?>,
              caption: tag == 'caption',
            )
          : null,
      timelineStart: _rational(value['timeline_start']),
      timelineDuration: _rational(value['timeline_duration']),
      sourceStart: contentMap['source_range'] is Map<String, Object?>
          ? _rationalOrNull(
              (contentMap['source_range']! as Map<String, Object?>)['start'],
            )
          : null,
      animated: _isAnimated(value['settings']),
      link: value['link'] is String ? value['link']! as String : null,
      sequenceId: drawn,
      sequenceName: drawn == null ? null : sequenceNames[drawn],
    );
  }

  /// Whether any channel of this clip's animation holds a keyframe.
  ///
  /// Read off the stored settings rather than off a flag, because the flag does not exist: a
  /// clip is animated exactly when some channel has keyframes, and the engine writes every
  /// channel with an empty list when it has none (measured 2026-12-10).
  bool _isAnimated(Object? settings) {
    if (settings is! Map<String, Object?>) return false;
    final value = settings['value'];
    if (value is! Map<String, Object?>) return false;
    final animation = value['animation'];
    if (animation is! Map<String, Object?>) return false;
    for (final channel in animation.values) {
      if (channel is Map<String, Object?> &&
          channel['keyframes'] is List<Object?> &&
          (channel['keyframes']! as List<Object?>).isNotEmpty) {
        return true;
      }
    }
    return false;
  }

  /// A formatting as the answer writes it, with the engine's own defaults for absent keys
  /// (`TextFormatting::DEFAULT`, `crates/or_core/src/timeline.rs:825`), except the anchor:
  /// a caption starts at the bottom (`CAPTION_DEFAULT`, `:842`).
  ProjectTextFormatting _formattingFrom(
    Map<String, Object?> value, {
    required bool caption,
  }) {
    final colour = value['color'];
    final background = value['background'];
    return ProjectTextFormatting(
      font: switch (value['font']) {
        'be_vietnam_pro' => ProjectFontIdentity.beVietnamPro,
        _ => ProjectFontIdentity.bundledInter,
      },
      sizeMilliPoints: _integer(value, 'size_milli_points', fallback: 48000),
      weight: switch (value['weight']) {
        'medium' => ProjectTextWeight.medium,
        'semibold' => ProjectTextWeight.semibold,
        'bold' => ProjectTextWeight.bold,
        _ => ProjectTextWeight.regular,
      },
      alignment: switch (value['alignment']) {
        'start' => ProjectTextAlignment.start,
        'end' => ProjectTextAlignment.end,
        _ => ProjectTextAlignment.center,
      },
      color: colour is Map<String, Object?>
          ? _colourFrom(colour)
          : const ProjectTextColor(red: 255, green: 255, blue: 255, alpha: 255),
      anchor: switch (value['anchor']) {
        'top' => ProjectTextVerticalAnchor.top,
        'bottom' => ProjectTextVerticalAnchor.bottom,
        'center' => ProjectTextVerticalAnchor.center,
        _ =>
          caption
              ? ProjectTextVerticalAnchor.bottom
              : ProjectTextVerticalAnchor.center,
      },
      offsetXBasisPoints: _integer(value, 'offset_x_basis_points', fallback: 0),
      offsetYBasisPoints: _integer(value, 'offset_y_basis_points', fallback: 0),
      background:
          background is Map<String, Object?> &&
              background['color'] is Map<String, Object?>
          ? ProjectTextBackground(
              color: _colourFrom(background['color']! as Map<String, Object?>),
              paddingMilliPoints: _integer(
                background,
                'padding_milli_points',
                fallback: 8000,
              ),
            )
          : null,
      opacityBasisPoints: _integer(
        value,
        'opacity_basis_points',
        fallback: 10000,
      ),
      lineHeightPermille: _integer(
        value,
        'line_height_permille',
        fallback: 1320,
      ),
      letterSpacingMilliPoints: _integer(
        value,
        'letter_spacing_milli_points',
        fallback: 0,
      ),
    );
  }

  ProjectTextColor _colourFrom(Map<String, Object?> value) => ProjectTextColor(
    red: _integer(value, 'red', fallback: 255),
    green: _integer(value, 'green', fallback: 255),
    blue: _integer(value, 'blue', fallback: 255),
    alpha: _integer(value, 'alpha', fallback: 255),
  );

  ProjectSequenceCanvas? _canvasOrNull(Object? value) {
    if (value is! Map<String, Object?>) return null;
    final width = value['width'];
    final height = value['height'];
    if (width is int && height is int) {
      return ProjectSequenceCanvas(width, height);
    }
    return null;
  }

  int _shutterBasisPoints(Object? value) {
    if (value is Map<String, Object?>) {
      return _integer(value, 'fraction_basis_points', fallback: 0);
    }
    return 0;
  }

  /// Each media file's display name and whether it carries sound.
  ///
  /// The name is the last segment of the source URI, which is the same derivation the media
  /// panel already draws with (`mediaDisplayName`, `apps/or_app/lib/screens/editor_media_preview.dart:129`)
  /// and the same one the bridge applies host-side. Sound is read off the streams' kinds,
  /// because the page cannot probe the file itself.
  Future<Map<String, ({String name, bool hasAudio})>> _mediaFacts() async {
    if (_mediaFactsCacheRevision == revision && _mediaFactsCache != null) {
      return _mediaFactsCache!;
    }
    final facts = <String, ({String name, bool hasAudio})>{};
    var offset = 0;
    while (true) {
      final result = await query('media.list', {
        'offset': offset,
        'limit': _hostPageLimit,
      });
      final page = result['media_page'];
      if (page is! Map<String, Object?>) return facts;
      facts.addAll(_mediaFactsFromItems(page['items']));
      final next = page['next_offset'];
      if (next is! int || next <= offset) break;
      offset = next;
    }
    _mediaFactsCacheRevision = revision;
    _mediaFactsCache = facts;
    return facts;
  }

  /// The project's sequence names, keyed by id.
  Future<Map<String, String>> _sequenceNames() async {
    if (_sequenceNamesCacheRevision == revision &&
        _sequenceNamesCache != null) {
      return _sequenceNamesCache!;
    }
    final result = await query('project.sequences');
    final names = _sequenceNamesFromList(result['project_sequences']);
    _sequenceNamesCacheRevision = revision;
    _sequenceNamesCache = names;
    return names;
  }

  /// Changes the words of a text clip INSIDE a held sequence.
  ///
  /// The clip is read out of the sequence's own answer (`project.sequence.timeline`, schema 1),
  /// not out of the root timeline: a sequence's clips are a different list, and a page that
  /// looked them up on the root would write a clip it never read. Only the words and the
  /// formatting are replaced; the stored `settings` travel back as they arrived.
  @override
  Future<ProjectActionResult> updateSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async {
    final entry = await _sequenceClipEntry(sequenceId, clipId);
    final stored = entry['content'];
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    if (stored is! Map<String, Object?> ||
        settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a sequence clip this page cannot restate',
      );
    }
    final kind = switch (content.kind) {
      ProjectTimelineClipContentKind.text => 'text',
      ProjectTimelineClipContentKind.caption => 'caption',
      _ => throw ProjectGatewayException(
        'WEB_TEXT_KIND_INVALID',
        'only a text or a caption clip carries words, and this one is '
            '${content.kind.name}',
      ),
    };
    if (stored['type'] != kind) {
      throw ProjectGatewayException(
        'WEB_TEXT_KIND_MISMATCH',
        'the host holds this sequence clip as ${stored['type']}, so this page cannot '
            'write it as $kind',
      );
    }
    return _sequenceCommand(session, sequenceId, 'timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': _timeArguments(timelineDuration),
      'content': _contentArguments({
        ...stored,
        'text': content.text,
        'formatting': _formattingArguments(content.formatting),
      }),
      'settings': _settingsArguments(settingsWire, valueWire),
    });
  }

  /// One clip's own entry inside a held sequence, as `project.sequence.timeline` writes it.
  ///
  /// The sequence's answer carries its tracks and their clips in one document, so this walks
  /// it rather than paging: a sequence is one read by construction.
  Future<Map<String, Object?>> _sequenceClipEntry(
    String sequenceId,
    String clipId,
  ) async {
    final result = await query('project.sequence.timeline', {
      'sequence_id': sequenceId,
    });
    _takeRevision(result);
    final timeline = result['sequence_timeline'];
    if (timeline is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_UNREADABLE',
        'the host did not describe that sequence',
      );
    }
    final tracks = timeline['tracks'];
    if (tracks is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_UNREADABLE',
        'the host described a sequence with no track list',
      );
    }
    for (final track in tracks) {
      if (track is! Map<String, Object?>) continue;
      final clips = track['clips'];
      if (clips is! List<Object?>) continue;
      for (final clip in clips) {
        if (clip is Map<String, Object?> && clip['clip_id'] == clipId) {
          return clip;
        }
      }
    }
    throw ProjectGatewayException(
      'TIMELINE_CLIP_NOT_FOUND',
      'the sequence $sequenceId holds no clip $clipId',
    );
  }

  /// Writes one track's state inside a held sequence.
  ///
  /// `TrackState` replaces itself whole, so the write starts from the state the sequence
  /// reports — read out of `project.sequence.timeline`, because `listTimelineTracks` answers
  /// the ROOT timeline and a sequence track is not in it.
  @override
  Future<ProjectActionResult> setSequenceTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectTimelineTrackState state,
  }) async {
    final now = await _sequenceTrackState(sequenceId, trackId);
    return _sequenceCommand(session, sequenceId, 'timeline.track.set_state', {
      'track_id': trackId,
      'state': _wholeTrackState(state, now),
    });
  }

  Future<ProjectTimelineTrackState> _sequenceTrackState(
    String sequenceId,
    String trackId,
  ) async {
    final result = await query('project.sequence.timeline', {
      'sequence_id': sequenceId,
    });
    _takeRevision(result);
    final timeline = result['sequence_timeline'];
    if (timeline is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_UNREADABLE',
        'the host did not describe that sequence',
      );
    }
    final tracks = timeline['tracks'];
    if (tracks is List<Object?>) {
      for (final track in tracks) {
        if (track is Map<String, Object?> && track['track_id'] == trackId) {
          return _trackState(track['state']);
        }
      }
    }
    throw ProjectGatewayException(
      'TIMELINE_TRACK_NOT_FOUND',
      'the sequence $sequenceId holds no track $trackId',
    );
  }

  /// A formatting as the engine's `TextFormatting` reads it.
  ///
  /// Every field travels: the struct replaces itself rather than merging
  /// (`crates/or_core/src/timeline.rs:788`), so a field left out is a field reset.
  Map<String, Object?> _formattingArguments(
    ProjectTextFormatting formatting,
  ) => {
    'font': switch (formatting.font) {
      ProjectFontIdentity.bundledInter => 'bundled_inter',
      ProjectFontIdentity.beVietnamPro => 'be_vietnam_pro',
    },
    'size_milli_points': formatting.sizeMilliPoints,
    'weight': switch (formatting.weight) {
      ProjectTextWeight.regular => 'regular',
      ProjectTextWeight.medium => 'medium',
      ProjectTextWeight.semibold => 'semibold',
      ProjectTextWeight.bold => 'bold',
    },
    'alignment': switch (formatting.alignment) {
      ProjectTextAlignment.start => 'start',
      ProjectTextAlignment.center => 'center',
      ProjectTextAlignment.end => 'end',
    },
    'color': _colourArguments(formatting.color),
    'anchor': switch (formatting.anchor) {
      ProjectTextVerticalAnchor.top => 'top',
      ProjectTextVerticalAnchor.center => 'center',
      ProjectTextVerticalAnchor.bottom => 'bottom',
    },
    'offset_x_basis_points': formatting.offsetXBasisPoints,
    'offset_y_basis_points': formatting.offsetYBasisPoints,
    'background': formatting.background == null
        ? null
        : {
            'color': _colourArguments(formatting.background!.color),
            'padding_milli_points': formatting.background!.paddingMilliPoints,
          },
    'opacity_basis_points': formatting.opacityBasisPoints,
    'line_height_permille': formatting.lineHeightPermille,
    'letter_spacing_milli_points': formatting.letterSpacingMilliPoints,
  };

  Map<String, Object?> _colourArguments(ProjectTextColor colour) => {
    'red': colour.red,
    'green': colour.green,
    'blue': colour.blue,
    'alpha': colour.alpha,
  };

  /// Restates one clip with one flag inside its `content` changed.
  ///
  /// Both switches this serves belong to a media clip, and both are OMITTED from the
  /// answer when they are false — so the patch writes the key rather than clearing it,
  /// because `{"frozen": false}` and an absent `frozen` mean the same thing to the
  /// engine and a reader of the answer sees one shape either way.
  Future<ProjectActionResult> _setContentFlag(
    ProjectSessionHandle session, {
    required String trackId,
    required String clipId,
    required String key,
    required bool value,
  }) async {
    final entry = await _clipEntry(trackId, clipId);
    final content = entry['content'];
    final settingsWire = entry['settings'];
    final valueWire = settingsWire is Map<String, Object?>
        ? settingsWire['value']
        : null;
    if (content is! Map<String, Object?> ||
        settingsWire is! Map<String, Object?> ||
        valueWire is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip this page cannot restate',
      );
    }
    if (content['type'] != 'media') {
      throw ProjectGatewayException(
        'WEB_CLIP_FLAG_NEEDS_MEDIA',
        'a $key switch belongs to a media clip, and this one holds '
            '${content['type']}',
      );
    }
    final duration = entry['timeline_duration'];
    if (duration is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIP_UNREADABLE',
        'the host described a clip with no length, so this page cannot restate it',
      );
    }
    return _actionFromCommand('timeline.clip.update', {
      'clip_id': clipId,
      'timeline_duration': duration,
      'content': _contentArguments({...content, key: value}),
      'settings': _settingsArguments(settingsWire, valueWire),
    }, session);
  }

  /// Writes one track's state, starting from the state the project holds.
  ///
  /// `TrackState` is `deny_unknown_fields` and replaces the WHOLE state, so a command
  /// that writes one field must first read the rest — the same rule the CLI and the
  /// window's own path follow, and the reason a fader move must not erase a grade. The
  /// read is a query against the host rather than the page's last model: the model is
  /// what the page drew, and the merge has to start from what the project stores.
  ///
  /// The flags are honoured as the host honours them: an untouched stack, bus, share or
  /// tap keeps the value the project has, and the share is DERIVED from the routing the
  /// write produced — a track that left a bus cannot keep a share it can no longer
  /// express, and a track that joined one without naming a share is all the way in.
  @override
  Future<ProjectActionResult> setTimelineTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectTimelineTrackState state,
  }) async {
    final tracks = await listTimelineTracks(session);
    ProjectTimelineTrackState? now;
    for (final track in tracks.items) {
      if (track.trackId == trackId) now = track.state;
    }
    if (now == null) {
      throw ProjectGatewayException(
        'TIMELINE_TRACK_NOT_FOUND',
        'the host does not have a track $trackId to write',
      );
    }
    return _actionFromCommand('timeline.track.set_state', {
      'track_id': trackId,
      'state': _wholeTrackState(state, now),
    }, session);
  }

  /// One track's state as the engine's `TrackState` reads it.
  ///
  /// Every field is sent because the struct refuses unknown keys and replaces itself
  /// whole; the flags decide WHICH value each field carries, not whether it is sent.
  Map<String, Object?> _wholeTrackState(
    ProjectTimelineTrackState state,
    ProjectTimelineTrackState now,
  ) {
    final stack = state.updateEffects ? state.effects : now.effects;
    final effects = <Map<String, Object?>>[];
    var bypassed = 0;
    for (final (index, effect) in stack.indexed) {
      final parameters = effect.parameters;
      if (parameters == null) {
        // Refusing is the honest answer: the page can restate a grade it read, and
        // the parameter names belong to the engine, so inventing one here would be a
        // second copy of that table — wrong the first time an effect gains a field.
        throw ProjectGatewayException(
          'WEB_EFFECT_NOT_RESTATED',
          'the page can restate a grade it read from the host, but not invent one: '
              '"${effect.id}" arrived without the parameters the engine stores',
        );
      }
      effects.add({'kind': effect.id, 'parameters': parameters});
      if (effect.bypassed) bypassed |= 1 << index;
    }
    final bus = state.updateBus ? state.bus : now.bus;
    final send = switch ((bus, state.updateSend)) {
      (null, _) => 0,
      (_, true) => state.sendBasisPoints,
      (_, false) when now.bus == bus => now.sendBasisPoints,
      _ => 10000,
    };
    final preFader =
        bus != null &&
        (state.updateSendPreFader
            ? state.sendIsPreFader
            : now.bus == bus && now.sendIsPreFader);
    return {
      'locked': state.locked,
      'visible': state.visible,
      'muted': state.muted,
      'solo': state.solo,
      'gain_millidecibels': state.gainMillidecibels,
      'pan_basis_points': state.panBasisPoints,
      'effects': effects,
      'bypassed': bypassed,
      'bus': bus,
      'send_basis_points': send,
      'send_is_pre_fader': preFader,
    };
  }

  /// Adds an empty track of one kind to the end of the timeline.
  ///
  /// The id comes from the page (`TrackId` is not generated by the engine for this
  /// command) and every other track command takes the id it was given, so it has to be a
  /// version 4 UUID the core will validate. Schema 2 is what the window sends: schema 1
  /// versions of this command predate the track state that arrived with it.
  @override
  Future<ProjectActionResult> addTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectTimelineTrackKind kind,
  ) => _actionFromCommand(
    'timeline.track.add',
    {'track_id': uuidV4(), 'kind': kind.name},
    session,
    schemaVersion: 2,
  );

  /// Removes a track and everything on it, as one undo step.
  @override
  Future<ProjectActionResult> removeTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String trackId,
  ) => _actionFromCommand('timeline.track.remove', {
    'track_id': trackId,
  }, session);

  /// Moves a whole track, contents and all, to a new position.
  ///
  /// A track's place is its index; the ids and the clips are untouched, which is what
  /// makes this a reorder rather than a move of everything on it.
  @override
  Future<ProjectActionResult> moveTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required int toIndex,
  }) => _actionFromCommand('timeline.track.move', {
    'track_id': trackId,
    'to_index': toIndex,
  }, session);

  /// Sets the sequence's frame rate, or clears it back to the project's own.
  ///
  /// The key is always sent: `TimelineSequenceSetFrameRateArguments` reads the OUTER
  /// option as "was the key here at all" and the inner one as "clear it", so omitting it
  /// is a different command from sending null. A sequence rate of null is a real answer
  /// — it means this sequence follows the project — and a page that dropped the key when
  /// the control was cleared could never get back to that.
  @override
  Future<ProjectActionResult> setTimelineSequenceFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectRationalRate? sequenceFrameRate,
  ) => _actionFromCommand('timeline.sequence.set_frame_rate', {
    'sequence_frame_rate': sequenceFrameRate == null
        ? null
        : {
            'numerator': sequenceFrameRate.numerator,
            'denominator': sequenceFrameRate.denominator,
          },
  }, session);

  /// Sets the sequence's canvas, or clears it back to the project's own.
  ///
  /// Same outer-option shape as the frame rate: the key is always sent, and null means
  /// "this sequence follows the project", which is not the same command as silence.
  @override
  Future<ProjectActionResult> setTimelineSequenceCanvas(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectSequenceCanvas? canvas,
  ) => _actionFromCommand('timeline.sequence.set_canvas', {
    'sequence_canvas': canvas == null
        ? null
        : {'width': canvas.width, 'height': canvas.height},
  }, session);

  /// Sets how long each output frame's shutter stays open, in ten-thousandths.
  ///
  /// Zero closes the shutter and 5000 is the 180-degree one a camera person names, so
  /// there is no "unset" here to confuse with zero.
  @override
  Future<ProjectActionResult> setTimelineSequenceShutter(
    ProjectSessionHandle session,
    ProjectReadModel current,
    int fractionBasisPoints,
  ) => _actionFromCommand('timeline.sequence.set_shutter', {
    'fraction_basis_points': fractionBasisPoints,
  }, session);

  /// Writes both master controls at once, because they are one stage.
  ///
  /// The ceiling is always sent: `None` means "no limiter", which is a different mix
  /// from a ceiling of zero, and a page that omitted it would be asking for the other
  /// one.
  @override
  Future<ProjectActionResult> setTimelineMaster(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int gainMillidecibels,
    required int? ceilingMillidecibels,
  }) => _actionFromCommand('timeline.master.set', {
    'master': {
      'gain_millidecibels': gainMillidecibels,
      'ceiling_millidecibels': ceilingMillidecibels,
    },
  }, session);

  /// Moves a marker to a new time, keeping its id and its label.
  ///
  /// A marker's time is its whole identity on the timeline, so this is the one marker
  /// verb that cannot be a rename in disguise: the label stays put, the clip it names
  /// does not, and `timeline.marker.move` takes `{marker_id, timeline_time}`.
  @override
  Future<ProjectActionResult> moveTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) => _actionFromCommand('timeline.marker.move', {
    'marker_id': markerId,
    'timeline_time': _timeArguments(timelineTime),
  }, session);

  /// Puts clips in one group, so moving either moves both in one undo step.
  ///
  /// The page never names the group: `TimelineClipsLinkArguments` has `link` as an
  /// optional field, and the core mints a `LinkId` when the request does not carry one.
  /// Minting it here would mean the page inventing an id the project then has to
  /// validate, and a refused id would leave a link half-made.
  @override
  Future<ProjectActionResult> linkTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required List<String> clipIds,
    bool unlink = false,
  }) => _actionFromCommand('timeline.clips.link', {
    'clip_ids': clipIds,
    'unlink': unlink,
  }, session);

  /// The named channels this project mixes through, as the project holds them.
  ///
  /// There is no bus query of its own: the buses travel inside the sequence settings
  /// (`timeline_sequence_settings.buses`, `crates/or_core/src/application/types.rs:2857`),
  /// which is the read a renderer makes too. The maps are returned RAW rather than decoded:
  /// `timeline.buses.set` replaces the whole set, so a bus carrying a stage this page has no
  /// control for still round-trips instead of being dropped by a decoder that did not know
  /// about it.
  Future<List<Map<String, Object?>>> _busesNow() async {
    final result = await query('timeline.sequence.settings');
    final settings = result['timeline_sequence_settings'];
    if (settings is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SEQUENCE_SETTINGS_UNREADABLE',
        'the host did not describe the sequence',
      );
    }
    _takeRevision(result);
    final buses = settings['buses'];
    if (buses is! List<Object?>) return const [];
    return [
      for (final bus in buses)
        if (bus is Map<String, Object?>) {...bus},
    ];
  }

  /// Writes the whole bus set, answering the way the window's bus verbs answer.
  ///
  /// `timeline.buses.set` replaces every bus (`CommandEnvelope::set_timeline_buses`,
  /// `crates/or_core/src/application/types.rs:1024`), so the caller hands the complete list
  /// it read and patched. A refusal comes back as a result rather than an exception because
  /// the panel that asked is drawing a row it has to keep when the write did not land.
  Future<ProjectBusResult> _busWrite(
    ProjectSessionHandle session,
    List<Map<String, Object?>> buses,
    String busId,
  ) async {
    try {
      await _actionFromCommand('timeline.buses.set', {'buses': buses}, session);
    } on ProjectGatewayException catch (error) {
      return ProjectBusResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
    return ProjectBusResult(succeeded: true, busId: busId);
  }

  /// Appends a named bus with a room, or reports why it could not.
  ///
  /// The whole set is written, so this reads what the project holds first and pushes onto
  /// it: a command that named only the new bus would erase every group beside it. The name
  /// rules are the bridge's (`usable_bus_name`, `crates/or_app_bridge/src/api/timeline.rs:1530`):
  /// a name is trimmed, may not be empty or longer than 64 bytes, and a project holds at most
  /// 16 groups. A group with no room at all is a grouping nothing can hear, which is why this
  /// verb always carries one.
  @override
  Future<ProjectBusResult> addTimelineBus(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) async {
    late final List<Map<String, Object?>> buses;
    try {
      buses = await _busesNow();
    } on ProjectGatewayException catch (error) {
      return ProjectBusResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
    final trimmed = name.trim();
    if (trimmed.isEmpty) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'INVALID_BUS_NAME',
        message: 'a group needs a name, so it can be picked',
      );
    }
    // Bytes rather than code units: a name of accented letters is longer on the wire than
    // it looks, and the limit is the engine's own byte count.
    if (utf8.encode(trimmed).length > 64) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'INVALID_BUS_NAME',
        message: 'a group name is at most 64 characters',
      );
    }
    if (buses.length >= 16) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'TOO_MANY_BUSES',
        message: 'a project holds at most 16 groups',
      );
    }
    final id = uuidV4();
    buses.add({
      'id': id,
      'name': trimmed,
      'stages': {
        'reverb': {
          'decay_milliseconds': roomDecayMilliseconds,
          'mix_hundredths': roomMixHundredths,
          'size_hundredths': 5000,
          'damping_hundredths': 4000,
        },
      },
      'gain_millidecibels': 0,
      'pan_basis_points': 0,
      'muted': false,
      'solo': false,
    });
    return _busWrite(session, buses, id);
  }

  /// Sets a group's own fader and pan while keeping its stages and mute/solo.
  @override
  Future<ProjectBusResult> setTimelineBusLevel(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int gainMillidecibels,
    required int panBasisPoints,
  }) async {
    late final List<Map<String, Object?>> buses;
    try {
      buses = await _busesNow();
    } on ProjectGatewayException catch (error) {
      return ProjectBusResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
    final index = buses.indexWhere((bus) => bus['id'] == busId);
    if (index < 0) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'BUS_NOT_FOUND',
        message: 'that group is not in this project',
      );
    }
    if (gainMillidecibels < -24000 || gainMillidecibels > 12000) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'INVALID_BUS_GAIN',
        message: 'the group fader must be between -24 and +12 dB',
      );
    }
    if (panBasisPoints < -10000 || panBasisPoints > 10000) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'INVALID_BUS_PAN',
        message: 'the group pan must be between full left and full right',
      );
    }
    buses[index] = {
      ...buses[index],
      'gain_millidecibels': gainMillidecibels,
      'pan_basis_points': panBasisPoints,
    };
    return _busWrite(session, buses, busId);
  }

  /// Silences a group or auditions it, keeping everything else it holds.
  ///
  /// Mute and solo travel together because they are the two halves of one question — who is
  /// heard — and a caller that set one without naming the other would have to read first,
  /// which is how two surfaces come to disagree about the mix.
  @override
  Future<ProjectBusResult> setTimelineBusState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required bool muted,
    required bool solo,
  }) async {
    late final List<Map<String, Object?>> buses;
    try {
      buses = await _busesNow();
    } on ProjectGatewayException catch (error) {
      return ProjectBusResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
    final index = buses.indexWhere((bus) => bus['id'] == busId);
    if (index < 0) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'BUS_NOT_FOUND',
        message: 'that group is not in this project',
      );
    }
    buses[index] = {...buses[index], 'muted': muted, 'solo': solo};
    return _busWrite(session, buses, busId);
  }

  /// Changes the room on a group tracks already feed.
  ///
  /// Only the room's two audible numbers are replaced; its size and damping stay as the bus
  /// carried them, and so do its mute, solo, gain and pan — a person changing the decay of a
  /// group they muted must not unmute it. That is `room_updated`'s rule
  /// (`crates/or_app_bridge/src/api/timeline.rs:1569`), including its defaults for a bus that
  /// has no room yet.
  @override
  Future<ProjectBusResult> updateTimelineBusRoom(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) async {
    late final List<Map<String, Object?>> buses;
    try {
      buses = await _busesNow();
    } on ProjectGatewayException catch (error) {
      return ProjectBusResult(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
      );
    }
    final index = buses.indexWhere((bus) => bus['id'] == busId);
    if (index < 0) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'BUS_NOT_FOUND',
        message: 'that group is not in this project',
      );
    }
    final bus = buses[index];
    final stages = bus['stages'];
    final stageMap = stages is Map<String, Object?>
        ? {...stages}
        : <String, Object?>{};
    final room = stageMap['reverb'];
    final roomMap = room is Map<String, Object?>
        ? room
        : const <String, Object?>{};
    // Refused here with the bridge's own code, because a decay under 100 ms is a slap and
    // one over ten seconds is a buffer nobody asked for; the engine would refuse the whole
    // set, but the sentence would not say which room.
    if (roomDecayMilliseconds < 100 ||
        roomDecayMilliseconds > 10000 ||
        roomMixHundredths < 0 ||
        roomMixHundredths > 10000) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'INVALID_ROOM',
        message: 'that room is not a usable one',
      );
    }
    stageMap['reverb'] = {
      'decay_milliseconds': roomDecayMilliseconds,
      'mix_hundredths': roomMixHundredths,
      'size_hundredths': _integer(roomMap, 'size_hundredths', fallback: 5000),
      'damping_hundredths': _integer(
        roomMap,
        'damping_hundredths',
        fallback: 4000,
      ),
    };
    buses[index] = {...bus, 'stages': stageMap};
    return _busWrite(session, buses, busId);
  }

  /// An exact time as the core's argument struct reads it.
  ///
  /// `RationalTimeArguments` is `{numerator, denominator}` with `deny_unknown_fields`, so one
  /// extra key is a refusal rather than something ignored.
  Map<String, Object?> _timeArguments(ProjectRationalTime time) => {
    'numerator': time.numerator,
    'denominator': time.denominator,
  };

  /// Reads the timing, loop and transparency facts of a GIF uploaded to the host.
  @override
  Future<GifInfo> inspectGif(
    ProjectSessionHandle session,
    String source,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/gif/inspect', {
      'source_path': source,
    });
    if (answer['succeeded'] != true) {
      throw ProjectGatewayException(
        (answer['error_code'] as String?) ?? 'GIF_INVALID',
        (answer['message'] as String?) ?? 'The GIF could not be inspected.',
      );
    }
    return GifInfo(
      width: (answer['width'] as num?)?.toInt() ?? 0,
      height: (answer['height'] as num?)?.toInt() ?? 0,
      frames: (answer['frames'] as num?)?.toInt() ?? 0,
      durationMs: (answer['duration_ms'] as num?)?.toInt() ?? 0,
      loopCount: (answer['loop_count'] as num?)?.toInt() ?? 0,
      loopInfinite: answer['loop_infinite'] == true,
      hasTransparency: answer['has_transparency'] == true,
      webmAlphaSupported: answer['webm_alpha_supported'] == true,
      matroskaAlphaSupported: answer['matroska_alpha_supported'] == true,
    );
  }

  /// Converts an uploaded GIF on the host into an ordinary project-owned video.
  @override
  Future<GifConversionOutcome> convertGif(
    ProjectSessionHandle session,
    String source,
    GifConvertOptions options,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/gif/convert', {
      'source_path': source,
      if (options.width != null) 'width': options.width,
      if (options.height != null) 'height': options.height,
      if (options.fps != null) 'fps': options.fps,
      'loops': options.loops,
      'format': options.format.wireName,
      'background_rgb': options.backgroundRgb,
      if (options.quality != null) 'quality': options.quality,
    });
    return GifConversionOutcome(
      succeeded: answer['succeeded'] == true,
      errorCode: (answer['error_code'] as String?) ?? '',
      message: (answer['message'] as String?) ?? '',
      destination: (answer['destination'] as String?) ?? '',
      width: (answer['width'] as num?)?.toInt() ?? 0,
      height: (answer['height'] as num?)?.toInt() ?? 0,
      fps: (answer['fps'] as num?)?.toInt() ?? 0,
      frames: (answer['frames'] as num?)?.toInt() ?? 0,
      durationMs: (answer['duration_ms'] as num?)?.toInt() ?? 0,
      plays: (answer['plays'] as num?)?.toInt() ?? 0,
      hasTransparency: answer['has_transparency'] == true,
      transparencyPreserved: answer['transparency_preserved'] == true,
      format: (answer['format'] as String?) ?? '',
    );
  }

  /// Cleans a source file on the host. This is a file operation, not a project
  /// edit; the page then imports the returned host path as ordinary media.
  @override
  Future<AudioCleanupOutcome> cleanUpAudio(
    ProjectSessionHandle session, {
    required String sourcePath,
    required String destinationPath,
    int? noiseFloorDb,
    required int reductionDb,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/cleanup', {
      'source_path': sourcePath,
      'destination_path': destinationPath,
      'noise_floor_db': noiseFloorDb,
      'reduction_db': reductionDb,
    });
    return AudioCleanupOutcome(
      succeeded: answer['succeeded'] == true,
      destination: (answer['destination'] as String?) ?? '',
      noiseFloorDb: (answer['noise_floor_db'] as num?)?.toInt() ?? 0,
      reductionDb: (answer['reduction_db'] as num?)?.toInt() ?? 0,
      bytesWritten: (answer['bytes_written'] as num?)?.toInt() ?? 0,
      errorCode: (answer['error_code'] as String?) ?? '',
      message: (answer['message'] as String?) ?? '',
    );
  }

  /// Asks the host which bundled catalogue entry a file's bytes are.
  ///
  /// This is the Web half of the desktop's `catalogueEntryForFile`: the host owns
  /// the filesystem and the catalogue, and the page only needs the answer to
  /// restate or keep the credit a relink records. No match is a normal answer.
  Future<CatalogueMatch?> catalogueLookup(String path) async {
    try {
      final answer = await transport.post('/api/catalogue/lookup', {
        'path': path,
      });
      final value = answer['match'];
      if (value is! Map) return null;
      final id = value['id'];
      final label = value['label'];
      if (id is! String || id.isEmpty) return null;
      return CatalogueMatch(
        id: id,
        label: label is String && label.isNotEmpty ? label : id,
      );
    } on Object {
      // A relink must not fail because a catalogue lookup could not read the
      // replacement; the desktop path makes the same choice.
      return null;
    }
  }

  /// Reads the receipt beside a delivered file on the host, comparing it with the
  /// project this page has open.
  @override
  Future<DeliveryReceipt?> deliveryReceipt(
    ProjectSessionHandle session,
    String destination,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/export/receipt', {
      'destination': destination,
    });
    final value = answer['receipt'];
    if (value == null) return null;
    if (value is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_RECEIPT_UNREADABLE',
        'the host did not describe the delivery receipt',
      );
    }
    final differences = <DeliveryDifference>[];
    final rawDifferences = value['differences'];
    if (rawDifferences is List) {
      for (final item in rawDifferences) {
        if (item is! Map<String, Object?>) continue;
        differences.add(
          DeliveryDifference(
            clipId: _string(item, 'clip_id'),
            kind: _string(item, 'kind'),
            track: _integer(item, 'track'),
            clip: _integer(item, 'clip'),
          ),
        );
      }
    }
    final sequenceDifferences = <String>[];
    final rawSequence = value['sequence_differences'];
    if (rawSequence is List) {
      for (final item in rawSequence) {
        if (item is String) sequenceDifferences.add(item);
      }
    }
    return DeliveryReceipt(
      path: _string(value, 'path'),
      sidecar: _string(value, 'sidecar'),
      clips: _integer(value, 'clips'),
      digest: _string(value, 'digest'),
      currentDigest: _string(value, 'current_digest'),
      belongsToThisProject: _flag(value, 'belongs_to_this_project'),
      compared: _flag(value, 'compared'),
      differences: differences,
      sequenceDifferences: sequenceDifferences,
      codec: _string(value, 'codec'),
      width: _integer(value, 'width'),
      height: _integer(value, 'height'),
      frameRateNumerator: _integer(value, 'frame_rate_numerator'),
      frameRateDenominator: _integer(value, 'frame_rate_denominator'),
      encoder: _string(value, 'encoder'),
      videoQuality: _string(value, 'video_quality'),
      bitDepth: _integer(value, 'bit_depth'),
      audioCodec: _string(value, 'audio_codec'),
      audioBitrateBps: _integer(value, 'audio_bitrate_bps'),
      audioSampleRate: _integer(value, 'audio_sample_rate'),
      audioBitDepth: _string(value, 'audio_bit_depth'),
      audioChannels: _integer(value, 'audio_channels'),
      proresProfile: _string(value, 'prores_profile'),
      videoBitrateBps: _integer(value, 'video_bitrate_bps'),
      videoCrf: value['video_crf'] is int ? value['video_crf'] as int : null,
      encodePreset: value['encode_preset'] is String
          ? value['encode_preset'] as String
          : null,
    );
  }

  /// Reads a caption file on the host and returns its import preview.
  @override
  Future<ProjectCaptionImportPreview> previewTimelineCaptions(
    ProjectSessionHandle session,
    String path,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/captions/preview', {
      'path': path,
    });
    final rawCues = answer['cues'];
    if (rawCues is! List) {
      throw const ProjectGatewayException(
        'CAPTION_PREVIEW_UNREADABLE',
        'the host did not describe the caption file',
      );
    }
    final cues = <ProjectCaptionCue>[];
    for (final item in rawCues) {
      if (item is! Map<String, Object?>) continue;
      cues.add(
        ProjectCaptionCue(
          startMs: BigInt.from(_integer(item, 'start_ms')),
          endMs: BigInt.from(_integer(item, 'end_ms')),
          text: _string(item, 'text'),
        ),
      );
    }
    return ProjectCaptionImportPreview(
      formatName: _string(answer, 'format_name'),
      cueCount: BigInt.from(_integer(answer, 'cue_count')),
      formattingLossCount: BigInt.from(
        _integer(answer, 'formatting_loss_count'),
      ),
      emptyCuesSkipped: BigInt.from(_integer(answer, 'empty_cues_skipped')),
      maxCaptionTextBytes: BigInt.from(
        _integer(answer, 'max_caption_text_bytes'),
      ),
      cues: cues,
    );
  }

  /// Exports the project's caption tracks to a host path.
  @override
  Future<ProjectActionResult> exportTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String path,
    required ProjectCaptionFileFormat format,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/captions/export', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_project_revision': current.revision.toInt(),
      'path': path,
      'format': format == ProjectCaptionFileFormat.srt ? 'srt' : 'webvtt',
    });
    if (answer['succeeded'] != true) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: _string(
          answer,
          'error_code',
          fallback: 'CAPTION_EXPORT_FAILED',
        ),
        message: _string(
          answer,
          'message',
          fallback: 'the captions could not be exported',
        ),
      );
    }
    return ProjectActionResult(
      succeeded: true,
      message: _string(answer, 'message', fallback: ''),
      view: _snapshot(),
    );
  }

  /// Relinks every missing source the host can match to the candidate files.
  @override
  Future<ProjectMissingMediaRelinkResult> relinkMissingMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<String> candidatePaths,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/relink-missing', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_project_revision': current.revision.toInt(),
      'candidates': candidatePaths,
    });
    final relinked = <String>[];
    final rawRelinked = answer['relinked'];
    if (rawRelinked is List) {
      for (final item in rawRelinked) {
        if (item is String) relinked.add(item);
      }
    }
    final skipped = <ProjectMissingMediaSkip>[];
    final rawSkipped = answer['skipped'];
    if (rawSkipped is List) {
      for (final item in rawSkipped) {
        if (item is! Map<String, Object?>) continue;
        final candidates = <String>[];
        final rawCandidates = item['candidates'];
        if (rawCandidates is List) {
          for (final candidate in rawCandidates) {
            if (candidate is String) candidates.add(candidate);
          }
        }
        skipped.add(
          ProjectMissingMediaSkip(
            mediaId: _string(item, 'media_id'),
            reason: _string(item, 'reason'),
            candidates: candidates,
          ),
        );
      }
    }
    return ProjectMissingMediaRelinkResult(
      succeeded: answer['succeeded'] == true,
      errorCode: _string(answer, 'error_code', fallback: ''),
      errorMessage: _string(answer, 'error_message', fallback: ''),
      relinked: relinked,
      skipped: skipped,
    );
  }

  /// The browser asks the host to render and import the catalogue asset.
  ///
  /// The local source path has no meaning in a browser; the host chooses the
  /// library file and calls the same host import door as the desktop workflow.
  @override
  Future<ProjectActionResult> importCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String source, {
    required String assetId,
  }) => importCatalogueAssetFromHost(session, current, assetId);

  /// Renders one bundled catalogue entry on the host and imports it into the open
  /// project, crediting the asset. The page cannot create the library file itself.
  Future<ProjectActionResult> importCatalogueAssetFromHost(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String assetId,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/library/import-asset', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_project_revision': current.revision.toInt(),
      'asset_id': assetId,
    });
    if (answer['succeeded'] != true) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: _string(
          answer,
          'error_code',
          fallback: 'CATALOGUE_ASSET_FAILED',
        ),
        message: _string(
          answer,
          'message',
          fallback: 'the catalogue asset could not be imported',
        ),
      );
    }
    return ProjectActionResult(
      succeeded: true,
      message: _string(answer, 'message', fallback: ''),
      view: await _refreshSummary(),
    );
  }

  /// Turns a code source into an illustration video on the host.
  @override
  Future<MotionMaterializationOutcome> materializeIllustration({
    required String sourcePath,
    required String destinationPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
    required String title,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/motion/illustration', {
      'source_path': sourcePath,
      'destination_path': destinationPath,
      'frame_rate_numerator': frameRateNumerator,
      'frame_rate_denominator': frameRateDenominator,
      'width': width,
      'height': height,
      'title': title,
    });
    return MotionMaterializationOutcome(
      succeeded: answer['succeeded'] == true,
      destinationPath: _string(
        answer,
        'destination_path',
        fallback: destinationPath,
      ),
      frameCount: _integer(answer, 'frame_count', fallback: 0),
      width: _integer(answer, 'width', fallback: width),
      height: _integer(answer, 'height', fallback: height),
      frameRateNumerator: _integer(
        answer,
        'frame_rate_numerator',
        fallback: frameRateNumerator,
      ),
      frameRateDenominator: _integer(
        answer,
        'frame_rate_denominator',
        fallback: frameRateDenominator,
      ),
      bytesWritten: _integer(answer, 'bytes_written', fallback: 0),
      errorCode: _string(answer, 'error_code', fallback: ''),
      message: _string(answer, 'message', fallback: ''),
    );
  }

  @override
  Future<List<ProjectComposition>> listCompositions(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/composition/list', const {});
    final raw = answer['compositions'];
    if (raw is! List) {
      throw const ProjectGatewayException(
        'COMPOSITION_LIST_UNREADABLE',
        'the host did not list the compositions',
      );
    }
    return [
      for (final item in raw)
        if (item is Map<String, Object?>)
          ProjectComposition(
            id: _string(item, 'id'),
            mediaId: _string(item, 'media_id', fallback: ''),
            sourceKind: _string(item, 'source_kind'),
            source: _string(item, 'source'),
            output: _string(item, 'output'),
            state: _string(item, 'state'),
            detail: _string(item, 'detail', fallback: ''),
            dependencies: _integer(item, 'dependencies', fallback: 0),
            autoRefresh: _flag(item, 'auto_refresh'),
          ),
    ];
  }

  @override
  Future<int> compositionFingerprint(ProjectSessionHandle session) async {
    await ensureAttached();
    final answer = await transport.post(
      '/api/composition/fingerprint',
      const {},
    );
    return _integer(answer, 'fingerprint');
  }

  @override
  Future<List<ProjectCompositionDependency>> compositionDependencies(
    ProjectSessionHandle session,
    String id,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/composition/dependencies', {
      'id': id,
    });
    final raw = answer['dependencies'];
    if (raw is! List) {
      throw const ProjectGatewayException(
        'COMPOSITION_DEPENDENCIES_UNREADABLE',
        'the host did not describe the composition dependencies',
      );
    }
    return [
      for (final item in raw)
        if (item is Map<String, Object?>)
          ProjectCompositionDependency(
            path: _string(item, 'path'),
            digest: _string(item, 'digest'),
            changed: _flag(item, 'changed'),
            missing: _flag(item, 'missing'),
          ),
    ];
  }

  @override
  Future<bool> setCompositionAutoRefresh(
    ProjectSessionHandle session,
    String id, {
    required bool watching,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/composition/auto-refresh', {
      'id': id,
      'watching': watching,
    });
    return _flag(answer, 'watching');
  }

  @override
  Future<ProjectExportJob> renderComposition(
    ProjectSessionHandle session,
    String id,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/composition/render', {
      'project_id': projectId,
      'project_instance_id': projectInstanceId,
      'id': id,
    });
    return _exportJobFrom(answer);
  }

  @override
  Future<ProjectExportJob> compositionRenderStatus(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/composition/status', {
      'project_id': projectId,
      'project_instance_id': projectInstanceId,
      'job_id': jobId,
    });
    return _exportJobFrom(answer);
  }

  @override
  Future<ProjectExportJob> cancelCompositionRender(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/composition/cancel', {
      'project_id': projectId,
      'project_instance_id': projectInstanceId,
      'job_id': jobId,
    });
    return _exportJobFrom(answer);
  }

  /// Relinks one media item to a host path, optionally restating which catalogue
  /// asset the replacement is. The host probes the source and dispatches the same
  /// revision-checked `media.relink` command the desktop bridge uses.
  Future<ProjectActionResult> _relinkRemote(
    ProjectReadModel current,
    String mediaId,
    String source, {
    String? assetId,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/relink', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_project_revision': current.revision.toInt(),
      'media_id': mediaId,
      'path': source,
      if (assetId != null && assetId.isNotEmpty) 'asset_id': assetId,
    });
    final refreshed = await _refreshSummary();
    return ProjectActionResult(
      succeeded: answer['succeeded'] == true,
      errorCode: (answer['error_code'] as String?) ?? '',
      message: (answer['message'] as String?) ?? '',
      view: refreshed,
    );
  }

  @override
  Future<ProjectActionResult> relinkMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String source,
  ) => _relinkRemote(current, mediaId, source);

  @override
  Future<ProjectActionResult> relinkCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String source, {
    required String assetId,
  }) => _relinkRemote(current, mediaId, source, assetId: assetId);

  /// Saves the project on the host, and reports the revision the save produced.
  ///
  /// The window's save and the page's save are the same save: `/api/save` runs
  /// `host.save()` on the one open project, so a page cannot write a second copy
  /// beside the file the window is editing.
  @override
  Future<ProjectActionResult> save(ProjectSessionHandle session) async {
    await ensureAttached();
    await activate(session);
    final answer = await transport.post('/api/save', const {});
    final revision = answer['project_revision'];
    if (revision is int) this.revision = revision;
    if (answer['status'] == 'saved') {
      // A save is what clears the dirty flag; leaving the handshake's copy in place
      // would have the page report unsaved work it just saved.
      dirty = false;
      _rememberCurrent();
    }
    if (answer['status'] != 'saved') {
      return ProjectActionResult(
        succeeded: false,
        errorCode: answer['code'] is String
            ? answer['code']! as String
            : 'WEB_SAVE_REFUSED',
        message: answer['message'] is String
            ? answer['message']! as String
            : 'the host did not report a save',
      );
    }
    return ProjectActionResult(succeeded: true, view: _snapshot());
  }

  /// Writes the host's autosave checkpoint, which is what the window's timer does.
  @override
  Future<ProjectActionResult> autosaveCheckpoint(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    await activate(session);
    final answer = await transport.post('/api/checkpoint', const {});
    final written = answer['written'];
    if (written is! bool) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: answer['code'] is String
            ? answer['code']! as String
            : 'WEB_CHECKPOINT_REFUSED',
        message: answer['message'] is String
            ? answer['message']! as String
            : 'the host did not report a checkpoint',
      );
    }
    final dirty = answer['dirty'];
    if (dirty is bool) {
      this.dirty = dirty;
      _rememberCurrent();
    }
    return ProjectActionResult(succeeded: true, view: _snapshot());
  }

  /// The host's announcements, as the window's own event type.
  ///
  /// `/api/events` names the kind the host already uses, so the mapping is a
  /// rename rather than a translation — and each announcement carries the revision it
  /// left behind, which is what keeps `command`'s `expected_project_revision` from
  /// going stale on a page that is being edited from two places.
  @override
  Stream<ProjectHostEvent> watch(ProjectSessionHandle session) async* {
    await ensureAttached();
    await for (final frame in transport.events()) {
      final event = RemoteHostEvent.tryParse(frame);
      if (event == null) continue;
      if (event.kind == 'workspace_changed') {
        yield ProjectHostEvent(
          sequence: BigInt.from(event.sequence),
          kind: event.kind,
          projectId: projectId,
          projectInstanceId: projectInstanceId,
          revision: BigInt.from(revision),
          dirty: dirty,
        );
        continue;
      }
      revision = event.projectRevision;
      dirty = event.dirty;
      yield ProjectHostEvent(
        sequence: BigInt.from(event.sequence),
        kind: event.kind,
        projectId: projectId,
        projectInstanceId: projectInstanceId,
        revision: BigInt.from(event.projectRevision),
        dirty: event.dirty,
      );
    }
  }

  /// One frame of the transport's clock.
  ///
  /// While the host is playing, `/api/preview/tick` advances the runtime and answers
  /// with the snapshot it just published, so one request carries both the clock and
  /// the new frame sequence. Reading state and ticking on separate connections doubled
  /// the per-frame requests and hid every rendered frame behind a second round trip.
  @override
  Future<ProjectPreviewState> previewTick(ProjectSessionHandle session) async {
    final cached = _lastPreviewState;
    if (cached == null) return _readPreviewState(session);
    if (!cached.playing) return _readPreviewState(session);
    final current = now();
    await ensureAttached();
    _syncPreviewCacheScope();
    final preset = webPreviewQuality().preset;
    if (_lastRequestedPreset != preset.wireName) {
      _lastRequestedPreset = preset.wireName;
      _tickRequestSeq++;
      _previewEpoch++;
      _lastNetworkSequence = BigInt.from(-1);
      _clearStreamFrame();
    }
    final epoch = _previewEpoch;
    final seq = ++_tickRequestSeq;
    // Cache is checked before the next HTTP tick: replaying a previously
    // loaded range costs zero frame bytes and zero host renders.
    //
    // A played-through range stores frames at the host wall-clock positions on
    // the project lattice (e.g. 30 fps). Because the browser ticks at the
    // preset rate (24 fps), the stored keys skip some lattice slots. Advance
    // the synthetic clock by one client frame interval and take the nearest
    // stored key at/after that instant instead of demanding every integer
    // index — demanding them missed ~21% (p360) to ~29% (p720 3D) of frames and
    // triggered network re-renders during a supposedly cached replay.
    final latticeFps = _effectivePreviewFps();
    final desiredFps = _desiredPreviewFps().clamp(1, 120);
    final prefix = previewFrameKeyPrefix(
      projectKey: _previewCacheProject,
      revision: revision,
      preset: preset.wireName,
    );
    if (_cacheLookupInFlight) return cached;
    _cacheLookupInFlight = true;
    ProjectPreviewState? cacheResult;
    try {
      final originAt = _replayOriginAt;
      final originSeconds = _replayOriginSeconds;
      if (originAt == null ||
          originSeconds == null ||
          current.isBefore(originAt) ||
          current.difference(originAt) > const Duration(minutes: 5)) {
        _replayOriginAt = current;
        _replayOriginSeconds = cached.position.secondsForDisplay;
        _replayLastKeyIndex = -1;
      }
      final elapsed =
          current.difference(_replayOriginAt!).inMicroseconds / 1000000.0;
      final targetSeconds = _replayOriginSeconds! + elapsed;
      final maxIndex = previewFrameIndexForSeconds(targetSeconds, latticeFps);
      final lookbehind = ((latticeFps / desiredFps).ceil() + 8).clamp(2, 12);
      final currentIndex = previewFrameIndexForSeconds(
        cached.position.secondsForDisplay,
        latticeFps,
      );
      final minIndex = _replayLastKeyIndex + 1 > currentIndex + 1
          ? _replayLastKeyIndex + 1
          : currentIndex + 1;
      final lowerBound = minIndex < maxIndex - lookbehind
          ? maxIndex - lookbehind
          : minIndex;
      final hit = await previewFrameCache.getEarliestInRange(
        prefix,
        lowerBound,
        maxIndex,
      );
      if (epoch != _previewEpoch || !identical(cached, _lastPreviewState)) {
        cacheResult = _lastPreviewState ?? cached;
      } else if (hit != null) {
        final hitIndex = previewFrameIndexFromKey(hit.key, prefix);
        if (hitIndex != null &&
            hitIndex / latticeFps > cached.position.secondsForDisplay + 1e-9) {
          _replayLastKeyIndex = hitIndex;
          final at = now();
          final (hitWidth, hitHeight) = hit.width > 0
              ? (hit.width, hit.height)
              : _frameDimensionsFor(preset, cached);
          final state = _cachedPreviewState(
            previous: cached,
            // The playhead names the cached frame that is actually shown.
            position: ProjectRationalTime(BigInt.from(hitIndex), latticeFps),
            playing: true,
            width: hitWidth,
            height: hitHeight,
            frameSequence: cached.frameSequence + BigInt.one,
          );
          _recordCacheHit(
            hit,
            preset,
            state.position,
            width: hitWidth,
            height: hitHeight,
          );
          _lastPreviewState = state;
          _lastPreviewAt = at;
          _nextPreviewTickAt = at.add(_previewFrameInterval(desiredFps));
          _setStreamFrame(
            RemoteBinaryReply(bytes: hit.bytes, headers: const {}),
            '${state.generation}:${state.frameSequence}',
            preset.wireName,
            image: hit.image,
          );
          _maybeSyncCachedPlaybackState();
          cacheResult = state;
        }
      }
      if (cacheResult == null) {
        // If the next stored frame is only a few lattice slots ahead, hold the
        // current picture until its wall-clock slot arrives. No HTTP frame is
        // fetched for a gap inside a cached range.
        final nextAhead = await previewFrameCache.getNext(
          prefix,
          maxIndex + 1,
          maxAdvance: lookbehind,
        );
        if (epoch != _previewEpoch || !identical(cached, _lastPreviewState)) {
          cacheResult = _lastPreviewState ?? cached;
        } else if (nextAhead != null) {
          cacheResult = cached;
        }
      }
    } finally {
      _cacheLookupInFlight = false;
    }
    if (cacheResult != null) return cacheResult;
    final interval = _previewFrameInterval(_desiredPreviewFps());
    final due = _nextPreviewTickAt;
    if (due != null && current.isBefore(due)) return cached;
    if (_tickFlights.isNotEmpty && _tickFlights.length >= _maxTickInFlight) {
      return _tickFlights.values.first;
    }
    // Keep a nominal deadline instead of resetting to the actual wake time:
    // a 40 fps vsync then alternates 1/2 ticks and still averages the selected
    // 24 fps instead of being quantised down to 20 fps or up to 40.
    final nextDue = (due == null || current.difference(due) > interval * 2)
        ? current.add(interval)
        : due.add(interval);
    _nextPreviewTickAt = nextDue.isBefore(current)
        ? current.add(interval)
        : nextDue;
    final requestGeneration = cached.generation;
    late final Future<ProjectPreviewState> tick;
    final binary = transport;
    if (binary is RemoteBinaryPostMetaTransport && !_tickFrameUnsupported) {
      tick = () async {
        final preset = webPreviewQuality().preset;
        try {
          final reply = await (binary as RemoteBinaryPostMetaTransport)
              .postBytesWithMeta(
                '/api/preview/tick-frame?preset=${preset.wireName}',
              );
          final state = _tickFrameState(reply.headers);
          final at = now();
          final width =
              int.tryParse(reply.headers['x-or-preview-width'] ?? '') ?? 0;
          final height =
              int.tryParse(reply.headers['x-or-preview-height'] ?? '') ?? 0;
          _recordServerMs(reply.headers);
          final latest = _lastPreviewState;
          if (epoch != _previewEpoch || state.generation != requestGeneration) {
            // A stale tick (older request, newer seek/play, or changed
            // transport generation) must never move state or picture backwards.
            return latest ?? state;
          }
          if (state.frameSequence <= _lastNetworkSequence) {
            // Concurrent HTTP responses can arrive out of order; the host's
            // rendered frame sequence is the only ordering that matters.
            return latest ?? state;
          }
          _lastNetworkSequence = state.frameSequence;
          _recordPreviewTransfer(
            reply.bytes.length,
            width,
            height,
            preset,
            at,
            sequence: state.frameSequence,
            dedupeSequence: true,
          );
          _setStreamFrame(
            reply,
            '${state.generation}:${state.frameSequence}',
            preset.wireName,
          );
          _lastPreviewState = state;
          _lastPreviewAt = at;
          _replayOriginSeconds = state.position.secondsForDisplay;
          _replayOriginAt = at;
          _replayLastKeyIndex = -1;
          unawaited(
            previewFrameCache.store(
              previewFrameCacheKey(
                projectKey: _previewCacheProject,
                revision: revision,
                preset: preset.wireName,
                frameIndex: previewFrameIndexForSeconds(
                  state.position.secondsForDisplay,
                  _effectivePreviewFps(),
                ),
              ),
              reply.bytes,
              mimeType: reply.headers['content-type'] ?? 'image/jpeg',
              width: width,
              height: height,
              warmImage: false,
            ),
          );
          return state;
        } on ProjectGatewayException catch (error) {
          if (error.code == 'WEB_HTTP_404' ||
              error.code == 'WEB_HTTP_405' ||
              error.code == 'WEB_NOT_FOUND') {
            _tickFrameUnsupported = true;
          }
          return _tickJson(session);
        }
      }();
    } else {
      tick = _tickJson(session);
    }
    _tickFlights[seq] = tick;
    try {
      return await tick;
    } finally {
      _tickFlights.remove(seq);
    }
  }

  Future<ProjectPreviewState> _tickJson(ProjectSessionHandle session) async {
    await ensureAttached();
    final payload = await transport.post(
      '/api/preview/tick',
      const <String, Object?>{},
    );
    final state = payload.isEmpty
        ? (_lastPreviewState ?? await previewState(session))
        : _previewStateFrom(payload);
    _lastPreviewState = state;
    _lastPreviewAt = now();
    return state;
  }

  /// Rebuilds the playback state from the headers of a combined tick-frame
  /// reply. Static UI facts (canvas size, audio meters) stay as the last full
  /// state had them because this route deliberately sends no JSON body.
  ProjectPreviewState _tickFrameState(Map<String, String> headers) {
    final positionNumerator = int.tryParse(
      headers['x-or-preview-position-numerator'] ?? '',
    );
    final positionDenominator = int.tryParse(
      headers['x-or-preview-position-denominator'] ?? '',
    );
    if (positionNumerator == null ||
        positionDenominator == null ||
        positionDenominator <= 0) {
      throw const ProjectGatewayException(
        'WEB_PREVIEW_UNREADABLE',
        'the host did not say where its playhead is',
      );
    }
    ProjectRationalTime? rational(String prefix) {
      final numerator = int.tryParse(
        headers['x-or-preview-$prefix-numerator'] ?? '',
      );
      final denominator = int.tryParse(
        headers['x-or-preview-$prefix-denominator'] ?? '',
      );
      if (numerator == null || denominator == null || denominator <= 0) {
        return null;
      }
      return ProjectRationalTime(BigInt.from(numerator), denominator);
    }

    ProjectRationalRate? rate(String prefix) {
      final numerator = int.tryParse(
        headers['x-or-preview-$prefix-numerator'] ?? '',
      );
      final denominator = int.tryParse(
        headers['x-or-preview-$prefix-denominator'] ?? '',
      );
      if (numerator == null || denominator == null || denominator <= 0) {
        return null;
      }
      return ProjectRationalRate(numerator, denominator);
    }

    final previous = _lastPreviewState;
    return ProjectPreviewState(
      position: ProjectRationalTime(
        BigInt.from(positionNumerator),
        positionDenominator,
      ),
      playing: headers['x-or-preview-state-playing'] == '1',
      generation: BigInt.from(
        int.tryParse(headers['x-or-preview-generation'] ?? '') ?? 0,
      ),
      frameSequence: BigInt.from(
        int.tryParse(headers['x-or-preview-sequence'] ?? '') ?? 0,
      ),
      width: previous?.width ?? 0,
      height: previous?.height ?? 0,
      carriesSound: headers['x-or-preview-carries-sound'] == '1',
      contentEnd: rational('content-end'),
      sequenceFrameRate: rate('frame-rate') ?? previous?.sequenceFrameRate,
    );
  }

  int _desiredPreviewFps() {
    final quality = webPreviewQuality();
    return quality.effectiveFps(quality.preset.maxFps);
  }

  /// One target frame interval with a small margin for the viewer timer.
  Duration _previewFrameInterval(int fps) =>
      Duration(microseconds: (1000000 / fps.clamp(1, 120) * 0.92).round());

  Future<ProjectPreviewState> _readPreviewState(
    ProjectSessionHandle session,
  ) async {
    final inFlight = _previewInFlight;
    if (inFlight != null) return inFlight;
    final cached = _lastPreviewState;
    final readAt = _lastPreviewAt;
    final interval = _previewFrameInterval(_desiredPreviewFps());
    if (cached != null &&
        readAt != null &&
        now().difference(readAt) < interval) {
      return cached;
    }
    final read = previewState(session).then((state) {
      final previous = _lastPreviewState;
      final at = now();
      if (previous != null &&
          previous.playing &&
          state.playing &&
          previous.generation == state.generation &&
          previous.frameSequence == state.frameSequence) {
        // The host has not published a new picture yet. Keeping the previous
        // snapshot stops timer ticks from repainting the editor for a frame
        // that has not changed.
        _lastPreviewAt = at;
        return previous;
      }
      _lastPreviewState = state;
      _lastPreviewAt = at;
      _lastNetworkSequence = state.frameSequence;
      if (state.playing &&
          (previous?.playing != true ||
              previous?.generation != state.generation ||
              _replayOriginAt == null)) {
        _replayOriginSeconds = state.position.secondsForDisplay;
        _replayOriginAt = at;
        _replayLastKeyIndex = -1;
      }
      return state;
    });
    _previewInFlight = read;
    try {
      return await read;
    } finally {
      _previewInFlight = null;
    }
  }

  Future<ProjectPreviewState>? _previewInFlight;
  final Map<int, Future<ProjectPreviewState>> _tickFlights = {};
  int _tickRequestSeq = 0;
  int _previewEpoch = 0;
  double? _replayOriginSeconds;
  DateTime? _replayOriginAt;
  int _replayLastKeyIndex = -1;
  BigInt _lastNetworkSequence = BigInt.from(-1);
  bool _cacheLookupInFlight = false;
  String? _lastRequestedPreset;
  int _maxTickInFlight = 1;
  DateTime? _lastCacheSyncAt;
  ProjectPreviewState? _lastPreviewState;
  DateTime? _lastPreviewAt;
  DateTime? _nextPreviewTickAt;

  ProjectPreviewStats? _previewStats;
  final List<({DateTime at, int bytes})> _frameTransferSamples = [];
  int _previewTotalBytes = 0;
  int _previewFrames = 0;
  RemoteBinaryReply? _streamFrame;
  String? _streamFrameKey;
  String? _streamPreset;
  PreviewImageHandle? _streamImage;

  void _setStreamFrame(
    RemoteBinaryReply reply,
    String key,
    String preset, {
    PreviewImageHandle? image,
  }) {
    image?.retain();
    _streamImage?.release();
    _streamImage = image;
    _streamFrame = reply;
    _streamFrameKey = key;
    _streamPreset = preset;
  }

  void _clearStreamFrame() {
    _streamImage?.release();
    _streamImage = null;
    _streamFrame = null;
    _streamFrameKey = null;
    _streamPreset = null;
  }

  bool _tickFrameUnsupported = false;
  BigInt? _lastRecordedSequence;
  final List<DateTime> _frameDisplaySamples = [];
  String? _lastDisplayedKey;
  double? _displayedFps;

  @override
  ProjectPreviewStats? get previewStats => _previewStats;

  void _resetPreviewTransfer() {
    _previewStats = null;
    _frameTransferSamples.clear();
    _previewTotalBytes = 0;
    _previewFrames = 0;
    _nextPreviewTickAt = null;
    _clearStreamFrame();
    _lastRecordedSequence = null;
    _tickFrameUnsupported = false;
    _seekFrameUnsupported = false;
    _frameDisplaySamples.clear();
    _lastDisplayedKey = null;
    _displayedFps = null;
  }

  void _recordPreviewTransfer(
    int bytes,
    int width,
    int height,
    RemotePreviewPreset preset,
    DateTime at, {
    BigInt? sequence,
    bool dedupeSequence = false,
  }) {
    _previewTotalBytes += bytes;
    if (dedupeSequence &&
        sequence != null &&
        sequence == _lastRecordedSequence &&
        _previewStats != null) {
      final previous = _previewStats!;
      _previewStats = ProjectPreviewStats(
        preset: previous.preset,
        width: previous.width,
        height: previous.height,
        fps: previous.fps,
        kbps: previous.kbps,
        totalBytes: _previewTotalBytes,
        frames: previous.frames,
        displayedFps: _displayedFps,
        cacheHits: previewFrameCache.cacheHits,
        cacheMisses: previewFrameCache.cacheMisses,
        cacheSavedBytes: previewFrameCache.savedBytes,
      );
      return;
    }
    if (dedupeSequence) _lastRecordedSequence = sequence;
    _previewFrames += 1;
    if (_frameTransferSamples.isNotEmpty &&
        at.difference(_frameTransferSamples.last.at) >
            const Duration(seconds: 1)) {
      _frameTransferSamples.clear();
    }
    _frameTransferSamples.add((at: at, bytes: bytes));
    while (_frameTransferSamples.length > 30) {
      _frameTransferSamples.removeAt(0);
    }
    var fps = 0.0;
    var kbps = 0.0;
    if (_frameTransferSamples.length >= 2) {
      final first = _frameTransferSamples.first.at;
      final last = _frameTransferSamples.last.at;
      final seconds = last.difference(first).inMicroseconds / 1000000.0;
      if (seconds > 0.05) {
        fps = (_frameTransferSamples.length - 1) / seconds;
        var windowBytes = 0;
        for (final sample in _frameTransferSamples.skip(1)) {
          windowBytes += sample.bytes;
        }
        kbps = windowBytes * 8 / seconds / 1000.0;
      }
    }
    _previewStats = ProjectPreviewStats(
      preset: preset.wireName,
      width: width,
      height: height,
      fps: fps,
      kbps: kbps,
      totalBytes: _previewTotalBytes,
      frames: _previewFrames,
      displayedFps: _displayedFps,
      cacheHits: previewFrameCache.cacheHits,
      cacheMisses: previewFrameCache.cacheMisses,
      cacheSavedBytes: previewFrameCache.savedBytes,
    );
  }

  @override
  void recordPreviewFrameDisplayed(String frameKey) {
    if (_lastDisplayedKey == frameKey) return;
    _lastDisplayedKey = frameKey;
    final at = now();
    if (_frameDisplaySamples.isNotEmpty &&
        at.difference(_frameDisplaySamples.last) > const Duration(seconds: 1)) {
      _frameDisplaySamples.clear();
    }
    _frameDisplaySamples.add(at);
    while (_frameDisplaySamples.length > 30) {
      _frameDisplaySamples.removeAt(0);
    }
    if (_frameDisplaySamples.length >= 2) {
      final seconds =
          _frameDisplaySamples.last
              .difference(_frameDisplaySamples.first)
              .inMicroseconds /
          1000000.0;
      if (seconds > 0.05) {
        _displayedFps = (_frameDisplaySamples.length - 1) / seconds;
      }
    }
    final previous = _previewStats;
    if (previous != null) {
      _previewStats = ProjectPreviewStats(
        preset: previous.preset,
        width: previous.width,
        height: previous.height,
        fps: previous.fps,
        kbps: previous.kbps,
        totalBytes: previous.totalBytes,
        frames: previous.frames,
        displayedFps: _displayedFps,
        cacheHits: previewFrameCache.cacheHits,
        cacheMisses: previewFrameCache.cacheMisses,
        cacheSavedBytes: previewFrameCache.savedBytes,
      );
    }
  }

  /// The clock the interval is measured with, injectable so a lane can move it.
  @visibleForTesting
  DateTime Function() now = DateTime.now;

  /// One still of the picture at `position`, as a PNG.
  ///
  /// The window draws its preview through a platform texture, which a browser has no
  /// way to read; the surface's own frame route is what a page can draw. Rendering is
  /// a read — it does not move the project revision — so asking for a frame twice at
  /// one position is wasted work rather than a second edit.
  @override
  Future<ProjectPreviewFramePayload> previewFrameWithState(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
    bool cache = true,
  }) async {
    await ensureAttached();
    _syncPreviewCacheScope();
    final preset = webPreviewQuality().preset;
    final streamFrame = _streamFrame;
    final streamState = _lastPreviewState;
    if (streamFrame != null &&
        streamState != null &&
        streamState.playing &&
        _streamPreset == preset.wireName &&
        _streamFrameKey ==
            '${streamState.generation}:${streamState.frameSequence}') {
      final image = _streamImage;
      image?.retain();
      return ProjectPreviewFramePayload(
        bytes: streamFrame.bytes,
        state: streamState,
        image: image,
      );
    }
    final bytes = await previewFramePng(
      session,
      position,
      maxWidth: maxWidth,
      cache: cache,
    );
    final state =
        _lastPreviewState ??
        _cachedPreviewState(
          previous: null,
          position: position,
          playing: false,
          width: 0,
          height: 0,
        );
    return ProjectPreviewFramePayload(bytes: bytes, state: state);
  }

  @override
  Future<Uint8List> previewFramePng(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
    bool cache = true,
  }) async {
    await ensureAttached();
    _syncPreviewCacheScope();
    final binary = transport;
    if (binary is! RemoteBinaryTransport) {
      throw const ProjectGatewayException(
        'WEB_FRAME_UNREADABLE',
        'this transport cannot carry a picture',
      );
    }
    final bytesTransport = binary as RemoteBinaryTransport;
    final preset = webPreviewQuality().preset;
    final streamFrame = _streamFrame;
    final streamState = _lastPreviewState;
    if (streamFrame != null &&
        streamState != null &&
        streamState.playing &&
        _streamPreset == preset.wireName &&
        _streamFrameKey ==
            '${streamState.generation}:${streamState.frameSequence}') {
      return streamFrame.bytes;
    }
    final cacheKey = _previewFrameKey(position, preset);
    if (cache) {
      final cached = await previewFrameCache.get(cacheKey);
      if (cached != null) {
        final (hitWidth, hitHeight) = cached.width > 0
            ? (cached.width, cached.height)
            : _frameDimensionsFor(preset, _lastPreviewState);
        _recordCacheHit(
          cached,
          preset,
          position,
          width: hitWidth,
          height: hitHeight,
        );
        return cached.bytes;
      }
    }
    final path =
        '/api/preview/frame?numerator=${position.numerator}'
        '&denominator=${position.denominator}&preset=${preset.wireName}';
    final RemoteBinaryReply reply;
    if (binary is RemoteBinaryMetaTransport) {
      reply = await (binary as RemoteBinaryMetaTransport).getBytesWithMeta(
        path,
      );
    } else {
      reply = RemoteBinaryReply(
        bytes: await bytesTransport.getBytes(path),
        headers: const {},
      );
    }
    final bytes = reply.bytes;
    final width = int.tryParse(reply.headers['x-or-preview-width'] ?? '') ?? 0;
    final height =
        int.tryParse(reply.headers['x-or-preview-height'] ?? '') ?? 0;
    final at = now();
    _recordPreviewTransfer(bytes.length, width, height, preset, at);
    if (cache) {
      unawaited(
        previewFrameCache.store(
          cacheKey,
          bytes,
          mimeType: reply.headers['content-type'] ?? 'image/jpeg',
          width: width,
          height: height,
        ),
      );
    }
    return bytes;
  }

  /// One frame of a join, drawn over this clip's own footage, as a PNG.
  ///
  /// The window's picker draws each join over the picture it will cover; the page
  /// asks the same renderer through the surface's route and gets the same frame.
  /// A refusal is `null`, because that is what the window's picker falls back
  /// from, and a page that threw on a clip with no picture would lose the whole
  /// picker rather than one swatch.
  @override
  Future<Uint8List?> previewClipTransition(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String kind,
    required int progressBasisPoints,
    int width = 192,
    int height = 108,
  }) async {
    await ensureAttached();
    final binary = transport;
    if (binary is! RemoteBinaryTransport) return null;
    try {
      return await (binary as RemoteBinaryTransport).getBytes(
        '/api/preview/transition?track_id=${Uri.encodeQueryComponent(trackId)}'
        '&clip_id=${Uri.encodeQueryComponent(clipId)}'
        '&kind=${Uri.encodeQueryComponent(kind)}'
        '&progress_basis_points=$progressBasisPoints'
        '&width=$width&height=$height',
      );
    } on ProjectGatewayException {
      // A join over a clip whose media cannot be decoded is refused by the
      // renderer rather than drawn over a reference swatch; the picker treats a
      // missing frame as "no picture" and keeps the join itself selectable.
      return null;
    }
  }

  /// A clip's motion measurement, with the edit it left behind on the host.
  ///
  /// The walk runs where the decoder is, so the page asks for the report rather
  /// than replaying the analysis: the same numbers the window's inspector shows,
  /// and the same project revision bump, because the host writes the keyframes
  /// through the same command.
  @override
  Future<ProjectClipTracking> trackTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool stabilise,
    int strideFrames = 1,
  }) async {
    await ensureAttached();
    try {
      final body = await transport.get(
        '/api/preview/track?track_id=${Uri.encodeQueryComponent(trackId)}'
        '&clip_id=${Uri.encodeQueryComponent(clipId)}'
        '&stabilise=$stabilise&stride_frames=$strideFrames',
      );
      return ProjectClipTracking(
        succeeded: body['succeeded'] == true,
        errorCode: (body['error_code'] as String?) ?? '',
        message: (body['message'] as String?) ?? '',
        keyframes: (body['keyframes'] as num?)?.toInt() ?? 0,
        movedPixelsX: (body['moved_pixels_x'] as num?)?.toDouble() ?? 0,
        movedPixelsY: (body['moved_pixels_y'] as num?)?.toDouble() ?? 0,
        measuredFrames: (body['measured_frames'] as num?)?.toInt() ?? 0,
        sourceWidth: (body['source_width'] as num?)?.toInt() ?? 0,
        sourceHeight: (body['source_height'] as num?)?.toInt() ?? 0,
        workingFactor: (body['working_factor'] as num?)?.toInt() ?? 1,
        gaps: (body['gaps'] as num?)?.toInt() ?? 0,
        steady: body['steady'] == true,
      );
    } on ProjectGatewayException catch (error) {
      // A refusal is the walk's own answer (no sequence rate, no picture, a
      // stale revision); the inspector shows its code the way it shows the
      // window's, rather than losing the panel to an exception.
      return ProjectClipTracking(
        succeeded: false,
        errorCode: error.code,
        message: projectErrorMessage(error),
        steady: stabilise,
      );
    }
  }

  /// The timeline's markers, one page at a time.
  ///
  /// A marker is a label and an exact time, and the page has nowhere else to get them:
  /// the track list does not carry markers, and a marker strip drawn without them would
  /// silently show none.
  @override
  Future<ProjectTimelineMarkerPage> listTimelineMarkers(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
  }) async {
    await ensureAttached();
    final result = await query('timeline.markers', {
      'offset': offset,
      // The host refuses a page above its own cap, so a caller asking for more
      // would get a refusal instead of a page.
      'limit': limit.clamp(1, _hostPageLimit),
    });
    return _markerPageFrom(result, offset: offset, limit: limit);
  }

  ProjectTimelineMarkerPage _markerPageFrom(
    Map<String, Object?> result, {
    required int offset,
    required int limit,
  }) {
    final page = result['timeline_marker_page'];
    if (page is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_MARKERS_UNREADABLE',
        'the host did not page the timeline\'s markers',
      );
    }
    _takeRevision(result);
    final items = page['items'];
    return ProjectTimelineMarkerPage(
      projectId: _string(result, 'project_id', fallback: projectId),
      projectInstanceId: _string(
        result,
        'project_instance_id',
        fallback: projectInstanceId,
      ),
      projectRevision: BigInt.from(revision),
      items: [
        if (items is List<Object?>)
          for (final value in items)
            if (value is Map<String, Object?>)
              ProjectTimelineMarker(
                markerId: _string(value, 'marker_id'),
                timelineTime: _rational(value['timeline_time']),
                label: _string(value, 'label'),
              ),
      ],
      totalCount: _integer(page, 'total_count', fallback: 0),
      offset: _integer(page, 'offset', fallback: offset),
      limit: _integer(page, 'limit', fallback: limit),
      nextOffset: page['next_offset'] is int
          ? page['next_offset']! as int
          : null,
    );
  }

  /// One remote refresh snapshot: media page, tracks, clip pages and markers.
  @override
  Future<ProjectRefreshSnapshot> refreshSnapshot(
    ProjectSessionHandle session, {
    required int mediaLimit,
    String? mediaQuery,
    required int clipLimit,
    required int markerLimit,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/project/snapshot', {
      'project_id': projectId,
      'project_instance_id': projectInstanceId,
      'media_offset': 0,
      'media_limit': mediaLimit.clamp(1, _hostPageLimit),
      if (mediaQuery != null && mediaQuery.isNotEmpty)
        'media_query': mediaQuery,
      'clip_limit': clipLimit.clamp(1, _hostPageLimit),
      'marker_limit': markerLimit.clamp(1, _hostPageLimit),
    });
    final tracksJson = answer['timeline_tracks'];
    final markersJson = answer['timeline_markers'];
    final mediaJson = answer['media_page'];
    if (tracksJson is! Map<String, Object?> ||
        markersJson is! Map<String, Object?> ||
        mediaJson is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_SNAPSHOT_UNREADABLE',
        'the host did not answer the project snapshot',
      );
    }
    final tracks = _timelineTracksFrom(tracksJson);
    final mediaPage = _mediaPageFrom(
      mediaJson,
      offset: 0,
      limit: mediaLimit.clamp(1, _hostPageLimit),
    );
    final mediaFacts = _mediaFactsFromItems(answer['media_items']);
    _mediaFactsCacheRevision = revision;
    _mediaFactsCache = mediaFacts;
    final sequenceNames = _sequenceNamesFromList(answer['project_sequences']);
    _sequenceNamesCacheRevision = revision;
    _sequenceNamesCache = sequenceNames;
    final clipsJson = answer['clips'];
    final pages = <String, ProjectTimelineClipPage>{};
    for (final track in tracks.items) {
      if (clipsJson is Map<String, Object?> &&
          clipsJson[track.trackId] is Map<String, Object?>) {
        pages[track.trackId] = _clipPageFrom(
          clipsJson[track.trackId]! as Map<String, Object?>,
          trackId: track.trackId,
          offset: 0,
          limit: clipLimit.clamp(1, _hostPageLimit),
          media: mediaFacts,
          sequenceNames: sequenceNames,
        );
      } else {
        pages[track.trackId] = ProjectTimelineClipPage(
          projectId: tracks.projectId,
          projectInstanceId: tracks.projectInstanceId,
          projectRevision: tracks.projectRevision,
          trackId: track.trackId,
          items: const [],
          totalCount: track.clipCount,
          offset: 0,
          limit: clipLimit.clamp(1, _hostPageLimit),
          nextOffset: track.clipCount == 0
              ? null
              : clipLimit.clamp(1, _hostPageLimit),
        );
      }
    }
    final markers = _markerPageFrom(
      markersJson,
      offset: 0,
      limit: markerLimit.clamp(1, _hostPageLimit),
    );
    return ProjectRefreshSnapshot(
      tracks: tracks,
      clipPages: pages,
      markers: markers,
      mediaPage: mediaPage,
    );
  }

  Map<String, ({String name, bool hasAudio})> _mediaFactsFromItems(
    Object? items,
  ) {
    final facts = <String, ({String name, bool hasAudio})>{};
    if (items is! List<Object?>) return facts;
    for (final item in items) {
      if (item is! Map<String, Object?>) continue;
      final source = item['source'];
      final uri = source is Map<String, Object?> && source['uri'] is String
          ? source['uri']! as String
          : null;
      final metadata = item['metadata'];
      var hasAudio = false;
      if (metadata is Map<String, Object?> &&
          metadata['streams'] is List<Object?>) {
        for (final stream in metadata['streams']! as List<Object?>) {
          if (stream is Map<String, Object?> && stream['kind'] == 'audio') {
            hasAudio = true;
          }
        }
      }
      facts[_string(item, 'id')] = (
        name: uri == null
            ? (source is Map<String, Object?> && source['kind'] == 'scene3d'
                  ? '3D scene'
                  : '')
            : mediaDisplayName(uri),
        hasAudio: hasAudio,
      );
    }
    return facts;
  }

  Map<String, String> _sequenceNamesFromList(Object? sequences) {
    final names = <String, String>{};
    if (sequences is List<Object?>) {
      for (final sequence in sequences) {
        if (sequence is Map<String, Object?> &&
            sequence['id'] is String &&
            sequence['name'] is String) {
          names[sequence['id']! as String] = sequence['name']! as String;
        }
      }
    }
    return names;
  }

  /// Media artifacts are announced on the window's own channel, and the surface does
  /// not carry them yet: `/api/events` writes the three project kinds
  /// (`crates/or_web/src/server.rs:778`) and nothing about a finished preview or
  /// transcript. An empty stream is the honest answer — the page's media rows fall back
  /// to the frame route — and it is a named gap rather than a method that throws in the
  /// middle of opening a project.
  @override
  Stream<ProjectMediaArtifactEvent> watchMediaArtifacts(
    ProjectSessionHandle session,
  ) => const Stream<ProjectMediaArtifactEvent>.empty();

  /// Renames the project through the same command the window sends.
  ///
  /// A refusal is an answer a person can act on ("the project moved on"), not an
  /// exception: the rename field says so and stays editable, which is what the
  /// window's own path does with the same code.
  @override
  Future<ProjectActionResult> rename(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
  ) => _actionFromCommand('project.rename', {'name': name}, session);

  /// Steps the project back one revision.
  @override
  Future<ProjectActionResult> undo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) => _actionFromCommand('history.undo', const {}, session);

  /// Steps it forward again, along the same history.
  @override
  Future<ProjectActionResult> redo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) => _actionFromCommand('history.redo', const {}, session);

  /// Runs one write command and answers it the way the window's actions answer.
  ///
  /// The command channel is generic, so the three write verbs the window's header
  /// and its keyboard shortcuts use cost a command id each rather than a route each.
  ///
  /// A refusal is left to throw. The shell already catches a gateway refusal, clears
  /// the busy flag and asks the one table for the sentence the code owns; a copy here
  /// would be a second voice for the same code, which is the defect
  /// `test/gateway_refusal_surface_test.dart` exists to prevent.
  Future<ProjectActionResult> _actionFromCommand(
    String commandId,
    Map<String, Object?> arguments,
    ProjectSessionHandle session, {
    int schemaVersion = 1,
  }) async {
    final result = await command(
      commandId,
      arguments,
      schemaVersion: schemaVersion,
    );
    final after = result['after_revision'];
    if (after is int) revision = after;
    return ProjectActionResult(succeeded: true, view: _snapshot());
  }

  /// Sends one transcription request through the application contract.
  ///
  /// Start, status and cancel are already application operations on the shared
  /// host. Keeping them there means the page starts the same job queue, against
  /// the same revision check, as the desktop speech panel — there is no second
  /// transcription path for the browser.
  Future<Map<String, Object?>> _transcriptionRequest(
    String operation,
    Map<String, Object?> request,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/query', {
      'kind': 'transcription',
      'request': {'operation': operation, 'request': request},
    });
    final result = answer['result'];
    if (result is! Map<String, Object?>) {
      final code = answer['code'];
      final message = answer['message'];
      if (code is String) {
        throw ProjectGatewayException(
          code,
          message is String ? message : 'the host refused transcription',
        );
      }
      throw const ProjectGatewayException(
        'TRANSCRIPTION_UNREADABLE',
        'the host answered transcription without a result',
      );
    }
    final status = result['status'];
    if (status == 'failure') {
      final body = result['body'];
      if (body is Map<String, Object?>) {
        throw ProjectGatewayException(
          (body['code'] as String?) ?? 'TRANSCRIPTION_FAILED',
          (body['message'] as String?) ??
              'the host could not complete the transcription request',
        );
      }
      throw const ProjectGatewayException(
        'TRANSCRIPTION_FAILED',
        'the host could not complete the transcription request',
      );
    }
    return result;
  }

  Map<String, Object?> _transcriptionJobBody(Map<String, Object?> result) {
    final body = result['body'];
    if (body is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_UNREADABLE',
        'the host did not describe the transcription job',
      );
    }
    return body;
  }

  ProjectTranscriptionJob _transcriptionJobFromBody(Map<String, Object?> body) {
    final completed = body['progress_completed'];
    final total = body['progress_total'];
    return ProjectTranscriptionJob(
      jobId: (body['job_id'] as String?) ?? '',
      state: (body['state'] as String?) ?? 'queued',
      progressCompleted: completed is int ? BigInt.from(completed) : null,
      progressTotal: total is int ? BigInt.from(total) : null,
      failureMessage: body['failure_message'] as String?,
    );
  }

  ProjectTranscriptionModel _transcriptionModelFromJson(
    Map<String, Object?> value,
  ) {
    final size = value['size_bytes'];
    return ProjectTranscriptionModel(
      modelId: (value['model_id'] as String?) ?? '',
      label: (value['label'] as String?) ?? '',
      version: (value['version'] as String?) ?? '',
      license: (value['license'] as String?) ?? '',
      language: (value['language'] as String?) ?? '',
      sizeBytes: size is num ? BigInt.from(size) : BigInt.zero,
      source: (value['source'] as String?) ?? '',
      installed: value['installed'] == true,
      providerAvailable: value['provider_available'] == true,
      active: value['active'] == true,
    );
  }

  Future<ProjectTranscriptionModel> _transcriptionModelAction(
    String path,
    String modelId,
  ) async {
    await ensureAttached();
    final answer = await transport.post(path, {'model_id': modelId});
    final model = answer['model'];
    if (model is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_MODEL_UNREADABLE',
        'the host did not describe the selected speech model',
      );
    }
    return _transcriptionModelFromJson(model);
  }

  @override
  Future<ProjectTranscriptionModel> transcriptionModel(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final answer = await transport.get('/api/transcription/model');
    final model = answer['model'];
    if (model is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_MODEL_UNREADABLE',
        'the host did not describe the active speech model',
      );
    }
    return _transcriptionModelFromJson(model);
  }

  @override
  Future<List<ProjectTranscriptionModel>> transcriptionModels(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
    final answer = await transport.get('/api/transcription/models');
    final raw = answer['models'];
    if (raw is! List) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_MODEL_UNREADABLE',
        'the host did not report its speech models',
      );
    }
    return [
      for (final item in raw)
        if (item is Map<String, Object?>) _transcriptionModelFromJson(item),
    ];
  }

  @override
  Future<ProjectTranscriptionModel> selectTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) => _transcriptionModelAction('/api/transcription/model/select', modelId);

  @override
  Future<ProjectTranscriptionModel> removeTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) => _transcriptionModelAction('/api/transcription/model/remove', modelId);

  @override
  Future<ProjectModelDownload> beginTranscriptionModelDownload(
    ProjectSessionHandle session,
    String modelId,
  ) async {
    await ensureAttached();
    final answer = await transport.post(
      '/api/transcription/model/download/begin',
      {'model_id': modelId},
    );
    final size = answer['size_bytes'];
    return ProjectModelDownload(
      downloadId: (answer['download_id'] as String?) ?? '',
      modelId: (answer['model_id'] as String?) ?? '',
      destination: (answer['destination'] as String?) ?? '',
      source: (answer['source'] as String?) ?? '',
      sizeBytes: size is num ? BigInt.from(size) : BigInt.zero,
      license: (answer['license'] as String?) ?? '',
    );
  }

  @override
  Future<ProjectTranscriptionModel> downloadTranscriptionModelOnHost(
    ProjectSessionHandle session,
    String modelId,
  ) async {
    await ensureAttached();
    final answer = await transport.post(
      '/api/transcription/model/download/host',
      {'model_id': modelId},
    );
    final model = answer['model'];
    if (model is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_MODEL_UNREADABLE',
        'the host did not describe the installed speech model',
      );
    }
    return _transcriptionModelFromJson(model);
  }

  @override
  Future<ProjectTranscriptionModel> finishTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) async {
    await ensureAttached();
    final answer = await transport.post(
      '/api/transcription/model/download/finish',
      {'download_id': downloadId},
    );
    final model = answer['model'];
    if (model is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_MODEL_UNREADABLE',
        'the host did not describe the installed speech model',
      );
    }
    return _transcriptionModelFromJson(model);
  }

  @override
  Future<void> cancelTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) async {
    await ensureAttached();
    await transport.post('/api/transcription/model/download/cancel', {
      'download_id': downloadId,
    });
  }

  @override
  Future<ProjectTranscriptionJob> startTranscription(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) async {
    final result = await _transcriptionRequest('start', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_project_revision': revision,
      'media_id': mediaId,
    });
    return _transcriptionJobFromBody(_transcriptionJobBody(result));
  }

  @override
  Future<ProjectTranscriptionJob> transcriptionJob(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    final result = await _transcriptionRequest('status', {
      'project_id': projectId,
      'project_instance_id': projectInstanceId,
      'job_id': jobId,
    });
    return _transcriptionJobFromBody(_transcriptionJobBody(result));
  }

  @override
  Future<ProjectTranscriptProposal?> transcriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    final Map<String, Object?> answer;
    try {
      answer = await transport.post('/api/transcription/proposal', {
        'job_id': jobId,
      });
    } on ProjectGatewayException catch (error) {
      if (error.code == 'PROPOSAL_UNAVAILABLE') return null;
      rethrow;
    }
    final proposal = answer['proposal'];
    if (proposal is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'TRANSCRIPTION_PROPOSAL_UNREADABLE',
        'the host did not describe the transcript proposal',
      );
    }
    final rawSegments = proposal['segments'];
    final segments = <ProjectTranscriptSegment>[];
    if (rawSegments is List) {
      for (final item in rawSegments) {
        if (item is! Map<String, Object?>) continue;
        final start = item['start_ms'];
        final end = item['end_ms'];
        final text = item['text'];
        final confidence = item['confidence'];
        if (start is! int || end is! int || text is! String) continue;
        segments.add(
          ProjectTranscriptSegment(
            startMs: BigInt.from(start),
            endMs: BigInt.from(end),
            text: text,
            confidence: confidence is num ? confidence.toDouble() : 0.0,
          ),
        );
      }
    }
    final revision = proposal['project_revision'];
    final maxBytes = proposal['max_caption_text_bytes'];
    return ProjectTranscriptProposal(
      projectId: (proposal['project_id'] as String?) ?? '',
      projectRevision: revision is int ? BigInt.from(revision) : BigInt.zero,
      mediaId: (proposal['media_id'] as String?) ?? '',
      mediaSha256: (proposal['media_sha256'] as String?) ?? '',
      providerId: (proposal['provider_id'] as String?) ?? '',
      modelId: (proposal['model_id'] as String?) ?? '',
      modelVersion: (proposal['model_version'] as String?) ?? '',
      modelLicense: (proposal['model_license'] as String?) ?? '',
      language: (proposal['language'] as String?) ?? '',
      maxCaptionTextBytes: maxBytes is int
          ? BigInt.from(maxBytes)
          : BigInt.zero,
      segments: segments,
    );
  }

  @override
  Future<void> clearTranscriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    await transport.post('/api/transcription/proposal/clear', {
      'job_id': jobId,
    });
  }

  @override
  Future<void> cancelTranscription(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await _transcriptionRequest('cancel', {
      'project_id': projectId,
      'project_instance_id': projectInstanceId,
      'job_id': jobId,
    });
  }

  /// Imports one host file into the open project.
  ///
  /// The page can upload bytes, but narration written by the host is already a
  /// path on the same machine. Importing it by path keeps the file in place and
  /// runs the same probe and `media.add` command the window runs. The revision
  /// and dirty flag come from the host's summary because the import answer is
  /// about a file, not about a project revision.
  @override
  Future<Uint8List> previewScene3d(
    ProjectSessionHandle session,
    String sceneJson, {
    required int timeMs,
    int width = 640,
    int height = 360,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/3d/scene/preview', {
      'scene': sceneJson,
      'time_ms': timeMs,
      'width': width,
      'height': height,
    });
    final encoded = answer['png_base64'];
    if (encoded is! String || encoded.isEmpty) {
      throw const ProjectGatewayException(
        'SCENE3D_PREVIEW_FAILED',
        'the host answered without a 3D preview frame',
      );
    }
    return base64Decode(encoded);
  }

  @override
  Future<ProjectScene3dAddResult> addScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String sceneJson,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/3d/scene/add', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_revision': current.revision.toInt(),
      'scene': sceneJson,
    });
    if (answer['succeeded'] != true) {
      return ProjectScene3dAddResult(
        mediaId: '',
        result: ProjectActionResult(
          succeeded: false,
          errorCode: (answer['error_code'] as String?) ?? 'SCENE3D_ADD_FAILED',
          message:
              (answer['message'] as String?) ?? 'the host refused the 3D scene',
        ),
      );
    }
    final view = await _refreshSummary();
    return ProjectScene3dAddResult(
      mediaId: (answer['media_id'] as String?) ?? '',
      result: ProjectActionResult(
        succeeded: true,
        message: (answer['message'] as String?) ?? '',
        view: view,
      ),
    );
  }

  @override
  Future<ProjectActionResult> updateScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String sceneJson,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/3d/scene/update', {
      'project_id': current.projectId,
      'project_instance_id': current.projectInstanceId,
      'expected_revision': current.revision.toInt(),
      'media_id': mediaId,
      'scene': sceneJson,
    });
    if (answer['succeeded'] != true) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: (answer['error_code'] as String?) ?? 'SCENE3D_UPDATE_FAILED',
        message:
            (answer['message'] as String?) ??
            'the host refused the 3D scene update',
      );
    }
    final view = await _refreshSummary();
    return ProjectActionResult(
      succeeded: true,
      message: (answer['message'] as String?) ?? '',
      view: view,
    );
  }

  @override
  Future<ProjectActionResult> importMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String source,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/import', {'path': source});
    final refreshed = await _refreshSummary();
    return ProjectActionResult(
      succeeded: answer['succeeded'] == true,
      errorCode: (answer['error_code'] as String?) ?? '',
      message: (answer['message'] as String?) ?? '',
      view: refreshed,
    );
  }

  /// Applies reviewed caption cues as one caption track in one command.
  ///
  /// The core owns the track/clip construction, so this builds the SAME command
  /// payload the window's bridge builds and lets the engine validate every cue,
  /// the caption track pair and the project revision. Empty lines are skipped
  /// before sending, as the bridge does, and an empty result is refused before
  /// any project change is attempted.
  @override
  Future<ProjectActionResult> importReviewedTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<ProjectCaptionCue> cues,
  ) async {
    final clips = <Map<String, Object?>>[];
    for (final cue in cues) {
      final text = cue.text.trim();
      if (text.isEmpty) continue;
      if (cue.endMs <= cue.startMs) {
        return const ProjectActionResult(
          succeeded: false,
          errorCode: 'CAPTION_TIMING_INVALID',
          message: 'A caption must end after it starts.',
        );
      }
      final start = ProjectRationalTime(cue.startMs, 1000);
      final duration = ProjectRationalTime(cue.endMs - cue.startMs, 1000);
      clips.add({
        'clip_id': uuidV4(),
        'timeline_start': _timeArguments(start),
        'timeline_duration': _timeArguments(duration),
        'content': _contentArguments({
          'type': 'caption',
          'text': text,
          'formatting': _formattingArguments(
            ProjectTextFormatting.captionDefaults,
          ),
        }),
        'settings': _settingsArguments(const {
          'kind': 'visual',
        }, _visualDefaultSettings),
      });
    }
    if (clips.isEmpty) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'CAPTION_FILE_EMPTY',
        message: 'At least one caption must contain text.',
      );
    }
    return _actionFromCommand('timeline.captions.import', {
      'track_id': uuidV4(),
      'clips': clips,
    }, session);
  }

  /// Imports one file the page read from the person's own disk.
  ///
  /// The bytes go to the host, which writes them beside the project and runs
  /// the same probe and `media.add` the window runs. The revision is refreshed
  /// from the host rather than inferred from the upload: the import is a
  /// command, and the host is the only authority on what revision it produced.
  @override
  Future<ProjectActionResult> importUploadedMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
    Uint8List bytes,
  ) async {
    if (transport is! RemoteUploadTransport) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'WEB_IMPORT_UNSUPPORTED',
        message: 'This surface cannot receive a file.',
      );
    }
    final carrier = transport as RemoteUploadTransport;
    await ensureAttached();
    final answer = await carrier.postBytes(
      '/api/media/upload?name=${Uri.encodeQueryComponent(name)}',
      bytes,
    );
    final succeeded = answer['succeeded'] == true;
    final refreshed = await _refreshSummary();
    return ProjectActionResult(
      succeeded: succeeded,
      errorCode: (answer['error_code'] as String?) ?? '',
      message: (answer['message'] as String?) ?? '',
      view: refreshed,
    );
  }

  /// Stores a browser take on the host without importing it yet.
  @override
  Future<WebStagedUpload> stageUploadedMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
    Uint8List bytes,
  ) async {
    if (transport is! RemoteUploadTransport) {
      return const WebStagedUpload(
        result: ProjectActionResult(
          succeeded: false,
          errorCode: 'WEB_IMPORT_UNSUPPORTED',
          message: 'This surface cannot receive a file.',
        ),
      );
    }
    final carrier = transport as RemoteUploadTransport;
    await ensureAttached();
    final answer = await carrier.postBytes(
      '/api/media/upload?name=${Uri.encodeQueryComponent(name)}&stage=1',
      bytes,
    );
    final succeeded = answer['succeeded'] == true;
    return WebStagedUpload(
      result: ProjectActionResult(
        succeeded: succeeded,
        errorCode: (answer['error_code'] as String?) ?? '',
        message: (answer['message'] as String?) ?? '',
      ),
      source: succeeded ? (answer['source'] as String?) ?? '' : '',
    );
  }

  /// Reads the host's summary query and adopts what it says.
  ///
  /// Every write route in this gateway updates the revision from its own answer;
  /// an upload's answer is about a file, so the revision comes from the one
  /// question that owns it.
  Future<ProjectReadModel> _refreshSummary() async {
    final result = await query('project.summary');
    final freshRevision = result['project_revision'];
    if (freshRevision is int) revision = freshRevision;
    final reportedDirty = result['dirty'];
    if (reportedDirty is bool) dirty = reportedDirty;
    final reportedName = result['name'];
    if (reportedName is String) name = reportedName;
    return _snapshot();
  }

  /// The host converts the cut to OTIO and the page saves the text.
  ///
  /// No file is written on the host: a browser downloads what it asked for, and
  /// the host's disk is not touched by a read-only conversion.
  @override
  Future<ProjectOtioExport> exportOtio(ProjectSessionHandle session) async {
    await ensureAttached();
    final answer = await transport.post('/api/otio/export', const {});
    final json = answer['json'];
    if (json is! String) {
      throw const ProjectGatewayException(
        'WEB_BAD_ANSWER',
        'the host answered without a timeline',
      );
    }
    final skipped = answer['skipped'];
    return ProjectOtioExport(
      json: json,
      clips: (answer['clips'] as int?) ?? 0,
      gaps: (answer['gaps'] as int?) ?? 0,
      complete: answer['complete'] == true,
      skipped: [
        if (skipped is List)
          for (final entry in skipped)
            if (entry is Map<String, Object?>) ...[
              ProjectOtioSkipped(
                track: '${entry['track']}',
                content: '${entry['content']}',
              ),
            ],
      ],
    );
  }

  /// The host reads and resolves an OpenTimelineIO file from its own disk; the
  /// page only names the path.
  @override
  Future<ProjectOtioImport> importOtio(
    ProjectSessionHandle session,
    String path,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/otio/import', {'path': path});
    final imported = ProjectOtioImport(
      tracks: _integer(answer, 'tracks'),
      clips: _integer(answer, 'clips'),
      skipped: _integer(answer, 'skipped'),
      unresolved: [
        if (answer['unresolved'] case final List items)
          for (final item in items)
            if (item is String) item,
      ],
      mismatched: [
        if (answer['mismatched'] case final List items)
          for (final item in items)
            if (item is String) item,
      ],
    );
    await _refreshSummary();
    return imported;
  }

  /// Asks the window's cache for the picture a library row draws.
  ///
  /// The host makes the thumbnail and answers with the key its bytes are read
  /// with; the page never learns where the cache lives. A host with no cache (a
  /// build without FFmpeg) answers a failure code, which the row shows as the
  /// same `CACHE_UNAVAILABLE` the window would.
  @override
  Future<ProjectMediaArtifactRequest> requestMediaThumbnail(
    ProjectSessionHandle session,
    String mediaId,
  ) => _requestMediaArtifact(
    session,
    mediaId,
    ProjectMediaArtifactKind.thumbnail,
  );

  @override
  Future<ProjectMediaArtifactRequest> requestMediaWaveform(
    ProjectSessionHandle session,
    String mediaId,
  ) => _requestMediaArtifact(
    session,
    mediaId,
    ProjectMediaArtifactKind.waveform,
  );

  Future<ProjectMediaArtifactRequest> _requestMediaArtifact(
    ProjectSessionHandle session,
    String mediaId,
    ProjectMediaArtifactKind kind,
  ) async {
    await ensureAttached();
    final answer = await transport.post('/api/media/artifact', {
      'kind': kind == ProjectMediaArtifactKind.waveform
          ? 'waveform'
          : 'thumbnail',
      'media_id': mediaId,
    });
    final state = switch (answer['state']) {
      'ready' => ProjectMediaArtifactRequestState.ready,
      'queued' => ProjectMediaArtifactRequestState.queued,
      'running' => ProjectMediaArtifactRequestState.running,
      'not_applicable' => ProjectMediaArtifactRequestState.notApplicable,
      _ => ProjectMediaArtifactRequestState.failed,
    };
    final cacheKey = answer['cache_key'];
    final errorCode = answer['error_code'];
    final message = answer['message'];
    return ProjectMediaArtifactRequest(
      mediaId: mediaId,
      kind: kind,
      state: state,
      cacheKey: cacheKey is String ? cacheKey : null,
      errorCode: errorCode is String ? errorCode : null,
      message: message is String ? message : null,
    );
  }

  /// The bytes of a finished thumbnail or waveform.
  @override
  Future<ProjectMediaArtifact?> readMediaArtifact(
    ProjectSessionHandle session, {
    required ProjectMediaArtifactKind kind,
    required String cacheKey,
  }) async {
    await ensureAttached();
    final binary = transport;
    if (binary is! RemoteBinaryTransport) {
      throw const ProjectGatewayException(
        'WEB_ARTIFACT_UNREADABLE',
        'this transport cannot carry a picture',
      );
    }
    final lowData = webLowDataMode().enabled;
    final kindName = kind == ProjectMediaArtifactKind.waveform
        ? 'waveform'
        : 'thumbnail';
    final path =
        '/api/media/artifact?kind=$kindName&key=$cacheKey'
        '${lowData && kindName == 'thumbnail' ? '&format=webp&low_data=1' : ''}';
    final mimeType = lowData && kindName == 'thumbnail'
        ? 'image/webp'
        : 'image/png';
    final cache = webMediaCache();
    final cacheKeyName =
        'artifact:$kindName:$cacheKey:${lowData ? 'low' : 'std'}';
    final cached = await cache.get(cacheKeyName);
    if (cached != null) {
      return ProjectMediaArtifact(bytes: cached, mimeType: mimeType);
    }
    try {
      final bytes = await (binary as RemoteBinaryTransport).getBytes(path);
      unawaited(cache.put(cacheKeyName, bytes, mimeType: mimeType));
      return ProjectMediaArtifact(bytes: bytes, mimeType: mimeType);
    } on ProjectGatewayException catch (error) {
      // A key the cache has since evicted is "not there yet", which the window
      // expresses as null rather than as a failure of the row.
      if (error.code == 'WEB_HTTP_404') return null;
      rethrow;
    }
  }

  /// The summary the window shows, from the answer the handshake already read.
  ///
  /// [ProjectReadModel.descriptorPath] is empty: it is the host's path for the
  /// file, and every surface that displays it already asks whether it is empty.
  /// The model the gateway already knows, without another round trip.
  ///
  /// Write answers carry the revision (and a save/checkpoint the dirty flag), so
  /// an internal caller must not re-read `/api/session` after them: a mocked handshake
  /// would overwrite the answer the host just gave. [summary] still refreshes for a
  /// caller that needs the host's current truth.
  ProjectReadModel _snapshot() => ProjectReadModel(
    projectId: projectId,
    projectInstanceId: projectInstanceId,
    revision: BigInt.from(revision),
    name: name,
    dirty: dirty,
    descriptorPath: '',
  );

  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle session) async {
    if (session is RemoteProjectSession && session.id.isNotEmpty) {
      await activate(session);
    }
    await ensureAttached();
    await _refreshSession();
    return _snapshot();
  }

  /// Arguments as JSON can carry them.
  ///
  /// A time is a `BigInt` numerator in the window's model because a project's revision and
  /// a frame's numerator can exceed a 32-bit int, and `dart:convert` refuses a `BigInt`
  /// outright — `JsonUnsupportedObjectError`, at send time, on a page where the map had
  /// already been built and asserted. The conversion lives here, at the one door every
  /// command and query goes through, so no caller can forget it and no lane that only
  /// inspects the map can pass while the wire would fail.
  Map<String, Object?> _wire(Map<String, Object?> arguments) => {
    for (final entry in arguments.entries) entry.key: _wireValue(entry.value),
  };

  Object? _wireValue(Object? value) => switch (value) {
    final BigInt number => number.toInt(),
    final Map<String, Object?> map => _wire(map),
    final List<Object?> list => [for (final item in list) _wireValue(item)],
    _ => value,
  };

  @visibleForTesting
  Future<Map<String, Object?>> query(
    String queryId, [
    Map<String, Object?> arguments = const {},
    int schemaVersion = 1,
  ]) async {
    await ensureAttached();
    final wireArguments = _wire(arguments);
    final key =
        '$projectId/$projectInstanceId/$schemaVersion/$queryId/${jsonEncode(wireArguments)}';
    final existing = _inflightQueries[key];
    if (existing != null) return existing;
    final future = () async {
      final answer = await transport.post('/api/query', {
        'kind': 'query',
        'request': {
          'query_id': queryId,
          'schema_version': schemaVersion,
          'project_id': projectId,
          'project_instance_id': projectInstanceId,
          'arguments': wireArguments,
        },
      });
      return _resultOf(answer, queryId) ?? (throw _missingAnswer(queryId));
    }();
    _inflightQueries[key] = future;
    try {
      return await future;
    } finally {
      if (identical(_inflightQueries[key], future)) {
        _inflightQueries.remove(key);
      }
    }
  }

  /// Runs one command against the revision the host last reported.
  ///
  /// The answer carries the revision the command produced, so the next command
  /// does not have to ask for it again: a browser that guessed would be refused
  /// as stale after its own first edit.
  @visibleForTesting
  Future<Map<String, Object?>> command(
    String commandId,
    Map<String, Object?> arguments, {
    int schemaVersion = 1,
  }) async {
    await ensureAttached();
    final answer = await transport.post('/api/command', {
      'kind': 'command',
      'request': {
        'command_id': commandId,
        'schema_version': schemaVersion,
        'project_id': projectId,
        'project_instance_id': projectInstanceId,
        'expected_project_revision': revision,
        'arguments': _wire(arguments),
      },
    });
    final result =
        _resultOf(answer, commandId) ?? (throw _missingAnswer(commandId));
    final after = result['after_revision'];
    if (after is int) revision = after;
    _rememberCurrent();
    return result;
  }

  Map<String, Object?>? _resultOf(Map<String, Object?> answer, String id) {
    final result = answer['result'];
    if (result is Map<String, Object?>) return result;
    // A refusal arrives as `{"kind": "error", "code": ..., "message": ...}` or as a
    // bare `{"code": ..., "message": ...}`; both are the host saying no in words a
    // person can read, so they are raised as they are rather than rewritten.
    final code = answer['code'];
    final message = answer['message'];
    if (code is String) {
      throw ProjectGatewayException(
        code,
        message is String ? message : 'the host refused $id',
      );
    }
    return null;
  }

  ProjectGatewayException _missingAnswer(String id) => ProjectGatewayException(
    'REMOTE_NO_RESULT',
    'the host answered $id without a result',
  );

  /// Reads whether the host has an unsaved-work checkpoint for [path].
  @override
  Future<ProjectRecoveryInspection> inspectRecovery(String projectPath) async {
    final answer = await transport.get(
      '/api/recovery?path=${Uri.encodeQueryComponent(projectPath)}',
    );
    return _recoveryInspection(answer);
  }

  /// Applies the checkpoint the host holds for [path].
  @override
  Future<ProjectRecoveryActionResult> applyRecovery(String projectPath) async {
    final answer = await transport.post('/api/recovery/apply', {
      'path': projectPath,
    });
    return _recoveryAction(answer);
  }

  /// Discards the checkpoint the host holds for [path].
  @override
  Future<ProjectRecoveryActionResult> discardRecovery(
    String projectPath,
  ) async {
    final answer = await transport.post('/api/recovery/discard', {
      'path': projectPath,
    });
    return _recoveryAction(answer);
  }

  ProjectRecoveryInspection _recoveryInspection(Map<String, Object?> answer) {
    final kind = switch (answer['status']) {
      'candidate' => ProjectRecoveryKind.candidate,
      'stale' => ProjectRecoveryKind.stale,
      'conflict' => ProjectRecoveryKind.conflict,
      'invalid' => ProjectRecoveryKind.invalid,
      _ => ProjectRecoveryKind.none,
    };
    int number(String key) => answer[key] is int ? answer[key]! as int : 0;
    String text(String key) =>
        answer[key] is String ? answer[key]! as String : '';
    return ProjectRecoveryInspection(
      kind: kind,
      projectId: text('project_id'),
      baseRevision: BigInt.from(number('base_revision')),
      recoveryRevision: BigInt.from(number('recovery_revision')),
      recoveryName: text('recovery_name'),
      conflictReason: text('conflict_reason'),
      message: text('message'),
    );
  }

  List<LocalTtsEngineInfo> _localEnginesFrom(Map<String, Object?> answer) {
    final raw = answer['engines'];
    if (raw is! List) {
      throw const ProjectGatewayException(
        'WEB_LOCAL_ENGINES_UNREADABLE',
        'the host did not describe its local speech engines',
      );
    }
    final engines = <LocalTtsEngineInfo>[];
    for (final item in raw) {
      if (item is! Map<String, Object?>) continue;
      engines.add(LocalTtsEngineInfo.fromJson(item));
    }
    return engines;
  }

  @override
  Future<List<LocalTtsEngineInfo>> fetchLocalTtsEngines() async =>
      _localEnginesFrom(await transport.get('/api/tts/engines'));

  @override
  Future<List<LocalTtsEngineInfo>> installLocalTtsEngine(
    String engineId,
  ) async => _localEnginesFrom(
    await transport.post('/api/tts/engine/install', {'engine': engineId}),
  );

  @override
  Future<List<LocalTtsEngineInfo>> startLocalTtsEngine(
    String engineId, {
    String command = '',
  }) async => _localEnginesFrom(
    await transport.post('/api/tts/engine/start', {
      'engine': engineId,
      if (command.isNotEmpty) 'command': command,
    }),
  );

  @override
  Future<List<LocalTtsEngineInfo>> stopLocalTtsEngine(String engineId) async =>
      _localEnginesFrom(
        await transport.post('/api/tts/engine/stop', {'engine': engineId}),
      );

  @override
  Future<String> enrollLocalTtsVoice({
    required String engineId,
    required String name,
    required String filename,
    required Uint8List clip,
    bool denoise = true,
  }) async {
    final query = Uri(
      queryParameters: {
        'engine': engineId,
        'name': name,
        'filename': filename,
        'denoise': denoise ? 'true' : 'false',
      },
    ).query;
    if (transport is! RemoteUploadTransport) {
      throw const ProjectGatewayException(
        'WEB_UPLOAD_UNSUPPORTED',
        'this surface cannot receive a reference clip',
      );
    }
    final answer = await (transport as RemoteUploadTransport).postBytes(
      '/api/tts/voices/enroll?$query',
      clip,
    );
    final id = answer['id'];
    if (id is! String || id.trim().isEmpty) {
      throw const ProjectGatewayException(
        'WEB_LOCAL_ENROLL_UNREADABLE',
        'the host did not name the enrolled voice',
      );
    }
    return id;
  }

  ProjectRecoveryActionResult _recoveryAction(Map<String, Object?> answer) =>
      ProjectRecoveryActionResult(
        succeeded: answer['succeeded'] == true,
        changed: answer['changed'] == true,
        message: answer['message'] is String
            ? answer['message']! as String
            : '',
      );

  @override
  dynamic noSuchMethod(Invocation invocation) {
    throw UnsupportedError(
      '${invocation.memberName} is not routed to the host yet: the browser reuses '
      'the desktop UI, and the remaining gateway methods are the work left in '
      'docs/architecture/remote-web-shares-the-window.md',
    );
  }
}
