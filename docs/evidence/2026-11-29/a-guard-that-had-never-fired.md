# A guard that had never fired

Date: 2026-11-29

## What was found

`PREVIEW_SEQUENCE_TOO_DEEP` appeared exactly once in `crates/or_app_bridge/src/preview.rs` —
in the production code that raises it. No lane had ever made it fire.

## Why it cannot fire from a document

Two checks enforce `MAX_COMPOUND_DEPTH = 3`, and they start counting from different places:

| check | starts at | refuses | accepts a chain of |
|---|---|---|---|
| document — `validate_compound_references` | depth **1** per compound clip | `depth > 3` | 3 links |
| layout — `resolve_sequence_program` | depth **0** at the root | `depth >= 3` | 3 links |

A chain of three links reaches `resolve(2)` and stops one link short of the layout's guard.
A chain of four is refused by the document, so it never loads and the layout never sees it.
The two agree at the boundary — which is the property that matters — and it means the
layout's check is **defence in depth**: it exists because the layout does not trust a
document it read earlier, since another window could have saved since.

## The lane

`a_chain_at_the_depth_limit_is_refused_before_the_project_is_asked` calls
`resolve_sequence_program` at `or_core::MAX_COMPOUND_DEPTH` and hands it a query closure that
**panics if it is ever called**:

```rust
&mut |_request| panic!("the depth guard must refuse before the project is asked"),
```

Then it requires `PREVIEW_SEQUENCE_TOO_DEEP`. That single arrangement proves two things a
plain "it returned an error" would not:

- the guard is reachable and refuses, and
- it refuses **before** spending the read it exists to prevent. A guard placed after the
  query would still return an error — and would have already asked a project it was about to
  reject.

**Proven red** by disabling the guard (`if false && depth >= …`):
`the depth guard must refuse before the project is asked` — the panic, which is exactly the
evidence wanted.

## One API note

`PreviewProgram` does not implement `Debug`, so `expect_err` does not compile on
`Result<Box<PreviewProgram>, PreviewError>`. The lane matches instead:

```rust
let Err(refused) = refused else { panic!("…") };
```

A `Result` whose `Ok` type cannot be printed cannot be turned into a message about failure.

## What this does NOT claim

- **Not that the guard is load-bearing.** It is not: the document refuses the same shape, and
  this lane says so rather than pretending the layout is the only line of defence.
- **Not that three levels of nesting is enough for every project.** It is the bound the
  product states, with its own comment ("a sequence inside a shot and a shot inside a
  sequence, not a fractal"), and changing it is a decision this lane would not notice.
