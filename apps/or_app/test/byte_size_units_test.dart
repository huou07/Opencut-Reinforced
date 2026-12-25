import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/support/byte_size.dart';

/// The two units the app speaks, and the one place each of them is spelled.
///
/// `byteSizeLabel` reports a file on disk in `kB`/`MB`/`GB`; the download rows
/// report a transfer in `MiB`/`GiB` because that is the unit a model's advertised
/// size is quoted in. Four places divided by 1024 * 1024 by hand and two of them
/// rounded the total up on purpose, so the rules live here where a change to one
/// is a change for every row that draws it.
void main() {
  test('a file on disk keeps the catalogue spelling', () {
    expect(byteSizeLabel(5804), '6 kB');
    expect(byteSizeLabel(67244), '66 kB');
    expect(byteSizeLabel(1024 * 1024), '1.0 MB');
    expect(byteSizeLabel(1610612736), '1.5 GB');
  });

  test('a transfer is reported in mebibytes to one decimal', () {
    expect(mibLabel(1024 * 1024), '1.0 MiB');
    expect(mibLabel(74 * 1024 * 1024), '74.0 MiB');
    expect(mibLabel(512 * 1024), '0.5 MiB');
  });

  test(
    'a model past a gibibyte switches unit rather than counting to 4096',
    () {
      expect(mibLabel(1536 * 1024 * 1024), '1.5 GiB');
      expect(mibLabel(1024 * 1024 * 1024), '1.0 GiB');
      expect(
        mibLabel(1536 * 1024 * 1024, decimals: 0),
        '2 GiB',
        reason: 'the speech-model sentence asks for whole units',
      );
    },
  );

  test('a sentence that names a model size says whole mebibytes', () {
    expect(wholeMib(74 * 1024 * 1024 + 500), 74);
    expect(wholeMib(1024 * 1024 - 1), 0);
  });

  test('a download that has not started says so instead of 0.0 of 0.0', () {
    expect(transferProgressLabel(received: 0, total: 0), 'Starting…');
    expect(
      transferProgressLabel(received: 512 * 1024, total: 4 * 1024 * 1024),
      '0.5 MiB of 4.0 MiB',
    );
  });

  test('the model download rounds its total UP so it never looks finished', () {
    final total = BigInt.from(74 * 1024 * 1024 + 1);
    expect(
      downloadProgressLabel(received: 74 * 1024 * 1024, total: total),
      '74 of 75 MiB',
      reason:
          'one byte short of the total is not finished, and rounding down would '
          'tell a person the download had completed while it was still arriving',
    );
    expect(
      downloadProgressLabel(received: total.toInt(), total: total),
      '74 of 75 MiB',
      reason: 'the arrival count floors, so the last byte still reads as 74',
    );
  });
}
