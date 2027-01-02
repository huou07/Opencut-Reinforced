import 'dart:math' as math;
import 'dart:typed_data';

import 'export_profile.dart';
import 'project_error_message.dart';
import 'track_effect_fields.dart';
import '../support/file_name.dart';
import '../support/web_preview_cache.dart';

abstract interface class ProjectSessionHandle {}

/// Optional preview capability for surfaces that measure frame scopes.
///
/// Scopes cost a full-frame pass and worker threads per rendered frame, so the
/// viewer turns them on only while the Scopes tool is open. The browser route
/// does not carry scopes and its gateway does not implement this interface.
/// A host that can download and install a speech model itself.
///
/// The desktop reads the model bytes over its own `HttpClient` into the host
/// path. A browser cannot write that path, so it asks the host to run the same
/// begin/verify/finish download and waits for the installed model.
abstract interface class TranscriptionModelHostDownloadGateway {
  Future<ProjectTranscriptionModel> downloadTranscriptionModelOnHost(
    ProjectSessionHandle session,
    String modelId,
  );
}

abstract interface class ProjectPreviewScopesGateway {
  Future<ProjectPreviewState> previewSetScopes(
    ProjectSessionHandle session, {
    required bool enabled,
  });
}

/// One entry in the bundled asset catalogue, as the library draws it.
///
/// The panel reads this rather than a hand-written list, so an asset added to the
/// catalogue appears without a second edit — and a licence changed in the
/// catalogue is described by the catalogue.
/// One clip that renders differently between a delivery and the project now.
///
/// A clip id and a kind rather than a boolean: "the output looks different" is what a
/// person already suspects, and what they cannot work out alone is WHICH clip moved.
class DeliveryDifference {
  const DeliveryDifference({
    required this.clipId,
    required this.kind,
    required this.track,
    required this.clip,
  });

  final String clipId;

  /// `changed`, `added` or `removed` — the receipt's own words.
  final String kind;
  final int track;
  final int clip;

  /// What happened to the clip, in a sentence.
  ///
  /// `changed` rather than `settings`, because the engine's digest covers what a clip SAYS
  /// as well as how it is drawn: rewriting a title changes no setting and every pixel. The
  /// old label named one of two causes, and the sentence a person read claimed the settings
  /// had moved when the words had.
  String get sentence => switch (kind) {
    'changed' => 'it changed since the delivery',
    'added' => 'it was not in the delivered file',
    'removed' => 'it is no longer in this project',
    _ => 'it changed',
  };

  @override
  bool operator ==(Object other) =>
      other is DeliveryDifference &&
      other.clipId == clipId &&
      other.kind == kind &&
      other.track == track &&
      other.clip == clip;

  @override
  int get hashCode => Object.hash(clipId, kind, track, clip);
}

/// What a delivered file was rendered with, and whether this project still agrees.
///
/// [compared] is separate from "no differences" on purpose: a receipt opened after the
/// host closed still has the file's own facts, and an empty difference list there would
/// claim an agreement nobody checked. [belongsToThisProject] is separate for the same
/// reason — a receipt written for another project has no differences either, because
/// comparing two unrelated files is not a comparison.
class DeliveryReceipt {
  const DeliveryReceipt({
    required this.path,
    required this.sidecar,
    required this.clips,
    required this.digest,
    required this.currentDigest,
    required this.belongsToThisProject,
    required this.compared,
    required this.differences,
    this.sequenceDifferences = const [],
    this.codec = '',
    this.width = 0,
    this.height = 0,
    this.frameRateNumerator = 0,
    this.frameRateDenominator = 0,
    this.encoder = '',
    this.videoQuality = '',
    this.bitDepth = 0,
    this.audioCodec = '',
    this.audioBitrateBps = 0,
    this.audioSampleRate = 0,
    this.audioBitDepth = '',
    this.audioChannels = 0,
    this.proresProfile = '',
    this.videoBitrateBps = 0,
    this.videoCrf,
    this.encodePreset,
  });

  /// The delivered file or sequence folder the receipt sits beside.
  final String path;

  /// The sidecar that was read, so a person can open it themselves.
  final String sidecar;
  final int clips;

  /// The digest the delivered file recorded.
  final String digest;

  /// The digest this project resolves to now, or empty when nothing compared.
  final String currentDigest;
  final bool belongsToThisProject;
  final bool compared;
  final List<DeliveryDifference> differences;

  /// Which EXPOSURE settings moved, as names (`shutter`, `canvas`).
  ///
  /// Kept apart from [differences] because it answers a separate question: every
  /// clip can be unchanged while the shutter that gathered each frame's light, or
  /// the canvas every clip was scaled into, moved — and neither belongs to a clip.
  /// Empty on a receipt written before the engine recorded them, which is why it
  /// defaults rather than being required.
  final List<String> sequenceDifferences;
  final String codec;
  final int width;
  final int height;
  final int frameRateNumerator;
  final int frameRateDenominator;
  final String encoder;
  final String videoQuality;
  final int bitDepth;
  final String audioCodec;
  final int audioBitrateBps;
  final int audioSampleRate;
  final String audioBitDepth;
  final int audioChannels;
  final String proresProfile;
  final int videoBitrateBps;
  final int? videoCrf;
  final String? encodePreset;

  /// Whether the project would render the same settings the receipt recorded.
  ///
  /// Both lists, because either alone can be empty while the delivery differs.
  bool get agrees =>
      compared &&
      belongsToThisProject &&
      differences.isEmpty &&
      sequenceDifferences.isEmpty;

  /// The sentence the window shows, in one place so two surfaces cannot disagree.
  String get summary {
    if (!belongsToThisProject) {
      return 'This receipt was written for a different project, so it says nothing '
          'about the one that is open.';
    }
    if (!compared) {
      return 'The project is no longer open, so this receipt describes the file but '
          'cannot be compared with an edit.';
    }
    if (differences.isEmpty && sequenceDifferences.isEmpty) {
      return 'This project would render the same settings the delivered file was '
          'made with.';
    }
    if (differences.isEmpty) {
      // Every clip agrees and the file still cannot look the same, because of how
      // each frame was exposed. Saying "the same settings" here would be a claim
      // this receipt refutes.
      return 'Every clip agrees, but the delivery was exposed differently '
          '(${sequenceDifferences.join(', ')} changed).';
    }
    final clips =
        '${differences.length} clip${differences.length == 1 ? '' : 's'} moved '
        'since this file was delivered.';
    if (sequenceDifferences.isEmpty) return clips;
    return '$clips Its ${sequenceDifferences.join(', ')} also changed.';
  }

  @override
  bool operator ==(Object other) =>
      other is DeliveryReceipt &&
      other.path == path &&
      other.sidecar == sidecar &&
      other.clips == clips &&
      other.digest == digest &&
      other.currentDigest == currentDigest &&
      other.belongsToThisProject == belongsToThisProject &&
      other.compared == compared &&
      _sameDifferences(other.differences, differences) &&
      _sameSequenceDifferences(other.sequenceDifferences, sequenceDifferences);

  @override
  int get hashCode => Object.hash(
    path,
    sidecar,
    clips,
    digest,
    currentDigest,
    belongsToThisProject,
    compared,
    Object.hashAll(differences),
    Object.hashAll(sequenceDifferences),
  );

  static bool _sameSequenceDifferences(List<String> a, List<String> b) {
    if (a.length != b.length) return false;
    for (var index = 0; index < a.length; index += 1) {
      if (a[index] != b[index]) return false;
    }
    return true;
  }

  static bool _sameDifferences(
    List<DeliveryDifference> a,
    List<DeliveryDifference> b,
  ) {
    if (a.length != b.length) return false;
    for (var index = 0; index < a.length; index++) {
      if (a[index] != b[index]) return false;
    }
    return true;
  }
}

/// The facts a library entry records, as the person states them.
///
/// A value object rather than the gateway's generated types, for the reason the rest
/// of the app's models are: the panel must not depend on the bridge's codegen.
class UserAssetDraft {
  const UserAssetDraft({
    required this.name,
    required this.kind,
    this.summary = '',
    this.licence = 'All rights reserved',
    this.requiresAttribution = false,
    this.allowsCommercialUse = false,
    this.allowsDerivatives = false,
    this.shareAlike = false,
    this.attribution = '',
    this.author = '',
    this.origin = '',
  });

  final String name;
  final String kind;
  final String summary;
  final String licence;
  final bool requiresAttribution;
  final bool allowsCommercialUse;
  final bool allowsDerivatives;
  final bool shareAlike;
  final String attribution;
  final String author;
  final String origin;
}

/// One file a person added to their own library.
///
/// A separate class from [AssetEntry] on purpose: the bundled catalogue describes
/// what this BUILD carries and can regenerate byte for byte, while this describes a
/// copy of somebody's own file. Both are drawn as library rows, and a person reading
/// the list needs to know which is which — "I added this" and "this ships with the
/// app" are different promises about what happens when the file goes missing.
class UserAssetEntry {
  const UserAssetEntry({
    required this.id,
    required this.label,
    required this.kind,
    required this.summary,
    required this.licence,
    required this.commercialUse,
    required this.needsCredit,
    required this.attribution,
    required this.author,
    required this.origin,
    required this.sha256,
    required this.bytes,
    required this.file,
    required this.state,
    required this.stateMessage,
  });

  /// The slug the library stores the entry under, which is what every call names.
  final String id;
  final String label;
  final String kind;
  final String summary;
  final String licence;
  final bool commercialUse;
  final bool needsCredit;
  final String attribution;
  final String author;
  final String origin;
  final String sha256;
  final int bytes;

  /// The stored file's name inside the library folder.
  final String file;

  /// One of `intact`, `missing`, `changed`, `unreadable`.
  final String state;

  /// What is wrong, or empty when nothing is. Empty is the good answer: a row that
  /// always carried a sentence would bury the one that mattered.
  final String stateMessage;

  /// Whether the stored bytes are still the ones that were added.
  bool get isIntact => state == 'intact';
}

class AssetEntry {
  const AssetEntry({
    required this.id,
    required this.label,
    required this.kind,
    required this.summary,
    required this.tags,
    required this.licence,
    required this.commercialUse,
    required this.needsCredit,
    required this.attribution,
    required this.generated,
    required this.sha256,
    required this.bytes,
  });

  final String id;
  final String label;

  /// The kind's wire name, the same spelling the CLI accepts.
  final String kind;
  final String summary;
  final List<String> tags;
  final String licence;

  /// Whether a paid video may use this asset.
  final bool commercialUse;

  /// Whether a released video must print [attribution].
  final bool needsCredit;
  final String attribution;

  /// Whether the asset is produced by OR rather than fetched.
  final bool generated;

  /// The content hash the catalogue records, or empty when it describes no file.
  ///
  /// The library shows the size and the digest beside a row so a person can see
  /// that what they are about to add is the thing the catalogue vouched for,
  /// rather than an entry that names a file nobody produces.
  final String sha256;

  /// The size the catalogue records for that file, in bytes; zero when it has
  /// no file.
  final int bytes;

  /// Whether this entry names a file OR can produce right now.
  bool get hasFile => bytes > 0 && sha256.isNotEmpty;
}

/// What a session can do about saved looks, when it can do anything.
///
/// A separate interface rather than a method on [ProjectSessionHandle] because
/// the test doubles only need to be a session, not a store: a fake that had to
/// implement preset storage would be answering a question no test asked.
/// The lookup tables stored beside a project.
abstract interface class ProjectLutHandle {
  /// Every `.cube` the project's folder holds, sorted by name.
  Future<List<String>> listLuts();

  /// Stores a `.cube` file the person picked in the project's own table folder.
  ///
  /// `name` empty means the file's own stem, which is the name the table already
  /// has everywhere else; a name is what a clip stores, so a typed one is kept.
  /// Answers the stored table, so the inspector can reload the list it draws and
  /// a lane can read what arrived.
  Future<ProjectLutImport> importLut({required String path, String name = ''});

  /// Removes a table from the project's folder, answering whether one was there.
  ///
  /// A clip that names it keeps the name: the renderer already reports a table it
  /// cannot resolve, and rewriting a grade because a folder was tidied would be
  /// the app editing the project behind the person.
  Future<bool> removeLut(String name);

  /// Every shader this project holds, with its source, for the inspector's picker.
  ///
  /// A shader is chosen by NAME in the clip's settings, so the list is what a person
  /// picks from and the source is what they read beside it.
  Future<List<ProjectShaderSummary>> listShaders();

  /// Adds a shader to the project's library.
  Future<ProjectActionResult> addShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required String source,
  });

  /// Replaces a held shader's name and source.
  Future<ProjectActionResult> updateShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
    required String name,
    required String source,
  });

  /// Removes a shader from the project's library.
  Future<ProjectActionResult> removeShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
  });
}

/// The terms a saved look came under, as a person states them.
///
/// A look is not always the person's own work: a grade built on a bought LUT, a
/// look a colourist suggested, a transition from a template pack. The licence is
/// what a shipped video has to honour, and it is a shape rather than four
/// booleans plus a name because it travels as one thing — a dialog collects it, a
/// gateway passes it, and a listing shows it back.
///
/// `licence` empty means "nobody stated one", which is not "All rights reserved":
/// the second is a claim and the first is its absence.
class ProjectPresetLicence {
  const ProjectPresetLicence({
    this.licence = '',
    this.author = '',
    this.origin = '',
    this.source = '',
  });

  /// The licence as its own author names it, e.g. `CC BY 4.0`.
  final String licence;

  /// Who made the thing the look came from.
  final String author;

  /// Where it came from: a shop, a course, a URL.
  final String origin;

  /// What the look was built from, in the words the person would use.
  final String source;

  /// Whether anything at all was stated.
  bool get isEmpty =>
      licence.trim().isEmpty &&
      author.trim().isEmpty &&
      origin.trim().isEmpty &&
      source.trim().isEmpty;
}

abstract interface class ProjectPresetHandle {
  /// Saves the clip's current look under a name, with the terms it came under.
  Future<ProjectPresetSave> savePreset({
    required String trackId,
    required String clipId,
    required String name,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  });
}

/// A saved transition, as a picker shows it.
///
/// Its own class rather than the generated `TransitionPresetView`, for the same
/// reason [ProjectTrackEffect] is: the app's model must not depend on the
/// bridge's generated types, or a codegen change ripples through the UI.
class ProjectTransitionPreset {
  const ProjectTransitionPreset({
    required this.name,
    required this.slug,
    required this.kind,
    required this.kindLabel,
    required this.duration,
    required this.summary,
    this.easing = ProjectTimelineTransitionEasing.steady,
    this.side = ProjectTransitionSide.incoming,
    this.licence = '',
    this.needsCredit = false,
    this.commercialUse = false,
    this.author = '',
    this.origin = '',
    this.source = '',
    this.attribution = '',
  });

  final String name;
  final String slug;

  /// The engine's wire name, so applying one never has to guess from a label.
  final String kind;

  /// What the kind is called in a menu, so a list does not print `whip_pan`.
  final String kindLabel;

  /// The exact length, kept as a rational: a preset stored as 0.333 s is
  /// rounded differently by the preview and the encoder, and a preset that
  /// applies a different length than it was saved with is worse than none.
  final ProjectRationalTime duration;

  /// One line naming the transition, its length and its curve.
  final String summary;

  /// How the join spends its time. Applying the preset writes this too, so a
  /// settling whip pan comes back settling instead of steady.
  final ProjectTimelineTransitionEasing easing;

  /// Which of the clip's two cuts this preset was captured from.
  ///
  /// A clip has a join on its way in and another on its way out, and they are
  /// different edges: a cue that reads as a settle arriving reads as a cut
  /// leaving. A preset that forgets this applies to whichever edge the picker
  /// happens to write, which is how an outgoing join came back on the incoming
  /// cut.
  final ProjectTransitionSide side;

  /// The licence this cut came under, as its own author names it.
  ///
  /// A transition is where the other half of a licence obligation lands: a whip
  /// pan pulled from a template pack has terms, and they belong to the file.
  final String licence;

  /// Whether shipping a video that used this cut requires a credit.
  final bool needsCredit;

  /// Whether the terms allow a paid video.
  final bool commercialUse;

  final String author;
  final String origin;

  /// What the cut was built from, in the words the person would use.
  final String source;

  /// The line a credits page prints, empty when no credit is owed.
  final String attribution;
}

/// Which edge of a clip a saved transition belongs to.
enum ProjectTransitionSide {
  /// The join on the clip's way in.
  incoming('in'),

  /// The join on the clip's way out.
  outgoing('out');

  const ProjectTransitionSide(this.wireName);

  /// The engine's word for this edge, as the preset file and the CLI say it.
  final String wireName;

  /// The edge a preset's stored side names, defaulting to the incoming one.
  ///
  /// A file written before the side existed has no `side` at all, and the
  /// incoming edge is what every build before this one applied it to, so that
  /// is the reading that keeps the behaviour those files were saved under.
  static ProjectTransitionSide fromWireName(String? name) {
    for (final side in values) {
      if (side.wireName == name) return side;
    }
    return ProjectTransitionSide.incoming;
  }
}

/// The outcome of saving a transition.
class ProjectTransitionSave {
  const ProjectTransitionSave({
    required this.ok,
    required this.code,
    required this.message,
  });

  final bool ok;
  final String code;
  final String message;
}

/// Saving and listing named transitions, when a session can.
///
/// A separate capability from [ProjectPresetHandle] because the two stores are
/// separate directories with separate rules: a session that can save a look is
/// not automatically a session that can save a cut.
abstract interface class ProjectTransitionHandle {
  /// Every saved transition, sorted by name.
  Future<List<ProjectTransitionPreset>> listTransitionPresets();

  /// Saves one of the clip's transitions under a name.
  Future<ProjectTransitionSave> saveTransitionPreset({
    required String trackId,
    required String clipId,
    required String name,
    required bool outgoing,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  });

  /// Removes a saved transition, answering whether a file went away.
  Future<bool> deleteTransitionPreset(String name);
}

/// The outcome of saving a look.
class ProjectPresetSave {
  const ProjectPresetSave({
    required this.ok,
    required this.code,
    required this.message,
  });

  final bool ok;
  final String code;
  final String message;
}

/// What adding a `.cube` to a project's folder did.
class ProjectLutImport {
  const ProjectLutImport({
    required this.ok,
    required this.code,
    required this.message,
    required this.name,
    required this.size,
    required this.is3d,
  });

  final bool ok;
  final String code;
  final String message;

  /// The name the table is stored under, which is what a clip references.
  final String name;

  /// The number of points on a side, so a picker can say what arrived.
  final int size;
  final bool is3d;
}

/// Exact project time. `secondsForDisplay` is for layout and ruler labels only.
class ProjectRationalTime {
  const ProjectRationalTime(this.numerator, this.denominator);

  static final _minI64 = -(BigInt.one << 63);
  static final _maxI64 = (BigInt.one << 63) - BigInt.one;
  static final _maxU32 = (BigInt.one << 32) - BigInt.one;
  static final _syntax = RegExp(r'^[+-]?[0-9]+/[0-9]+$');

  final BigInt numerator;
  final int denominator;

  String get canonical {
    if (denominator <= 0) return '$numerator/$denominator';
    var left = numerator.abs();
    var right = BigInt.from(denominator);
    while (right != BigInt.zero) {
      final remainder = left % right;
      left = right;
      right = remainder;
    }
    return '${numerator ~/ left}/${BigInt.from(denominator) ~/ left}';
  }

  double get secondsForDisplay => numerator.toDouble() / denominator;
  bool get isPositive => numerator > BigInt.zero;

  ProjectRationalTime add(ProjectRationalTime other) {
    final commonDenominator =
        BigInt.from(denominator) * BigInt.from(other.denominator);
    final sum =
        numerator * BigInt.from(other.denominator) +
        other.numerator * BigInt.from(denominator);
    var divisor = sum.abs();
    var remainder = commonDenominator;
    while (remainder != BigInt.zero) {
      final next = divisor % remainder;
      divisor = remainder;
      remainder = next;
    }
    return ProjectRationalTime(
      sum ~/ divisor,
      (commonDenominator ~/ divisor).toInt(),
    );
  }

  int compareTo(ProjectRationalTime other) =>
      (numerator * BigInt.from(other.denominator)).compareTo(
        other.numerator * BigInt.from(denominator),
      );

  /// A time is a VALUE: `1/2` and `2/4` are the same instant, and so are two
  /// separately constructed `7/3`s.
  ///
  /// Without this, `==` was identity, so every `a != b` on two times meant "not the
  /// same object" rather than "not the same moment". One such comparison is a live
  /// guard: the preview screen asks `previous.contentEnd != state.contentEnd` to
  /// decide whether to rebuild, and with identity equality a fresh state object
  /// always answered "changed" — a guard that could never be false. It also made
  /// `expect(time, ProjectRationalTime(...))` fail on equal values, which is how
  /// this was found.
  @override
  bool operator ==(Object other) =>
      other is ProjectRationalTime && compareTo(other) == 0;

  @override
  int get hashCode => canonical.hashCode;

  static ProjectRationalTime? tryParse(String value) {
    final match = _syntax.firstMatch(value);
    if (match == null) return null;
    final parts = value.split('/');
    final numerator = BigInt.tryParse(parts[0]);
    final denominator = BigInt.tryParse(parts[1]);
    if (numerator == null ||
        denominator == null ||
        numerator < _minI64 ||
        numerator > _maxI64 ||
        denominator <= BigInt.zero ||
        denominator > _maxU32) {
      return null;
    }
    return ProjectRationalTime(numerator, denominator.toInt());
  }
}

class ProjectRationalRate {
  const ProjectRationalRate(this.numerator, this.denominator);

  final int numerator;
  final int denominator;

  String get canonical => '$numerator/$denominator';
}

class ProjectRefreshSnapshot {
  const ProjectRefreshSnapshot({
    required this.tracks,
    required this.clipPages,
    required this.markers,
    required this.mediaPage,
  });

  final ProjectTimelineTracks tracks;
  final Map<String, ProjectTimelineClipPage> clipPages;
  final ProjectTimelineMarkerPage markers;
  final ProjectMediaPage mediaPage;
}

/// Optional capability for a remote gateway that can answer the whole refresh
/// snapshot (media page, tracks, first clip pages and markers) in one request.
abstract interface class ProjectRefreshSnapshotGateway {
  Future<ProjectRefreshSnapshot> refreshSnapshot(
    ProjectSessionHandle session, {
    required int mediaLimit,
    String? mediaQuery,
    required int clipLimit,
    required int markerLimit,
  });
}

class ProjectPreviewSeekFrameReply {
  const ProjectPreviewSeekFrameReply({
    required this.state,
    required this.bytes,
    this.decodedImage,
  });

  final ProjectPreviewState state;
  final Uint8List bytes;

  /// Tier-1 decoded image when the cached frame was warm; the browser viewer can
  /// present it without decoding the JPEG again.
  final PreviewImageHandle? decodedImage;
}

/// Optional capability for a remote gateway that can seek and return the
/// encoded still in one HTTP round trip.
abstract interface class ProjectPreviewSeekFrameGateway {
  Future<ProjectPreviewSeekFrameReply?> previewSeekFrame(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  );
}

/// One playback frame and the state snapshot that produced it.
class ProjectPreviewFramePayload {
  const ProjectPreviewFramePayload({
    required this.bytes,
    required this.state,
    this.image,
  });

  final Uint8List bytes;
  final ProjectPreviewState state;

  /// Already-decoded frame when the three-tier cache had it warm. The receiver
  /// owns one reference and must release it if it does not display it.
  final PreviewImageHandle? image;
}

/// Optional capability exposing a playback frame and its state atomically, so
/// the viewer never labels a newer stream picture with an older frame key.
abstract interface class ProjectPreviewFrameGateway {
  Future<ProjectPreviewFramePayload> previewFrameWithState(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
    bool cache = true,
  });
}

class ProjectPreviewState {
  const ProjectPreviewState({
    required this.position,
    required this.playing,
    required this.generation,
    required this.frameSequence,
    required this.width,
    required this.height,
    this.presentedTime,
    this.sequenceFrameRate,
    this.contentEnd,
    this.carriesSound = true,
    this.errorCode,
    this.errorMessage,
    this.scopes,
    this.trackLevels = const [],
    this.busLevels = const [],
    this.masterLevels,
    this.loudness,
    this.spectrumDb = const [],
    this.spectrumEdgesHz = const [],
  });

  final ProjectRationalTime position;
  final ProjectRationalTime? presentedTime;
  final ProjectRationalRate? sequenceFrameRate;
  final ProjectRationalTime? contentEnd;

  /// Whether anything in the loaded programme makes a sound.
  ///
  /// Defaults to TRUE, because a dialog that hid the audio option on the strength of a guess would
  /// remove a working export. Only the engine's own answer clears it.
  final bool carriesSound;
  final bool playing;
  final BigInt generation;
  final BigInt frameSequence;
  final int width;
  final int height;
  final String? errorCode;
  final String? errorMessage;

  /// The scopes of the frame this state describes, or null before one is shown.
  final ProjectPreviewScopes? scopes;

  /// The held levels of every audio track, in track order.
  ///
  /// Empty until the first block has been mixed, which is the honest state: a
  /// meter showing silence before any audio arrived could not be told from one
  /// reading a silent track.
  final List<ProjectTrackLevel> trackLevels;

  /// The held levels of every named audio bus, in the project's own order.
  ///
  /// A group owns a fader, a pan and its stages, so it is a strip of its own: a
  /// group pulled down 10 dB reads 10 dB below the tracks feeding it. Empty
  /// until a bus has received something, because a group nothing feeds has no
  /// contribution to report.
  final List<ProjectTrackLevel> busLevels;

  /// The held level of the summed output, or null before any block played.
  ///
  /// Every track can read under full scale while the sum clips, so this is the
  /// only reading that reports an overdriven mix.
  final ProjectTrackLevel? masterLevels;

  /// The programme's integrated loudness, or null before anything passed the gate.
  ///
  /// Separate from a track level because it answers a different question: a track
  /// row says how loud a moment is, and this says how loud the **file** is once
  /// everything has been summed and gated.
  final ProjectLoudness? loudness;

  /// The summed output's spectrum in dB, lowest band first.
  ///
  /// Empty until a full analysis window has been heard. A spectrum of a
  /// half-filled window is a spectrum of a step: the zeros the analyser was
  /// initialised with are programme that never played.
  final List<double> spectrumDb;

  /// The band edges in hertz, two per band (low then high).
  ///
  /// Sent with the levels rather than hard-coded in the panel: the analyser owns
  /// the band layout, and a display that assumed its own would draw axis labels
  /// over someone else's data.
  final List<double> spectrumEdgesHz;

  /// The centre frequency of each band, for a label or a tooltip.
  List<double> get spectrumCentresHz => [
    for (var index = 0; index + 1 < spectrumEdgesHz.length; index += 2)
      math.sqrt(spectrumEdgesHz[index] * spectrumEdgesHz[index + 1]),
  ];
}

/// The delivery level a loudness correction aims at.
enum ProjectLoudnessTarget {
  broadcast('Broadcast', -23.0, 'broadcast'),
  streaming('Streaming', -14.0, 'streaming');

  const ProjectLoudnessTarget(this.label, this.lufs, this.wireName);

  final String label;

  /// The published integrated loudness for this target, in LUFS.
  final double lufs;

  /// How this target is spelled in a URL. The engine parses these two names
  /// (`or_core::LoudnessTarget::parse`), and the window's own wire form maps to the same
  /// two strings, so a page and a window ask about the same spec.
  final String wireName;
}

/// What the master would have to do to land on a delivery target.
///
/// The SENTENCE is carried with the numbers rather than built here, so the panel,
/// the CLI and an agent's report cannot describe the same arithmetic three ways.
class ProjectLoudnessCorrection {
  const ProjectLoudnessCorrection({
    required this.target,
    required this.measuredLufs,
    required this.distanceLu,
    required this.gainMillidecibels,
    required this.clamped,
    required this.limiterEngaged,
    required this.actionable,
    required this.summary,
  });

  final ProjectLoudnessTarget target;

  /// What the meter measured when the correction was asked for.
  final double measuredLufs;

  /// How far the mix has to move. Positive means it is too quiet.
  final double distanceLu;

  /// The ABSOLUTE master gain that would land on target.
  final int gainMillidecibels;

  /// Whether the master's own range stopped the answer short.
  final bool clamped;

  /// Whether a limiter ceiling means the next measurement is the truth.
  final bool limiterEngaged;

  /// Whether pressing the control would change anything.
  final bool actionable;

  final String summary;
}

/// The programme's integrated loudness, measured the way a delivery spec means it.
class ProjectLoudness {
  const ProjectLoudness({
    required this.integratedLufs,
    this.broadcastDistanceLu,
    this.streamingDistanceLu,
    required this.peakDbfs,
    this.truePeakDbtp,
    required this.measuredBlocks,
  });

  /// Integrated loudness in LUFS, or null when nothing passed the gate.
  final double? integratedLufs;

  /// How far the programme sits from the broadcast target, positive when louder.
  final double? broadcastDistanceLu;

  /// The same distance from the streaming target.
  final double? streamingDistanceLu;

  /// The loudest sample, in dBFS.
  ///
  /// Not dBTP: see [truePeakDbtp]. A sample peak says what the converter writes;
  /// a true peak says what a delivery spec's meter will reject.
  final double peakDbfs;

  /// The loudest **inter-sample** peak, in dBTP, or null before anything played.
  ///
  /// Measured by oversampling 4x with BS.1770-4's own interpolation filter, so
  /// the number is comparable to `ffmpeg ebur128` rather than to a filter of our
  /// own design. A file can pass a sample-peak limit and still clip between its
  /// samples, which is why a delivery spec asks for this one.
  final double? truePeakDbtp;

  /// How many 400 ms gating blocks passed.
  final int measuredBlocks;

  /// Whether a delivery spec's answer exists at all.
  bool get isMeasured => integratedLufs != null;
}

/// One audio track's held levels.
///
/// A hold, not a snapshot: the block that clipped is over before the eye reaches
/// the meter, so what it shows is the loudest moment since the last reset.
class ProjectTrackLevel {
  const ProjectTrackLevel({
    required this.trackId,
    required this.peakDb,
    required this.rmsDb,
    required this.clippedSamples,
  });

  final String trackId;

  /// The loudest sample since the last reset, in dBFS.
  final double peakDb;

  /// The loudest block average since the last reset, in dBFS.
  final double rmsDb;

  /// How many samples have clipped since the last reset.
  final int clippedSamples;

  /// Whether anything has been heard on this track at all.
  bool get isSilent => peakDb <= -120.0;
}

/// What the remote preview is sending to this browser.
///
/// Measured on this client from the bytes actually received and the host's
/// response headers, so the readout describes the link rather than a guess.
class ProjectPreviewStats {
  const ProjectPreviewStats({
    required this.preset,
    required this.width,
    required this.height,
    required this.fps,
    required this.kbps,
    required this.totalBytes,
    required this.frames,
    this.displayedFps,
    this.cacheHits = 0,
    this.cacheMisses = 0,
    this.cacheSavedBytes = 0,
  });

  final String preset;
  final int width;
  final int height;
  final double fps;
  final double kbps;
  final int totalBytes;
  final int frames;

  /// Frames this browser actually loaded and presented, when it can observe
  /// presentation. A fetch is not a displayed frame.
  final double? displayedFps;

  /// Client cache hits (RAM image + RAM bytes + IndexedDB) and misses.
  final int cacheHits;
  final int cacheMisses;

  /// Network bytes the client cache avoided by serving a frame locally.
  final int cacheSavedBytes;
}

/// Optional preview diagnostics a browser gateway can expose.
abstract interface class ProjectPreviewStatsGateway {
  ProjectPreviewStats? get previewStats;
}

/// Optional client presentation feedback for a browser gateway.
abstract interface class ProjectPreviewDisplayGateway {
  /// One preview frame finished loading and reached a presentation frame.
  void recordPreviewFrameDisplayed(String frameKey);
}

/// Optional cache control exposed by a browser gateway so the viewer can drop
/// decoded images on pause/tab hide without throwing away compressed frames.
abstract interface class ProjectPreviewCacheGateway {
  void clearPreviewDecodedCache();

  void invalidatePreviewCache();
}

/// Optional cache management exposed by a remote browser gateway so Settings
/// can show remote cache usage and clear every RAM/persistent entry.
abstract interface class ProjectRemoteCacheGateway {
  Future<PreviewCacheUsage> remoteCacheUsage();

  Future<void> clearRemoteCache();
}

/// Optional audio-window source exposed by a remote browser gateway. The web
/// sink asks for one aligned window at a time; the gateway checks the RAM ->
/// IndexedDB cache before issuing `/api/preview/audio`.
abstract interface class ProjectPreviewAudioGateway {
  Future<PreviewAudioPayload> previewAudioWindow(
    PreviewAudioWindowRequest request,
  );

  void storePreviewAudioDecodedBuffer(String key, Object? buffer);
}

/// One frame's histogram, waveform and vectorscope, as the panel draws them.
///
/// Flat lists of counts whose shape is carried by the columns/bands/size fields,
/// because that is what the renderer produces: a nested model would copy three
/// grids per frame for no reader's benefit.
class ProjectPreviewScopes {
  const ProjectPreviewScopes({
    required this.luma,
    required this.red,
    required this.green,
    required this.blue,
    required this.waveform,
    required this.waveformColumns,
    required this.waveformBands,
    required this.vectorscope,
    required this.vectorscopeSize,
    required this.pixels,
    required this.peakLevel,
    required this.peakCount,
    required this.clippedLow,
    required this.clippedHigh,
  });

  final List<int> luma;
  final List<int> red;
  final List<int> green;
  final List<int> blue;
  final List<int> waveform;
  final int waveformColumns;
  final int waveformBands;
  final List<int> vectorscope;
  final int vectorscopeSize;
  final int pixels;
  final int peakLevel;
  final int peakCount;
  final int clippedLow;
  final int clippedHigh;

  /// Whether the picture has nothing visible in it, so the panel shows an empty
  /// state rather than three flat lines that look like a measurement.
  bool get isEmpty => pixels == 0;

  /// The luma level under a waveform column, as 0..1 of the band range.
  int bandAt(int column, int band) => waveform[column * waveformBands + band];

  int cellAt(int column, int row) =>
      vectorscope[row * vectorscopeSize + column];
}

class ProjectSequenceCanvas {
  const ProjectSequenceCanvas(this.width, this.height);

  final int width;
  final int height;

  String get label => '$width × $height';

  @override
  bool operator ==(Object other) =>
      other is ProjectSequenceCanvas &&
      other.width == width &&
      other.height == height;

  @override
  int get hashCode => Object.hash(width, height);
}

class ProjectTimelineSequenceSettings {
  const ProjectTimelineSequenceSettings({
    this.sequenceFrameRate,
    this.sequenceCanvas,
    this.shutterBasisPoints = 0,
    this.masterGainMillidecibels = 0,
    this.masterCeilingMillidecibels,
  });

  final ProjectRationalRate? sequenceFrameRate;
  final ProjectSequenceCanvas? sequenceCanvas;

  /// How long each output frame's shutter stays open, in ten-thousandths of one
  /// frame interval. Zero means every frame is a single instant.
  ///
  /// The engine owns this number: it decides both how many samples a frame is
  /// integrated from and how wide the window is, so the app only ever displays
  /// it and asks for a new one.
  final int shutterBasisPoints;

  /// Gain applied to the summed mix, in millidecibels. Zero is unity.
  final int masterGainMillidecibels;

  /// The ceiling the limiter holds the mix under, or null when there is none.
  final int? masterCeilingMillidecibels;
}

/// Project-level settings for AI-generated video (MotionScene and related
/// generation paths). Separate from the sequence canvas/frame-rate and from any
/// export profile: it decides what a generator produces at the source.
class ProjectAiGenerationSettings {
  const ProjectAiGenerationSettings({
    required this.width,
    required this.height,
    required this.frameRateNumerator,
    required this.frameRateDenominator,
  });

  /// Named short-side resolutions offered by the settings surfaces.
  static const List<int> resolutionPresets = [144, 360, 720, 1080, 1440];

  /// Named frame rates offered by the settings surfaces.
  static const List<String> frameRatePresets = [
    '24',
    '25',
    '30',
    '48',
    '50',
    '60',
  ];

  /// Dimensions for a resolution preset while preserving an aspect ratio.
  static (int, int) dimensionsForShortSide(
    int shortSide,
    int aspectWidth,
    int aspectHeight,
  ) {
    int longSide(int shortValue, int numerator, int denominator) {
      final scaled = (shortValue * numerator / denominator).round();
      final even = ((scaled + 1) ~/ 2) * 2;
      if (even < 16) return 16;
      if (even > 4096) return 4096;
      return even;
    }

    if (aspectWidth >= aspectHeight) {
      return (longSide(shortSide, aspectWidth, aspectHeight), shortSide);
    }
    return (shortSide, longSide(shortSide, aspectHeight, aspectWidth));
  }

  /// The preset short side this shape matches, or null for a custom size.
  static int? presetForShape(
    int width,
    int height,
    int aspectWidth,
    int aspectHeight,
  ) {
    final short = width < height ? width : height;
    if (!resolutionPresets.contains(short)) return null;
    final expected = dimensionsForShortSide(short, aspectWidth, aspectHeight);
    return expected == (width, height) ? short : null;
  }

  final int width;
  final int height;
  final int frameRateNumerator;
  final int frameRateDenominator;

  ProjectSequenceCanvas get canvas => ProjectSequenceCanvas(width, height);
  ProjectRationalRate get frameRate =>
      ProjectRationalRate(frameRateNumerator, frameRateDenominator);
  String get label =>
      '$width × $height · $frameRateNumerator/$frameRateDenominator fps';

  bool matchesSize(int otherWidth, int otherHeight, int num, int den) =>
      width == otherWidth &&
      height == otherHeight &&
      frameRateNumerator == num &&
      frameRateDenominator == den;
}

class ProjectGeneratedAsset {
  const ProjectGeneratedAsset({
    required this.mediaId,
    required this.kind,
    this.source,
    required this.width,
    required this.height,
    required this.frameRateNumerator,
    required this.frameRateDenominator,
    required this.compatible,
    required this.differences,
    required this.exportNeedsRegeneration,
  });

  final String mediaId;
  final String kind;
  final String? source;
  final int width;
  final int height;
  final int frameRateNumerator;
  final int frameRateDenominator;
  final bool compatible;
  final List<String> differences;
  final bool exportNeedsRegeneration;
}

class ProjectAiGenerationStatus {
  const ProjectAiGenerationStatus({
    required this.stored,
    required this.settings,
    required this.generatedAssets,
    this.exportWarning,
  });

  final bool stored;
  final ProjectAiGenerationSettings settings;
  final List<ProjectGeneratedAsset> generatedAssets;
  final String? exportWarning;

  List<ProjectGeneratedAsset> get outdatedAssets =>
      generatedAssets.where((asset) => !asset.compatible).toList();
}

/// The project-level settings and per-asset generation metadata, kept as its own
/// interface so surfaces that do not need it (and their fakes) stay unchanged.
abstract interface class ProjectAiGenerationGateway {
  Future<ProjectAiGenerationStatus> aiGenerationSettings(
    ProjectSessionHandle session,
  );
  Future<ProjectActionResult> setAiGeneration(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int width,
    required int height,
    required int frameRateNumerator,
    required int frameRateDenominator,
  });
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
  });
}

enum ProjectPreviewFrameStep { previous, next }

class ProjectReadModel {
  const ProjectReadModel({
    required this.projectId,
    required this.projectInstanceId,
    required this.revision,
    required this.name,
    required this.dirty,
    required this.descriptorPath,
  });

  final String projectId;
  final String projectInstanceId;
  final BigInt revision;
  final String name;
  final bool dirty;
  final String descriptorPath;
}

/// One file a render reads beside its own source.
class ProjectCompositionDependency {
  const ProjectCompositionDependency({
    required this.path,
    required this.digest,
    this.changed = false,
    this.missing = false,
  });

  /// Relative to the source's folder, which is where the renderer reads it.
  final String path;

  /// What the file held when the render ran.
  final String digest;

  /// Whether the file has been edited since that render.
  final bool changed;

  /// Whether the file is no longer there at all.
  ///
  /// Separate from [changed] because the two ask for different work: an edited image
  /// is a re-render, a deleted one is a file to put back.
  final bool missing;

  /// One word a row can draw.
  String get stateLabel => missing
      ? 'gone'
      : changed
      ? 'changed'
      : 'unchanged';
}

/// One rendered composition and whether its source has moved on.
///
/// A stale render is invisible in the timeline today: the clip holds bytes, and the
/// code that made them is not part of what a person sees. This is the row that says
/// so, and the STATE is computed by the engine rather than cached, because the only
/// moment the answer matters is the moment somebody edited the source.
class ProjectComposition {
  const ProjectComposition({
    required this.id,
    this.mediaId = '',
    required this.sourceKind,
    required this.source,
    required this.output,
    required this.state,
    this.detail = '',
    this.dependencies = 0,
    this.autoRefresh = false,
  });

  final String id;

  /// The media item the render went into, so a row can open the clip it is about.
  ///
  /// The link names a media item rather than a clip because a clip can be deleted
  /// and re-added while the render is the same render; the host resolves the media
  /// id to whichever clip currently holds it.
  final String mediaId;

  /// `code` or `scene`.
  final String sourceKind;
  final String source;
  final String output;

  /// `current`, `stale`, `missing` or `detached`.
  final String state;

  /// Why the source could not be read, when it could not.
  final String detail;

  /// How many files beside the source this render reads.
  ///
  /// A scene reads its images from its own folder, so editing one changes the picture
  /// without changing the scene. Zero for a code artefact, which reads only itself.
  final int dependencies;

  /// Whether a person asked this render to keep itself current.
  ///
  /// A declaration in the ledger, not a running process: what it changes is whether a
  /// surface that is already looking at the folder renders this row without being asked
  /// again. The window says so on the row so a person can tell a render that looks after
  /// itself from one that waits for the play control.
  final bool autoRefresh;

  /// Whether this render no longer matches what produced it.
  bool get needsAttention => state != 'current';

  /// Whether the clip this render went into is no longer in the project.
  ///
  /// A state of its own rather than a flavour of stale, because the two ask for
  /// different actions and a re-render is the wrong one here: the source is fine, the
  /// render is fine, and there is nothing in the project for a fresh render to go into.
  bool get isDetached => state == 'detached';

  /// Whether a re-render is what this row needs.
  ///
  /// Only stale: a missing source asks for the file to be found and a detached render
  /// asks for its clip, and a render in either case either fails or lands nowhere.
  bool get isStale => state == 'stale';

  /// One line a person reads: what it is and what happened to it.
  ///
  /// A stale row prefers the engine's [detail], because the row used to say the SOURCE
  /// had changed and that is now only one of the ways a render goes stale: a scene
  /// reads its images from its own folder, so an edited image makes the render stale
  /// while the scene is untouched. The engine names the file that actually moved, and a
  /// sentence that guessed would send a person to edit the wrong one.
  String get label {
    final named = detail.isNotEmpty;
    return switch (state) {
      'stale' =>
        named
            ? 'Stale — $detail'
            : 'Stale — ${sourceName ?? source} changed since this was rendered',
      'missing' =>
        named
            ? 'Missing — $detail'
            : 'Missing — ${sourceName ?? source} cannot be read',
      'detached' => 'Detached — the clip this rendered into is gone',
      _ => 'Current — matches ${sourceName ?? source}',
    };
  }

  /// What this render read beside its own source, when it read anything.
  ///
  /// Absent rather than "reads 0 files" for a code render: a line that is always there
  /// and always says nothing is a line people stop reading.
  String? get watchedLabel => dependencies == 0
      ? null
      : dependencies == 1
      ? 'Reads 1 file beside the source'
      : 'Reads $dependencies files beside the source';

  /// The tail of the source path: what makes TWO scenes tellable apart.
  ///
  /// The row draws `source` and truncates it from the end, which is the wrong end:
  /// the name a person recognises is in the tail, so a long path loses exactly the
  /// part that identifies it and two scenes in different folders render as the same
  /// string. Empty when the stored source is already a bare name, because repeating
  /// `scene.json` twice in one row is noise rather than information.
  String? get sourceName {
    final name = fileNameOf(source);
    return name == source ? null : name;
  }

  /// The folder the source lives in, when the stored path names one.
  ///
  /// Shown BESIDE the name rather than instead of it: two scenes can share a file
  /// name, and the folder is the only thing that tells them apart.
  String get sourceFolder {
    final parts = source.split(RegExp(r'[\\/]'));
    if (parts.length < 2) return '';
    return parts.sublist(0, parts.length - 1).join('/');
  }
}

/// The answer to creating a group.
class ProjectBusResult {
  const ProjectBusResult({
    required this.succeeded,
    this.errorCode = '',
    this.message = '',
    this.busId = '',
  });

  final bool succeeded;
  final String errorCode;
  final String message;

  /// The id of the bus that was created, empty when it failed.
  final String busId;
}

/// One clip the interchange format could not carry.
class ProjectOtioSkipped {
  const ProjectOtioSkipped({required this.track, required this.content});

  /// The track name the export gave the clip's track, e.g. `V1`.
  final String track;

  /// What kind of clip it was: `text`, `caption` or `compound`.
  final String content;
}

/// A timeline written as OpenTimelineIO text.
///
/// `complete` is why this is a result rather than a string: OTIO has no title
/// tool and no compound clip, so the editor reports what the file does not carry
/// instead of leaving the person to discover the hole in another application.
class ProjectOtioExport {
  const ProjectOtioExport({
    required this.json,
    required this.clips,
    required this.gaps,
    required this.complete,
    required this.skipped,
  });

  final String json;
  final int clips;
  final int gaps;
  final bool complete;
  final List<ProjectOtioSkipped> skipped;
}

/// What one OpenTimelineIO import added to the open project.
class ProjectOtioImport {
  const ProjectOtioImport({
    required this.tracks,
    required this.clips,
    required this.skipped,
    required this.unresolved,
    required this.mismatched,
  });

  final int tracks;
  final int clips;
  final int skipped;

  /// The references whose files are not on this host, in the order the file names them.
  final List<String> unresolved;

  /// The references whose files exist but cannot play on the track they name.
  final List<String> mismatched;
}

class ProjectActionResult {
  const ProjectActionResult({
    required this.succeeded,
    this.errorCode = '',
    this.message = '',
    this.view,
  });

  final bool succeeded;
  final String errorCode;
  final String message;
  final ProjectReadModel? view;
}

class ProjectScene3dAddResult {
  const ProjectScene3dAddResult({required this.result, required this.mediaId});

  final ProjectActionResult result;
  final String mediaId;
}

/// What a batch relink did, file by file.
///
/// `succeeded` says the batch RAN, not that every file was fixed: a folder that
/// matched three of four sources is a useful outcome, and the two lists are what
/// the window turns into "relinked 3, left 1 alone because…".
class ProjectMissingMediaRelinkResult {
  const ProjectMissingMediaRelinkResult({
    required this.succeeded,
    this.errorCode = '',
    this.errorMessage = '',
    this.relinked = const [],
    this.skipped = const [],
  });

  final bool succeeded;
  final String errorCode;
  final String errorMessage;
  final List<String> relinked;
  final List<ProjectMissingMediaSkip> skipped;
}

/// One source a batch relink could not apply, and why.
class ProjectMissingMediaSkip {
  const ProjectMissingMediaSkip({
    required this.mediaId,
    required this.reason,
    this.candidates = const [],
  });

  final String mediaId;
  final String reason;

  /// The files that made the choice ambiguous, when that is the reason.
  final List<String> candidates;
}

class ProjectCaptionImportPreview {
  const ProjectCaptionImportPreview({
    required this.formatName,
    required this.cueCount,
    required this.formattingLossCount,
    required this.emptyCuesSkipped,
    required this.maxCaptionTextBytes,
    required this.cues,
  });

  final String formatName;
  final BigInt cueCount;
  final BigInt formattingLossCount;
  final BigInt emptyCuesSkipped;
  final BigInt maxCaptionTextBytes;
  final List<ProjectCaptionCue> cues;
}

class ProjectCaptionCue {
  const ProjectCaptionCue({
    required this.startMs,
    required this.endMs,
    required this.text,
  });

  final BigInt startMs;
  final BigInt endMs;
  final String text;
}

enum ProjectCaptionFileFormat { srt, webVtt }

/// Formats a measured export throughput as a short `42.5 fps` label.
///
/// Returns null when there is no positive, finite rate: a freshly prepared or
/// queued export has not processed a frame yet, and a `0.0 fps` badge would
/// claim the encoder is stuck rather than simply not started.
String? formatExportFps(double? fps) {
  if (fps == null || !fps.isFinite || fps <= 0) return null;
  return '${fps.toStringAsFixed(1)} fps';
}

class ProjectExportJob {
  const ProjectExportJob({
    required this.succeeded,
    required this.errorCode,
    required this.message,
    required this.jobId,
    required this.state,
    this.progressCompleted,
    this.progressTotal,
    this.progressFps,
    this.detail,
    this.failureMessage,
  });

  final bool succeeded;
  final String errorCode;
  final String message;
  final String jobId;
  final String state;
  final BigInt? progressCompleted;
  final BigInt? progressTotal;

  /// Measured export throughput in frames per second over a short window.
  ///
  /// Null while preparing, or before the engine has reported two progress
  /// ticks far enough apart to measure a rate.
  final double? progressFps;

  /// One job-specific fact from the engine, such as the encoder this export
  /// opened and why it fell back. Null until the job reaches that point.
  final String? detail;
  final String? failureMessage;

  bool get isActive => state == 'queued' || state == 'running';
}

/// One export in the host-owned global queue.
class ProjectExportQueueItem {
  const ProjectExportQueueItem({
    required this.jobId,
    required this.projectId,
    required this.projectInstanceId,
    required this.projectName,
    required this.sequenceName,
    required this.projectRevision,
    required this.profile,
    required this.quality,
    required this.resolution,
    required this.fps,
    required this.outputPath,
    required this.status,
    required this.currentFrame,
    required this.totalFrames,
    required this.positionInQueue,
    this.errorCode,
    this.errorMessage,
    this.detail,
    this.codec = '',
    this.videoQuality = '',
    this.width = 0,
    this.height = 0,
    this.fpsNumerator = 0,
    this.fpsDenominator = 0,
    this.bitDepth = 0,
    this.audioCodec = '',
    this.audioBitrateBps = 0,
    this.audioSampleRate = 0,
    this.audioBitDepth = '',
    this.audioChannels = 0,
    this.proresProfile = '',
    this.fpsNow,
  });

  final String jobId;
  final String projectId;
  final String projectInstanceId;
  final String projectName;
  final String sequenceName;
  final BigInt projectRevision;
  final String profile;
  final String quality;
  final String resolution;
  final String fps;
  final String outputPath;
  final String status;
  final BigInt currentFrame;
  final BigInt totalFrames;
  final int positionInQueue;
  final String? errorCode;
  final String? errorMessage;
  final String? detail;
  final String codec;
  final String videoQuality;
  final int width;
  final int height;
  final int fpsNumerator;
  final int fpsDenominator;
  final int bitDepth;
  final String audioCodec;
  final int audioBitrateBps;
  final int audioSampleRate;
  final String audioBitDepth;
  final int audioChannels;
  final String proresProfile;

  /// Measured export throughput in frames per second over a short window.
  ///
  /// Null while waiting or before the engine has reported two progress ticks.
  final double? fpsNow;

  /// One short line describing the job's snapshot (FPS, resolution, quality, audio).
  String get settingsSummary {
    final parts = <String>[];
    if (fpsNumerator > 0 && fpsDenominator > 0) {
      final rate = fpsNumerator / fpsDenominator;
      final label = (rate - rate.round()).abs() < 0.001
          ? '${rate.round()}'
          : rate.toStringAsFixed(2);
      parts.add('$label fps');
    } else if (fps.isNotEmpty) {
      parts.add('$fps fps');
    }
    if (width > 0 && height > 0) {
      parts.add('$width×$height');
    } else if (resolution.isNotEmpty) {
      parts.add(resolution);
    }
    if (codec.isNotEmpty) parts.add(codec);
    if (bitDepth > 0) parts.add('$bitDepth-bit');
    if (videoQuality.isNotEmpty) parts.add(videoQuality);
    if (audioCodec.isNotEmpty) {
      parts.add(switch (audioCodec) {
        'none' => 'no audio',
        'aac' || 'opus' when audioBitrateBps > 0 =>
          '$audioCodec ${(audioBitrateBps / 1000).round()} kbps',
        'pcm' =>
          audioBitDepth == '32f'
              ? 'PCM 32-bit float'
              : 'PCM $audioBitDepth-bit',
        _ => audioCodec,
      });
    }
    return parts.join(' · ');
  }

  bool get isRunning => status == 'running';
  bool get isWaiting => status == 'waiting';
  bool get isFinished =>
      status == 'succeeded' || status == 'failed' || status == 'cancelled';
  bool get isActive => isRunning || isWaiting;

  double? get fraction {
    if (totalFrames <= BigInt.zero) return null;
    return (currentFrame.toDouble() / totalFrames.toDouble()).clamp(0.0, 1.0);
  }

  String get progressLabel {
    final base = totalFrames <= BigInt.zero
        ? '$currentFrame/...'
        : '$currentFrame/$totalFrames';
    final speed = formatExportFps(fpsNow);
    return speed == null ? base : '$base · $speed';
  }

  String get outputName {
    final parts = outputPath.split(RegExp(r'[/\\]'));
    return parts.isEmpty || parts.last.isEmpty ? outputPath : parts.last;
  }
}

/// The host's global export queue at one instant.
class ProjectExportQueueSnapshot {
  const ProjectExportQueueSnapshot({
    this.running,
    this.waiting = const [],
    this.history = const [],
  });

  static const empty = ProjectExportQueueSnapshot();

  final ProjectExportQueueItem? running;
  final List<ProjectExportQueueItem> waiting;
  final List<ProjectExportQueueItem> history;

  int get activeCount => (running == null ? 0 : 1) + waiting.length;
  int get waitingCount => waiting.length;
  bool get hasActive => activeCount > 0;
}

/// The answer to one queue mutation, always carrying the latest snapshot.
class ProjectExportQueueResult {
  const ProjectExportQueueResult({
    required this.succeeded,
    required this.errorCode,
    required this.message,
    required this.snapshot,
  });

  final bool succeeded;
  final String errorCode;
  final String message;
  final ProjectExportQueueSnapshot snapshot;
}

class ProjectTranscriptionModel {
  const ProjectTranscriptionModel({
    required this.modelId,
    this.label = '',
    required this.version,
    required this.license,
    required this.language,
    required this.sizeBytes,
    required this.source,
    required this.installed,
    required this.providerAvailable,
    this.active = false,
  });

  final String modelId;
  final String label;
  final String version;
  final String license;
  final String language;
  final BigInt sizeBytes;
  final String source;
  final bool installed;
  final bool providerAvailable;
  final bool active;
}

class ProjectModelDownload {
  const ProjectModelDownload({
    required this.downloadId,
    this.modelId = '',
    required this.destination,
    required this.source,
    required this.sizeBytes,
    required this.license,
  });

  final String downloadId;
  final String modelId;
  final String destination;
  final String source;
  final BigInt sizeBytes;
  final String license;
}

class ProjectTranscriptionJob {
  const ProjectTranscriptionJob({
    required this.jobId,
    required this.state,
    this.progressCompleted,
    this.progressTotal,
    this.failureMessage,
  });

  final String jobId;
  final String state;
  final BigInt? progressCompleted;
  final BigInt? progressTotal;
  final String? failureMessage;

  bool get isActive => state == 'queued' || state == 'running';
}

class ProjectTranscriptSegment {
  const ProjectTranscriptSegment({
    required this.startMs,
    required this.endMs,
    required this.text,
    required this.confidence,
  });

  final BigInt startMs;
  final BigInt endMs;
  final String text;
  final double confidence;
}

class ProjectTranscriptProposal {
  const ProjectTranscriptProposal({
    required this.projectId,
    required this.projectRevision,
    required this.mediaId,
    required this.mediaSha256,
    required this.providerId,
    required this.modelId,
    required this.modelVersion,
    required this.modelLicense,
    required this.language,
    required this.maxCaptionTextBytes,
    required this.segments,
  });

  final String projectId;
  final BigInt projectRevision;
  final String mediaId;
  final String mediaSha256;
  final String providerId;
  final String modelId;
  final String modelVersion;
  final String modelLicense;
  final String language;
  final BigInt maxCaptionTextBytes;
  final List<ProjectTranscriptSegment> segments;
}

/// Read-only media data returned by the bounded project query.
class ProjectMediaItem {
  const ProjectMediaItem({
    required this.mediaId,
    required this.sourceUri,
    required this.formatNames,
    required this.duration,
    required this.videoDetails,
    required this.audioDetails,
    this.provenanceTool,
    this.provenanceVersion,
    this.provenanceSourceProject,
    this.provenanceManifest,
    this.provenanceCommand,
    this.provenanceOutput,
    this.provenanceRecord,
    this.assetId,
    this.assetCredit,
    this.sourceAvailable = true,
    this.containerDuration,
    this.firstVideoDuration,
    this.firstAudioDuration,
    this.hasVideoStream,
    this.hasAudioStream,
  });

  final String mediaId;
  final String sourceUri;
  final List<String> formatNames;
  final String? duration;
  final String? videoDetails;
  final String? audioDetails;

  /// Whether the probe found a video stream, when the reader knows.
  ///
  /// The window puts the answer in [videoDetails] (a formatted sentence); a
  /// browser only has the probe's stream kinds, so it records them here rather
  /// than inventing sentences it cannot translate. A preview kind reads these
  /// and falls back to the sentences, so both readers draw the same tile.
  final bool? hasVideoStream;
  final bool? hasAudioStream;

  /// Whether this item carries a video or audio stream, including browser-side
  /// media whose formatted detail sentences are not available yet.
  bool get hasVideo => videoDetails != null || hasVideoStream == true;
  bool get hasAudio => audioDetails != null || hasAudioStream == true;

  /// The companion tool that produced this file, when a sidecar records it.
  /// Whether the source file is still where the project says it is.
  ///
  /// A project records a URI, not a copy. A moved or deleted source leaves a clip
  /// that plays nothing, and the editor has to say that rather than showing a
  /// decoder error.
  final bool sourceAvailable;

  final String? provenanceTool;
  final String? provenanceVersion;

  /// The tool's own project file, so the source can be reopened.
  final String? provenanceSourceProject;

  /// The catalogue asset these bytes are, when OR produced them.
  ///
  /// Null for an ordinary import. This is what lets a project answer which credit it
  /// owes without a command line, and it survives a reopen because it is written
  /// into the project rather than inferred from the path.
  final String? assetId;

  /// The credit line the catalogue owes for [assetId], in the catalogue's words.
  ///
  /// Resolved by the bridge on every read, so a licence corrected in a later build
  /// applies to a project that already used the asset.
  final String? assetCredit;

  /// A manifest or scene file that describes the result.
  final String? provenanceManifest;

  /// The exact argument vector, joined for display.
  final String? provenanceCommand;
  final String? provenanceOutput;

  /// The sidecar that carries the record.
  final String? provenanceRecord;
  final ProjectRationalTime? containerDuration;
  final ProjectRationalTime? firstVideoDuration;
  final ProjectRationalTime? firstAudioDuration;
}

/// One bounded page from the project's insertion-ordered media library.
class ProjectMediaPage {
  const ProjectMediaPage({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required this.items,
    required this.totalCount,
    required this.offset,
    required this.limit,
    required this.nextOffset,
  });

  final String projectId;
  final String projectInstanceId;
  final BigInt projectRevision;
  final List<ProjectMediaItem> items;
  final int totalCount;
  final int offset;
  final int limit;
  final int? nextOffset;
}

enum ProjectTimelineTrackKind { video, audio, text, caption }

enum ProjectTimelineClipContentKind {
  media,
  text,
  caption,

  /// A clip that draws a sequence the project holds, named by
  /// [ProjectTimelineClip.sequenceId].
  compound,
}

enum ProjectFontIdentity { bundledInter, beVietnamPro }

enum ProjectTextWeight { regular, medium, semibold, bold }

enum ProjectTextAlignment { start, center, end }

class ProjectTextColor {
  const ProjectTextColor({
    required this.red,
    required this.green,
    required this.blue,
    required this.alpha,
  });

  static const white = ProjectTextColor(
    red: 255,
    green: 255,
    blue: 255,
    alpha: 255,
  );

  final int red;
  final int green;
  final int blue;
  final int alpha;
}

enum ProjectTextVerticalAnchor { top, center, bottom }

class ProjectTextBackground {
  const ProjectTextBackground({
    required this.color,
    this.paddingMilliPoints = 8000,
  });

  final ProjectTextColor color;
  final int paddingMilliPoints;
}

class ProjectTextFormatting {
  const ProjectTextFormatting({
    required this.font,
    required this.sizeMilliPoints,
    required this.weight,
    required this.alignment,
    required this.color,
    this.anchor = ProjectTextVerticalAnchor.center,
    this.offsetXBasisPoints = 0,
    this.offsetYBasisPoints = 0,
    this.background,
    this.opacityBasisPoints = 10000,
    this.lineHeightPermille = defaultLineHeightPermille,
    this.letterSpacingMilliPoints = 0,
  });

  /// The historical block height; a project that never touches line height keeps
  /// rendering exactly as it did before the setting existed.
  static const defaultLineHeightPermille = 1320;

  static const defaults = ProjectTextFormatting(
    font: ProjectFontIdentity.bundledInter,
    sizeMilliPoints: 48000,
    weight: ProjectTextWeight.regular,
    alignment: ProjectTextAlignment.center,
    color: ProjectTextColor.white,
  );

  /// Captions start low on the frame where a viewer expects them.
  static const captionDefaults = ProjectTextFormatting(
    font: ProjectFontIdentity.bundledInter,
    sizeMilliPoints: 48000,
    weight: ProjectTextWeight.regular,
    alignment: ProjectTextAlignment.center,
    color: ProjectTextColor.white,
    anchor: ProjectTextVerticalAnchor.bottom,
  );

  ProjectTextFormatting copyWith({
    ProjectFontIdentity? font,
    int? sizeMilliPoints,
    ProjectTextWeight? weight,
    ProjectTextAlignment? alignment,
    ProjectTextColor? color,
    ProjectTextVerticalAnchor? anchor,
    int? offsetXBasisPoints,
    int? offsetYBasisPoints,
    ProjectTextBackground? background,
    bool clearBackground = false,
    int? opacityBasisPoints,
    int? lineHeightPermille,
    int? letterSpacingMilliPoints,
  }) => ProjectTextFormatting(
    font: font ?? this.font,
    sizeMilliPoints: sizeMilliPoints ?? this.sizeMilliPoints,
    weight: weight ?? this.weight,
    alignment: alignment ?? this.alignment,
    color: color ?? this.color,
    anchor: anchor ?? this.anchor,
    offsetXBasisPoints: offsetXBasisPoints ?? this.offsetXBasisPoints,
    offsetYBasisPoints: offsetYBasisPoints ?? this.offsetYBasisPoints,
    background: clearBackground ? null : (background ?? this.background),
    opacityBasisPoints: opacityBasisPoints ?? this.opacityBasisPoints,
    lineHeightPermille: lineHeightPermille ?? this.lineHeightPermille,
    letterSpacingMilliPoints:
        letterSpacingMilliPoints ?? this.letterSpacingMilliPoints,
  );

  final ProjectFontIdentity font;
  final int sizeMilliPoints;
  final ProjectTextWeight weight;
  final ProjectTextAlignment alignment;
  final ProjectTextColor color;

  /// Vertical placement of the block on the canvas.
  final ProjectTextVerticalAnchor anchor;

  /// Horizontal and vertical nudge from the anchored position, in basis points
  /// of the canvas, so a caller can place a caption anywhere.
  final int offsetXBasisPoints;
  final int offsetYBasisPoints;

  /// Optional filled box behind the text.
  final ProjectTextBackground? background;

  /// Whole-block opacity; 10000 is fully opaque.
  final int opacityBasisPoints;

  /// Line height as per-mille of the type size; 1320 is the historical value.
  final int lineHeightPermille;

  /// Tracking in milli-points; 0 keeps the shipped spacing.
  final int letterSpacingMilliPoints;
}

class ProjectTimelineTextContent {
  const ProjectTimelineTextContent({
    required this.kind,
    required this.text,
    required this.formatting,
  });

  final ProjectTimelineClipContentKind kind;
  final String text;
  final ProjectTextFormatting formatting;
}

/// One effect on a track, in the same shape a saved look uses.
///
/// Its own class rather than a reuse of the generated `EffectPresetEntryView`,
/// because the app's model must not depend on the bridge's generated types: a
/// codegen change would then ripple through the UI.
class ProjectTrackEffect {
  const ProjectTrackEffect({
    required this.id,
    this.amountMilli,
    this.radiusMilli,
    this.levels,
    this.bypassed = false,
    this.parameters,
  });

  final String id;
  final int? amountMilli;
  final int? radiusMilli;
  final int? levels;
  final bool bypassed;

  /// The parameters exactly as the project stores them, when this effect was READ.
  ///
  /// An effect is stored tagged — `{"kind": "brightness", "parameters":
  /// {"amount_milli": -200}}` — and the flat fields above are the app's view of the
  /// same values. A surface that writes the stack back has to produce the tagged
  /// form, and the parameter NAMES belong to the engine: brightness takes an i16
  /// `amount_milli` where contrast takes a u16 of the same name, and a blur takes a
  /// radius. Carrying the map it read means the page restates a grade without a
  /// second copy of that table here; an effect built by the app leaves this null and
  /// a write says so rather than guessing.
  final Map<String, Object?>? parameters;

  ProjectTrackEffect copyWith({
    bool? bypassed,
    int? amountMilli,
    int? radiusMilli,
    int? levels,
  }) {
    final nextAmount = amountMilli ?? this.amountMilli;
    final nextRadius = radiusMilli ?? this.radiusMilli;
    final nextLevels = levels ?? this.levels;
    final valuesChanged =
        amountMilli != null || radiusMilli != null || levels != null;
    final nextParameters = valuesChanged && parameters != null
        ? trackEffectParameters(
            id: id,
            amountMilli: nextAmount,
            radiusMilli: nextRadius,
            levels: nextLevels,
          )
        : parameters;
    return ProjectTrackEffect(
      id: id,
      amountMilli: nextAmount,
      radiusMilli: nextRadius,
      levels: nextLevels,
      bypassed: bypassed ?? this.bypassed,
      parameters: nextParameters,
    );
  }

  /// Equal when the VALUES match, whichever parameter names carried them.
  ///
  /// [parameters] is the engine's spelling of the same numbers, so two effects that
  /// differ only there are the same effect and a Map's identity comparison would say
  /// otherwise.
  @override
  bool operator ==(Object other) =>
      other is ProjectTrackEffect &&
      other.id == id &&
      other.amountMilli == amountMilli &&
      other.radiusMilli == radiusMilli &&
      other.levels == levels &&
      other.bypassed == bypassed;

  @override
  int get hashCode =>
      Object.hash(id, amountMilli, radiusMilli, levels, bypassed);
}

class ProjectTimelineTrackState {
  const ProjectTimelineTrackState({
    required this.locked,
    required this.visible,
    required this.muted,
    required this.solo,
    this.gainMillidecibels = 0,
    this.panBasisPoints = 0,
    this.effects = const [],
    this.updateEffects = false,
    this.bus,
    this.updateBus = false,
    this.sendBasisPoints = 0,
    this.updateSend = false,
    this.sendIsPreFader = false,
    this.updateSendPreFader = false,
  });

  static const defaults = ProjectTimelineTrackState(
    locked: false,
    visible: true,
    muted: false,
    solo: false,
  );

  final bool locked;
  final bool visible;
  final bool muted;
  final bool solo;

  /// The track's fader, in millidecibels. Applied to everything the track
  /// carries after each clip's own gain and fades, so one setting covers the
  /// whole track and moving a clip within it does not change how loud it is.
  final int gainMillidecibels;

  /// Where the track sits in the stereo field, in basis points.
  final int panBasisPoints;

  /// The named bus this track feeds, or null for the master.
  ///
  /// On the TRACK rather than on each clip because a track is the mixer strip:
  /// moving a clip along its track must not move it in or out of a group.
  final String? bus;

  /// Whether an update writes [bus], including writing null for the master.
  ///
  /// Same rule as [updateEffects], same reason: "back to the master" and "do not
  /// touch the grouping" are both null, and an update that cannot tell them apart
  /// turns Master into a chip that changes colour and nothing else.
  final bool updateBus;

  /// How much of this track goes through [bus], in basis points of its own signal.
  ///
  /// `10000` for a track in a group is "all of it", which is what every project
  /// written before sends existed expects to hear. The middle values are the
  /// point: a voice can go through a room while keeping its dry signal in the mix.
  final int sendBasisPoints;

  /// Whether an update writes [sendBasisPoints].
  ///
  /// Same flag rule as [updateBus]: a share left out of a write means "keep the
  /// share this track has", and writing zero instead would silence a group the
  /// next time somebody moved a fader.
  final bool updateSend;

  /// Whether that share leaves BEFORE this track's fader instead of after it.
  ///
  /// False is the post-fader send every project written before the field had:
  /// pulling the track down pulls the room down with it. True is a parallel tap,
  /// where the fader stops deciding how much reaches the bus and its own output
  /// still reaches the master in full.
  final bool sendIsPreFader;

  /// Whether an update writes [sendIsPreFader].
  ///
  /// A separate flag because how much leaves and where it leaves from are two
  /// decisions: a control that moved the send level must not make a tap a split.
  final bool updateSendPreFader;

  /// Effects this track applies to everything it draws, in evaluation order.
  final List<ProjectTrackEffect> effects;

  /// Whether an update writes [effects] as the track's whole stack.
  ///
  /// A control that moves the fader must leave the grade alone, and an empty list
  /// is also what a track with no grade looks like — so "no stack" and "do not
  /// touch the stack" cannot be the same value.
  final bool updateEffects;

  ProjectTimelineTrackState copyWith({
    bool? locked,
    bool? visible,
    bool? muted,
    bool? solo,
    int? gainMillidecibels,
    int? panBasisPoints,
    List<ProjectTrackEffect>? effects,
    bool updateEffects = false,
    String? bus,
    bool updateBus = false,
    int? sendBasisPoints,
    bool updateSend = false,
    bool? sendIsPreFader,
    bool updateSendPreFader = false,
  }) => ProjectTimelineTrackState(
    locked: locked ?? this.locked,
    visible: visible ?? this.visible,
    muted: muted ?? this.muted,
    solo: solo ?? this.solo,
    gainMillidecibels: gainMillidecibels ?? this.gainMillidecibels,
    panBasisPoints: panBasisPoints ?? this.panBasisPoints,
    effects: effects ?? this.effects,
    updateEffects: updateEffects || effects != null,
    bus: updateBus ? bus : this.bus,
    updateBus: updateBus || bus != null,
    sendBasisPoints: updateSend ? (sendBasisPoints ?? 0) : this.sendBasisPoints,
    updateSend: updateSend || sendBasisPoints != null,
    sendIsPreFader: updateSendPreFader
        ? (sendIsPreFader ?? false)
        : this.sendIsPreFader,
    updateSendPreFader: updateSendPreFader || sendIsPreFader != null,
  );
}

enum ProjectTimelineTrimEdge { start, end }

enum ProjectTimelineSnapOperation { move, trimStart, trimEnd }

enum ProjectTimelineSnapMovingAnchor { none, start, end }

enum ProjectTimelineSnapTargetKind {
  none,
  timelineZero,
  clipStart,
  clipEnd,
  marker,
}

class ProjectTimelineTrack {
  const ProjectTimelineTrack({
    required this.trackId,
    required this.kind,
    required this.clipCount,
    this.state = ProjectTimelineTrackState.defaults,
  });

  final String trackId;
  final ProjectTimelineTrackKind kind;
  final int clipCount;
  final ProjectTimelineTrackState state;
}

/// A named channel several tracks feed.
///
/// A track fader acts on one track. Two voices in the same room cannot share one
/// with a per-clip reverb: each clip runs the room itself, so the two tails sum —
/// louder and thicker than the room anybody asked for. A bus runs its stages ONCE
/// on the summed feeds, which is the whole point of grouping them.
class ProjectAudioBus {
  const ProjectAudioBus({
    required this.id,
    required this.name,
    this.summary = '',
    this.roomDecayMilliseconds = 0,
    this.roomMixHundredths = 0,
    this.muted = false,
    this.solo = false,
    this.gainMillidecibels = 0,
    this.panBasisPoints = 0,
  });

  final String id;
  final String name;

  /// What the bus would do to the sound, in one line, for a picker.
  final String summary;

  /// The room's decay, or 0 when the group has no room.
  final int roomDecayMilliseconds;

  /// The room's mix on the same terms.
  final int roomMixHundredths;

  /// Whether the group's output is silenced.
  ///
  /// On the group rather than on every track feeding it, because that is the work
  /// grouping saves: pulling three tracks down one at a time and putting them back
  /// is what a person groups them to avoid.
  final bool muted;

  /// Whether the group is the one being auditioned.
  final bool solo;

  /// The group's fader, in millidecibels, so a control opens where it is.
  final int gainMillidecibels;

  /// Where the group sits in the stereo field, in basis points.
  final int panBasisPoints;

  /// The same group with its mute and solo set as given.
  ProjectAudioBus withMuteAndSolo({required bool muted, required bool solo}) =>
      ProjectAudioBus(
        id: id,
        name: name,
        summary: summary,
        roomDecayMilliseconds: roomDecayMilliseconds,
        roomMixHundredths: roomMixHundredths,
        muted: muted,
        solo: solo,
        gainMillidecibels: gainMillidecibels,
        panBasisPoints: panBasisPoints,
      );

  /// The same group with its own fader and pan set as given.
  ProjectAudioBus withLevel({
    required int gainMillidecibels,
    required int panBasisPoints,
  }) => ProjectAudioBus(
    id: id,
    name: name,
    summary: summary,
    roomDecayMilliseconds: roomDecayMilliseconds,
    roomMixHundredths: roomMixHundredths,
    muted: muted,
    solo: solo,
    gainMillidecibels: gainMillidecibels,
    panBasisPoints: panBasisPoints,
  );

  /// Whether the group has a room to edit.
  bool get hasRoom => roomDecayMilliseconds > 0;

  /// What a picker shows: the name, and what the bus does if it does anything.
  String get label => summary.isEmpty ? name : '$name — $summary';
}

class ProjectTimelineTracks {
  ProjectTimelineTracks({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required List<ProjectTimelineTrack> items,
    List<ProjectAudioBus> buses = const [],
  }) : items = List.unmodifiable(items),
       buses = List.unmodifiable(buses);

  final String projectId;
  final String projectInstanceId;
  final BigInt projectRevision;
  final List<ProjectTimelineTrack> items;

  /// The named buses this project mixes through, in creation order.
  ///
  /// Travels with the track list because that is what a surface does with it:
  /// explain the tracks it is already drawing. A picker and the rows it labels
  /// arriving from two calls can disagree.
  final List<ProjectAudioBus> buses;
}

/// One shader a project holds.
class ProjectShaderSummary {
  const ProjectShaderSummary({
    required this.id,
    required this.name,
    required this.source,
  });

  final String id;
  final String name;
  final String source;
}

/// One sequence the project holds, as a picker needs it.
class ProjectSequenceSummary {
  const ProjectSequenceSummary({
    required this.id,
    required this.name,
    required this.tracks,
    required this.clips,
    this.sequenceFrameRate,
    this.sequenceCanvas,
  });

  final String id;
  final String name;
  final int tracks;
  final int clips;
  final ProjectRationalRate? sequenceFrameRate;
  final ProjectSequenceCanvas? sequenceCanvas;
}

/// One track inside a held sequence, as a drill-in editor draws it.
class ProjectSequenceTrack {
  const ProjectSequenceTrack({
    required this.trackId,
    required this.kind,
    required this.state,
    required this.clips,
  });

  final String trackId;
  final ProjectTimelineTrackKind kind;
  final ProjectTimelineTrackState state;
  final List<ProjectTimelineClip> clips;
}

/// One held sequence's whole timeline.
///
/// Its own class rather than [ProjectSequenceSummary]: a summary is what a picker shows
/// and this is what an editor draws, and a single class carrying both would make every
/// picker row pay for a timeline it never reads.
class ProjectSequenceTimeline {
  const ProjectSequenceTimeline({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required this.sequenceId,
    required this.name,
    required this.tracks,
    this.markers = const [],
    this.sequenceFrameRate,
    this.sequenceCanvas,
    this.shutterBasisPoints = 0,
  });

  final String projectId;
  final String projectInstanceId;
  final int projectRevision;
  final String sequenceId;
  final String name;
  final List<ProjectSequenceTrack> tracks;

  /// The markers the sequence carries.
  ///
  /// A sequence MAY be marked — `timeline.marker.add` is one of the verbs a sequence may run —
  /// and the panel hid its marker control because this model could not answer the question.
  /// Empty is a real answer: the sequence holds none.
  final List<ProjectTimelineMarker> markers;
  final ProjectRationalRate? sequenceFrameRate;
  final ProjectSequenceCanvas? sequenceCanvas;

  /// How long the sequence's own shutter stays open, in ten-thousandths of a frame.
  ///
  /// The third of the three values the nested programme reads. Zero is a CLOSED shutter —
  /// one sample per frame, no motion blur — which is what a sequence starts at, and the
  /// window could neither see nor set it while the renderer was already integrating it.
  final int shutterBasisPoints;

  /// Every clip in the sequence, across its tracks.
  int get clipCount =>
      tracks.fold(0, (total, track) => total + track.clips.length);
}

class ProjectSequenceList {
  const ProjectSequenceList({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required this.items,
  });

  final String projectId;
  final String projectInstanceId;
  final int projectRevision;
  final List<ProjectSequenceSummary> items;
}

/// One clip's complete serialized content and settings, for the clipboard.
///
/// The JSON strings are the core's own content and settings shapes. A copy
/// reads them from the clip and a paste returns them verbatim, so every
/// clip-level property — source span, rate, transform, effects, animation and
/// audio settings — travels with the clip instead of being rebuilt by hand.
class ProjectTimelineClipSnapshot {
  const ProjectTimelineClipSnapshot({
    required this.contentJson,
    required this.settingsJson,
    required this.timelineDuration,
  });

  final String contentJson;
  final String settingsJson;
  final ProjectRationalTime timelineDuration;
}

class ProjectTimelineClip {
  const ProjectTimelineClip({
    required this.clipId,
    this.contentKind = ProjectTimelineClipContentKind.media,
    this.playbackRate = const ProjectRationalRate(1, 1),
    this.reversed = false,
    this.hasAudio = false,
    this.frozen = false,
    this.mediaId,
    this.mediaName,
    this.text,
    this.formatting,
    required this.timelineStart,
    required this.timelineDuration,
    this.sourceStart,
    this.animated = false,
    this.link,
    this.sequenceId,
    this.sequenceName,
  });

  final String clipId;
  final ProjectTimelineClipContentKind contentKind;

  /// The sequence a [ProjectTimelineClipContentKind.compound] clip draws.
  ///
  /// Absent for every other kind: a media clip names its media, a text clip
  /// carries its text, and only a compound clip names a timeline.
  final String? sequenceId;

  /// The name of the sequence a compound clip draws, for a person to read.
  ///
  /// `sequenceId` is an internal identifier, and the contents panel used to show it — the
  /// defect `mediaName` exists to prevent, in the one surface that exists to say what a
  /// clip contains. Absent when the project no longer holds the sequence, so a dangling
  /// reference reads as "Sequence" rather than as a UUID.
  final String? sequenceName;
  final ProjectRationalRate playbackRate;

  /// Whether the clip walks its source backwards.
  ///
  /// A reversed clip plays silent: the mixer walks a decoded window forward, so
  /// a soundtrack under a backwards picture would contradict the timeline. The
  /// reverse control says so before it applies, and [hasAudio] decides whether
  /// there is anything to disclose.
  final bool reversed;

  /// Whether the clip's media carries an audio stream.
  ///
  /// Reversing a clip with sound silences it, so the control names that
  /// consequence and asks first. A clip with no audio has nothing to disclose
  /// and applies straight away.
  final bool hasAudio;

  /// Whether the clip holds one frame for its whole duration.
  final bool frozen;
  final String? mediaId;

  /// The media file's own name, e.g. `mo1.wav`.
  ///
  /// The bridge sends it with the clip so the timeline never has to look the
  /// media up: the library arrives one page at a time, and a clip whose media
  /// sat on an unloaded page fell back to `Media <id>` — an internal
  /// identifier a person must never be shown.
  final String? mediaName;
  final String? text;
  final ProjectTextFormatting? formatting;
  final ProjectRationalTime timelineStart;
  final ProjectRationalTime timelineDuration;
  final ProjectRationalTime? sourceStart;

  /// Whether the clip carries keyframes on a transform or opacity channel.
  final bool animated;

  /// The group this clip moves with, or null when it moves alone.
  ///
  /// The strip draws a join beside a linked clip and the inspector says what a
  /// drag will take with it. The id itself is never drawn: it is an internal
  /// identifier, and two clips may share one without being the same thing.
  final String? link;

  /// Whether this clip travels with others when it is moved.
  bool get isLinked => link != null;

  ProjectRationalTime get timelineEnd => timelineStart.add(timelineDuration);
}

class ProjectTimelineVisualSettings {
  const ProjectTimelineVisualSettings({
    required this.xMilliCanvas,
    required this.yMilliCanvas,
    required this.scaleXMilli,
    required this.scaleYMilli,
    required this.rotationMilliDegrees,
    required this.anchorXBasisPoints,
    required this.anchorYBasisPoints,
    required this.cropLeftBasisPoints,
    required this.cropTopBasisPoints,
    required this.cropRightBasisPoints,
    required this.cropBottomBasisPoints,
    required this.opacityBasisPoints,
    this.blend = ProjectTimelineBlend.normal,
    this.mask,
    this.chromaKey,
    this.backgroundRemoval,
    this.brightnessAmountMilli = 0,
    this.contrastAmountMilli = 1000,
    this.saturationAmountMilli = 1000,
    this.gaussianBlurRadiusMilli = 0,
    this.exposureStopsMilli = 0,
    this.temperatureAmountMilli = 0,
    this.tintAmountMilli = 0,
    this.vibranceAmountMilli = 0,
    this.vignetteAmountMilli = 0,
    this.sharpenAmountMilli = 0,
    this.sharpenRadiusMilli = 0,
    this.posterizeLevels = 64,
    this.hueRotateDegreesMilli = 0,
    this.motionBlurDistanceMilli = 0,
    this.motionBlurAngleMilliDegrees = 0,
    this.spinBlurSweepMilliDegrees = 0,
    this.zoomBlurAmountBasisPoints = 0,
    this.glowRadiusMilli = 0,
    this.glowAmountBasisPoints = 0,
    this.grainAmountBasisPoints = 0,
    this.grainSizeHundredths = 2,
    this.shadowLiftBasisPoints = 0,
    this.highlightRecoverBasisPoints = 0,
    this.clarityAmountBasisPoints = 0,
    this.clarityRadiusMilli = 24000,
    this.pixelateSizeMilli = 8000,
    this.glitchDistanceMilli = 0,
    this.glitchBandMilli = 60,
    this.edgeDetectAmountBasisPoints = 0,
    this.sketchAmountBasisPoints = 0,
    this.vhsChromaShiftMilli = 0,
    this.vhsScanlineBasisPoints = 0,
    this.transitionIn = ProjectTimelineTransition.none,
    this.transitionInDuration,
    this.transitionInEasing = ProjectTimelineTransitionEasing.steady,
    this.transitionOut = ProjectTimelineTransition.none,
    this.transitionOutDuration,
    this.transitionOutEasing = ProjectTimelineTransitionEasing.steady,
    this.modifiedEffects = const {},
    this.bypassedEffects = 0,
    this.updateEffectBypass = false,
    this.effectStack = const [],
    this.updateEffectStack = false,
    this.updateTransitionIn = false,
    this.updateTransitionOut = false,
    this.curveMaster = '',
    this.curveRed = '',
    this.curveGreen = '',
    this.curveBlue = '',
    this.updateCurves = false,
    this.wheelShadowsBlueAmber = 0,
    this.wheelShadowsGreenMagenta = 0,
    this.wheelShadowsLumaCodes = 0,
    this.wheelMidtonesBlueAmber = 0,
    this.wheelMidtonesGreenMagenta = 0,
    this.wheelMidtonesLumaCodes = 0,
    this.wheelHighlightsBlueAmber = 0,
    this.wheelHighlightsGreenMagenta = 0,
    this.wheelHighlightsLumaCodes = 0,
    this.updateWheels = false,
    this.lutName = '',
    this.lutAmountBasisPoints = 10000,
    this.updateLut = false,
    this.shaderName = '',
    this.shaderAmountBasisPoints = 10000,
    this.shaderParametersMilli = const [],
    this.updateShader = false,
    this.adjustment = false,
    this.updateAdjustment = false,
    this.audio,
    this.cornerPin,
    this.updateBlend = false,
    this.updateMask = false,
    this.updateChromaKey = false,
    this.updateBackgroundRemoval = false,
    this.updateCornerPin = false,
  });

  /// Whether the clip grades what is beneath it instead of drawing a picture.
  final bool adjustment;

  /// Whether an update writes [adjustment]. False means "leave the layer kind
  /// alone", so a panel that only moves the picture cannot turn a grade layer
  /// back into a clip.
  final bool updateAdjustment;

  static const identity = ProjectTimelineVisualSettings(
    curveMaster: '',
    curveRed: '',
    curveGreen: '',
    curveBlue: '',
    updateCurves: true,
    // Reset also drops a lookup table: it is the clip's grade, and a Reset that
    // leaves a table applied is the same defect as a Reset that leaves a curve.
    updateLut: true,
    // And a shader, for the same reason: a Reset that leaves a look on the layer
    // has not reset it.
    updateShader: true,
    // The same for the three wheels: all nine numbers are zero above, and
    // `updateWheels` is what makes the engine write them.
    updateWheels: true,
    xMilliCanvas: 0,
    yMilliCanvas: 0,
    scaleXMilli: 1000,
    scaleYMilli: 1000,
    rotationMilliDegrees: 0,
    anchorXBasisPoints: 5000,
    anchorYBasisPoints: 5000,
    cropLeftBasisPoints: 0,
    cropTopBasisPoints: 0,
    cropRightBasisPoints: 0,
    cropBottomBasisPoints: 0,
    opacityBasisPoints: 10000,
    blend: ProjectTimelineBlend.normal,
    // Reset also drops a mask and a chroma key: both are part of what the clip
    // looks like, and leaving either behind is a Reset that resets most of the
    // clip. Writing them is only possible because the flags below say so.
    updateBlend: true,
    updateMask: true,
    updateChromaKey: true,
    updateBackgroundRemoval: true,
    brightnessAmountMilli: 0,
    contrastAmountMilli: 1000,
    saturationAmountMilli: 1000,
    gaussianBlurRadiusMilli: 0,
    transitionIn: ProjectTimelineTransition.none,
    transitionOut: ProjectTimelineTransition.none,
    modifiedEffects: {
      ProjectTimelineEffectKind.brightness,
      ProjectTimelineEffectKind.contrast,
      ProjectTimelineEffectKind.saturation,
      ProjectTimelineEffectKind.gaussianBlur,
      // Every effect the panel can write has to be reset, not only the four the
      // stack started with. A reset that leaves exposure, vibrance or a vignette
      // in place is a button that says "Reset" and resets most of the clip — the
      // colour a person just applied survives the thing whose only job is to
      // remove it.
      ProjectTimelineEffectKind.exposure,
      ProjectTimelineEffectKind.temperature,
      ProjectTimelineEffectKind.tint,
      ProjectTimelineEffectKind.vibrance,
      ProjectTimelineEffectKind.vignette,
      ProjectTimelineEffectKind.sharpen,
      ProjectTimelineEffectKind.posterize,
      ProjectTimelineEffectKind.hueRotate,
    },
    updateTransitionIn: true,
    updateTransitionOut: true,
    // The stack is written whole, so a reset empties it rather than relying on
    // every value happening to be neutral.
    updateEffectStack: true,
    updateEffectBypass: true,
  );

  final int xMilliCanvas;
  final int yMilliCanvas;
  final int scaleXMilli;
  final int scaleYMilli;
  final int rotationMilliDegrees;
  final int anchorXBasisPoints;
  final int anchorYBasisPoints;
  final int cropLeftBasisPoints;
  final int cropTopBasisPoints;
  final int cropRightBasisPoints;
  final int cropBottomBasisPoints;
  final int opacityBasisPoints;

  /// How this layer composites over whatever is already in the frame.
  final ProjectTimelineBlend blend;

  /// What part of this layer stays visible, or null for all of it.
  final ProjectTimelineMask? mask;

  /// Where the layer's four corners go, or null for the frame as shot.
  ///
  /// A pin is not a transform: a transform moves a rectangle and leaves it a
  /// rectangle, while a pin puts each corner wherever it is asked, which is how
  /// a flat picture sits on a surface that leans away from the camera.
  final ProjectTimelineCornerPin? cornerPin;

  /// A colour in this layer that becomes transparent, or null.
  final ProjectTimelineChromaKey? chromaKey;

  /// Model-assisted alpha matting for this layer, or null for none.
  final ProjectTimelineBackgroundRemoval? backgroundRemoval;

  /// Tone curves as `input:output` pairs, one string per curve. Empty means the
  /// curve is the identity. The text form is the storage form so the panel shows
  /// back exactly what the engine holds.
  final String curveMaster;
  final String curveRed;
  final String curveGreen;
  final String curveBlue;

  /// Whether this update writes the curve set, so a caller that only moves a
  /// clip does not blank a grade it never mentioned.
  final bool updateCurves;

  /// Shadow, midtone and highlight wheels: two colour axes and a brightness
  /// slider each, in the units the engine stores. Nine plain numbers so a
  /// caller that moves one wheel cannot accidentally reshuffle the others.
  final int wheelShadowsBlueAmber;
  final int wheelShadowsGreenMagenta;
  final int wheelShadowsLumaCodes;
  final int wheelMidtonesBlueAmber;
  final int wheelMidtonesGreenMagenta;
  final int wheelMidtonesLumaCodes;
  final int wheelHighlightsBlueAmber;
  final int wheelHighlightsGreenMagenta;
  final int wheelHighlightsLumaCodes;

  /// Whether this update writes the wheels, so a caller editing a crop does not
  /// clear a grade it never mentioned.
  final bool updateWheels;

  /// The lookup table this clip names, empty for none, and how much of it.
  final String lutName;
  final int lutAmountBasisPoints;

  /// The shader this clip names, empty for none, and how much of it to mix in.
  final String shaderName;
  final int shaderAmountBasisPoints;

  /// The values the shader reads, in thousandths, so the file and the device agree
  /// on the number a person typed.
  final List<int> shaderParametersMilli;

  /// Whether an update writes the shader reference at all.
  final bool updateShader;

  /// Whether this update writes the table reference, so a caller editing a crop
  /// does not clear a grade it never mentioned.
  final bool updateLut;
  final int brightnessAmountMilli;
  final int contrastAmountMilli;
  final int saturationAmountMilli;
  final int gaussianBlurRadiusMilli;

  /// Photographic exposure in milli-stops, a multiplier of 2^stops. Distinct
  /// from brightness, which adds a constant instead of scaling.
  final int exposureStopsMilli;

  /// White balance: temperature trades blue for amber, tint trades green for
  /// magenta.
  final int temperatureAmountMilli;
  final int tintAmountMilli;

  /// Saturation weighted by how saturated a pixel already is.
  final int vibranceAmountMilli;
  final int vignetteAmountMilli;

  /// Unsharp mask strength and the radius of the blur it subtracts.
  final int sharpenAmountMilli;
  final int sharpenRadiusMilli;

  /// Colour levels per channel; 64 is the identity (everything is a level).
  final int posterizeLevels;
  final int hueRotateDegreesMilli;

  /// How far a motion-blur streak reaches, in milli-pixels of the composition.
  final int motionBlurDistanceMilli;

  /// Which way the streak runs, in milli-degrees clockwise from the right.
  final int motionBlurAngleMilliDegrees;

  /// How far a spin blur sweeps its arc, in milli-degrees.
  final int spinBlurSweepMilliDegrees;

  /// How far a zoom blur reaches toward the centre, in basis points.
  final int zoomBlurAmountBasisPoints;

  /// How far a glow spreads, in milli-pixels of the composition.
  final int glowRadiusMilli;

  /// How much of the glow is added back, in basis points.
  final int glowAmountBasisPoints;

  /// How strong the film grain is, in basis points of full scale.
  final int grainAmountBasisPoints;

  /// How coarse the grain is, in hundredths of the seed step.
  final int grainSizeHundredths;

  /// How far the shadows are lifted, in basis points of a gamma change.
  final int shadowLiftBasisPoints;

  /// How far the highlights are rolled off, in basis points of full recovery.
  final int highlightRecoverBasisPoints;

  /// Local contrast: how much of each pixel's difference from its wide
  /// neighbourhood to add back, in basis points of 1.0.
  final int clarityAmountBasisPoints;

  /// Radius of that neighbourhood, in milli-pixels of the composition.
  final int clarityRadiusMilli;

  /// Block edge for the pixelate look, in milli-pixels of the composition.
  final int pixelateSizeMilli;

  /// How far a displaced band of the glitch look travels, in milli-pixels of the
  /// composition, and how tall the bands are, in thousandths of the picture
  /// height.
  final int glitchDistanceMilli;
  final int glitchBandMilli;

  /// How much of the picture's edges the detector and the sketch keep, in basis
  /// points of 1.0.
  final int edgeDetectAmountBasisPoints;
  final int sketchAmountBasisPoints;

  /// How far the tape look separates colour from luma, in milli-pixels, and how
  /// strongly it darkens alternate rows, in basis points.
  final int vhsChromaShiftMilli;
  final int vhsScanlineBasisPoints;

  /// The clip's own sound, present on a video clip that carries audio. A
  /// visual update that leaves this null does not rewrite the clip's sound.
  final ProjectTimelineAudioSettings? audio;
  final ProjectTimelineTransition transitionIn;
  final ProjectRationalTime? transitionInDuration;

  /// How the incoming join spends its time. Steady is the engine's default, so a
  /// clip whose settings were never opened keeps whatever curve it has.
  final ProjectTimelineTransitionEasing transitionInEasing;
  final ProjectTimelineTransition transitionOut;
  final ProjectRationalTime? transitionOutDuration;
  final ProjectTimelineTransitionEasing transitionOutEasing;
  final Set<ProjectTimelineEffectKind> modifiedEffects;

  /// One bit per entry of the clip's effect stack, set when that entry is
  /// switched off. A bypass keeps the effect and its parameters; the mask only
  /// says which entries are not drawn.
  final int bypassedEffects;

  /// The clip's effect stack in evaluation order, as the bridge's kind codes.
  ///
  /// The bypass mask is an index into this, so a control that offers a toggle
  /// needs it; a mask without the order cannot say which bit is which effect.
  final List<int> effectStack;

  /// Whether this update writes [effectStack] as the clip's whole stack.
  ///
  /// It is the only way to say "in this order" or "without that one": the
  /// per-kind values can change a parameter and add an entry, never reorder or
  /// remove one.
  final bool updateEffectStack;

  /// Whether an update writes the bypass mask. A caller that changes a
  /// parameter must not reset a bypass it was not asked about.
  final bool updateEffectBypass;
  final bool updateTransitionIn;
  final bool updateTransitionOut;

  /// Whether an update writes [blend]. False means "leave the mode alone", so a
  /// caller that only moves the picture cannot reset the compositing mode the
  /// user picked. The bridge writes whatever it is told, so a caller that omits
  /// this flag and still carries a value would be stating a mode it never
  /// chose — the flag is the difference between "the same mode" and "no
  /// opinion".
  final bool updateBlend;

  /// Whether an update writes [cornerPin]. False leaves the existing corners,
  /// so a panel that only changes a mask cannot straighten a pin.
  final bool updateCornerPin;

  /// Whether an update writes [mask]. False leaves the existing mask, which is
  /// also why `null` alone cannot mean "remove the mask": an absent mask and an
  /// unmentioned one are different requests.
  final bool updateMask;

  /// Whether an update writes [chromaKey]. The key's colour defaults to green,
  /// so a caller that omits this flag and carries no key would otherwise ask for
  /// a green screen it never asked for.
  final bool updateChromaKey;

  /// Whether an update writes [backgroundRemoval].
  final bool updateBackgroundRemoval;

  /// A copy of this value with the named fields replaced.
  ///
  /// Every field is here on purpose: the viewer gesture and the Reset button
  /// both used to rebuild this value by hand, and a hand-written rebuild drops
  /// whatever its author did not think about — a mask, a key colour, a grade —
  /// on a gesture that only moved the picture. Anything added to this class must
  /// be added here too, and `inspector_field_registry_test.dart` fails when it is
  /// not.
  ProjectTimelineVisualSettings copyWith({
    bool? adjustment,
    bool? updateAdjustment,
    int? xMilliCanvas,
    int? yMilliCanvas,
    int? scaleXMilli,
    int? scaleYMilli,
    int? rotationMilliDegrees,
    int? anchorXBasisPoints,
    int? anchorYBasisPoints,
    int? cropLeftBasisPoints,
    int? cropTopBasisPoints,
    int? cropRightBasisPoints,
    int? cropBottomBasisPoints,
    int? opacityBasisPoints,
    ProjectTimelineBlend? blend,
    ProjectTimelineMask? mask,
    ProjectTimelineCornerPin? cornerPin,
    ProjectTimelineChromaKey? chromaKey,
    ProjectTimelineBackgroundRemoval? backgroundRemoval,
    String? curveMaster,
    String? curveRed,
    String? curveGreen,
    String? curveBlue,
    bool? updateCurves,
    int? wheelShadowsBlueAmber,
    int? wheelShadowsGreenMagenta,
    int? wheelShadowsLumaCodes,
    int? wheelMidtonesBlueAmber,
    int? wheelMidtonesGreenMagenta,
    int? wheelMidtonesLumaCodes,
    int? wheelHighlightsBlueAmber,
    int? wheelHighlightsGreenMagenta,
    int? wheelHighlightsLumaCodes,
    bool? updateWheels,
    String? lutName,
    int? lutAmountBasisPoints,
    bool? updateLut,
    String? shaderName,
    int? shaderAmountBasisPoints,
    List<int>? shaderParametersMilli,
    bool? updateShader,
    int? brightnessAmountMilli,
    int? contrastAmountMilli,
    int? saturationAmountMilli,
    int? gaussianBlurRadiusMilli,
    int? exposureStopsMilli,
    int? temperatureAmountMilli,
    int? tintAmountMilli,
    int? vibranceAmountMilli,
    int? vignetteAmountMilli,
    int? sharpenAmountMilli,
    int? sharpenRadiusMilli,
    int? posterizeLevels,
    int? hueRotateDegreesMilli,
    int? motionBlurDistanceMilli,
    int? motionBlurAngleMilliDegrees,
    int? spinBlurSweepMilliDegrees,
    int? zoomBlurAmountBasisPoints,
    int? glowRadiusMilli,
    int? glowAmountBasisPoints,
    int? grainAmountBasisPoints,
    int? grainSizeHundredths,
    int? shadowLiftBasisPoints,
    int? highlightRecoverBasisPoints,
    int? clarityAmountBasisPoints,
    int? clarityRadiusMilli,
    int? pixelateSizeMilli,
    int? glitchDistanceMilli,
    int? glitchBandMilli,
    int? edgeDetectAmountBasisPoints,
    int? sketchAmountBasisPoints,
    int? vhsChromaShiftMilli,
    int? vhsScanlineBasisPoints,
    ProjectTimelineAudioSettings? audio,
    ProjectTimelineTransition? transitionIn,
    ProjectRationalTime? transitionInDuration,
    ProjectTimelineTransitionEasing? transitionInEasing,
    ProjectTimelineTransition? transitionOut,
    ProjectRationalTime? transitionOutDuration,
    ProjectTimelineTransitionEasing? transitionOutEasing,
    Set<ProjectTimelineEffectKind>? modifiedEffects,
    int? bypassedEffects,
    List<int>? effectStack,
    bool? updateEffectStack,
    bool? updateEffectBypass,
    bool? updateTransitionIn,
    bool? updateTransitionOut,
    bool? updateBlend,
    bool? updateMask,
    bool? updateChromaKey,
    bool? updateBackgroundRemoval,
    bool? updateCornerPin,
    bool clearMask = false,
    bool clearCornerPin = false,
    bool clearChromaKey = false,
    bool clearBackgroundRemoval = false,
    bool clearAudio = false,
    bool clearTransitionInDuration = false,
    bool clearTransitionOutDuration = false,
  }) => ProjectTimelineVisualSettings(
    adjustment: adjustment ?? this.adjustment,
    updateAdjustment: updateAdjustment ?? this.updateAdjustment,
    xMilliCanvas: xMilliCanvas ?? this.xMilliCanvas,
    yMilliCanvas: yMilliCanvas ?? this.yMilliCanvas,
    scaleXMilli: scaleXMilli ?? this.scaleXMilli,
    scaleYMilli: scaleYMilli ?? this.scaleYMilli,
    rotationMilliDegrees: rotationMilliDegrees ?? this.rotationMilliDegrees,
    anchorXBasisPoints: anchorXBasisPoints ?? this.anchorXBasisPoints,
    anchorYBasisPoints: anchorYBasisPoints ?? this.anchorYBasisPoints,
    cropLeftBasisPoints: cropLeftBasisPoints ?? this.cropLeftBasisPoints,
    cropTopBasisPoints: cropTopBasisPoints ?? this.cropTopBasisPoints,
    cropRightBasisPoints: cropRightBasisPoints ?? this.cropRightBasisPoints,
    cropBottomBasisPoints: cropBottomBasisPoints ?? this.cropBottomBasisPoints,
    opacityBasisPoints: opacityBasisPoints ?? this.opacityBasisPoints,
    blend: blend ?? this.blend,
    mask: clearMask ? null : (mask ?? this.mask),
    cornerPin: clearCornerPin ? null : (cornerPin ?? this.cornerPin),
    chromaKey: clearChromaKey ? null : (chromaKey ?? this.chromaKey),
    backgroundRemoval: clearBackgroundRemoval
        ? null
        : (backgroundRemoval ?? this.backgroundRemoval),
    curveMaster: curveMaster ?? this.curveMaster,
    curveRed: curveRed ?? this.curveRed,
    curveGreen: curveGreen ?? this.curveGreen,
    curveBlue: curveBlue ?? this.curveBlue,
    updateCurves: updateCurves ?? this.updateCurves,
    wheelShadowsBlueAmber: wheelShadowsBlueAmber ?? this.wheelShadowsBlueAmber,
    wheelShadowsGreenMagenta:
        wheelShadowsGreenMagenta ?? this.wheelShadowsGreenMagenta,
    wheelShadowsLumaCodes: wheelShadowsLumaCodes ?? this.wheelShadowsLumaCodes,
    wheelMidtonesBlueAmber:
        wheelMidtonesBlueAmber ?? this.wheelMidtonesBlueAmber,
    wheelMidtonesGreenMagenta:
        wheelMidtonesGreenMagenta ?? this.wheelMidtonesGreenMagenta,
    wheelMidtonesLumaCodes:
        wheelMidtonesLumaCodes ?? this.wheelMidtonesLumaCodes,
    wheelHighlightsBlueAmber:
        wheelHighlightsBlueAmber ?? this.wheelHighlightsBlueAmber,
    wheelHighlightsGreenMagenta:
        wheelHighlightsGreenMagenta ?? this.wheelHighlightsGreenMagenta,
    wheelHighlightsLumaCodes:
        wheelHighlightsLumaCodes ?? this.wheelHighlightsLumaCodes,
    updateWheels: updateWheels ?? this.updateWheels,
    lutName: lutName ?? this.lutName,
    lutAmountBasisPoints: lutAmountBasisPoints ?? this.lutAmountBasisPoints,
    updateLut: updateLut ?? this.updateLut,
    shaderName: shaderName ?? this.shaderName,
    shaderAmountBasisPoints:
        shaderAmountBasisPoints ?? this.shaderAmountBasisPoints,
    shaderParametersMilli: shaderParametersMilli ?? this.shaderParametersMilli,
    updateShader: updateShader ?? this.updateShader,
    brightnessAmountMilli: brightnessAmountMilli ?? this.brightnessAmountMilli,
    contrastAmountMilli: contrastAmountMilli ?? this.contrastAmountMilli,
    saturationAmountMilli: saturationAmountMilli ?? this.saturationAmountMilli,
    gaussianBlurRadiusMilli:
        gaussianBlurRadiusMilli ?? this.gaussianBlurRadiusMilli,
    exposureStopsMilli: exposureStopsMilli ?? this.exposureStopsMilli,
    temperatureAmountMilli:
        temperatureAmountMilli ?? this.temperatureAmountMilli,
    tintAmountMilli: tintAmountMilli ?? this.tintAmountMilli,
    vibranceAmountMilli: vibranceAmountMilli ?? this.vibranceAmountMilli,
    vignetteAmountMilli: vignetteAmountMilli ?? this.vignetteAmountMilli,
    sharpenAmountMilli: sharpenAmountMilli ?? this.sharpenAmountMilli,
    sharpenRadiusMilli: sharpenRadiusMilli ?? this.sharpenRadiusMilli,
    posterizeLevels: posterizeLevels ?? this.posterizeLevels,
    hueRotateDegreesMilli: hueRotateDegreesMilli ?? this.hueRotateDegreesMilli,
    motionBlurDistanceMilli:
        motionBlurDistanceMilli ?? this.motionBlurDistanceMilli,
    motionBlurAngleMilliDegrees:
        motionBlurAngleMilliDegrees ?? this.motionBlurAngleMilliDegrees,
    spinBlurSweepMilliDegrees:
        spinBlurSweepMilliDegrees ?? this.spinBlurSweepMilliDegrees,
    zoomBlurAmountBasisPoints:
        zoomBlurAmountBasisPoints ?? this.zoomBlurAmountBasisPoints,
    glowRadiusMilli: glowRadiusMilli ?? this.glowRadiusMilli,
    glowAmountBasisPoints: glowAmountBasisPoints ?? this.glowAmountBasisPoints,
    grainAmountBasisPoints:
        grainAmountBasisPoints ?? this.grainAmountBasisPoints,
    grainSizeHundredths: grainSizeHundredths ?? this.grainSizeHundredths,
    shadowLiftBasisPoints: shadowLiftBasisPoints ?? this.shadowLiftBasisPoints,
    highlightRecoverBasisPoints:
        highlightRecoverBasisPoints ?? this.highlightRecoverBasisPoints,
    clarityAmountBasisPoints:
        clarityAmountBasisPoints ?? this.clarityAmountBasisPoints,
    clarityRadiusMilli: clarityRadiusMilli ?? this.clarityRadiusMilli,
    pixelateSizeMilli: pixelateSizeMilli ?? this.pixelateSizeMilli,
    glitchDistanceMilli: glitchDistanceMilli ?? this.glitchDistanceMilli,
    glitchBandMilli: glitchBandMilli ?? this.glitchBandMilli,
    edgeDetectAmountBasisPoints:
        edgeDetectAmountBasisPoints ?? this.edgeDetectAmountBasisPoints,
    sketchAmountBasisPoints:
        sketchAmountBasisPoints ?? this.sketchAmountBasisPoints,
    vhsChromaShiftMilli: vhsChromaShiftMilli ?? this.vhsChromaShiftMilli,
    vhsScanlineBasisPoints:
        vhsScanlineBasisPoints ?? this.vhsScanlineBasisPoints,
    audio: clearAudio ? null : (audio ?? this.audio),
    transitionIn: transitionIn ?? this.transitionIn,
    transitionInDuration: clearTransitionInDuration
        ? null
        : (transitionInDuration ?? this.transitionInDuration),
    transitionInEasing: transitionInEasing ?? this.transitionInEasing,
    transitionOut: transitionOut ?? this.transitionOut,
    transitionOutDuration: clearTransitionOutDuration
        ? null
        : (transitionOutDuration ?? this.transitionOutDuration),
    transitionOutEasing: transitionOutEasing ?? this.transitionOutEasing,
    modifiedEffects: modifiedEffects ?? this.modifiedEffects,
    bypassedEffects: bypassedEffects ?? this.bypassedEffects,
    effectStack: effectStack ?? this.effectStack,
    updateEffectStack: updateEffectStack ?? this.updateEffectStack,
    updateEffectBypass: updateEffectBypass ?? this.updateEffectBypass,
    updateTransitionIn: updateTransitionIn ?? this.updateTransitionIn,
    updateTransitionOut: updateTransitionOut ?? this.updateTransitionOut,
    updateBlend: updateBlend ?? this.updateBlend,
    updateMask: updateMask ?? this.updateMask,
    updateChromaKey: updateChromaKey ?? this.updateChromaKey,
    updateBackgroundRemoval:
        updateBackgroundRemoval ?? this.updateBackgroundRemoval,
    updateCornerPin: updateCornerPin ?? this.updateCornerPin,
  );
}

/// How a layer composites over the picture already in the frame.
///
/// The order and the names are the wire contract: `code` is the compositor's
/// own number, and `wireName` is what the CLI and MCP accept.
enum ProjectTimelineBlend {
  normal(0, 'normal'),
  multiply(1, 'multiply'),
  screen(2, 'screen'),
  overlay(3, 'overlay'),
  add(4, 'add'),
  darken(5, 'darken'),
  lighten(6, 'lighten'),
  difference(7, 'difference'),
  hardLight(8, 'hard_light'),
  softLight(9, 'soft_light');

  const ProjectTimelineBlend(this.code, this.wireName);

  final int code;
  final String wireName;

  static ProjectTimelineBlend fromCode(int code) => values.firstWhere(
    (blend) => blend.code == code,
    orElse: () => ProjectTimelineBlend.normal,
  );

  String get label => switch (this) {
    ProjectTimelineBlend.normal => 'Normal',
    ProjectTimelineBlend.multiply => 'Multiply',
    ProjectTimelineBlend.screen => 'Screen',
    ProjectTimelineBlend.overlay => 'Overlay',
    ProjectTimelineBlend.add => 'Add',
    ProjectTimelineBlend.darken => 'Darken',
    ProjectTimelineBlend.lighten => 'Lighten',
    ProjectTimelineBlend.difference => 'Difference',
    ProjectTimelineBlend.hardLight => 'Hard light',
    ProjectTimelineBlend.softLight => 'Soft light',
  };
}

/// The shape a mask cuts out of its layer.
enum ProjectMaskShape {
  rectangle(1, 'rectangle', 'Rectangle'),
  ellipse(2, 'ellipse', 'Ellipse');

  const ProjectMaskShape(this.code, this.wireName, this.label);

  final int code;
  final String wireName;
  final String label;

  static ProjectMaskShape fromCode(int code) => values.firstWhere(
    (shape) => shape.code == code,
    orElse: () => ProjectMaskShape.rectangle,
  );
}

/// What part of a layer stays visible.
///
/// Geometry is in basis points of the layer's own size — 10 000 is its whole
/// width or height — so the mask follows the picture through every transform
/// instead of being pinned to the canvas.
class ProjectTimelineMask {
  const ProjectTimelineMask({
    this.shape = ProjectMaskShape.rectangle,
    this.centreXBasisPoints = 5000,
    this.centreYBasisPoints = 5000,
    this.widthBasisPoints = 10000,
    this.heightBasisPoints = 10000,
    this.rotationMilliDegrees = 0,
    this.featherBasisPoints = 0,
    this.inverted = false,
  });

  final ProjectMaskShape shape;
  final int centreXBasisPoints;
  final int centreYBasisPoints;
  final int widthBasisPoints;
  final int heightBasisPoints;
  final int rotationMilliDegrees;
  final int featherBasisPoints;
  final bool inverted;

  ProjectTimelineMask copyWith({
    ProjectMaskShape? shape,
    int? centreXBasisPoints,
    int? centreYBasisPoints,
    int? widthBasisPoints,
    int? heightBasisPoints,
    int? rotationMilliDegrees,
    int? featherBasisPoints,
    bool? inverted,
  }) => ProjectTimelineMask(
    shape: shape ?? this.shape,
    centreXBasisPoints: centreXBasisPoints ?? this.centreXBasisPoints,
    centreYBasisPoints: centreYBasisPoints ?? this.centreYBasisPoints,
    widthBasisPoints: widthBasisPoints ?? this.widthBasisPoints,
    heightBasisPoints: heightBasisPoints ?? this.heightBasisPoints,
    rotationMilliDegrees: rotationMilliDegrees ?? this.rotationMilliDegrees,
    featherBasisPoints: featherBasisPoints ?? this.featherBasisPoints,
    inverted: inverted ?? this.inverted,
  );

  @override
  bool operator ==(Object other) =>
      other is ProjectTimelineMask &&
      other.shape == shape &&
      other.centreXBasisPoints == centreXBasisPoints &&
      other.centreYBasisPoints == centreYBasisPoints &&
      other.widthBasisPoints == widthBasisPoints &&
      other.heightBasisPoints == heightBasisPoints &&
      other.rotationMilliDegrees == rotationMilliDegrees &&
      other.featherBasisPoints == featherBasisPoints &&
      other.inverted == inverted;

  @override
  int get hashCode => Object.hash(
    shape,
    centreXBasisPoints,
    centreYBasisPoints,
    widthBasisPoints,
    heightBasisPoints,
    rotationMilliDegrees,
    featherBasisPoints,
    inverted,
  );
}

/// One corner of a pinned layer, in basis points of the layer's own width and
/// height.
///
/// The numbers are not clamped to 0..10000: a pin exists to put a corner where
/// the picture is not, and a wedge that leans off the canvas is a normal pin.
class ProjectCorner {
  const ProjectCorner({this.xBasisPoints = 0, this.yBasisPoints = 0});

  final int xBasisPoints;
  final int yBasisPoints;

  ProjectCorner copyWith({int? xBasisPoints, int? yBasisPoints}) =>
      ProjectCorner(
        xBasisPoints: xBasisPoints ?? this.xBasisPoints,
        yBasisPoints: yBasisPoints ?? this.yBasisPoints,
      );

  @override
  bool operator ==(Object other) =>
      other is ProjectCorner &&
      other.xBasisPoints == xBasisPoints &&
      other.yBasisPoints == yBasisPoints;

  @override
  int get hashCode => Object.hash(xBasisPoints, yBasisPoints);
}

/// Where a layer's four corners go.
///
/// The identity puts every corner on the frame, so a clip with no pin and a clip
/// with an identity pin draw the same picture — which is why the engine stores
/// the identity as "no pin" rather than eight numbers.
class ProjectTimelineCornerPin {
  const ProjectTimelineCornerPin({
    this.topLeft = const ProjectCorner(),
    this.topRight = const ProjectCorner(xBasisPoints: 10000, yBasisPoints: 0),
    this.bottomRight = const ProjectCorner(
      xBasisPoints: 10000,
      yBasisPoints: 10000,
    ),
    this.bottomLeft = const ProjectCorner(xBasisPoints: 0, yBasisPoints: 10000),
  });

  final ProjectCorner topLeft;
  final ProjectCorner topRight;
  final ProjectCorner bottomRight;
  final ProjectCorner bottomLeft;

  static const identity = ProjectTimelineCornerPin();

  /// The corners clockwise from the top left, which is the order the four
  /// handles are drawn and hit-tested in.
  List<ProjectCorner> get corners => [
    topLeft,
    topRight,
    bottomRight,
    bottomLeft,
  ];

  bool get isIdentity => this == identity;

  /// Whether the four corners still make a quad the compositor can solve.
  ///
  /// The test is the one `CornerPin::is_valid` makes in Rust: the four signed
  /// triangle areas must all point the same way. A folded or collapsed quad has
  /// no projective transform, so it is refused here rather than sent to a
  /// bridge that answers INVALID_CORNER_PIN.
  bool get isValid {
    final points = corners;
    for (var index = 0; index < 4; index++) {
      final a = points[index];
      final b = points[(index + 1) % 4];
      final c = points[(index + 2) % 4];
      final cross =
          (b.xBasisPoints - a.xBasisPoints) *
              (c.yBasisPoints - a.yBasisPoints) -
          (b.yBasisPoints - a.yBasisPoints) * (c.xBasisPoints - a.xBasisPoints);
      if (cross <= 0) return false;
    }
    return corners.every(
      (corner) =>
          corner.xBasisPoints.abs() <= 100000 &&
          corner.yBasisPoints.abs() <= 100000,
    );
  }

  ProjectTimelineCornerPin copyWith({
    ProjectCorner? topLeft,
    ProjectCorner? topRight,
    ProjectCorner? bottomRight,
    ProjectCorner? bottomLeft,
  }) => ProjectTimelineCornerPin(
    topLeft: topLeft ?? this.topLeft,
    topRight: topRight ?? this.topRight,
    bottomRight: bottomRight ?? this.bottomRight,
    bottomLeft: bottomLeft ?? this.bottomLeft,
  );

  /// The pin with corner [index] replaced, in the same clockwise order as
  /// [corners].
  ProjectTimelineCornerPin withCorner(int index, ProjectCorner corner) =>
      switch (index) {
        0 => copyWith(topLeft: corner),
        1 => copyWith(topRight: corner),
        2 => copyWith(bottomRight: corner),
        _ => copyWith(bottomLeft: corner),
      };

  @override
  bool operator ==(Object other) =>
      other is ProjectTimelineCornerPin &&
      other.topLeft == topLeft &&
      other.topRight == topRight &&
      other.bottomRight == bottomRight &&
      other.bottomLeft == bottomLeft;

  @override
  int get hashCode => Object.hash(topLeft, topRight, bottomRight, bottomLeft);
}

/// A colour that becomes transparent, with the matte around it.
///
/// The matte is computed in chroma, not in RGB, so a screen does not have to be
/// evenly lit for the key to work: two pixels that differ only in brightness
/// share a matte.
/// Model-assisted alpha matting for one layer.
class ProjectTimelineBackgroundRemoval {
  const ProjectTimelineBackgroundRemoval({
    required this.modelId,
    this.edgeShiftBasisPoints = 0,
    this.featherBasisPoints = 0,
  });

  /// Installed model identity: `u2netp` or `isnet-general`.
  final String modelId;
  final int edgeShiftBasisPoints;
  final int featherBasisPoints;
}

class ProjectTimelineChromaKey {
  const ProjectTimelineChromaKey({
    this.red = 0,
    this.green = 255,
    this.blue = 0,
    this.similarityBasisPoints = 4000,
    this.smoothnessBasisPoints = 1000,
    this.spillBasisPoints = 5000,
  });

  final int red;
  final int green;
  final int blue;
  final int similarityBasisPoints;
  final int smoothnessBasisPoints;
  final int spillBasisPoints;

  int get argb => 0xFF000000 | (red << 16) | (green << 8) | blue;

  /// A key with no matte removes nothing, which is what the project stores when
  /// the user asks for none.
  bool get removesNothing =>
      similarityBasisPoints == 0 && smoothnessBasisPoints == 0;

  ProjectTimelineChromaKey copyWith({
    int? red,
    int? green,
    int? blue,
    int? similarityBasisPoints,
    int? smoothnessBasisPoints,
    int? spillBasisPoints,
  }) => ProjectTimelineChromaKey(
    red: red ?? this.red,
    green: green ?? this.green,
    blue: blue ?? this.blue,
    similarityBasisPoints: similarityBasisPoints ?? this.similarityBasisPoints,
    smoothnessBasisPoints: smoothnessBasisPoints ?? this.smoothnessBasisPoints,
    spillBasisPoints: spillBasisPoints ?? this.spillBasisPoints,
  );

  @override
  bool operator ==(Object other) =>
      other is ProjectTimelineChromaKey &&
      other.red == red &&
      other.green == green &&
      other.blue == blue &&
      other.similarityBasisPoints == similarityBasisPoints &&
      other.smoothnessBasisPoints == smoothnessBasisPoints &&
      other.spillBasisPoints == spillBasisPoints;

  @override
  int get hashCode => Object.hash(
    red,
    green,
    blue,
    similarityBasisPoints,
    smoothnessBasisPoints,
    spillBasisPoints,
  );
}

/// How a transition spends its time between its two ends.
///
/// A kind says what the join looks like; this says how fast it gets there. The
/// engine stores it on the transition and shapes the progress with it BEFORE the
/// kind draws, so the same curve applies to every kind.
enum ProjectTimelineTransitionEasing {
  steady,
  accelerating,
  settling,
  deliberate,
}

extension ProjectTimelineTransitionEasingPresentation
    on ProjectTimelineTransitionEasing {
  /// The bridge's own code. `0` is steady and MUST keep its number: a view saved
  /// before easing existed carries it.
  int get code => switch (this) {
    ProjectTimelineTransitionEasing.steady => 0,
    ProjectTimelineTransitionEasing.accelerating => 1,
    ProjectTimelineTransitionEasing.settling => 2,
    ProjectTimelineTransitionEasing.deliberate => 3,
  };

  /// The word the panel puts on the control.
  String get label => switch (this) {
    ProjectTimelineTransitionEasing.steady => "Steady",
    ProjectTimelineTransitionEasing.accelerating => "Accelerating",
    ProjectTimelineTransitionEasing.settling => "Settling",
    ProjectTimelineTransitionEasing.deliberate => "Deliberate",
  };

  /// One line saying what changes on screen, because "Settling" alone does not
  /// tell a person whether the join starts fast.
  String get explanation => switch (this) {
    ProjectTimelineTransitionEasing.steady =>
      "The join changes at the same rate throughout.",
    ProjectTimelineTransitionEasing.accelerating =>
      "Starts slowly and picks up speed into the end.",
    ProjectTimelineTransitionEasing.settling =>
      "Starts fast and slows as it arrives.",
    ProjectTimelineTransitionEasing.deliberate =>
      "Slow at both ends, quicker through the middle.",
  };
}

enum ProjectTimelineTransition {
  none,
  crossDissolve,
  fadeThroughBlack,
  wipe,
  fadeThroughWhite,
  wipeDiagonal,
  irisCircle,
  barnDoor,
  wipeRadial,
  pushLeft,
  glitch,
  whipPan,
  lightLeak,
  filmBurn,
  morph,
}

/// Every transition kind, in the bridge's own order, with the word a control puts
/// on it.
///
/// The ONE table that spells the engine's transition names.
///
/// Two hand-written copies of these existed — `ProjectTimelineTransition.wireName`
/// below and a second switch in `screens/editor_inspector_panel.dart` — which is the
/// shape the app already paid for once with the effect kinds (AC30). A lane reads
/// `TransitionKind::wire_name` out of the engine's source and fails if a kind it can
/// send is missing or out of order here.
///
/// The order is the contract again. `ProjectTimelineTransition.code` is its index and
/// `crates/or_app_bridge/src/api/project.rs::transition_from_view` numbers the kinds
/// 1..=14 with `0` meaning "no transition", so a list that is complete but out of
/// order would write the neighbouring join.
const List<(ProjectTimelineTransition, String, String)> _transitions = [
  (ProjectTimelineTransition.crossDissolve, 'cross_dissolve', 'Cross dissolve'),
  (
    ProjectTimelineTransition.fadeThroughBlack,
    'fade_through_black',
    'Fade to black',
  ),
  (ProjectTimelineTransition.wipe, 'wipe', 'Wipe'),
  (
    ProjectTimelineTransition.fadeThroughWhite,
    'fade_through_white',
    'Fade to white',
  ),
  (ProjectTimelineTransition.wipeDiagonal, 'wipe_diagonal', 'Diagonal wipe'),
  (ProjectTimelineTransition.irisCircle, 'iris_circle', 'Iris'),
  (ProjectTimelineTransition.barnDoor, 'barn_door', 'Barn door'),
  (ProjectTimelineTransition.wipeRadial, 'wipe_radial', 'Radial wipe'),
  (ProjectTimelineTransition.pushLeft, 'push_left', 'Push left'),
  (ProjectTimelineTransition.glitch, 'glitch', 'Glitch'),
  (ProjectTimelineTransition.whipPan, 'whip_pan', 'Whip pan'),
  (ProjectTimelineTransition.lightLeak, 'light_leak', 'Light leak'),
  (ProjectTimelineTransition.filmBurn, 'film_burn', 'Film burn'),
  (ProjectTimelineTransition.morph, 'morph', 'Morph'),
];

/// The table's own order, as the engine spells each kind.
///
/// Exposed for the lane that compares it with `TransitionKind::wire_name`: looking a
/// kind UP by identity cannot see a table that is complete but out of order, and the
/// order is the contract (`transition_from_view` numbers the kinds 1..=14 by this
/// sequence). A mutant that swapped two rows survived the lookup-only lane, which is
/// why this getter exists.
List<String> get transitionTableOrder => [
  for (final (_, wire, _) in _transitions) wire,
];

/// Every catalogue id a transition entry can carry, in kind order.
///
/// The catalogue builds these as `format!("{}_transition", kind.wire_name())`
/// (`crates/or_core/src/effect_catalog.rs`), so the id is derived and not authored.
List<String> get transitionCatalogIds => [
  for (final (_, wire, _) in _transitions) '${wire}_transition',
];

/// The transition a catalogue id names, or null when it names none.
///
/// Null is the honest answer for a kind this build does not carry, and it is the
/// answer the inspector needs: applying "no transition" because the pick could not be
/// resolved is the same substitution defect a dropped catalogue row already cost
/// (AC28).
ProjectTimelineTransition? transitionForCatalogId(String id) {
  for (final (transition, wire, _) in _transitions) {
    if ('${wire}_transition' == id) return transition;
  }
  return null;
}

/// The catalogue id a transition carries, in the engine's spelling.
String? transitionCatalogId(ProjectTimelineTransition transition) {
  for (final (candidate, wire, _) in _transitions) {
    if (candidate == transition) return '${wire}_transition';
  }
  return null;
}

/// The engine's wire name for a transition — not the Dart spelling.
String? transitionWireName(ProjectTimelineTransition transition) {
  for (final (candidate, wire, _) in _transitions) {
    if (candidate == transition) return wire;
  }
  return null;
}

/// The word a control puts on a transition.
String? transitionLabel(ProjectTimelineTransition transition) {
  for (final (candidate, _, label) in _transitions) {
    if (candidate == transition) return label;
  }
  return null;
}

extension ProjectTimelineTransitionPresentation on ProjectTimelineTransition {
  /// The compositor's own code, which is also what the bridge carries. The three
  /// original kinds keep 1-3: a saved project stores these.
  int get code => index;

  /// The name a saved transition file uses.
  ///
  /// Its own mapping rather than the enum name, because the store is written by
  /// the engine: a Dart rename must not orphan every file already on disk.
  /// The engine's wire name.
  ///
  /// Delegated rather than spelled again: this getter and a second switch in
  /// `screens/editor_inspector_panel.dart` were two hand-written copies of
  /// `TransitionKind::wire_name`, and this getter was a third copy of the LABELS on
  /// top of that. One table now spells both, defined beside this extension, and a lane
  /// compares it against the engine's own source.
  String get wireName => transitionWireName(this) ?? name;

  /// The word a control puts on this kind.
  ///
  /// Falls back to the wire name rather than to a neighbouring kind's label: an
  /// unknown kind drawn as "Wipe" would be a join nobody chose.
  String get label => transitionLabel(this) ?? wireName;
}

enum ProjectTimelineEffectKind {
  brightness,
  contrast,
  saturation,
  gaussianBlur,
  exposure,
  temperature,
  tint,
  vibrance,
  vignette,
  sharpen,
  posterize,
  hueRotate,
  motionBlur,
  spinBlur,
  zoomBlur,
  glow,
  grain,
  shadowHighlight,
  clarity,
  pixelate,
  glitch,
  edgeDetect,
  sketch,
  vhs,
}

/// How a keyframe hands its value to the next one.
enum ProjectKeyframeEasing {
  linear,
  easeIn,
  easeOut,
  easeInOut,
  easeOutBack,
  easeOutBounce,
  constant;

  String get wireName => switch (this) {
    ProjectKeyframeEasing.linear => 'linear',
    ProjectKeyframeEasing.easeIn => 'ease_in',
    ProjectKeyframeEasing.easeOut => 'ease_out',
    ProjectKeyframeEasing.easeInOut => 'ease_in_out',
    ProjectKeyframeEasing.easeOutBack => 'ease_out_back',
    ProjectKeyframeEasing.easeOutBounce => 'ease_out_bounce',
    ProjectKeyframeEasing.constant => 'constant',
  };

  static ProjectKeyframeEasing fromWire(String value) =>
      ProjectKeyframeEasing.values.firstWhere(
        (easing) => easing.wireName == value,
        orElse: () => ProjectKeyframeEasing.linear,
      );
}

/// One control point, measured from the clip's own start.
class ProjectKeyframe {
  const ProjectKeyframe({
    required this.at,
    required this.value,
    this.easing = ProjectKeyframeEasing.linear,
  });

  final ProjectRationalTime at;
  final int value;
  final ProjectKeyframeEasing easing;

  ProjectKeyframe copyWith({
    ProjectRationalTime? at,
    int? value,
    ProjectKeyframeEasing? easing,
  }) => ProjectKeyframe(
    at: at ?? this.at,
    value: value ?? this.value,
    easing: easing ?? this.easing,
  );
}

/// What a tracking walk measured and how much of it the clip kept.
class ProjectClipTracking {
  const ProjectClipTracking({
    required this.succeeded,
    this.errorCode = '',
    this.message = '',
    this.keyframes = 0,
    this.movedPixelsX = 0,
    this.movedPixelsY = 0,
    this.measuredFrames = 0,
    this.sourceWidth = 0,
    this.sourceHeight = 0,
    this.workingFactor = 1,
    this.gaps = 0,
    this.steady = false,
  });

  final bool succeeded;
  final String errorCode;
  final String message;

  /// How many keyframes each of the two channels ended up with.
  final int keyframes;

  /// Where the picture had got to by the last frame, in source pixels.
  final double movedPixelsX;
  final double movedPixelsY;
  final int measuredFrames;
  final int sourceWidth;
  final int sourceHeight;

  /// The box-average factor the walk worked at; one is the source resolution.
  final int workingFactor;
  final int gaps;

  /// Whether this was a stabilisation rather than a track.
  final bool steady;

  /// The sentence the panel shows after a walk.
  ///
  /// Spelled out from the numbers rather than stored as a string on the bridge,
  /// because the same three facts are shown in different orders in different
  /// places, and a bridge that chose the wording would be choosing it for
  /// every surface that ever reads this.
  String get summary {
    if (!succeeded) {
      // The code is asked FIRST, the way every other refusal in the app is
      // (`projectErrorMessage`, `previewErrorMessage`, `exportRefusalSentence`):
      // `message` here is whatever the walker said, and for `TRACKING_FAILED` that
      // is `the tracked patch is too small to measure` — a lowercase fragment
      // written for a log, printed under a panel button. The engine's sentence
      // stays the FALLBACK so a code the table does not know is still visible.
      final sentence = projectErrorMessage(
        ProjectGatewayException(errorCode, message),
      );
      return sentence;
    }
    final frames = measuredFrames == 1 ? '1 frame' : '$measuredFrames frames';
    final points = keyframes == 1 ? '1 keyframe' : '$keyframes keyframes';
    final moved = '${movedPixelsX.round()} × ${movedPixelsY.round()} px';
    final base = steady
        ? 'Steadied $frames as $points, moving $moved.'
        : 'Followed $frames as $points, moving $moved.';
    if (gaps == 0) return base;
    return '$base $gaps frame${gaps == 1 ? '' : 's'} could not be read, so the '
        'chain was broken there rather than measured across.';
  }
}

/// Every animated channel a clip has. An empty channel keeps the clip's
/// static transform, opacity or mask.
///
/// The mask's shape and inversion are not channels: a keyframe holds one
/// number, and a shape is not one. The five channels here move the mask the
/// clip already has, so a clip without a mask stays unmasked however many
/// keyframes it carries.
class ProjectClipAnimation {
  const ProjectClipAnimation({
    this.opacityBasisPoints = const [],
    this.xMilliCanvas = const [],
    this.yMilliCanvas = const [],
    this.scaleXMilli = const [],
    this.scaleYMilli = const [],
    this.rotationMilliDegrees = const [],
    this.maskCentreXBasisPoints = const [],
    this.maskCentreYBasisPoints = const [],
    this.maskWidthBasisPoints = const [],
    this.maskHeightBasisPoints = const [],
    this.maskRotationMilliDegrees = const [],
  });

  static const empty = ProjectClipAnimation();

  final List<ProjectKeyframe> opacityBasisPoints;
  final List<ProjectKeyframe> xMilliCanvas;
  final List<ProjectKeyframe> yMilliCanvas;
  final List<ProjectKeyframe> scaleXMilli;
  final List<ProjectKeyframe> scaleYMilli;
  final List<ProjectKeyframe> rotationMilliDegrees;
  final List<ProjectKeyframe> maskCentreXBasisPoints;
  final List<ProjectKeyframe> maskCentreYBasisPoints;
  final List<ProjectKeyframe> maskWidthBasisPoints;
  final List<ProjectKeyframe> maskHeightBasisPoints;
  final List<ProjectKeyframe> maskRotationMilliDegrees;

  bool get isEmpty =>
      opacityBasisPoints.isEmpty &&
      xMilliCanvas.isEmpty &&
      yMilliCanvas.isEmpty &&
      scaleXMilli.isEmpty &&
      scaleYMilli.isEmpty &&
      rotationMilliDegrees.isEmpty &&
      maskCentreXBasisPoints.isEmpty &&
      maskCentreYBasisPoints.isEmpty &&
      maskWidthBasisPoints.isEmpty &&
      maskHeightBasisPoints.isEmpty &&
      maskRotationMilliDegrees.isEmpty;

  /// The animation a Copy action put on the clip clipboard.
  ///
  /// Deliberately process-local: a copied animation is a starting point for
  /// another clip in the same session, not a document, and a stale clipboard
  /// from a different project could paste values the target clip cannot hold.
  static ProjectClipAnimation? copied;

  /// Replaces only the channels that have keyframes in `source`.
  ProjectClipAnimation pasteChannelsFrom(
    ProjectClipAnimation source,
  ) => copyWith(
    opacityBasisPoints: source.opacityBasisPoints.isEmpty
        ? opacityBasisPoints
        : source.opacityBasisPoints,
    xMilliCanvas: source.xMilliCanvas.isEmpty
        ? xMilliCanvas
        : source.xMilliCanvas,
    yMilliCanvas: source.yMilliCanvas.isEmpty
        ? yMilliCanvas
        : source.yMilliCanvas,
    scaleXMilli: source.scaleXMilli.isEmpty ? scaleXMilli : source.scaleXMilli,
    scaleYMilli: source.scaleYMilli.isEmpty ? scaleYMilli : source.scaleYMilli,
    rotationMilliDegrees: source.rotationMilliDegrees.isEmpty
        ? rotationMilliDegrees
        : source.rotationMilliDegrees,
    maskCentreXBasisPoints: source.maskCentreXBasisPoints.isEmpty
        ? maskCentreXBasisPoints
        : source.maskCentreXBasisPoints,
    maskCentreYBasisPoints: source.maskCentreYBasisPoints.isEmpty
        ? maskCentreYBasisPoints
        : source.maskCentreYBasisPoints,
    maskWidthBasisPoints: source.maskWidthBasisPoints.isEmpty
        ? maskWidthBasisPoints
        : source.maskWidthBasisPoints,
    maskHeightBasisPoints: source.maskHeightBasisPoints.isEmpty
        ? maskHeightBasisPoints
        : source.maskHeightBasisPoints,
    maskRotationMilliDegrees: source.maskRotationMilliDegrees.isEmpty
        ? maskRotationMilliDegrees
        : source.maskRotationMilliDegrees,
  );

  ProjectClipAnimation copyWith({
    List<ProjectKeyframe>? opacityBasisPoints,
    List<ProjectKeyframe>? xMilliCanvas,
    List<ProjectKeyframe>? yMilliCanvas,
    List<ProjectKeyframe>? scaleXMilli,
    List<ProjectKeyframe>? scaleYMilli,
    List<ProjectKeyframe>? rotationMilliDegrees,
    List<ProjectKeyframe>? maskCentreXBasisPoints,
    List<ProjectKeyframe>? maskCentreYBasisPoints,
    List<ProjectKeyframe>? maskWidthBasisPoints,
    List<ProjectKeyframe>? maskHeightBasisPoints,
    List<ProjectKeyframe>? maskRotationMilliDegrees,
  }) => ProjectClipAnimation(
    opacityBasisPoints: opacityBasisPoints ?? this.opacityBasisPoints,
    xMilliCanvas: xMilliCanvas ?? this.xMilliCanvas,
    yMilliCanvas: yMilliCanvas ?? this.yMilliCanvas,
    scaleXMilli: scaleXMilli ?? this.scaleXMilli,
    scaleYMilli: scaleYMilli ?? this.scaleYMilli,
    rotationMilliDegrees: rotationMilliDegrees ?? this.rotationMilliDegrees,
    maskCentreXBasisPoints:
        maskCentreXBasisPoints ?? this.maskCentreXBasisPoints,
    maskCentreYBasisPoints:
        maskCentreYBasisPoints ?? this.maskCentreYBasisPoints,
    maskWidthBasisPoints: maskWidthBasisPoints ?? this.maskWidthBasisPoints,
    maskHeightBasisPoints: maskHeightBasisPoints ?? this.maskHeightBasisPoints,
    maskRotationMilliDegrees:
        maskRotationMilliDegrees ?? this.maskRotationMilliDegrees,
  );
}

class ProjectTimelineAudioSettings {
  const ProjectTimelineAudioSettings({
    required this.gainMilliDecibels,
    required this.panBasisPoints,
    required this.fadeIn,
    required this.fadeOut,
    required this.noiseReductionDecibels,
    this.eq,
    this.compressor,
    this.echo,
    this.updateEq = false,
    this.updateCompressor = false,
    this.updateEcho = false,
    this.gainCurvePresent = false,
    this.gainCurve = '',
    this.updateGainCurve = false,
    this.panCurvePresent = false,
    this.panCurve = '',
    this.updatePanCurve = false,
    this.voiceEnhance,
    this.reverb,
    this.chorus,
    this.pitch,
  });

  static final identity = ProjectTimelineAudioSettings(
    gainMilliDecibels: 0,
    panBasisPoints: 0,
    fadeIn: ProjectRationalTime(BigInt.zero, 1),
    fadeOut: ProjectRationalTime(BigInt.zero, 1),
    noiseReductionDecibels: 0,
  );

  final int gainMilliDecibels;
  final int panBasisPoints;
  final ProjectRationalTime fadeIn;
  final ProjectRationalTime fadeOut;

  /// How hard the mixer gates steady background noise, in decibels. Zero is
  /// off; the timeline menu offers 12 dB as the everyday choice.
  final int noiseReductionDecibels;

  /// The clip's three-band EQ, or null for a flat signal.
  final ProjectTimelineEq? eq;

  /// The clip's compressor, or null for an uncompressed signal.
  final ProjectTimelineCompressor? compressor;

  /// Whether an update writes the EQ. A command that moves a fader leaves it.
  final bool updateEq;
  final bool updateCompressor;

  /// A delay line with feedback, or null for a dry signal.
  final ProjectTimelineEcho? echo;

  /// Whether this write states the echo, so a fader move cannot clear it.
  final bool updateEcho;

  /// Whether the clip's gain follows a curve, and its `seconds:millidecibels`
  /// text. Kept as text because that is what a person reads and edits; the engine
  /// stores keyframes.
  final bool gainCurvePresent;
  final String gainCurve;
  final bool updateGainCurve;

  /// The same pair for pan, in `seconds:basis_points`.
  final bool panCurvePresent;
  final String panCurve;
  final bool updatePanCurve;

  /// Hum removal, de-essing and de-reverb, or null for none of them.
  ///
  /// Unlike the EQ, compressor and echo there is no separate `update` flag: those
  /// three carry their own `present` bit inside the view because their fields
  /// exist on the wire, while a voice setting is one optional value, so stating
  /// it IS the write. Clearing it is `copyWith(clearVoiceEnhance: true)`.
  final ProjectTimelineVoiceEnhance? voiceEnhance;

  /// The room this clip sounds like it was recorded in, or null for dry.
  ///
  /// Same rule as [voiceEnhance]: stating a room IS the write, and clearing it is
  /// `copyWith(clearReverb: true)`. A mix of zero is no room at all, so switching
  /// the section off stores nothing.
  final ProjectTimelineReverb? reverb;

  /// The doubled voices added to this clip, or null when it is dry.
  final ProjectTimelineChorus? chorus;

  /// How far this clip's pitch sits from the recorded one, or null for untransposed.
  ///
  /// Same rule as [reverb]: stating a shift IS the write, and clearing it is
  /// `copyWith(clearPitch: true)`. A shift of zero semitones is no stage at all.
  final ProjectTimelinePitch? pitch;

  ProjectTimelineAudioSettings copyWith({
    int? gainMilliDecibels,
    int? panBasisPoints,
    ProjectRationalTime? fadeIn,
    ProjectRationalTime? fadeOut,
    int? noiseReductionDecibels,
    ProjectTimelineEq? eq,
    bool clearEq = false,
    ProjectTimelineCompressor? compressor,
    bool clearCompressor = false,
    ProjectTimelineEcho? echo,
    bool clearEcho = false,
    bool? gainCurvePresent,
    String? gainCurve,
    bool clearGainCurve = false,
    bool? panCurvePresent,
    String? panCurve,
    bool clearPanCurve = false,
    ProjectTimelineVoiceEnhance? voiceEnhance,
    bool clearVoiceEnhance = false,
    ProjectTimelineReverb? reverb,
    bool clearReverb = false,
    ProjectTimelineChorus? chorus,
    bool clearChorus = false,
    ProjectTimelinePitch? pitch,
    bool clearPitch = false,
  }) => ProjectTimelineAudioSettings(
    gainMilliDecibels: gainMilliDecibels ?? this.gainMilliDecibels,
    panBasisPoints: panBasisPoints ?? this.panBasisPoints,
    fadeIn: fadeIn ?? this.fadeIn,
    fadeOut: fadeOut ?? this.fadeOut,
    noiseReductionDecibels:
        noiseReductionDecibels ?? this.noiseReductionDecibels,
    eq: clearEq ? null : (eq ?? this.eq),
    updateEq: updateEq || eq != null || clearEq,
    compressor: clearCompressor ? null : (compressor ?? this.compressor),
    updateCompressor: updateCompressor || compressor != null || clearCompressor,
    echo: clearEcho ? null : (echo ?? this.echo),
    updateEcho: updateEcho || echo != null || clearEcho,
    gainCurvePresent: clearGainCurve
        ? false
        : (gainCurvePresent ?? this.gainCurvePresent),
    gainCurve: clearGainCurve ? '' : (gainCurve ?? this.gainCurve),
    updateGainCurve: updateGainCurve || gainCurve != null || clearGainCurve,
    panCurvePresent: clearPanCurve
        ? false
        : (panCurvePresent ?? this.panCurvePresent),
    panCurve: clearPanCurve ? '' : (panCurve ?? this.panCurve),
    updatePanCurve: updatePanCurve || panCurve != null || clearPanCurve,
    voiceEnhance: clearVoiceEnhance
        ? null
        : (voiceEnhance ?? this.voiceEnhance),
    reverb: clearReverb ? null : (reverb ?? this.reverb),
    chorus: clearChorus ? null : (chorus ?? this.chorus),
    pitch: clearPitch ? null : (pitch ?? this.pitch),
  );
}

/// Doubled voices: a short delay swept slowly, mixed back with the dry signal.
///
/// The four values are the ones that change what a person hears rather than the
/// names a preset would use: rate is how fast the copy drifts, depth is how far it
/// drifts, mix is how much of it is added, and voices is how many copies there are.
class ProjectTimelineChorus {
  const ProjectTimelineChorus({
    this.rateMillihertz = 800,
    this.depthHundredthsMs = 1500,
    this.mixHundredths = 3000,
    this.voices = 2,
  });

  /// How fast the sweep runs, in millihertz.
  final int rateMillihertz;

  /// How far the sweep travels, in hundredths of a millisecond.
  final int depthHundredthsMs;
  final int mixHundredths;
  final int voices;

  /// True when the stage adds nothing, which is stored as no stage at all.
  bool get isSilent => mixHundredths == 0 || voices == 0;

  /// A one-line statement for the panel and for a tooltip.
  String get summary {
    if (isSilent) return 'dry';
    final rate = (rateMillihertz / 1000).toStringAsFixed(2);
    return '$voices× at ${rate}Hz · depth '
        '${(depthHundredthsMs / 100).toStringAsFixed(1)}ms · '
        'mix ${mixHundredths ~/ 100}%';
  }

  ProjectTimelineChorus copyWith({
    int? rateMillihertz,
    int? depthHundredthsMs,
    int? mixHundredths,
    int? voices,
  }) => ProjectTimelineChorus(
    rateMillihertz: rateMillihertz ?? this.rateMillihertz,
    depthHundredthsMs: depthHundredthsMs ?? this.depthHundredthsMs,
    mixHundredths: mixHundredths ?? this.mixHundredths,
    voices: voices ?? this.voices,
  );
}

/// How far a clip's pitch sits from the recorded one.
///
/// A granular transposition: the clip keeps its length (an octave up is not half
/// a clip). Its formants move with the pitch by default, because nothing
/// separates them; [preserveFormants] asks for the correction that keeps a voice
/// sounding like the same person. The pair is the shift and how much of the
/// shifted copy is mixed in, which is what lets a small correction sit under the
/// original rather than replace it.
class ProjectTimelinePitch {
  const ProjectTimelinePitch({
    this.semitonesHundredths = 0,
    this.mixHundredths = 10000,
    this.preserveFormants = false,
  });

  /// The shift in hundredths of a semitone: -700 is a fifth down.
  final int semitonesHundredths;
  final int mixHundredths;

  /// Whether the resonances of the recording stay where they are.
  ///
  /// Off by default: the character change is the effect most people reach for,
  /// and a chipmunk voice IS formants moving. On, the shift keeps the person and
  /// moves only the pitch.
  final bool preserveFormants;

  /// True when the stage adds nothing, which is stored as no stage at all.
  bool get isSilent => mixHundredths == 0 || semitonesHundredths == 0;

  /// The shift as a signed semitone count, for a field a person types into.
  double get semitones => semitonesHundredths / 100;

  /// A one-line statement for the panel and for a tooltip.
  String get summary {
    if (isSilent) return 'untransposed';
    final shift = semitones;
    final sign = shift > 0 ? '+' : '';
    final voice = preserveFormants ? ' · voice kept' : '';
    return '$sign${shift.toStringAsFixed(2)} st · mix ${mixHundredths ~/ 100}%$voice';
  }

  ProjectTimelinePitch copyWith({
    int? semitonesHundredths,
    int? mixHundredths,
    bool? preserveFormants,
  }) => ProjectTimelinePitch(
    semitonesHundredths: semitonesHundredths ?? this.semitonesHundredths,
    mixHundredths: mixHundredths ?? this.mixHundredths,
    preserveFormants: preserveFormants ?? this.preserveFormants,
  );
}

/// A room: a decay time, how much of it is mixed in, its size and its damping.
///
/// The four values are what a person can reason about, which is why the panel
/// offers them instead of a preset list: "Cathedral" says nothing about what it
/// does to dialogue, while "decay 1.8 s, size 60 %" does.
class ProjectTimelineReverb {
  const ProjectTimelineReverb({
    this.decayMilliseconds = 1200,
    this.mixHundredths = 2000,
    this.sizeHundredths = 5000,
    this.dampingHundredths = 4000,
  });

  /// How long the tail takes to fall by 60 dB.
  final int decayMilliseconds;
  final int mixHundredths;
  final int sizeHundredths;
  final int dampingHundredths;

  /// True when the room adds nothing, which is stored as no room at all.
  bool get isSilent => mixHundredths == 0;

  /// A one-line statement for the panel and for a tooltip.
  String get summary {
    if (isSilent) return 'dry';
    final seconds = (decayMilliseconds / 1000).toStringAsFixed(1);
    return 'decay ${seconds}s · mix ${mixHundredths ~/ 100}% · '
        'size ${sizeHundredths ~/ 100}%';
  }

  ProjectTimelineReverb copyWith({
    int? decayMilliseconds,
    int? mixHundredths,
    int? sizeHundredths,
    int? dampingHundredths,
  }) => ProjectTimelineReverb(
    decayMilliseconds: decayMilliseconds ?? this.decayMilliseconds,
    mixHundredths: mixHundredths ?? this.mixHundredths,
    sizeHundredths: sizeHundredths ?? this.sizeHundredths,
    dampingHundredths: dampingHundredths ?? this.dampingHundredths,
  );
}

/// A three-band EQ: low shelf, peaking mid, high shelf.
///
/// Frequencies are hertz and gains decibels, the units a person reads on an EQ
/// rather than the engine's internal word.
class ProjectTimelineEq {
  const ProjectTimelineEq({
    this.lowFrequencyHz = 120,
    this.lowGainMillidecibels = 0,
    this.midFrequencyHz = 1000,
    this.midGainMillidecibels = 0,
    this.midQHundredths = 100,
    this.highFrequencyHz = 8000,
    this.highGainMillidecibels = 0,
  });

  final int lowFrequencyHz;
  final int lowGainMillidecibels;
  final int midFrequencyHz;
  final int midGainMillidecibels;
  final int midQHundredths;
  final int highFrequencyHz;
  final int highGainMillidecibels;

  /// Whether every band is at zero, in which case the project stores no EQ.
  bool get isFlat =>
      lowGainMillidecibels == 0 &&
      midGainMillidecibels == 0 &&
      highGainMillidecibels == 0;

  ProjectTimelineEq copyWith({
    int? lowFrequencyHz,
    int? lowGainMillidecibels,
    int? midFrequencyHz,
    int? midGainMillidecibels,
    int? midQHundredths,
    int? highFrequencyHz,
    int? highGainMillidecibels,
  }) => ProjectTimelineEq(
    lowFrequencyHz: lowFrequencyHz ?? this.lowFrequencyHz,
    lowGainMillidecibels: lowGainMillidecibels ?? this.lowGainMillidecibels,
    midFrequencyHz: midFrequencyHz ?? this.midFrequencyHz,
    midGainMillidecibels: midGainMillidecibels ?? this.midGainMillidecibels,
    midQHundredths: midQHundredths ?? this.midQHundredths,
    highFrequencyHz: highFrequencyHz ?? this.highFrequencyHz,
    highGainMillidecibels: highGainMillidecibels ?? this.highGainMillidecibels,
  );
}

/// A delay line with feedback, as the inspector shows it.
class ProjectTimelineEcho {
  const ProjectTimelineEcho({
    this.delayMilliseconds = 250,
    this.feedbackHundredths = 3500,
    this.mixHundredths = 3000,
    this.dampingHz = 4000,
  });

  final int delayMilliseconds;
  final int feedbackHundredths;
  final int mixHundredths;
  final int dampingHz;

  /// True when the echo would add nothing, which is when it is stored as absent.
  bool get isSilent => mixHundredths == 0;

  ProjectTimelineEcho copyWith({
    int? delayMilliseconds,
    int? feedbackHundredths,
    int? mixHundredths,
    int? dampingHz,
  }) => ProjectTimelineEcho(
    delayMilliseconds: delayMilliseconds ?? this.delayMilliseconds,
    feedbackHundredths: feedbackHundredths ?? this.feedbackHundredths,
    mixHundredths: mixHundredths ?? this.mixHundredths,
    dampingHz: dampingHz ?? this.dampingHz,
  );
}

/// Hum removal, de-essing and de-reverb as one optional setting.
///
/// Shipped DSP rather than a learned model: the three stages are deterministic,
/// offline and need no download. `humHz` is the exception to the otherwise
/// amount-based controls, because only the recordist knows which mains frequency
/// the recording picked up.
class ProjectTimelineVoiceEnhance {
  const ProjectTimelineVoiceEnhance({
    this.humHz = 0,
    this.deEssHundredths = 0,
    this.deReverbHundredths = 0,
  });

  /// The mains frequency to notch, 0/50/60 Hz. Anything else is refused by the
  /// engine, so the panel offers three choices rather than a text field.
  final int humHz;
  final int deEssHundredths;
  final int deReverbHundredths;

  /// True when every stage is off, which is stored as no enhancement at all.
  bool get isNone =>
      humHz == 0 && deEssHundredths == 0 && deReverbHundredths == 0;

  /// A one-line statement for the panel and for a tooltip.
  String get summary {
    final parts = <String>[];
    if (humHz != 0) {
      parts.add('hum $humHz Hz');
    }
    if (deEssHundredths != 0) {
      parts.add('de-ess $deEssHundredths%');
    }
    if (deReverbHundredths != 0) {
      parts.add('de-reverb $deReverbHundredths%');
    }
    return parts.isEmpty ? 'off' : parts.join(' · ');
  }

  ProjectTimelineVoiceEnhance copyWith({
    int? humHz,
    int? deEssHundredths,
    int? deReverbHundredths,
  }) => ProjectTimelineVoiceEnhance(
    humHz: humHz ?? this.humHz,
    deEssHundredths: deEssHundredths ?? this.deEssHundredths,
    deReverbHundredths: deReverbHundredths ?? this.deReverbHundredths,
  );
}

/// A peak compressor with a soft knee.
class ProjectTimelineCompressor {
  const ProjectTimelineCompressor({
    this.thresholdMillidecibels = -18000,
    this.ratioHundredths = 400,
    this.attackMilliseconds = 10,
    this.releaseMilliseconds = 200,
    this.makeupMillidecibels = 0,
  });

  final int thresholdMillidecibels;
  final int ratioHundredths;
  final int attackMilliseconds;
  final int releaseMilliseconds;
  final int makeupMillidecibels;

  ProjectTimelineCompressor copyWith({
    int? thresholdMillidecibels,
    int? ratioHundredths,
    int? attackMilliseconds,
    int? releaseMilliseconds,
    int? makeupMillidecibels,
  }) => ProjectTimelineCompressor(
    thresholdMillidecibels:
        thresholdMillidecibels ?? this.thresholdMillidecibels,
    ratioHundredths: ratioHundredths ?? this.ratioHundredths,
    attackMilliseconds: attackMilliseconds ?? this.attackMilliseconds,
    releaseMilliseconds: releaseMilliseconds ?? this.releaseMilliseconds,
    makeupMillidecibels: makeupMillidecibels ?? this.makeupMillidecibels,
  );
}

class ProjectTimelineClipPage {
  ProjectTimelineClipPage({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required this.trackId,
    required List<ProjectTimelineClip> items,
    required this.totalCount,
    required this.offset,
    required this.limit,
    required this.nextOffset,
  }) : items = List.unmodifiable(items);

  final String projectId;
  final String projectInstanceId;
  final BigInt projectRevision;
  final String trackId;
  final List<ProjectTimelineClip> items;
  final int totalCount;
  final int offset;
  final int limit;
  final int? nextOffset;
}

class ProjectTimelineMarker {
  const ProjectTimelineMarker({
    required this.markerId,
    required this.timelineTime,
    required this.label,
  });

  final String markerId;
  final ProjectRationalTime timelineTime;
  final String label;
}

class ProjectTimelineMarkerPage {
  ProjectTimelineMarkerPage({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required List<ProjectTimelineMarker> items,
    required this.totalCount,
    required this.offset,
    required this.limit,
    required this.nextOffset,
  }) : items = List.unmodifiable(items);

  final String projectId;
  final String projectInstanceId;
  final BigInt projectRevision;
  final List<ProjectTimelineMarker> items;
  final int totalCount;
  final int offset;
  final int limit;
  final int? nextOffset;
}

class ProjectTimelineSnapResult {
  const ProjectTimelineSnapResult({
    required this.projectId,
    required this.projectInstanceId,
    required this.projectRevision,
    required this.rawTargetTime,
    required this.resolvedTargetTime,
    required this.snapped,
    required this.movingAnchor,
    required this.targetKind,
    required this.targetTime,
    this.targetTrackId,
    this.targetClipId,
    this.targetMarkerId,
  });

  final String projectId;
  final String projectInstanceId;
  final BigInt projectRevision;
  final ProjectRationalTime rawTargetTime;
  final ProjectRationalTime resolvedTargetTime;
  final bool snapped;
  final ProjectTimelineSnapMovingAnchor movingAnchor;
  final ProjectTimelineSnapTargetKind targetKind;
  final ProjectRationalTime targetTime;
  final String? targetTrackId;
  final String? targetClipId;
  final String? targetMarkerId;
}

enum ProjectMediaArtifactKind { thumbnail, waveform }

enum ProjectMediaArtifactRequestState {
  ready,
  queued,
  running,
  notApplicable,
  failed,
}

enum ProjectMediaArtifactEventState { succeeded, failed, cancelled }

class ProjectMediaArtifactRequest {
  const ProjectMediaArtifactRequest({
    required this.mediaId,
    required this.kind,
    required this.state,
    this.cacheKey,
    this.jobId,
    this.errorCode,
    this.message,
  });

  final String mediaId;
  final ProjectMediaArtifactKind kind;
  final ProjectMediaArtifactRequestState state;
  final String? cacheKey;
  final String? jobId;
  final String? errorCode;
  final String? message;
}

class ProjectMediaArtifact {
  const ProjectMediaArtifact({required this.bytes, required this.mimeType});

  final Uint8List bytes;
  final String mimeType;
}

class ProjectMediaArtifactEvent {
  const ProjectMediaArtifactEvent({
    required this.sequence,
    required this.mediaId,
    required this.kind,
    required this.cacheKey,
    required this.jobId,
    required this.state,
    this.errorCode,
  });

  final BigInt sequence;
  final String mediaId;
  final ProjectMediaArtifactKind kind;
  final String cacheKey;
  final String jobId;
  final ProjectMediaArtifactEventState state;
  final String? errorCode;
}

class ProjectMediaPreview {
  const ProjectMediaPreview({
    required this.kind,
    required this.state,
    this.cacheKey,
    this.jobId,
    this.bytes,
    this.errorCode,
  });

  final ProjectMediaArtifactKind kind;
  final ProjectMediaArtifactRequestState state;
  final String? cacheKey;
  final String? jobId;
  final Uint8List? bytes;
  final String? errorCode;
}

class ProjectHostEvent {
  const ProjectHostEvent({
    required this.sequence,
    required this.kind,
    required this.projectId,
    required this.projectInstanceId,
    required this.revision,
    required this.dirty,
  });

  final BigInt sequence;
  final String kind;
  final String projectId;
  final String projectInstanceId;
  final BigInt revision;
  final bool dirty;
}

enum ProjectRecoveryKind { none, candidate, stale, conflict, invalid }

class ProjectRecoveryInspection {
  const ProjectRecoveryInspection({
    required this.kind,
    required this.projectId,
    required this.baseRevision,
    required this.recoveryRevision,
    required this.recoveryName,
    required this.conflictReason,
    required this.message,
  });

  final ProjectRecoveryKind kind;
  final String projectId;
  final BigInt baseRevision;
  final BigInt recoveryRevision;
  final String recoveryName;
  final String conflictReason;
  final String message;
}

class ProjectRecoveryActionResult {
  const ProjectRecoveryActionResult({
    required this.succeeded,
    required this.changed,
    required this.message,
  });

  final bool succeeded;
  final bool changed;
  final String message;
}

/// One host project a browser can open without typing a path.
class HostRecentProject {
  const HostRecentProject({
    required this.path,
    required this.name,
    this.open = false,
  });

  final String path;
  final String name;
  final bool open;
}

/// A gateway that can ask its host which projects are open or recent.
abstract interface class HostRecentProjects {
  Future<List<HostRecentProject>> recentHostProjects();

  /// The path the host proposes for a new project with this file name.
  Future<String> suggestedProjectPath(String name);
}

class ProjectGatewayException implements Exception {
  const ProjectGatewayException(this.code, this.message);

  final String code;
  final String message;

  @override
  String toString() => '$code: $message';
}

/// The outcome of reducing noise in one media file.
class AudioCleanupOutcome {
  const AudioCleanupOutcome({
    required this.succeeded,
    required this.destination,
    required this.noiseFloorDb,
    required this.reductionDb,
    required this.bytesWritten,
    required this.errorCode,
    required this.message,
  });

  final bool succeeded;

  /// Where the cleaned audio was written. Empty when the call failed.
  final String destination;

  /// The floor the filter was given. The bridge measures it from the material when
  /// no figure is passed, so this is what a surface should report.
  final int noiseFloorDb;
  final int reductionDb;
  final int bytesWritten;
  final String errorCode;
  final String message;
}

/// A gateway that can start the embedded browser surface before any project is
/// open.
///
/// The desktop window owns the socket, so it can serve Home while no project is
/// loaded. A page is already inside that socket and cannot bind it again; it does
/// not implement this seam.
abstract interface class DetachedWebSurfaceGateway {
  Future<ProjectWebSurfaceState> startDetachedWebSurface({
    required String host,
    required int port,
  });
  Future<ProjectWebSurfaceState> stopDetachedWebSurface();
  Future<ProjectWebSurfaceState> webSurfaceStateDetached();
}

/// A surface that can write the open project to another file without closing it.
///
/// The copy is a normal project, not an exported rendering. The window opens the
/// copy as its own edit target after the write succeeds.
abstract interface class ProjectSaveAsGateway {
  Future<void> saveProjectAs(ProjectSessionHandle session, String path);
}

abstract interface class ProjectGateway {
  Future<ProjectSessionHandle> createProject(String path, String name);
  Future<ProjectSessionHandle> openProject(String path);
  Future<ProjectReadModel> summary(ProjectSessionHandle session);

  /// Writes the live cut as OpenTimelineIO text.
  ///
  /// A project format only this editor reads is a cut nobody can move out; the
  /// text is what another editor imports. The host converts, the surface decides
  /// where the bytes go: a window saves a file, a browser downloads one.
  Future<ProjectOtioExport> exportOtio(ProjectSessionHandle session);

  /// Adds the tracks and clips an OpenTimelineIO file names to the open project.
  ///
  /// The references must be media this host has imported or files it can read;
  /// a missing file is reported rather than placed against a guess.
  Future<ProjectOtioImport> importOtio(
    ProjectSessionHandle session,
    String path,
  );
  Future<ProjectPreviewState> previewState(ProjectSessionHandle session);
  Future<ProjectPreviewState> previewSeek(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  );

  /// Forgets every track's held level.
  ///
  /// A hold is what a person acts on: they see a track clipping, lower the
  /// fader, and need the meter to stop accusing them.
  Future<ProjectPreviewState> previewResetMeters(ProjectSessionHandle session);

  /// What the master would have to do to land on a delivery target.
  ///
  /// Null when nothing has passed the loudness gate: a programme with no audible
  /// content has no distance from a target, and "already on target" would be a
  /// claim about a measurement that never happened.
  Future<ProjectLoudnessCorrection?> previewLoudnessCorrection(
    ProjectSessionHandle session, {
    ProjectLoudnessTarget target = ProjectLoudnessTarget.broadcast,
  });
  Future<ProjectPreviewState> previewPlay(ProjectSessionHandle session);
  Future<ProjectPreviewState> previewPause(ProjectSessionHandle session);
  Future<ProjectPreviewState> previewStep(
    ProjectSessionHandle session,
    ProjectPreviewFrameStep direction,
  );
  Future<ProjectPreviewState> previewTick(ProjectSessionHandle session);

  /// One still of the picture at `position`, as a PNG.
  ///
  /// The window's viewer reads a GPU texture, which a browser cannot: a page can only
  /// draw bytes it receives. Empty is not a valid answer — a caller that drew an empty
  /// image would show a black frame and call it the edit.
  Future<Uint8List> previewFramePng(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
    bool cache = true,
  });
  Future<ProjectActionResult> setTimelineSequenceFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectRationalRate? sequenceFrameRate,
  );
  Future<ProjectTimelineSequenceSettings> timelineSequenceSettings(
    ProjectSessionHandle session,
  );
  Future<ProjectActionResult> setTimelineSequenceCanvas(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectSequenceCanvas? canvas,
  );

  /// Sets how long each output frame's shutter stays open.
  ///
  /// `fractionBasisPoints` is in ten-thousandths of one frame interval; 5000 is
  /// the 180-degree shutter a camera person names and 0 closes the shutter.
  Future<ProjectActionResult> setTimelineSequenceShutter(
    ProjectSessionHandle session,
    ProjectReadModel current,
    int fractionBasisPoints,
  );

  /// Writes both master controls at once, because they are one stage.
  Future<ProjectActionResult> setTimelineMaster(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int gainMillidecibels,
    required int? ceilingMillidecibels,
  });
  Future<ProjectPreviewState> previewSetSpeed(
    ProjectSessionHandle session,
    double speed,
  );
  Future<ProjectActionResult> rename(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
  );

  /// Starts the embedded web surface for this project.
  ///
  /// `host` and `port` are the person's; a port of zero asks the operating system
  /// for a free one, and the returned state names the one it got. A second start
  /// while the surface is up reports the running surface rather than binding a
  /// second socket.
  Future<ProjectWebSurfaceState> startWebSurface(
    ProjectSessionHandle session, {
    required String host,
    required int port,
  });

  /// Stops the surface. Idempotent: stopping one that is not running answers the
  /// state it was already in.
  Future<ProjectWebSurfaceState> stopWebSurface(ProjectSessionHandle session);

  /// What the switch and the address row should say right now.
  Future<ProjectWebSurfaceState> webSurfaceState(ProjectSessionHandle session);

  Future<ProjectActionResult> undo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  );
  Future<ProjectActionResult> redo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  );

  /// A page of the library, narrowed to names containing [query] when given.
  ///
  /// The filter runs in the engine over the WHOLE library. It cannot run in the
  /// panel: the panel holds the pages it has loaded, so "is there anything else that
  /// matches" is a question it has no rows to answer — which is why an empty search
  /// used to read as a fact about a library nobody had read.
  Future<ProjectMediaPage> listMediaPage(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
    String? query,
  });

  /// The credits the open project owes, resolved from the catalogue it names.
  ///
  /// A project records which catalogue asset each imported file is, so this is
  /// answerable from the session rather than from a command line a person has to
  /// remember. The lines are the licence's own sentences, deduplicated, and empty
  /// when nothing the project uses requires a credit.
  Future<List<String>> projectAssetCredits(ProjectSessionHandle session);

  /// Reads the receipt an export left beside its output, or null when there is none.
  ///
  /// The export dialog promises "a receipt named after the file is written beside it,
  /// so you can tell later which project and which settings produced this" — and until
  /// this method existed, only `or project receipt` could keep that promise, which is a
  /// command the person the sentence is addressed to would have to know exists.
  ///
  /// The path is the delivered file (or the sequence FOLDER), not the sidecar: a person
  /// knows what they exported, and `episode.mp4.snapshot.json` is a name the app chose
  /// on their behalf. Null means no receipt could be read, which is a different
  /// sentence from "the project agrees with the one I read".
  Future<DeliveryReceipt?> deliveryReceipt(
    ProjectSessionHandle session,
    String destination,
  );
  Future<ProjectTimelineTracks> listTimelineTracks(
    ProjectSessionHandle session,
  );
  Future<ProjectTimelineClipPage> listTimelineClips(
    ProjectSessionHandle session, {
    required String trackId,
    required int offset,
    required int limit,
  });
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  });
  Future<ProjectActionResult> updateTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineVisualSettings settings,
  });
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  });

  /// Measures how the picture inside a clip moves and writes the result as
  /// keyframes on its transform.
  ///
  /// `stabilise` chooses between holding the camera's motion and holding the
  /// correction that undoes it; both are the same measurement, so both are one
  /// call here rather than two sets of numbers a panel could disagree about.
  Future<ProjectClipTracking> trackTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool stabilise,
    int strideFrames = 1,
  });

  /// One frame of a join, drawn over this clip's own footage.
  ///
  /// Returns a PNG, or null when the join could not be drawn. The picture is
  /// the clip's own source instant, so a clip trimmed to start at 00:12 shows
  /// the frame at 00:12 — the join a person is choosing is the one their cut
  /// will actually make.
  Future<Uint8List?> previewClipTransition(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String kind,
    required int progressBasisPoints,
    int width = 192,
    int height = 108,
  });
  Future<ProjectActionResult> updateTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectClipAnimation animation,
  });
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  });
  Future<ProjectActionResult> updateTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineAudioSettings settings,
  });
  Future<ProjectActionResult> updateTimelineClipPlaybackRate(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalRate rate,
  });

  /// Flip the direction a media clip plays. The clip keeps its span, so this is not
  /// a speed change and every other clip property survives.
  Future<ProjectActionResult> setTimelineClipReversed(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool reversed,
  });

  /// Hold one frame for the clip's whole duration, or release it. The source range
  /// is untouched, so releasing restores the original footage.
  Future<ProjectActionResult> setTimelineClipFrozen(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool frozen,
  });
  Future<ProjectTimelineMarkerPage> listTimelineMarkers(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
  });
  Future<ProjectTimelineSnapResult> resolveTimelineSnap(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectTimelineSnapOperation operation,
    required String clipId,
    String? targetTrackId,
    required ProjectRationalTime targetTime,
  });
  Future<ProjectActionResult> addTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectTimelineTrackKind kind,
  );
  Future<ProjectActionResult> importReviewedTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<ProjectCaptionCue> cues,
  );
  Future<ProjectCaptionImportPreview> previewTimelineCaptions(
    ProjectSessionHandle session,
    String path,
  );
  Future<ProjectTranscriptionModel> transcriptionModel(
    ProjectSessionHandle session,
  );
  Future<List<ProjectTranscriptionModel>> transcriptionModels(
    ProjectSessionHandle session,
  );
  Future<ProjectTranscriptionModel> selectTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  );
  Future<ProjectTranscriptionModel> removeTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  );
  Future<ProjectModelDownload> beginTranscriptionModelDownload(
    ProjectSessionHandle session,
    String modelId,
  );
  Future<ProjectTranscriptionModel> finishTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  );
  Future<void> cancelTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  );
  Future<ProjectTranscriptionJob> startTranscription(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  );
  Future<ProjectTranscriptionJob> transcriptionJob(
    ProjectSessionHandle session,
    String jobId,
  );
  Future<ProjectTranscriptProposal?> transcriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  );
  Future<void> clearTranscriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  );
  Future<void> cancelTranscription(ProjectSessionHandle session, String jobId);
  Future<ProjectActionResult> exportTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String path,
    required ProjectCaptionFileFormat format,
  });
  Future<ProjectActionResult> removeTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String trackId,
  );
  Future<List<ProjectComposition>> listCompositions(
    ProjectSessionHandle session,
  );

  /// A cheap fingerprint of the ledger and every file it names.
  ///
  /// The window polls this to decide whether the panel is worth reading again. It is
  /// NOT the state: two pictures of the same length written inside one clock tick
  /// share a fingerprint, which is why the state itself still reads the bytes.
  Future<int> compositionFingerprint(ProjectSessionHandle session);

  /// The files one render read when it ran, and which of them have moved since.
  ///
  /// Apart from [listCompositions] on purpose: the row already carries how MANY files
  /// there are, and reading every dependency of every row to draw the list would stat
  /// the whole folder each time the panel refreshes.
  Future<List<ProjectCompositionDependency>> compositionDependencies(
    ProjectSessionHandle session,
    String id,
  );

  /// Starts rendering one link as a job, and answers the job it queued.
  ///
  /// A render can be long, so this answers a job rather than blocking: a caller that
  /// awaited it froze for its whole length and had no way to stop it. It returns as soon
  /// as the work is queued, and the row polls.
  Future<ProjectExportJob> renderComposition(
    ProjectSessionHandle session,
    String id,
  );

  /// What a render started by [renderComposition] is doing.
  Future<ProjectExportJob> compositionRenderStatus(
    ProjectSessionHandle session,
    String jobId,
  );

  /// Stops a render between frames.
  Future<ProjectExportJob> cancelCompositionRender(
    ProjectSessionHandle session,
    String jobId,
  );

  /// Asks one render to keep itself current, or stops asking.
  ///
  /// Answers what the ledger now says rather than what was asked for, because the write
  /// is the ledger's: a caller that echoed its own argument could show "watching" for a
  /// save that did not land.
  Future<bool> setCompositionAutoRefresh(
    ProjectSessionHandle session,
    String id, {
    required bool watching,
  });

  Future<ProjectBusResult> addTimelineBus(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  });

  /// Changes the room on a group tracks already feed.
  ///
  /// Separate from [addTimelineBus] because they are different gestures with
  /// different consequences: making a group puts a track in it, and this changes what
  /// the group does to everything already there.
  Future<ProjectBusResult> updateTimelineBusRoom(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  });

  /// Silences a group, or auditions it, keeping everything else it holds.
  ///
  /// The two flags travel together because they are the two halves of one question
  /// — who is heard — and a caller that could set one without naming the other
  /// would have to read first, which is how two surfaces come to disagree about
  /// what the mix is.
  Future<ProjectBusResult> setTimelineBusState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required bool muted,
    required bool solo,
  });

  Future<ProjectActionResult> setTimelineTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectTimelineTrackState state,
  });

  /// Puts [clipIds] in one group, or takes them out of whatever group they are in.
  ///
  /// A group is what makes a picture and its sound one gesture: moving either
  /// moves both, in one undo step. Unlinking clears the whole group, so a clip
  /// cannot be left naming a group of one.
  Future<ProjectActionResult> linkTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required List<String> clipIds,
    bool unlink = false,
  });

  /// Inserts a clip. [mode] is `insert` (default) or `overwrite`; in overwrite
  /// the inserted span replaces its range, and [overwriteSplitClipId] supplies the
  /// fragment id when the span lands strictly inside one existing clip. The mode
  /// is a command input, never project state.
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
  });
  Future<ProjectActionResult> insertTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  });

  /// Every sequence the project holds, for a picker to choose from.
  ///
  /// A summary per sequence, not the sequences: a list carrying every inner
  /// timeline would make opening the picker cost as much as opening them all.
  Future<ProjectSequenceList> listProjectSequences(
    ProjectSessionHandle session,
  );

  /// Places a compound clip: a clip whose picture is a held sequence.
  ///
  /// Its own method rather than a content argument on the text one, because a
  /// compound clip has no text, no font and no formatting, and a shared entry point
  /// would accept arguments it must ignore.
  Future<ProjectActionResult> insertTimelineCompoundClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String sequenceId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
  });

  /// One held sequence's whole timeline, for a drill-in editor.
  ///
  /// Whole rather than paged: a sequence is bounded by what fits in one document, so a
  /// drill-in that paged its clips would need its own paging UI for a timeline a person
  /// can see at once.
  Future<ProjectSequenceTimeline> sequenceTimeline(
    ProjectSessionHandle session,
    String sequenceId,
  );

  /// Adds a track inside a held sequence.
  Future<ProjectActionResult> addSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectTimelineTrackKind kind,
  });

  /// Puts a title INSIDE a held sequence.
  ///
  /// A verb rather than a loose command-envelope call from the window: the panel has to
  /// build the engine's clip-settings envelope for `timeline.clip.insert_content`, and an
  /// envelope spelled by hand in Dart is a second definition of a shape the core owns —
  /// it goes stale the day a field is added, and it fails at the ENGINE with an arguments
  /// error rather than at the caller.
  /// Puts a caption clip inside a held sequence, on the caption track that holds it.
  ///
  /// `insertSequenceTextClip` writes a TITLE, and a title on a caption track is refused by the
  /// engine's own pair rule. The sequence panel offers a caption track, so without this door a
  /// person could add one and had nothing in the product that could go on it.
  Future<ProjectActionResult> insertSequenceCaptionClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  });

  Future<ProjectActionResult> insertSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  });

  /// Places a media clip inside a held sequence, through the scoped timeline verb.
  Future<ProjectActionResult> insertSequenceMediaClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required String mediaId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime sourceStart,
    required ProjectRationalTime duration,
  });

  Future<ProjectActionResult> removeSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  });

  /// Rewrites the words of a text clip inside a sequence.
  Future<ProjectActionResult> updateSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  });

  /// Moves SEVERAL clips inside a sequence by one delta.
  Future<ProjectActionResult> moveSequenceClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  });

  /// Slips a clip's source inside a sequence, leaving it where it sits.
  Future<ProjectActionResult> slipSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  });

  /// Rolls an edit point inside a sequence.
  Future<ProjectActionResult> rollSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  });

  /// Slides a clip inside a sequence, closing one gap and opening the other.
  Future<ProjectActionResult> slideSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  });

  /// Moves a track INSIDE a sequence to a new position.
  Future<ProjectActionResult> moveSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required int toIndex,
  });

  /// Removes a track INSIDE a sequence.
  Future<ProjectActionResult> removeSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
  });

  /// Changes a track's state INSIDE a sequence.
  Future<ProjectActionResult> setSequenceTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectTimelineTrackState state,
  });

  /// Splits a clip INSIDE a sequence at a time the person chose.
  Future<ProjectActionResult> splitSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineTime,
  });

  /// Removes a clip INSIDE a sequence and closes the gap it left.
  Future<ProjectActionResult> rippleDeleteSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  });

  /// Moves a clip INSIDE a sequence.
  ///
  /// A verb rather than a loose command-envelope call from each panel handler: the inner
  /// command's arguments are the engine's own, taken from the envelope for the same verb, and
  /// a surface that spelled them would be a second definition of a shape the engine publishes.
  Future<ProjectActionResult> moveSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  });

  /// Trims one edge of a clip INSIDE a sequence.
  ///
  /// `edge` is the engine's own word for it (`start`/`end`), and `ripple` is an explicit input
  /// rather than project state: an end edge is the timeline's decision, not a mode.
  Future<ProjectActionResult> trimSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String edge,
    required ProjectRationalTime timelineTime,
    required bool ripple,
  });

  /// Makes a sequence the project holds.
  ///
  /// A creation verb rather than a whole-registry write: a sequence carries a
  /// timeline of its own, and a timeline is filled clip by clip. The NAME is the
  /// person's; the id is the engine's, so a caller cannot collide with one another
  /// window just made.
  Future<ProjectActionResult> createTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int canvasWidth,
    required int canvasHeight,
  });

  /// Sets a sequence's own canvas, frame rate or shutter.
  ///
  /// A null half means "leave it alone"; a half-stated canvas or rate is refused by the
  /// engine rather than defaulted, because the other half would be a number nobody typed.
  Future<ProjectActionResult> setSequenceOutput(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    int? canvasWidth,
    int? canvasHeight,
    int? frameRateNumerator,
    int? frameRateDenominator,
    int? shutterBasisPoints,
  });

  /// Gives a sequence a different name.
  ///
  /// A name is what a person picks a shot by, and it is the one thing about a sequence that
  /// has nothing to do with what it draws — so a first guess has to be changeable.
  Future<ProjectActionResult> renameTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String name,
  });

  /// Removes a sequence the project holds.
  ///
  /// Refused while a compound clip still draws it, because a project that lost a
  /// sequence a clip names could not be saved.
  Future<ProjectActionResult> removeTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
  });

  Future<ProjectActionResult> updateTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  });
  Future<ProjectActionResult> moveTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  });

  /// Moves every listed clip on [trackId] by [delta] as one undo step.
  ///
  /// A group drag is one gesture; five separate moves would cost five undos and
  /// could stop half-applied, so the whole selection travels in one command.
  Future<ProjectActionResult> moveTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  });
  Future<ProjectActionResult> deleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  );

  /// Trims a clip edge. [ripple] pulls every later clip on the track with an end
  /// trim; it is an explicit command input and never project state.
  /// Reduces noise in one media file and writes the result to [destinationPath].
  ///
  /// This is a file-to-file media operation: no project state changes, and the
  /// result is ordinary media the caller can import. Passing no [noiseFloorDb] lets
  /// the bridge measure the material's own floor, which is what a surface should do.
  Future<AudioCleanupOutcome> cleanUpAudio(
    ProjectSessionHandle session, {
    required String sourcePath,
    required String destinationPath,
    int? noiseFloorDb,
    required int reductionDb,
  });

  /// Materialises a code artifact into an illustration video.
  ///
  /// This is not canonical project state: it reads a source file and writes a media
  /// file, so it needs no session and no revision. The scene construction and the
  /// encoder both live in Rust, behind this call, so the app cannot drift from the CLI.
  Future<MotionMaterializationOutcome> materializeIllustration({
    required String sourcePath,
    required String destinationPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
    required String title,
  });

  /// Moves a track to another position. Order is canonical: it decides which track
  /// a client reaches by index and which track is the first of its kind.
  Future<ProjectActionResult> moveTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required int toIndex,
  });
  Future<ProjectActionResult> trimTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
    bool? ripple,
  });

  /// Resizes a clip's timeline interval by moving one edge, keeping the other
  /// fixed. Media clips keep their source span and get a matching playback
  /// rate; still images change display duration only.
  Future<ProjectActionResult> resizeTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
  });

  /// Reads one clip's complete content and settings for the clipboard.
  Future<ProjectTimelineClipSnapshot> getTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  });

  /// Inserts a copied clip verbatim at [timelineStart], with only its position
  /// and target track changed.
  Future<ProjectActionResult> insertTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String contentJson,
    required String settingsJson,
  });

  /// Moves a clip's source window by [delta] without moving the clip: a slip never
  /// changes the cut or a neighbour. Positive takes later material, negative
  /// earlier.
  Future<ProjectActionResult> slipTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  });

  /// Moves the boundary between this clip and the one after it by [delta].
  Future<ProjectActionResult> rollTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  });

  /// Moves a clip in time by [delta] and lets its neighbours absorb the move.
  Future<ProjectActionResult> slideTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  });
  Future<ProjectActionResult> splitTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime timelineTime,
  });

  /// Lowers one music clip under every clip on [voiceTrackId] as one command
  /// and one undo entry. The clip is split at voice boundaries in Rust.
  Future<ProjectActionResult> duckTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String voiceTrackId,
    required int duckDecibels,
  });
  Future<ProjectActionResult> rippleDeleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  );

  /// Adds a marker to the SEQUENCE a drill-in is showing.
  ///
  /// The engine allows markers inside a sequence (`timeline.marker.add` is one of the verbs a
  /// sequence may run) and the panel hid the control because the BRIDGE had no scoped verb,
  /// not because the operation was refused. This closes that.
  Future<ProjectActionResult> addSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectRationalTime timelineTime,
    required String label,
  });

  Future<ProjectActionResult> addTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectRationalTime timelineTime,
    required String label,
  });

  /// Detects beats/downbeats on the host for [mediaId] and, when [addMarkers]
  /// is true, adds ordinary timeline markers at each beat (offset by
  /// [timelineOffset]). Returns the host's action result so the caller can
  /// refresh the timeline, including the new markers.
  Future<ProjectActionResult> detectMediaBeats(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String mediaId,
    required ProjectRationalTime timelineOffset,
    String detector = 'beat-this',
    double sensitivity = 50,
    double minConfidence = 0.5,
    bool addMarkers = true,
  });

  /// Moves a marker inside the sequence a drill-in is showing.
  Future<ProjectActionResult> moveSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required ProjectRationalTime timelineTime,
  });

  /// Renames a marker inside the sequence a drill-in is showing.
  Future<ProjectActionResult> renameSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required String label,
  });

  /// Deletes a marker inside the sequence a drill-in is showing.
  Future<ProjectActionResult> deleteSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
  });

  Future<ProjectActionResult> moveTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required ProjectRationalTime timelineTime,
  });
  Future<ProjectActionResult> renameTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required String label,
  });
  Future<ProjectActionResult> deleteTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String markerId,
  );
  Future<ProjectMediaArtifactRequest> requestMediaThumbnail(
    ProjectSessionHandle session,
    String mediaId,
  );
  Future<ProjectMediaArtifactRequest> requestMediaWaveform(
    ProjectSessionHandle session,
    String mediaId,
  );
  Future<ProjectMediaArtifact?> readMediaArtifact(
    ProjectSessionHandle session, {
    required ProjectMediaArtifactKind kind,
    required String cacheKey,
  });
  Stream<ProjectMediaArtifactEvent> watchMediaArtifacts(
    ProjectSessionHandle session,
  );
  Future<ProjectActionResult> importMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String source,
  );

  /// Imports one file, recording the catalogue asset its bytes are.
  ///
  /// A separate name rather than an optional parameter on [importMedia]: an import
  /// that credits an asset is a different claim about the file, and every caller of
  /// [importMedia] is importing something the catalogue did not produce.
  Future<ProjectActionResult> importCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String source, {
    required String assetId,
  });

  /// Render a real preview frame of a native 3D scene held by this project.
  Future<Uint8List> previewScene3d(
    ProjectSessionHandle session,
    String sceneJson, {
    required int timeMs,
    int width = 640,
    int height = 360,
  });

  /// Add a live native 3D scene media item to the project.
  Future<ProjectScene3dAddResult> addScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String sceneJson,
  );

  /// Replace the live scene document behind an existing scene media item.
  Future<ProjectActionResult> updateScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String sceneJson,
  );
  Future<ProjectActionResult> relinkMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String source,
  );

  /// Relinks one item, restating which catalogue entry the new bytes are.
  ///
  /// A separate name for the same reason [importCatalogueAsset] has one: a relink
  /// that NAMES the entry is a different claim from a relink that says nothing.
  /// [relinkMedia] leaves the recorded credit alone, which is right when a file
  /// moved and wrong when the replacement is different content — the engine cannot
  /// tell those apart, so the caller that knows has to say so.
  Future<ProjectActionResult> relinkCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String source, {
    required String assetId,
  });

  /// Relinks every source whose file this host cannot see to a file the folder
  /// listing offered.
  ///
  /// The result reports what was RELINKED and what was left alone with a reason,
  /// because a folder that matches three of four sources is a useful outcome and
  /// not a failure — reporting it as one would send a person looking for a problem
  /// that is not there.
  Future<ProjectMissingMediaRelinkResult> relinkMissingMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<String> candidatePaths,
  );
  Future<ProjectActionResult> removeMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  );
  Future<ProjectActionResult> save(ProjectSessionHandle session);
  Future<ProjectActionResult> autosaveCheckpoint(ProjectSessionHandle session);

  /// The largest an export of this shape is expected to be, or null when the
  /// shape cannot support a bound.
  ///
  /// Asked through the gateway rather than by calling the bridge from the
  /// dialog, for the same reason every other engine question is: a build whose
  /// bridge is not loaded (a widget test, a stub platform) must draw a dialog
  /// without an estimate, not throw while one is being built.
  Future<BigInt?> exportSizeBound({
    required String profile,
    required int width,
    required int height,
    required String quality,
    required BigInt frames,
    required BigInt frameRateNumerator,
    required BigInt frameRateDenominator,
    ExportSettings? settings,
  });

  Future<ProjectExportJob> startExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String destination, {
    String? quality,
    int? shortSide,
    String? performanceProfile,
    String? preferredH264Encoder,
    String? profile,

    /// Whether frames composite over transparency. `null` leaves it to the
    /// profile: a PNG sequence is a matte pass, everything else is a finished
    /// picture.
    bool? transparentBackground,

    /// A previous delivery of this project, whose frames the engine may copy
    /// where the project has not changed them. `null` renders every frame.
    String? reuseFrom,

    /// Per-job extended export choices (FPS, resolution, bit depth, audio).
    ExportSettings? settings,
  });
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  );
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  );
  Future<ProjectExportQueueSnapshot> exportQueueSnapshot(
    ProjectSessionHandle session,
  );
  Future<ProjectExportQueueResult> reorderExportQueue(
    ProjectSessionHandle session,
    String jobId,
    int newWaitingIndex,
  );
  Future<ProjectExportQueueResult> cancelExportQueue(
    ProjectSessionHandle session,
    String jobId,
  );
  Future<ProjectExportQueueSnapshot> clearFinishedExportQueue(
    ProjectSessionHandle session,
  );
  Future<void> close(
    ProjectSessionHandle session, {
    required bool discardUnsaved,
    bool discardRecoveryCheckpoint = false,
  });
  Stream<ProjectHostEvent> watch(ProjectSessionHandle session);
  Future<ProjectRecoveryInspection> inspectRecovery(String path);
  Future<ProjectRecoveryActionResult> applyRecovery(String path);
  Future<ProjectRecoveryActionResult> discardRecovery(String path);
}

/// A materialised illustration video, or why there is none.
class MotionMaterializationOutcome {
  const MotionMaterializationOutcome({
    required this.succeeded,
    required this.destinationPath,
    required this.frameCount,
    required this.width,
    required this.height,
    required this.frameRateNumerator,
    required this.frameRateDenominator,
    required this.bytesWritten,
    required this.errorCode,
    required this.message,
  });

  final bool succeeded;
  final String destinationPath;
  final int frameCount;
  final int width;
  final int height;
  final int frameRateNumerator;
  final int frameRateDenominator;
  final int bytesWritten;
  final String errorCode;
  final String message;
}

/// What the embedded web surface is doing, as the Settings row draws it.
///
/// The address is the one a person can open, which is not the bind address when
/// the surface listens on the safe auto set (loopback + active VPN interfaces):
/// the host reports the VPN address it would actually be reached on instead.
class ProjectWebSurfaceState {
  const ProjectWebSurfaceState({
    required this.running,
    required this.address,
    required this.host,
    required this.port,
    required this.connections,
  });

  /// The row's starting state before the surface has ever been asked: the same
  /// defaults the core would use, so the port field is not empty on first open.
  const ProjectWebSurfaceState.stopped()
    : running = false,
      address = null,
      host = 'auto',
      port = 8737,
      connections = 0;

  final bool running;
  final String? address;
  final String host;
  final int port;
  final int connections;
}
