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

/// The text of a message's body as every reading pane shows it ([`shows_html`]), whatever its
/// width and theme: its HTML as text (a picture drawn in place leaves no `[alt text]`, one on the
/// web keeps it, as a quote reads), else its text part `text` as it is (borrowed: only then).
///
/// A message whose `@media` gives it more than one look is read in each ([`crate::media_envs`]):
/// what it says is what every look shows ([`crate::quotable_in`]), and what one of them hides is
/// not in it. The text part only when no look shows the HTML; nothing at all when some look shows
/// the HTML and another the text part (no words are shown in both), or when it has more looks
/// than are told apart. Never words that one pane width or theme hides.
pub fn shown_text<'a>(html: Option<&str>, text: &'a str, can_download: bool, names_a_part: impl Fn(&str) -> bool) -> Cow<'a, str> {
    let Some(html) = html else { return Cow::Borrowed(text) };
    let lists = crate::media_lists(html);
    if lists.is_empty() {
        let (shows, mut blocks) = shows_in(html, &Env::default(), text, can_download, &names_a_part);
        if !shows {
            return Cow::Borrowed(text);
        }
        crate::text::drawn(&mut blocks);
        return Cow::Owned(crate::blocks_to_text(&blocks));
    }
    let (envs, every) = crate::media::envs(&lists);
    // lean: a message with more looks than are told apart (MAX_MEDIA_ENVS) reads as nothing.
    if !every {
        return Cow::Owned(String::new());
    }
    let looks: Vec<(bool, Vec<Block>)> = envs.iter().map(|env| shows_in(html, env, text, can_download, &names_a_part)).collect();
    if looks.iter().all(|(shows, _)| !shows) {
        return Cow::Borrowed(text);
    }
    if !looks.iter().all(|(shows, _)| *shows) {
        return Cow::Owned(String::new());
    }
    // Most `@media` changes how a message looks, not what it says: the same text in every look
    // is what every look shows. Else what every look shows of it, token by token.
    let mut texts = looks.into_iter().map(|(_, mut blocks)| {
        crate::text::drawn(&mut blocks);
        crate::blocks_to_text(&blocks)
    });
    let first = texts.next().unwrap_or_default();
    if texts.all(|other| other == first) {
        return Cow::Owned(first);
    }
    Cow::Owned(crate::quote_to_text(&crate::quotable_in(html, &envs)))
}

/// Whether the pane of look `env` shows the HTML ([`shows_html`]), with its blocks. Read without
/// decoding the pictures written into the message; only when the choice turns on one of them is
/// it read again, decoding them, as the pane reads it.
fn shows_in(html: &str, env: &Env, text: &str, can_download: bool, names_a_part: &impl Fn(&str) -> bool) -> (bool, Vec<Block>) {
    let blocks = crate::blocks::counted(html, env);
    if shows_html(&blocks, text, can_download, names_a_part) {
        return (true, blocks);
    }
    let written = images(&blocks).iter().any(|b| matches!(&b.kind, BlockKind::Image { src, .. } if crate::data::is_data(src)));
    if !written {
        return (false, blocks);
    }
    let blocks = crate::parse_in(html, env).blocks;
    (shows_html(&blocks, text, can_download, names_a_part), blocks)
}
