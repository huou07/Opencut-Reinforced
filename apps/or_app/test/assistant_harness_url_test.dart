import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_settings.dart';

void main() {
  test('every harness kind that can be installed names one address', () {
    // Four surfaces told a person where to download an ACP harness: the settings
    // dialog's own button and the two resource panels' install links, each of
    // which carried its own copy of the DeepSeek address. A URL is not a rule the
    // compiler checks, so the copies could drift apart without anything noticing.
    final addresses = <String, String>{
      for (final kind in AssistantHarnessKind.values)
        kind.name: harnessDownloadUrl(kind),
    };
    for (final address in addresses.values) {
      expect(address, startsWith('https://'));
      expect(Uri.tryParse(address)?.host, isNotEmpty, reason: address);
    }
    // The three explicit harnesses keep their own addresses; the automatic and
    // custom kinds and the app's own preference share the one the resource
    // panels offer, which is what makes it worth a named constant rather than
    // three literals that happen to match today.
    expect(addresses['claudeCode'], isNot(addresses['codex']));
    expect(addresses['codex'], isNot(addresses['opencode']));
    expect(addresses['antigravity'], isNot(addresses['pi']));
    expect(addresses['antigravity'], contains('antigravity.google'));
    expect(addresses['dsh'], defaultAssistantInstallUrl);
    expect(addresses['auto'], defaultAssistantInstallUrl);
    expect(addresses['custom'], defaultAssistantInstallUrl);
  });

  test('the resource panels offer the address the app prefers', () {
    // A panel that named a different harness from the one `auto` prefers would
    // send a person to install something the app then does not start.
    expect(
      harnessDownloadUrl(AssistantHarnessKind.dsh),
      defaultAssistantInstallUrl,
    );
  });
}
