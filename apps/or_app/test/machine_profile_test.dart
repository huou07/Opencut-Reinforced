import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/updates/machine_profile.dart';
import 'package:or_app/updates/system_check_panel.dart';

Map<String, Object?> hostPayload() => <String, Object?>{
  'adapter_id': 'deb-x86',
  'cpu_vendor': 'GenuineIntel',
  'cpu_model': '13th Gen Intel(R) Core(TM) i5-13500T',
  'physical_cores': 14,
  'logical_cores': 20,
  'performance_cores': 6,
  'efficiency_cores': 8,
  'simd': ['avx512f', 'avx2', 'avx', 'fma'],
  'memory_bytes': 16 * 1024 * 1024 * 1024,
  'gpus': [
    {
      'node': 'renderD128',
      'vendor': 'intel',
      'vendor_id': '0x8086',
      'device_id': '0x4680',
      'name': 'Intel integrated (0x8086:0x4680, i915)',
      'driver': 'i915',
      'pci_bdf': '0000:00:02.0',
      'accessible_rw': true,
      'discrete': false,
    },
  ],
  'render_adapter': 'Intel UHD Graphics 770',
  'render_backend': 'vulkan',
  'render_device_type': 'integrated',
  'render_driver': 'i915',
  'render_pci_bdf': '0000:00:02.0',
  'render_software': false,
  'render_reason':
      'highest-ranked discrete/integrated adapter (Vulkan over GLES)',
  'encoders': [
    {
      'codec': 'h264',
      'bit_depth': 8,
      'encoder': 'h264_vaapi',
      'hardware': true,
      'software': false,
      'device': 'renderD128',
      'software_fallback': 'libx264',
      'note': null,
    },
    {
      'codec': 'h264',
      'bit_depth': 10,
      'encoder': 'libx264',
      'hardware': false,
      'software': true,
      'device': null,
      'software_fallback': 'libx264',
      'note': 'no 10-bit H.264 profile on this host — libx264 encodes 10-bit on the CPU; use H.265/HEVC 10-bit for GPU encoding (hevc_vaapi)',
    },
    {
      'codec': 'hevc',
      'bit_depth': 10,
      'encoder': 'hevc_vaapi',
      'hardware': true,
      'software': false,
      'device': 'renderD128',
      'software_fallback': 'libx265',
      'note': null,
    },
  ],
  'decode_threads': 8,
  'preview_decode_threads': 8,
  'swscale_threads': 8,
  'png_workers': 8,
  'audio_predecode_threads': 16,
  'libx264_threads': 20,
  'libvpx_threads': 16,
  'os_id': 'debian',
  'os_pretty_name': 'Debian GNU/Linux 13 (trixie)',
  'os_version_id': '13',
  'kernel': 'Linux 7.3.4+deb13-amd64',
  'session_type': 'x11',
  'display_server': 'x11',
  'desktop_env': 'GNOME',
  'toolkit_hint': 'Flutter GTK3 shell; XDG desktop portal',
  'portal_available': true,
  'xdg_open_present': true,
  'flatpak': false,
  'sandbox': false,
  'flatpak_id': null,
  'dri_accessible': true,
  'data_home_writable': true,
  'cache_home_writable': true,
  'app_tree_read_only': false,
  'overrides': [],
  'disable_hw_encode': false,
  'profile_debug': false,
  'warnings': [],
  'fingerprint': 'abcd1234',
};

void main() {
  group('machine profile payload', () {
    test('parses the host profile field for field', () {
      final profile = MachineProfileData.fromJson(hostPayload());
      expect(profile.cpuModel, contains('i5-13500T'));
      expect(profile.logicalCores, 20);
      expect(profile.performanceCores, 6);
      expect(profile.renderBackend, 'vulkan');
      expect(profile.gpus.single.node, 'renderD128');
      expect(
        profile.encoders
            .firstWhere((lane) => lane.codec == 'h264' && lane.bitDepth == 10)
            .encoder,
        'libx264',
      );
      expect(profile.environmentSummary, contains('Debian'));
      expect(profile.sessionSummary, contains('x11'));
    });

    test('a payload missing a field is refused rather than guessed', () {
      final payload = hostPayload()..remove('render_adapter');
      expect(
        () => MachineProfileData.fromJson(payload),
        throwsA(isA<FormatException>()),
      );
    });

    test('web cache fetches once and shares one in-flight request', () async {
      var calls = 0;
      final cache = MachineProfileCache(
        fetch: () async {
          calls += 1;
          return MachineProfileData.fromJson(hostPayload());
        },
      );
      final results = await Future.wait([cache.load(), cache.load()]);
      expect(calls, 1);
      expect(identical(results[0], results[1]), isTrue);
      await cache.load();
      expect(calls, 1, reason: 'Data Saver: cached for the session');
    });

    test('a network failure is surfaced without throwing _Namespace', () async {
      final cache = MachineProfileCache(
        fetch: () async =>
            throw const MachineProfileRequestFailure('network down'),
      );
      await expectLater(
        cache.load(),
        throwsA(
          isA<MachineProfileRequestFailure>().having(
            (error) => error.message,
            'message',
            'network down',
          ),
        ),
      );
      // A second load reuses the failed future rather than polling again.
      await expectLater(
        cache.load(),
        throwsA(isA<MachineProfileRequestFailure>()),
      );
    });
  });

  group('This machine panel', () {
    Future<void> pump(
      WidgetTester tester,
      Future<MachineProfileData> Function() profile,
    ) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(
              child: SystemCheckPanel(profile: profile),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    testWidgets(
      'shows CPU, GPU, chosen render/encode lanes, session and overrides',
      (tester) async {
        final payload = hostPayload()
          ..['overrides'] = ['OR_ENCODE_DEVICE=vaapi'];
        await pump(tester, () async => MachineProfileData.fromJson(payload));
        expect(find.byKey(const ValueKey('system-check-error')), findsNothing);
        expect(find.byKey(const ValueKey('system-check-cpu')), findsOneWidget);
        expect(find.textContaining('i5-13500T'), findsWidgets);
        expect(find.byKey(const ValueKey('system-check-gpus')), findsOneWidget);
        expect(find.textContaining('renderD128'), findsWidgets);
        expect(
          find.byKey(const ValueKey('system-check-render')),
          findsOneWidget,
        );
        expect(find.textContaining('Intel UHD Graphics 770'), findsOneWidget);
        expect(
          find.byKey(const ValueKey('machine-encoder-h264-8')),
          findsOneWidget,
        );
        expect(find.textContaining('h264_vaapi'), findsOneWidget);
        expect(
          find.byKey(const ValueKey('machine-encoder-h264-10')),
          findsOneWidget,
        );
        expect(find.textContaining('libx264'), findsOneWidget);
        expect(
          find.byKey(const ValueKey('system-check-session')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('system-check-sandbox')),
          findsOneWidget,
        );
        expect(find.textContaining('OR_ENCODE_DEVICE=vaapi'), findsOneWidget);
        expect(
          find.byKey(const ValueKey('machine-restart-note')),
          findsOneWidget,
        );
      },
    );

    testWidgets('an encoder lane absent from FFmpeg is shown as unavailable', (
      tester,
    ) async {
      final payload = hostPayload();
      (payload['encoders']! as List<Map<String, Object?>>).add({
        'codec': 'av1',
        'bit_depth': 8,
        'encoder': null,
        'hardware': false,
        'software': false,
        'device': null,
        'software_fallback': 'libsvtav1',
        'note': 'libsvtav1 / libaom-av1 are not linked in this FFmpeg build (unavailable); Export formats also reports AV1 unavailable',
      });
      await pump(tester, () async => MachineProfileData.fromJson(payload));
      expect(
        find.byKey(const ValueKey('machine-encoder-av1-8')),
        findsOneWidget,
      );
      expect(find.textContaining('unavailable'), findsWidgets);
      expect(find.textContaining('libsvtav1 / libaom-av1'), findsWidgets);
    });

    testWidgets('a web network failure shows the sentence, never _Namespace', (
      tester,
    ) async {
      await pump(
        tester,
        () async => throw const MachineProfileRequestFailure('network down'),
      );
      final error = tester.widget<Text>(
        find.byKey(const ValueKey('system-check-error')),
      );
      expect(error.data, contains('This machine could not be read'));
      expect(error.data, contains('network down'));
      expect(error.data, isNot(contains('_Namespace')));
    });

    testWidgets('a malformed payload shows the format error, never dart:io', (
      tester,
    ) async {
      await pump(
        tester,
        () async =>
            MachineProfileData.fromJson(hostPayload()..remove('cpu_model')),
      );
      final error = tester.widget<Text>(
        find.byKey(const ValueKey('system-check-error')),
      );
      expect(error.data, contains('cpu_model'));
      expect(error.data, isNot(contains('_Namespace')));
    });
  });
}
