import 'remote_project_gateway.dart';

class HostBrowseItem {
  const HostBrowseItem({
    required this.kind,
    required this.name,
    required this.path,
    this.mediaId = '',
    this.size = 0,
    this.modifiedMs = 0,
    this.open = false,
    this.isDirectory = false,
    this.downloadUrl = '',
  });

  final String kind;
  final String name;
  final String path;
  final String mediaId;
  final int size;
  final int modifiedMs;
  final bool open;
  final bool isDirectory;
  final String downloadUrl;

  static HostBrowseItem? tryParse(Object? value) {
    if (value is! Map) return null;
    final kind = value['kind'];
    final name = value['name'];
    if (kind is! String || name is! String) return null;
    final path = value['path'];
    final mediaId = value['media_id'];
    final size = value['size'];
    final modified = value['modified_ms'];
    final isDirectory = value['is_directory'];
    final download = value['download_url'];
    return HostBrowseItem(
      kind: kind,
      name: name,
      path: path is String ? path : '',
      mediaId: mediaId is String ? mediaId : '',
      size: size is num ? size.toInt() : 0,
      modifiedMs: modified is num ? modified.toInt() : 0,
      open: value['open'] == true,
      isDirectory: isDirectory == true,
      downloadUrl: download is String ? download : '',
    );
  }

  String get resolvedDownloadUrl {
    if (downloadUrl.isNotEmpty) return downloadUrl;
    if (mediaId.isNotEmpty) {
      return '/api/media/${Uri.encodeComponent(mediaId)}/stream';
    }
    return '';
  }

  String get downloadName {
    if (isDirectory && !name.toLowerCase().endsWith('.zip')) return '$name.zip';
    return name;
  }
}

class HostBrowsePage {
  const HostBrowsePage({
    required this.items,
    required this.total,
    this.nextOffset,
    this.roots = const [],
  });

  final List<HostBrowseItem> items;
  final int total;
  final int? nextOffset;
  final List<String> roots;
}

class HostFilesClient {
  HostFilesClient(this.transport);

  final RemoteProjectTransport transport;

  Future<HostBrowsePage> browse(
    String scope, {
    int offset = 0,
    int limit = 100,
    String? query,
  }) async {
    final params = <String>[
      'scope=${Uri.encodeQueryComponent(scope)}',
      'offset=$offset',
      'limit=$limit',
      if (query != null && query.trim().isNotEmpty)
        'query=${Uri.encodeQueryComponent(query.trim())}',
    ];
    final answer = await transport.get('/api/host/browse?${params.join('&')}');
    final rawItems = answer['items'];
    final items = <HostBrowseItem>[];
    if (rawItems is List) {
      for (final item in rawItems) {
        final parsed = HostBrowseItem.tryParse(item);
        if (parsed != null) items.add(parsed);
      }
    }
    final total = answer['total'];
    final next = answer['next_offset'];
    final roots = answer['roots'];
    return HostBrowsePage(
      items: items,
      total: total is num ? total.toInt() : items.length,
      nextOffset: next is num ? next.toInt() : null,
      roots: [
        if (roots is List)
          for (final root in roots)
            if (root is String) root,
      ],
    );
  }

  Future<void> openProject(String path) async {
    await transport.post('/api/projects/open', {'path': path});
  }
}
