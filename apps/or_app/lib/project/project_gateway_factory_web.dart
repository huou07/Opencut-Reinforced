import 'project_gateway.dart';
import 'remote_project_gateway.dart';
import 'web_surface_transport.dart';

/// The gateway a browser uses: the host's own project, over the surface that served
/// this page.
///
/// The returned gateway attaches lazily — `openProject` reads `/api/session` and takes
/// the project the window already has open — so this stays synchronous, and a host that
/// is still starting is a sentence on the first call rather than a page that could not
/// be constructed.
///
/// What it does not cover yet is a list, not a guess: every method it has not routed
/// throws an `UnsupportedError` that names
/// `docs/architecture/remote-web-shares-the-window.md`, so the first screen that needs
/// one says exactly which. The read path is at
/// `docs/evidence/2026-12-09/the-ui-compiles-for-the-browser.md`.
ProjectGateway createProjectGateway() =>
    RemoteProjectGateway(transport: WebSurfaceTransport());
