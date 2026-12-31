import 'dart:io';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:path_provider/path_provider.dart'
    show getApplicationSupportDirectory;

/// The one platform seam.
///
/// Every operating-system rule the product needs — where a user's home is, how
/// a `PATH` is split, which suffix makes a file executable, which program opens
/// a folder — lives here instead of being re-derived at each call site. A new
/// platform, or a fix for one, therefore lands in one file and every feature
/// inherits it: the assistant, the local speech runtime, the voice servers and
/// the resources panel all ask the same object.
///
/// The fields are injectable so a test can describe a Windows host while it runs
/// on macOS, which is what keeps "works on Windows" from being a claim nobody
/// can check. Filesystem answers still come from the real filesystem; only the
/// *rules* are simulated.
class HostPlatform {
  const HostPlatform({
    required this.isWindows,
    required this.isMacOS,
    required this.isLinux,
    required this.environment,
    required this.executablePath,
    this.isWeb = false,
    this.flatpakInfoPresent,
  });

  /// The host the app is actually running on.
  factory HostPlatform.current({
    Map<String, String>? environment,
    String? executablePath,
  }) {
    // A browser is not one of the three hosts, and `Platform` itself throws
    // there. It describes no environment, runs no program and owns no folder, so
    // answering a host-shaped "nobody" is honest rather than inventing a Linux.
    if (kIsWeb) {
      return HostPlatform(
        isWindows: false,
        isMacOS: false,
        isLinux: false,
        isWeb: true,
        environment: environment ?? const {},
        executablePath: executablePath ?? '',
      );
    }
    return HostPlatform(
      isWindows: Platform.isWindows,
      isMacOS: Platform.isMacOS,
      isLinux: Platform.isLinux,
      isWeb: false,
      environment: environment ?? Platform.environment,
      executablePath: executablePath ?? Platform.resolvedExecutable,
    );
  }

  final bool isWindows;
  final bool isMacOS;
  final bool isLinux;

  /// Whether this is a browser driving a host elsewhere.
  final bool isWeb;
  final Map<String, String> environment;

  /// Whether the `/.flatpak-info` mount is present; null means "read the real
  /// root" (a test describing a sandboxed host can declare it without one).
  final bool? flatpakInfoPresent;

  /// Whether the running process is inside a Flatpak sandbox.
  ///
  /// Flatpak sets `FLATPAK_ID` and mounts `/.flatpak-info`. Either fact is
  /// enough: some launchers clear the variable while the mount stays, and
  /// `flatpak run --env` can add the variable without changing the sandbox.
  bool get isFlatpakSandbox => flatpakSandboxEvidence(
    environment['FLATPAK_ID'],
    flatpakInfoPresent ?? _flatpakInfoMounted(),
  );

  bool _flatpakInfoMounted() {
    if (isWeb || !isLinux) return false;
    try {
      return File('/.flatpak-info').existsSync();
    } on FileSystemException {
      return false;
    }
  }

  /// Pure form of [isFlatpakSandbox] so tests can feed both facts.
  static bool flatpakSandboxEvidence(
    String? flatpakId,
    bool flatpakInfoPresent,
  ) => (flatpakId != null && flatpakId.trim().isNotEmpty) || flatpakInfoPresent;

  /// The running application binary, used to find the runtime staged beside it.
  final String executablePath;

  String get name {
    if (isWeb) return 'Browser';
    if (isWindows) return 'Windows';
    if (isMacOS) return 'macOS';
    if (isLinux) return 'Linux';
    return Platform.operatingSystem;
  }

  /// The user's home directory. Windows publishes `USERPROFILE`; POSIX systems
  /// publish `HOME`. No caller should have to know that.
  String get homeDirectory {
    final home = isWindows
        ? (environment['USERPROFILE'] ?? environment['HOME'])
        : (environment['HOME'] ?? environment['USERPROFILE']);
    return home ?? '';
  }

  /// `PATH` uses `;` on Windows and `:` everywhere else.
  String get pathListSeparator => isWindows ? ';' : ':';

  String get pathSeparator => isWindows ? '\\' : '/';

  /// Suffix that makes a file executable in this host's convention.
  String get executableSuffix => isWindows ? '.exe' : '';

  /// Suffixes tried for a bare program name, in preference order. Windows also
  /// runs `.cmd` and `.bat` shims, which is how npm-installed CLIs appear.
  List<String> get executableSuffixes =>
      isWindows ? const ['', '.exe', '.cmd', '.bat', '.com'] : const [''];

  /// Directories added to `PATH` by common per-user installers: `uv` and
  /// `pip --user` both use `~/.local/bin`, including on Windows.
  /// The per-user folder the app keeps its own data in.
  ///
  /// One rule for every platform, and the same rule the Rust bridge uses to
  /// find a repaired speech runtime, so a folder the setup surface fills is a
  /// folder the editing core reads without either side guessing.
  String get appDataDirectory {
    final home = homeDirectory;
    // `OR_DATA_ROOT` names the folder itself on every host (the same rule the
    // Rust `app_data_root()` applies through `or_platform::host()`), so an
    // isolated run on Linux no longer writes into the real data root.
    if (!isWeb) {
      final override = environment['OR_DATA_ROOT'];
      if (override != null && override.isNotEmpty) return override;
    }
    if (isWindows) {
      // One Windows data root, the same folder the Rust `or_os_adapter_winx86`
      // resolves: `%LOCALAPPDATA%\io.github.huou07.orApp` (never `%APPDATA%`
      // Roaming, where a 574 MB model would sync with OneDrive).
      final local = environment['LOCALAPPDATA'];
      final root = local != null && local.isNotEmpty
          ? local
          : (home.isEmpty ? '' : join(home, 'AppData', 'Local'));
      return root.isEmpty ? '' : join(root, 'io.github.huou07.orApp');
    }
    if (isMacOS) {
      // One macOS data root for every surface: the bundle-id folder that
      // `getApplicationSupportDirectory()` answers to and the Rust
      // `or_os_adapter_mac_arm` adapter resolves (`io.github.huou07.orApp`).
      if (home.isEmpty) return '';
      return join(
        home,
        'Library',
        'Application Support',
        'io.github.huou07.orApp',
      );
    }
    final data = environment['XDG_DATA_HOME'];
    final root = data != null && data.isNotEmpty
        ? data
        : (home.isEmpty ? '' : join(home, '.local', 'share'));
    return root.isEmpty ? '' : join(root, 'opencut-reinforced');
  }

  /// The one application-support folder the UI's state lives in.
  ///
  /// The same folder the Rust bridge's `app_support_root()` resolves, so the
  /// desktop UI, the embedded web surface and the assistant all read and write
  /// one tree:
  /// - macOS: `~/Library/Application Support/io.github.huou07.orApp`;
  /// - Linux: `$XDG_DATA_HOME/io.github.huou07.or_app` (the id the GTK runner
  ///   publishes through `APPLICATION_ID`, which `path_provider` uses too);
  /// - `OR_DATA_ROOT` names the folder itself on every host (an isolated run
  ///   never touches the real data root).
  ///
  /// Windows resolves the same single `%LOCALAPPDATA%\io.github.huou07.orApp`
  /// folder as `appDataDirectory` (no fallback to `path_provider`, whose answer
  /// is `%APPDATA%\<company>\<app>` — a second root).
  String get appSupportDirectory {
    final override = environment['OR_DATA_ROOT'];
    if (override != null && override.isNotEmpty) return override;
    if (isMacOS) return appDataDirectory;
    if (isWindows) return appDataDirectory;
    if (isLinux) {
      final data = environment['XDG_DATA_HOME'];
      final root = data != null && data.isNotEmpty
          ? data
          : (homeDirectory.isEmpty
                ? ''
                : join(homeDirectory, '.local', 'share'));
      return root.isEmpty ? '' : join(root, 'io.github.huou07.or_app');
    }
    return '';
  }

  /// The one cache folder the app owns, distinct from a build cache.
  ///
  /// macOS uses `~/Library/Caches/Opencut-Reinforced` (`OR_CACHE_ROOT` names the
  /// folder itself); Linux keeps `$XDG_CACHE_HOME/opencut-reinforced`.
  String get appCacheDirectory {
    final home = homeDirectory;
    // `OR_CACHE_ROOT` names the folder itself on every host (same rule as the
    // Rust `app_cache_root()` contract).
    if (!isWeb) {
      final override = environment['OR_CACHE_ROOT'];
      if (override != null && override.isNotEmpty) return override;
    }
    if (isMacOS) {
      if (home.isEmpty) return '';
      return join(home, 'Library', 'Caches', 'Opencut-Reinforced');
    }
    if (isWindows) {
      final local = environment['LOCALAPPDATA'];
      final root = local != null && local.isNotEmpty
          ? local
          : (home.isEmpty ? '' : join(home, 'AppData', 'Local'));
      return root.isEmpty ? '' : join(root, 'Opencut-Reinforced');
    }
    final data = environment['XDG_CACHE_HOME'];
    final root = data != null && data.isNotEmpty
        ? data
        : (home.isEmpty ? '' : join(home, '.cache'));
    return root.isEmpty ? '' : join(root, 'opencut-reinforced');
  }

  /// Where a speech runtime installed outside the application package lives.
  String get speechRuntimeDirectory {
    final data = appDataDirectory;
    return data.isEmpty ? '' : join(data, 'speech-runtime');
  }

  /// System binary folders used on POSIX hosts when an app is launched with a
  /// minimal PATH (Finder, desktop launcher).
  List<String> get systemSearchDirectories =>
      isWindows ? const [] : const ['/usr/bin', '/usr/local/bin', '/bin'];

  List<String> get userBinDirectories {
    final home = homeDirectory;
    if (home.isEmpty) return const [];
    return [join(home, '.local', 'bin')];
  }

  /// The directories this host searches for a bare program name, in order:
  /// the inherited `PATH`, then the per-user installer directories.
  List<String> get searchDirectories {
    final seen = <String>{};
    final result = <String>[];
    for (final entry in pathDirectories) {
      if (entry.isEmpty || !seen.add(entry)) continue;
      result.add(entry);
    }
    for (final entry in userBinDirectories) {
      if (!seen.add(entry)) continue;
      result.add(entry);
    }
    return result;
  }

  List<String> get pathDirectories {
    final raw = environment['PATH'] ?? environment['Path'] ?? '';
    return raw
        .split(RegExp('[${RegExp.escape(pathListSeparator)}]'))
        .toList(growable: false);
  }

  String join(String first, [String? second, String? third, String? fourth]) {
    final parts = <String>[first, ?second, ?third, ?fourth];
    final buffer = StringBuffer(parts.first);
    for (final part in parts.skip(1)) {
      final current = buffer.toString();
      if (current.isEmpty) {
        buffer.write(part);
      } else if (current.endsWith('/') || current.endsWith('\\')) {
        buffer.write(part);
      } else {
        buffer.write(pathSeparator);
        buffer.write(part);
      }
    }
    return buffer.toString();
  }

  /// Splits a `/`-separated relative path into host separators.
  String fromPosix(String relative) => relative.replaceAll('/', pathSeparator);

  /// Resolves a configured executable path.
  ///
  /// A settings field may name a file the user picked (absolute, with its
  /// suffix) or a bare program (typed by hand). Both must work without the
  /// caller knowing which platform it is on.
  String? resolveExecutable(String configured) {
    final value = configured.trim();
    if (value.isEmpty) return null;
    final direct = File(value);
    if (direct.existsSync()) return direct.path;
    if (isWindows && !_hasSuffix(value)) {
      for (final suffix in executableSuffixes) {
        if (suffix.isEmpty) continue;
        final candidate = File('$value$suffix');
        if (candidate.existsSync()) return candidate.path;
      }
    }
    if (!value.contains('/') && !value.contains('\\')) {
      return findExecutable(value);
    }
    return null;
  }

  /// Finds [name] as a program the host can actually execute.
  ///
  /// [extraDirectories] are searched before `PATH`, so a packaged runtime that
  /// sits beside the application wins over an unrelated copy on `PATH`.
  String? findExecutable(
    String name, {
    Iterable<String> extraDirectories = const [],
  }) {
    final directories = <String>[...extraDirectories, ...searchDirectories];
    for (final directory in directories) {
      if (directory.isEmpty) continue;
      for (final suffix in executableSuffixes) {
        final candidate = File(join(directory, '$name$suffix'));
        if (candidate.existsSync()) return candidate.path;
      }
    }
    return null;
  }

  /// The directory holding the running application binary.
  Directory get executableDirectory => File(executablePath).parent;

  /// A portable per-host temporary directory path; empty in a browser.
  String get temporaryDirectoryPath => isWeb ? '' : Directory.systemTemp.path;

  String get _openProgram => isMacOS ? 'open' : 'xdg-open';

  /// The program and arguments that hand [target] to the host.
  ///
  /// Public so a test can read the decision on any OS. Windows has no
  /// `xdg-open`, and the usual stand-in — `cmd /c start "" <target>` — makes
  /// the command interpreter parse the path, which is how an update ends in
  /// the system's "how do you want to open this file?" dialog instead of
  /// running: `start` reads the first quoted token as a window title, and a
  /// program that goes through the shell loses its own quoting. Executables are
  /// therefore started directly, and everything else goes to the shell's
  /// protocol handler, which takes the path as an argument and parses nothing.
  ({String program, List<String> arguments}) openCommandFor(String target) {
    if (isMacOS) return (program: 'open', arguments: <String>[target]);
    if (isLinux) return (program: 'xdg-open', arguments: <String>[target]);
    final lower = target.toLowerCase();
    const programSuffixes = <String>['.exe', '.msi', '.com', '.bat', '.cmd'];
    final runsItself = programSuffixes.any(lower.endsWith);
    if (runsItself) return (program: target, arguments: const <String>[]);
    return (
      program: 'rundll32',
      arguments: <String>['url.dll,FileProtocolHandler', target],
    );
  }

  /// Opens a file, folder or HTTPS link with the host's default handler.
  Future<void> openExternal(String target) async {
    if (isWeb) {
      throw UnsupportedError('the browser opens links itself');
    }
    final (:program, :arguments) = openCommandFor(target);
    final result = await Process.run(program, arguments);
    if (result.exitCode != 0) {
      throw ProcessException(
        program,
        arguments,
        'the host could not open the item',
        result.exitCode,
      );
    }
  }

  /// Why a build with no file picker draws its project buttons disabled.
  ///
  /// `apps/or_app/lib/screens/home_screen.dart` and
  /// `apps/or_app/lib/screens/projects_screen.dart` each declared their own
  /// `const androidMessage` inside `build`, and the Home welcome panel passed the
  /// same sentence again as a literal — three spellings of one refusal, on the two
  /// screens a person sees first. A reason is not a rule the compiler checks, so a
  /// wording change would have reached one screen and left the other saying
  /// something else about the same build.
  static const String projectFileAccessUnavailableReason =
      'Project file access is unavailable in this build.';

  /// How this host names the action that reveals a file in its file manager.
  String get revealLabel {
    if (isMacOS) return 'Show in Finder';
    if (isWindows) return 'Show in Explorer';
    return 'Show in Files';
  }

  /// Reveals [path] in the host's file manager.
  ///
  /// Every desktop has this; only the program differs. Windows selects the file
  /// itself, macOS selects it in Finder, and the freedesktop hosts can only open
  /// the containing folder, which is why the caller keeps a clipboard fallback.
  Future<void> revealFile(String path) async {
    if (isWeb) {
      throw UnsupportedError('a browser cannot reveal host files');
    }
    if (isWindows) {
      // explorer.exe reports 1 even when it opened the window.
      await Process.run('explorer.exe', ['/select,$path']);
      return;
    }
    if (isMacOS) {
      final program = _openProgram;
      final result = await Process.run(program, ['-R', path]);
      if (result.exitCode != 0) {
        throw ProcessException(
          program,
          ['-R', path],
          'the host could not reveal the file',
          result.exitCode,
        );
      }
      return;
    }
    final parent = File(path).parent.path;
    final program = _openProgram;
    final result = await Process.run(program, [parent]);
    if (result.exitCode != 0) {
      throw ProcessException(
        program,
        [parent],
        'the host could not open the containing folder',
        result.exitCode,
      );
    }
  }

  bool _hasSuffix(String path) {
    final slash = path.lastIndexOf(RegExp(r'[\\/]'));
    final name = slash == -1 ? path : path.substring(slash + 1);
    final dot = name.lastIndexOf('.');
    return dot > 0;
  }

  /// Whether [name] is a user-chosen VPN/tunnel interface name on this host.
  ///
  /// Mirrors the Rust adapters' classification (`or_os_adapter_*::probe`):
  /// Linux/macOS name their tunnels `wg*`/`tun*`/`tailscale*`/`zt*`/`ipsec*`
  /// (macOS never counts a system `utun*`); Windows publishes friendly adapter
  /// names such as "WireGuard Tunnel", "Tailscale" or "ZeroTier One". Only
  /// these names may offer an alternate address in the Remote (web) panel —
  /// never a LAN card (`en*`, `wl*`, `eth*`, "Ethernet", "Wi-Fi").
  static bool isNamedVpnInterfaceName(String name) {
    final lower = name.toLowerCase();
    if (lower.startsWith('wg') ||
        lower.startsWith('tun') ||
        lower.startsWith('tailscale') ||
        lower.startsWith('zt') ||
        lower.startsWith('ipsec')) {
      return true;
    }
    for (final needle in const [
      'wireguard',
      'wintun',
      'tailscale',
      'zerotier',
      'openvpn',
      'ipsec',
      'mullvad',
      'proton',
      'nebula',
      'tunnel',
      'vpn',
    ]) {
      if (lower.contains(needle)) return true;
    }
    return false;
  }
}

/// The default application-support directory a store uses when the caller did
/// not inject one.
///
/// Every screen and service used to default to Flutter's
/// `getApplicationSupportDirectory()` directly, which reads the platform's own
/// notion of the app id (the GTK `APPLICATION_ID` for a registered GApplication,
/// the executable name for a plain window or a headless run) and cannot see
/// `OR_DATA_ROOT`. Going through [HostPlatform.appSupportDirectory] keeps one
/// root for the UI and the Rust bridge on every host, honours `OR_DATA_ROOT`
/// for an isolated run, and leaves Windows on Flutter's lookup.
Future<Directory> defaultSupportDirectory() async {
  final directory = HostPlatform.current().appSupportDirectory;
  if (directory.isNotEmpty) return Directory(directory);
  return getApplicationSupportDirectory();
}
