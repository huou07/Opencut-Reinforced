import 'web_audio_quality_base.dart';
import 'web_audio_quality_stub.dart'
    if (dart.library.js_interop) 'web_audio_quality_web.dart'
    as implementation;

export 'web_audio_quality_base.dart';

WebAudioQuality webAudioQuality() => implementation.webAudioQuality();
