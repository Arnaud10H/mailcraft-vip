// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `cargo xtask text-part`: what a message says is what the reading pane shows of it
//! (`Message::shown_text`), never its text part read as it is: beside HTML, a text part can say
//! something else, which the owner never sees (GHSA-xh67-66vf-wmp6).
//!
//! So code outside the tests reads `body.text` only where it is listed in
//! `xtask/text-part-readers.txt`, with how many times and why: storage, sizes, writing a message
//! out whole, the reading pane once it has chosen the text part. A file that reads it more often
//! than listed fails, and so does one that reads it less (take it off, or lower the count), so the
//! list stays what the code does. Writes (`body.text = …`), a draft's `body.text()`, comments,
//! strings and `stringify!` are not reads.
//!
//! The ways around a `body.text` count too, so that a reader can't slip by unlisted: a `Body {`
//! (taking one apart, or making one), a whole body bound or copied (`= &m.body;`,
//! `m.body.clone()`), and the stored text part read back (`Part::Text`). This is text, not types:
//! a body passed whole into a function is the one way it doesn't see.

use std::path::Path;
use std::process::Command;

pub const LIST: &str = "xtask/text-part-readers.txt";

const NEEDLE: &str = "body.text";

/// How many times `text` reads a message's text part as it is: `body.text` (with any spaces or
/// line breaks around the dot) not part of a longer name, not a call (`body.text()`, a draft's
/// rich text), not assigned to, and not in a comment or a string.
pub fn reads(text: &str) -> usize {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let code = joined_at_dots(&without_stringify(&code_only(text)));
    let mut n = 0;
    let mut from = 0;
    while let Some(at) = code.get(from..).and_then(|rest| rest.find(NEEDLE)) {
        let start = from + at;
        let end = start + NEEDLE.len();
        from = end;
        if code.get(..start).and_then(|b| b.chars().next_back()).is_some_and(ident) {
            continue;
        }
        let after = code.get(end..).unwrap_or_default();
        if after.chars().next().is_some_and(ident) {
            continue;
        }
        let rest = after.trim_start();
        if rest.starts_with('(') || (rest.starts_with('=') && !rest.starts_with("==")) {
            continue;
        }
        n += 1;
    }
    n + around(&code)
}

/// The ways around `body.text` in `code` ([`code_only`], joined at dots): `Body {` not part of a
/// longer name, `.body;` and `.body.clone(`, and `Part::Text` not part of a longer name.
fn around(code: &str) -> usize {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let count = |needle: &str, whole_before: bool, whole_after: bool, then: &dyn Fn(&str) -> bool| {
        let mut n = 0;
        let mut from = 0;
        while let Some(at) = code.get(from..).and_then(|rest| rest.find(needle)) {
            let start = from + at;
            from = start + needle.len();
            let before = code.get(..start).and_then(|b| b.chars().next_back());
            let after = code.get(from..).unwrap_or_default();
            if (whole_before && before.is_some_and(ident)) || (whole_after && after.chars().next().is_some_and(ident)) {
                continue;
            }
            n += usize::from(then(after.trim_start()));
        }
        n
    };
    count("Body", true, true, &|rest| rest.starts_with('{'))
        + count(".body", false, true, &|rest| rest.starts_with(';') || rest.strip_prefix(".clone").is_some_and(|r| r.trim_start().starts_with('(')))
        + count("Part::Text", true, true, &|_| true)
}

/// `text` with its comments (line, block, nested) and its string and character literals (raw
/// ones too) each turned into a space: what is left is code. A lifetime (`'a`) stays.
fn code_only(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let at = |i: usize| chars.get(i).copied();
    while let Some(c) = at(i) {
        match (c, at(i + 1)) {
            ('/', Some('/')) => {
                while at(i).is_some_and(|c| c != '\n') {
                    i += 1;
                }
                out.push(' ');
            }
            ('/', Some('*')) => {
                let mut depth = 0usize;
                while let Some(c) = at(i) {
                    match (c, at(i + 1)) {
                        ('/', Some('*')) => (depth, i) = (depth + 1, i + 2),
                        ('*', Some('/')) => {
                            (depth, i) = (depth.saturating_sub(1), i + 2);
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => i += 1,
                    }
                }
                out.push(' ');
            }
            ('r', Some('"' | '#')) if !at(i.wrapping_sub(1)).is_some_and(|p| i > 0 && (p.is_ascii_alphanumeric() || p == '_')) => {
                let mut j = i + 1;
                let mut hashes = 0;
                while at(j) == Some('#') {
                    (hashes, j) = (hashes + 1, j + 1);
                }
                if at(j) != Some('"') {
                    out.push(c);
                    i += 1;
                    continue;
                }
                j += 1;
                while let Some(c) = at(j) {
                    j += 1;
                    if c == '"' && (0..hashes).all(|k| at(j + k) == Some('#')) {
                        j += hashes;
                        break;
                    }
                }
                i = j;
                out.push(' ');
            }
            ('"', _) => {
                i += 1;
                while let Some(c) = at(i) {
                    i += if c == '\\' { 2 } else { 1 };
                    if c == '"' {
                        break;
                    }
                }
                out.push(' ');
            }
            ('\'', Some(next)) => {
                // A character literal ('x', '\n', '\u{..}'), else a lifetime or label.
                let end = if next == '\\' {
                    (i + 2..chars.len().min(i + 12)).find(|&j| at(j) == Some('\''))
                } else {
                    (at(i + 2) == Some('\'')).then_some(i + 2)
                };
                match end {
                    Some(end) => {
                        i = end + 1;
                        out.push(' ');
                    }
                    None => {
                        out.push(c);
                        i += 1;
                    }
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// `code` without what `stringify!( … )` holds, which names code and doesn't run it.
fn without_stringify(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(at) = rest.find("stringify!") {
        out.push_str(rest.get(..at).unwrap_or_default());
        // Only `stringify!` itself (or a path to it), not a macro whose name ends so.
        if rest.get(..at).and_then(|b| b.chars().next_back()).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            out.push_str("stringify!");
            rest = rest.get(at + "stringify!".len()..).unwrap_or_default();
            continue;
        }
        let after = rest.get(at + "stringify!".len()..).unwrap_or_default();
        let open = after.trim_start();
        let Some(inner) = open.strip_prefix(['(', '[', '{']) else {
            out.push_str("stringify!");
            rest = after;
            continue;
        };
        let mut depth = 1usize;
        let mut end = inner.len();
        for (i, c) in inner.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push(' ');
        rest = inner.get(end..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// `code` without the white space around each `.` (a field read written over lines) and each
/// `::` (a path).
fn joined_at_dots(code: &str) -> String {
    let code = joined_at(code, '.');
    joined_at(&code, ':')
}

/// `code` without the white space before or after each `mark`.
fn joined_at(code: &str, mark: char) -> String {
    let mut out = String::with_capacity(code.len());
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            let mut space = String::from(c);
            while let Some(&w) = chars.peek().filter(|w| w.is_whitespace()) {
                space.push(w);
                chars.next();
            }
            if out.ends_with(mark) || chars.peek() == Some(&mark) {
                continue;
            }
            out.push_str(&space);
        } else {
            out.push(c);
        }
    }
    out
}

/// The list: each line a path and a count, then `#` and why; blank lines and `#` lines aside.
pub fn parse_list(list: &str) -> Result<Vec<(&str, usize)>, String> {
    let mut out = Vec::new();
    for (i, line) in list.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let mut words = line.split_whitespace();
        let (Some(path), Some(count), None) = (words.next(), words.next(), words.next()) else {
            return Err(format!("{LIST}:{}: want `<path> <count>  # why`", i + 1));
        };
        let count = count.parse().map_err(|_| format!("{LIST}:{}: `{count}` is not a count", i + 1))?;
        out.push((path, count));
    }
    Ok(out)
}

/// What is wrong, given each file's reads (`found`, files with none left out) and the list.
pub fn problems(found: &[(String, usize)], listed: &[(&str, usize)]) -> Vec<String> {
    let mut out = Vec::new();
    for (path, n) in found {
        match listed.iter().find(|(p, _)| p == path) {
            None => out.push(format!("{path}: reads `body.text` {n} time(s), and is not listed")),
            Some((_, allowed)) if n > allowed => out.push(format!("{path}: reads `body.text` {n} time(s), {allowed} listed")),
            Some((_, allowed)) if n < allowed => out.push(format!("{path}: reads `body.text` {n} time(s), {allowed} listed: lower the count")),
            Some(_) => {}
        }
    }
    for (path, _) in listed {
        if !found.iter().any(|(p, _)| p == path) {
            out.push(format!("{path}: no longer reads `body.text`; take it off {LIST}"));
        }
    }
    out
}

pub fn run(root: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "*.rs"])
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    let files: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect();
    let found: Vec<(String, usize)> = files
        .iter()
        .filter(|f| !crate::test_files::is_test_file(f) && !f.starts_with("xtask/"))
        .filter_map(|f| std::fs::read_to_string(root.join(f)).ok().map(|text| (f.clone(), reads(&text))))
        .filter(|(_, n)| *n > 0)
        .collect();
    let list = std::fs::read_to_string(root.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?;
    let listed = parse_list(&list)?;
    let problems = problems(&found, &listed);
    if problems.is_empty() {
        println!("text-part: {} file(s) read a text part as it is, all listed", found.len());
        return Ok(());
    }
    Err(format!(
        "a message's text part is read as it is where {LIST} doesn't say so. What a message says is \
         `Message::shown_text()` (what the reading pane shows); read `body.text` only for storage, \
         sizes or once the text part is what is shown, and list it with why:\n  {}",
        problems.join("\n  ")
    ))
}

#[cfg(test)]
#[path = "text_part_tests.rs"]
mod tests;
