import 'dart:js_interop';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;

import 'preview_still_image.dart';

Widget buildPreviewStillImage({
  Key? key,
  required ValueListenable<PreviewStillFrame?> bytes,
  required Widget placeholder,
  required Widget Function(Uint8List bytes) imageBuilder,
  ValueChanged<String>? onFrameDisplayed,
}) => _BrowserStillImage(
  key: key,
  bytes: bytes,
  placeholder: placeholder,
  onFrameDisplayed: onFrameDisplayed,
);

class _BrowserStillImage extends StatefulWidget {
  const _BrowserStillImage({
    super.key,
    required this.bytes,
    required this.placeholder,
    this.onFrameDisplayed,
  });

  final ValueListenable<PreviewStillFrame?> bytes;
  final Widget placeholder;
  final ValueChanged<String>? onFrameDisplayed;

  @override
  State<_BrowserStillImage> createState() => _BrowserStillImageState();
}

class _BrowserStillImageState extends State<_BrowserStillImage> {
  web.HTMLImageElement? _image;
  String? _objectUrl;
  String? _requestedKey;
  String? _displayedKey;
  late final Widget _view;

  @override
  void initState() {
    super.initState();
    widget.bytes.addListener(_sync);
    _view = HtmlElementView.fromTagName(
      tagName: 'img',
      isVisible: true,
      hitTestBehavior: PlatformViewHitTestBehavior.transparent,
      onElementCreated: _onElementCreated,
    );
  }

  @override
  void didUpdateWidget(covariant _BrowserStillImage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.bytes, widget.bytes)) {
      oldWidget.bytes.removeListener(_sync);
      widget.bytes.addListener(_sync);
      _sync();
    }
  }

  void _onElementCreated(Object element) {
    final image = element as web.HTMLImageElement;
    _image = image;
    final style = image.style;
    style.width = '100%';
    style.height = '100%';
    style.objectFit = 'contain';
    style.display = 'none';
    style.pointerEvents = 'none';
    style.backgroundColor = '#0F0F10';
    image.alt = '';
    image.onerror = ((web.Event _) {
      image.style.display = 'none';
    }).toJS;
    image.onload = ((web.Event _) {
      final key = _requestedKey;
      final url = _objectUrl;
      if (!mounted || key == null || url == null || image.src != url) return;
      web.window.requestAnimationFrame(
        ((JSNumber _) {
          if (!mounted) return;
          final current = widget.bytes.value;
          if (current == null || current.key != key || _objectUrl != url) {
            return;
          }
          if (_displayedKey == key) return;
          _displayedKey = key;
          widget.onFrameDisplayed?.call(key);
        }).toJS,
      );
    }).toJS;
    _sync();
  }

  void _sync() {
    final image = _image;
    if (image == null) return;
    final frame = widget.bytes.value;
    final bytes = frame?.bytes;
    if (frame?.image != null) {
      _requestedKey = null;
      image.style.display = 'none';
      image.removeAttribute('src');
      final old = _objectUrl;
      _objectUrl = null;
      if (old != null) web.URL.revokeObjectURL(old);
      return;
    }
    if (bytes == null || bytes.isEmpty) {
      _requestedKey = null;
      _displayedKey = null;
      image.style.display = 'none';
      image.removeAttribute('src');
      final old = _objectUrl;
      _objectUrl = null;
      if (old != null) web.URL.revokeObjectURL(old);
      return;
    }
    _requestedKey = frame!.key;
    final mime = bytes.length >= 2 && bytes[0] == 0x89 && bytes[1] == 0x50
        ? 'image/png'
        : 'image/jpeg';
    final old = _objectUrl;
    final blob = web.Blob([bytes.toJS].toJS, web.BlobPropertyBag(type: mime));
    final url = web.URL.createObjectURL(blob);
    _objectUrl = url;
    image.src = url;
    image.style.display = 'block';
    if (old != null) web.URL.revokeObjectURL(old);
  }

  @override
  void dispose() {
    widget.bytes.removeListener(_sync);
    final old = _objectUrl;
    _objectUrl = null;
    if (old != null) web.URL.revokeObjectURL(old);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      ValueListenableBuilder<PreviewStillFrame?>(
        valueListenable: widget.bytes,
        builder: (context, frame, _) {
          final decoded = frame?.image;
          return Stack(
            fit: StackFit.expand,
            children: [
              IgnorePointer(child: widget.placeholder),
              if (decoded != null)
                RawImage(
                  image: decoded,
                  fit: BoxFit.contain,
                  filterQuality: FilterQuality.medium,
                )
              else
                _view,
            ],
          );
        },
      );
}
