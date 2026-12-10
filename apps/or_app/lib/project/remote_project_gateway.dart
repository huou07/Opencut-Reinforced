import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/foundation.dart' show visibleForTesting;

import '../screens/editor_media_preview.dart' show mediaDisplayName;
import '../support/uuid_v4.dart';
import '../support/web_surface_origin.dart';
import 'project_gateway.dart';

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
class RemoteProjectSession implements ProjectSessionHandle {
  const RemoteProjectSession(this.gateway);

  final RemoteProjectGateway gateway;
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
class RemoteProjectGateway implements ProjectGateway {
  RemoteProjectGateway({
    required this.transport,
    this.projectId = '',
    this.projectInstanceId = '',
    this.revision = 0,
    this.name = '',
    this.dirty = false,
  });

  final RemoteProjectTransport transport;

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

  /// Whether the host has unsaved changes, as `/api/session` reports it (the
  /// surface adds `dirty` beside the flattened summary).
  bool dirty;

  /// Whether the handshake has run.
  bool get attached => projectId.isNotEmpty;

  Future<void>? _attaching;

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
      final session = await transport.get('/api/session');
      final project = session['project_id'];
      final instance = session['project_instance_id'];
      final revision0 = session['project_revision'];
      if (project is! String || instance is! String || revision0 is! int) {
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
      final reportedDirty = session['dirty'];
      if (reportedDirty is bool) dirty = reportedDirty;
    } catch (_) {
      _attaching = null;
      rethrow;
    }
  }

  /// The host has the project open, so "opening" is attaching to it.
  ///
  /// [path] is the location the host used; a browser cannot open a path of its
  /// own, so the argument is accepted for the interface's sake and not used to
  /// reach the file system.
  @override
  Future<ProjectSessionHandle> openProject(String path) async {
    await ensureAttached();
    return RemoteProjectSession(this);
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
    return [
      for (final entry in value)
        if (entry is Map<String, Object?>)
          ProjectTrackEffect(
            id: _string(entry, 'kind'),
            amountMilli: _parameters(entry)['amount_milli'] is int
                ? _parameters(entry)['amount_milli']! as int
                : null,
            radiusMilli: _parameters(entry)['radius_milli'] is int
                ? _parameters(entry)['radius_milli']! as int
                : null,
            levels: _parameters(entry)['levels'] is int
                ? _parameters(entry)['levels']! as int
                : null,
            parameters: _parameters(entry),
          ),
    ];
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
      'limit': limit,
    }, 2);
    final page = result['timeline_clip_page_v2'];
    if (page is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'WEB_CLIPS_UNREADABLE',
        'the host did not page that track\'s clips',
      );
    }
    _takeRevision(result);
    final items = page['items'];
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
        if (items is List<Object?>)
          for (final value in items)
            if (value is Map<String, Object?>) _clip(value),
      ],
      totalCount: _integer(page, 'total_count', fallback: 0),
      offset: _integer(page, 'offset', fallback: offset),
      limit: _integer(page, 'limit', fallback: limit),
      nextOffset: page['next_offset'] is int
          ? page['next_offset']! as int
          : null,
    );
  }

  ProjectTimelineClip _clip(Map<String, Object?> value) {
    final content = value['content'];
    final contentMap = content is Map<String, Object?>
        ? content
        : const <String, Object?>{};
    final kind = contentMap['type'];
    return ProjectTimelineClip(
      clipId: _string(value, 'clip_id'),
      contentKind: _contentKind(kind is String ? kind : 'media'),
      timelineStart: _rational(value['timeline_start']),
      timelineDuration: _rational(value['timeline_duration']),
      sourceStart: _rationalOrNull(
        contentMap['source_range'] is Map<String, Object?>
            ? (contentMap['source_range']! as Map<String, Object?>)['start']
            : null,
      ),
      mediaId: contentMap['media_id'] is String
          ? contentMap['media_id']! as String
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
      'limit': limit,
      if (query != null && query.isNotEmpty) 'query': query,
    });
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
    return ProjectMediaItem(
      mediaId: _string(value, 'id'),
      sourceUri: _string(sourceMap, 'uri'),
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
    );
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
    // `_wire` for the same reason every command uses it: a `ProjectRationalTime` carries a
    // `BigInt`, and `dart:convert` refuses one. A seek is the verb that would have thrown.
    return _previewStateFrom(
      await transport.post('/api/preview/transport', _wire(body)),
    );
  }

  @override
  Future<ProjectPreviewState> previewPlay(ProjectSessionHandle session) =>
      _driveTransport(const {'action': 'play'});

  @override
  Future<ProjectPreviewState> previewPause(ProjectSessionHandle session) =>
      _driveTransport(const {'action': 'pause'});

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
  }) async {
    final answer = await transport.get(
      '/api/export/size-bound'
      '?profile=${Uri.encodeQueryComponent(profile)}'
      '&width=$width'
      '&height=$height'
      '&quality=${Uri.encodeQueryComponent(quality)}'
      '&frames=$frames'
      '&frame_rate_numerator=$frameRateNumerator'
      '&frame_rate_denominator=$frameRateDenominator',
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

  Future<ProjectExportJob> _exportJob(
    String path,
    String operation,
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await ensureAttached();
    final answer = await transport.post(path, {
      'kind': 'export',
      'request': {
        'operation': operation,
        'request': {
          'project_id': projectId,
          'project_instance_id': projectInstanceId,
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
    return ProjectActionResult(succeeded: true, view: await summary(session));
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
        'limit': 200,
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
    await ensureAttached();
    final answer = await transport.post('/api/close', {
      'discard_unsaved': discardUnsaved,
      'discard_recovery_checkpoint': discardRecoveryCheckpoint,
    });
    if (answer['closed'] == true) return;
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
    final facts = <String, ({String name, bool hasAudio})>{};
    var offset = 0;
    while (true) {
      final result = await query('media.list', {
        'offset': offset,
        'limit': 200,
      });
      final page = result['media_page'];
      if (page is! Map<String, Object?>) return facts;
      final items = page['items'];
      if (items is List<Object?>) {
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
            name: uri == null ? '' : mediaDisplayName(uri),
            hasAudio: hasAudio,
          );
        }
      }
      final next = page['next_offset'];
      if (next is! int || next <= offset) return facts;
      offset = next;
    }
  }

  /// The project's sequence names, keyed by id.
  Future<Map<String, String>> _sequenceNames() async {
    final names = <String, String>{};
    final result = await query('project.sequences');
    final sequences = result['project_sequences'];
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

  /// An exact time as the core's argument struct reads it.
  ///
  /// `RationalTimeArguments` is `{numerator, denominator}` with `deny_unknown_fields`, so one
  /// extra key is a refusal rather than something ignored.
  Map<String, Object?> _timeArguments(ProjectRationalTime time) => {
    'numerator': time.numerator,
    'denominator': time.denominator,
  };

  /// Saves the project on the host, and reports the revision the save produced.
  ///
  /// The window's save and the page's save are the same save: `/api/save` runs
  /// `host.save()` on the one open project, so a page cannot write a second copy
  /// beside the file the window is editing.
  @override
  Future<ProjectActionResult> save(ProjectSessionHandle session) async {
    await ensureAttached();
    final answer = await transport.post('/api/save', const {});
    final revision = answer['project_revision'];
    if (revision is int) this.revision = revision;
    if (answer['status'] == 'saved') {
      // A save is what clears the dirty flag; leaving the handshake's copy in place
      // would have the page report unsaved work it just saved.
      dirty = false;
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
    return ProjectActionResult(succeeded: true, view: await summary(session));
  }

  /// Writes the host's autosave checkpoint, which is what the window's timer does.
  @override
  Future<ProjectActionResult> autosaveCheckpoint(
    ProjectSessionHandle session,
  ) async {
    await ensureAttached();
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
    if (dirty is bool) this.dirty = dirty;
    return ProjectActionResult(succeeded: true, view: await summary(session));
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
  /// The window's viewer ticks this every 16 ms; over the surface it is a read of
  /// `/api/preview/state`, which is what the host publishes when its own runtime
  /// advances. A page therefore follows the window's playhead rather than owning a
  /// second one — two clocks on one project is how a browser and a window come to
  /// disagree about where the edit is.
  ///
  /// Two floors keep that from becoming a poll: one read in flight at a time, and at
  /// most one read per [_previewStateInterval]. Measured on Debian 13 before them —
  /// 16 ms ticks, uncompressed — **122 reads in 2 s** of pumped frames, each an HTTP
  /// request the host answers on one thread, for a playhead the window's runtime only
  /// advances when it renders.
  @override
  Future<ProjectPreviewState> previewTick(ProjectSessionHandle session) async {
    final inFlight = _previewInFlight;
    if (inFlight != null) return inFlight;
    final cached = _lastPreviewState;
    final readAt = _lastPreviewAt;
    if (cached != null &&
        readAt != null &&
        now().difference(readAt) < _previewStateInterval) {
      return cached;
    }
    final read = previewState(session).then((state) {
      _lastPreviewState = state;
      _lastPreviewAt = now();
      return state;
    });
    _previewInFlight = read;
    try {
      return await read;
    } finally {
      _previewInFlight = null;
    }
  }

  /// The shortest gap between two reads of the host's transport.
  ///
  /// 32 ms is exactly two ticks of the window's 16 ms clock: a floor of 33 ms measured
  /// here turned into 48 ms in practice, because a tick that lands one microsecond early
  /// is served from the cache and the next one is the third tick — 20 reads a second
  /// rather than 30 (measured in `test/remote_preview_tick_test.dart`).
  static const Duration _previewStateInterval = Duration(milliseconds: 32);

  Future<ProjectPreviewState>? _previewInFlight;
  ProjectPreviewState? _lastPreviewState;
  DateTime? _lastPreviewAt;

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
  Future<Uint8List> previewFramePng(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
  }) async {
    await ensureAttached();
    final binary = transport;
    if (binary is! RemoteBinaryTransport) {
      throw const ProjectGatewayException(
        'WEB_FRAME_UNREADABLE',
        'this transport cannot carry a picture',
      );
    }
    return (binary as RemoteBinaryTransport).getBytes(
      '/api/preview/frame?numerator=${position.numerator}'
      '&denominator=${position.denominator}&max_width=$maxWidth',
    );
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
      'limit': limit,
    });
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
    return ProjectActionResult(succeeded: true, view: await summary(session));
  }

  /// The summary the window shows, from the answer the handshake already read.
  ///
  /// [ProjectReadModel.descriptorPath] is empty: it is the host's path for the
  /// file, and every surface that displays it already asks whether it is empty.
  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle session) async {
    await ensureAttached();
    return ProjectReadModel(
      projectId: projectId,
      projectInstanceId: projectInstanceId,
      revision: BigInt.from(revision),
      name: name,
      dirty: dirty,
      descriptorPath: '',
    );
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
    final answer = await transport.post('/api/query', {
      'kind': 'query',
      'request': {
        'query_id': queryId,
        'schema_version': schemaVersion,
        'project_id': projectId,
        'project_instance_id': projectInstanceId,
        'arguments': _wire(arguments),
      },
    });
    return _resultOf(answer, queryId) ?? (throw _missingAnswer(queryId));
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

  @override
  dynamic noSuchMethod(Invocation invocation) {
    throw UnsupportedError(
      '${invocation.memberName} is not routed to the host yet: the browser reuses '
      'the desktop UI, and the remaining gateway methods are the work left in '
      'docs/architecture/remote-web-shares-the-window.md',
    );
  }
}
