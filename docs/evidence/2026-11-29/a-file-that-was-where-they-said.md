# A file that was where they said

Date: 2026-11-29

## How it was found

The HTML adapter was committed with its catalog entry, its job, its fixture and a lane on the
entry's shape. None of that runs a JOB. So the job was run by hand, through the verb a person
would use:

```
or tools start html --input scripts/html-render/or-title.html
```

It reported `Failed with exit code 1 after 39s`, and the log said:

```
$ node /home/huou07/.or/companions/html/render.js scripts/html-render/or-title.html ...
Error: net::ERR_FILE_NOT_FOUND at file:///home/huou07/.or/companions/html/scripts/html-render/or-title.html
```

The file exists. It exists exactly where the person said. The path was resolved inside
`~/.or/companions/html/`.

## The cause

`crates/or_tools/src/process.rs`, `launch`:

```rust
let child = process
    .current_dir(&directory)   // the companion folder
    .spawn()
```

The job runs with the companion folder as its working directory — which is right, because that
is where its `node_modules` live and the script it was handed is staged there. And
`start_job_in` passed `input` straight into `job_arguments` with no absolutisation at all. So a
relative path meant "relative to the companion folder", not "relative to me".

This is older than the HTML adapter. It affects `lottie` and `gltf` too: the journeys pass
paths that happen to be absolute, which is why nobody had seen it. An absolute path works fine —
the degeneration only appears for a relative one, and only when somebody types the command
rather than clicking the button, because the button's file picker always answers absolutely.

## The fix

One helper, applied at the single place the input enters:

```rust
fn job_input(input: Option<&Path>) -> Result<Option<PathBuf>, String> {
    match input {
        Some(path) => std::path::absolute(path).map(Some),
        None => Ok(None),
    }
}
```

`std::path::absolute` and not `canonicalize`, deliberately, for two reasons that matter:

- **`canonicalize` requires the file to exist.** Then a mistyped path fails here with a path
  error instead of failing in the renderer with the renderer's own sentence about the file it
  could not open. The second is what a person can act on.
- **`canonicalize` resolves symlinks.** The provenance record would then name a different path
  from the one the person chose, and a record whose whole purpose is "which file produced this"
  must name the file that was named.

## The lane

`a_job_input_is_turned_absolute_because_the_job_runs_elsewhere` compares `job_input` against
`std::path::absolute(current_dir().join(relative))`. It deliberately does NOT change the
process's working directory: that is global state and every other lane in the binary runs in
parallel beside it, so a lane that set it would be a flake generator rather than a test. The
question is the same one either way.

`a_job_input_that_is_already_absolute_is_left_alone` covers the other half: an absolute path
must arrive unchanged.

**Proven red** by making the helper `Ok(Some(path.to_path_buf()))`:

```
assertion `left == right` failed: a relative input must reach the job joined to the folder
the caller was in
  left: "motion/page.html"
```

## Verified end to end afterwards

```
$ OR_CHROME_PATH=/usr/bin/chromium or tools start html --input scripts/html-render/or-title.html
html Running for 0s as process 4030099.
```
```
$ or tools status
html       stopped  Finished successfully after 36s.
```
```
$ ls -l ~/.or/companions/html/out/
-rw------- 1 huou07 huou07 30280 Nov 29 12:00 html-1795928433415.webm
```

A real 30 KiB WebM from 90 frames, through the job a person starts, with a relative path.

## What this does NOT claim

- **Not that a job may write wherever it likes.** The output still goes to the companion
  folder's `out/`, and that is not changed here.
- **Not that the button was broken.** The GUI's file picker answers with an absolute path, so
  the window never hit this. It was the verb — the surface an agent and a person at a terminal
  use — which is exactly why running the verb by hand was worth the two minutes.
