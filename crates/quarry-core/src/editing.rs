//! Text-editing helpers for the SQL editor that do not need a UI.

/// The SQL line-comment marker inserted by [`toggle_line_comment`].
pub const LINE_COMMENT: &str = "-- ";

/// Result of an edit: new text and the selection mapped into it (char indices).
#[derive(Debug, PartialEq, Eq)]
pub struct Edited {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// Toggles `--` line comments on the lines touched by the selection
/// `start..end` (char indices, either order; equal for a plain cursor),
/// the way most code editors do on ⌘/ / Ctrl+/:
///
/// - If every non-blank line is already commented, the comments are removed
///   (`-- ` or `--` after the indentation).
/// - Otherwise `-- ` is inserted on every non-blank line, at the smallest
///   indentation of those lines, so the block stays aligned.
/// - A selection that ends at the very start of a line does not include that line.
/// - Blank lines are left alone (unless only blank lines are selected).
pub fn toggle_line_comment(text: &str, start: usize, end: usize) -> Edited {
    let (start, end) = if start <= end { (start, end) } else { (end, start) };
    let chars: Vec<char> = text.chars().collect();
    let start = start.min(chars.len());
    let end = end.min(chars.len());

    // Char offset where each line starts.
    let mut line_starts = vec![0];
    for (i, &c) in chars.iter().enumerate() {
        if c == '\n' {
            line_starts.push(i + 1);
        }
    }
    let line_of = |idx: usize| line_starts.partition_point(|&s| s <= idx) - 1;
    let first = line_of(start);
    let mut last = line_of(end);
    if end > start && last > first && line_starts[last] == end {
        last -= 1;
    }
    let line_text = |l: usize| -> &[char] {
        let s = line_starts[l];
        let e = line_starts.get(l + 1).map(|&n| n - 1).unwrap_or(chars.len());
        &chars[s..e]
    };
    let indent = |l: &[char]| l.iter().take_while(|c| **c == ' ' || **c == '\t').count();
    let is_blank = |l: &[char]| l.iter().all(|c| c.is_whitespace());

    let lines: Vec<usize> = (first..=last).collect();
    let mut targets: Vec<usize> = lines.iter().copied().filter(|&l| !is_blank(line_text(l))).collect();
    if targets.is_empty() {
        targets = lines;
    }
    let commented = |l: usize| {
        let t = line_text(l);
        t[indent(t)..].starts_with(&['-', '-'])
    };
    let uncomment = targets.iter().all(|&l| commented(l));

    // Edits as (char position, removed chars, inserted text), in text order.
    let mut edits: Vec<(usize, usize, &str)> = vec![];
    if uncomment {
        for &l in &targets {
            let t = line_text(l);
            let at = indent(t);
            let n = if t.get(at + 2) == Some(&' ') { 3 } else { 2 };
            edits.push((line_starts[l] + at, n, ""));
        }
    } else {
        let col = targets.iter().map(|&l| indent(line_text(l))).min().unwrap_or(0);
        for &l in &targets {
            let col = col.min(line_text(l).len());
            edits.push((line_starts[l] + col, 0, LINE_COMMENT));
        }
    }

    let mut out = String::with_capacity(text.len() + edits.len() * LINE_COMMENT.len());
    let mut pos = 0;
    for &(at, removed, inserted) in &edits {
        out.extend(&chars[pos..at]);
        out.push_str(inserted);
        pos = at + removed;
    }
    out.extend(&chars[pos..]);

    // Maps an old char index to the new text.
    let map = |idx: usize| -> usize {
        let mut shift: isize = 0;
        for &(at, removed, inserted) in &edits {
            let inserted = inserted.chars().count();
            if removed == 0 {
                if idx >= at {
                    shift += inserted as isize;
                }
            } else if idx >= at + removed {
                shift -= removed as isize;
            } else if idx > at {
                shift -= (idx - at) as isize;
            }
        }
        (idx as isize + shift).max(0) as usize
    };
    Edited { text: out, start: map(start), end: map(end) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toggle(text: &str, start: usize, end: usize) -> (String, usize, usize) {
        let e = toggle_line_comment(text, start, end);
        (e.text, e.start, e.end)
    }

    #[test]
    fn comments_and_uncomments_the_cursor_line() {
        let text = "SELECT 1;\nSELECT 2;";
        // Cursor in line 2, column 3.
        assert_eq!(toggle(text, 13, 13), ("SELECT 1;\n-- SELECT 2;".into(), 16, 16));
        assert_eq!(toggle("SELECT 1;\n-- SELECT 2;", 16, 16), (text.into(), 13, 13));
        // `--` without a space is uncommented too.
        assert_eq!(toggle("--SELECT 1;", 0, 0).0, "SELECT 1;");
    }

    #[test]
    fn selection_comments_every_line_at_the_shared_indent() {
        let text = "SELECT a,\n    b\nFROM t;";
        let (out, s, e) = toggle(text, 0, text.chars().count());
        assert_eq!(out, "-- SELECT a,\n--     b\n-- FROM t;");
        assert_eq!((s, e), (3, out.chars().count()));
        assert_eq!(toggle(&out, 0, out.chars().count()).0, text);

        let indented = "  x\n    y";
        assert_eq!(toggle(indented, 0, 8).0, "  -- x\n  --   y");
    }

    #[test]
    fn mixed_selection_comments_all_lines() {
        let text = "-- a\nb";
        assert_eq!(toggle(text, 0, 6).0, "-- -- a\n-- b");
    }

    #[test]
    fn selection_ending_at_line_start_excludes_that_line() {
        let text = "a\nb\nc";
        assert_eq!(toggle(text, 0, 2).0, "-- a\nb\nc");
        // Backwards selections work the same.
        assert_eq!(toggle(text, 2, 0).0, "-- a\nb\nc");
    }

    #[test]
    fn blank_lines_are_skipped_but_a_lone_blank_line_is_commented() {
        assert_eq!(toggle("a\n\nb", 0, 4).0, "-- a\n\n-- b");
        assert_eq!(toggle("", 0, 0), ("-- ".into(), 3, 3));
    }

    #[test]
    fn handles_multibyte_text() {
        let text = "SELECT 'é';\nx";
        assert_eq!(toggle(text, 12, 12).0, "SELECT 'é';\n-- x");
    }
}
