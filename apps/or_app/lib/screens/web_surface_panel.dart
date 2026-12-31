import 'dart:async';
import 'dart:io' show InternetAddressType, NetworkInterface;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/or_colors.dart';
import '../design/or_typography.dart';
import '../design/or_spacing.dart';
import '../project/project_error_message.dart';
import '../support/host_platform.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';

/// The Settings row that turns the embedded web surface on and off.
///
/// It is one switch, one port, and the address to open. The surface itself is a
/// server beside the live project, not a second editor: what a browser does there
/// is dispatched into the same Rust core this window is using, so an edit made from
/// the sofa is the edit this window shows.
///
/// The panel is deliberately quiet when it cannot work. A session that is gone, or
/// a gateway that does not implement the surface, draws a sentence rather than a
/// switch that would fail on press.
class WebSurfacePanel extends StatefulWidget {
  const WebSurfacePanel({
    super.key,
    required this.gateway,
    required this.session,
    this.preferredPort = 8737,
    this.onPreferenceChanged,
  });

  final ProjectGateway gateway;

  /// The open project, or null when the window has none.
  ///
  /// A surface with no project has nothing to serve, so the panel says so instead
  /// of offering a switch.
  final ProjectSessionHandle? session;

  /// The port the stored preference asks for, used until the core answers with
  /// the port it actually bound.
  final int preferredPort;

  /// Told which way the switch ends up, so the choice outlives the window.
  ///
  /// The switch used to be runtime state: turn it on, restart, and it was off
  /// again. A person who wants the surface wants it every time, so the row
  /// writes the answer back through this callback and `app_shell` reads it when
  /// a project opens.
  final void Function({required bool start, required int port})?
  onPreferenceChanged;

  @override
  State<WebSurfacePanel> createState() => _WebSurfacePanelState();
}

class _WebSurfacePanelState extends State<WebSurfacePanel> {
  /// The port the row starts from. The core applies the same default, so a person
  /// who flips the switch without touching the field gets the port they expect.
  static const _defaultPort = 8737;

  late final TextEditingController _port = TextEditingController(
    text: '${widget.preferredPort}',
  );
  ProjectWebSurfaceState _state = const ProjectWebSurfaceState.stopped();
  bool _busy = false;
  String? _failure;
  List<({String label, String address})> _addresses = const [];

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  @override
  void didUpdateWidget(WebSurfacePanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.session != widget.session) {
      unawaited(_refresh());
    }
  }

  @override
  void dispose() {
    _port.dispose();
    super.dispose();
  }

  Future<void> _refresh() async {
    final session = widget.session;
    try {
      final ProjectWebSurfaceState state;
      if (session == null) {
        final gateway = widget.gateway;
        state = gateway is DetachedWebSurfaceGateway
            ? await (gateway as DetachedWebSurfaceGateway)
                  .webSurfaceStateDetached()
            : const ProjectWebSurfaceState.stopped();
      } else {
        state = await widget.gateway.webSurfaceState(session);
      }
      if (!mounted) return;
      setState(() {
        _state = state;
        _port.text = '${state.port}';
        _failure = null;
      });
      if (state.running) unawaited(_loadInterfaceAddresses());
    } on ProjectGatewayException catch (error) {
      // The code names the cause; the sentence table says it in words a person
      // can act on. Printing `error.message` puts the engine's own fragment on
      // screen, which the refusal-surface lane refuses.
      if (mounted) setState(() => _failure = projectErrorMessage(error));
    }
  }

  Future<void> _toggle(bool start) async {
    final session = widget.session;
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final asked = int.tryParse(_port.text.trim()) ?? _defaultPort;
      final gateway = widget.gateway;
      final ProjectWebSurfaceState state;
      if (session == null) {
        if (gateway is! DetachedWebSurfaceGateway) {
          throw const ProjectGatewayException(
            'WEB_SURFACE_UNAVAILABLE',
            'this window cannot serve the remote surface',
          );
        }
        final detached = gateway as DetachedWebSurfaceGateway;
        state = start
            ? await detached.startDetachedWebSurface(
                host: '127.0.0.1',
                port: asked,
              )
            : await detached.stopDetachedWebSurface();
      } else {
        state = start
            ? await widget.gateway.startWebSurface(
                session,
                host: '127.0.0.1',
                port: asked,
              )
            : await widget.gateway.stopWebSurface(session);
      }
      if (!mounted) return;
      setState(() {
        _state = state;
        _port.text = '${state.port}';
      });
      widget.onPreferenceChanged?.call(start: state.running, port: state.port);
      if (state.running) {
        unawaited(_loadInterfaceAddresses());
      } else {
        setState(() => _addresses = const []);
      }
    } on ProjectGatewayException catch (error) {
      // A refused bind names the code, so "the port is taken" is distinguishable
      // from "this build has no surface at all".
      if (mounted) {
        // The table says the port is taken; this row can say WHICH port, because it is
        // the number the person typed beside it. Kept as the table's sentence plus that
        // one fact rather than as a second copy of the wording.
        final sentence = projectErrorMessage(error);
        setState(() {
          _failure = error.code == 'WEB_BIND_FAILED'
              ? 'Port ${_port.text.trim()} is already in use on this machine.'
              : sentence;
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _copyAddress() async {
    final address = _state.address;
    if (address == null) return;
    await _copyText('http://$address/');
  }

  Future<void> _copyText(String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (mounted) OrSnackBar.show(context, 'Copied $text');
  }

  /// Lists the host's other interfaces beside the outbound address the core
  /// chose. A phone on WireGuard reaches `10.8.0.1:8737` while the kernel's
  /// default route reports the LAN address; naming both removes the `ip addr`
  /// step between turning the surface on and opening it on the phone.
  Future<void> _loadInterfaceAddresses() async {
    if (kIsWeb) return;
    final state = _state;
    if (!state.running) return;
    final port = state.port;
    final primaryParts = state.address?.split(':') ?? const <String>[];
    final primary = primaryParts.isEmpty ? null : primaryParts.first;
    try {
      final interfaces = await NetworkInterface.list(
        type: InternetAddressType.IPv4,
        includeLoopback: false,
        includeLinkLocal: false,
      );
      // Only named VPN interfaces are offered as alternate addresses: the
      // server binds loopback plus those names (never `en*`/`wl*`/`eth*` LAN and
      // never macOS's system `utun*` tunnels, which are not a user-chosen VPN).
      // `HostPlatform.isNamedVpnInterfaceName` mirrors the Rust adapters'
      // classification, so Windows' friendly adapter names ("WireGuard Tunnel",
      // "Tailscale", "ZeroTier One") are offered too.
      int priority(String name) =>
          HostPlatform.isNamedVpnInterfaceName(name) ? 0 : 9;

      final rows = <({String label, String address})>[];
      for (final interface in interfaces) {
        if (priority(interface.name) >= 9) continue;
        for (final address in interface.addresses) {
          if (address.address == primary) continue;
          rows.add((
            label: interface.name,
            address: '${address.address}:$port',
          ));
        }
      }
      rows.sort((a, b) {
        final byPriority = priority(a.label).compareTo(priority(b.label));
        if (byPriority != 0) return byPriority;
        return a.label.compareTo(b.label);
      });
      if (!mounted) return;
      setState(() => _addresses = rows);
    } catch (_) {
      if (mounted) setState(() => _addresses = const []);
    }
  }

  @override
  Widget build(BuildContext context) {
    final address = _state.address;
    return OrPanel(
      key: const ValueKey('settings-web-surface'),
      title: 'Remote (web)',
      trailing: OrBadge(_state.running ? 'Listening' : 'Off'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'Serves this project to a browser on another machine. It is the same '
            'project, the same Rust core and the same edits: the page is a second '
            'view, not a second editor. It listens on 127.0.0.1 (this machine) and '
            'on named VPN interfaces only; it is never opened to the LAN or the '
            'internet, and there is no sign-in.',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
            ),
          ),
          const SizedBox(height: OrSpacing.x3),
          // `OrPanel` is a decorated box, and a `ListTile` paints its background
          // and ink on the nearest `Material` above it: without this wrapper its
          // ripple lands under the panel's fill and the framework asserts
          // "ListTile background color or ink splashes may be invisible", the
          // same reason every switch in `settings_screen.dart` is wrapped.
          Material(
            type: MaterialType.transparency,
            child: SwitchListTile(
              key: const ValueKey('settings-web-surface-toggle'),
              contentPadding: EdgeInsets.zero,
              title: const Text('Serve to this machine and VPN'),
              subtitle: Text(
                _state.running
                    ? 'Listening on port ${_state.port}.'
                    : 'Off. The port below is used when you turn it on.',
              ),
              value: _state.running,
              onChanged: _busy ? null : (value) => unawaited(_toggle(value)),
            ),
          ),
          Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              SizedBox(
                width: 96,
                child: TextField(
                  key: const ValueKey('settings-web-surface-port'),
                  controller: _port,
                  enabled: !_state.running && !_busy,
                  keyboardType: TextInputType.number,
                  inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                  decoration: const InputDecoration(
                    labelText: 'Port',
                    isDense: true,
                  ),
                ),
              ),
              const SizedBox(width: OrSpacing.x3),
              if (address != null)
                // Flexible rather than a bare row child: an unbounded address at a
                // 200 % text setting would otherwise overrun the panel instead of
                // wrapping inside it.
                Flexible(
                  child: SelectableText(
                    'http://$address/',
                    key: const ValueKey('settings-web-surface-address'),
                    style: const TextStyle(
                      color: OrColors.selection,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ),
            ],
          ),
          if (address != null) ...[
            const SizedBox(height: OrSpacing.x2),
            OutlinedButton.icon(
              key: const ValueKey('settings-web-surface-copy'),
              onPressed: () => unawaited(_copyAddress()),
              icon: const Icon(Icons.copy_all_outlined, size: 16),
              label: const Text('Copy address'),
            ),
          ],
          if (_addresses.isNotEmpty) ...[
            const SizedBox(height: OrSpacing.x2),
            const Text(
              'Also reachable on (VPN interface)',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
            const SizedBox(height: OrSpacing.x1),
            Wrap(
              key: const ValueKey('settings-web-surface-alt-addresses'),
              spacing: OrSpacing.x1,
              runSpacing: OrSpacing.x1,
              children: [
                for (final entry in _addresses)
                  OutlinedButton.icon(
                    key: ValueKey(
                      'settings-web-surface-alt-${entry.label}-${entry.address}',
                    ),
                    onPressed: () =>
                        unawaited(_copyText('http://${entry.address}/')),
                    icon: const Icon(Icons.lan_outlined, size: 14),
                    label: Text(
                      '${entry.label} · ${entry.address}',
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
              ],
            ),
          ],
          if (_failure != null) ...[
            const SizedBox(height: OrSpacing.x2),
            Text(
              _failure!,
              key: const ValueKey('settings-web-surface-error'),
              style: const TextStyle(
                color: OrColors.danger,
                fontSize: OrType.metadataSize,
              ),
            ),
          ],
        ],
      ),
    );
  }
}
