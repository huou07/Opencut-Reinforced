import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/library/catalogue_bytes.dart';

/// The size half of "are these bytes that entry's bytes".
///
/// The catalogue records a size and a digest for every entry that describes a file,
/// and the size is what decides whether reading the file is worth doing at all. A
/// relink of an ordinary four-gigabyte recording must not hash it to find out that
/// no bundled asset is that big, so the gate is a function of its own rather than a
/// condition inside the loop.
void main() {
  test('an entry is a candidate only for a file of its own recorded size', () {
    expect(
      catalogueEntryCouldDescribe(
        recordedSha256: 'a' * 64,
        recordedBytes: 5804,
        fileBytes: 5804,
      ),
      isTrue,
    );
    expect(
      catalogueEntryCouldDescribe(
        recordedSha256: 'a' * 64,
        recordedBytes: 5804,
        fileBytes: 5805,
      ),
      isFalse,
      reason:
          'the catalogue recorded a different length, so this is another file',
    );
  });

  test('an entry with no digest is never a candidate', () {
    // A template records no file: bytes 0, sha256 ''. A zero-length import would
    // otherwise match it by size alone and credit a recipe for somebody's file.
    expect(
      catalogueEntryCouldDescribe(
        recordedSha256: '',
        recordedBytes: 0,
        fileBytes: 0,
      ),
      isFalse,
    );
  });
}
