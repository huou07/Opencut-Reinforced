import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/gif_conversion.dart';

/// Asks how one GIF should become an ordinary video instead of importing the
/// unsupported GIF directly. Returns null when the person cancels.
Future<GifConvertOptions?> showGifConvertDialog(
  BuildContext context, {
  required String name,
  required GifInfo info,
}) {
  return showDialog<GifConvertOptions>(
    context: context,
    builder: (_) => _GifConvertDialog(name: name, info: info),
  );
}

class _GifConvertDialog extends StatefulWidget {
  const _GifConvertDialog({required this.name, required this.info});

  final String name;
  final GifInfo info;

  @override
  State<_GifConvertDialog> createState() => _GifConvertDialogState();
}

class _GifConvertDialogState extends State<_GifConvertDialog> {
  late final TextEditingController _width = TextEditingController(
    text: '${widget.info.width}',
  );
  late final TextEditingController _height = TextEditingController(
    text: '${widget.info.height}',
  );
  late final TextEditingController _fps = TextEditingController(
    text: '${_defaultFps()}',
  );
  GifOutputFormat _format = GifOutputFormat.auto;
  int _loops = 1;
  int _background = 0;
  String? _error;

  int _defaultFps() {
    final frames = widget.info.frames;
    final seconds = widget.info.durationSeconds;
    if (frames <= 0 || seconds <= 0) return 25;
    return ((frames / seconds).round()).clamp(1, 60);
  }

  @override
  void dispose() {
    _width.dispose();
    _height.dispose();
    _fps.dispose();
    super.dispose();
  }

  bool get _willPreserveAlpha =>
      widget.info.hasTransparency &&
      (_format == GifOutputFormat.auto ||
          (_format == GifOutputFormat.webm && widget.info.webmAlphaSupported) ||
          (_format == GifOutputFormat.matroska &&
              widget.info.matroskaAlphaSupported));

  String? _alphaNote() {
    if (!widget.info.hasTransparency) return null;
    if (_willPreserveAlpha) {
      if (_format == GifOutputFormat.auto) {
        return 'This GIF has transparency. The conversion keeps it in an '
            'alpha-capable format (lossless Matroska or WebM) when supported; '
            'otherwise it is flattened onto the background.';
      }
      return 'This GIF has transparency and ${_format.label} keeps it.';
    }
    return 'This GIF has transparency, but the selected format cannot store '
        'alpha. Transparent pixels will be flattened onto the background color '
        'and transparency will be lost.';
  }

  int? _positive(TextEditingController controller) {
    final value = int.tryParse(controller.text.trim());
    if (value == null || value <= 0) return null;
    return value;
  }

  void _submit() {
    final width = _positive(_width);
    final height = _positive(_height);
    final fps = _positive(_fps);
    if (width == null || height == null) {
      setState(
        () => _error = 'Width and height must be positive whole numbers.',
      );
      return;
    }
    if (width > 8192 || height > 8192 || width * height > 16_000_000) {
      setState(() => _error = 'The output resolution is too large.');
      return;
    }
    if (fps == null || fps > 120) {
      setState(() => _error = 'The frame rate must be between 1 and 120.');
      return;
    }
    if (_format == GifOutputFormat.webm && !widget.info.webmAlphaSupported) {
      setState(() => _error = 'This build cannot encode WebM video.');
      return;
    }
    if (_format == GifOutputFormat.matroska &&
        !widget.info.matroskaAlphaSupported) {
      setState(() => _error = 'This build cannot encode lossless Matroska.');
      return;
    }
    final backgrounds = const [
      [0, 0, 0],
      [255, 255, 255],
      [32, 32, 32],
    ];
    Navigator.of(context).pop(
      GifConvertOptions(
        width: width,
        height: height,
        fps: fps,
        loops: _loops,
        format: _format,
        backgroundRgb: backgrounds[_background],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final info = widget.info;
    final alphaNote = _alphaNote();
    final loopLabel = info.loopInfinite
        ? 'GIF metadata (infinite loop → plays once)'
        : info.loopCount > 0
        ? 'GIF metadata (${info.loopCount + 1} plays)'
        : 'GIF metadata (plays once)';
    return AlertDialog(
      key: const ValueKey('gif-convert-dialog'),
      title: const Text('Convert GIF to video'),
      content: SizedBox(
        width: 460,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                widget.name,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: OrSpacing.x1),
              Text(
                '${info.width}×${info.height} · ${info.frames} frames · '
                '${info.durationSeconds.toStringAsFixed(2)} s'
                '${info.hasTransparency ? ' · transparent' : ''}',
                key: const ValueKey('gif-convert-summary'),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              const Text(
                'Format',
                style: TextStyle(fontWeight: FontWeight.w600),
              ),
              const SizedBox(height: OrSpacing.x1),
              DropdownButtonFormField<GifOutputFormat>(
                key: const ValueKey('gif-convert-format'),
                initialValue: _format,
                isExpanded: true,
                items: [
                  for (final format in GifOutputFormat.values)
                    DropdownMenuItem(
                      value: format,
                      enabled: format == GifOutputFormat.webm
                          ? info.webmAlphaSupported
                          : format == GifOutputFormat.matroska
                          ? info.matroskaAlphaSupported
                          : true,
                      child: Text(format.label),
                    ),
                ],
                onChanged: (value) =>
                    setState(() => _format = value ?? _format),
              ),
              if (alphaNote != null) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  alphaNote,
                  key: const ValueKey('gif-convert-transparency-note'),
                  style: TextStyle(
                    color: _willPreserveAlpha
                        ? OrColors.textMuted
                        : OrColors.warning,
                    fontSize: OrType.tinySize,
                    height: 1.35,
                  ),
                ),
              ],
              if (info.hasTransparency && !_willPreserveAlpha) ...[
                const SizedBox(height: OrSpacing.x2),
                const Text(
                  'Flatten onto',
                  style: TextStyle(fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: OrSpacing.x1),
                Wrap(
                  spacing: OrSpacing.x1,
                  children: [
                    for (final (index, label) in const [
                      (0, 'Black'),
                      (1, 'White'),
                      (2, 'Dark grey'),
                    ])
                      ChoiceChip(
                        key: ValueKey('gif-convert-background-$index'),
                        label: Text(label),
                        selected: _background == index,
                        onSelected: (_) => setState(() => _background = index),
                      ),
                  ],
                ),
              ],
              const SizedBox(height: OrSpacing.x3),
              Row(
                children: [
                  Expanded(
                    child: TextField(
                      key: const ValueKey('gif-convert-width'),
                      controller: _width,
                      keyboardType: TextInputType.number,
                      inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                      decoration: const InputDecoration(
                        labelText: 'Width',
                        isDense: true,
                      ),
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x2),
                  Expanded(
                    child: TextField(
                      key: const ValueKey('gif-convert-height'),
                      controller: _height,
                      keyboardType: TextInputType.number,
                      inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                      decoration: const InputDecoration(
                        labelText: 'Height',
                        isDense: true,
                      ),
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x2),
                  Expanded(
                    child: TextField(
                      key: const ValueKey('gif-convert-fps'),
                      controller: _fps,
                      keyboardType: TextInputType.number,
                      inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                      decoration: const InputDecoration(
                        labelText: 'FPS',
                        isDense: true,
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: OrSpacing.x3),
              const Text(
                'Looping',
                style: TextStyle(fontWeight: FontWeight.w600),
              ),
              const SizedBox(height: OrSpacing.x1),
              DropdownButtonFormField<int>(
                key: const ValueKey('gif-convert-loops'),
                initialValue: _loops,
                isExpanded: true,
                items: [
                  const DropdownMenuItem(value: 1, child: Text('Play once')),
                  const DropdownMenuItem(value: 2, child: Text('Play twice')),
                  const DropdownMenuItem(value: 3, child: Text('Play 3 times')),
                  DropdownMenuItem(value: 0, child: Text(loopLabel)),
                ],
                onChanged: (value) => setState(() => _loops = value ?? 1),
              ),
              if (_loops == 0 && info.loopInfinite) ...[
                const SizedBox(height: OrSpacing.x1),
                const Text(
                  'A video file has a finite length, so an infinite GIF loop '
                  'plays once unless you choose a play count.',
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
              if (_error != null) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  _error!,
                  key: const ValueKey('gif-convert-error'),
                  style: const TextStyle(
                    color: OrColors.danger,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('gif-convert-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('gif-convert-confirm'),
          onPressed: _submit,
          child: const Text('Convert and import'),
        ),
      ],
    );
  }
}
