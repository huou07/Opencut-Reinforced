# A catalogue that named a sound nobody could produce

## What the matrix said, and what was true

Two rows and one priority row described the same gap:

> **Still no bytes and no download**: every entry has `sha256: ""` and `bytes: 0`,
> nothing is fetched, nothing reaches a timeline, and a row opens its licence
> rather than inserting anything.

That was accurate about the catalogue. It was not the whole truth about the
product: `apps/or_app/lib/library/sound_library.dart` could synthesise seven
sound effects into real 16-bit PCM WAV files, and the Sound tab's button did
insert them into a project. So the app held **two** answers to "what does the
tick sound like":

| | `crates/or_core/src/asset_catalog.rs` | `apps/or_app/lib/library/sound_library.dart` |
|---|---|---|
| entries | 5 (3 SFX, 2 templates) | 7 SFX |
| bytes | none — `sha256: ""`, `bytes: 0` | real WAV files, rendered on demand |
| reachable from the CLI | `or assets list/get/credits` | no |
| can record a digest | no, nothing to hash | yes, but nothing recorded one |
| inserts into a project | no | yes |

Each catalogue was right about its own half. The cost was that a person reading
`or assets list` saw three sounds they could not produce, and the CLI could not
produce the sound the button inserted. An edit to either renderer would have made
the two disagree silently.

## The fix: one renderer, and a catalogue that records what it renders

`crates/or_audio/src/sfx.rs` (new) is now the only producer. It is a port of the
Dart shapes — same xorshift32 seed, same per-shape peaks, same 4 ms tail fade,
same −1 dBFS ceiling — and it renders a complete RIFF/WAVE file:

```rust
pub const SAMPLE_RATE: u32 = 48_000;
pub const CEILING: f64 = 0.891;
pub const SFX_SOUNDS: &[SfxSpec];           // the seven, using the CATALOGUE ids
                                            // (the label, summary and tags live only in
                                            // the catalogue since 2026-12-08, §111)
pub fn render_wav(spec: &SfxSpec) -> Vec<u8>;
pub fn render_wav_by_id(id: &str) -> Option<Vec<u8>>;
pub fn bytes_sha256(bytes: &[u8]) -> String;
```

The catalogue then stopped saying "no file". `crates/or_core/src/asset_catalog.rs`
grew from 5 to 9 entries and each sound now carries the digest and size of the
file the renderer produces:

| id | bytes | sha256 |
|---|---|---|
| `or-sfx-tick` | 5 804 | `9d57e1a1cbd23656a6177b609c1c3431ab5974633c896de5463b0a091ef7cb8a` |
| `or-sfx-click` | 3 884 | `8bc3f739f8dfb437a6da88266acac2a8b35611ca2197be8a4051ac4bdf76de56` |
| `or-sfx-pop` | 13 484 | `fe3f2dbb2eda1f9614e32ae45d73da0cb7517b414bfe28e65fd4362b992e1766` |
| `or-sfx-whoosh` | 67 244 | `17a30b953d18d354ed463f74dcb347ee898897ce04d9ab0e6f3d556866103c59` |
| `or-sfx-riser` | 134 444 | `16bbde519b201fd554850faf1ebfe5b4103f49d637dd3e9da02ecd632138f20e` |
| `or-sfx-impact` | 48 044 | `4eb8e57777220e64f36aa362a036a662deeaf3f6aba741ff2a6792c0fe77b536` |
| `or-sfx-chime` | 96 044 | `418fce7babc10afc58c6a7173ba5f018424dc6f34dce69e2e8f0f1677fed0c18` |

Those numbers were **measured before they were written down**, on all three
hosts: a throwaway Dart dumper and an independent Rust reimplementation produced
byte-identical files on macOS (M5), `ssh debian` (Debian 13) and `ssh win11`. A
digest that is only reproducible on the machine that produced it is a claim, not
a fact; this one is a fact about the renderer. Re-writing `sin`/`powf` as
`libm::sin`/`libm::pow` reproduced the same bytes, so no new dependency was
needed to make that guarantee portable.

`AssetSource` gained `generated: bool` as **its own fact**. It used to be read
from `sha256.is_empty()`, which was right only while no generated asset had a
hash — the moment a synthesised sound recorded one, "generated" and "hashed"
became orthogonal and the derived answer would have said the tick was a stored
file. `AssetEntry::digest_matches(&self, bytes) -> Option<bool>` is the new
question a caller can ask: `None` when the entry describes no file, otherwise
whether these bytes are the ones described.

## What a caller can do now

`crates/or_app_bridge/src/api/asset_library.rs` gained
`AssetBytesView { id, bytes, sha256, recorded_sha256, matches, file_name }` and
`render_asset_bytes(id) -> Option<AssetBytesView>`; `None` for a template, because
"this entry has no file" and "the file is empty" are different answers. The CLI
gained two verbs:

```
$ or assets verify
7 assets match their recorded digests
or-sfx-tick ok 9d57e1a1… (5804 bytes)
…

$ or assets render --id or-sfx-whoosh --out /tmp/sfxrun/whoosh.wav
wrote /tmp/sfxrun/whoosh.wav (67244 bytes)
  sha256 17a30b953d18d354ed463f74dcb347ee898897ce04d9ab0e6f3d556866103c59
  matches the digest the catalogue records
```

`ffprobe` reads the result as `pcm_s16le … 48000 Hz, 1 channels, Duration:
00:00:00.70`, and the file goes straight through the ordinary media path:

```
$ or media add --project p.orproj --source /tmp/sfxrun/whoosh.wav
Imported and saved media cbab6003-… at revision 1.
$ or timeline insert-clip --track f6b12… --media cbab6003-… --at 0/1 …
Clips on f6b12697…: 7dd80859-… media=cbab6003-… at=0/1 duration=7/10
```

The GUI gained the same reach. `asset_catalog_panel.dart` now shows each row's
file — its size and the head of its digest — and offers **Add to project** only
on a row that has a file; `AssetEntry` carries `sha256`/`bytes` and a `hasFile`
getter so the panel decides from the catalogue's own facts. The row's footer
("a recipe the editor applies") is what a template says instead of a size.

## One decision point, so the refusals are testable

The app writes a file only when the renderer's digest matches the catalogue's.
That decision lives in `apps/or_app/lib/library/asset_bytes_write.dart`:

```dart
AssetBytesWrite planAssetBytesWrite({
  required String id,
  required String label,
  required rust.AssetBytesView? rendered,
});
```

Four refusals, each naming which thing went wrong: this build does not produce
the entry; the renderer answered for a **different** id; the bytes are empty; the
digest does not match. None of them is a silent write, because a file the
catalogue cannot vouch for is exactly what an "integrity check against the hash"
exists to keep out of a project.

## Proven red

| Mutant | Result |
|---|---|
| the app ignores the catalogue's verdict (`rendered.matches == false` not consulted) | `Expected: false / Actual: <true>` on `a digest the catalogue does not recognise stops the write` |
| the catalogue's recorded digest for the tick changed by one byte | `crates/or_audio/src/sfx.rs::the_catalogue_records_the_bytes_this_renderer_produces` fails with "renders different bytes than the catalogue records" |
| one byte of the tick's recorded digest changed | `crates/or_cli/tests/commands.rs::a_generated_asset_renders_the_bytes_the_catalogue_records` fails through the real binary: `"message": "or-sfx-tick renders 9d57e1a1…, the catalogue records ad57e1a1…"` |
| the Dart tab's summary for the impact drifts from `or_audio::sfx` | `library_catalog_test.dart::the tab and the renderer name the same seven sounds` fails on `or-sfx-impact summary` — which is how the one real drift (the Dart table still said "Low thump under a hard cut or a logo reveal.") was found and fixed |

The second and third lanes are worth keeping for a reason beyond this change:
they are the two ways a "the tab and the engine agree" claim is normally made
vacuously — a lane that reads only one table, or a lane whose fixture is a copy of
the thing it checks. The catalogue lane parses `crates/or_core/src/asset_catalog.rs`
from the Dart suite, so the Rust table is the input rather than a copy.

## Measured

- `cargo test -p or_core --lib` → 678 passed.
- `cargo test -p or_audio --lib` → 113 passed, including the seven `sfx` lanes.
- `cargo test -p or_app_bridge --lib asset` → 12 passed.
- `flutter analyze --no-pub` → clean; `flutter test` → **873 passed** (859 before
  the two increments that touched the library).
- `or assets verify` → 7 of 7 match; `or assets render` → 67 244 bytes for the
  whoosh, `ffprobe` reads `pcm_s16le 48000 Hz mono 0.70 s`; the file imports and
  inserts through the ordinary verbs.

## What this is not

- **Not a download, and not a network call.** The catalogue records a digest for
  bytes this build synthesises. There is still no fetch, no cache and no
  user-supplied library.
- **Not project linkage.** A project does not record which catalogue entry a media
  item came from; the credits still take ids on the command line. Adding that is
  a project-file change and deserves its own incremement and its own evidence.
- **Not templates with bytes.** The two template entries still describe a recipe
  the editor applies, which is why they say `bytes: 0` and offer no button rather
  than a file nobody can verify.
- **Not every kind.** `AssetKind` declares Animation, Image, Font, Lut, Model and
  Music; only SoundEffect has entries with bytes. The row in the matrix says so.
