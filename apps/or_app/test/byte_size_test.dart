import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/byte_size.dart';

void main() {
  test('a size is spelled the same way the catalogue and a person\'s file', () {
    // The Library draws the bundled catalogue's rows and the files a person
    // added side by side, and each row used to carry its own copy of this
    // arithmetic. One of them would have started rounding differently the first
    // time anybody touched it, and the size is the fact a person compares
    // against the file on disk.
    expect(byteSizeLabel(0), '0 bytes');
    expect(byteSizeLabel(1023), '1023 bytes');
    expect(byteSizeLabel(1024), '1 kB');
    expect(byteSizeLabel(5804), '6 kB');
    expect(byteSizeLabel(66 * 1024), '66 kB');
    expect(byteSizeLabel(1024 * 1024), '1.0 MB');
    expect(byteSizeLabel(1536 * 1024), '1.5 MB');
    expect(byteSizeLabel(1024 * 1024 * 1024), '1.0 GB');
    expect(byteSizeLabel(3 * 1024 * 1024 * 1024 + 512 * 1024 * 1024), '3.5 GB');
  });
}
