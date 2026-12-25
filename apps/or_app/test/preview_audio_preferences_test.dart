import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/web_audio_quality.dart';
import 'package:or_app/support/web_cache_limit.dart';

void main() {
  test(
    'audio quality tiers carry expected wire, bitrate and window values',
    () {
      expect(RemoteAudioQuality.low.wireName, 'low');
      expect(RemoteAudioQuality.low.bitrateKbps, 24);
      expect(RemoteAudioQuality.low.channels, 1);
      expect(RemoteAudioQuality.low.windowSeconds, 12);
      expect(RemoteAudioQuality.low.estimateLabel, '~180 KB/min');
      expect(RemoteAudioQuality.saver.bitrateKbps, 48);
      expect(RemoteAudioQuality.saver.channels, 2);
      expect(RemoteAudioQuality.saver.windowSeconds, 12);
      expect(RemoteAudioQuality.saver.estimateLabel, '~360 KB/min');
      expect(RemoteAudioQuality.standard.bitrateKbps, 112);
      expect(RemoteAudioQuality.standard.windowSeconds, 6);
      expect(RemoteAudioQuality.off.enabled, isFalse);
      expect(RemoteAudioQuality.off.estimateLabel, 'No audio data');
    },
  );

  test(
    'cache limit accepts only the supported 64/128/256 MB choices',
    () async {
      final limit = webCacheLimit();
      await limit.setLimitMb(128);
      expect(limit.limitMb, 128);
      await limit.setLimitMb(999);
      expect(limit.limitMb, 256);
      await limit.setLimitMb(64);
      expect(limit.limitMb, 64);
      await limit.setLimitMb(null);
      await limit.setLimitMb(256);
      expect(kRemoteCacheLimitChoicesMb, [64, 128, 256]);
    },
  );
}
