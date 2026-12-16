import 'voiceover_service.dart';
import 'voiceover_factory_native.dart'
    if (dart.library.js_interop) 'voiceover_factory_web.dart'
    as platform;

/// The narration source for this platform.
///
/// A window can speak with the system program directly. A browser cannot spawn
/// it, so the page asks the host that owns the project to synthesize and returns
/// the host paths the ordinary media import can consume.
VoiceoverService createVoiceoverService() => platform.createVoiceoverService();
