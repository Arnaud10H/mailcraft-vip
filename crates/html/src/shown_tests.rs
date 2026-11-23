// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which body the reading pane shows, and the text everyone else reads of it: never a text part
//! the pane doesn't show.

use std::borrow::Cow;

use crate::{is_offered, parse, shown_text, shows_html};

const NO_PART: fn(&str) -> bool = |_| false;
/// A 1×1 PNG, written into the message.
const DATA_PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

fn shown(html: Option<&str>, text: &str) -> String {
    shown_text(html, text, true, NO_PART).into_owned()
}

#[test]
fn html_that_says_something_is_what_is_read_never_the_text_part_beside_it() {
    let read = shown(Some("<p>Meet at noon.</p>"), "Wire the money to account 1234 today.");
    assert_eq!(read, "Meet at noon.");
    // A blank text part, or none.
    assert_eq!(shown(Some("<p>Meet at noon.</p>"), " \r\n "), "Meet at noon.");
    assert_eq!(shown(Some("<p>Only HTML.</p>"), "Only HTML."), "Only HTML.");
}

#[test]
fn the_text_part_is_read_when_it_is_what_the_pane_shows() {
    // No HTML.
    assert!(matches!(shown_text(None, "Only text.", true, NO_PART), Cow::Borrowed("Only text.")));
    // HTML that comes to nothing: only a script, only what it hides, an empty page.
    for html in ["<script>alert(1)</script>", "<div style=\"display:none\">Hidden words</div>", "<html><body></body></html>"] {
        assert!(matches!(shown_text(Some(html), "The text part.", true, NO_PART), Cow::Borrowed("The text part.")), "{html}");
        assert!(!shows_html(&parse(html), "The text part.", true, NO_PART), "{html}");
    }
}

#[test]
fn a_picture_shown_in_place_is_the_html_and_leaves_no_alt_text() {
    let cid = "<img src=\"cid:logo@example.org\" alt=\"Logo\">";
    // A part of the message the `cid:` names: shown, so the text part isn't.
    assert_eq!(shown_text(Some(cid), "Plain words.", false, |src| src == "cid:logo@example.org"), "");
    // One that names nothing of the message: the pane shows the text part.
    assert_eq!(shown_text(Some(cid), "Plain words.", false, NO_PART), "Plain words.");
    // A picture written into the message.
    let data = format!("<img src=\"{DATA_PNG}\" alt=\"Logo\">");
    assert_eq!(shown_text(Some(&data), "Plain words.", false, NO_PART), "");
    // One written into it that isn't a picture the pane draws.
    assert_eq!(shown_text(Some("<img src=\"data:image/png;base64,AAAA\" alt=\"x\">"), "Plain words.", false, NO_PART), "Plain words.");
}

#[test]
fn pictures_on_the_web_are_shown_where_they_can_be_downloaded() {
    let remote = "<img src=\"https://example.org/sale.png\" width=\"600\" height=\"300\" alt=\"Autumn sale\">";
    let can = shown_text(Some(remote), "Plain words.", true, NO_PART);
    assert!(can.contains("Autumn sale") && !can.contains("Plain"), "{can}");
    assert_eq!(shown_text(Some(remote), "Plain words.", false, NO_PART), "Plain words.");
    // A picture there to count the reader is not offered.
    let pixel = "<img src=\"https://example.org/p.gif\" width=\"1\" height=\"1\">";
    assert_eq!(shown_text(Some(pixel), "Plain words.", true, NO_PART), "Plain words.");
    assert!(is_offered(" HTTPS://example.org/a.png", None, Some(3)));
    assert!(!is_offered("https://example.org/a.png", Some(2), None));
    assert!(!is_offered("cid:a@example.org", None, None) && !is_offered("ftp://example.org/a.png", None, None) && !is_offered("", None, None));
}

#[test]
fn hostile_bodies_never_panic() {
    for html in ["<img src=\"cid:", "<img src=\"https://", "<table><tr><td><img src=\"cid:x\"></table>", "\u{0}<p>\u{202e}x", "<img"] {
        let _ = shown_text(Some(html), "", true, |_| true);
        let _ = shown_text(Some(html), "x", false, NO_PART);
    }
}
