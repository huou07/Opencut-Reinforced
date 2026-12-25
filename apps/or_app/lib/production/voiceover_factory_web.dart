import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

import 'voiceover_service.dart';

VoiceoverService createVoiceoverService() => WebVoiceoverService();

/// Narration spoken by the host process that owns the project.
///
/// The browser has no `espeak-ng`, no audio output for a host program and no
/// host-visible folder. This implementation therefore asks `/api/tts/*` and
/// returns the real host WAV paths; `VoiceoverApplier` then imports those files
/// through the ordinary project commands, exactly as the window does.
class WebVoiceoverService extends VoiceoverService {
  @override
  Future<Directory> outputDirectory() async => Directory('/voiceover');

  @override
  Future<List<VoiceOption>> listVoices() async {
    final answer = await _getJson('/api/tts/voices');
    final raw = answer['voices'];
    if (raw is! List) {
      throw const VoiceoverException(
        'The host did not report its installed voices.',
      );
    }
    final voices = <VoiceOption>[];
    for (final item in raw) {
      if (item is! Map<String, Object?>) continue;
      final name = item['name'];
      final locale = item['locale'];
      if (name is String && name.isNotEmpty && locale is String) {
        voices.add(VoiceOption(name: name, locale: locale));
      }
    }
    if (voices.isEmpty) {
      throw const VoiceoverException(
        'The host reported no installed local voices.',
      );
    }
    return voices;
  }

  @override
  Future<List<VoiceoverLine>> synthesize({
    required List<String> lines,
    required String voice,
    required int rate,
    required int gapMs,
    required Directory directory,
    void Function(int completed, int total)? onProgress,
  }) async {
    if (lines.isEmpty) {
      throw const VoiceoverException('Write at least one narration line.');
    }
    final answer = await _postJson('/api/tts/synthesize', {
      'lines': lines,
      'voice': voice,
      'rate': rate,
      'gap_ms': gapMs,
    });
    final raw = answer['lines'];
    if (raw is! List) {
      throw const VoiceoverException(
        'The host did not return the generated narration.',
      );
    }
    final result = <VoiceoverLine>[];
    for (final item in raw) {
      if (item is! Map<String, Object?>) continue;
      final text = item['text'];
      final path = item['path'];
      final start = item['start_ms'];
      final end = item['end_ms'];
      final index = item['index'];
      if (text is! String || path is! String || start is! int || end is! int) {
        continue;
      }
      result.add(
        VoiceoverLine(
          index: index is int ? index : result.length + 1,
          text: text,
          caption: item['caption'] is String
              ? item['caption']! as String
              : text,
          path: path,
          startMs: start,
          endMs: end,
        ),
      );
    }
    if (result.isEmpty) {
      throw const VoiceoverException('The host generated no narration line.');
    }
    onProgress?.call(result.length, lines.length);
    return result;
  }

  @override
  Future<File> preview({
    required String voice,
    required String text,
    required Directory directory,
    int rate = 180,
  }) async {
    if (text.trim().isEmpty) {
      throw const VoiceoverException('Nothing to preview.');
    }
    final response = await web.window
        .fetch(
          '/api/tts/preview'.toJS,
          web.RequestInit(
            method: 'POST',
            headers:
                {'content-type': 'application/json'}.jsify() as web.HeadersInit,
            body: jsonEncode({'text': text, 'voice': voice, 'rate': rate}).toJS,
          ),
        )
        .toDart;
    final buffer = await response.arrayBuffer().toDart;
    final bytes = buffer.toDart.asUint8List();
    if (!response.ok) {
      var message = 'the host refused to speak the preview';
      try {
        final decoded = jsonDecode(utf8.decode(bytes));
        if (decoded is Map<String, Object?> && decoded['message'] is String) {
          message = decoded['message']! as String;
        }
      } catch (_) {}
      throw VoiceoverException(message);
    }
    if (bytes.isEmpty) {
      throw const VoiceoverException('The host returned an empty preview.');
    }
    await _playWav(bytes);
    return File('/voiceover/preview.wav');
  }

  Future<void> _playWav(Uint8List bytes) async {
    final blob = web.Blob(
      [bytes.toJS].toJS,
      web.BlobPropertyBag(type: 'audio/wav'),
    );
    final url = web.URL.createObjectURL(blob);
    final audio = web.HTMLAudioElement()..src = url;
    try {
      await audio.play().toDart;
    } catch (_) {
      // The browser's autoplay policy may refuse a sample while the click is
      // not the last gesture. The host still generated and the person can
      // press preview again; the generation result is unaffected.
    }
    Future<void>.delayed(const Duration(seconds: 60), () {
      web.URL.revokeObjectURL(url);
      audio.remove();
    });
  }

  Future<Map<String, Object?>> _getJson(String path) async {
    final response = await web.window
        .fetch(path.toJS, web.RequestInit(method: 'GET'))
        .toDart;
    final text = (await response.text().toDart).toDart;
    return _decode(response, text, path);
  }

  Future<Map<String, Object?>> _postJson(
    String path,
    Map<String, Object?> body,
  ) async {
    final response = await web.window
        .fetch(
          path.toJS,
          web.RequestInit(
            method: 'POST',
            headers:
                {'content-type': 'application/json'}.jsify() as web.HeadersInit,
            body: jsonEncode(body).toJS,
          ),
        )
        .toDart;
    final text = (await response.text().toDart).toDart;
    return _decode(response, text, path);
  }

  Map<String, Object?> _decode(
    web.Response response,
    String text,
    String path,
  ) {
    Map<String, Object?> decoded = const {};
    if (text.isNotEmpty) {
      try {
        final value = jsonDecode(text);
        if (value is Map<String, Object?>) decoded = value;
      } catch (_) {}
    }
    if (!response.ok) {
      final message = decoded['message'];
      throw VoiceoverException(
        message is String ? message : 'the host refused $path',
      );
    }
    return decoded;
  }
}
