import 'dart:async';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../production/effect_kind_naming.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../widgets/or_color_field.dart';
import '../widgets/or_widgets.dart';
import 'clip_animation_panel.dart';
import 'clip_layout_presets.dart';
import 'editor_frame_rate.dart';
import 'editor_panel_header.dart';
import 'curve_editor.dart';
import 'editor_timeline_dialogs.dart';
import 'effect_browser_panel.dart';
import 'automation_editor.dart';
import 'inspector_audio_validation.dart';
import 'shader_editor_dialog.dart';
import 'speed_ramp.dart';
import 'speed_ramp_dialog.dart';
import 'transition_preview.dart';

/// Human-facing unit conversion for the inspector. Canonical state stays in the
/// engine's milli / basis-point integers; these helpers are the only place the
/// UI translates between the two, so a field never exposes `1/4` or `(bp)`.
String _plainNumber(double value, {int decimals = 3}) {
  if (!value.isFinite) return '0';
  var fixed = value.toStringAsFixed(decimals);
  if (fixed.contains('.')) {
    fixed = fixed.replaceFirst(RegExp(r'0+$'), '');
    fixed = fixed.replaceFirst(RegExp(r'\.$'), '');
  }
  return fixed.isEmpty ? '0' : fixed;
}

String _percentLabel(int milli) => _plainNumber(milli / 10);
String _basisPercentLabel(int basisPoints) => _plainNumber(basisPoints / 100);
String _degreesLabel(int milliDegrees) => _plainNumber(milliDegrees / 1000);
String _pixelsLabel(int milliPixels) => _plainNumber(milliPixels / 1000);
String _secondsLabel(ProjectRationalTime time) =>
    _plainNumber(time.numerator.toDouble() / time.denominator);

double? _finiteNumber(String text) {
  final value = double.tryParse(text.trim());
  return value != null && value.isFinite ? value : null;
}

int? _percentToMilli(
  String text, {
  int minimum = -100000,
  int maximum = 100000,
}) {
  final value = _finiteNumber(text);
  if (value == null) return null;
  final milli = (value * 10).round();
  return milli >= minimum && milli <= maximum ? milli : null;
}

/// Exposure is authored in stops, so a field reading `1.5` means one and a half
/// stops and 1 500 milli-stops. It is not a percentage and must not be read as
/// one.
int? _decimalToMilli(String text, int limit) {
  final value = _finiteNumber(text);
  if (value == null) return null;
  final milli = (value * 1000).round();
  return milli >= -limit && milli <= limit ? milli : null;
}

int? _basisPercentToBasisPoints(String text) {
  final value = _finiteNumber(text);
  if (value == null) return null;
  final points = (value * 100).round();
  return points >= 0 && points <= 10000 ? points : null;
}

/// A corner position in percent, which a pin is allowed to put outside the
/// frame: `-40` means forty percent of a layer width to the left of the layer.
///
/// The bound is the core's `CornerPin::MAX_BASIS_POINTS`, ten layer widths.
int? _signedBasisPercentToBasisPoints(String text) {
  final value = _finiteNumber(text);
  if (value == null) return null;
  final points = (value * 100).round();
  return points.abs() <= 100000 ? points : null;
}

int? _degreesToMilliDegrees(String text) {
  final value = _finiteNumber(text);
  if (value == null) return null;
  final milli = (value * 1000).round();
  return milli >= -360000 && milli <= 360000 ? milli : null;
}

/// Reads a pixel count and refuses it past `limit` rather than clamping: a
/// silently shortened streak is a picture nobody asked for.
/// The model's own bound on a zoom blur's reach, in basis points.
///
/// Repeated here rather than imported because the app talks to the bridge, not to
/// the core crate; the value is pinned by the lane that refuses 6 001.
const int _maxZoomBlurBasisPoints = 6000;

int? _boundedPixelsToMilli(String text, int limit) {
  final value = _finiteNumber(text);
  if (value == null || value < 0) return null;
  final milli = (value * 1000).round();
  return milli <= limit * 1000 ? milli : null;
}

int? _pixelsToMilliPixels(String text) {
  final value = _finiteNumber(text);
  if (value == null || value < 0) return null;
  final milli = (value * 1000).round();
  return milli <= 128000 ? milli : null;
}

/// The range a numeric inspector field shows and accepts, in the field's own
/// units -- percents for a percentage, degrees for an angle.
///
/// One table, because the input formatter and the Apply-time conversion used to
/// disagree: the field allowed a value the conversion then refused, so `X (%)`
/// kept `-20000` while Apply silently declined to write it. The stored units are
/// milli-values, so a percent range of ±10 000 is ±100 000 milli-canvas, and the
/// field has to say the same number the conversion enforces.
(int, int) _fieldRange(String key) => switch (key) {
  'x' || 'y' => (-10000, 10000),
  'scale_x' || 'scale_y' => (1, 10000),
  'rotation' => (-360, 360),
  'anchor_x' ||
  'anchor_y' ||
  'crop_left' ||
  'crop_top' ||
  'crop_right' ||
  'crop_bottom' ||
  'opacity' => (0, 100),
  'brightness' => (-100, 100),
  'contrast' || 'saturation' => (0, 400),
  'blur' => (0, 128),
  'exposure' => (-4, 4),
  'temperature' || 'tint' || 'vibrance' => (-100, 100),
  'vignette' || 'sharpen_amount' => (0, 400),
  'sharpen_radius' => (0, 32),
  'posterize_levels' => (2, 64),
  'hue_rotate' => (-360, 360),
  'motion_blur_distance' => (0, 64),
  'motion_blur_angle' => (-360, 360),
  'spin_blur_sweep' => (-180, 180),
  'zoom_blur_amount' => (0, 60),
  'glow_radius' => (0, 64),
  'glow_amount' => (0, 100),
  'grain_amount' => (0, 100),
  'grain_size' => (1, 16),
  'shadow_lift' => (0, 100),
  'highlight_recover' => (0, 100),
  // Basis points of 1.0, so the field reads as a percentage.
  'clarity_amount' => (0, 100),
  'pixelate_size' => (1, 200),
  // Milli-pixels of the composition, so the field reads in pixels.
  'glitch_distance' => (0, 200),
  // Thousandths of the picture height, read as a percentage of it.
  'glitch_band' => (1, 100),
  'edge_detect_amount' => (0, 100),
  'sketch_amount' => (0, 100),
  'vhs_chroma' => (0, 100),
  'vhs_scanlines' => (0, 100),
  _ => (-1000, 1000),
};

/// The numeric field labels are percentages, so a milli value becomes text.
String _percentText(int? milli) =>
    milli == null ? '0' : _plainNumber(milli / 10);

/// The amount fields that are percentages of a basis-point value: the model
/// carries 10 000 for 100 %, and the field reads 100.
String _basisPercentText(int? points) =>
    points == null ? '0' : _plainNumber(points / 100);

/// The text a catalogue entry's values become in the fields that own them.
///
/// One mapper, free-standing so the round trip is checkable without a widget
/// tree: a catalogue pick must write the number a person would have typed into
/// that field, in the unit its label names. The entry carries milli-values, so
/// each arm converts to its own field's unit — pixels here, a percentage there,
/// degrees in two places.
///
/// The pixel arms divide by 1 000. The blur and sharpen arms divided by 100
/// until this was one function, which made picking "Gaussian blur" from the
/// effect library fill the field with 40 for a 4 px radius, so applying it wrote
/// a 40 px blur — a picture nobody asked for, from one tap on a library entry.
Map<String, String> effectFieldText(
  String id, {
  int? amountMilli,
  int? radiusMilli,
  int? levels,
  Map<String, int> named = const {},
}) {
  // The engine publishes each value under the NAME its schema gives it, and the
  // three slots are only a wire shape: `glitch` carries its band through the
  // amount slot and its distance through the radius one, the opposite of the
  // order its schema lists. An arm that reads by name cannot be transposed, so
  // every arm that has two numbers does — and falls back to the slots only when
  // the caller had no names to give.
  int slot(String name, int fallback) => named[name] ?? fallback;
  final pixels = _plainNumber((radiusMilli ?? 0) / 1000);
  final amount = _percentText(amountMilli);
  switch (id) {
    case 'brightness':
      return {'brightness': amount};
    case 'contrast':
      return {'contrast': amount};
    case 'saturation':
      return {'saturation': amount};
    case 'gaussian_blur':
      return {'blur': pixels};
    case 'exposure':
      return {'exposure': _plainNumber((amountMilli ?? 0) / 1000)};
    case 'temperature':
      return {'temperature': amount};
    case 'tint':
      return {'tint': amount};
    case 'vibrance':
      return {'vibrance': amount};
    case 'vignette':
      return {'vignette': amount};
    case 'sharpen':
      return {'sharpen_amount': amount, 'sharpen_radius': pixels};
    case 'posterize':
      return {'posterize_levels': '${levels ?? 8}'};
    case 'hue_rotate':
      return {'hue_rotate': _plainNumber((amountMilli ?? 0) / 1000)};
    case 'glow':
      return {
        'glow_amount': _basisPercentText(amountMilli),
        'glow_radius': pixels,
      };
    case 'grain':
      return {
        'grain_amount': _basisPercentText(
          slot('amount_basis_points', amountMilli ?? 0),
        ),
        'grain_size': '${slot('size_hundredths', radiusMilli ?? 2)}',
      };
    case 'shadow_highlight':
      // The two slots the catalogue reports are the lift and the recovery, in
      // that order, which is how `from_wire_values` reads them back.
      return {
        'shadow_lift': _basisPercentText(amountMilli),
        'highlight_recover': _basisPercentText(radiusMilli),
      };
    case 'clarity':
      return {
        'clarity_amount': _basisPercentText(amountMilli),
        'clarity_radius': pixels,
      };
    // One number, in the radius slot: a size has no percentage form.
    case 'pixelate':
      return {'pixelate_size': pixels};
    // The same pair shape the clarity look already uses: the amount slot first,
    // the radius slot second, in the order the catalogue reports them.
    case 'glitch':
      return {
        'glitch_distance': _plainNumber(
          slot('distance_milli', radiusMilli ?? 0) / 1000,
        ),
        'glitch_band': _plainNumber(slot('band_milli', amountMilli ?? 0) / 10),
      };
    case 'edge_detect':
      return {'edge_detect_amount': _basisPercentText(amountMilli)};
    case 'sketch':
      return {'sketch_amount': _basisPercentText(amountMilli)};
    case 'vhs':
      return {
        'vhs_scanlines': _basisPercentText(
          slot('scanline_basis_points', amountMilli ?? 0),
        ),
        'vhs_chroma': _plainNumber(
          slot('chroma_shift_milli', radiusMilli ?? 0) / 1000,
        ),
      };
    case 'spin_blur':
      return {'spin_blur_sweep': _plainNumber((amountMilli ?? 0) / 1000)};
    case 'zoom_blur':
      return {'zoom_blur_amount': _basisPercentText(amountMilli)};
    case 'motion_blur':
      // The catalogue carries the distance in milli-pixels and the angle in
      // milli-degrees; the fields are pixels and degrees. Read by name, because
      // this is the one kind whose amount slot holds the distance while its
      // schema lists the distance first as well: the two orders agree here, and
      // naming them is what keeps them agreeing.
      return {
        'motion_blur_distance': _plainNumber(
          slot('distance_milli', amountMilli ?? 0) / 1000,
        ),
        'motion_blur_angle': _plainNumber(
          slot('angle_milli_degrees', radiusMilli ?? 0) / 1000,
        ),
      };
    default:
      return const {};
  }
}

class EditorInspectorPanel extends StatefulWidget {
  const EditorInspectorPanel({
    super.key,
    required this.isProjectWorkspace,
    required this.project,
    required this.gateway,
    required this.session,
    required this.trackId,
    required this.clipId,
    this.clip,
    required this.isVisualTrack,
    required this.isAudioTrack,
    required this.trackLocked,
    required this.busy,
    this.sequenceFrameRate,
    this.contentEnd,
    this.trackCount = 0,
    this.clipCount = 0,
    this.onSetSequenceFrameRate,
    this.sequenceShutterBasisPoints = 0,
    this.onSetSequenceShutter,
    this.aiGeneration,
    this.onSetAiGeneration,
    this.pickLutTable,
    required this.onUpdate,
    required this.onUpdateAudio,
    this.onDetectBeats,
    this.onUpdatePlaybackRate,
    this.onSetReversed,
    this.onSetFrozen,
    this.onClose,
    this.showHeader = true,
    this.playhead,
  });

  final bool showHeader;
  final bool isProjectWorkspace;
  final ProjectReadModel? project;
  final ProjectGateway? gateway;
  final ProjectSessionHandle? session;
  final String? trackId;
  final String? clipId;
  final ProjectTimelineClip? clip;
  final bool isVisualTrack;
  final bool isAudioTrack;
  final bool trackLocked;
  final bool busy;

  /// Sequence facts the inspector states when no clip is selected, so the
  /// right panel always answers a question instead of going blank.
  final ProjectRationalRate? sequenceFrameRate;
  final ProjectRationalTime? contentEnd;
  final ValueChanged<ProjectRationalRate?>? onSetSequenceFrameRate;

  /// How wide the sequence shutter is, in ten-thousandths of one frame interval.
  ///
  /// Zero is the closed shutter, and it is the default a project that never
  /// asked for one is in.
  final int sequenceShutterBasisPoints;

  /// Asks the host for one `.cube` file to add to this project's table folder.
  ///
  /// The inspector does not open file dialogs itself: which panel a host offers,
  /// and whether a sandboxed build may read the answer, is the host's business.
  /// Null means the host has no way to pick one, and then no import control is
  /// drawn — which is what keeps this row honest on a build without a picker.
  final Future<String?> Function()? pickLutTable;
  final ValueChanged<int>? onSetSequenceShutter;

  /// The project-level AI video generation settings and every generated asset's
  /// compatibility with them.
  final ProjectAiGenerationStatus? aiGeneration;

  /// Writes (width, height, frame-rate numerator, frame-rate denominator).
  final void Function(int width, int height, int numerator, int denominator)?
  onSetAiGeneration;
  final int trackCount;
  final int clipCount;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel,
    String,
    String,
    ProjectTimelineVisualSettings,
  )?
  onUpdate;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel,
    String,
    String,
    ProjectTimelineAudioSettings,
  )?
  onUpdateAudio;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel,
    String,
    String,
    ProjectRationalRate,
  )?
  onUpdatePlaybackRate;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool reversed,
  )?
  onSetReversed;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool frozen,
  )?
  onSetFrozen;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel project,
    String mediaId,
    ProjectRationalTime timelineOffset,
    String detector,
    bool addMarkers,
  )?
  onDetectBeats;
  final VoidCallback? onClose;

  /// Where the playhead sits on the sequence, so a keyframe can be added at
  /// the frame the person is looking at.
  final ProjectRationalTime? playhead;

  @override
  State<EditorInspectorPanel> createState() => _EditorInspectorPanelState();
}

class _EditorInspectorPanelState extends State<EditorInspectorPanel> {
  final Map<String, TextEditingController> _fields = {
    for (final key in [
      ..._visualFieldKeys,
      ..._visualTimeFieldKeys,
      ..._curveFieldKeys,
    ])
      key: TextEditingController(),
  };
  final Map<String, TextEditingController> _audioFields = {
    for (final key in _audioFieldKeys) key: TextEditingController(),
  };
  bool _loading = false;
  bool _saving = false;

  /// Whether the panel is in the middle of something, and an edit would race it.
  ///
  /// A getter rather than a field. It used to be a field whose only assignments
  /// were its initialiser, so the two automation editors it gated were **always**
  /// enabled while the panel was saving or loading. A locked track does not depend
  /// on it — the panel replaces its whole body with "Unlock the selected track to
  /// edit clip settings", so no editor is built at all — which is why the claim
  /// this comment first made was wrong and is corrected here rather than left to
  /// mislead the next reader. The Apply button has always been gated by the same
  /// condition, so both surfaces now agree by construction.
  bool get _busy => _saving || _loading || widget.busy;
  String? _error;
  int _loadGeneration = 0;
  final Set<ProjectTimelineEffectKind> _modifiedEffects = {};

  /// The catalogue, so a browser pick can read the value it applies at instead
  /// of the panel inventing one.
  List<rust.EffectCatalogEntryView> _catalog = const [];

  /// Every saved transition, so the picker can offer the ones a person named
  /// rather than only the built-in set.
  ///
  /// Read through the session's own capability, because the store lives beside
  /// the project and the panel does not know where that is.
  List<ProjectTransitionPreset> _savedTransitions = const [];

  /// Whether the last transition save or delete failed, and why.
  String? _transitionPresetError;

  /// The saved preset being looked at, if any.
  ///
  /// Kept apart from the form on purpose: looking at a preset must not choose
  /// it. Tapping the chip loads the kind, the length and the curve into the
  /// form, and that is a decision; the eye beside it only draws the join, so a
  /// person can compare two saved cuts without writing either of them down.
  String? _previewingTransitionSlug;

  Future<void> _loadTransitionPresets() async {
    final capability = widget.session is ProjectTransitionHandle
        ? widget.session! as ProjectTransitionHandle
        : null;
    if (capability == null) return;
    try {
      final presets = await capability.listTransitionPresets();
      if (!mounted) return;
      setState(() => _savedTransitions = presets);
    } catch (_) {
      // A store that cannot be read leaves the built-in kinds usable; it does
      // not take the transitions section down with it.
    }
  }

  /// Saves the cut that is currently on the clip.
  ///
  /// Read from the project rather than from the field, because a field that was
  /// typed but never applied is not a transition the project has.
  Future<void> _saveTransitionPreset({required bool outgoing}) async {
    final capability = widget.session is ProjectTransitionHandle
        ? widget.session! as ProjectTransitionHandle
        : null;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    if (capability == null || trackId == null || clipId == null) return;
    final draft = await showDialog<_TransitionDraft>(
      context: context,
      builder: (context) => const _TransitionNameDialog(),
    );
    if (draft == null || !mounted) return;
    final result = await capability.saveTransitionPreset(
      trackId: trackId,
      clipId: clipId,
      name: draft.name,
      outgoing: outgoing,
      licence: draft.licence,
    );
    if (!mounted) return;
    setState(
      () => _transitionPresetError = result.ok
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.code, result.message),
            ),
    );
    if (result.ok) await _loadTransitionPresets();
  }

  /// Forgets a saved transition.
  ///
  /// The store could always drop one — `or effects transitions delete` and
  /// `ProjectTransitionHandle::deleteTransitionPreset` both existed — but no
  /// control reached it, so a name saved by mistake stayed in the picker for
  /// ever and the only way out was the terminal. The row that offers
  /// **Save in as…** therefore also offers the way back.
  ///
  /// The chip is not re-read from the store to decide what to remove: the name
  /// IS the key the store uses, and a re-read between the tap and the delete
  /// could remove a preset the person did not see.
  Future<void> _forgetSavedTransition(ProjectTransitionPreset preset) async {
    final capability = widget.session is ProjectTransitionHandle
        ? widget.session! as ProjectTransitionHandle
        : null;
    if (capability == null || _saving) return;
    // Asked before it goes, because the answer is a file on disk and the store
    // keeps no undo. The question carries the name and the edge, since two
    // presets can be the same join saved for opposite ends of a clip.
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        key: const ValueKey('transition-forget-confirm'),
        title: Text('Forget ${preset.name}?'),
        content: Text(
          '${preset.summary}\n\nThe saved transition is removed from this '
          'machine. Clips that already use it keep the cut they were given.',
        ),
        actions: [
          TextButton(
            key: const ValueKey('transition-forget-cancel'),
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: const Text('Keep'),
          ),
          TextButton(
            key: const ValueKey('transition-forget-accept'),
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: const Text('Forget'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() => _saving = true);
    try {
      final gone = await capability.deleteTransitionPreset(preset.name);
      if (!mounted) return;
      setState(() {
        // A store that answers false removed nothing, so the chip stays and the
        // sentence says why rather than the row quietly keeping the name as if
        // the delete had landed.
        _transitionPresetError = gone
            ? null
            : 'That transition could not be removed from the store.';
        if (gone) {
          _savedTransitions = _savedTransitions
              .where((saved) => saved.slug != preset.slug)
              .toList(growable: false);
          if (_previewingTransitionSlug == preset.slug) {
            _previewingTransitionSlug = null;
          }
        }
      });
      if (gone) await _loadTransitionPresets();
    } catch (error) {
      if (mounted) {
        setState(
          () => _transitionPresetError =
              'That transition could not be removed: $error',
        );
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  /// Applies a saved transition to the cut it was captured from.
  ///
  /// The length is the point of saving one: a preset that wrote only a kind
  /// would come back half a second long whatever it was saved at, and half a
  /// second is a different cut.
  ///
  /// So is the edge. A clip's two joins are different cuts, and a preset
  /// captured from the outgoing one used to be written onto the incoming one,
  /// because the store took the side and then had nowhere to keep it. The
  /// fields written below therefore follow the preset rather than the form.
  void _applySavedTransition(ProjectTransitionPreset preset) {
    final kind = ProjectTimelineTransition.values.firstWhere(
      (transition) => transition.wireName == preset.kind,
      orElse: () => ProjectTimelineTransition.none,
    );
    if (kind == ProjectTimelineTransition.none) {
      setState(
        () => _transitionPresetError =
            'This build cannot draw ${preset.kindLabel}.',
      );
      return;
    }
    final outgoing = preset.side == ProjectTransitionSide.outgoing;
    final side = outgoing ? 'transition_out' : 'transition_in';
    _setFieldText('${side}_kind', '${kind.code}');
    _setFieldText(
      '${side}_duration',
      '${preset.duration.numerator}/${preset.duration.denominator}',
    );
    setState(() {
      // The curve comes back with the kind and the length: a preset that
      // reproduced two of the three things it saved would apply a join nobody
      // tuned.
      if (outgoing) {
        _transitionOutEasing = preset.easing;
        _updateTransitionOut = true;
      } else {
        _transitionInEasing = preset.easing;
        _updateTransitionIn = true;
      }
      _transitionPresetError = null;
    });
  }

  Future<void> _loadCatalog() async {
    if (_catalog.isNotEmpty) return;
    try {
      final entries = await rust.listEffects(query: '');
      if (!mounted) return;
      setState(() => _catalog = entries);
    } catch (_) {
      // A catalogue that cannot be read (notably on the served Web, where the
      // native catalogue binding is absent) leaves the fields usable and must
      // not prevent the host-backed LUT and shader libraries from loading.
    }
    final ProjectLutHandle? luts = widget.session is ProjectLutHandle
        ? widget.session! as ProjectLutHandle
        : null;
    if (luts != null) {
      try {
        final names = await luts.listLuts();
        final shaders = await luts.listShaders();
        if (mounted) {
          setState(() {
            _lutNames
              ..clear()
              ..addAll(names);
            _shaders = shaders;
          });
        }
      } catch (_) {
        // The LUT/shader lists are optional picker sources; a read failure
        // leaves the fields on their existing values.
      }
    }
  }

  /// The bypass mask the inspector will write, and whether it changed. The
  /// mask mirrors the clip's own so a toggle keeps every other entry's state.
  int _bypassedEffects = 0;
  bool _updateEffectBypass = false;

  /// The clip's effect stack in evaluation order, as the bridge reports it. A
  /// bypass mask is an index into this, so the inspector cannot offer a toggle
  /// without it.
  List<int> _effectStack = const [];

  /// Whether this apply writes the whole effect stack, which a reorder or a
  /// removal needs because the per-kind values cannot express either.
  bool _updateEffectStack = false;

  /// The EQ and compressor the panel will write, or null for none. Kept as
  /// whole values so a field the panel does not show cannot be reset by a
  /// field it does.
  ProjectTimelineEq? _eq;
  ProjectTimelineCompressor? _compressor;
  ProjectTimelineEcho? _echo;

  /// The clip's voice enhancement, or null for none. Nullable rather than
  /// defaulted for the same reason the echo is: "off" and "on at 0%" are
  /// different states on disk, and storing an all-zero stage would make every
  /// clip pay for four notches that change nothing.
  ProjectTimelineVoiceEnhance? _voiceEnhance;
  ProjectTimelineReverb? _reverb;
  ProjectTimelineChorus? _chorus;
  ProjectTimelinePitch? _pitch;
  final Map<String, TextEditingController> _echoFields = {};
  final Set<String> _echoEditing = {};
  List<AutomationPoint> _gainCurve = const [];
  List<AutomationPoint> _panCurve = const [];
  final Map<String, TextEditingController> _eqFields = {};
  final Map<String, TextEditingController> _compressorFields = {};

  /// The fields the person typed into. A field that was not touched follows the
  /// model, so toggling a stage off and on shows its values again instead of
  /// whatever was last typed.
  final Set<String> _eqEditing = {};
  final Set<String> _compressorEditing = {};
  bool _updateTransitionIn = false;
  bool _updateTransitionOut = false;

  /// How each end of the transition spends its time. Held as the enum rather
  /// than a text field: a curve is a choice from four, not a number.
  ProjectTimelineTransitionEasing _transitionInEasing =
      ProjectTimelineTransitionEasing.steady;
  ProjectTimelineTransitionEasing _transitionOutEasing =
      ProjectTimelineTransitionEasing.steady;

  /// The mode the inspector will write. It starts as whatever the clip holds,
  /// so a cosmetic edit elsewhere never silently resets it.
  ProjectTimelineBlend _blend = ProjectTimelineBlend.normal;

  /// The mask the inspector will write, or null for none. Kept as a whole value
  /// so every field of it is written in the one command.
  ProjectTimelineMask? _mask;

  /// Where the inspector will put the layer's four corners, or null for the
  /// frame as shot. Kept as a whole value for the same reason the mask is.
  ProjectTimelineCornerPin? _cornerPin;

  /// The chroma key the inspector will write, or null for none.
  ProjectTimelineChromaKey? _chromaKey;

  /// The model-assisted background removal this clip carries, or null for none.
  ProjectTimelineBackgroundRemoval? _backgroundRemoval;

  String _beatDetector = 'beat-this';
  bool _beatBusy = false;

  /// The curve set as text, the same form the engine stores. Empty means the
  /// identity, which is also how a project says it never graded.
  String _curveMaster = '';
  String _curveRed = '';
  String _curveGreen = '';
  String _curveBlue = '';

  /// Whether the next apply writes the curve set. A panel that only moved a crop
  /// must not blank a grade it never mentioned.
  bool _updateCurves = false;

  /// Whether this clip grades what is beneath it. Reset to the clip's own value
  /// whenever the selection changes, because it is a property of the layer and
  /// not a control a person drags.
  bool _adjustment = false;
  bool _updateAdjustment = false;

  /// The three wheels, held as pairs of axis percentages plus a brightness in
  /// code levels. Kept apart from [_fields] because a wheel is a pad rather than
  /// a text field: the pads write here, and the numbers below the pad and the pad
  /// itself therefore cannot disagree.
  final Map<String, Offset> _wheelAxes = {
    'shadows': Offset.zero,
    'midtones': Offset.zero,
    'highlights': Offset.zero,
  };
  final Map<String, double> _wheelLuma = {
    'shadows': 0,
    'midtones': 0,
    'highlights': 0,
  };

  /// Whether the next apply writes the wheels.
  bool _updateWheels = false;

  /// The lookup table the inspector will write, empty for none. A name the
  /// project's folder does not hold is refused by the engine, so this field is
  /// never a grade that silently renders ungraded.
  String _lutName = '';
  double _lutPercent = 100;
  bool _updateLut = false;

  /// The tables this project's folder holds, for the chooser.
  final List<String> _lutNames = [];

  /// The shader the inspector will write, empty for none, and how much of it.
  String _shaderName = '';
  double _shaderPercent = 100;

  /// The shader's own parameters, carried through untouched.
  ///
  /// The panel has no control for them, which is exactly why it must still forward
  /// them: this value is rebuilt from the fields the panel shows, and a rebuild that
  /// dropped a field no control mentions would clear a shader's parameters the moment
  /// somebody moved its strength slider.
  List<int> _shaderParametersMilli = const [];
  bool _updateShader = false;

  /// The shaders this project holds, with their sources, for the chooser and the
  /// editor's own reading of what a layer is drawing.
  List<ProjectShaderSummary> _shaders = const [];

  @override
  void initState() {
    super.initState();
    _loadSettings();
  }

  @override
  void didUpdateWidget(covariant EditorInspectorPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.project?.projectId != widget.project?.projectId ||
        oldWidget.project?.projectInstanceId !=
            widget.project?.projectInstanceId ||
        oldWidget.project?.revision != widget.project?.revision ||
        oldWidget.trackId != widget.trackId ||
        oldWidget.clipId != widget.clipId ||
        oldWidget.isVisualTrack != widget.isVisualTrack ||
        oldWidget.isAudioTrack != widget.isAudioTrack ||
        // The CLIP itself, not only its id: the shell resolves a clip out of the
        // clip page whose `project_revision` matches the project it holds, so a
        // revision that lands before the clip page does leaves this panel
        // reloading with `clip == null` — the visual fields are refreshed and the
        // audio ones are skipped, because only a resolved media clip shows them.
        // When the page catches up the rows are DRAWN again (from `clip`) but no
        // revision changed, so nothing re-read them. Measured on the
        // `video-clip-audio` journey: after an undo the "Reduce noise" field held
        // the pre-undo 12 dB while the project said 0.
        oldWidget.clip?.clipId != widget.clip?.clipId ||
        oldWidget.clip?.contentKind != widget.clip?.contentKind) {
      _loadSettings();
      unawaited(_loadTransitionPresets());
    }
  }

  @override
  void dispose() {
    _loadGeneration++;
    for (final field in _fields.values) {
      field.dispose();
    }
    for (final field in _audioFields.values) {
      field.dispose();
    }
    super.dispose();
  }

  Widget _presetRow({
    required String keyPrefix,
    required List<(String, String)> presets,
    required void Function(String preset) onPick,
  }) => Wrap(
    spacing: OrSpacing.x1,
    runSpacing: OrSpacing.x1,
    children: [
      for (final (id, label) in presets)
        ActionChip(
          key: ValueKey('$keyPrefix-$id'),
          label: Text(
            label,
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
          visualDensity: VisualDensity.compact,
          materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
          backgroundColor: OrColors.backgroundRaised,
          side: const BorderSide(color: OrColors.border),
          onPressed: () => onPick(id),
        ),
    ],
  );

  /// The transitions a person saved, and the two buttons that make one.
  ///
  /// The saved names come first because they are the ones somebody chose for
  /// this project; the built-in kinds above stay, because a store nobody has
  /// written to yet must still leave the section usable.
  Widget _savedTransitionRow() => Column(
    key: const ValueKey('transition-saved-section'),
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (_savedTransitions.isNotEmpty) ...[
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            for (final preset in _savedTransitions)
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  ActionChip(
                    key: ValueKey('transition-saved-${preset.slug}'),
                    // The edge is on the chip, not only in the tooltip: two
                    // presets can be the same join saved for each side of a
                    // clip, and applying one to the wrong edge is the whole
                    // defect this label exists to prevent.
                    label: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          preset.name,
                          style: const TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                        const SizedBox(width: 4),
                        Text(
                          preset.side == ProjectTransitionSide.outgoing
                              ? 'out'
                              : 'in',
                          key: ValueKey('transition-saved-side-${preset.slug}'),
                          style: const TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                      ],
                    ),
                    // A credited cut says so where a person picks it. A
                    // licence nobody sees before the pick is a licence nobody
                    // honours, and a colour alone is not a signal people read.
                    avatar: preset.needsCredit
                        ? const Icon(
                            Icons.copyright_outlined,
                            size: 12,
                            color: OrColors.warning,
                          )
                        : null,
                    tooltip: preset.needsCredit
                        ? '${preset.summary}\nCredit: ${preset.attribution}'
                        : preset.summary,
                    visualDensity: VisualDensity.compact,
                    materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    backgroundColor: OrColors.backgroundRaised,
                    side: const BorderSide(color: OrColors.border),
                    onPressed: () => _applySavedTransition(preset),
                  ),
                  Tooltip(
                    // Named, because a bare cross beside a name is one tap from
                    // losing a cut somebody tuned.
                    message: 'Forget this saved transition',
                    child: InkResponse(
                      key: ValueKey('transition-forget-saved-${preset.slug}'),
                      onTap: _saving
                          ? null
                          : () => _forgetSavedTransition(preset),
                      radius: 12,
                      child: const Icon(
                        Icons.delete_outline,
                        size: 14,
                        color: OrColors.textMuted,
                      ),
                    ),
                  ),
                  Tooltip(
                    // Named for the same reason the bin beside it is: an eye and
                    // an eye with a slash are the only difference a screen reader
                    // would otherwise hear, which is nothing.
                    message: _previewingTransitionSlug == preset.slug
                        ? 'Stop previewing this transition'
                        : 'Preview this transition',
                    child: InkResponse(
                      key: ValueKey('transition-preview-saved-${preset.slug}'),
                      onTap: () => setState(
                        () => _previewingTransitionSlug =
                            _previewingTransitionSlug == preset.slug
                            ? null
                            : preset.slug,
                      ),
                      radius: 12,
                      child: Icon(
                        _previewingTransitionSlug == preset.slug
                            ? Icons.visibility_off
                            : Icons.visibility,
                        size: 14,
                        color: OrColors.textSecondary,
                      ),
                    ),
                  ),
                ],
              ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        for (final preset in _savedTransitions)
          if (preset.slug == _previewingTransitionSlug) ...[
            // Keyed by the slug, not by the kind: two presets can share a kind
            // and differ only in length and curve, and a reused cache would show
            // the first one's frames under the second one's name.
            TransitionPreview(
              key: ValueKey('transition-saved-preview-${preset.slug}'),
              kind: preset.kind,
              loadFrame: _loadTransitionFrame,
            ),
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: Text(
                preset.summary,
                key: ValueKey(
                  'transition-saved-preview-caption-${preset.slug}',
                ),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
            const SizedBox(height: OrSpacing.x1),
          ],
      ],
      if (widget.session is ProjectTransitionHandle)
        Wrap(
          spacing: OrSpacing.x1,
          runSpacing: OrSpacing.x1,
          children: [
            TextButton(
              key: const ValueKey('transition-save-in'),
              onPressed: _saving
                  ? null
                  : () => _saveTransitionPreset(outgoing: false),
              child: const Text('Save in as…'),
            ),
            TextButton(
              key: const ValueKey('transition-save-out'),
              onPressed: _saving
                  ? null
                  : () => _saveTransitionPreset(outgoing: true),
              child: const Text('Save out as…'),
            ),
          ],
        )
      else
        const Text(
          'Saved transition presets are available in the desktop app.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
      if (_transitionPresetError != null)
        Text(
          _transitionPresetError!,
          key: const ValueKey('transition-preset-error'),
          style: TextStyle(color: OrColors.danger, fontSize: OrType.tinySize),
        ),
    ],
  );

  /// The compositing mode, as a wrapped row of chips.
  ///
  /// A dropdown would hide the alternative modes behind a tap, and this is the
  /// one control that changes how every layer above this one looks, so the
  /// choices stay visible. The selected chip carries the clip's current mode.
  Widget _blendPicker() => Wrap(
    spacing: OrSpacing.x1,
    runSpacing: OrSpacing.x1,
    children: [
      for (final mode in ProjectTimelineBlend.values)
        ChoiceChip(
          key: ValueKey('inspector-blend-${mode.wireName}'),
          label: Text(
            mode.label,
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
          selected: _blend == mode,
          showCheckmark: false,
          visualDensity: VisualDensity.compact,
          materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
          backgroundColor: OrColors.backgroundRaised,
          selectedColor: OrColors.surfaceSelected,
          labelStyle: TextStyle(
            color: _blend == mode ? OrColors.text : OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
          side: BorderSide(
            color: _blend == mode ? OrColors.selection : OrColors.border,
          ),
          onSelected: (_) => setState(() => _blend = mode),
        ),
    ],
  );

  /// Presets fill the numeric fields; the apply step stays explicit so a
  /// preset is reviewable before it becomes a command. A second "apply preset"
  /// command path would hide the value that was written.
  void _setFieldText(String name, String value) {
    final field = _fields[name];
    if (field == null) return;
    field.text = value;
  }

  /// Applies a saved look by name.
  ///
  /// A preset is resolved by the bridge's store, so the app cannot invent a look
  /// that is not on disk; then it goes through the same apply path as a typed
  /// value, so what it writes is what the panel would have written.
  Future<void> _applyPreset(String name) async {
    final preset = await rust.listEffectPresets().then(
      (presets) => presets.where((preset) => preset.name == name).firstOrNull,
    );
    if (preset == null) {
      setState(() => _error = 'That saved look is no longer there.');
      return;
    }
    // The same field mapping a catalogue pick uses, so a look and a pick cannot
    // disagree about which field an effect owns.
    for (final entry in preset.effects) {
      _fillFieldFromValue(
        entry.id,
        amountMilli: entry.amountMilli,
        radiusMilli: entry.radiusMilli,
        levels: entry.levels,
      );
      final effect = _effectForCatalogId(entry.id);
      if (effect != null) _modifiedEffects.add(effect);
    }
    if (preset.blend.isNotEmpty) {
      _blend = ProjectTimelineBlend.values.firstWhere(
        (mode) => mode.wireName == preset.blend,
        orElse: () => ProjectTimelineBlend.normal,
      );
    }
    // The stack must be stated, not only flagged: `updateEffectStack` says the
    // caller is giving the arrangement, and the bridge rebuilds from the list it
    // carries. Flagging without filling it empties the stack.
    _effectStack = [
      for (final entry in preset.effects)
        if (_effectForCatalogId(entry.id) case final effect?) effect.index + 1,
    ];
    var bypassed = 0;
    for (var index = 0; index < preset.effects.length; index += 1) {
      if (preset.effects[index].bypassed && index < 32) {
        bypassed |= 1 << index;
      }
    }
    _bypassedEffects = bypassed;
    _updateEffectStack = true;
    _updateEffectBypass = true;
    setState(() {});
    await _applyVisual();
  }

  /// Applies one catalogue entry to the clip with the value the catalogue
  /// carries.
  ///
  /// This is the whole point of the browser: a person picks what a thing does,
  /// and the amount it applies is the catalogue's own default rather than a
  /// number the UI invented. A transition entry writes the entering transition
  /// and a duration with it, because a kind without a duration is refused.
  Future<void> _applyCatalogEntry(String id) async {
    final entry = _catalogEntry(id);
    if (entry == null) return;
    if (entry.target == 'transition') {
      // Null rather than "no transition": applying a DIFFERENT kind because the pick
      // could not be resolved writes a join nobody chose and answers success. The
      // catalogue id is the engine's wire name plus `_transition`, and the table that
      // spells those names now lives in `effect_kind_naming.dart` with the effect
      // list, so a kind the engine can send cannot go missing here unnoticed.
      final kind = transitionForCatalogId(id);
      if (kind == null) {
        setState(
          () => _error =
              'The library names a transition this build does not carry ("$id"), '
              'so nothing was changed.',
        );
        return;
      }
      _setFieldText('transition_in_kind', '${kind.code}');
      _setFieldText('transition_in_duration', '0.5');
      setState(() => _updateTransitionIn = true);
      await _applyVisual();
      return;
    }
    if (!_fillFieldFromValue(
      id,
      amountMilli: entry.amountMilli,
      radiusMilli: entry.radiusMilli,
      levels: entry.levels,
      named: {
        for (final parameter in entry.parameters)
          if (parameter.value case final value) parameter.name: value.toInt(),
      },
    )) {
      return;
    }
    final effect = _effectForCatalogId(id);
    if (effect != null) _modifiedEffects.add(effect);
    setState(() {});
    await _applyVisual();
  }

  /// Writes one effect's value into the field that owns it.
  ///
  /// One mapper, called by a catalogue pick and by a saved look, because the two
  /// apply paths differing by one field is exactly the defect that would make a
  /// preset write something a person did not save.
  bool _fillFieldFromValue(
    String id, {
    required int? amountMilli,
    required int? radiusMilli,
    required int? levels,
    Map<String, int> named = const {},
  }) {
    final fields = effectFieldText(
      id,
      amountMilli: amountMilli,
      radiusMilli: radiusMilli,
      levels: levels,
      named: named,
    );
    if (fields.isEmpty) return false;
    fields.forEach(_setFieldText);
    return true;
  }

  rust.EffectCatalogEntryView? _catalogEntry(String id) {
    for (final entry in _catalog) {
      if (entry.id == id) return entry;
    }
    return null;
  }

  /// Which kind a catalogue id names, through the one table that spells the list.
  ///
  /// This used to be a second copy of the engine's kind list, and it stopped at
  /// `clarity`: a Pixelate picked from the effect library filled the block-size
  /// field and marked nothing, and since `modifiedEffects` is what tells the
  /// bridge the caller named the effect, Apply wrote nothing while answering
  /// success. The table lives in `production/effect_kind_naming.dart` now, where
  /// a lane reads the engine's own `wire_name` and fails when the two disagree.
  ProjectTimelineEffectKind? _effectForCatalogId(String id) =>
      effectKindForCatalogId(id);

  /// Applies whatever the fields currently say, through the same validation and
  /// the same command the Apply button takes.
  ///
  /// A browser pick therefore writes what a typed value writes: the catalogue
  /// only fills the fields, and one path submits them.
  Future<void> _applyVisual() async {
    final settings = _readSettings();
    if (settings == null) {
      setState(
        () => _error = 'Enter values within the supported ranges. Percentages may use decimals.',
      );
      return;
    }
    await _apply(settings);
  }

  void _applyEffectPreset(String preset) {
    switch (preset) {
      case 'none':
        _setFieldText('brightness', '0');
        _setFieldText('contrast', '0');
        _setFieldText('saturation', '0');
        _setFieldText('blur', '0');
      case 'bright':
        _setFieldText('brightness', '10');
      case 'punch':
        _setFieldText('contrast', '20');
        _setFieldText('saturation', '15');
      case 'muted':
        _setFieldText('saturation', '-30');
      case 'soft':
        _setFieldText('blur', '2');
    }
    setState(() {});
  }

  void _applyTransitionPreset(String preset) {
    final kind = ProjectTimelineTransition.values.firstWhere(
      (transition) => _transitionPresetKey(transition) == preset,
      orElse: () => ProjectTimelineTransition.none,
    );
    // Setting a transition means setting a duration with it: a kind with no
    // duration is refused by validation, so a preset that wrote only the kind
    // would look chosen and change nothing. Both fields must also be marked
    // modified, because the update writes only what the caller asked for and a
    // field that changed without its flag is a value that never leaves the
    // screen.
    _setFieldText('transition_in_kind', '${kind.code}');
    _setFieldText(
      'transition_in_duration',
      kind == ProjectTimelineTransition.none ? '0' : '0.5',
    );
    setState(() {
      _updateTransitionIn = true;
    });
  }

  /// Writes a named placement into the transform fields and marks them set.
  ///
  /// Every number goes through the SAME fields the transform rows edit, so a
  /// preset and a typed value cannot disagree about what X means — and the four
  /// fields are marked modified, because an update writes only what the caller
  /// asked for and a field that changed without its flag never leaves the
  /// screen.
  void _applyLayoutPreset(ClipLayout layout) {
    _setFieldText('x', _percentLabel(layout.xMilliCanvas));
    _setFieldText('y', _percentLabel(layout.yMilliCanvas));
    _setFieldText('scale_x', _percentLabel(layout.scaleXMilli));
    _setFieldText('scale_y', _percentLabel(layout.scaleYMilli));
    setState(() {});
  }

  /// Whether this clip's own media can carry audio worth editing: only a media
  /// clip on a visual track, never text or captions.
  bool get _showsClipAudio =>
      !widget.isAudioTrack &&
      widget.clip?.contentKind == ProjectTimelineClipContentKind.media;

  Future<void> _loadSettings() async {
    final generation = ++_loadGeneration;
    final project = widget.project;
    final gateway = widget.gateway;
    final session = widget.session;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    if (!widget.isProjectWorkspace ||
        (!widget.isVisualTrack && !widget.isAudioTrack) ||
        project == null ||
        gateway == null ||
        session == null ||
        trackId == null ||
        clipId == null) {
      setState(() {
        _loading = false;
        _error = null;
      });
      return;
    }
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      if (widget.isAudioTrack) {
        final settings = await gateway.getTimelineClipAudioSettings(
          session,
          project,
          trackId: trackId,
          clipId: clipId,
        );
        if (!mounted || generation != _loadGeneration) return;
        _writeAudioSettings(settings);
      } else {
        final settings = await gateway.getTimelineClipVisualSettings(
          session,
          project,
          trackId: trackId,
          clipId: clipId,
        );
        if (!mounted || generation != _loadGeneration) return;
        _writeSettings(settings);
        // A video clip carries audio settings beside its visual ones, so the
        // same panel edits both without a second surface.
        if (_showsClipAudio) {
          final audio = await gateway.getTimelineClipAudioSettings(
            session,
            project,
            trackId: trackId,
            clipId: clipId,
          );
          if (!mounted || generation != _loadGeneration) return;
          _writeAudioSettings(audio);
        }
      }
    } on ProjectGatewayException catch (error) {
      if (!mounted || generation != _loadGeneration) return;
      setState(() => _error = projectErrorMessage(error));
    } catch (_) {
      if (!mounted || generation != _loadGeneration) return;
      setState(() => _error = 'Video settings could not be loaded.');
    } finally {
      if (mounted && generation == _loadGeneration) {
        setState(() => _loading = false);
      }
    }
  }

  void _writeSettings(ProjectTimelineVisualSettings settings) {
    _fields['x']!.text = _percentLabel(settings.xMilliCanvas);
    _fields['y']!.text = _percentLabel(settings.yMilliCanvas);
    _fields['scale_x']!.text = _percentLabel(settings.scaleXMilli);
    _fields['scale_y']!.text = _percentLabel(settings.scaleYMilli);
    _fields['rotation']!.text = _degreesLabel(settings.rotationMilliDegrees);
    _fields['anchor_x']!.text = _basisPercentLabel(settings.anchorXBasisPoints);
    _fields['anchor_y']!.text = _basisPercentLabel(settings.anchorYBasisPoints);
    _fields['crop_left']!.text = _basisPercentLabel(
      settings.cropLeftBasisPoints,
    );
    _fields['crop_top']!.text = _basisPercentLabel(settings.cropTopBasisPoints);
    _fields['crop_right']!.text = _basisPercentLabel(
      settings.cropRightBasisPoints,
    );
    _fields['crop_bottom']!.text = _basisPercentLabel(
      settings.cropBottomBasisPoints,
    );
    _fields['opacity']!.text = _basisPercentLabel(settings.opacityBasisPoints);
    _fields['brightness']!.text = _percentLabel(settings.brightnessAmountMilli);
    _fields['contrast']!.text = _percentLabel(settings.contrastAmountMilli);
    _fields['saturation']!.text = _percentLabel(settings.saturationAmountMilli);
    _fields['blur']!.text = _pixelsLabel(settings.gaussianBlurRadiusMilli);
    _fields['exposure']!.text = (settings.exposureStopsMilli / 1000)
        .toStringAsFixed(2);
    _fields['temperature']!.text = _percentLabel(
      settings.temperatureAmountMilli,
    );
    _fields['tint']!.text = _percentLabel(settings.tintAmountMilli);
    _fields['vibrance']!.text = _percentLabel(settings.vibranceAmountMilli);
    _fields['vignette']!.text = _percentLabel(settings.vignetteAmountMilli);
    _fields['sharpen_amount']!.text = _percentLabel(
      settings.sharpenAmountMilli,
    );
    _fields['sharpen_radius']!.text = _pixelsLabel(settings.sharpenRadiusMilli);
    _fields['posterize_levels']!.text = '${settings.posterizeLevels}';
    _fields['hue_rotate']!.text = _degreesLabel(settings.hueRotateDegreesMilli);
    _fields['motion_blur_distance']!.text = _plainNumber(
      settings.motionBlurDistanceMilli / 1000,
    );
    _fields['motion_blur_angle']!.text = _degreesLabel(
      settings.motionBlurAngleMilliDegrees,
    );
    _fields['spin_blur_sweep']!.text = _degreesLabel(
      settings.spinBlurSweepMilliDegrees,
    );
    _fields['zoom_blur_amount']!.text = _basisPercentLabel(
      settings.zoomBlurAmountBasisPoints,
    );
    _fields['glow_radius']!.text = _pixelsLabel(settings.glowRadiusMilli);
    _fields['glow_amount']!.text = _basisPercentLabel(
      settings.glowAmountBasisPoints,
    );
    _fields['grain_amount']!.text = _basisPercentLabel(
      settings.grainAmountBasisPoints,
    );
    _fields['grain_size']!.text = '${settings.grainSizeHundredths}';
    _fields['shadow_lift']!.text = _basisPercentLabel(
      settings.shadowLiftBasisPoints,
    );
    _fields['highlight_recover']!.text = _basisPercentLabel(
      settings.highlightRecoverBasisPoints,
    );
    _fields['clarity_amount']!.text = _basisPercentLabel(
      settings.clarityAmountBasisPoints,
    );
    _fields['clarity_radius']!.text = _plainNumber(
      settings.clarityRadiusMilli / 1000,
    );
    _fields['pixelate_size']!.text = _plainNumber(
      settings.pixelateSizeMilli / 1000,
    );
    _fields['glitch_distance']!.text = _plainNumber(
      settings.glitchDistanceMilli / 1000,
    );
    _fields['glitch_band']!.text = _plainNumber(settings.glitchBandMilli / 10);
    _fields['edge_detect_amount']!.text = _basisPercentLabel(
      settings.edgeDetectAmountBasisPoints,
    );
    _fields['sketch_amount']!.text = _basisPercentLabel(
      settings.sketchAmountBasisPoints,
    );
    _fields['vhs_chroma']!.text = _plainNumber(
      settings.vhsChromaShiftMilli / 1000,
    );
    _fields['vhs_scanlines']!.text = _basisPercentLabel(
      settings.vhsScanlineBasisPoints,
    );
    final mask = settings.mask;
    if (mask != null) {
      _fields['mask_centre_x']!.text = _basisPercentLabel(
        mask.centreXBasisPoints,
      );
      _fields['mask_centre_y']!.text = _basisPercentLabel(
        mask.centreYBasisPoints,
      );
      _fields['mask_width']!.text = _basisPercentLabel(mask.widthBasisPoints);
      _fields['mask_height']!.text = _basisPercentLabel(mask.heightBasisPoints);
      _fields['mask_rotation']!.text = _degreesLabel(mask.rotationMilliDegrees);
      _fields['mask_feather']!.text = _basisPercentLabel(
        mask.featherBasisPoints,
      );
    }
    _transitionInEasing = settings.transitionInEasing;
    _transitionOutEasing = settings.transitionOutEasing;
    _fields['transition_in_kind']!.text = '${settings.transitionIn.index}';
    _fields['transition_in_duration']!.text =
        settings.transitionInDuration == null
        ? '0'
        : _secondsLabel(settings.transitionInDuration!);
    _fields['transition_out_kind']!.text = '${settings.transitionOut.index}';
    _fields['transition_out_duration']!.text =
        settings.transitionOutDuration == null
        ? '0'
        : _secondsLabel(settings.transitionOutDuration!);
    _modifiedEffects.clear();
    unawaited(_loadCatalog());
    _bypassedEffects = settings.bypassedEffects;
    _effectStack = settings.effectStack;
    _updateEffectBypass = false;
    _updateEffectStack = false;
    _updateTransitionIn = false;
    _updateTransitionOut = false;
    _blend = settings.blend;
    _mask = settings.mask;
    _cornerPin = settings.cornerPin;
    if (_cornerPin != null) _writeCornerPinFields(_cornerPin!);
    _chromaKey = settings.chromaKey;
    _backgroundRemoval = settings.backgroundRemoval;
    _adjustment = settings.adjustment;
    _updateAdjustment = false;
    _lutName = settings.lutName;
    _shaderName = settings.shaderName;
    _shaderPercent = settings.shaderAmountBasisPoints / 100;
    _shaderParametersMilli = settings.shaderParametersMilli;
    _updateShader = false;
    _lutPercent = settings.lutAmountBasisPoints / 100;
    _updateLut = false;
    _curveMaster = settings.curveMaster;
    _curveRed = settings.curveRed;
    _curveGreen = settings.curveGreen;
    _curveBlue = settings.curveBlue;
    _updateCurves = false;
    _wheelAxes['shadows'] = Offset(
      settings.wheelShadowsBlueAmber / 10000,
      settings.wheelShadowsGreenMagenta / 10000,
    );
    _wheelAxes['midtones'] = Offset(
      settings.wheelMidtonesBlueAmber / 10000,
      settings.wheelMidtonesGreenMagenta / 10000,
    );
    _wheelAxes['highlights'] = Offset(
      settings.wheelHighlightsBlueAmber / 10000,
      settings.wheelHighlightsGreenMagenta / 10000,
    );
    _wheelLuma['shadows'] = settings.wheelShadowsLumaCodes.toDouble();
    _wheelLuma['midtones'] = settings.wheelMidtonesLumaCodes.toDouble();
    _wheelLuma['highlights'] = settings.wheelHighlightsLumaCodes.toDouble();
    _updateWheels = false;
    final key = settings.chromaKey;
    if (key != null) {
      _fields['key_similarity']!.text = _basisPercentLabel(
        key.similarityBasisPoints,
      );
      _fields['key_smoothness']!.text = _basisPercentLabel(
        key.smoothnessBasisPoints,
      );
      _fields['key_spill']!.text = _basisPercentLabel(key.spillBasisPoints);
    }
  }

  void _writeAudioSettings(ProjectTimelineAudioSettings settings) {
    _eq = settings.eq;
    _compressor = settings.compressor;
    _echo = settings.echo;
    _voiceEnhance = settings.voiceEnhance;
    _reverb = settings.reverb;
    _chorus = settings.chorus;
    _pitch = settings.pitch;
    _gainCurve = parseAutomationPoints(settings.gainCurve);
    _panCurve = parseAutomationPoints(settings.panCurve);
    _audioFields['gain_db']!.text = (settings.gainMilliDecibels / 1000)
        .toStringAsFixed(3);
    _audioFields['pan_percent']!.text = (settings.panBasisPoints / 100)
        .toStringAsFixed(2);
    _audioFields['fade_in']!.text = _secondsLabel(settings.fadeIn);
    _audioFields['fade_out']!.text = _secondsLabel(settings.fadeOut);
    _audioFields['noise_reduction_db']!.text = settings.noiseReductionDecibels
        .toString();
  }

  ProjectTimelineVisualSettings? _readSettings() {
    final x = _percentToMilli(_fields['x']!.text);
    final y = _percentToMilli(_fields['y']!.text);
    final scaleX = _percentToMilli(
      _fields['scale_x']!.text,
      minimum: 1,
      maximum: 100000,
    );
    final scaleY = _percentToMilli(
      _fields['scale_y']!.text,
      minimum: 1,
      maximum: 100000,
    );
    final rotation = _degreesToMilliDegrees(_fields['rotation']!.text);
    final anchorX = _basisPercentToBasisPoints(_fields['anchor_x']!.text);
    final anchorY = _basisPercentToBasisPoints(_fields['anchor_y']!.text);
    final cropLeft = _basisPercentToBasisPoints(_fields['crop_left']!.text);
    final cropTop = _basisPercentToBasisPoints(_fields['crop_top']!.text);
    final cropRight = _basisPercentToBasisPoints(_fields['crop_right']!.text);
    final cropBottom = _basisPercentToBasisPoints(_fields['crop_bottom']!.text);
    final opacity = _basisPercentToBasisPoints(_fields['opacity']!.text);
    final brightness = _percentToMilli(
      _fields['brightness']!.text,
      minimum: -1000,
      maximum: 1000,
    );
    final contrast = _percentToMilli(
      _fields['contrast']!.text,
      minimum: 0,
      maximum: 4000,
    );
    final saturation = _percentToMilli(
      _fields['saturation']!.text,
      minimum: 0,
      maximum: 4000,
    );
    final blur = _pixelsToMilliPixels(_fields['blur']!.text);
    final exposure = _decimalToMilli(_fields['exposure']!.text, 4000);
    final temperature = _percentToMilli(
      _fields['temperature']!.text,
      minimum: -1000,
      maximum: 1000,
    );
    final tint = _percentToMilli(
      _fields['tint']!.text,
      minimum: -1000,
      maximum: 1000,
    );
    final vibrance = _percentToMilli(
      _fields['vibrance']!.text,
      minimum: -1000,
      maximum: 1000,
    );
    final vignette = _percentToMilli(
      _fields['vignette']!.text,
      minimum: 0,
      maximum: 4000,
    );
    final sharpenAmount = _percentToMilli(
      _fields['sharpen_amount']!.text,
      minimum: 0,
      maximum: 4000,
    );
    final sharpenRadius = _pixelsToMilliPixels(_fields['sharpen_radius']!.text);
    final posterizeLevels = int.tryParse(_fields['posterize_levels']!.text);
    final hueRotate = _degreesToMilliDegrees(_fields['hue_rotate']!.text);
    // A streak's distance is bounded by the engine's own maximum, not the blur
    // radius's: 64 px is the longest steak the model accepts, so a value past it
    // is refused here rather than by the command.
    final motionBlurDistance = _boundedPixelsToMilli(
      _fields['motion_blur_distance']!.text,
      64,
    );
    final motionBlurAngle =
        _degreesToMilliDegrees(_fields['motion_blur_angle']!.text) ?? 0;
    final spinBlurSweep =
        _degreesToMilliDegrees(_fields['spin_blur_sweep']!.text) ?? 0;
    // The field is a percentage of the model's own bound, which is the unit the
    // catalogue uses for every other "amount" here.
    final glowRadius = _boundedPixelsToMilli(_fields['glow_radius']!.text, 64);
    final glowAmount =
        _basisPercentToBasisPoints(_fields['glow_amount']!.text) ?? 0;
    final grainAmount =
        _basisPercentToBasisPoints(_fields['grain_amount']!.text) ?? 0;
    final grainSize = int.tryParse(_fields['grain_size']!.text.trim());
    final shadowLift =
        _basisPercentToBasisPoints(_fields['shadow_lift']!.text) ?? 0;
    final highlightRecover =
        _basisPercentToBasisPoints(_fields['highlight_recover']!.text) ?? 0;
    final clarityAmount =
        _basisPercentToBasisPoints(_fields['clarity_amount']!.text) ?? 0;
    final clarityRadius =
        ((double.tryParse(_fields['clarity_radius']!.text.trim()) ?? 24) * 1000)
            .round()
            .clamp(1000, 64000);
    final pixelateSize =
        ((double.tryParse(_fields['pixelate_size']!.text.trim()) ?? 8) * 1000)
            .round()
            .clamp(1000, 200000);
    final glitchDistance =
        ((double.tryParse(_fields['glitch_distance']!.text.trim()) ?? 0) * 1000)
            .round()
            .clamp(0, 200000);
    final glitchBand =
        ((double.tryParse(_fields['glitch_band']!.text.trim()) ?? 6) * 10)
            .round()
            .clamp(10, 1000);
    final edgeDetectAmount =
        _basisPercentToBasisPoints(_fields['edge_detect_amount']!.text) ?? 0;
    final sketchAmount =
        _basisPercentToBasisPoints(_fields['sketch_amount']!.text) ?? 0;
    final vhsChroma =
        ((double.tryParse(_fields['vhs_chroma']!.text.trim()) ?? 0) * 1000)
            .round()
            .clamp(0, 100000);
    final vhsScanlines =
        _basisPercentToBasisPoints(_fields['vhs_scanlines']!.text) ?? 0;
    final zoomBlurAmount = _basisPercentToBasisPoints(
      _fields['zoom_blur_amount']!.text,
    )?.clamp(0, _maxZoomBlurBasisPoints);
    final transitionInKind = int.tryParse(_fields['transition_in_kind']!.text);
    final transitionOutKind = int.tryParse(
      _fields['transition_out_kind']!.text,
    );
    final transitionInDuration = parseSecondsOrRational(
      _fields['transition_in_duration']!.text,
    );
    final transitionOutDuration = parseSecondsOrRational(
      _fields['transition_out_duration']!.text,
    );
    if (x == null ||
        y == null ||
        scaleX == null ||
        scaleY == null ||
        rotation == null ||
        anchorX == null ||
        anchorY == null ||
        cropLeft == null ||
        cropTop == null ||
        cropRight == null ||
        cropBottom == null ||
        opacity == null ||
        brightness == null ||
        contrast == null ||
        saturation == null ||
        blur == null ||
        exposure == null ||
        temperature == null ||
        tint == null ||
        vibrance == null ||
        vignette == null ||
        sharpenAmount == null ||
        sharpenRadius == null ||
        hueRotate == null ||
        posterizeLevels == null ||
        posterizeLevels < 2 ||
        posterizeLevels > 64 ||
        transitionInKind == null ||
        transitionInKind < 0 ||
        transitionInKind >= ProjectTimelineTransition.values.length ||
        transitionOutKind == null ||
        transitionOutKind < 0 ||
        transitionOutKind >= ProjectTimelineTransition.values.length ||
        transitionInDuration == null ||
        transitionOutDuration == null ||
        cropLeft + cropRight >= 10000 ||
        cropTop + cropBottom >= 10000 ||
        (transitionInKind != 0 && !transitionInDuration.isPositive) ||
        (transitionOutKind != 0 && !transitionOutDuration.isPositive)) {
      return null;
    }
    final mask = _readMask();
    if (_mask != null && mask == null) return null;
    final cornerPin = _readCornerPin();
    if (_cornerPin != null && cornerPin == null) return null;
    final chromaKey = _readChromaKey();
    if (_chromaKey != null && chromaKey == null) return null;
    final audio = _showsClipAudio ? _readAudioSettings() : null;
    if (_showsClipAudio && audio == null) return null;
    return ProjectTimelineVisualSettings(
      xMilliCanvas: x,
      yMilliCanvas: y,
      scaleXMilli: scaleX,
      scaleYMilli: scaleY,
      rotationMilliDegrees: rotation,
      anchorXBasisPoints: anchorX,
      anchorYBasisPoints: anchorY,
      cropLeftBasisPoints: cropLeft,
      cropTopBasisPoints: cropTop,
      cropRightBasisPoints: cropRight,
      cropBottomBasisPoints: cropBottom,
      opacityBasisPoints: opacity,
      blend: _blend,
      mask: mask,
      cornerPin: cornerPin,
      chromaKey: chromaKey,
      backgroundRemoval: _backgroundRemoval,
      // The panel shows all three, so it writes all three: a mode, a mask and a
      // key are what a person sees in these controls, and a panel that showed
      // one and did not write it would be lying. The viewer gesture leaves them
      // false because it never displayed them.
      updateBlend: true,
      updateMask: true,
      updateCornerPin: true,
      updateChromaKey: true,
      updateBackgroundRemoval: true,
      adjustment: _adjustment,
      updateAdjustment: _updateAdjustment,
      curveMaster: _curveMaster,
      curveRed: _curveRed,
      curveGreen: _curveGreen,
      curveBlue: _curveBlue,
      updateCurves: _updateCurves,
      wheelShadowsBlueAmber: _wheelAxis('shadows', 0),
      wheelShadowsGreenMagenta: _wheelAxis('shadows', 1),
      wheelShadowsLumaCodes: _wheelLumaInteger('shadows'),
      wheelMidtonesBlueAmber: _wheelAxis('midtones', 0),
      wheelMidtonesGreenMagenta: _wheelAxis('midtones', 1),
      wheelMidtonesLumaCodes: _wheelLumaInteger('midtones'),
      wheelHighlightsBlueAmber: _wheelAxis('highlights', 0),
      wheelHighlightsGreenMagenta: _wheelAxis('highlights', 1),
      wheelHighlightsLumaCodes: _wheelLumaInteger('highlights'),
      updateWheels: _updateWheels,
      lutName: _lutName,
      lutAmountBasisPoints: (_lutPercent * 100).round(),
      updateLut: _updateLut,
      shaderName: _shaderName,
      shaderAmountBasisPoints: (_shaderPercent * 100).round(),
      shaderParametersMilli: _shaderParametersMilli,
      updateShader: _updateShader,
      brightnessAmountMilli: brightness,
      contrastAmountMilli: contrast,
      saturationAmountMilli: saturation,
      gaussianBlurRadiusMilli: blur,
      exposureStopsMilli: exposure,
      temperatureAmountMilli: temperature,
      tintAmountMilli: tint,
      vibranceAmountMilli: vibrance,
      vignetteAmountMilli: vignette,
      sharpenAmountMilli: sharpenAmount,
      sharpenRadiusMilli: sharpenRadius,
      posterizeLevels: posterizeLevels,
      hueRotateDegreesMilli: hueRotate,
      motionBlurDistanceMilli: motionBlurDistance ?? 0,
      motionBlurAngleMilliDegrees: motionBlurAngle,
      spinBlurSweepMilliDegrees: spinBlurSweep,
      zoomBlurAmountBasisPoints: zoomBlurAmount ?? 0,
      glowRadiusMilli: glowRadius ?? 0,
      glowAmountBasisPoints: glowAmount,
      grainAmountBasisPoints: grainAmount,
      grainSizeHundredths: (grainSize ?? 2).clamp(1, 16),
      shadowLiftBasisPoints: shadowLift,
      highlightRecoverBasisPoints: highlightRecover,
      clarityAmountBasisPoints: clarityAmount,
      clarityRadiusMilli: clarityRadius,
      pixelateSizeMilli: pixelateSize,
      glitchDistanceMilli: glitchDistance,
      glitchBandMilli: glitchBand,
      edgeDetectAmountBasisPoints: edgeDetectAmount,
      sketchAmountBasisPoints: sketchAmount,
      vhsChromaShiftMilli: vhsChroma,
      vhsScanlineBasisPoints: vhsScanlines,
      transitionIn: ProjectTimelineTransition.values[transitionInKind],
      transitionInDuration: transitionInDuration,
      transitionInEasing: _transitionInEasing,
      transitionOut: ProjectTimelineTransition.values[transitionOutKind],
      transitionOutDuration: transitionOutDuration,
      transitionOutEasing: _transitionOutEasing,
      modifiedEffects: Set.unmodifiable(_modifiedEffects),
      bypassedEffects: _bypassedEffects,
      updateEffectBypass: _updateEffectBypass,
      effectStack: List.unmodifiable(_effectStack),
      updateEffectStack: _updateEffectStack,
      updateTransitionIn: _updateTransitionIn,
      updateTransitionOut: _updateTransitionOut,
      audio: audio,
    );
  }

  /// The mask the fields describe, or null when none is set.
  ///
  /// Every field is required once a mask exists: a half-parsed mask would write
  /// a shape the person did not ask for, so an unreadable number refuses the
  /// whole apply rather than silently defaulting.
  ProjectTimelineMask? _readMask() {
    final current = _mask;
    if (current == null) return null;
    final centreX = _basisPercentToBasisPoints(_fields['mask_centre_x']!.text);
    final centreY = _basisPercentToBasisPoints(_fields['mask_centre_y']!.text);
    final width = _basisPercentToBasisPoints(_fields['mask_width']!.text);
    final height = _basisPercentToBasisPoints(_fields['mask_height']!.text);
    final rotation = _degreesToMilliDegrees(_fields['mask_rotation']!.text);
    final feather = _basisPercentToBasisPoints(_fields['mask_feather']!.text);
    if (centreX == null ||
        centreY == null ||
        width == null ||
        height == null ||
        rotation == null ||
        feather == null ||
        width < 1 ||
        height < 1) {
      return null;
    }
    return current.copyWith(
      centreXBasisPoints: centreX,
      centreYBasisPoints: centreY,
      widthBasisPoints: width,
      heightBasisPoints: height,
      rotationMilliDegrees: rotation,
      featherBasisPoints: feather,
    );
  }

  /// The pin the fields describe, or null when the corners are the frame.
  ///
  /// Every one of the eight numbers is required once a pin exists, for the
  /// reason the mask's are: a half-parsed pin would put a corner where the
  /// person did not ask. A pin that lands exactly on the frame is returned as
  /// null, which is the same thing the engine stores and the same thing the
  /// "no pin" chip means.
  ProjectTimelineCornerPin? _readCornerPin() {
    final current = _cornerPin;
    if (current == null) return null;
    final values = <int>[];
    for (final key in _cornerPinFieldKeys) {
      final value = _signedBasisPercentToBasisPoints(_fields[key]!.text);
      if (value == null) return null;
      values.add(value);
    }
    final pin = ProjectTimelineCornerPin(
      topLeft: ProjectCorner(xBasisPoints: values[0], yBasisPoints: values[1]),
      topRight: ProjectCorner(xBasisPoints: values[2], yBasisPoints: values[3]),
      bottomRight: ProjectCorner(
        xBasisPoints: values[4],
        yBasisPoints: values[5],
      ),
      bottomLeft: ProjectCorner(
        xBasisPoints: values[6],
        yBasisPoints: values[7],
      ),
    );
    return pin.isIdentity ? null : pin;
  }

  /// Fills the eight corner fields from `pin`.
  void _writeCornerPinFields(ProjectTimelineCornerPin pin) {
    final corners = pin.corners;
    for (var index = 0; index < corners.length; index++) {
      final corner = corners[index];
      _fields[_cornerPinFieldKeys[index * 2]]!.text = _basisPercentLabel(
        corner.xBasisPoints,
      );
      _fields[_cornerPinFieldKeys[index * 2 + 1]]!.text = _basisPercentLabel(
        corner.yBasisPoints,
      );
    }
  }

  /// Turns the pin on, starting from the frame as shot, or off again.
  void _setCornerPin(ProjectTimelineCornerPin? pin) {
    setState(() {
      _cornerPin = pin;
      if (pin != null) _writeCornerPinFields(pin);
    });
  }

  /// Sets the key colour from a swatch.
  void setKeyColour(int red, int green, int blue) {
    setState(() {
      _chromaKey = (_chromaKey ?? const ProjectTimelineChromaKey()).copyWith(
        red: red,
        green: green,
        blue: blue,
      );
    });
  }

  /// The key's matte numbers, or null when they cannot be read.
  ProjectTimelineChromaKey? _readChromaKey() {
    final current = _chromaKey;
    if (current == null) return null;
    final similarity = _basisPercentToBasisPoints(
      _fields['key_similarity']!.text,
    );
    final smoothness = _basisPercentToBasisPoints(
      _fields['key_smoothness']!.text,
    );
    final spill = _basisPercentToBasisPoints(_fields['key_spill']!.text);
    if (similarity == null || smoothness == null || spill == null) return null;
    return current.copyWith(
      similarityBasisPoints: similarity,
      smoothnessBasisPoints: smoothness,
      spillBasisPoints: spill,
    );
  }

  Future<void> _detectBeats() async {
    final clip = widget.clip;
    final project = widget.project;
    final detect = widget.onDetectBeats;
    final mediaId = clip?.mediaId;
    if (clip == null || project == null || detect == null || mediaId == null) {
      return;
    }
    setState(() => _beatBusy = true);
    try {
      final updated = await detect(
        project,
        mediaId,
        clip.timelineStart,
        _beatDetector,
        true,
      );
      if (!mounted) return;
      if (updated != null && mounted) {
        OrSnackBar.show(
          context,
          'Beats detected; markers added to the timeline.',
        );
      }
    } finally {
      if (mounted) setState(() => _beatBusy = false);
    }
  }

  Widget _backgroundRemovalChip(String? modelId, String label) {
    final selected = _backgroundRemoval?.modelId == modelId;
    return ChoiceChip(
      key: ValueKey('inspector-background-removal-${modelId ?? 'none'}'),
      label: Text(
        label,
        style: TextStyle(
          color: selected ? OrColors.text : OrColors.textSecondary,
          fontSize: OrType.tinySize,
        ),
      ),
      selected: selected,
      visualDensity: VisualDensity.compact,
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
      backgroundColor: OrColors.backgroundRaised,
      side: const BorderSide(color: OrColors.border),
      onSelected: (_) => setState(() {
        _backgroundRemoval = modelId == null
            ? null
            : ProjectTimelineBackgroundRemoval(
                modelId: modelId,
                edgeShiftBasisPoints:
                    _backgroundRemoval?.edgeShiftBasisPoints ?? 0,
                featherBasisPoints: _backgroundRemoval?.featherBasisPoints ?? 0,
              );
      }),
    );
  }

  /// Turns the key on and offers a green screen, or turns it off.
  Widget _keyChip(ProjectTimelineChromaKey? key, String label) => ActionChip(
    key: const ValueKey('inspector-key-enable'),
    label: Text(
      label,
      style: const TextStyle(
        color: OrColors.textSecondary,
        fontSize: OrType.tinySize,
      ),
    ),
    visualDensity: VisualDensity.compact,
    materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    backgroundColor: OrColors.backgroundRaised,
    side: const BorderSide(color: OrColors.border),
    onPressed: () => setState(() {
      _chromaKey = key ?? const ProjectTimelineChromaKey();
      if (_chromaKey != null) {
        final next = _chromaKey!;
        _fields['key_similarity']!.text = _basisPercentLabel(
          next.similarityBasisPoints,
        );
        _fields['key_smoothness']!.text = _basisPercentLabel(
          next.smoothnessBasisPoints,
        );
        _fields['key_spill']!.text = _basisPercentLabel(next.spillBasisPoints);
      }
    }),
  );

  /// One chip of the mask row. `null` means "no mask".
  Widget _maskChip(ProjectMaskShape? shape, String label) {
    final selected = _mask?.shape == shape;
    return ChoiceChip(
      key: ValueKey('inspector-mask-${shape?.wireName ?? 'none'}'),
      label: Text(
        label,
        style: TextStyle(
          color: selected ? OrColors.text : OrColors.textSecondary,
          fontSize: OrType.tinySize,
        ),
      ),
      selected: selected,
      showCheckmark: false,
      visualDensity: VisualDensity.compact,
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
      backgroundColor: OrColors.backgroundRaised,
      selectedColor: OrColors.surfaceSelected,
      side: BorderSide(color: selected ? OrColors.selection : OrColors.border),
      onSelected: (_) => setState(() {
        if (shape == null) {
          _mask = null;
          return;
        }
        final next = (_mask ?? const ProjectTimelineMask()).copyWith(
          shape: shape,
        );
        _mask = next;
        _writeMaskFields(next);
      }),
    );
  }

  /// Fills the mask fields from `mask`, so picking a shape shows its geometry
  /// instead of leaving the boxes as they were.
  void _writeMaskFields(ProjectTimelineMask mask) {
    _fields['mask_centre_x']!.text = _basisPercentLabel(
      mask.centreXBasisPoints,
    );
    _fields['mask_centre_y']!.text = _basisPercentLabel(
      mask.centreYBasisPoints,
    );
    _fields['mask_width']!.text = _basisPercentLabel(mask.widthBasisPoints);
    _fields['mask_height']!.text = _basisPercentLabel(mask.heightBasisPoints);
    _fields['mask_rotation']!.text = _degreesLabel(mask.rotationMilliDegrees);
    _fields['mask_feather']!.text = _basisPercentLabel(mask.featherBasisPoints);
  }

  Widget _maskInvertRow() => Row(
    children: [
      const Text(
        'Invert',
        style: TextStyle(
          color: OrColors.textSecondary,
          fontSize: OrType.tinySize,
        ),
      ),
      const SizedBox(width: OrSpacing.x1),
      Switch(
        key: const ValueKey('inspector-mask-inverted'),
        value: _mask?.inverted ?? false,
        materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
        onChanged: (value) => setState(() {
          _mask = (_mask ?? const ProjectTimelineMask()).copyWith(
            inverted: value,
          );
        }),
      ),
    ],
  );

  ProjectTimelineAudioSettings? _readAudioSettings() => audioSettingsFromTexts(
    gain: _audioFields['gain_db']!.text,
    pan: _audioFields['pan_percent']!.text,
    fadeIn: _audioFields['fade_in']!.text,
    fadeOut: _audioFields['fade_out']!.text,
    reduction: _audioFields['noise_reduction_db']!.text,
    eq: _eq,
    compressor: _compressor,
    echo: _echo,
    voiceEnhance: _voiceEnhance,
    reverb: _reverb,
    chorus: _chorus,
    pitch: _pitch,
    gainCurve: formatAutomationPoints(_gainCurve),
    panCurve: formatAutomationPoints(_panCurve),
  );

  Future<void> _apply(ProjectTimelineVisualSettings settings) async {
    final project = widget.project;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    final onUpdate = widget.onUpdate;
    if (project == null ||
        trackId == null ||
        clipId == null ||
        onUpdate == null) {
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await onUpdate(project, trackId, clipId, settings);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _applyAudio(ProjectTimelineAudioSettings settings) async {
    final project = widget.project;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    final onUpdate = widget.onUpdateAudio;
    if (project == null ||
        trackId == null ||
        clipId == null ||
        onUpdate == null) {
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await onUpdate(project, trackId, clipId, settings);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _applyPlaybackRate(ProjectRationalRate rate) async {
    final project = widget.project;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    final onUpdate = widget.onUpdatePlaybackRate;
    if (project == null ||
        trackId == null ||
        clipId == null ||
        onUpdate == null) {
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await onUpdate(project, trackId, clipId, rate);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _applyReversed(bool reversed) async {
    final project = widget.project;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    final onSet = widget.onSetReversed;
    final clip = widget.clip;
    if (project == null ||
        trackId == null ||
        clipId == null ||
        onSet == null ||
        clip == null) {
      return;
    }
    if (reversed && clip.hasAudio) {
      // The clip plays silent while reversed, so the toggle says so and asks
      // first. Cancelling returns the switch to its old position without writing
      // anything: no command, no revision, no history entry.
      await confirmReverseTimelineClip(
        context: context,
        clip: clip,
        onReverse: () =>
            _commitReversed(project, trackId, clipId, onSet, reversed),
      );
      return;
    }
    await _commitReversed(project, trackId, clipId, onSet, reversed);
  }

  Future<void> _commitReversed(
    ProjectReadModel project,
    String trackId,
    String clipId,
    Future<ProjectReadModel?> Function(ProjectReadModel, String, String, bool)
    onSet,
    bool reversed,
  ) async {
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await onSet(project, trackId, clipId, reversed);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Widget _reverseRow(bool enabled) {
    final clip = widget.clip;
    if (clip == null || widget.onSetReversed == null) {
      return const SizedBox.shrink();
    }
    return Padding(
      padding: const EdgeInsets.only(top: OrSpacing.x1),
      child: Row(
        children: [
          Expanded(
            child: Text(
              clip.reversed
                  ? 'Play forwards'
                  : clip.hasAudio
                  ? 'Play backwards (silent)'
                  : 'Play backwards',
              style: TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          Switch(
            key: const ValueKey('inspector-clip-reversed'),
            value: clip.reversed,
            onChanged: enabled ? _applyReversed : null,
          ),
        ],
      ),
    );
  }

  Future<void> _applyFrozen(bool frozen) async {
    final project = widget.project;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    final onSet = widget.onSetFrozen;
    if (project == null || trackId == null || clipId == null || onSet == null) {
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await onSet(project, trackId, clipId, frozen);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Widget _freezeRow(bool enabled) {
    final clip = widget.clip;
    if (clip == null || widget.onSetFrozen == null) {
      return const SizedBox.shrink();
    }
    return Padding(
      padding: const EdgeInsets.only(top: OrSpacing.x1),
      child: Row(
        children: [
          Expanded(
            child: Text(
              'Hold this frame',
              style: TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          Switch(
            key: const ValueKey('inspector-clip-frozen'),
            value: clip.frozen,
            onChanged: enabled ? _applyFrozen : null,
          ),
        ],
      ),
    );
  }

  Widget _playbackRateEditor() {
    final clip = widget.clip;
    if (clip == null ||
        clip.contentKind != ProjectTimelineClipContentKind.media ||
        widget.onUpdatePlaybackRate == null) {
      return const SizedBox.shrink();
    }
    const presets = [
      ProjectRationalRate(1, 4),
      ProjectRationalRate(1, 2),
      ProjectRationalRate(3, 4),
      ProjectRationalRate(1, 1),
      ProjectRationalRate(5, 4),
      ProjectRationalRate(3, 2),
      ProjectRationalRate(2, 1),
      ProjectRationalRate(4, 1),
    ];
    final current = clip.playbackRate;
    final currentValue = '${current.numerator}/${current.denominator}';
    final choices =
        presets.any(
          (rate) =>
              rate.numerator == current.numerator &&
              rate.denominator == current.denominator,
        )
        ? presets
        : [current, ...presets];
    final enabled =
        !widget.busy && !_saving && !_loading && !widget.trackLocked;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          'CLIP',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w600,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        Row(
          children: [
            Expanded(
              child: InputDecorator(
                decoration: const InputDecoration(
                  labelText: 'Playback speed',
                  isDense: true,
                  contentPadding: EdgeInsets.symmetric(
                    horizontal: OrSpacing.x2,
                    vertical: OrSpacing.x1,
                  ),
                ),
                child: DropdownButtonHideUnderline(
                  child: DropdownButton<String>(
                    key: const ValueKey('inspector-playback-rate'),
                    value: currentValue,
                    isExpanded: true,
                    items: choices
                        .map(
                          (rate) => DropdownMenuItem<String>(
                            value: '${rate.numerator}/${rate.denominator}',
                            child: Text(
                              _playbackRateLabel(rate),
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                        )
                        .toList(growable: false),
                    onChanged: enabled
                        ? (value) {
                            if (value == null) return;
                            final rate = choices.firstWhere(
                              (candidate) =>
                                  '${candidate.numerator}/${candidate.denominator}' ==
                                  value,
                            );
                            unawaited(_applyPlaybackRate(rate));
                          }
                        : null,
                  ),
                ),
              ),
            ),
            // Beside the speed field rather than on its own row: the inspector
            // has a fixed height and a second row pushed the audio controls
            // below the fold for a clip that only wanted its pace changed.
            TextButton(
              key: const ValueKey('inspector-speed-ramp'),
              onPressed: enabled && !clip.frozen
                  ? () => unawaited(_openSpeedRamp())
                  : null,
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x1),
                minimumSize: Size.zero,
              ),
              child: const Text('Speed ramp…'),
            ),
          ],
        ),
        _reverseRow(enabled),
        _freezeRow(enabled),
        const SizedBox(height: OrSpacing.x3),
      ],
    );
  }

  Future<void> _openSpeedRamp() async {
    final clip = widget.clip;
    final gateway = widget.gateway;
    final session = widget.session;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    if (clip == null ||
        gateway == null ||
        session == null ||
        trackId == null ||
        clipId == null) {
      return;
    }
    final choice = await showSpeedRampDialog(context);
    if (choice == null || !mounted) return;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final outcome = await applySegmentedSpeedRamp(
        gateway: gateway,
        session: session,
        trackId: trackId,
        clipId: clipId,
        clip: clip,
        startRate: choice.start,
        endRate: choice.end,
        segments: choice.segments,
      );
      if (!mounted) return;
      setState(() {
        _saving = false;
        if (!outcome.succeeded) {
          _error = outcome.message.isNotEmpty
              ? outcome.message
              : projectErrorMessage(
                  ProjectGatewayException(outcome.errorCode, outcome.message),
                );
        }
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _error = failureSentence(error);
      });
    }
  }

  String _playbackRateLabel(ProjectRationalRate rate) =>
      switch ('${rate.numerator}/${rate.denominator}') {
        '1/4' => '0.25×',
        '1/2' => '0.5×',
        '3/4' => '0.75×',
        '1/1' => '1×',
        '5/4' => '1.25×',
        '3/2' => '1.5×',
        '2/1' => '2×',
        '4/1' => '4×',
        _ => '${rate.numerator}/${rate.denominator}×',
      };

  /// One curve as the pairs a person types.
  ///
  /// A text field rather than a graph while the curve language is new: the form
  /// is the storage form, so what is shown is exactly what the engine holds and a
  /// script can produce the same string.
  Widget _curveField(String key, String label) {
    final controller = _fields[key]!;
    return TextField(
      key: ValueKey('inspector-visual-$key'),
      controller: controller,
      enabled: !widget.busy && !_saving && !_loading && !widget.trackLocked,
      decoration: InputDecoration(
        labelText: label,
        hintText: '0:0,128:150,255:255',
        isDense: true,
      ),
      onChanged: (value) {
        setState(() {
          switch (key) {
            case 'curve_master':
              _curveMaster = value.trim();
            case 'curve_red':
              _curveRed = value.trim();
            case 'curve_green':
              _curveGreen = value.trim();
            case 'curve_blue':
              _curveBlue = value.trim();
          }
          _updateCurves = true;
        });
      },
    );
  }

  /// One axis of one wheel as the engine's basis points.
  int _wheelAxis(String zone, int axis) {
    final handle = _wheelAxes[zone] ?? Offset.zero;
    final value = axis == 0 ? handle.dx : handle.dy;
    return (value.clamp(-1.0, 1.0) * 10000).round();
  }

  int _wheelLumaInteger(String zone) =>
      (_wheelLuma[zone] ?? 0).round().clamp(-96, 96);

  /// A wheel: a pad whose centre is neutral, plus a brightness slider.
  ///
  /// The pad is a gesture, not a text field, because that is what the control
  /// means — "put the colour here" — and a pair of percentages would be a worse
  /// way to say the same thing. Every handle position is also written under the
  /// pad as a number, so a look can be reproduced exactly rather than by eye.
  /// The wheel pad's side in logical pixels. Constant so a gesture maps to the
  /// same grade at every window size and in every layout.
  static const double _wheelSide = 96;

  Widget _wheel(String zone, String label) {
    final handle = _wheelAxes[zone] ?? Offset.zero;
    final enabled =
        !widget.busy && !_saving && !_loading && !widget.trackLocked;
    final amber = _wheelAxis(zone, 0);
    final magenta = _wheelAxis(zone, 1);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            // A `Spacer` cannot take space from the TEXT beside it — the label
            // keeps its natural width and the row overflows instead — so the
            // label takes the row's remainder. Measured 2026-12-07 at 1440 wide
            // with a 200 % text setting: this header and the four below it
            // overflowed the 304 px inspector by 31 px, which is the width of the
            // word that hung past the panel's edge.
            Flexible(
              child: Text(
                label,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
            const Spacer(),
            Text(
              '${(amber / 100).toStringAsFixed(0)} / '
              '${(magenta / 100).toStringAsFixed(0)}',
              key: ValueKey('inspector-wheel-$zone-value'),
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        LayoutBuilder(
          builder: (context, _) {
            // A fixed side rather than one derived from the panel width: the
            // handle position is what the engine stores, so the distance a
            // pointer travels has to mean the same thing at every window size.
            // A pad that grew with its column would make one gesture write a
            // different grade in the panel and in the narrow layout.
            const side = _wheelSide;
            void place(Offset localPosition) {
              // The pad follows the pointer exactly, so the gesture is a raw
              // pointer rather than a drag the arena has to arbitrate: inside a
              // scrolling inspector a vertical drag is contested by the scroll
              // and the handle would stop following the hand mid-gesture.
              setState(() {
                _wheelAxes[zone] = Offset(
                  (localPosition.dx / (side / 2) - 1.0).clamp(-1.0, 1.0),
                  (localPosition.dy / (side / 2) - 1.0).clamp(-1.0, 1.0),
                );
                _updateWheels = true;
              });
            }

            return Align(
              alignment: Alignment.centerLeft,
              child: Listener(
                key: ValueKey('inspector-wheel-$zone-pad'),
                behavior: HitTestBehavior.opaque,
                onPointerDown: enabled
                    ? (event) => place(event.localPosition)
                    : null,
                onPointerMove: enabled
                    ? (event) => place(event.localPosition)
                    : null,
                child: CustomPaint(
                  size: Size.square(side),
                  painter: _WheelPainter(handle: handle, enabled: enabled),
                ),
              ),
            );
          },
        ),
        Slider(
          key: ValueKey('inspector-wheel-$zone-luma'),
          value: (_wheelLuma[zone] ?? 0).clamp(-96.0, 96.0),
          min: -96,
          max: 96,
          divisions: 24,
          label: '${(_wheelLuma[zone] ?? 0).round()}',
          onChanged: enabled
              ? (value) => setState(() {
                  _wheelLuma[zone] = value;
                  _updateWheels = true;
                })
              : null,
        ),
      ],
    );
  }

  /// The corner pin: four corners, each moving on its own.
  ///
  /// It sits beside the mask because both answer "where does this layer exist",
  /// and it is a separate control from the transform because a transform cannot
  /// say this — rotating and scaling a rectangle leaves a rectangle, and the
  /// whole point of a pin is that the four corners need not form one.
  Widget _cornerPinSection() {
    final pin = _cornerPin;
    return Column(
      key: const ValueKey('inspector-corner-pin-section'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Flexible(
              child: Text(
                'CORNERS',
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            const Spacer(),
            TextButton(
              key: const ValueKey('inspector-corner-pin-none'),
              onPressed: pin == null ? null : () => _setCornerPin(null),
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x1),
                minimumSize: Size.zero,
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
              child: const Text(
                'Reset',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        if (pin == null)
          Align(
            alignment: Alignment.centerLeft,
            child: ActionChip(
              key: const ValueKey('inspector-corner-pin-enable'),
              label: const Text(
                'Pin the corners',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => _setCornerPin(ProjectTimelineCornerPin.identity),
            ),
          )
        else ...[
          const Text(
            'Each corner is a percent of the layer, and may sit outside it.',
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          _pair(
            'corner_pin_top_left_x',
            'Top left X (%)',
            true,
            'corner_pin_top_left_y',
            'Top left Y (%)',
            true,
          ),
          const SizedBox(height: OrSpacing.x1),
          _pair(
            'corner_pin_top_right_x',
            'Top right X (%)',
            true,
            'corner_pin_top_right_y',
            'Top right Y (%)',
            true,
          ),
          const SizedBox(height: OrSpacing.x1),
          _pair(
            'corner_pin_bottom_right_x',
            'Bottom right X (%)',
            true,
            'corner_pin_bottom_right_y',
            'Bottom right Y (%)',
            true,
          ),
          const SizedBox(height: OrSpacing.x1),
          _pair(
            'corner_pin_bottom_left_x',
            'Bottom left X (%)',
            true,
            'corner_pin_bottom_left_y',
            'Bottom left Y (%)',
            true,
          ),
        ],
      ],
    );
  }

  Widget _wheelsSection() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        // A Wrap, not a Row: at the largest text setting the heading and the
        // button's own label do not both fit one line, and neither may be
        // ellipsised — the button says what it does and the heading names the
        // section. Measured 2026-12-08 at a 304 px panel and 3.0: the Row drew
        // `A RenderFlex overflowed by 15 pixels on the right`.
        Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: OrSpacing.x2,
          runSpacing: OrSpacing.x1,
          children: [
            Text(
              'COLOUR WHEELS',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                fontWeight: FontWeight.w600,
              ),
            ),
            TextButton(
              key: const ValueKey('inspector-wheels-neutral'),
              onPressed:
                  widget.busy || _saving || _loading || widget.trackLocked
                  ? null
                  : () {
                      setState(() {
                        for (final zone in _wheelAxes.keys.toList()) {
                          _wheelAxes[zone] = Offset.zero;
                          _wheelLuma[zone] = 0;
                        }
                        _updateWheels = true;
                      });
                    },
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x1),
                minimumSize: Size.zero,
              ),
              child: const Text('Neutral'),
            ),
          ],
        ),
        Text(
          'Shadows, midtones and highlights. Each pad is blue-to-amber across and '
          'green-to-magenta down; the slider lifts that zone only. The wheels run '
          'before the curves and the lookup table.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        _wheel('shadows', 'Shadows'),
        const SizedBox(height: OrSpacing.x1),
        _wheel('midtones', 'Midtones'),
        const SizedBox(height: OrSpacing.x1),
        _wheel('highlights', 'Highlights'),
      ],
    );
  }

  /// One curve channel: the graph above, the storage form below.
  ///
  /// The graph and the field are the same value in two forms, so a drag writes
  /// the field and typing moves the graph. Keeping them apart was the defect this
  /// panel had once already with the effect stack: a flag and its payload are two
  /// halves of one statement.
  Widget _curveChannel(String label, String text, void Function(String) write) {
    final field = switch (label) {
      'Master' => 'curve_master',
      'Red' => 'curve_red',
      'Green' => 'curve_green',
      _ => 'curve_blue',
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        CurveEditor(
          fieldKey: field,
          points: parseCurvePoints(text),
          enabled: !widget.busy && !_saving && !_loading && !widget.trackLocked,
          onChanged: (points) {
            final written = formatCurvePoints(points);
            setState(() {
              write(written);
              _fields[field]!.text = written;
              _updateCurves = true;
            });
          },
        ),
        const SizedBox(height: OrSpacing.x1),
        _curveField(field, label),
      ],
    );
  }

  /// Adds one picked `.cube` to this project's table folder.
  ///
  /// The file is read by the bridge, not here, because the eight-megabyte cap is a
  /// fact about the file: a host that answered with the bytes would already have
  /// loaded something this build refuses to store. A stored table is offered
  /// immediately — a person who picked a table and cannot find it in the menu would
  /// reasonably conclude the import failed.
  Future<void> _importLut() async {
    final handle = widget.session;
    final pick = widget.pickLutTable;
    if (handle is! ProjectLutHandle || pick == null) return;
    final luts = handle as ProjectLutHandle;
    final path = await pick();
    if (path == null || path.isEmpty || !mounted) return;
    setState(() => _saving = true);
    final ProjectLutImport imported;
    try {
      imported = await luts.importLut(path: path);
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _lutError = 'That table could not be added: ${failureSentence(error)}';
      });
      return;
    }
    if (!mounted) return;
    final refusal = imported.ok
        ? null
        : projectErrorMessage(
            ProjectGatewayException(imported.code, imported.message),
          );
    final names = imported.ok ? await luts.listLuts() : const <String>[];
    if (!mounted) return;
    setState(() {
      _saving = false;
      _lutError = refusal;
      if (!imported.ok) return;
      _lutNames
        ..clear()
        ..addAll(names);
      // Choosing the table that was just added is what the person meant by
      // importing it; leaving the menu on "No table" would hide the work.
      _lutName = imported.name;
      _lutPercent = 100;
      _updateLut = true;
    });
  }

  /// Removes the named table from this project's folder.
  ///
  /// A clip that still names it keeps naming it: the renderer already reports a
  /// name it cannot resolve, and quietly ungrading every clip that used the table
  /// would be the app editing a grade nobody asked it to touch.
  Future<void> _forgetLut(String name) async {
    final handle = widget.session;
    if (handle is! ProjectLutHandle) return;
    final luts = handle as ProjectLutHandle;
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Remove "$name"?'),
        content: const Text(
          'The table is deleted from this project. Clips that use it keep naming '
          'it, and the renderer will say the table is missing until another is '
          'chosen.',
        ),
        actions: [
          TextButton(
            key: const ValueKey('inspector-visual-lut-remove-cancel'),
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Keep'),
          ),
          TextButton(
            key: const ValueKey('inspector-visual-lut-remove-accept'),
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (yes != true || !mounted) return;
    setState(() => _saving = true);
    bool removed;
    try {
      removed = await luts.removeLut(name);
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _saving = false;
        _lutError =
            'That table could not be removed: ${failureSentence(error)}';
      });
      return;
    }
    if (!mounted) return;
    final names = await luts.listLuts();
    if (!mounted) return;
    setState(() {
      _saving = false;
      _lutError = removed
          ? null
          : 'There was no table called "$name" left to remove.';
      _lutNames
        ..clear()
        ..addAll(names);
      if (!_lutNames.contains(_lutName)) {
        _lutName = '';
        _updateLut = true;
      }
    });
  }

  /// The last table import's or removal's refusal, shown beside the picker.
  String? _lutError;

  /// Opens the shader editor for the selected shader, or for a new one.
  ///
  /// Creating or editing a shader RELOADS the library afterwards, because the picker
  /// offers names the project holds: a dialog that wrote a shader the list never learned
  /// about would leave the person looking at their own work missing from the menu.
  Future<void> _editShader({ProjectShaderSummary? existing}) async {
    final handle = widget.session;
    final project = widget.project;
    if (handle is! ProjectLutHandle || project == null) return;
    final luts = handle as ProjectLutHandle;
    final session = handle as ProjectSessionHandle;
    final decision = await showDialog<ShaderEditorDecision>(
      context: context,
      builder: (context) => ShaderEditorDialog(
        id: existing?.id ?? '',
        name: existing?.name ?? '',
        source: existing?.source ?? '',
        canRemove: existing != null,
      ),
    );
    if (decision == null || !mounted) return;
    setState(() => _saving = true);
    final ProjectActionResult result;
    switch (decision) {
      case ShaderEditorRemove(:final id):
        result = await luts.removeShader(session, project, shaderId: id);
      case ShaderEditorSave(:final id, :final name, :final source):
        result = id.isEmpty
            ? await luts.addShader(session, project, name: name, source: source)
            : await luts.updateShader(
                session,
                project,
                shaderId: id,
                name: name,
                source: source,
              );
    }
    if (!mounted) return;
    setState(() => _saving = false);
    if (result.succeeded) {
      final shaders = await luts.listShaders();
      if (!mounted) return;
      setState(() {
        _shaders = shaders;
        _shaderError = null;
        // A removed or renamed shader can no longer be the one this layer names.
        if (!_shaders.any((shader) => shader.name == _shaderName)) {
          _shaderName = '';
          _shaderParametersMilli = const [];
          _updateShader = true;
        }
      });
    } else {
      setState(
        () => _shaderError = projectErrorMessage(
          ProjectGatewayException(result.errorCode, result.message),
        ),
      );
    }
  }

  /// The last shader edit's refusal, shown beside the picker.
  String? _shaderError;

  /// The shader the layer draws, and how much of it to mix in.
  ///
  /// A name the project does not hold cannot be shown, because a reference is
  /// resolved by name when the frame is built: the list IS the project's library, so
  /// the row can only offer what would actually draw.
  Widget _shaderRow() {
    final canEdit = widget.session is ProjectLutHandle;
    final known = _shaders.any((shader) => shader.name == _shaderName);
    final selected = _shaderName.isEmpty ? '' : (known ? _shaderName : null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        DropdownButton<String>(
          key: const ValueKey('inspector-visual-shader'),
          value: selected,
          hint: Text(
            _shaderName.isEmpty ? 'No shader' : '$_shaderName (missing)',
          ),
          isExpanded: true,
          items: [
            const DropdownMenuItem<String>(value: '', child: Text('No shader')),
            for (final shader in _shaders)
              DropdownMenuItem<String>(
                value: shader.name,
                child: Text(shader.name),
              ),
          ],
          onChanged:
              !canEdit ||
                  widget.busy ||
                  _saving ||
                  _loading ||
                  widget.trackLocked
              ? null
              : (value) {
                  setState(() {
                    _shaderName = value ?? '';
                    // Parameters belong to the shader being named, so choosing a
                    // different one — or none — cannot carry the previous numbers.
                    _shaderParametersMilli = const [];
                    _updateShader = true;
                  });
                },
        ),
        const SizedBox(height: OrSpacing.x1),
        if (canEdit)
          Row(
            children: [
              Expanded(
                child: OutlinedButton(
                  key: const ValueKey('inspector-visual-shader-edit'),
                  onPressed:
                      widget.busy || _saving || _loading || widget.trackLocked
                      ? null
                      : () => unawaited(
                          _editShader(
                            existing: _shaders
                                .where((shader) => shader.name == _shaderName)
                                .firstOrNull,
                          ),
                        ),
                  child: Text(
                    _shaderName.isEmpty ? 'Write a shader' : 'Edit shader',
                  ),
                ),
              ),
            ],
          )
        else
          const Text(
            'Shader library editing is available in the desktop app.',
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        if (_shaderError != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _shaderError!,
            key: const ValueKey('inspector-visual-shader-error'),
            style: TextStyle(color: OrColors.danger, fontSize: OrType.tinySize),
          ),
        ],
        if (_shaderName.isNotEmpty) ...[
          const SizedBox(height: OrSpacing.x1),
          Row(
            children: [
              Expanded(
                child: Slider(
                  key: const ValueKey('inspector-visual-shader-strength'),
                  value: _shaderPercent,
                  max: 100,
                  divisions: 20,
                  label: '${_shaderPercent.round()}%',
                  onChanged:
                      widget.busy || _saving || _loading || widget.trackLocked
                      ? null
                      : (value) {
                          setState(() {
                            _shaderPercent = value;
                            _updateShader = true;
                          });
                        },
                ),
              ),
              SizedBox(
                width: 48,
                child: Text(
                  '${_shaderPercent.round()}%',
                  textAlign: TextAlign.end,
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }

  Widget _lutRow() {
    final canEdit = widget.session is ProjectLutHandle;
    final selected = _lutName.isNotEmpty && _lutNames.contains(_lutName)
        ? _lutName
        : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        DropdownButton<String>(
          key: const ValueKey('inspector-visual-lut'),
          value: selected,
          hint: Text(
            _lutName.isEmpty
                ? 'No table'
                : (canEdit
                      ? '$_lutName (missing)'
                      : '$_lutName (desktop only)'),
          ),
          isExpanded: true,
          items: [
            const DropdownMenuItem<String>(value: '', child: Text('No table')),
            for (final name in _lutNames)
              DropdownMenuItem<String>(value: name, child: Text(name)),
          ],
          onChanged:
              !canEdit ||
                  widget.busy ||
                  _saving ||
                  _loading ||
                  widget.trackLocked
              ? null
              : (value) {
                  setState(() {
                    _lutName = value ?? '';
                    _updateLut = true;
                  });
                },
        ),
        if (!canEdit)
          const Padding(
            padding: EdgeInsets.only(top: OrSpacing.x1),
            child: Text(
              'LUT tables are available in the desktop app.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          )
        else if (widget.pickLutTable != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Row(
            children: [
              Expanded(
                child: OutlinedButton(
                  key: const ValueKey('inspector-visual-lut-import'),
                  onPressed:
                      widget.busy || _saving || _loading || widget.trackLocked
                      ? null
                      : () => unawaited(_importLut()),
                  child: const Text('Add a .cube table'),
                ),
              ),
              if (_lutName.isNotEmpty) ...[
                const SizedBox(width: OrSpacing.x2),
                IconButton(
                  key: const ValueKey('inspector-visual-lut-remove'),
                  tooltip: 'Remove this table from the project',
                  icon: const Icon(Icons.delete_outline, size: 16),
                  onPressed:
                      widget.busy || _saving || _loading || widget.trackLocked
                      ? null
                      : () => unawaited(_forgetLut(_lutName)),
                ),
              ],
            ],
          ),
        ],
        if (_lutError != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            _lutError!,
            key: const ValueKey('inspector-visual-lut-error'),
            style: TextStyle(color: OrColors.danger, fontSize: OrType.tinySize),
          ),
        ],
        if (_lutName.isNotEmpty) ...[
          const SizedBox(height: OrSpacing.x1),
          Row(
            children: [
              Expanded(
                child: Slider(
                  key: const ValueKey('inspector-visual-lut-strength'),
                  value: _lutPercent,
                  max: 100,
                  divisions: 20,
                  label: '${_lutPercent.round()}%',
                  onChanged:
                      widget.busy || _saving || _loading || widget.trackLocked
                      ? null
                      : (value) {
                          setState(() {
                            _lutPercent = value;
                            _updateLut = true;
                          });
                        },
                ),
              ),
              SizedBox(
                width: 48,
                child: Text(
                  '${_lutPercent.round()}%',
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }

  Widget _numberField(String key, String label, {required bool signed}) {
    final expression = RegExp(
      signed ? r'^-?\d{0,7}(?:\.\d{0,3})?$' : r'^\d{0,7}(?:\.\d{0,3})?$',
    );
    final (minimum, limit) = _fieldRange(key);
    return TextField(
      key: ValueKey('inspector-visual-$key'),
      controller: _fields[key],
      enabled: !widget.busy && !_saving && !_loading && !widget.trackLocked,
      onChanged: (value) {
        final effect = switch (key) {
          'brightness' => ProjectTimelineEffectKind.brightness,
          'contrast' => ProjectTimelineEffectKind.contrast,
          'saturation' => ProjectTimelineEffectKind.saturation,
          'blur' => ProjectTimelineEffectKind.gaussianBlur,
          'exposure' => ProjectTimelineEffectKind.exposure,
          'temperature' => ProjectTimelineEffectKind.temperature,
          'tint' => ProjectTimelineEffectKind.tint,
          'vibrance' => ProjectTimelineEffectKind.vibrance,
          'vignette' => ProjectTimelineEffectKind.vignette,
          'sharpen_amount' ||
          'sharpen_radius' => ProjectTimelineEffectKind.sharpen,
          'posterize_levels' => ProjectTimelineEffectKind.posterize,
          'hue_rotate' => ProjectTimelineEffectKind.hueRotate,
          'motion_blur_distance' ||
          'motion_blur_angle' => ProjectTimelineEffectKind.motionBlur,
          'spin_blur_sweep' => ProjectTimelineEffectKind.spinBlur,
          'zoom_blur_amount' => ProjectTimelineEffectKind.zoomBlur,
          'glow_radius' || 'glow_amount' => ProjectTimelineEffectKind.glow,
          'grain_amount' || 'grain_size' => ProjectTimelineEffectKind.grain,
          'shadow_lift' ||
          'highlight_recover' => ProjectTimelineEffectKind.shadowHighlight,
          'clarity_amount' ||
          'clarity_radius' => ProjectTimelineEffectKind.clarity,
          'pixelate_size' => ProjectTimelineEffectKind.pixelate,
          'glitch_distance' ||
          'glitch_band' => ProjectTimelineEffectKind.glitch,
          'edge_detect_amount' => ProjectTimelineEffectKind.edgeDetect,
          'sketch_amount' => ProjectTimelineEffectKind.sketch,
          'vhs_chroma' || 'vhs_scanlines' => ProjectTimelineEffectKind.vhs,
          _ => null,
        };
        if (effect != null) _modifiedEffects.add(effect);
      },
      keyboardType: TextInputType.numberWithOptions(
        signed: signed,
        decimal: true,
      ),
      inputFormatters: [
        TextInputFormatter.withFunction((oldValue, newValue) {
          if (!expression.hasMatch(newValue.text)) return oldValue;
          if (newValue.text.isEmpty ||
              newValue.text == '-' ||
              newValue.text == '.' ||
              newValue.text == '-.') {
            return newValue;
          }
          final value = double.tryParse(newValue.text);
          if (value == null || !value.isFinite) return oldValue;
          return value >= minimum && value <= limit ? newValue : oldValue;
        }),
      ],
      decoration: InputDecoration(
        labelText: label,
        helperText: '$minimum to $limit',
        isDense: true,
        counterText: '',
        contentPadding: const EdgeInsets.symmetric(
          horizontal: OrSpacing.x2,
          vertical: OrSpacing.x4,
        ),
      ),
      style: const TextStyle(fontSize: OrType.tinySize),
    );
  }

  Widget _visualTimeField(String key, String label) => TextField(
    key: ValueKey('inspector-visual-$key'),
    controller: _fields[key],
    enabled: !widget.busy && !_saving && !_loading && !widget.trackLocked,
    onChanged: (_) {
      if (key == 'transition_in_duration') {
        _updateTransitionIn = true;
      } else {
        _updateTransitionOut = true;
      }
    },
    decoration: InputDecoration(
      labelText: label,
      isDense: true,
      counterText: '',
      helperText: 'Seconds, e.g. 0.5',
      helperMaxLines: 1,
      contentPadding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: OrSpacing.x4,
      ),
    ),
    style: const TextStyle(fontSize: OrType.tinySize),
  );

  /// One switch per entry of the clip's real stack, keyed by the effect's kind.
  ///
  /// The switch flips one bit of the mask and marks the mask modified, so a
  /// bypass never rewrites the stack: every parameter and every position stays
  /// where the person put it, which is what makes an A/B comparison reversible.
  /// Swaps two entries of the stack and raises the whole-stack flag.
  ///
  /// The bypass mask is a bit per *position*, so a move has to carry the bits
  /// with their effects: swapping two entries and leaving the mask alone would
  /// silently switch the other one off. The two bits are swapped here and both
  /// flags are raised, so one Apply states the new order and the new mask.
  void _moveEffect(int from, int to) {
    if (to < 0 || to >= _effectStack.length) return;
    setState(() {
      final stack = [..._effectStack];
      final moved = stack.removeAt(from);
      stack.insert(to, moved);
      _effectStack = stack;
      final fromBit = (_bypassedEffects >> from) & 1;
      final toBit = (_bypassedEffects >> to) & 1;
      var mask = _bypassedEffects & ~(1 << from) & ~(1 << to);
      mask |= toBit << from;
      mask |= fromBit << to;
      _bypassedEffects = mask;
      _updateEffectBypass = true;
      _updateEffectStack = true;
    });
  }

  /// Removes one entry and shifts the bypass bits above it down, so the effects
  /// that were switched off stay switched off.
  void _removeEffect(int index) {
    setState(() {
      final stack = [..._effectStack]..removeAt(index);
      final low = _bypassedEffects & ((1 << index) - 1);
      final high = _bypassedEffects >> (index + 1);
      _effectStack = stack;
      _bypassedEffects = low | (high << index);
      _updateEffectBypass = true;
      _updateEffectStack = true;
    });
  }

  Widget _bypassRow() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          'EFFECT STACK',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w600,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        for (final (index, kind) in _effectStack.indexed)
          Row(
            key: ValueKey('inspector-effect-row-$kind'),
            children: [
              Expanded(
                child: Text(
                  effectKindLabel(kind),
                  style: TextStyle(
                    color: _bypassBitSet(index)
                        ? OrColors.textMuted
                        : OrColors.text,
                    fontSize: OrType.tinySize,
                    decoration: _bypassBitSet(index)
                        ? TextDecoration.lineThrough
                        : null,
                  ),
                ),
              ),
              Text(
                _bypassBitSet(index) ? 'Bypassed' : 'Live',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              IconButton(
                key: ValueKey('inspector-effect-up-$kind'),
                tooltip: 'Move earlier',
                visualDensity: VisualDensity.compact,
                padding: EdgeInsets.zero,
                constraints: const BoxConstraints(),
                iconSize: 16,
                color: OrColors.textMuted,
                onPressed:
                    widget.busy ||
                        _saving ||
                        _loading ||
                        widget.trackLocked ||
                        index == 0
                    ? null
                    : () => _moveEffect(index, index - 1),
                icon: const Icon(Icons.arrow_upward),
              ),
              IconButton(
                key: ValueKey('inspector-effect-down-$kind'),
                tooltip: 'Move later',
                visualDensity: VisualDensity.compact,
                padding: EdgeInsets.zero,
                constraints: const BoxConstraints(),
                iconSize: 16,
                color: OrColors.textMuted,
                onPressed:
                    widget.busy ||
                        _saving ||
                        _loading ||
                        widget.trackLocked ||
                        index == _effectStack.length - 1
                    ? null
                    : () => _moveEffect(index, index + 1),
                icon: const Icon(Icons.arrow_downward),
              ),
              Switch(
                key: ValueKey('inspector-effect-bypass-$kind'),
                value: _bypassBitSet(index),
                onChanged:
                    widget.busy || _saving || _loading || widget.trackLocked
                    ? null
                    : (bypassed) => setState(() {
                        _bypassedEffects = bypassed
                            ? _bypassedEffects | (1 << index)
                            : _bypassedEffects & ~(1 << index);
                        _updateEffectBypass = true;
                      }),
              ),
              IconButton(
                key: ValueKey('inspector-effect-remove-$kind'),
                tooltip: 'Remove this effect',
                visualDensity: VisualDensity.compact,
                padding: EdgeInsets.zero,
                constraints: const BoxConstraints(),
                iconSize: 16,
                color: OrColors.textMuted,
                onPressed:
                    widget.busy || _saving || _loading || widget.trackLocked
                    ? null
                    : () => _removeEffect(index),
                icon: const Icon(Icons.close),
              ),
            ],
          ),
      ],
    );
  }

  bool _bypassBitSet(int index) =>
      index < 32 && (_bypassedEffects & (1 << index)) != 0;

  /// The engine's spelling of the outgoing transition currently chosen.
  ///
  /// Read from the field rather than from a second copy of the state: the
  /// dropdown writes `_fields['transition_in_kind']`, and a preview that kept its
  /// own value would show one join while the form held another.
  String _transitionWireName(String field) {
    final code = int.tryParse(_fields[field]?.text ?? '') ?? 0;
    final kind = code >= 0 && code < ProjectTimelineTransition.values.length
        ? ProjectTimelineTransition.values[code]
        : ProjectTimelineTransition.none;
    if (kind == ProjectTimelineTransition.none) return '';
    return transitionWireName(kind) ?? '';
  }

  String get _transitionInWireName => _transitionWireName('transition_in_kind');

  String get _transitionOutWireName =>
      _transitionWireName('transition_out_kind');

  /// One frame of the chosen join, drawn by the renderer's own transition pass.
  ///
  /// Over the clip's OWN footage when there is any, because the question a
  /// person is answering is "how does my cut arrive", not "what does a wipe look
  /// like". A dissolve between two near-identical frames is invisible, and that
  /// is exactly what the picker exists to show before a choice is made.
  ///
  /// The gateway falls back to the reference swatch for a clip with no picture
  /// (a title, a caption) and returns null when the picture cannot be read, so a
  /// join is never drawn over footage the export will not produce.
  ///
  /// Returns null rather than throwing: the widget already knows how to say
  /// "this join could not be drawn", and an exception from a preview would take
  /// the whole inspector down for a decoration.
  Future<Uint8List?> _loadTransitionFrame(
    String kind,
    int progressBasisPoints,
  ) async {
    final project = widget.project;
    final gateway = widget.gateway;
    final session = widget.session;
    final trackId = widget.trackId;
    final clipId = widget.clipId;
    if (project != null &&
        gateway != null &&
        session != null &&
        trackId != null &&
        clipId != null) {
      try {
        final png = await gateway.previewClipTransition(
          session,
          project,
          trackId: trackId,
          clipId: clipId,
          kind: kind,
          progressBasisPoints: progressBasisPoints,
        );
        if (png != null) return png;
      } catch (_) {
        return null;
      }
      // A clip with no picture still gets the reference swatch, which is a
      // picture drawn AS a picture: honest for a title, and the only thing a
      // picker can show for a gap.
      if (widget.clip != null &&
          widget.clip!.contentKind != ProjectTimelineClipContentKind.media) {
        return _loadReferenceTransitionFrame(kind, progressBasisPoints);
      }
      return null;
    }
    return _loadReferenceTransitionFrame(kind, progressBasisPoints);
  }

  Future<Uint8List?> _loadReferenceTransitionFrame(
    String kind,
    int progressBasisPoints,
  ) async {
    try {
      final view = await rust.previewTransition(
        kind: kind,
        progressBasisPoints: progressBasisPoints,
        width: 192,
        height: 108,
      );
      if (!view.ok) return null;
      return Uint8List.fromList(view.png);
    } catch (_) {
      return null;
    }
  }

  Widget _transitionField(String key, String label) =>
      DropdownButtonFormField<int>(
        isExpanded: true,
        key: ValueKey('inspector-visual-$key'),
        // The same list the picker above uses, built from the model: a
        // dropdown that enumerates its own copy of the set drifts, and a value
        // it does not know is a runtime assertion rather than a rendering bug.
        initialValue: int.tryParse(_fields[key]!.text) ?? 0,
        items: [
          for (final transition in ProjectTimelineTransition.values)
            DropdownMenuItem(
              value: transition.code,
              child: Text(transition.label),
            ),
        ],
        onChanged: widget.busy || _saving || _loading || widget.trackLocked
            ? null
            : (value) {
                if (value != null) {
                  setState(() {
                    _fields[key]!.text = '$value';
                    if (key == 'transition_in_kind') {
                      _updateTransitionIn = true;
                    } else {
                      _updateTransitionOut = true;
                    }
                  });
                }
              },
        decoration: InputDecoration(labelText: label, isDense: true),
      );

  /// The curve a transition spends its time on.
  ///
  /// Its own control rather than a text field because the set is closed: a curve
  /// spelled wrong would be a curve the engine refuses, and the same four are the
  /// only ones it can draw.
  Widget _transitionEasingField({
    required String key,
    required String label,
    required ProjectTimelineTransitionEasing value,
    required ValueChanged<ProjectTimelineTransitionEasing> onChanged,
  }) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      DropdownButtonFormField<ProjectTimelineTransitionEasing>(
        isExpanded: true,
        key: ValueKey('inspector-transition-$key'),
        initialValue: value,
        items: [
          for (final easing in ProjectTimelineTransitionEasing.values)
            DropdownMenuItem(value: easing, child: Text(easing.label)),
        ],
        onChanged: widget.busy || _saving || _loading || widget.trackLocked
            ? null
            : (easing) {
                if (easing != null) {
                  onChanged(easing);
                }
              },
        decoration: InputDecoration(labelText: label, isDense: true),
      ),
      const SizedBox(height: OrSpacing.x1),
      Text(
        value.explanation,
        key: ValueKey('inspector-transition-$key-note'),
        style: const TextStyle(
          color: OrColors.textMuted,
          fontSize: OrType.tinySize,
        ),
      ),
    ],
  );

  Widget _audioNumberField(
    String key,
    String label, {
    required bool decimal,
    required int minimum,
    required int maximum,
  }) => TextField(
    key: ValueKey('inspector-audio-$key'),
    controller: _audioFields[key],
    enabled: !widget.busy && !_saving && !_loading && !widget.trackLocked,
    keyboardType: TextInputType.numberWithOptions(
      signed: minimum < 0,
      decimal: decimal,
    ),
    inputFormatters: [
      TextInputFormatter.withFunction((oldValue, newValue) {
        final expression = RegExp(
          decimal ? r'^-?\d{0,3}(\.\d{0,3})?$' : r'^-?\d{0,3}$',
        );
        if (!expression.hasMatch(newValue.text) ||
            newValue.text.isEmpty ||
            newValue.text == '-') {
          return expression.hasMatch(newValue.text) ? newValue : oldValue;
        }
        final parsed = double.tryParse(newValue.text);
        if (parsed == null) return oldValue;
        return parsed >= minimum && parsed <= maximum ? newValue : oldValue;
      }),
    ],
    decoration: InputDecoration(
      labelText: label,
      helperText: '$minimum to $maximum',
      isDense: true,
      counterText: '',
      contentPadding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: OrSpacing.x4,
      ),
    ),
    style: const TextStyle(fontSize: OrType.tinySize),
  );

  Widget _audioTimeField(String key, String label) => TextField(
    key: ValueKey('inspector-audio-$key'),
    controller: _audioFields[key],
    enabled: !widget.busy && !_saving && !_loading && !widget.trackLocked,
    decoration: InputDecoration(
      labelText: label,
      isDense: true,
      counterText: '',
      helperText: 'Seconds or a fraction, e.g. 0.5 or 1/4',
      helperMaxLines: 2,
      contentPadding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: OrSpacing.x4,
      ),
    ),
    style: const TextStyle(fontSize: OrType.tinySize),
  );

  /// The four strengths an editor actually reaches for, so reducing noise is
  /// one tap instead of a decibel guess. Picking a preset writes the ordinary
  /// audio-settings command, which means the whole change is one undo step.
  Widget _noiseReductionPresets() => Wrap(
    spacing: OrSpacing.x2,
    runSpacing: OrSpacing.x1,
    children: [
      for (final level in const [0, 6, 12, 18])
        ChoiceChip(
          key: ValueKey('inspector-noise-preset-$level'),
          label: Text(level == 0 ? 'No reduction' : '$level dB'),
          selected:
              int.tryParse(_audioFields['noise_reduction_db']!.text) == level,
          onSelected: widget.busy || _saving || _loading || widget.trackLocked
              ? null
              : (_) => _applyNoiseReduction(level),
        ),
    ],
  );

  Future<void> _applyNoiseReduction(int decibels) async {
    _audioFields['noise_reduction_db']!.text = decibels.toString();
    final settings = _readAudioSettings();
    if (settings == null) {
      setState(() => _error = inspectorAudioValidationMessage);
      return;
    }
    if (!_showsClipAudio) {
      await _applyAudio(settings);
      return;
    }
    // A video clip's picture and sound travel in one command, so reducing its
    // noise stays one undo step even though this panel holds both halves.
    final visual = _readSettings();
    if (visual == null) {
      setState(
        () => _error =
            'Enter values within the supported ranges. '
            'Percentages may use decimals.',
      );
      return;
    }
    await _apply(visual);
  }

  /// Reset clears the clip, including the sound of a video clip. The audio
  /// half rides along in the visual command, so it is one undo step too.
  ProjectTimelineVisualSettings _resetTarget() {
    final base = ProjectTimelineVisualSettings.identity;
    if (!_showsClipAudio) return base;
    // The sound half rides along in the visual command, so the whole value is
    // carried: rebuilding it by hand dropped every flag the Reset target set
    // (`updateCurves`, `updateWheels`, `updateLut`, the transition writes), and
    // a Reset on a video clip that shows its audio then left a grade table or a
    // curve applied.
    return base.copyWith(audio: ProjectTimelineAudioSettings.identity);
  }

  /// What the inspector shows when no clip is selected: the sequence the
  /// edits belong to, plus the facts that explain an empty viewer.
  Widget _projectInspector() {
    final project = widget.project;
    final rate = widget.sequenceFrameRate;
    final duration = widget.contentEnd;
    return ListView(
      key: const ValueKey('inspector-project'),
      padding: const EdgeInsets.all(OrSpacing.x3),
      children: [
        _inspectorSectionLabel('SEQUENCE'),
        if (widget.onSetSequenceFrameRate == null)
          _inspectorFactRow(
            'Frame rate',
            rate == null ? 'Not set yet' : frameRateLabel(rate),
          )
        else
          _inspectorFrameRateRow(rate),
        if (widget.onSetSequenceShutter == null)
          _inspectorFactRow(
            'Shutter',
            shutterLabel(widget.sequenceShutterBasisPoints),
          )
        else
          _inspectorShutterRow(),
        _inspectorFactRow(
          'Duration',
          duration == null
              ? 'Empty'
              : '${duration.secondsForDisplay.toStringAsFixed(2)} s',
        ),
        _inspectorFactRow(
          'Timeline',
          '${widget.trackCount} track${widget.trackCount == 1 ? '' : 's'} · '
              '${widget.clipCount} clip${widget.clipCount == 1 ? '' : 's'}',
        ),
        const SizedBox(height: OrSpacing.x4),
        _inspectorSectionLabel('AI VIDEO GENERATION'),
        ..._aiGenerationRows(),
        const SizedBox(height: OrSpacing.x4),
        _inspectorSectionLabel('PROJECT'),
        _inspectorFactRow('Name', project?.name ?? 'No project open'),
        _inspectorFactRow(
          'Save state',
          project == null
              ? '—'
              : (project.dirty ? 'Unsaved edits' : 'Saved to disk'),
        ),
        const SizedBox(height: OrSpacing.x4),
        Text(
          widget.clipCount == 0
              ? "Import media, then drag it onto the timeline. Selecting a clip "
                    "replaces these sequence facts with that clip's controls."
              : 'Select a clip on the timeline to edit its settings. These '
                    'sequence facts stay visible until you do.',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
            height: 1.5,
          ),
        ),
      ],
    );
  }

  List<Widget> _aiGenerationRows() {
    final status = widget.aiGeneration;
    final settings =
        status?.settings ??
        const ProjectAiGenerationSettings(
          width: 1920,
          height: 1080,
          frameRateNumerator: 30,
          frameRateDenominator: 1,
        );
    final rows = <Widget>[];
    if (widget.onSetAiGeneration == null) {
      rows.add(
        _inspectorFactRow(
          'Resolution',
          '${settings.width} × ${settings.height}',
        ),
      );
      rows.add(
        _inspectorFactRow(
          'Frame rate',
          '${settings.frameRateNumerator}/${settings.frameRateDenominator} fps',
        ),
      );
    } else {
      rows.add(_aiResolutionRow(settings));
      rows.add(_aiFrameRateRow(settings));
    }
    if (status != null) {
      final outdated = status.outdatedAssets;
      rows.add(
        _inspectorFactRow(
          'Generated assets',
          '${status.generatedAssets.length}'
              '${outdated.isEmpty ? '' : ' · ${outdated.length} outdated'}',
        ),
      );
      for (final asset in outdated) {
        rows.add(
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 2),
            child: Text(
              '${asset.mediaId} (${asset.width}×${asset.height}, '
              '${asset.frameRateNumerator}/${asset.frameRateDenominator} fps) '
              'differs in ${asset.differences.join(', ')} — regenerate to match.',
              key: ValueKey('inspector-ai-outdated-${asset.mediaId}'),
              style: const TextStyle(
                color: OrColors.warning,
                fontSize: OrType.tinySize,
                height: 1.4,
              ),
            ),
          ),
        );
      }
      if (status.exportWarning != null) {
        rows.add(
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Text(
              status.exportWarning!,
              key: const ValueKey('inspector-ai-warning'),
              style: const TextStyle(
                color: OrColors.warning,
                fontSize: OrType.tinySize,
                height: 1.4,
              ),
            ),
          ),
        );
      }
    }
    rows.add(
      Text(
        'These settings affect generated video only; they never change the '
        'sequence canvas/frame rate or an export profile.',
        style: TextStyle(
          color: OrColors.textMuted,
          fontSize: OrType.tinySize,
          height: 1.4,
        ),
      ),
    );
    return rows;
  }

  Widget _aiResolutionRow(ProjectAiGenerationSettings settings) {
    final preset = ProjectAiGenerationSettings.presetForShape(
      settings.width,
      settings.height,
      settings.width,
      settings.height,
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        children: [
          const SizedBox(
            width: 88,
            child: Text(
              'Resolution',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          Expanded(
            child: PopupMenuButton<int?>(
              key: const ValueKey('inspector-ai-resolution'),
              tooltip: 'AI video generation resolution',
              onSelected: (short) async {
                final callback = widget.onSetAiGeneration;
                if (callback == null) return;
                if (short == null) {
                  final dims = await _askCustomAiSize(settings);
                  if (dims == null) return;
                  callback(
                    dims.$1,
                    dims.$2,
                    settings.frameRateNumerator,
                    settings.frameRateDenominator,
                  );
                  return;
                }
                final dims = ProjectAiGenerationSettings.dimensionsForShortSide(
                  short,
                  settings.width,
                  settings.height,
                );
                callback(
                  dims.$1,
                  dims.$2,
                  settings.frameRateNumerator,
                  settings.frameRateDenominator,
                );
              },
              itemBuilder: (context) => [
                for (final short
                    in ProjectAiGenerationSettings.resolutionPresets)
                  PopupMenuItem<int?>(value: short, child: Text('${short}p')),
                const PopupMenuItem<int?>(value: null, child: Text('Custom…')),
              ],
              child: Text(
                '${settings.width} × ${settings.height}'
                '${preset == null ? '' : ' (${preset}p)'}',
                style: const TextStyle(
                  color: OrColors.selection,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _aiFrameRateRow(ProjectAiGenerationSettings settings) {
    final rateLabel =
        '${settings.frameRateNumerator}/${settings.frameRateDenominator} fps';
    final preset =
        settings.frameRateDenominator == 1 &&
            ProjectAiGenerationSettings.frameRatePresets.contains(
              '${settings.frameRateNumerator}',
            )
        ? '${settings.frameRateNumerator}'
        : null;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        children: [
          const SizedBox(
            width: 88,
            child: Text(
              'Frame rate',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          Expanded(
            child: PopupMenuButton<String?>(
              key: const ValueKey('inspector-ai-fps'),
              tooltip: 'AI video generation frame rate',
              onSelected: (value) async {
                final callback = widget.onSetAiGeneration;
                if (callback == null) return;
                if (value == null) {
                  final parsed = await _askCustomAiRate(settings);
                  if (parsed == null) return;
                  callback(
                    settings.width,
                    settings.height,
                    parsed.$1,
                    parsed.$2,
                  );
                  return;
                }
                callback(settings.width, settings.height, int.parse(value), 1);
              },
              itemBuilder: (context) => [
                for (final fps in ProjectAiGenerationSettings.frameRatePresets)
                  PopupMenuItem<String?>(value: fps, child: Text('$fps fps')),
                const PopupMenuItem<String?>(
                  value: null,
                  child: Text('Custom…'),
                ),
              ],
              child: Text(
                preset == null ? rateLabel : '$preset fps',
                style: const TextStyle(
                  color: OrColors.selection,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Future<(int, int)?> _askCustomAiSize(
    ProjectAiGenerationSettings settings,
  ) async {
    final width = TextEditingController(text: '${settings.width}');
    final height = TextEditingController(text: '${settings.height}');
    final result = await showDialog<(int, int)>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Custom AI video size'),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              key: const ValueKey('inspector-ai-custom-width'),
              controller: width,
              decoration: const InputDecoration(labelText: 'Width'),
            ),
            TextField(
              key: const ValueKey('inspector-ai-custom-height'),
              controller: height,
              decoration: const InputDecoration(labelText: 'Height'),
            ),
            const SizedBox(height: OrSpacing.x2),
            const Text(
              'Between 16 and 4096 pixels in each side.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataSize,
              ),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('inspector-ai-custom-size-apply'),
            onPressed: () {
              final w = int.tryParse(width.text.trim());
              final h = int.tryParse(height.text.trim());
              if (w == null || h == null) return;
              if (w < 16 || h < 16 || w > 4096 || h > 4096) return;
              Navigator.of(dialogContext).pop((w, h));
            },
            child: const Text('Apply'),
          ),
        ],
      ),
    );
    width.dispose();
    height.dispose();
    return result;
  }

  Future<(int, int)?> _askCustomAiRate(
    ProjectAiGenerationSettings settings,
  ) async {
    final rate = TextEditingController(
      text: '${settings.frameRateNumerator}/${settings.frameRateDenominator}',
    );
    final result = await showDialog<(int, int)>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Custom AI frame rate'),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              key: const ValueKey('inspector-ai-custom-rate'),
              controller: rate,
              decoration: const InputDecoration(labelText: 'fps or NUM/DEN'),
            ),
            const SizedBox(height: OrSpacing.x2),
            const Text(
              'Exact rates are accepted as NUM/DEN, e.g. 24000/1001.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataSize,
              ),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('inspector-ai-custom-rate-apply'),
            onPressed: () {
              final text = rate.text.trim();
              final parts = text.split('/');
              final numerator = int.tryParse(parts.first.trim());
              final denominator = parts.length == 1
                  ? 1
                  : int.tryParse(parts[1].trim());
              if (numerator == null ||
                  denominator == null ||
                  parts.length > 2 ||
                  numerator <= 0 ||
                  denominator <= 0) {
                return;
              }
              Navigator.of(dialogContext).pop((numerator, denominator));
            },
            child: const Text('Apply'),
          ),
        ],
      ),
    );
    rate.dispose();
    return result;
  }

  /// The sequence frame rate is a project setting, so the inspector row that
  /// states it is also the row that changes it. A second home for the same
  /// value would let the two drift apart.
  Widget _inspectorFrameRateRow(ProjectRationalRate? rate) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 88,
            child: Text(
              'Frame rate',
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          Expanded(
            child: PopupMenuButton<EditorFrameRateChoice>(
              key: const ValueKey('inspector-sequence-frame-rate'),
              tooltip: 'Sequence frame rate',
              onSelected: (choice) =>
                  widget.onSetSequenceFrameRate?.call(choice.rate),
              itemBuilder: (context) => [
                for (final choice in editorSequenceRateChoices)
                  PopupMenuItem(value: choice, child: Text(choice.label)),
              ],
              child: Text(
                rate == null ? 'Not set yet' : frameRateLabel(rate),
                style: const TextStyle(
                  color: OrColors.selection,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// The sequence shutter is a project setting like the frame rate, so its row
  /// is also the row that changes it. The width the engine stores is in
  /// ten-thousandths of a frame; the menu offers the angles a camera names.
  Widget _inspectorShutterRow() {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 88,
            child: Text(
              'Shutter',
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          Expanded(
            child: PopupMenuButton<EditorShutterChoice>(
              key: const ValueKey('inspector-sequence-shutter'),
              tooltip: 'Sequence shutter',
              onSelected: (choice) =>
                  widget.onSetSequenceShutter?.call(choice.basisPoints),
              itemBuilder: (context) => [
                for (final choice in editorSequenceShutterChoices)
                  PopupMenuItem(value: choice, child: Text(choice.label)),
              ],
              child: Text(
                shutterLabel(widget.sequenceShutterBasisPoints),
                style: const TextStyle(
                  color: OrColors.selection,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _inspectorSectionLabel(String text) => Padding(
    padding: const EdgeInsets.only(bottom: OrSpacing.x2),
    child: Text(
      text,
      style: TextStyle(
        color: OrColors.textMuted,
        fontSize: OrType.tinySize,
        fontWeight: FontWeight.w600,
        letterSpacing: 0.6,
      ),
    ),
  );

  Widget _inspectorFactRow(String label, String value) => Padding(
    padding: const EdgeInsets.only(bottom: OrSpacing.x2),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 88,
          child: Text(
            label,
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ),
        Expanded(
          child: Text(
            value,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(color: OrColors.text, fontSize: OrType.tinySize),
          ),
        ),
      ],
    ),
  );

  /// The layer kind: a clip that draws a picture, or one that grades the picture
  /// beneath it.
  Widget _layerKindEditor() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Row(
        children: [
          Expanded(
            child: Text(
              'ADJUSTMENT LAYER',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          Switch(
            key: const ValueKey('inspector-adjustment'),
            value: _adjustment,
            onChanged: (value) => setState(() {
              _adjustment = value;
              _updateAdjustment = true;
            }),
          ),
        ],
      ),
      const Text(
        'Grades everything composited below this clip instead of drawing a '
        'picture of its own.',
        style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
      ),
      const SizedBox(height: OrSpacing.x3),
    ],
  );

  Widget _audioEditor() => ListView(
    key: const ValueKey('inspector-scroll'),
    padding: const EdgeInsets.all(OrSpacing.x2),
    children: [_playbackRateEditor(), ..._audioFieldWidgets()],
  );

  /// The audio controls, shared by an audio clip and by a video clip that
  /// carries audio in its own media.
  List<Widget> _audioFieldWidgets() => [
    Text(
      'AUDIO',
      style: TextStyle(
        color: OrColors.textMuted,
        fontSize: OrType.tinySize,
        fontWeight: FontWeight.w600,
      ),
    ),
    const SizedBox(height: OrSpacing.x1),
    _audioNumberField(
      'gain_db',
      'Gain (dB)',
      decimal: true,
      minimum: -96,
      maximum: 24,
    ),
    const SizedBox(height: OrSpacing.x1),
    _audioNumberField(
      'pan_percent',
      'Pan (%)',
      decimal: true,
      minimum: -100,
      maximum: 100,
    ),
    const SizedBox(height: OrSpacing.x1),
    _audioTimeField('fade_in', 'Fade in (s)'),
    const SizedBox(height: OrSpacing.x1),
    _audioTimeField('fade_out', 'Fade out (s)'),
    const SizedBox(height: OrSpacing.x1),
    _audioNumberField(
      'noise_reduction_db',
      'Reduce noise (dB)',
      decimal: false,
      minimum: 0,
      maximum: 24,
    ),
    const SizedBox(height: OrSpacing.x2),
    _noiseReductionPresets(),
    const SizedBox(height: OrSpacing.x3),
    _voiceEnhanceSection(),
    _reverbSection(),
    _chorusSection(),
    _pitchSection(),
    const SizedBox(height: OrSpacing.x3),
    _eqSection(),
    const SizedBox(height: OrSpacing.x3),
    _compressorSection(),
    _echoSection(),
    const SizedBox(height: OrSpacing.x3),
    ..._automationSections(),
    ..._beatsSection(),
  ];

  List<Widget> _beatsSection() {
    if (widget.clip?.mediaId == null ||
        !(widget.clip?.hasAudio ?? false) ||
        widget.onDetectBeats == null) {
      return const [];
    }
    return [
      const SizedBox(height: OrSpacing.x3),
      Text(
        'BEATS',
        style: TextStyle(
          color: OrColors.textMuted,
          fontSize: OrType.tinySize,
          fontWeight: FontWeight.w600,
        ),
      ),
      const SizedBox(height: OrSpacing.x1),
      Row(
        children: [
          Expanded(
            child: DropdownButton<String>(
              key: const ValueKey('inspector-beat-detector'),
              value: _beatDetector,
              isDense: true,
              isExpanded: true,
              dropdownColor: OrColors.backgroundRaised,
              style: TextStyle(color: OrColors.text, fontSize: OrType.tinySize),
              items: const [
                DropdownMenuItem(
                  value: 'beat-this',
                  child: Text('Beat This! (model)'),
                ),
                DropdownMenuItem(
                  value: 'bananav',
                  child: Text('BananaV flux (compare)'),
                ),
              ],
              onChanged: (value) {
                if (value != null) {
                  setState(() => _beatDetector = value);
                }
              },
            ),
          ),
          const SizedBox(width: OrSpacing.x1),
          TextButton(
            key: const ValueKey('inspector-detect-beats'),
            onPressed: _beatBusy ? null : _detectBeats,
            child: Text(_beatBusy ? 'Detecting…' : 'Detect'),
          ),
        ],
      ),
    ];
  }

  /// Gain and pan drawn over the clip's own time.
  ///
  /// The horizontal axis is the clip, not the sequence: a curve belongs to the
  /// clip and travels with it when the clip moves or is trimmed, so drawing it on
  /// a timeline axis would be a picture of something the file does not store.
  List<Widget> _automationSections() {
    final duration = widget.clip?.timelineDuration;
    final seconds = duration == null
        ? 0.0
        : duration.numerator.toDouble() / duration.denominator;
    if (seconds <= 0) {
      return const [];
    }
    return [
      AutomationEditor(
        fieldKey: 'gain',
        label: 'Gain automation (dB)',
        points: _gainCurve,
        clipSeconds: seconds,
        minimum: -96000,
        maximum: 24000,
        enabled: !_busy,
        onChanged: (points) => setState(() => _gainCurve = points),
      ),
      const SizedBox(height: OrSpacing.x2),
      AutomationEditor(
        fieldKey: 'pan',
        label: 'Pan automation',
        points: _panCurve,
        clipSeconds: seconds,
        minimum: -10000,
        maximum: 10000,
        enabled: !_busy,
        onChanged: (points) => setState(() => _panCurve = points),
      ),
    ];
  }

  /// The three-band EQ. Off by default, and one tap turns it on with sensible
  /// bands rather than an empty filter the person has to fill in.
  /// Voice enhancement: the three stages a dialogue recording needs and an EQ
  /// cannot give it.
  ///
  /// Off by default and one tap turns it on at a setting chosen to be safe on a
  /// voice: hum removal at 50 Hz (the commonest mains frequency outside North
  /// America), gentle de-essing and no de-reverb. The point of the defaults is
  /// that a person who taps once and listens hears an improvement rather than a
  /// robot, and can then move each control.
  Widget _voiceEnhanceSection() {
    final voice = _voiceEnhance;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'VOICE ENHANCE',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-voice-enhance-toggle'),
              label: Text(
                voice == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _voiceEnhance = voice == null
                    ? const ProjectTimelineVoiceEnhance(
                        humHz: 50,
                        deEssHundredths: 40,
                      )
                    : null,
              ),
            ),
          ],
        ),
        if (voice != null) ...[
          const SizedBox(height: OrSpacing.x1),
          // A three-way choice rather than a number field: 50 and 60 Hz are the
          // only mains frequencies in the world, and a mistyped notch either
          // does nothing or sits audibly in the middle of the voice.
          SegmentedButton<int>(
            key: const ValueKey('inspector-hum-hz'),
            segments: const [
              ButtonSegment(value: 0, label: Text('No hum')),
              ButtonSegment(value: 50, label: Text('50 Hz')),
              ButtonSegment(value: 60, label: Text('60 Hz')),
            ],
            selected: {voice.humHz},
            showSelectedIcon: false,
            onSelectionChanged: (selection) => setState(
              () => _voiceEnhance = voice.copyWith(humHz: selection.first),
            ),
          ),
          const SizedBox(height: OrSpacing.x2),
          _voiceEnhanceSlider(
            'de_ess',
            'De-ess',
            voice.deEssHundredths,
            (value) => setState(
              () => _voiceEnhance = voice.copyWith(deEssHundredths: value),
            ),
          ),
          _voiceEnhanceSlider(
            'de_reverb',
            'De-reverb',
            voice.deReverbHundredths,
            (value) => setState(
              () => _voiceEnhance = voice.copyWith(deReverbHundredths: value),
            ),
          ),
        ],
      ],
    );
  }

  Widget _voiceEnhanceSlider(
    String key,
    String label,
    int hundredths,
    ValueChanged<int> onChanged,
  ) => Row(
    children: [
      SizedBox(
        width: 84,
        child: Text(
          label,
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
      ),
      Expanded(
        child: Slider(
          key: ValueKey('inspector-$key'),
          value: hundredths.toDouble(),
          max: 100,
          divisions: 20,
          onChanged: _busy ? null : (value) => onChanged(value.round()),
        ),
      ),
      SizedBox(
        width: 40,
        child: Text(
          '$hundredths%',
          textAlign: TextAlign.right,
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
      ),
    ],
  );

  /// A room, off until a person turns it on.
  ///
  /// The engine would happily store a room at any four numbers, but a panel that
  /// opened with a reverb engaged would be changing how a project sounds before
  /// anyone asked. Switching it on uses a small room at 20 % so the first listen is
  /// "it is in a room" rather than "it is in a hall".
  Widget _reverbSection() {
    final reverb = _reverb;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'ROOM',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-reverb-toggle'),
              label: Text(
                reverb == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _reverb = reverb == null
                    ? const ProjectTimelineReverb()
                    : null,
              ),
            ),
          ],
        ),
        if (reverb != null) ...[
          _reverbSlider(
            'reverb_mix',
            'Mix',
            reverb.mixHundredths,
            (value) =>
                setState(() => _reverb = reverb.copyWith(mixHundredths: value)),
          ),
          _reverbSlider(
            'reverb_decay',
            'Decay',
            reverb.decayMilliseconds,
            (value) => setState(
              () => _reverb = reverb.copyWith(decayMilliseconds: value),
            ),
            max: 10000,
            step: 500,
            unit: ' ms',
          ),
          _reverbSlider(
            'reverb_size',
            'Size',
            reverb.sizeHundredths,
            (value) => setState(
              () => _reverb = reverb.copyWith(sizeHundredths: value),
            ),
          ),
          _reverbSlider(
            'reverb_damping',
            'Damping',
            reverb.dampingHundredths,
            (value) => setState(
              () => _reverb = reverb.copyWith(dampingHundredths: value),
            ),
          ),
        ],
      ],
    );
  }

  /// One reverb control, in whatever unit its value uses.
  ///
  /// The slider's range and division count are parameters rather than constants
  /// because the decay is in milliseconds and the other three are hundredths of a
  /// percent — one shape, two scales, so a hundredths value cannot be sent through a
  /// millisecond range by mistake.
  Widget _reverbSlider(
    String key,
    String label,
    int value,
    ValueChanged<int> onChanged, {
    int max = 10000,
    int step = 500,
    String unit = '',
  }) => Row(
    children: [
      SizedBox(
        width: 84,
        child: Text(
          label,
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
      ),
      Expanded(
        child: Slider(
          key: ValueKey('inspector-$key'),
          value: value.clamp(0, max).toDouble(),
          max: max.toDouble(),
          divisions: max ~/ step,
          onChanged: _busy ? null : (raw) => onChanged(raw.round()),
        ),
      ),
      SizedBox(
        width: 52,
        child: Text(
          switch (unit) {
            ' ms' => '${value ~/ 100 / 10}s',
            ' mHz' => '${(value / 1000).toStringAsFixed(2)} Hz',
            ' hundredths_ms' => '${(value / 100).toStringAsFixed(1)}ms',
            ' voices' => '${value ~/ 2500}',
            ' semitones' => '${((value - 2400) / 100).toStringAsFixed(2)} st',
            _ => '${value ~/ 100}%',
          },
          textAlign: TextAlign.right,
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
      ),
    ],
  );

  /// Doubled voices, off until a person turns them on.
  ///
  /// A chorus at its defaults is audible on a voice, so it is not switched on by
  /// default: the same rule the room follows. Switching it on states two voices at
  /// 30 %, which is a width a listener notices before they notice the effect.
  Widget _chorusSection() {
    final chorus = _chorus;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'DOUBLE',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-chorus-toggle'),
              label: Text(
                chorus == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _chorus = chorus == null
                    ? const ProjectTimelineChorus()
                    : null,
              ),
            ),
          ],
        ),
        if (chorus != null) ...[
          _reverbSlider(
            'chorus_mix',
            'Mix',
            chorus.mixHundredths,
            (value) =>
                setState(() => _chorus = chorus.copyWith(mixHundredths: value)),
          ),
          _reverbSlider(
            'chorus_rate',
            'Rate',
            chorus.rateMillihertz,
            (value) => setState(
              () => _chorus = chorus.copyWith(rateMillihertz: value),
            ),
            max: 8000,
            step: 250,
            unit: ' mHz',
          ),
          _reverbSlider(
            'chorus_depth',
            'Depth',
            chorus.depthHundredthsMs,
            (value) => setState(
              () => _chorus = chorus.copyWith(depthHundredthsMs: value),
            ),
            max: 4000,
            step: 250,
            // A distinct unit token from the room's `' ms'`: the room's decay is
            // milliseconds and reads in seconds, while a chorus depth is
            // hundredths of a millisecond and reads in milliseconds. Sharing one
            // token made a 15 ms sweep display as 1.5 s.
            unit: ' hundredths_ms',
          ),
          _reverbSlider(
            'chorus_voices',
            'Voices',
            chorus.voices * 2500,
            (value) => setState(
              () => _chorus = chorus.copyWith(voices: value ~/ 2500),
            ),
            max: 7500,
            step: 2500,
            unit: ' voices',
          ),
        ],
      ],
    );
  }

  /// A transposition, off until a person turns it on.
  ///
  /// Semitones are a whole semitone per click with a range of two octaves each
  /// way, because that is the smallest step a musician asks for; the mix is how
  /// much of the shifted copy is heard, which is what lets a small correction sit
  /// under the original instead of replacing it. The section says plainly that
  /// formants move with the pitch: that is the honest cost of a granular shifter,
  /// and a person choosing it should know before they hear it.
  Widget _pitchSection() {
    final pitch = _pitch;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'PITCH',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-pitch-toggle'),
              label: Text(
                pitch == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _pitch = pitch == null
                    ? const ProjectTimelinePitch(semitonesHundredths: 300)
                    : null,
              ),
            ),
          ],
        ),
        if (pitch != null) ...[
          _reverbSlider(
            'pitch_semitones',
            'Shift',
            // A slider only travels upward, so the two-octave range is stored as
            // 0..4800 and centred on 2400: subtracting that here is what makes
            // "no shift" sit in the middle where a person expects it.
            pitch.semitonesHundredths + 2400,
            (value) => setState(
              () => _pitch = pitch.copyWith(semitonesHundredths: value - 2400),
            ),
            max: 4800,
            step: 100,
            unit: ' semitones',
          ),
          _reverbSlider(
            'pitch_mix',
            'Mix',
            pitch.mixHundredths,
            (value) =>
                setState(() => _pitch = pitch.copyWith(mixHundredths: value)),
          ),
          _pitchKeepVoiceRow(pitch),
          Text(
            pitch.preserveFormants
                ? 'The shift keeps the resonances where the recording had them, so a voice sounds like the same person.'
                : 'Formants move with the pitch: a large shift changes how a voice sounds, not only how high.',
            key: const ValueKey('inspector-pitch-note'),
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ],
      ],
    );
  }

  /// Keeps the recording's resonances where they were, or lets them ride the pitch.
  ///
  /// A switch rather than a slider because it is a decision between two KINDS of
  /// effect: a chipmunk voice is formants moving, and a transposed performance
  /// that still sounds like the same person is formants staying. The note under it
  /// states which of the two is in force, because the difference is not visible in
  /// the shift's own number.
  Widget _pitchKeepVoiceRow(ProjectTimelinePitch pitch) => Row(
    children: [
      Expanded(
        child: Text(
          'Keep voice',
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
      ),
      ActionChip(
        key: const ValueKey('inspector-pitch-keep-voice'),
        label: Text(
          pitch.preserveFormants ? 'On' : 'Off',
          style: TextStyle(
            color: OrColors.textSecondary,
            fontSize: OrType.tinySize,
          ),
        ),
        visualDensity: VisualDensity.compact,
        materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
        backgroundColor: pitch.preserveFormants
            ? OrColors.backgroundRaised
            : OrColors.background,
        side: const BorderSide(color: OrColors.border),
        onPressed: () => setState(
          () => _pitch = pitch.copyWith(
            preserveFormants: !pitch.preserveFormants,
          ),
        ),
      ),
    ],
  );

  Widget _eqSection() {
    final eq = _eq;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'EQUALISER',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-eq-toggle'),
              label: Text(
                eq == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _eq = eq == null ? const ProjectTimelineEq() : null,
              ),
            ),
          ],
        ),
        if (eq != null) ...[
          const SizedBox(height: OrSpacing.x1),
          _eqField('eq_low_db', 'Low (dB)', eq.lowGainMillidecibels, 24000),
          const SizedBox(height: OrSpacing.x1),
          _eqField('eq_mid_db', 'Mid (dB)', eq.midGainMillidecibels, 24000),
          const SizedBox(height: OrSpacing.x1),
          _eqField('eq_high_db', 'High (dB)', eq.highGainMillidecibels, 24000),
        ],
      ],
    );
  }

  Widget _eqField(String key, String label, int millidecibels, int limit) {
    final controller = _eqFields.putIfAbsent(
      key,
      () => TextEditingController(),
    );
    if (!_eqEditing.contains(key)) {
      controller.text = (millidecibels / 1000).toStringAsFixed(1);
    }
    return TextField(
      key: ValueKey('inspector-$key'),
      controller: controller,
      decoration: InputDecoration(labelText: label, isDense: true),
      keyboardType: const TextInputType.numberWithOptions(
        signed: true,
        decimal: true,
      ),
      onChanged: (text) {
        _eqEditing.add(key);
        final value = double.tryParse(text);
        if (value == null || value.abs() > limit / 1000) return;
        setState(() {
          final current = _eq ?? const ProjectTimelineEq();
          _eq = switch (key) {
            'eq_low_db' => current.copyWith(
              lowGainMillidecibels: (value * 1000).round(),
            ),
            'eq_mid_db' => current.copyWith(
              midGainMillidecibels: (value * 1000).round(),
            ),
            _ => current.copyWith(
              highGainMillidecibels: (value * 1000).round(),
            ),
          };
        });
      },
    );
  }

  /// The compressor: off by default, and one tap turns it on at a setting that
  /// is safe on a voice rather than at unity.
  Widget _compressorSection() {
    final compressor = _compressor;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'COMPRESSOR',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-compressor-toggle'),
              label: Text(
                compressor == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _compressor = compressor == null
                    ? const ProjectTimelineCompressor()
                    : null,
              ),
            ),
          ],
        ),
        if (compressor != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            'Threshold: ${(compressor.thresholdMillidecibels / 1000).toStringAsFixed(0)} dB, '
            '${(compressor.ratioHundredths / 100).toStringAsFixed(1)}:1',
            key: const ValueKey('inspector-compressor-summary'),
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          _compressorField(
            'compressor_threshold_db',
            'Threshold (dB)',
            compressor.thresholdMillidecibels / 1000,
            -60,
            0,
            (value) => compressor.copyWith(
              thresholdMillidecibels: (value * 1000).round(),
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          _compressorField(
            'compressor_ratio',
            'Ratio (x)',
            compressor.ratioHundredths / 100,
            1,
            20,
            (value) =>
                compressor.copyWith(ratioHundredths: (value * 100).round()),
          ),
        ],
      ],
    );
  }

  Widget _compressorField(
    String key,
    String label,
    double value,
    double minimum,
    double maximum,
    ProjectTimelineCompressor Function(double) update,
  ) {
    final controller = _compressorFields.putIfAbsent(
      key,
      () => TextEditingController(),
    );
    if (!_compressorEditing.contains(key)) {
      controller.text = value.toStringAsFixed(value >= 10 ? 0 : 1);
    }
    return TextField(
      key: ValueKey('inspector-$key'),
      controller: controller,
      decoration: InputDecoration(labelText: label, isDense: true),
      keyboardType: const TextInputType.numberWithOptions(
        signed: true,
        decimal: true,
      ),
      onChanged: (text) {
        _compressorEditing.add(key);
        final parsed = double.tryParse(text);
        if (parsed == null || parsed < minimum || parsed > maximum) return;
        setState(() => _compressor = update(parsed));
      },
    );
  }

  /// The echo's controls, and the honest statement that it cannot be undone.
  ///
  /// A delay line is the one audio stage whose effect is audible **after** the
  /// sound that caused it, so a person who adds one in the middle of a clip hears
  /// repeats over material that has already passed. That is what an echo is, but
  /// it is worth saying rather than surprising.
  Widget _echoSection() {
    final echo = _echo;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                'ECHO',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            ActionChip(
              key: const ValueKey('inspector-echo-toggle'),
              label: Text(
                echo == null ? 'Off' : 'On',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              backgroundColor: OrColors.backgroundRaised,
              side: const BorderSide(color: OrColors.border),
              onPressed: () => setState(
                () => _echo = echo == null ? const ProjectTimelineEcho() : null,
              ),
            ),
          ],
        ),
        if (echo != null) ...[
          const SizedBox(height: OrSpacing.x1),
          Text(
            'Repeat after ${echo.delayMilliseconds} ms, '
            '${(echo.mixHundredths / 100).toStringAsFixed(0)} % wet',
            key: const ValueKey('inspector-echo-summary'),
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          _echoField(
            'echo_delay_ms',
            'Delay (ms)',
            echo.delayMilliseconds.toDouble(),
            1,
            2000,
            (value) => echo.copyWith(delayMilliseconds: value.round()),
          ),
          const SizedBox(height: OrSpacing.x1),
          _echoField(
            'echo_feedback',
            'Feedback (%)',
            echo.feedbackHundredths / 100,
            0,
            95,
            (value) => echo.copyWith(feedbackHundredths: (value * 100).round()),
          ),
          const SizedBox(height: OrSpacing.x1),
          _echoField(
            'echo_mix',
            'Mix (%)',
            echo.mixHundredths / 100,
            0,
            100,
            (value) => echo.copyWith(mixHundredths: (value * 100).round()),
          ),
          const SizedBox(height: OrSpacing.x1),
          _echoField(
            'echo_damping',
            'Damping (Hz)',
            echo.dampingHz.toDouble(),
            200,
            20000,
            (value) => echo.copyWith(dampingHz: value.round()),
          ),
        ],
      ],
    );
  }

  Widget _echoField(
    String key,
    String label,
    double value,
    double minimum,
    double maximum,
    ProjectTimelineEcho Function(double) update,
  ) {
    final controller = _echoFields.putIfAbsent(
      key,
      () => TextEditingController(),
    );
    if (!_echoEditing.contains(key)) {
      controller.text = value.toStringAsFixed(value >= 10 ? 0 : 1);
    }
    return TextField(
      key: ValueKey('inspector-$key'),
      controller: controller,
      decoration: InputDecoration(labelText: label, isDense: true),
      keyboardType: const TextInputType.numberWithOptions(
        signed: false,
        decimal: true,
      ),
      onChanged: (text) {
        _echoEditing.add(key);
        final parsed = double.tryParse(text);
        if (parsed == null || parsed < minimum || parsed > maximum) return;
        setState(() => _echo = update(parsed));
      },
    );
  }

  Widget _pair(
    String leftKey,
    String leftLabel,
    bool leftSigned,
    String rightKey,
    String rightLabel,
    bool rightSigned,
  ) {
    return Row(
      children: [
        Expanded(child: _numberField(leftKey, leftLabel, signed: leftSigned)),
        const SizedBox(width: OrSpacing.x1),
        Expanded(
          child: _numberField(rightKey, rightLabel, signed: rightSigned),
        ),
      ],
    );
  }

  /// The commit bar is pinned to the panel instead of the end of a 20-field
  /// scroll: at 800x600 Apply sat below the fold and could not be reached
  /// without discovering that the inspector scrolls.
  ///
  /// A failed Apply reports here, next to the button that failed. The message
  /// used to live at the end of the scrolling body, so pressing Apply with an
  /// out-of-range value moved nothing on screen and the field kept its value:
  /// the button looked dead while it had in fact refused.
  Widget _inspectorFooter() {
    final audio = widget.isAudioTrack;
    final disabled = widget.busy || _saving || widget.trackLocked || _loading;
    return Container(
      key: const ValueKey('inspector-commit-bar'),
      padding: const EdgeInsets.all(OrSpacing.x2),
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(top: BorderSide(color: OrColors.border)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          if (_error != null) ...[
            Semantics(
              liveRegion: true,
              child: Text(
                _error!,
                key: const ValueKey('inspector-error'),
                // Three lines, then the ellipsis. The commit bar is pinned under
                // a scrollable list, so a sentence that grows without a bound
                // makes the bar taller than the panel and the whole Column draws
                // past its own bottom edge. Measured 2026-12-08 on a 320-wide
                // window at the largest text setting, mid-drag: `A RenderFlex
                // overflowed by 14 pixels on the bottom` from the Column in this
                // file — the bar measured 143 px without a message and the
                // sentence at 3.0 adds more than the list's leftovers. The same
                // call as the shared snackbar: a message nobody can read because
                // it is clipped is worse than one that ellipsises.
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: Theme.of(context).colorScheme.error,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
            const SizedBox(height: OrSpacing.x2),
          ],
          Row(
            children: [
              Expanded(
                child: OutlinedButton(
                  key: ValueKey(
                    audio ? 'inspector-audio-reset' : 'inspector-visual-reset',
                  ),
                  onPressed: disabled
                      ? null
                      : () => audio
                            ? _applyAudio(ProjectTimelineAudioSettings.identity)
                            : _apply(_resetTarget()),
                  child: const Text('Reset'),
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: FilledButton(
                  key: ValueKey(
                    audio ? 'inspector-audio-apply' : 'inspector-visual-apply',
                  ),
                  onPressed: disabled
                      ? null
                      : () {
                          if (audio) {
                            final settings = _readAudioSettings();
                            if (settings == null) {
                              setState(
                                () => _error = inspectorAudioValidationMessage,
                              );
                              return;
                            }
                            _applyAudio(settings);
                            return;
                          }
                          final settings = _readSettings();
                          if (settings == null) {
                            setState(
                              () => _error = 'Enter values within the supported ranges. Percentages may use decimals.',
                            );
                            return;
                          }
                          _apply(settings);
                        },
                  child: const Text('Apply'),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final hasSelection = widget.clipId != null && widget.trackId != null;
    final canEdit =
        widget.isProjectWorkspace &&
        (widget.isVisualTrack || widget.isAudioTrack) &&
        hasSelection &&
        !widget.trackLocked;
    return ColoredBox(
      color: OrColors.backgroundRaised,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (widget.showHeader)
            EditorPanelHeader(
              title: 'Inspector',
              trailing: widget.onClose == null
                  ? null
                  : IconButton(
                      key: const ValueKey('mobile-tool-sheet-close'),
                      tooltip: 'Close tool panel',
                      onPressed: widget.onClose,
                      icon: const Icon(Icons.close_outlined),
                    ),
            ),
          const Divider(height: 1),
          if (!canEdit && widget.isProjectWorkspace && !hasSelection)
            Expanded(child: _projectInspector())
          else if (!canEdit)
            Expanded(
              child: OrEmptyState(
                title: hasSelection ? 'Clip settings' : 'No selection',
                message: !widget.isProjectWorkspace
                    ? 'Inspector controls are unavailable in this preview.'
                    : widget.trackLocked
                    ? 'Unlock the selected track to edit clip settings.'
                    : 'Select a clip on the timeline to edit its settings.',
                icon: Icons.tune_outlined,
              ),
            )
          else if (_loading)
            const Expanded(
              child: Center(child: CircularProgressIndicator(strokeWidth: 2)),
            )
          else if (widget.isAudioTrack)
            Expanded(child: _audioEditor())
          else
            Expanded(
              child: ListView(
                key: const ValueKey('inspector-scroll'),
                padding: const EdgeInsets.all(OrSpacing.x2),
                children: [
                  _playbackRateEditor(),
                  // First, because it decides what the rest of this panel means: a
                  // transform or a crop on a layer with no picture of its own
                  // either does nothing or does something surprising, so the kind
                  // is answered before anything that depends on it.
                  _layerKindEditor(),
                  Text(
                    'TRANSFORM',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair('x', 'X (%)', true, 'y', 'Y (%)', true),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'scale_x',
                    'Width (%)',
                    false,
                    'scale_y',
                    'Height (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('rotation', 'Rotation (°)', signed: true),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'anchor_x',
                    'Anchor X (%)',
                    false,
                    'anchor_y',
                    'Anchor Y (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  // The placements a person asks for by name. The arithmetic is
                  // not obvious — a half-width picture covering the left half is
                  // at X -25, not -50, because its own centre has to land a
                  // quarter of the canvas left of middle — so it is done once,
                  // here, rather than in every user's head.
                  Text(
                    'PLACEMENT',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  Wrap(
                    spacing: OrSpacing.x1,
                    runSpacing: OrSpacing.x1,
                    children: [
                      for (final preset in ClipLayoutPreset.values)
                        ActionChip(
                          key: ValueKey('inspector-layout-${preset.key}'),
                          label: Text(
                            preset.label,
                            style: const TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                          visualDensity: VisualDensity.compact,
                          materialTapTargetSize:
                              MaterialTapTargetSize.shrinkWrap,
                          backgroundColor: OrColors.backgroundRaised,
                          side: const BorderSide(color: OrColors.border),
                          onPressed: widget.trackLocked || _busy
                              ? null
                              : () => _applyLayoutPreset(preset.layout),
                        ),
                    ],
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'CROP',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'crop_left',
                    'Left crop (%)',
                    false,
                    'crop_right',
                    'Right crop (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'crop_top',
                    'Top crop (%)',
                    false,
                    'crop_bottom',
                    'Bottom crop (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'OPACITY',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('opacity', 'Opacity (%)', signed: false),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'BLEND',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _blendPicker(),
                  const SizedBox(height: OrSpacing.x3),
                  Row(
                    children: [
                      Flexible(
                        child: Text(
                          'MASK',
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                      const Spacer(),
                      if (_mask != null)
                        TextButton(
                          key: const ValueKey('inspector-mask-none'),
                          onPressed: () => setState(() => _mask = null),
                          style: TextButton.styleFrom(
                            visualDensity: VisualDensity.compact,
                            padding: const EdgeInsets.symmetric(
                              horizontal: OrSpacing.x1,
                            ),
                            minimumSize: Size.zero,
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          ),
                          child: const Text(
                            'Remove',
                            style: TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                    ],
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  // An adjustment layer has no picture of its own, so the same
                  // control means something different on it: the shape says where
                  // the GRADE lands, not which part of a picture shows. Saying so is
                  // the difference between a mask that is discoverable and one a
                  // person assumes is broken because the layer is invisible anyway.
                  if (_adjustment)
                    const Padding(
                      padding: EdgeInsets.only(bottom: OrSpacing.x1),
                      child: Text(
                        'On an adjustment layer the shape says where the grade '
                        'applies, not which part of a picture is shown.',
                        key: ValueKey('inspector-adjustment-mask-hint'),
                        style: TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                        ),
                      ),
                    ),
                  Wrap(
                    spacing: OrSpacing.x1,
                    runSpacing: OrSpacing.x1,
                    children: [
                      _maskChip(null, 'None'),
                      for (final shape in ProjectMaskShape.values)
                        _maskChip(shape, shape.label),
                    ],
                  ),
                  if (_mask != null) ...[
                    const SizedBox(height: OrSpacing.x1),
                    _pair(
                      'mask_centre_x',
                      'Mask X (%)',
                      false,
                      'mask_centre_y',
                      'Mask Y (%)',
                      false,
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    _pair(
                      'mask_width',
                      'Mask W (%)',
                      false,
                      'mask_height',
                      'Mask H (%)',
                      false,
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    _pair(
                      'mask_rotation',
                      'Mask rotation (°)',
                      true,
                      'mask_feather',
                      'Feather (%)',
                      false,
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    _maskInvertRow(),
                  ],
                  const SizedBox(height: OrSpacing.x3),
                  _cornerPinSection(),
                  const SizedBox(height: OrSpacing.x3),
                  _wheelsSection(),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'TONE CURVES',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  Text(
                    'Points as input:output, shaped master first then per channel. '
                    'The join is drawn before any transition blends.',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _curveChannel(
                    'Master',
                    _curveMaster,
                    (text) => _curveMaster = text,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _curveChannel('Red', _curveRed, (text) => _curveRed = text),
                  const SizedBox(height: OrSpacing.x1),
                  _curveChannel(
                    'Green',
                    _curveGreen,
                    (text) => _curveGreen = text,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _curveChannel(
                    'Blue',
                    _curveBlue,
                    (text) => _curveBlue = text,
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'LOOKUP TABLE',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  Text(
                    'A .cube table stored beside this project. Strength 100% is the '
                    'table itself; the table runs after the curves.',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _lutRow(),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'SHADER',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  Text(
                    'WGSL a person wrote, held by this project and drawn over this '
                    'layer. Strength 100% is the shader itself; it runs after the '
                    'table.',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _shaderRow(),
                  const SizedBox(height: OrSpacing.x1),
                  Row(
                    children: [
                      Expanded(
                        child: OutlinedButton(
                          key: const ValueKey('inspector-curve-linear'),
                          onPressed:
                              widget.busy ||
                                  _saving ||
                                  _loading ||
                                  widget.trackLocked
                              ? null
                              : () {
                                  setState(() {
                                    _curveMaster = '';
                                    _curveRed = '';
                                    _curveGreen = '';
                                    _curveBlue = '';
                                    for (final key in const [
                                      'curve_master',
                                      'curve_red',
                                      'curve_green',
                                      'curve_blue',
                                    ]) {
                                      _fields[key]!.text = '';
                                    }
                                    _updateCurves = true;
                                  });
                                },
                          child: const Text('Make linear'),
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  Row(
                    children: [
                      Flexible(
                        child: Text(
                          'CHROMA KEY',
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                      const Spacer(),
                      if (_chromaKey != null)
                        TextButton(
                          key: const ValueKey('inspector-key-none'),
                          onPressed: () => setState(() => _chromaKey = null),
                          style: TextButton.styleFrom(
                            visualDensity: VisualDensity.compact,
                            padding: const EdgeInsets.symmetric(
                              horizontal: OrSpacing.x1,
                            ),
                            minimumSize: Size.zero,
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          ),
                          child: const Text(
                            'Remove',
                            style: TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                    ],
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  if (_chromaKey == null)
                    _keyChip(null, 'Off')
                  else ...[
                    Row(
                      children: [
                        const _KeySwatches(),
                        const SizedBox(width: OrSpacing.x1),
                        Text(
                          'Quick keyed colours',
                          style: TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                      ],
                    ),
                    OrColorField(
                      key: const ValueKey('inspector-key-colour'),
                      label: 'Keyed colour',
                      color: ProjectTextColor(
                        red: _chromaKey!.red,
                        green: _chromaKey!.green,
                        blue: _chromaKey!.blue,
                        alpha: 255,
                      ),
                      allowAlpha: false,
                      onChanged: (value) => setState(() {
                        final current = _chromaKey!;
                        _chromaKey = current.copyWith(
                          red: value.red,
                          green: value.green,
                          blue: value.blue,
                        );
                      }),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    _pair(
                      'key_similarity',
                      'Similarity (%)',
                      false,
                      'key_smoothness',
                      'Smoothness (%)',
                      false,
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    _numberField(
                      'key_spill',
                      'Spill removal (%)',
                      signed: false,
                    ),
                  ],
                  ..._beatsSection(),
                  const SizedBox(height: OrSpacing.x3),
                  Row(
                    children: [
                      Flexible(
                        child: Text(
                          'BACKGROUND REMOVAL',
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                      const Spacer(),
                      if (_backgroundRemoval != null)
                        TextButton(
                          key: const ValueKey(
                            'inspector-background-removal-off',
                          ),
                          onPressed: () =>
                              setState(() => _backgroundRemoval = null),
                          style: TextButton.styleFrom(
                            visualDensity: VisualDensity.compact,
                            padding: const EdgeInsets.symmetric(
                              horizontal: OrSpacing.x1,
                            ),
                            minimumSize: Size.zero,
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          ),
                          child: const Text(
                            'Remove',
                            style: TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                    ],
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  Wrap(
                    spacing: OrSpacing.x1,
                    runSpacing: OrSpacing.x1,
                    children: [
                      _backgroundRemovalChip(null, 'Off'),
                      _backgroundRemovalChip('u2netp', 'U2-Netp'),
                      _backgroundRemovalChip('isnet-general', 'IS-Net'),
                    ],
                  ),
                  if (_backgroundRemoval != null) ...[
                    const SizedBox(height: OrSpacing.x1),
                    Row(
                      children: [
                        SizedBox(
                          width: 76,
                          child: Text(
                            'Edge',
                            style: TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                        Expanded(
                          child: Slider(
                            key: const ValueKey(
                              'inspector-background-removal-edge',
                            ),
                            value: _backgroundRemoval!.edgeShiftBasisPoints
                                .toDouble()
                                .clamp(-5000, 5000),
                            min: -5000,
                            max: 5000,
                            onChanged: (value) => setState(() {
                              final current = _backgroundRemoval!;
                              _backgroundRemoval =
                                  ProjectTimelineBackgroundRemoval(
                                    modelId: current.modelId,
                                    edgeShiftBasisPoints: value.round(),
                                    featherBasisPoints:
                                        current.featherBasisPoints,
                                  );
                            }),
                          ),
                        ),
                      ],
                    ),
                    Row(
                      children: [
                        SizedBox(
                          width: 76,
                          child: Text(
                            'Feather',
                            style: TextStyle(
                              color: OrColors.textSecondary,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                        Expanded(
                          child: Slider(
                            key: const ValueKey(
                              'inspector-background-removal-feather',
                            ),
                            value: _backgroundRemoval!.featherBasisPoints
                                .toDouble()
                                .clamp(0, 10000),
                            min: 0,
                            max: 10000,
                            onChanged: (value) => setState(() {
                              final current = _backgroundRemoval!;
                              _backgroundRemoval =
                                  ProjectTimelineBackgroundRemoval(
                                    modelId: current.modelId,
                                    edgeShiftBasisPoints:
                                        current.edgeShiftBasisPoints,
                                    featherBasisPoints: value.round(),
                                  );
                            }),
                          ),
                        ),
                      ],
                    ),
                  ],
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'EFFECT LIBRARY',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  // The library, not only a list of fields: a person picks what a
                  // thing does and the catalogue supplies the amount. The fields
                  // below stay for tuning what a pick wrote.
                  // No fixed height: the panel sits inside the inspector's own
                  // scroll view and grows to its content. A bounded box would
                  // clip the last row and give the panel a scrollbar of its own,
                  // which is two scrollbars for one list.
                  if (kIsWeb)
                    const Text(
                      'The searchable effect library and saved looks are '
                      'available in the desktop app; the effect controls below '
                      'work here.',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    )
                  else
                    EffectBrowserPanel(
                      enabled:
                          !widget.busy &&
                          !_saving &&
                          !_loading &&
                          !widget.trackLocked,
                      compact: true,
                      scrollable: false,
                      onApply: _applyCatalogEntry,
                      onApplyTransition: _applyCatalogEntry,
                      canSavePreset:
                          widget.session is ProjectPresetHandle &&
                          widget.trackId != null &&
                          widget.clipId != null,
                      // Saving goes through the session, which owns the host
                      // handle; the panel does not reach for a global.
                      savePreset: (name, licence) async {
                        final ProjectPresetHandle? session =
                            widget.session is ProjectPresetHandle
                            ? widget.session! as ProjectPresetHandle
                            : null;
                        if (session is! ProjectPresetHandle) {
                          return const rust.EffectPresetSaveView(
                            ok: false,
                            code: 'PRESET_UNAVAILABLE',
                            message: 'This project cannot save a look yet.',
                            file: '',
                          );
                        }
                        final saved = await session.savePreset(
                          trackId: widget.trackId!,
                          clipId: widget.clipId!,
                          name: name,
                          licence: licence,
                        );
                        return rust.EffectPresetSaveView(
                          ok: saved.ok,
                          code: saved.code,
                          message: saved.message,
                          file: '',
                        );
                      },
                      deletePreset: (name) =>
                          rust.deleteEffectPreset(name: name),
                      onApplyPreset: _applyPreset,
                    ),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'EFFECTS',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _presetRow(
                    keyPrefix: 'effect-preset',
                    presets: const [
                      ('none', 'None'),
                      ('bright', 'Bright'),
                      ('punch', 'Punch'),
                      ('muted', 'Muted'),
                      ('soft', 'Soft blur'),
                    ],
                    onPick: _applyEffectPreset,
                  ),
                  if (_effectStack.isNotEmpty) _bypassRow(),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('brightness', 'Brightness (%)', signed: true),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'contrast',
                    'Contrast (%)',
                    false,
                    'saturation',
                    'Saturation (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('blur', 'Blur (px)', signed: false),
                  const SizedBox(height: OrSpacing.x3),
                  // Grading and looks, grouped so a person can reach them
                  // without reading every field of the transform above.
                  Text(
                    'COLOUR AND LOOKS',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('exposure', 'Exposure (stops)', signed: true),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'temperature',
                    'Temperature (%)',
                    true,
                    'tint',
                    'Tint (%)',
                    true,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('vibrance', 'Vibrance (%)', signed: true),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'vignette',
                    'Vignette (%)',
                    false,
                    'hue_rotate',
                    'Hue rotate (°)',
                    true,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'motion_blur_distance',
                    'Motion blur (px)',
                    false,
                    'motion_blur_angle',
                    'Blur angle (°)',
                    true,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'spin_blur_sweep',
                    'Spin blur (°)',
                    true,
                    'zoom_blur_amount',
                    'Zoom blur (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'glow_radius',
                    'Glow radius (px)',
                    false,
                    'glow_amount',
                    'Glow amount (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'grain_amount',
                    'Grain (%)',
                    false,
                    'grain_size',
                    'Grain size',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'shadow_lift',
                    'Lift shadows (%)',
                    false,
                    'highlight_recover',
                    'Recover highlights (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'clarity_amount',
                    'Clarity (%)',
                    false,
                    'clarity_radius',
                    'Clarity radius (px)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'sharpen_amount',
                    'Sharpen (%)',
                    false,
                    'sharpen_radius',
                    'Radius (px)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField(
                    'posterize_levels',
                    'Posterize levels',
                    signed: false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField(
                    'pixelate_size',
                    'Pixelate block (px)',
                    signed: false,
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'STYLIZE',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'glitch_distance',
                    'Glitch shift (px)',
                    false,
                    'glitch_band',
                    'Band height (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField(
                    'edge_detect_amount',
                    'Edge detect (%)',
                    signed: false,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _numberField('sketch_amount', 'Sketch (%)', signed: false),
                  const SizedBox(height: OrSpacing.x1),
                  _pair(
                    'vhs_chroma',
                    'VHS chroma (px)',
                    false,
                    'vhs_scanlines',
                    'Scanlines (%)',
                    false,
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    'TRANSITIONS',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _presetRow(
                    keyPrefix: 'transition-preset',
                    // The whole set the renderer draws, so a name in the picker
                    // is always a name that composites.
                    presets: [
                      for (final transition in ProjectTimelineTransition.values)
                        (_transitionPresetKey(transition), transition.label),
                    ],
                    onPick: _applyTransitionPreset,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _savedTransitionRow(),
                  const SizedBox(height: OrSpacing.x1),
                  _transitionField('transition_in_kind', 'Transition in'),
                  const SizedBox(height: OrSpacing.x1),
                  _visualTimeField('transition_in_duration', 'Duration in (s)'),
                  const SizedBox(height: OrSpacing.x1),
                  _transitionEasingField(
                    key: 'transition_in_easing',
                    label: 'Pace in',
                    value: _transitionInEasing,
                    onChanged: (easing) => setState(() {
                      _transitionInEasing = easing;
                      _updateTransitionIn = true;
                    }),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  // The join itself, drawn by the renderer. A row of names
                  // answers "which one is called Whip pan"; it cannot answer
                  // "what does a whip pan look like", and that is the question
                  // a person choosing one is actually asking.
                  TransitionPreview(
                    key: const ValueKey('transition-in-preview'),
                    kind: _transitionInWireName,
                    loadFrame: _loadTransitionFrame,
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _transitionField('transition_out_kind', 'Transition out'),
                  const SizedBox(height: OrSpacing.x1),
                  _visualTimeField(
                    'transition_out_duration',
                    'Duration out (s)',
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  _transitionEasingField(
                    key: 'transition_out_easing',
                    label: 'Pace out',
                    value: _transitionOutEasing,
                    onChanged: (easing) => setState(() {
                      _transitionOutEasing = easing;
                      _updateTransitionOut = true;
                    }),
                  ),
                  const SizedBox(height: OrSpacing.x1),
                  // The same preview the arrival side has, for the same reason:
                  // a person choosing how a clip LEAVES is asking what it looks
                  // like, and a row of names cannot answer that. The two rows are
                  // separate widgets because they show two different joins of the
                  // same clip, and one shared preview would redraw whichever was
                  // chosen last.
                  TransitionPreview(
                    key: const ValueKey('transition-out-preview'),
                    kind: _transitionOutWireName,
                    loadFrame: _loadTransitionFrame,
                  ),
                  const SizedBox(height: OrSpacing.x3),
                  if (widget.gateway != null &&
                      widget.session != null &&
                      widget.project != null &&
                      widget.clip != null &&
                      widget.trackId != null &&
                      widget.clipId != null)
                    ClipAnimationPanel(
                      gateway: widget.gateway!,
                      session: widget.session!,
                      project: widget.project!,
                      trackId: widget.trackId!,
                      clipId: widget.clipId!,
                      clipStart: widget.clip!.timelineStart,
                      clipDuration: widget.clip!.timelineDuration,
                      playhead: widget.playhead,
                      staticSettings: _readSettings(),
                      enabled: !widget.trackLocked && !widget.busy,
                    ),
                  if (_showsClipAudio) ...[
                    const SizedBox(height: OrSpacing.x3),
                    ..._audioFieldWidgets(),
                  ],
                ],
              ),
            ),
          if (canEdit && !_loading) _inspectorFooter(),
        ],
      ),
    );
  }
}

/// The three screen colours a key is most often set to.
///
/// They are quick swatches; the custom colour field above them handles a lit or
/// off-standard screen without falling back to the CLI.
class _KeySwatches extends StatelessWidget {
  const _KeySwatches();

  @override
  Widget build(BuildContext context) {
    final state = context.findAncestorStateOfType<_EditorInspectorPanelState>();
    if (state == null) return const SizedBox.shrink();
    return Row(
      children: [
        for (final (label, colour) in const [
          ('green', Color(0xFF20FF20)),
          ('blue', Color(0xFF2020FF)),
          ('red', Color(0xFFFF2020)),
        ])
          Padding(
            padding: const EdgeInsets.only(right: OrSpacing.x1),
            child: GestureDetector(
              key: ValueKey('inspector-key-swatch-$label'),
              onTap: () => state.setKeyColour(
                (colour.r * 255).round(),
                (colour.g * 255).round(),
                (colour.b * 255).round(),
              ),
              child: Container(
                width: 18,
                height: 18,
                decoration: BoxDecoration(
                  color: colour,
                  borderRadius: BorderRadius.circular(3),
                  border: Border.all(color: OrColors.border),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// The key one transition chip carries: `none`, `cross`, `black`, then the Dart
/// enum's own name in lower case so a scenario can address it.
///
/// NOT the engine's wire name — that is `transitionWireName` in
/// `project/project_gateway.dart`, and this key is a control's address rather than a
/// stored value. The two were documented as one thing, which is how the second table
/// came to exist.
String _transitionPresetKey(ProjectTimelineTransition transition) =>
    switch (transition) {
      ProjectTimelineTransition.none => 'none',
      ProjectTimelineTransition.crossDissolve => 'cross',
      ProjectTimelineTransition.fadeThroughBlack => 'black',
      _ => transition.name.toLowerCase(),
    };

const _curveFieldKeys = [
  'curve_master',
  'curve_red',
  'curve_green',
  'curve_blue',
];

const _visualFieldKeys = [
  'x',
  'y',
  'scale_x',
  'scale_y',
  'rotation',
  'anchor_x',
  'anchor_y',
  'crop_left',
  'crop_top',
  'crop_right',
  'crop_bottom',
  'opacity',
  'brightness',
  'contrast',
  'saturation',
  'blur',
  'exposure',
  'temperature',
  'tint',
  'vibrance',
  'vignette',
  'sharpen_amount',
  'sharpen_radius',
  'posterize_levels',
  'hue_rotate',
  'motion_blur_distance',
  'motion_blur_angle',
  'spin_blur_sweep',
  'zoom_blur_amount',
  'glow_radius',
  'glow_amount',
  'grain_amount',
  'grain_size',
  'shadow_lift',
  'highlight_recover',
  'clarity_amount',
  'clarity_radius',
  'pixelate_size',
  'glitch_distance',
  'glitch_band',
  'edge_detect_amount',
  'sketch_amount',
  'vhs_chroma',
  'vhs_scanlines',
  'transition_in_kind',
  'transition_out_kind',
  'mask_centre_x',
  'mask_centre_y',
  'mask_width',
  'mask_height',
  'mask_rotation',
  'mask_feather',
  ..._cornerPinFieldKeys,
  'key_similarity',
  'key_smoothness',
  'key_spill',
];

/// The eight corner fields, clockwise from the top left, each an x then a y.
///
/// Declared as a flat list because that is the order the panel draws them and
/// the order [values] is read in.
const _cornerPinFieldKeys = [
  'corner_pin_top_left_x',
  'corner_pin_top_left_y',
  'corner_pin_top_right_x',
  'corner_pin_top_right_y',
  'corner_pin_bottom_right_x',
  'corner_pin_bottom_right_y',
  'corner_pin_bottom_left_x',
  'corner_pin_bottom_left_y',
];

const _visualTimeFieldKeys = [
  'transition_in_duration',
  'transition_out_duration',
];

const _audioFieldKeys = [
  'gain_db',
  'pan_percent',
  'fade_in',
  'fade_out',
  'noise_reduction_db',
];

/// A horizontal toolbar that makes its overflow visible.
///
/// The timeline actions do not fit beside the viewer at every desktop width.
/// A bare `SingleChildScrollView` hid the rightmost actions with no affordance:
/// measured 2026-10-20 at 1280x800, "Export Captions" and "Add Caption" were
/// off-screen. A persistent scrollbar keeps the remaining actions discoverable
/// and draggable with a pointer.
/// Draws one colour wheel: a tinted disc, the two axis lines and the handle.
///
/// A painter rather than an image, because the wheel has to show its own state —
/// where the handle is — and an image cannot. The tint is drawn as two crossed
/// gradients rather than a hue ring: the control is two axes, so a ring would
/// promise a circular travel it does not have. What a person sees is exactly the
/// range the engine accepts, and the handle cannot leave the disc because the
/// gesture clamps it in the same way.
class _WheelPainter extends CustomPainter {
  const _WheelPainter({required this.handle, required this.enabled});

  final Offset handle;
  final bool enabled;

  @override
  void paint(Canvas canvas, Size size) {
    final centre = size.center(Offset.zero);
    final radius = size.shortestSide / 2;
    final disc = Path()
      ..addOval(Rect.fromCircle(center: centre, radius: radius));
    canvas.save();
    canvas.clipPath(disc);
    // Blue on the left to amber on the right, then green down to magenta across,
    // painted over one another so a corner reads as the mixture it produces.
    canvas.drawRect(
      Rect.fromCircle(center: centre, radius: radius),
      Paint()
        ..shader = LinearGradient(
          colors: [
            const Color(0xFF2F6FDB).withValues(alpha: enabled ? 0.55 : 0.25),
            const Color(0xFF8A8A8A).withValues(alpha: 0.12),
            const Color(0xFFE0A22F).withValues(alpha: enabled ? 0.55 : 0.25),
          ],
        ).createShader(Rect.fromCircle(center: centre, radius: radius)),
    );
    canvas.drawRect(
      Rect.fromCircle(center: centre, radius: radius),
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            const Color(0xFF3FBF6F).withValues(alpha: enabled ? 0.45 : 0.2),
            const Color(0x00000000),
            const Color(0xFFBF3FBF).withValues(alpha: enabled ? 0.45 : 0.2),
          ],
        ).createShader(Rect.fromCircle(center: centre, radius: radius)),
    );
    canvas.restore();
    canvas.drawCircle(
      centre,
      radius,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..color = OrColors.border,
    );
    final axis = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1
      ..color = OrColors.border.withValues(alpha: 0.6);
    canvas.drawLine(
      Offset(centre.dx - radius, centre.dy),
      Offset(centre.dx + radius, centre.dy),
      axis,
    );
    canvas.drawLine(
      Offset(centre.dx, centre.dy - radius),
      Offset(centre.dx, centre.dy + radius),
      axis,
    );
    final position = Offset(
      centre.dx + handle.dx * radius,
      centre.dy + handle.dy * radius,
    );
    canvas.drawCircle(
      position,
      5,
      Paint()..color = enabled ? OrColors.selection : OrColors.textMuted,
    );
    canvas.drawCircle(
      position,
      5,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..color = OrColors.surface,
    );
  }

  @override
  bool shouldRepaint(_WheelPainter oldDelegate) =>
      oldDelegate.handle != handle || oldDelegate.enabled != enabled;
}

/// Asks for the name a transition will be saved under.
///
/// Its own dialog rather than a reuse of the look's, because the two stores hold
/// different things and the sentence that explains one would be wrong about the
/// other: a saved transition keeps a kind and an exact length, and nothing about
/// the clip it came from.
/// What a transition save asks for: the name, and the terms the cut came under.
///
/// A transition pulled from a template pack carries a licence exactly as a bought
/// LUT does, so the same question is asked in the same shape — and, as there, the
/// fields start empty rather than prefilled with a reservation the person never
/// chose.
class _TransitionDraft {
  const _TransitionDraft({required this.name, required this.licence});

  final String name;
  final ProjectPresetLicence licence;
}

class _TransitionNameDialog extends StatefulWidget {
  const _TransitionNameDialog();

  @override
  State<_TransitionNameDialog> createState() => _TransitionNameDialogState();
}

class _TransitionNameDialogState extends State<_TransitionNameDialog> {
  final TextEditingController _controller = TextEditingController();
  final TextEditingController _licence = TextEditingController();
  final TextEditingController _author = TextEditingController();
  final TextEditingController _source = TextEditingController();
  bool _showTerms = false;

  @override
  void dispose() {
    _controller.dispose();
    _licence.dispose();
    _author.dispose();
    _source.dispose();
    super.dispose();
  }

  _TransitionDraft _draft() => _TransitionDraft(
    name: _controller.text.trim(),
    licence: ProjectPresetLicence(
      licence: _licence.text.trim(),
      author: _author.text.trim(),
      source: _source.text.trim(),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final value = _controller.text.trim();
    return AlertDialog(
      key: const ValueKey('transition-preset-name'),
      title: const Text('Save this transition'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'A saved transition keeps its kind and its exact length. It does not keep which clip it came from, so applying it to another cut gives that cut the same transition.',
            ),
            const SizedBox(height: 12),
            TextField(
              key: const ValueKey('transition-preset-name-field'),
              controller: _controller,
              autofocus: true,
              onChanged: (_) => setState(() {}),
              onSubmitted: (text) {
                final trimmed = text.trim();
                if (trimmed.isNotEmpty) Navigator.of(context).pop(_draft());
              },
              decoration: const InputDecoration(
                labelText: 'Name',
                hintText: 'Whip third',
              ),
            ),
            const SizedBox(height: 8),
            TextButton.icon(
              key: const ValueKey('transition-preset-terms-toggle'),
              onPressed: () => setState(() => _showTerms = !_showTerms),
              icon: Icon(
                _showTerms ? Icons.expand_less : Icons.expand_more,
                size: 14,
              ),
              label: Text(
                _showTerms
                    ? 'Hide where it came from'
                    : 'Where did it come from?',
                style: const TextStyle(fontSize: 12),
              ),
            ),
            if (_showTerms) ...[
              TextField(
                key: const ValueKey('transition-preset-licence-field'),
                controller: _licence,
                onChanged: (_) => setState(() {}),
                decoration: const InputDecoration(
                  labelText: 'Licence',
                  hintText: 'CC BY 4.0',
                  helperText: 'Leave empty when it is your own cut. A licence you type here is what a shipped video honours.',
                ),
              ),
              TextField(
                key: const ValueKey('transition-preset-author-field'),
                controller: _author,
                decoration: const InputDecoration(
                  labelText: 'Author',
                  hintText: 'Sam Rivera',
                ),
              ),
              TextField(
                key: const ValueKey('transition-preset-source-field'),
                controller: _source,
                decoration: const InputDecoration(
                  labelText: 'Taken from',
                  hintText: 'Template Pack vol. 2',
                ),
              ),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('transition-preset-name-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('transition-preset-name-save'),
          onPressed: value.isEmpty
              ? null
              : () => Navigator.of(context).pop(_draft()),
          child: const Text('Save'),
        ),
      ],
    );
  }
}
