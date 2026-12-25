import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:web/web.dart' as web;

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import 'record_voice_dialog.dart';

/// Records one take with the browser microphone and returns its encoded audio.
///
/// The browser records what its MediaRecorder supports (WebM/Opus on Chromium,
/// Ogg/Opus on Firefox, MP4/AAC on Safari). The bytes are the take: the audio
/// flow uploads them beside the project and lets the host import and place
/// them through the same path a window recording uses.
Future<VoiceRecording?> showBrowserRecordVoiceDialog(BuildContext context) =>
    showDialog<VoiceRecording>(
      context: context,
      barrierDismissible: false,
      builder: (context) => const _BrowserRecordVoiceDialog(),
    );

class _BrowserRecordVoiceDialog extends StatefulWidget {
  const _BrowserRecordVoiceDialog();

  @override
  State<_BrowserRecordVoiceDialog> createState() =>
      _BrowserRecordVoiceDialogState();
}

class _BrowserRecordVoiceDialogState extends State<_BrowserRecordVoiceDialog> {
  final Stopwatch _watch = Stopwatch();
  Timer? _ticker;
  web.MediaStream? _stream;
  web.MediaRecorder? _recorder;
  web.Blob? _take;
  Uint8List? _bytes;
  String? _fileName;
  int? _durationMs;
  bool _recording = false;
  bool _busy = false;
  String? _error;
  String? _notice;
  String? _objectUrl;
  web.HTMLAudioElement? _player;

  @override
  void dispose() {
    _ticker?.cancel();
    _watch.stop();
    _stopPlayback();
    _releaseMicrophone();
    super.dispose();
  }

  void _releaseMicrophone() {
    final stream = _stream;
    _stream = null;
    if (stream == null) return;
    for (final track in stream.getTracks().toDart) {
      track.stop();
    }
  }

  void _stopPlayback() {
    _player?.pause();
    _player = null;
    final url = _objectUrl;
    if (url != null) {
      _objectUrl = null;
      web.URL.revokeObjectURL(url);
    }
  }

  String _describeError(Object error) {
    final name = error.toString();
    if (name.contains('NotAllowedError') ||
        name.contains('PermissionDeniedError')) {
      return 'Microphone access was not granted. Allow it in the browser and '
          'try again.';
    }
    if (name.contains('NotFoundError') ||
        name.contains('DevicesNotFoundError')) {
      return 'No microphone was found. Connect one and try again.';
    }
    if (name.contains('NotReadableError')) {
      return 'The microphone is busy in another application.';
    }
    if (name.contains('SecurityError')) {
      return 'The browser refused microphone access on this page.';
    }
    return 'The microphone could not start recording.';
  }

  String _fileNameFor(String? mimeType, int nowMs) {
    final extension = switch (mimeType) {
      String value when value.startsWith('audio/ogg') => 'ogg',
      String value when value.startsWith('audio/mp4') => 'm4a',
      _ => 'webm',
    };
    return 'browser-voice-$nowMs.$extension';
  }

  Future<void> _start() async {
    setState(() {
      _busy = true;
      _error = null;
      _notice = null;
      _bytes = null;
      _fileName = null;
      _take = null;
      _durationMs = null;
    });
    _stopPlayback();
    try {
      final stream = await web.window.navigator.mediaDevices
          .getUserMedia(web.MediaStreamConstraints(audio: true.toJS))
          .toDart;
      if (!mounted) {
        for (final track in stream.getTracks().toDart) {
          track.stop();
        }
        return;
      }
      const candidates = <String>[
        'audio/webm;codecs=opus',
        'audio/webm',
        'audio/ogg;codecs=opus',
        'audio/ogg',
        'audio/mp4;codecs=mp4a.40.2',
        'audio/mp4',
      ];
      String? mimeType;
      for (final candidate in candidates) {
        if (web.MediaRecorder.isTypeSupported(candidate)) {
          mimeType = candidate;
          break;
        }
      }
      final recorder = mimeType == null
          ? web.MediaRecorder(stream)
          : web.MediaRecorder(
              stream,
              web.MediaRecorderOptions(mimeType: mimeType),
            );
      recorder.ondataavailable = ((web.BlobEvent event) {
        _take = event.data;
      }).toJS;
      recorder.onerror = ((web.Event event) {
        _ticker?.cancel();
        _watch.stop();
        _releaseMicrophone();
        if (mounted) {
          setState(() {
            _recording = false;
            _busy = false;
            _error = 'The browser stopped the recording.';
          });
        }
      }).toJS;
      recorder.onstop = ((web.Event event) {
        unawaited(_finishTake(mimeType));
      }).toJS;
      _stream = stream;
      _recorder = recorder;
      _take = null;
      _watch
        ..reset()
        ..start();
      _ticker?.cancel();
      _ticker = Timer.periodic(const Duration(milliseconds: 200), (_) {
        if (mounted) setState(() {});
      });
      recorder.start();
      if (mounted) {
        setState(() {
          _recording = true;
          _busy = false;
        });
      }
    } catch (error) {
      _ticker?.cancel();
      _watch.stop();
      _releaseMicrophone();
      if (mounted) {
        setState(() {
          _recording = false;
          _busy = false;
          _error = _describeError(error);
        });
      }
    }
  }

  Future<void> _finishTake(String? mimeType) async {
    _ticker?.cancel();
    _watch.stop();
    _releaseMicrophone();
    final blob = _take;
    if (blob == null) {
      if (mounted) {
        setState(() {
          _recording = false;
          _busy = false;
          _error = 'The browser returned no audio for this take.';
        });
      }
      return;
    }
    try {
      final buffer = await blob.arrayBuffer().toDart;
      final bytes = buffer.toDart.asUint8List();
      final nowMs = DateTime.now().millisecondsSinceEpoch;
      final durationMs = _watch.elapsedMilliseconds;
      if (!mounted) return;
      setState(() {
        _recording = false;
        _busy = false;
        _bytes = bytes;
        _durationMs = durationMs;
        _fileName = _fileNameFor(mimeType, nowMs);
        if (bytes.isEmpty) {
          _error = 'The browser returned an empty recording.';
        }
      });
    } catch (_) {
      if (mounted) {
        setState(() {
          _recording = false;
          _busy = false;
          _error = 'The recording could not be read from the browser.';
        });
      }
    }
  }

  Future<void> _stop() async {
    if (!_recording || _busy) return;
    setState(() {
      _busy = true;
      _error = null;
      _notice = null;
    });
    _ticker?.cancel();
    _watch.stop();
    final recorder = _recorder;
    if (recorder == null) {
      _releaseMicrophone();
      setState(() {
        _recording = false;
        _busy = false;
      });
      return;
    }
    recorder.stop();
  }

  /// An explicit Cancel must respect the running take too: `Navigator.pop`
  /// bypasses PopScope, which only guards system backs.
  void _requestClose() {
    if (_recording) {
      setState(() => _notice = 'Stop the take before closing.');
      return;
    }
    Navigator.of(context).pop();
  }

  Future<void> _play() async {
    final blob = _take;
    if (blob == null || _recording || _busy) return;
    try {
      _stopPlayback();
      final url = web.URL.createObjectURL(blob);
      final player = web.HTMLAudioElement()..src = url;
      _objectUrl = url;
      _player = player;
      await player.play().toDart;
    } catch (_) {
      if (mounted) setState(() => _error = 'The preview could not play.');
    }
  }

  String get _elapsed {
    final ms = _watch.elapsedMilliseconds;
    final seconds = ms ~/ 1000;
    return '${(seconds ~/ 60).toString().padLeft(2, '0')}:'
        '${(seconds % 60).toString().padLeft(2, '0')}';
  }

  @override
  Widget build(BuildContext context) {
    final bytes = _bytes;
    final canUse =
        bytes != null &&
        !_recording &&
        !_busy &&
        (_durationMs ?? 0) > 0 &&
        bytes.isNotEmpty;
    return PopScope(
      canPop: !_recording,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        setState(() => _notice = 'Stop the take before closing.');
      },
      child: AlertDialog(
        scrollable: true,
        title: const Text('Record voice'),
        content: SizedBox(
          width: OrDialogSizes.width(context, 520),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                'Records one take from the browser microphone. The take is '
                'uploaded to the host and imported as ordinary audio.',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              Text(
                _recording ? 'Recording  $_elapsed' : 'Duration  $_elapsed',
                key: const ValueKey('record-voice-time'),
                textAlign: TextAlign.center,
                style: const TextStyle(
                  fontSize: 24,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              Wrap(
                alignment: WrapAlignment.center,
                spacing: OrSpacing.x2,
                runSpacing: OrSpacing.x1,
                children: [
                  FilledButton.icon(
                    key: const ValueKey('record-voice-toggle'),
                    onPressed: _busy
                        ? null
                        : _recording
                        ? _stop
                        : _start,
                    icon: Icon(_recording ? Icons.stop : Icons.mic, size: 18),
                    label: Text(_recording ? 'Stop' : 'Start recording'),
                  ),
                  if (_bytes != null && !_recording)
                    OutlinedButton.icon(
                      key: const ValueKey('record-voice-play'),
                      onPressed: _busy ? null : _play,
                      icon: const Icon(Icons.play_arrow, size: 18),
                      label: const Text('Play'),
                    ),
                ],
              ),
              if (_notice != null) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  _notice!,
                  key: const ValueKey('record-voice-notice'),
                  style: TextStyle(
                    color: OrColors.success,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
              if (_error != null) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  _error!,
                  key: const ValueKey('record-voice-error'),
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ],
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: _busy ? null : _requestClose,
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('record-voice-use'),
            onPressed: canUse
                ? () => Navigator.of(context).pop(
                    VoiceRecording(
                      durationMs: _durationMs ?? 0,
                      bytes: bytes,
                      fileName: _fileName,
                    ),
                  )
                : null,
            child: const Text('Add to timeline'),
          ),
        ],
      ),
    );
  }
}
