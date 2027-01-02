import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:or_app/support/host_platform.dart';

void main() {
  test('the current host reports exactly one platform family', () {
    final host = HostPlatform.current();
    expect(
      [host.isWindows, host.isMacOS, host.isLinux].where((value) => value),
      hasLength(1),
    );
    expect(host.name, isNotEmpty);
  });

  test('a Windows host reads USERPROFILE and uses the Windows rules', () {
    const host = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {
        'USERPROFILE': r'C:\Users\ana',
        'LOCALAPPDATA': r'C:\Users\ana\AppData\Local',
        'APPDATA': r'C:\Users\ana\AppData\Roaming',
        'PATH': r'C:\Windows;C:\Tools',
      },
      executablePath: r'C:\Program Files\Opencut Reinforced\or_app.exe',
    );
    expect(host.homeDirectory, r'C:\Users\ana');
    expect(host.pathListSeparator, ';');
    expect(host.executableSuffix, '.exe');
    expect(host.pathDirectories, [r'C:\Windows', r'C:\Tools']);
    expect(
      host.userBinDirectories.first,
      host.join(r'C:\Users\ana', '.local', 'bin'),
    );
    expect(
      host.appDataDirectory,
      host.join(r'C:\Users\ana\AppData\Local', 'io.github.huou07.orApp'),
    );
    expect(
      host.appSupportDirectory,
      host.join(r'C:\Users\ana\AppData\Local', 'io.github.huou07.orApp'),
    );
    expect(
      host.appCacheDirectory,
      host.join(r'C:\Users\ana\AppData\Local', 'Opencut-Reinforced'),
    );
    expect(
      host.speechRuntimeDirectory,
      host.join(
        r'C:\Users\ana\AppData\Local',
        'io.github.huou07.orApp',
        'speech-runtime',
      ),
    );
  });

  test('a Windows host honours OR_DATA_ROOT and OR_CACHE_ROOT and names with diacritics', () {
    const user = r'C:\Users\Nguyễn Văn A & (test)';
    const local = '$user\\AppData\\Local';
    const host = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {
        'USERPROFILE': user,
        'LOCALAPPDATA': local,
        'APPDATA': '$user\\AppData\\Roaming',
        'OR_DATA_ROOT': r'C:\Temp\or-test-data',
        'OR_CACHE_ROOT': r'C:\Temp\or-test-cache',
      },
      executablePath:
          '$user\\AppData\\Local\\Programs\\Opencut Reinforced\\or_app.exe',
    );
    expect(host.homeDirectory, user);
    expect(host.appDataDirectory, r'C:\Temp\or-test-data');
    expect(host.appSupportDirectory, r'C:\Temp\or-test-data');
    expect(host.appCacheDirectory, r'C:\Temp\or-test-cache');

    const defaulted = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {'USERPROFILE': user, 'LOCALAPPDATA': local},
      executablePath: r'C:\Program Files\Opencut Reinforced\or_app.exe',
    );
    expect(
      defaulted.appSupportDirectory,
      defaulted.join(local, 'io.github.huou07.orApp'),
    );
    expect(
      defaulted.appCacheDirectory,
      defaulted.join(local, 'Opencut-Reinforced'),
    );
  });

  test('a POSIX host reads HOME and keeps the colon separator', () {
    const mac = HostPlatform(
      isWindows: false,
      isMacOS: true,
      isLinux: false,
      environment: {'HOME': '/Users/ana', 'PATH': '/usr/bin:/bin'},
      executablePath:
          '/Applications/Opencut Reinforced.app/Contents/MacOS/or_app',
    );
    expect(mac.homeDirectory, '/Users/ana');
    expect(mac.pathListSeparator, ':');
    expect(mac.executableSuffix, '');
    expect(mac.pathDirectories, ['/usr/bin', '/bin']);
    expect(
      mac.appDataDirectory,
      '/Users/ana/Library/Application Support/io.github.huou07.orApp',
    );
    expect(
      mac.appCacheDirectory,
      '/Users/ana/Library/Caches/Opencut-Reinforced',
    );

    // `OR_DATA_ROOT` / `OR_CACHE_ROOT` name the folder itself for an isolated
    // test run (no bundle-id suffix appended).
    const overridden = HostPlatform(
      isWindows: false,
      isMacOS: true,
      isLinux: false,
      environment: {
        'HOME': '/Users/ana',
        'OR_DATA_ROOT': '/private/tmp/or-test-data',
        'OR_CACHE_ROOT': '/private/tmp/or-test-cache',
      },
      executablePath:
          '/Applications/Opencut Reinforced.app/Contents/MacOS/or_app',
    );
    expect(overridden.appDataDirectory, '/private/tmp/or-test-data');
    expect(overridden.appCacheDirectory, '/private/tmp/or-test-cache');
    expect(overridden.appSupportDirectory, '/private/tmp/or-test-data');
    // macOS: the application-support root is the same bundle-id data root.
    expect(
      mac.appSupportDirectory,
      '/Users/ana/Library/Application Support/io.github.huou07.orApp',
    );

    const linux = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': '/home/ana', 'XDG_DATA_HOME': '/home/ana/.data'},
      executablePath: '/usr/bin/or_app',
    );
    // Linux: the application-support root is the CMake application id folder
    // the Rust bridge's `app_support_root()` resolves (the same tree the UI
    // stores its settings in); `appDataDirectory` stays the speech-runtime /
    // models root.
    expect(
      linux.appSupportDirectory,
      '/home/ana/.data/io.github.huou07.or_app',
    );
    expect(
      const HostPlatform(
        isWindows: false,
        isMacOS: false,
        isLinux: true,
        environment: {
          'HOME': '/home/ana',
          'XDG_DATA_HOME': '/home/ana/.data',
          'OR_DATA_ROOT': '/tmp/isolated-root',
        },
        executablePath: '/usr/bin/or_app',
      ).appSupportDirectory,
      '/tmp/isolated-root',
    );
    // `OR_DATA_ROOT` / `OR_CACHE_ROOT` override every host's data and cache
    // root, not only the macOS/Windows branches: Linux's `appDataDirectory`
    // and `appCacheDirectory` must name the folder itself too (the Rust
    // `app_data_root()` / `app_cache_root()` contract).
    const linuxOverridden = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {
        'HOME': '/home/ana',
        'XDG_DATA_HOME': '/home/ana/.data',
        'XDG_CACHE_HOME': '/home/ana/.cache',
        'OR_DATA_ROOT': '/tmp/isolated-data',
        'OR_CACHE_ROOT': '/tmp/isolated-cache',
      },
      executablePath: '/usr/bin/or_app',
    );
    expect(linuxOverridden.appDataDirectory, '/tmp/isolated-data');
    expect(linuxOverridden.appCacheDirectory, '/tmp/isolated-cache');
    expect(linuxOverridden.appSupportDirectory, '/tmp/isolated-data');
    expect(
      linux.speechRuntimeDirectory,
      '/home/ana/.data/opencut-reinforced/speech-runtime',
    );
  });

  test('VPN interface names are recognised across all three hosts', () {
    for (final name in const [
      'wg0',
      'tun0',
      'tailscale0',
      'zt7elve6x2',
      'ipsec0',
      'WireGuard Tunnel',
      'Tailscale',
      'ZeroTier One',
      'OpenVPN TAP-Windows6',
    ]) {
      expect(
        HostPlatform.isNamedVpnInterfaceName(name),
        isTrue,
        reason: '$name is a named VPN interface',
      );
    }
    for (final name in const [
      'en0',
      'eth0',
      'wlan0',
      'Ethernet',
      'Wi-Fi',
      'utun4',
      'vEthernet (Default Switch)',
    ]) {
      expect(
        HostPlatform.isNamedVpnInterfaceName(name),
        isFalse,
        reason: '$name is not a user-chosen VPN interface',
      );
    }
  });

  test('a bare name resolves through the host PATH', () async {
    final root = await Directory.systemTemp.createTemp('or-host-path-');
    addTearDown(() => root.delete(recursive: true));
    final first = Directory('${root.path}/first')..createSync();
    final second = Directory('${root.path}/second')..createSync();
    // The real rules of the running host: a simulated POSIX host on Windows
    // splits a `C:\...` PATH entry at its drive colon.
    final isWindows = Platform.isWindows;
    final executable = File(p.join(second.path, isWindows ? 'dsh.exe' : 'dsh'))
      ..writeAsStringSync('');
    final host = HostPlatform(
      isWindows: isWindows,
      isMacOS: Platform.isMacOS,
      isLinux: Platform.isLinux,
      environment: {
        if (isWindows) 'USERPROFILE': root.path else 'HOME': root.path,
        'PATH': [first.path, second.path].join(isWindows ? ';' : ':'),
      },
      executablePath: p.join(root.path, isWindows ? 'or_app.exe' : 'or_app'),
    );
    expect(host.findExecutable('dsh'), executable.path);
  });

  test('a simulated Windows host parses a semicolon-separated PATH', () {
    const host = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {
        'USERPROFILE': r'C:\Users\ana',
        'PATH': r'C:\Windows;C:\Tools',
      },
      executablePath: r'C:\or\or_app.exe',
    );
    expect(host.pathDirectories, [r'C:\Windows', r'C:\Tools']);
    expect(host.executableSuffixes, contains('.exe'));
  });

  test('an explicit path is accepted with or without its suffix', () async {
    final root = await Directory.systemTemp.createTemp('or-host-explicit-');
    addTearDown(() => root.delete(recursive: true));
    final file = File(p.join(root.path, 'or.exe'))..writeAsStringSync('');
    final host = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {'USERPROFILE': r'C:\Users\ana'},
      executablePath: r'C:\or\or_app.exe',
    );
    expect(host.resolveExecutable(p.join(root.path, 'or')), file.path);
    expect(host.resolveExecutable(file.path), file.path);
    expect(host.resolveExecutable(p.join(root.path, 'missing')), isNull);
  });

  test('a Windows install runs itself instead of going through cmd', () {
    const host = HostPlatform(
      isWindows: true,
      isMacOS: false,
      isLinux: false,
      environment: {'USERPROFILE': r'C:\Users\ana'},
      executablePath: r'C:\or\or_app.exe',
    );
    final installer = host.openCommandFor(
      r'C:\Users\ana\Downloads\Opencut-Reinforced-0.1.29-windows-x64-setup.exe',
    );
    expect(installer.program, endsWith('-setup.exe'));
    expect(installer.arguments, isEmpty);
    final msi = host.openCommandFor(r'C:\Temp\Opencut Reinforced.msi');
    expect(msi.program, endsWith('.msi'));
    expect(msi.arguments, isEmpty);
    const everySuffix = <String>['.exe', '.msi', '.com', '.bat', '.cmd'];
    for (final suffix in everySuffix) {
      final command = host.openCommandFor('C:/Temp/thing$suffix');
      expect(command.program.toLowerCase(), isNot(contains('cmd ')));
      expect(command.program, isNot('cmd'));
    }
    // A document or a folder is not a program: the protocol handler takes the
    // path as an argument, so no shell ever parses it.
    final document = host.openCommandFor(r'C:\Users\ana\clip.mp4');
    expect(document.program, 'rundll32');
    expect(document.arguments, [
      r'url.dll,FileProtocolHandler',
      r'C:\Users\ana\clip.mp4',
    ]);
    final folder = host.openCommandFor(r'C:\Users\ana\Downloads');
    expect(folder.program, 'rundll32');
  });

  test('macOS and Linux keep their own openers', () {
    const mac = HostPlatform(
      isWindows: false,
      isMacOS: true,
      isLinux: false,
      environment: {'HOME': '/Users/ana'},
      executablePath:
          '/Applications/Opencut Reinforced.app/Contents/MacOS/or_app',
    );
    expect(mac.openCommandFor('/tmp/x.mp4').program, 'open');
    const linux = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': '/home/ana'},
      executablePath: '/opt/opencut-reinforced/or_app',
    );
    expect(linux.openCommandFor('/tmp/x.mp4').program, 'xdg-open');
  });
}
