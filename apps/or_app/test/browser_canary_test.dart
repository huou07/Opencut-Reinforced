// Whether this HOST can load a browser suite at all.
//
// `flutter test --platform chrome` needs to compile the page, start Chrome and connect to
// it; when it cannot, every browser lane fails with the same two lines and no product
// defect behind them. Measured on the Windows host 2026-12-09 at `3463c075` and again at
// `cd9b9ca0`, on THIS file: `File modified during build. Build must be rerun.` followed by
// `Failed to load "...": Connection closed before test suite loaded.` — with a lane whose
// only assertion is `expect(1, 1)`, which is a statement about the host.
//
// `scripts/local_gate.sh` runs this file first. If it cannot load, the gate records
// `flutter-browser` in `skipped` with the reason and the report says `partial` — a fact
// about the host — instead of either a pass it did not earn or a failure the product does
// not have.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('this host can load a browser suite at all', () => expect(1, 1));
}
