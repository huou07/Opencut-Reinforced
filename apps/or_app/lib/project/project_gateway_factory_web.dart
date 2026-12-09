import 'project_gateway.dart';

/// The gateway a browser uses.
///
/// There is none yet: the seam exists so the desktop UI compiles for the web and
/// the missing piece is named in one place instead of being spread over every
/// call site. `RemoteProjectGateway` is written and tested; what it still lacks is
/// a transport wired into the host surface, which is the next step in
/// `docs/architecture/remote-web-shares-the-window.md`.
ProjectGateway createProjectGateway() => throw UnsupportedError(
  'the browser surface attaches asynchronously: '
  'attachToHostSurface(WebSurfaceTransport()) is written and tested, and the '
  'window has to hand it a session. See '
  'docs/architecture/remote-web-shares-the-window.md',
);
