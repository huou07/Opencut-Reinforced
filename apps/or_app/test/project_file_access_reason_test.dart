import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/host_platform.dart';

void main() {
  const sentence = 'Project file access is unavailable in this build.';

  test('the refusal a build without a file picker gives is stated once', () {
    // Home and Projects each declared their own `const androidMessage` inside
    // `build`, and the Home welcome panel passed the sentence again as a literal:
    // three spellings of one refusal, on the two screens a person sees first.
    expect(HostPlatform.projectFileAccessUnavailableReason, sentence);
  });

  test('neither screen carries its own copy of the sentence', () {
    // The value test above would still pass if a screen hand-wrote the words, so
    // the source is asked what it says. Two files, not a tree walk: the point is
    // these two screens, and a scan of `lib` would fail on any future third
    // screen that legitimately repeats a different sentence.
    final screens = <String>[
      'lib/screens/home_screen.dart',
      'lib/screens/projects_screen.dart',
    ];
    var checked = 0;
    for (final relative in screens) {
      final file = File(relative);
      expect(file.existsSync(), isTrue, reason: '$relative is missing');
      final source = file.readAsStringSync();
      expect(
        source.contains("'$sentence'"),
        isFalse,
        reason:
            '$relative spells the refusal itself instead of reading '
            'HostPlatform.projectFileAccessUnavailableReason',
      );
      expect(
        source.contains('HostPlatform.projectFileAccessUnavailableReason'),
        isTrue,
        reason: '$relative must read the shared reason',
      );
      checked++;
    }
    expect(checked, 2);
  });
}
