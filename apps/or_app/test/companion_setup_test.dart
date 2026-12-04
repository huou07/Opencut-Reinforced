import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/updates/companion_setup.dart';

void main() {
  test('an npm install pairs with its own uninstall', () {
    expect(
      CompanionSetup.removalFor('npm install -g three'),
      'npm uninstall -g three',
    );
    expect(
      CompanionSetup.removalFor('npm i -g puppeteer-lottie'),
      'npm uninstall -g puppeteer-lottie',
    );
    expect(CompanionSetup.removalFor('npm install pupetteer-lottie'), isNull);
    expect(CompanionSetup.removalFor('sudo apt install blender'), isNull);
    expect(CompanionSetup.removalFor(null), isNull);
  });

  test('a command runs the way a terminal would', () {
    const posix = CompanionSetup(isWindows: false);
    expect(posix.invocationFor('npm install puppeteer-lottie'), [
      '/bin/sh',
      '-lc',
      'npm install puppeteer-lottie',
    ]);
    const windows = CompanionSetup(isWindows: true);
    expect(windows.invocationFor('npm install puppeteer-lottie'), [
      'cmd.exe',
      '/c',
      'npm install puppeteer-lottie',
    ]);
  });

  test('output and the exit code come back to the caller', () async {
    if (Platform.isWindows) return;
    final lines = <String>[];
    final result = await const CompanionSetup(isWindows: false)
        .run('echo set-up-line; exit 3', onLine: lines.add);
    expect(result.exitCode, 3);
    expect(result.succeeded, isFalse);
    expect(result.output, contains('set-up-line'));
    expect(lines, contains('set-up-line'));
    expect(result.summary, contains('exit code 3'));
  });

  test('a project-scoped install lands in the folder this app owns', () {
    expect(
      CompanionSetup.projectScopedInstall(
        'npm install puppeteer-lottie',
        '/Users/x/.or/companions/lottie',
      ),
      'npm install --prefix "/Users/x/.or/companions/lottie" puppeteer-lottie',
    );
  });

  test('a folder install is removed from that same folder', () {
    expect(
      CompanionSetup.removalFor(
        'npm install puppeteer-lottie',
        projectScoped: true,
        directory: '/Users/x/.or/companions/lottie',
      ),
      'npm uninstall --prefix "/Users/x/.or/companions/lottie" puppeteer-lottie',
    );
    // A pinned version does not uninstall: npm treats `three@0.137.0` as a
    // package that is not installed and exits 0 without removing anything, so
    // the name alone is what undoes the install.
    expect(
      CompanionSetup.removalFor(
        'npm install three@0.137.0 puppeteer@13.7.0',
        projectScoped: true,
        directory: '/Users/x/.or/companions/gltf',
      ),
      'npm uninstall --prefix "/Users/x/.or/companions/gltf" three puppeteer',
    );
    // A machine-wide install keeps its own uninstall, whatever the row says.
    expect(
      CompanionSetup.removalFor('npm install -g three', projectScoped: true),
      'npm uninstall -g three',
    );
    // A per-project install that is not this app's own is not guessed at.
    expect(CompanionSetup.removalFor('npm install puppeteer-lottie'), isNull);
    expect(
      CompanionSetup.canRemove('npm install -g three', projectScoped: false),
      isTrue,
    );
  });

  test('a global install and a vendor installer are left alone', () {
    expect(
      CompanionSetup.projectScopedInstall('npm install -g three', '/tmp/x'),
      'npm install -g three',
    );
    expect(
      CompanionSetup.projectScopedInstall('brew install ffmpeg', '/tmp/x'),
      'brew install ffmpeg',
    );
  });
}
