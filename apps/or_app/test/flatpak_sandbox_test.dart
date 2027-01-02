import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_error_message.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/support/host_platform.dart';
import 'package:or_app/updates/github_release.dart';

HostPlatform _linuxHost({Map<String, String> environment = const {}}) =>
    HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': '/home/user', ...environment},
      executablePath: '/app/opencut-reinforced/or_app',
    );

void main() {
  test(
    'flatpak sandbox evidence needs FLATPAK_ID or the /.flatpak-info mount',
    () {
      expect(
        HostPlatform.flatpakSandboxEvidence('io.github.huou07.or_app', false),
        isTrue,
      );
      expect(HostPlatform.flatpakSandboxEvidence(null, true), isTrue);
      expect(HostPlatform.flatpakSandboxEvidence(null, false), isFalse);
      expect(HostPlatform.flatpakSandboxEvidence('', false), isFalse);
      expect(HostPlatform.flatpakSandboxEvidence('   ', false), isFalse);
    },
  );

  test('a host with FLATPAK_ID is a Flatpak sandbox', () {
    final host = _linuxHost(
      environment: {'FLATPAK_ID': 'io.github.huou07.or_app'},
    );
    expect(host.isFlatpakSandbox, isTrue);
  });

  test('a host with the /.flatpak-info mount is a Flatpak sandbox', () {
    const host = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': '/home/user'},
      executablePath: '/app/opencut-reinforced/or_app',
      flatpakInfoPresent: true,
    );
    expect(host.isFlatpakSandbox, isTrue);
  });

  test('an ordinary Linux .deb host is not a Flatpak sandbox', () {
    const host = HostPlatform(
      isWindows: false,
      isMacOS: false,
      isLinux: true,
      environment: {'HOME': '/home/user'},
      executablePath: '/opt/opencut-reinforced/or_app',
      flatpakInfoPresent: false,
    );
    expect(host.isFlatpakSandbox, isFalse);
  });

  test('the updater on a Flatpak host asks for the Flatpak bundle', () {
    const release = GithubRelease(
      tagName: 'v0.1.9',
      title: '0.1.9',
      pageUrl:
          'https://github.com/huou07/Opencut-Reinforced/releases/tag/v0.1.9',
      notes: '',
      assets: [
        GithubReleaseAsset(
          name: 'Opencut-Reinforced-0.1.9-linux-x64.deb',
          url: 'https://github.com/huou07/Opencut-Reinforced/releases/download/v0.1.9/Opencut-Reinforced-0.1.9-linux-x64.deb',
          sizeBytes: 1,
        ),
        GithubReleaseAsset(
          name: 'Opencut-Reinforced-0.1.9-x86_64.flatpak',
          url: 'https://github.com/huou07/Opencut-Reinforced/releases/download/v0.1.9/Opencut-Reinforced-0.1.9-x86_64.flatpak',
          sizeBytes: 1,
        ),
      ],
    );
    final asset = release.assetFor(
      isLinux: true,
      isFlatpak: true,
      architecture: 'x64',
    );
    expect(asset?.name, endsWith('.flatpak'));
  });

  test('the sandbox refusal has a sentence that names the .deb build', () {
    final sentence = projectErrorMessage(
      const ProjectGatewayException(
        'ASSISTANT_SANDBOX_HOST_REQUIRED',
        'the host refused',
      ),
    );
    expect(sentence, contains('Flatpak sandbox'));
    expect(sentence, contains('.deb'));
  });
}
