import 'dart:async';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../project/web_files.dart';
import '../project/web_upload.dart';
import '../support/browser_file_picker_stub.dart'
    if (dart.library.js_interop) '../support/browser_file_picker_web.dart';
import '../support/byte_size.dart';
import '../support/web_low_data.dart';
import '../widgets/or_widgets.dart';
import 'web_download_dialog.dart';

class WebFilesScreen extends StatefulWidget {
  const WebFilesScreen({
    super.key,
    required this.client,
    required this.uploads,
    required this.onOpenProject,
  });

  final HostFilesClient client;
  final WebUploadController uploads;
  final Future<void> Function(String path) onOpenProject;

  @override
  State<WebFilesScreen> createState() => _WebFilesScreenState();
}

class _WebFilesScreenState extends State<WebFilesScreen> {
  String _section = 'host';
  String _scope = 'projects';
  final List<HostBrowseItem> _items = [];
  int _total = 0;
  int? _nextOffset;
  List<String> _roots = const [];
  bool _loading = false;
  String? _error;
  final Set<String> _opening = {};

  @override
  void initState() {
    super.initState();
    unawaited(_loadHost(reset: true));
  }

  Future<void> _loadHost({required bool reset}) async {
    if (_loading) return;
    setState(() {
      _loading = true;
      _error = null;
      if (reset) {
        _items.clear();
        _total = 0;
        _nextOffset = null;
      }
    });
    try {
      final page = await widget.client.browse(
        _scope,
        offset: reset ? 0 : (_nextOffset ?? 0),
        limit: 100,
      );
      if (!mounted) return;
      setState(() {
        if (reset) _items.clear();
        final known = _items
            .map(
              (item) =>
                  '${item.kind}:${item.path.isEmpty ? item.mediaId : item.path}',
            )
            .toSet();
        for (final item in page.items) {
          final key =
              '${item.kind}:${item.path.isEmpty ? item.mediaId : item.path}';
          if (known.add(key)) _items.add(item);
        }
        _total = page.total;
        _nextOffset = page.nextOffset;
        _roots = page.roots;
      });
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        setState(() => _error = projectErrorMessage(error));
      }
    } catch (_) {
      if (mounted) {
        setState(() => _error = 'Host storage could not be read.');
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _openProject(HostBrowseItem item) async {
    if (_opening.contains(item.path)) return;
    setState(() => _opening.add(item.path));
    try {
      await widget.onOpenProject(item.path);
    } on ProjectGatewayException catch (error) {
      if (mounted) {
        OrSnackBar.show(context, projectErrorMessage(error));
      }
    } catch (_) {
      if (mounted) {
        OrSnackBar.show(context, 'The host project could not be opened.');
      }
    } finally {
      if (mounted) setState(() => _opening.remove(item.path));
    }
  }

  Future<void> _pickFiles() async {
    List<BrowserUploadFile> picked;
    try {
      picked = await pickBrowserUploadFiles(
        accept: '.orproj,video/*,audio/*,image/*,application/json,application/octet-stream',
      );
    } catch (_) {
      if (mounted) {
        OrSnackBar.show(context, 'Files on this device could not be selected.');
      }
      return;
    }
    if (picked.isEmpty || !mounted) return;
    widget.uploads.enqueue([
      for (final file in picked)
        WebUploadFile(
          name: file.name,
          size: file.size,
          readRange: file.readRange,
        ),
    ]);
    setState(() => _section = 'device');
  }

  void _showDownload(HostBrowseItem item) {
    final url = item.resolvedDownloadUrl;
    if (url.isEmpty) return;
    unawaited(
      showWebDownloadDialog(
        context,
        url: url,
        name: item.downloadName,
        size: item.size,
        lowData: webLowDataMode().enabled,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return OrPageLayout(
      scrollKey: const ValueKey('web-files-scroll'),
      title: 'Host & device',
      subtitle: 'Host storage, this device, uploads and downloads',
      action: ListenableBuilder(
        listenable: webLowDataMode(),
        builder: (context, _) => webLowDataMode().enabled
            ? const OrBadge('Low data', color: OrColors.warning)
            : const SizedBox.shrink(),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text(
            'Host storage is the disk of the machine running OR Core. This device '
            'is the phone or laptop using this browser. Files only change sides '
            'when you upload or download them.',
            key: ValueKey('web-files-lede'),
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
              height: 1.45,
            ),
          ),
          const SizedBox(height: OrSpacing.x4),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x2,
            children: [
              _PillTab(
                key: const ValueKey('web-files-tab-host'),
                label: 'Host storage',
                selected: _section == 'host',
                onTap: () {
                  setState(() => _section = 'host');
                  if (_items.isEmpty) unawaited(_loadHost(reset: true));
                },
              ),
              _PillTab(
                key: const ValueKey('web-files-tab-device'),
                label: 'This device',
                selected: _section == 'device',
                onTap: () => setState(() => _section = 'device'),
              ),
            ],
          ),
          const SizedBox(height: OrSpacing.x4),
          if (_section == 'host') _hostBody() else _deviceBody(),
        ],
      ),
    );
  }

  Widget _hostBody() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        OrPanel(
          title: 'Host storage',
          trailing: TextButton.icon(
            key: const ValueKey('web-files-refresh'),
            onPressed: _loading
                ? null
                : () => unawaited(_loadHost(reset: true)),
            icon: const Icon(Icons.refresh, size: 16),
            label: const Text('Refresh'),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Only permitted project, media and export folders are readable. '
                'Paths outside them are refused by the host.',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              Wrap(
                spacing: OrSpacing.x2,
                runSpacing: OrSpacing.x2,
                children: [
                  _PillTab(
                    key: const ValueKey('web-files-scope-projects'),
                    label: 'Host projects',
                    selected: _scope == 'projects',
                    onTap: () {
                      setState(() => _scope = 'projects');
                      unawaited(_loadHost(reset: true));
                    },
                  ),
                  _PillTab(
                    key: const ValueKey('web-files-scope-media'),
                    label: 'Host media',
                    selected: _scope == 'media',
                    onTap: () {
                      setState(() => _scope = 'media');
                      unawaited(_loadHost(reset: true));
                    },
                  ),
                  _PillTab(
                    key: const ValueKey('web-files-scope-exports'),
                    label: 'Host exports',
                    selected: _scope == 'exports',
                    onTap: () {
                      setState(() => _scope = 'exports');
                      unawaited(_loadHost(reset: true));
                    },
                  ),
                ],
              ),
              if (_roots.isNotEmpty) ...[
                const SizedBox(height: OrSpacing.x3),
                Text(
                  'Host roots this page may browse: ${_roots.join(' · ')}',
                  key: const ValueKey('web-files-roots'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            ],
          ),
        ),
        const SizedBox(height: OrSpacing.x3),
        OrPanel(
          title: switch (_scope) {
            'media' => 'Host media',
            'exports' => 'Host exports',
            _ => 'Host projects',
          },
          trailing: Text('$_total item(s)'),
          padding: EdgeInsets.zero,
          child: _hostList(),
        ),
      ],
    );
  }

  Widget _hostList() {
    if (_loading && _items.isEmpty) {
      return const Padding(
        padding: EdgeInsets.all(OrSpacing.x6),
        child: Center(child: CircularProgressIndicator()),
      );
    }
    if (_error != null) {
      return Padding(
        padding: const EdgeInsets.all(OrSpacing.x4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              _error!,
              key: const ValueKey('web-files-error'),
              style: const TextStyle(
                color: OrColors.danger,
                fontSize: OrType.metadataSize,
              ),
            ),
            const SizedBox(height: OrSpacing.x2),
            OutlinedButton(
              onPressed: () => unawaited(_loadHost(reset: true)),
              child: const Text('Try again'),
            ),
          ],
        ),
      );
    }
    if (_items.isEmpty) {
      return OrEmptyState(
        title: _scope == 'media'
            ? 'No host media in the open project'
            : _scope == 'exports'
            ? 'No host exports yet'
            : 'No host projects yet',
        message: _scope == 'media'
            ? 'Open a project on the host to browse its imported media.'
            : _scope == 'exports'
            ? 'Finished exports beside the project appear here for download.'
            : 'Projects created or opened on this host appear here.',
      );
    }
    return Column(
      children: [
        for (var index = 0; index < _items.length; index += 1) ...[
          if (index > 0) const Divider(height: 1),
          _HostItemRow(
            item: _items[index],
            busy: _opening.contains(_items[index].path),
            onOpen: _items[index].kind == 'project'
                ? () => unawaited(_openProject(_items[index]))
                : null,
            onDownload:
                _items[index].kind == 'project' ||
                    _items[index].resolvedDownloadUrl.isEmpty
                ? null
                : () => _showDownload(_items[index]),
          ),
        ],
        if (_nextOffset != null)
          Padding(
            padding: const EdgeInsets.all(OrSpacing.x3),
            child: OutlinedButton(
              key: const ValueKey('web-files-more'),
              onPressed: _loading
                  ? null
                  : () => unawaited(_loadHost(reset: false)),
              child: const Text('Load more on host'),
            ),
          ),
      ],
    );
  }

  Widget _deviceBody() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        OrPanel(
          title: 'This device → Host storage',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Select files on this device to upload them to the host. Media '
                'imports into the open host project; a .orproj file is validated '
                'and opened through the normal project import path without '
                'overwriting an existing project.',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              FilledButton.icon(
                key: const ValueKey('web-files-choose'),
                onPressed: _pickFiles,
                icon: const Icon(Icons.upload_file_outlined, size: 18),
                label: const Text('Choose files on this device'),
              ),
            ],
          ),
        ),
        const SizedBox(height: OrSpacing.x3),
        OrPanel(
          title: 'Upload queue',
          padding: EdgeInsets.zero,
          child: ListenableBuilder(
            listenable: widget.uploads,
            builder: (context, _) {
              final jobs = widget.uploads.jobs;
              if (jobs.isEmpty) {
                return const OrEmptyState(
                  title: 'No uploads yet',
                  message: 'Choose files on this device to upload them to host storage.',
                  icon: Icons.cloud_upload_outlined,
                );
              }
              return Column(
                children: [
                  for (var index = 0; index < jobs.length; index += 1) ...[
                    if (index > 0) const Divider(height: 1),
                    _UploadRow(
                      job: jobs[index],
                      onCancel: () =>
                          unawaited(widget.uploads.cancel(jobs[index].id)),
                      onRetry: () => widget.uploads.retry(jobs[index].id),
                      onDismiss: () => widget.uploads.dismiss(jobs[index].id),
                    ),
                  ],
                ],
              );
            },
          ),
        ),
      ],
    );
  }
}

class _PillTab extends StatelessWidget {
  const _PillTab({
    super.key,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      selected: selected,
      button: true,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(OrRadii.control),
        child: Container(
          constraints: const BoxConstraints(minHeight: OrControlSizes.button),
          padding: const EdgeInsets.symmetric(
            horizontal: OrSpacing.x4,
            vertical: OrSpacing.x2,
          ),
          decoration: BoxDecoration(
            color: selected
                ? OrColors.surfaceSelected
                : OrColors.backgroundRaised,
            border: Border.all(
              color: selected ? OrColors.borderStrong : OrColors.border,
            ),
            borderRadius: BorderRadius.circular(OrRadii.control),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                label,
                style: TextStyle(
                  color: selected ? OrColors.text : OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                  fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _HostItemRow extends StatelessWidget {
  const _HostItemRow({
    required this.item,
    required this.busy,
    this.onOpen,
    this.onDownload,
  });

  final HostBrowseItem item;
  final bool busy;
  final VoidCallback? onOpen;
  final VoidCallback? onDownload;

  IconData get _icon => switch (item.kind) {
    'project' => Icons.video_file_outlined,
    'media' => Icons.perm_media_outlined,
    _ => Icons.ios_share_outlined,
  };

  String get _detail {
    final parts = <String>[
      if (item.path.isNotEmpty) item.path,
      if (item.isDirectory) 'PNG sequence (ZIP)' else byteSizeLabel(item.size),
      if (item.modifiedMs > 0)
        DateTime.fromMillisecondsSinceEpoch(item.modifiedMs)
            .toLocal()
            .toString()
            .split('.')
            .first,
    ];
    return parts.join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x4,
        vertical: OrSpacing.x3,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(_icon, size: 20, color: OrColors.textSecondary),
              const SizedBox(width: OrSpacing.x3),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Flexible(
                          child: Text(
                            item.name,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: OrColors.text,
                              fontSize: OrType.metadataSize,
                              fontWeight: FontWeight.w500,
                            ),
                          ),
                        ),
                        if (item.open) ...[
                          const SizedBox(width: OrSpacing.x2),
                          const OrBadge('Open'),
                        ],
                      ],
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Text(
                      _detail,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
          if (onOpen != null || onDownload != null)
            Padding(
              padding: const EdgeInsets.only(top: OrSpacing.x2, left: 32),
              child: Wrap(
                spacing: OrSpacing.x2,
                runSpacing: OrSpacing.x2,
                children: [
                  if (onOpen != null)
                    FilledButton(
                      key: ValueKey('web-files-open-${item.path}'),
                      onPressed: busy ? null : onOpen,
                      child: Text(busy ? 'Opening…' : 'Open'),
                    ),
                  if (onDownload != null)
                    OutlinedButton.icon(
                      key: ValueKey('web-files-download-${item.name}'),
                      onPressed: onDownload,
                      icon: const Icon(Icons.download_outlined, size: 16),
                      label: const Text('Download to this device'),
                    ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class _UploadRow extends StatelessWidget {
  const _UploadRow({
    required this.job,
    required this.onCancel,
    required this.onRetry,
    required this.onDismiss,
  });

  final WebUploadJob job;
  final VoidCallback onCancel;
  final VoidCallback onRetry;
  final VoidCallback onDismiss;

  String get _status {
    final percent = (job.progress * 100).round();
    return switch (job.status) {
      WebUploadStatus.queued => 'Waiting',
      WebUploadStatus.starting => 'Starting upload session…',
      WebUploadStatus.uploading =>
        'Uploading $percent% · ${byteSizeLabel(job.received)} of ${byteSizeLabel(job.size)}',
      WebUploadStatus.finishing => 'Verifying size and SHA-256 on the host…',
      WebUploadStatus.done =>
        job.kind == WebUploadKind.project
            ? 'Uploaded and opened on host: ${job.resultPath}'
            : 'Uploaded and imported on host${job.resultPath.isEmpty ? '' : ': ${job.resultPath}'}',
      WebUploadStatus.cancelled => 'Cancelled',
      WebUploadStatus.error => job.error.isEmpty ? 'Upload failed' : job.error,
    };
  }

  @override
  Widget build(BuildContext context) {
    final active =
        job.status == WebUploadStatus.queued ||
        job.status == WebUploadStatus.starting ||
        job.status == WebUploadStatus.uploading ||
        job.status == WebUploadStatus.finishing;
    final retryable =
        job.status == WebUploadStatus.error ||
        job.status == WebUploadStatus.cancelled;
    final kindLabel = job.kind == WebUploadKind.project
        ? 'Project (.orproj) → Host projects'
        : 'Media → Host project';
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x4,
        vertical: OrSpacing.x3,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  job.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: OrColors.text,
                    fontSize: OrType.metadataSize,
                    fontWeight: FontWeight.w500,
                  ),
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Text(
                '${byteSizeLabel(job.received)} / ${byteSizeLabel(job.size)}',
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ],
          ),
          const SizedBox(height: OrSpacing.x1),
          Text(
            kindLabel,
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
          const SizedBox(height: OrSpacing.x2),
          LinearProgressIndicator(
            value: job.status == WebUploadStatus.done ? 1 : job.progress,
          ),
          const SizedBox(height: OrSpacing.x2),
          Text(
            _status,
            key: ValueKey('web-upload-status-${job.id}'),
            style: TextStyle(
              color: job.status == WebUploadStatus.error
                  ? OrColors.danger
                  : OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
          if (active || retryable || job.status == WebUploadStatus.done) ...[
            const SizedBox(height: OrSpacing.x2),
            Wrap(
              spacing: OrSpacing.x2,
              runSpacing: OrSpacing.x2,
              children: [
                if (active)
                  OutlinedButton(
                    key: ValueKey('web-upload-cancel-${job.id}'),
                    onPressed: onCancel,
                    child: const Text('Cancel'),
                  ),
                if (retryable) ...[
                  FilledButton(
                    key: ValueKey('web-upload-retry-${job.id}'),
                    onPressed: onRetry,
                    child: const Text('Retry'),
                  ),
                  OutlinedButton(
                    key: ValueKey('web-upload-dismiss-${job.id}'),
                    onPressed: onDismiss,
                    child: const Text('Dismiss'),
                  ),
                ],
                if (job.status == WebUploadStatus.done)
                  OutlinedButton(
                    key: ValueKey('web-upload-dismiss-${job.id}'),
                    onPressed: onDismiss,
                    child: const Text('Dismiss'),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}
