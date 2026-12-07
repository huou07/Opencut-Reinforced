import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/support/imported_media.dart';

/// A gateway that answers one page of media, nothing else.
class _PagedGateway implements ProjectGateway {
  _PagedGateway(this.items, {this.totalCount});

  final List<ProjectMediaItem> items;
  final int? totalCount;
  final List<int> offsetsAsked = [];

  @override
  Future<ProjectMediaPage> listMediaPage(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
    String? query,
  }) async {
    offsetsAsked.add(offset);
    final total = totalCount ?? items.length;
    final start = offset.clamp(0, items.length);
    final end = (offset + limit).clamp(0, items.length);
    return ProjectMediaPage(
      projectId: 'p',
      projectInstanceId: 'i',
      projectRevision: BigInt.one,
      items: items.sublist(start, end),
      totalCount: total,
      offset: offset,
      limit: limit,
      nextOffset: end >= items.length ? null : end,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName} is not used here');
}

ProjectMediaItem _item(
  String id,
  String uri, {
  ProjectRationalTime? audio,
  ProjectRationalTime? container,
}) => ProjectMediaItem(
  mediaId: id,
  sourceUri: uri,
  formatNames: const ['wav'],
  duration: null,
  videoDetails: null,
  audioDetails: '48000 Hz mono',
  firstAudioDuration: audio,
  containerDuration: container,
);

void main() {
  test('the take that was just imported is the newest match', () async {
    final gateway = _PagedGateway([
      _item('older', 'file:///tmp/bed.wav'),
      _item('newer', 'file:///tmp/bed.wav'),
    ]);
    final found = await findImportedMedia(
      gateway,
      const _Session(),
      '/tmp/bed.wav',
    );
    expect(
      found?.mediaId,
      'newer',
      reason:
          'both rows name the same file; the import that just happened is the '
          'last one, and placing the older take is the defect two copies of this '
          'lookup produced',
    );
  });

  test(
    'only the last page is read when the library is longer than one',
    () async {
      final items = [
        for (var index = 0; index < 250; index++)
          _item('m$index', 'file:///tmp/clip-$index.mp4'),
        _item('mine', 'file:///tmp/bed.wav'),
      ];
      final gateway = _PagedGateway(items, totalCount: items.length);
      final found = await findImportedMedia(
        gateway,
        const _Session(),
        '/tmp/bed.wav',
      );
      expect(found?.mediaId, 'mine');
      expect(
        gateway.offsetsAsked,
        [0, 151],
        reason:
            'the import is at the end of the library, so the last page is the only '
            'one that can hold it; a loop over every page would be work for nothing',
      );
    },
  );

  test('the newest row wins, even when an older one is the exact path', () async {
    // The library is paged oldest first, so the item a workflow just imported is
    // the LAST row. This is the whole reason the lookup reverses the page: two
    // copies of this rule once disagreed about which take to place.
    final gateway = _PagedGateway([
      _item('exact-but-older', 'file:///tmp/bed.wav'),
      _item('newer', 'file:///tmp/archive/bed.wav'),
    ]);
    expect(
      (await findImportedMedia(
        gateway,
        const _Session(),
        '/tmp/bed.wav',
      ))?.mediaId,
      'newer',
      reason:
          'a row whose path ends in the same file name is a match on purpose: a '
          'content:// or percent-escaped URI cannot be compared as a path, so the '
          'name is the fallback the workflow relies on to find its own import',
    );
  });

  test(
    'a same-named file elsewhere is still found when nothing is exact',
    () async {
      final gateway = _PagedGateway([
        _item('other', 'file:///tmp/other/bed.wav'),
      ]);
      expect(
        (await findImportedMedia(
          gateway,
          const _Session(),
          '/tmp/bed.wav',
        ))?.mediaId,
        'other',
      );
    },
  );

  test('a path that is not in the library answers nothing', () async {
    final gateway = _PagedGateway([_item('mine', 'file:///tmp/bed.wav')]);
    expect(
      await findImportedMedia(gateway, const _Session(), '/tmp/other.wav'),
      isNull,
    );
  });

  test('a file shorter than what the generator measured is placed at its length', () {
    final media = _item(
      'm',
      'file:///tmp/take.wav',
      audio: ProjectRationalTime(BigInt.from(1720), 1000),
    );
    expect(
      mediaPlacementMs(media, 4000),
      1720,
      reason:
          'a narrator reads past the end of the file that was written; asking '
          'for 4000 ms of a 1720 ms file asks the timeline for frames that are '
          'not there',
    );
  });

  test('a measured length shorter than the file is kept', () {
    final media = _item(
      'm',
      'file:///tmp/take.wav',
      audio: ProjectRationalTime(BigInt.from(5000), 1000),
    );
    expect(mediaPlacementMs(media, 4000), 4000);
  });

  test('a file with no duration at all falls back to the measurement', () {
    expect(mediaPlacementMs(_item('m', 'file:///tmp/take.wav'), 4000), 4000);
  });

  test('a container duration is used when no audio stream was probed', () {
    final media = _item(
      'm',
      'file:///tmp/take.mov',
      container: ProjectRationalTime(BigInt.from(2100), 1000),
    );
    expect(mediaPlacementMs(media, 4000), 2100);
  });
}

class _Session implements ProjectSessionHandle {
  const _Session();
}
