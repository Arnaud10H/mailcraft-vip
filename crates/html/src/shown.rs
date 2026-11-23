// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which of a message's two bodies the reading pane shows, decided once for everyone who reads
//! the message: the pane itself, and whatever else takes a message's text as what it says (an
//! agent, search, a rule, an item made from the message). A message with HTML and a text part
//! may say one thing in each; the owner sees only the one the pane shows, so that is the one
//! everybody else reads too, never the other.
//!
//! The pane shows the HTML when it reads to some text, or shows a picture (one written into the
//! message, or a part of it a `cid:` address names), or the text part says nothing; else, in a
//! window that can download pictures, when the HTML has a picture on the web it would offer to
//! download. Otherwise it shows the text part. That is decided for each look the message's
//! `@media` gives it (a narrow pane's, a dark one's): what everyone else reads is what every look
//! shows ([`shown_text`]).

use std::borrow::Cow;

use crate::{Block, BlockKind, Env, has_text, images};

/// Whether the reading pane shows `blocks` (a message's HTML, read for a pane) rather than its
/// text part `text`. `can_download`: the window can download pictures on the web.
/// `names_a_part`: whether a picture's address (`cid:…`) names one of the message's parts.
pub fn shows_html(blocks: &[Block], text: &str, can_download: bool, names_a_part: impl Fn(&str) -> bool) -> bool {
    let pictures = images(blocks);
    has_text(blocks)
        || pictures.iter().any(|b| match &b.kind {
            BlockKind::Image { data: Some(_), .. } => true,
            BlockKind::Image { src, .. } => names_a_part(src),
            _ => false,
        })
        || text.trim().is_empty()
        || (can_download
            && pictures.iter().any(|b| matches!(&b.kind, BlockKind::Image { src, width, height, .. } if is_offered(src, *width, *height))))
}

/// Whether a picture is one the reading pane offers to download: on the web (`http`, `https`),
/// and not one that says it is two pixels or less (there to be counted, not seen).
pub fn is_offered(src: &str, width: Option<u16>, height: Option<u16>) -> bool {
    let tiny = |v: Option<u16>| v.is_some_and(|v| v <= 2);
    let src = src.trim_start();
    let remote = ["http://", "https://"].iter().any(|scheme| src.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme)));
    remote && !tiny(width) && !tiny(height)
}

/// Why some of what a message says was left out of what everyone else reads of it ([`shown`]):
/// its words differ from one look of it to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Withheld {
    /// One pane width or theme shows words another doesn't: only the lines every look shows are
    /// read.
    LooksDiffer,
    /// The message has more looks than are told apart ([`crate::MAX_MEDIA_ENVS`]): none of it is
    /// read.
    TooManyLooks,
}

impl Withheld {
    /// What it means, in a few words (for an agent).
    pub fn reason(self) -> &'static str {
        match self {
            Withheld::LooksDiffer => "the message shows different words at different pane widths or themes; only what every one shows is here",
            Withheld::TooManyLooks => "the message changes with pane width or theme in more ways than are told apart; none of its words are here",
        }
    }
}

/// What everyone who isn't the reading pane reads of a message ([`shown`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown<'a> {
    /// Its HTML as text, else its text part as it is (borrowed: only then).
    pub text: Cow<'a, str>,
    /// Something the wide light pane shows was left out of `text`, and why.
    pub withheld: Option<Withheld>,
}

/// The text of a message's body as every reading pane shows it ([`shown`]), whatever its width
/// and theme.
pub fn shown_text<'a>(html: Option<&str>, text: &'a str, can_download: bool, names_a_part: impl Fn(&str) -> bool) -> Cow<'a, str> {
    shown(html, text, can_download, names_a_part).text
}

/// What a message says to everyone who isn't the reading pane (an agent, search, a rule, an item
/// made from it): what every reading pane shows of it ([`shows_html`]), whatever its width and
/// theme. Its HTML as text (a picture the pane draws leaves no `[alt text]`; one it can't draw, or
/// one on the web, keeps it, as the pane shows it), else its text part `text` as it is.
///
/// A message whose `@media` gives it more than one look is read in each ([`crate::media_envs`]),
/// each look showing its HTML or its text part. The same words in every look are those words;
/// else only the lines of the wide light look that every other look shows too (as often), and
/// what the others don't show is left out ([`Withheld::LooksDiffer`]). Nothing at all of one with
/// more looks than are told apart ([`Withheld::TooManyLooks`]). Never words one look hides.
pub fn shown<'a>(html: Option<&str>, text: &'a str, can_download: bool, names_a_part: impl Fn(&str) -> bool) -> Shown<'a> {
    let whole = |text: Cow<'a, str>| Shown { text, withheld: None };
    let Some(html) = html else { return whole(Cow::Borrowed(text)) };
    let lists = crate::media_lists(html);
    let envs = if lists.is_empty() {
        vec![Env::default()]
    } else {
        let (envs, every) = crate::media::envs(&lists);
        // lean: a message with more looks than are told apart (MAX_MEDIA_ENVS) reads as nothing.
        if !every {
            return Shown { text: Cow::Owned(String::new()), withheld: Some(Withheld::TooManyLooks) };
        }
        envs
    };
    let looks: Vec<Option<String>> = envs.iter().map(|env| html_shown_in(html, env, text, can_download, &names_a_part)).collect();
    if looks.iter().all(Option::is_none) {
        return whole(Cow::Borrowed(text));
    }
    let texts: Vec<&str> = looks.iter().map(|look| look.as_deref().unwrap_or(text)).collect();
    let Some((first, others)) = texts.split_first() else { return whole(Cow::Borrowed(text)) };
    if others.iter().all(|other| other == first) {
        return whole(Cow::Owned((*first).to_string()));
    }
    let (kept, dropped) = lines_in_all(first, others);
    Shown { text: Cow::Owned(kept), withheld: dropped.then_some(Withheld::LooksDiffer) }
}

/// The lines of `first` that each of `others` has too (as often, white space at their ends
/// aside), in order, a run of blank lines kept as one; and whether a line that says something
/// was left out.
fn lines_in_all(first: &str, others: &[&str]) -> (String, bool) {
    let mut counts: Vec<std::collections::HashMap<&str, usize>> = others
        .iter()
        .map(|other| {
            let mut m = std::collections::HashMap::new();
            for line in other.lines().map(str::trim).filter(|l| !l.is_empty()) {
                *m.entry(line).or_insert(0usize) += 1;
            }
            m
        })
        .collect();
    let mut out = String::new();
    let mut dropped = false;
    let mut blank = true;
    for line in first.lines() {
        let key = line.trim();
        if key.is_empty() {
            if !blank {
                out.push('\n');
                blank = true;
            }
            continue;
        }
        if counts.iter().all(|m| m.get(key).is_some_and(|n| *n > 0)) {
            for m in &mut counts {
                if let Some(n) = m.get_mut(key) {
                    *n -= 1;
                }
            }
            out.push_str(line);
            out.push('\n');
            blank = false;
        } else {
            dropped = true;
        }
    }
    (out.trim().to_string(), dropped)
}

/// The text the pane of look `env` shows of the HTML, or `None` when it shows the text part
/// ([`shows_html`]). Read without decoding the pictures written into the message, unless it has
/// some: then as the pane reads it, decoding them, so that one it can't draw keeps its alt text.
fn html_shown_in(html: &str, env: &Env, text: &str, can_download: bool, names_a_part: &impl Fn(&str) -> bool) -> Option<String> {
    let mut blocks = crate::blocks::counted(html, env);
    let written = |blocks: &[Block]| images(blocks).iter().any(|b| matches!(&b.kind, BlockKind::Image { src, .. } if crate::data::is_data(src)));
    if written(&blocks) {
        blocks = crate::parse_in(html, env).blocks;
    }
    if !shows_html(&blocks, text, can_download, names_a_part) {
        return None;
    }
    drawn_here(&mut blocks, names_a_part);
    Some(crate::blocks_to_text(&blocks))
}

/// The pictures the pane draws in place without their `[alt text]`, which it doesn't show: one
/// written into the message it could decode, one a `cid:` names a part for. One it can't draw
/// keeps it, as the pane's stand-in shows it.
fn drawn_here(blocks: &mut [Block], names_a_part: &impl Fn(&str) -> bool) {
    for block in blocks {
        match &mut block.kind {
            BlockKind::Image { data: Some(_), .. } => block.spans.clear(),
            BlockKind::Image { src, .. } if !crate::data::is_data(src) && crate::is_embedded(src) && names_a_part(src) => block.spans.clear(),
            BlockKind::Table(table) => table.rows.iter_mut().flat_map(|r| r.cells.iter_mut()).for_each(|c| drawn_here(&mut c.blocks, names_a_part)),
            _ => {}
        }
    }
}
