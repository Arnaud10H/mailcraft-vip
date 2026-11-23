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
//! download. Otherwise it shows the text part.

use std::borrow::Cow;

use crate::{Block, BlockKind, has_text, images};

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

/// The text of a message's body as the reading pane shows it ([`shows_html`]): its HTML as text
/// (a picture drawn in place leaves no `[alt text]`, one on the web keeps it, as a quote reads),
/// else its text part `text` as it is (borrowed: only then). Read as for the default pane (`@media`
/// aside).
pub fn shown_text<'a>(html: Option<&str>, text: &'a str, can_download: bool, names_a_part: impl Fn(&str) -> bool) -> Cow<'a, str> {
    let Some(html) = html else { return Cow::Borrowed(text) };
    let mut blocks = crate::parse(html);
    if !shows_html(&blocks, text, can_download, names_a_part) {
        return Cow::Borrowed(text);
    }
    crate::text::drawn(&mut blocks);
    Cow::Owned(crate::blocks_to_text(&blocks))
}
