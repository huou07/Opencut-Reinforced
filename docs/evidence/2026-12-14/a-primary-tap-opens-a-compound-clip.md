# A primary tap opens a compound clip's contents

Widget lane, 2026-12-14.

A page's secondary click never reaches the timeline lane's menu listener (measured
the same day), so the only route to a compound clip's drill-in was a menu that a
browser could not open. The selection strip now carries a **Sequence contents**
button (`timeline-selection-contents`) that appears when the selected clip is a
compound clip and the shell can read sequences, and calls the same
`onShowSequenceContents` callback the menu item calls.

`apps/or_app/test/widget_test.dart`'s "the selection strip opens a compound clip with
one primary tap" builds a project with one compound clip, selects it, asserts the
button has a handler and invokes it, then expects `sequence-contents-panel`. The test
invokes the callback rather than tapping: in the harness the strip sits under the
timeline's bottom bar, so a synthesized tap lands on the bar — the strip's own hit
test is not what this test pins.

Not measured: the button on the live page, and whether the button is visible in the
page's layout at 1920×1200.
