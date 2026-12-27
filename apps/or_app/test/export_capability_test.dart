import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/export_capability.dart';
import 'package:or_app/project/export_profile.dart';

void main() {
  group('export capability', () {
    test('10-bit can exist without a hardware 10-bit encoder', () {
      // The Debian host with Intel UHD 770: VAAPI has no 10-bit H.264 profile
      // (libx264 software fallback), but HEVC Main10 runs on hevc_vaapi. The
      // dialog uses `h26410BitHardware` to warn that 10-bit H.264 is CPU-only.
      const capability = ExportCapability(
        h264Encoder: 'h264_vaapi',
        h264Hardware: true,
        mp4Available: true,
        h265Encoder: 'hevc_vaapi',
        h265Available: true,
        h26410Bit: true,
        h26510Bit: true,
        h26410BitHardware: false,
        h26510BitHardware: true,
        preferredProfile: ExportProfile.mp4H264Aac,
      );
      expect(capability.supports10Bit(ExportProfile.mp4H264Aac), isTrue);
      expect(capability.h26410BitHardware, isFalse);
      expect(capability.supports10Bit(ExportProfile.mp4H265Aac), isTrue);
      expect(capability.h26510BitHardware, isTrue);
    });

    test('ProRes is offered only when the build carries it', () {
      const without = ExportCapability(
        mp4Available: true,
        webmAvailable: true,
        losslessAvailable: true,
        preferredProfile: ExportProfile.mp4H264Aac,
      );
      expect(without.supports(ExportProfile.proresMovPcmS16le), isFalse);
      const withProres = ExportCapability(
        mp4Available: true,
        webmAvailable: true,
        losslessAvailable: true,
        proresAvailable: true,
        preferredProfile: ExportProfile.mp4H264Aac,
      );
      expect(withProres.supports(ExportProfile.proresMovPcmS16le), isTrue);
      expect(ExportProfile.proresMovPcmS16le.extension, 'mov');
      expect(ExportProfile.proresMovPcmS16le.wireName, 'prores_mov_pcm_s16le');
    });

    test('names the hardware encoder a macOS package carries', () {
      const capability = ExportCapability(
        h264Encoder: 'h264_videotoolbox',
        h264Hardware: true,
        mp4Available: true,
        webmAvailable: true,
        losslessAvailable: true,
        proresAvailable: true,
        preferredProfile: ExportProfile.mp4H264Aac,
      );

      expect(
        capability.summary,
        'This build exports MP4 (VideoToolbox, hardware), WebM (VP9), '
        'Lossless (FFV1), ProRes (QuickTime).',
      );
      expect(capability.caveat, isEmpty);
      expect(capability.deliveryIsLimited, isFalse);
      for (final profile in [
        ExportProfile.mp4H264Aac,
        ExportProfile.webmVp9Opus,
        ExportProfile.matroskaFfv1PcmS16le,
        ExportProfile.proresMovPcmS16le,
        ExportProfile.wavPcmS16le,
        ExportProfile.pngSequence,
      ]) {
        expect(capability.supports(profile), isTrue);
      }
      expect(capability.supports(ExportProfile.mp4H265Aac), isFalse);
      expect(capability.supports(ExportProfile.webmAv1Opus), isFalse);
      expect(capability.supports(ExportProfile.mp4Av1Aac), isFalse);
    });

    test('a build without H.264 says so and starts on WebM', () {
      const capability = ExportCapability(
        webmAvailable: true,
        losslessAvailable: true,
        preferredProfile: ExportProfile.webmVp9Opus,
      );

      expect(capability.supports(ExportProfile.mp4H264Aac), isFalse);
      expect(capability.preferredProfile, ExportProfile.webmVp9Opus);
      expect(
        capability.summary,
        'This build exports WebM (VP9), Lossless (FFV1).',
      );
      expect(
        capability.caveat,
        'This build has no H.264 encoder, so MP4 is unavailable and new '
        'exports start on WebM.',
      );
      expect(capability.deliveryIsLimited, isFalse);
    });

    test('a lossless-only build warns that delivery files are large', () {
      const capability = ExportCapability(
        losslessAvailable: true,
        preferredProfile: ExportProfile.matroskaFfv1PcmS16le,
      );

      expect(capability.deliveryIsLimited, isTrue);
      expect(
        capability.caveat,
        'This build has no H.264 or VP9 encoder, so exports are lossless '
        'and large. Use a packaged build to export MP4.',
      );
    });

    test('a build with no encoder tells the user to reinstall', () {
      const capability = ExportCapability();

      expect(
        capability.summary,
        'No export encoder in this build. Reinstall the application package.',
      );
      expect(capability.supports(ExportProfile.mp4H264Aac), isFalse);
    });

    test('a software encoder is labelled as one', () {
      const capability = ExportCapability(
        h264Encoder: 'libx264',
        mp4Available: true,
        preferredProfile: ExportProfile.mp4H264Aac,
      );

      expect(capability.summary, contains('x264, software'));
    });

    test('the assumption falls back to the platform default', () {
      final assumed = ExportCapability.assumed();

      expect(assumed.preferredProfile, ExportProfile.defaultForPlatform);
      expect(assumed.supports(assumed.preferredProfile), isTrue);
      expect(assumed.webmAvailable, isTrue);
      expect(assumed.losslessAvailable, isTrue);
    });

    test('parses the host HTTP capability payload field for field', () {
      // The Debian UHD 770 host: VAAPI has no 10-bit H.264 profile (libx264
      // software fallback), HEVC Main10 opens on hevc_vaapi, libvpx-vp9 is
      // built without 10-bit, and AV1 has no usable encoding entrypoint.
      final payload = <String, Object?>{
        'h264_encoder': 'h264_vaapi',
        'h264_hardware': true,
        'mp4_available': true,
        'webm_available': true,
        'lossless_available': true,
        'prores_available': true,
        'preferred_profile': 'mp4_h264_aac',
        'h265_encoder': 'hevc_vaapi',
        'h265_available': true,
        'av1_encoder': null,
        'av1_available': false,
        'webm_av1_available': false,
        'mp4_av1_available': false,
        'h264_max_dimension': 4096,
        'h265_max_dimension': 8192,
        'h264_10bit': true,
        'h265_10bit': true,
        'h264_10bit_hardware': false,
        'h265_10bit_hardware': true,
        'vp9_10bit': false,
        'av1_10bit': false,
        'aac_available': true,
        'opus_available': true,
        'flac_available': true,
        'alac_available': false,
        'pcm24_available': true,
        'pcm_f32_available': true,
        'aac_max_bitrate_bps': 512000,
        'opus_max_bitrate_bps': 256000,
        'aac_max_sample_rate': 96000,
        'opus_max_sample_rate': 48000,
      };
      final capability = ExportCapability.fromJson(payload);
      expect(capability.h264Encoder, 'h264_vaapi');
      expect(capability.h264Hardware, isTrue);
      expect(capability.h26410Bit, isTrue);
      expect(capability.h26410BitHardware, isFalse);
      expect(capability.h265Encoder, 'hevc_vaapi');
      expect(capability.h26510BitHardware, isTrue);
      expect(capability.vp910Bit, isFalse);
      expect(capability.av110Bit, isFalse);
      expect(capability.proresAvailable, isTrue);
      expect(capability.h264MaxDimension, 4096);
      expect(capability.opusMaxSampleRate, 48000);
      expect(capability.supports10Bit(ExportProfile.mp4H264Aac), isTrue);
      expect(capability.supports10Bit(ExportProfile.mp4H265Aac), isTrue);
      expect(capability.supports10Bit(ExportProfile.webmVp9Opus), isFalse);
      expect(capability.supports(ExportProfile.webmAv1Opus), isFalse);
    });

    test('a web cache fetches once and shares one in-flight request', () async {
      var calls = 0;
      final pending = Completer<ExportCapability>();
      final cache = ExportCapabilityCache(
        fetch: () {
          calls += 1;
          return pending.future;
        },
      );
      final first = cache.load();
      final second = cache.load();
      expect(calls, 1, reason: 'two callers share one request');
      const measured = ExportCapability(
        h264Encoder: 'h264_vaapi',
        mp4Available: true,
        h26410Bit: true,
        h26410BitHardware: false,
        preferredProfile: ExportProfile.mp4H264Aac,
      );
      pending.complete(measured);
      expect(await first, same(measured));
      expect(await second, same(measured));
      expect(await cache.load(), same(measured));
      expect(calls, 1, reason: 'the cached answer is reused');
    });

    test('a failed fetch falls back once and does not loop', () async {
      var calls = 0;
      final cache = ExportCapabilityCache(
        fetch: () async {
          calls += 1;
          throw const ExportCapabilityRequestFailure('network down');
        },
      );
      final first = await cache.load();
      expect(
        first.h26410BitHardware,
        isTrue,
        reason: 'the documented assumption',
      );
      final second = await cache.load();
      expect(identical(second, first), isTrue);
      expect(calls, 1, reason: 'no request loop after a failed fetch');
    });

    test('a malformed HTTP payload is refused rather than assumed', () async {
      final cache = ExportCapabilityCache(
        fetch: () async => ExportCapability.fromJson(<String, Object?>{
          'h264_10bit_hardware': false,
        }),
      );
      await expectLater(cache.load(), throwsA(isA<FormatException>()));
    });

    test(
      'the web endpoint payload keeps the libx264 10-bit fallback flags',
      () async {
        final payload = <String, Object?>{
          'h264_encoder': 'h264_vaapi',
          'h264_hardware': true,
          'mp4_available': true,
          'webm_available': true,
          'lossless_available': true,
          'prores_available': true,
          'preferred_profile': 'mp4_h264_aac',
          'h265_encoder': 'hevc_vaapi',
          'h265_available': true,
          'av1_encoder': null,
          'av1_available': false,
          'webm_av1_available': false,
          'mp4_av1_available': false,
          'h264_max_dimension': 4096,
          'h265_max_dimension': 8192,
          'h264_10bit': true,
          'h265_10bit': true,
          'h264_10bit_hardware': false,
          'h265_10bit_hardware': true,
          'vp9_10bit': false,
          'av1_10bit': false,
          'aac_available': true,
          'opus_available': true,
          'flac_available': true,
          'alac_available': false,
          'pcm24_available': true,
          'pcm_f32_available': true,
          'aac_max_bitrate_bps': 512000,
          'opus_max_bitrate_bps': 256000,
          'aac_max_sample_rate': 96000,
          'opus_max_sample_rate': 48000,
        };
        final cache = ExportCapabilityCache(
          fetch: () async => ExportCapability.fromJson(payload),
        );
        final capability = await cache.load();
        expect(capability.h26410BitHardware, isFalse);
        expect(capability.h26510BitHardware, isTrue);
        expect(capability.h265Encoder, 'hevc_vaapi');
      },
    );

    test('a fixed cache answers every time without the engine', () async {
      const fixed = ExportCapability(mp4Available: false, webmAvailable: true);
      final cache = ExportCapabilityCache(measured: fixed);

      expect(await cache.load(), same(fixed));
      expect(await cache.load(), same(fixed));
    });
  });
}
