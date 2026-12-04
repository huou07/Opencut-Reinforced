//! The capability matrix is a TABLE, and a table that is not one is unreadable by tools.
//!
//! Three classification rows (85, 175 and 225) had lost their closing pipe, so a strict reader
//! saw a four-cell row as three cells. The tally was unaffected — the class cell is the second
//! field and parsed either way — which is exactly why nobody noticed: the one reader that
//! matters kept working while every other consumer would have been wrong about the row.
//!
//! This lane keeps the SHAPE honest so the content lanes can assume it.

use std::path::PathBuf;

fn matrix() -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("the repository root")
        .to_path_buf();
    std::fs::read_to_string(root.join("docs/reference/capability-matrix.md"))
        .expect("the capability matrix is readable")
}

/// The four class words a classification row may carry.
const CLASSES: [&str; 4] = ["EXISTING_GOOD", "PARTIAL", "MISSING", "BLOCKED"];

/// A table row's cells, honouring `\|` as a literal pipe inside a cell.
///
/// Markdown does NOT protect a pipe merely by putting it in a code span: `a | b` inside
/// backticks still closes a cell, and only `a \| b` does not. Nineteen rows of this file had
/// been written the first way — the commonest being a shell alternation like
/// ``or timeline sequences|add-sequence|remove-sequence`` — so a strict reader saw eight
/// columns where the author saw four. Escaping them was the fix; this splitter is what lets a
/// lane notice the next one.
fn split_cells(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for character in line.chars() {
        match character {
            '\\' if !escaped => {
                escaped = true;
                current.push(character);
            }
            '|' if !escaped => {
                cells.push(std::mem::take(&mut current));
            }
            other => {
                escaped = false;
                current.push(other);
            }
        }
    }
    cells.push(current);
    cells
}

/// The rows of the MAIN capability table.
///
/// The file carries two tables that both mention a class word: a legend
/// (`| Class | Meaning |`, two cells) near the top and the capability table itself
/// (`| Capability | Class | Where | Notes |`). A lane that classified every line would call the
/// legend malformed, so the scan starts AFTER the capability header — which is also the row a
/// reader would look for first.
fn capability_rows(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut started = false;
    text.lines().enumerate().filter_map(move |(index, line)| {
        if line.starts_with("## Priorities") {
            return None;
        }
        if line.replace(' ', "").starts_with("|Capability|Class|") {
            started = true;
            return None;
        }
        if !started || !line.starts_with('|') {
            return None;
        }
        Some((index, line))
    })
}

#[test]
fn every_classification_row_is_a_whole_four_cell_row() {
    let text = matrix();
    let mut rows = 0;
    for (index, line) in capability_rows(&text) {
        if line.starts_with("|---") {
            continue;
        }
        // A cell may contain an ESCAPED pipe (`\|`), which Markdown reads as a literal and
        // not as a cell boundary. Splitting on every pipe counted those as extra columns —
        // nineteen rows looked malformed for that reason alone.
        let cells = split_cells(line);
        // A row is `| a | b | c | d |`, so splitting on pipes gives five pieces: the empty
        // before the first pipe, four cells, and the empty after the last.
        let classification = cells.iter().find(|cell| {
            let bare = cell.trim().trim_matches('*');
            CLASSES.contains(&bare)
        });
        let Some(found) = classification else {
            continue;
        };
        rows += 1;
        assert!(
            line.trim_end().ends_with('|'),
            "row {} is a classification row ({}) that does not close its last cell; a reader \
             that counts cells sees a row with one fewer than it has: {line}",
            index + 1,
            found.trim()
        );
        // `split_cells` keeps the two empty strings on either side of the outer pipes, so a
        // four-cell row is SIX pieces. Counting with an escape-aware splitter is what makes
        // this exact: an escaped pipe inside a cell is text, not a boundary.
        assert_eq!(
            cells.len(),
            6,
            "row {} has {} cells rather than four: {line}",
            index + 1,
            cells.len().saturating_sub(2)
        );
    }
    // The matrix is the product's own claim about itself; a lane that silently found no rows
    // would pass on an empty or renamed file.
    assert!(rows >= 100, "found only {rows} classification rows");
}

/// The tally line states what the rows say, or the file contradicts itself.
#[test]
fn the_tally_line_agrees_with_the_rows() {
    let text = matrix();
    let mut counts = std::collections::BTreeMap::new();
    for (_, line) in capability_rows(&text) {
        let cells: Vec<&str> = line.split('|').collect();
        if cells.len() < 3 {
            continue;
        }
        let bare = cells[2].trim().trim_matches('*');
        if CLASSES.contains(&bare) {
            *counts.entry(bare).or_insert(0_usize) += 1;
        }
    }
    let tally = text
        .lines()
        .find(|line| line.starts_with("Current tally:"))
        .expect("the matrix states its own tally");
    for class in CLASSES {
        let found = counts.get(class).copied().unwrap_or(0);
        assert!(
            tally.contains(&format!("{found} {class}")),
            "the tally line does not state {found} {class}: {tally}"
        );
    }
    let total: usize = counts.values().sum();
    assert!(
        tally.contains(&format!("of {total} rows")),
        "the tally line does not state {total} rows: {tally}"
    );
}

#[test]
fn the_audited_revision_is_a_commit_rather_than_the_word_head() {
    // A row is a claim about behaviour at a revision. `Revision audited: HEAD.` claims nothing:
    // HEAD is whatever the reader has checked out, so no reader can tell whether a row was
    // reviewed against the code it describes. The file also carries a pinned revision in its
    // closing note, and the two disagreed until this lane existed.
    let text = matrix();
    let header = text
        .lines()
        .find(|line| line.starts_with("Revision audited:"))
        .expect("the matrix states the revision it was audited at");
    assert!(
        !header.contains("audited: HEAD"),
        "the audited revision must name a commit, not `HEAD`: {header}"
    );
    // A short SHA: at least seven hex characters, in backticks or bare.
    let pinned = header
        .split("audited:")
        .nth(1)
        .expect("the line names a revision")
        .trim_start();
    let hex: String = pinned
        .chars()
        .skip_while(|c| !c.is_ascii_hexdigit())
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    assert!(
        hex.len() >= 7,
        "the audited revision must be a commit sha of at least seven characters; got {hex:?} from \
         {header}"
    );
}
