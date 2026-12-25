/// Where a page thinks it is, read off the document it was served from.
///
/// The browser page IS the window's surface: the socket that delivered the page is the one the
/// settings row calls "Remote (web)". So the row's address is not a preference to be read from
/// the host — it is the origin this page arrived on, and the only honest source for it is
/// `Uri.base`.
///
/// `null` when the page did not arrive over HTTP: a `file://` document (the desktop window, or
/// a test harness) is not a surface, and pretending it is would light the switch in the wrong
/// window.
typedef WebSurfaceOrigin = ({String host, int port, String address});

WebSurfaceOrigin? webSurfaceOriginOf(Uri base) {
  if (base.scheme != 'http' && base.scheme != 'https') return null;
  final port = base.hasPort
      ? base.port
      : base.scheme == 'https'
      ? 443
      : 80;
  return (
    host: base.host,
    port: port,
    address: base.hasPort
        ? '${base.scheme}://${base.host}:$port'
        : '${base.scheme}://${base.host}',
  );
}
