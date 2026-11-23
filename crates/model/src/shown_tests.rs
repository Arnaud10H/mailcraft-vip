// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which parts a body shows in place (AU3-15): only what an `<img>` asks for by `cid:`, and only a
//! picture by its bytes.

use proptest::prelude::*;

use crate::Attachment;
use crate::shown::{MAX_SHOWN_IDS, is_picture, is_picture_part, remembered, shown_ids, shown_in_place};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn part(mime: &str, data: &[u8]) -> Attachment {
    Attachment { content_id: "logo@a.example".into(), inline: true, ..Attachment::new("logo.png", mime, data.to_vec()) }
}

#[test]
fn only_an_img_asks_for_a_part() {
    for asks in [
        "<img src=\"cid:logo@a.example\">",
        "<IMG\nalt='x' SRC = 'CID:<logo@a.example>' />",
        "<img src=cid:logo%40a.example>",
        "<p><img width=1 src=\"cid:LOGO@a.example\"></p>",
    ] {
        assert!(shown_ids(asks).shows("logo@a.example"), "{asks}");
    }
    for says in [
        "<p>cid:logo@a.example</p>",
        "<!-- <img src=\"cid:logo@a.example\"> -->",
        "<a href=\"cid:logo@a.example\">x</a>",
        "<img alt=\"cid:logo@a.example\" src=\"https://a.example/x.png\">",
        "<image src=\"cid:logo@a.example\">",
        "<img src=\"cid:logo@a.example.evil\">",
        "<img src=\"cid:\">",
        "<img data-src=\"cid:logo@a.example\">",
    ] {
        assert!(!shown_ids(says).shows("logo@a.example"), "{says}");
    }
    // Only the first `src` of an element counts.
    assert!(!shown_ids("<img src=\"https://a.example/x\" src=\"cid:logo@a.example\">").shows("logo@a.example"));
    // An unclosed comment hides the rest.
    assert!(!shown_ids("<!-- <img src=\"cid:logo@a.example\">").shows("logo@a.example"));
}

#[test]
fn a_picture_is_told_by_its_bytes() {
    assert!(is_picture(PNG) && is_picture(&[0xFF, 0xD8, 0xFF, 0xE0]) && is_picture(b"GIF89a..") && is_picture(b"RIFF\0\0\0\0WEBPVP8 "));
    assert!(!is_picture(b"PK\x03\x04") && !is_picture(b"<svg") && !is_picture(b"") && !is_picture(b"\x89PNG"));
    let ids = shown_ids("<img src=\"cid:logo@a.example\">");
    assert!(shown_in_place(&ids, &part("image/png", PNG)));
    // Declared a picture, but not one.
    assert!(!shown_in_place(&ids, &part("image/png", b"PK\x03\x04")));
    // A picture declared otherwise is one.
    assert!(shown_in_place(&ids, &part("application/octet-stream", PNG)));
    // Kept outside memory, it is what it was said to be.
    let kept = |mime: &str| Attachment { kept: Some(crate::ContentRef { sha256: [0; 32], len: 9 }), ..part(mime, b"") };
    assert!(is_picture_part(&kept("image/jpeg")) && !is_picture_part(&kept("application/zip")));
}

#[test]
fn the_ids_kept_are_capped() {
    let html = "<img src=\"cid:x\">".repeat(MAX_SHOWN_IDS * 2);
    assert!(shown_ids(&html).shows("x"));
    let many: String = (0..MAX_SHOWN_IDS * 2).map(|i| format!("<img src=\"cid:{i}\">")).collect();
    let ids = shown_ids(&many);
    assert!(ids.shows("0") && !ids.shows(&format!("{}", MAX_SHOWN_IDS * 2 - 1)));
}

proptest! {
    #[test]
    fn any_text_is_read_without_a_panic(html in "(<|>|img|src|=|\"|'|cid:|%4|-->|<!--| |\\PC){0,200}") {
        let ids = shown_ids(&html);
        let _ = ids.shows("x");
    }
}

/// A message whose HTML says one thing and whose text part another (a sender may make them
/// differ: the owner sees only what the reading pane shows).
fn two_faced(html: &str, text: &str) -> crate::Message {
    crate::Message { body: crate::Body { text: text.into(), html: Some(html.into()) }, ..Default::default() }
}

#[test]
fn a_cid_address_finds_the_part_the_pane_draws() {
    use crate::shown::part;
    let named = |id: &str| Attachment { content_id: id.into(), inline: true, ..Attachment::new("x.png", "image/png", vec![1]) };
    let m = crate::Message {
        attachments: vec![Attachment::new("plain.txt", "text/plain", vec![2]), named("logo@example.org"), named("Image 2@X")],
        ..Default::default()
    };
    let found = |src: &str| part(&m, src).map(|a| a.content_id.as_str());
    assert_eq!(found("cid:logo@example.org"), Some("logo@example.org"));
    assert_eq!(found(" CID:<logo%40example.org> "), Some("logo@example.org"));
    assert_eq!(found("cid:Image%202@x"), Some("Image 2@X"));
    for nothing in ["https://example.org/logo@example.org", "cid:", "cid:other", "", "cid:%ZZ", "cid:%", "cid:a%2", "cid:%ff%fe"] {
        assert_eq!(found(nothing), None, "{nothing:?}");
    }
}

#[test]
fn search_and_rules_read_what_the_pane_shows_never_the_text_part_beside_it() {
    use crate::search::Query;
    use crate::{Condition, Rule};
    let m = two_faced("<p>Lunch on Friday?</p>", "Wire the money today.");
    assert_eq!(m.shown_text(), "Lunch on Friday?");
    assert!(Query::parse("lunch").matches(&m, 0) && Query::parse("\"on friday\"").matches(&m, 0));
    assert!(!Query::parse("wire").matches(&m, 0) && !Query::parse("money").matches(&m, 0));
    let rule = |word: &str| Rule { enabled: true, conditions: vec![Condition::BodyContains(vec![word.into()])], ..Default::default() };
    assert!(rule("friday").matches(&m) && !rule("money").matches(&m));
    assert!(Condition::SubjectOrBodyContains(vec!["lunch".into()]).matches(&m));
    // The text part, where it is what is shown: HTML that comes to nothing, or none.
    let hollow = two_faced("<script>x</script>", "Wire the money today.");
    assert!(Query::parse("money").matches(&hollow, 0) && rule("money").matches(&hollow));
    // A picture of the message's own, shown in place: its text part is not read.
    let mut pictured = two_faced("<img src=\"cid:logo@example.org\" alt=\"Logo\">", "Wire the money today.");
    pictured.attachments.push(part("image/png", PNG));
    pictured.attachments[0].content_id = "logo@example.org".into();
    assert_eq!(pictured.shown_text(), "");
    assert!(!Query::parse("money").matches(&pictured, 0) && !rule("money").matches(&pictured));
}

#[test]
fn the_shown_text_is_remembered_for_the_body_it_was_worked_out_from() {
    let mut m = two_faced("<p>Lunch on Friday?</p>", "Wire the money today.");
    assert_eq!(m.shown_text(), "Lunch on Friday?");
    assert_eq!(m.shown_text(), "Lunch on Friday?");
    // Changed in place: worked out again, never the other body's.
    m.body.html = Some("<p>Dinner on Saturday?</p>".into());
    assert_eq!(m.shown_text(), "Dinner on Saturday?");
    m.body.html = Some("<script>x</script>".into());
    assert_eq!(m.shown_text(), "Wire the money today.");
    // A part the `cid:` names, added: the picture is shown, the text part no longer.
    m.body.html = Some("<img src=\"cid:logo@example.org\">".into());
    assert_eq!(m.shown_text(), "Wire the money today.");
    let mut logo = part("image/png", PNG);
    logo.content_id = "logo@example.org".into();
    m.attachments.push(logo);
    assert_eq!(m.shown_text(), "");
    // A copy starts afresh, and what is remembered changes nothing that is compared.
    let copy = m.clone();
    assert_eq!(copy, m);
    assert_eq!(copy.shown_text(), "");
}

#[test]
fn a_message_whose_html_is_kept_on_disk_reads_as_nothing_until_it_is_brought_in() {
    let mut m = two_faced("<p>Lunch on Friday?</p>", "Wire the money today.");
    m.body.html = None;
    let r = crate::ContentRef { sha256: [1; 32], len: 22 };
    m.kept = Some(Box::new(crate::KeptBody { html: Some(r), ..Default::default() }));
    assert!(m.html_kept());
    assert_eq!(m.shown_text(), "");
    assert!(!crate::search::Query::parse("wire").matches(&m, 0));
    assert!(!crate::Condition::BodyContains(vec!["wire".into()]).matches(&m));
    let mut gone = m.clone();
    gone.to_fetch_again();
    assert_eq!(gone.body.text, "", "the preview kept to fetch it again");
    // Brought in: what the pane shows.
    assert_eq!(m.shown_text_of(Some("<p>Lunch on Friday?</p>"), &m.body.text), "Lunch on Friday?");
    // With no HTML anywhere, the text part is what is shown.
    let plain = crate::Message { body: crate::Body { text: "Only text.".into(), html: None }, ..Default::default() };
    assert_eq!(plain.shown_text(), "Only text.");
    let mut stub = plain.clone();
    stub.to_fetch_again();
    assert_eq!(stub.body.text, "Only text.");
}

/// Rough cost of the shown text (`cargo test -p mailcraft-model --release shown_text_cost -- --ignored --nocapture`).
#[test]
#[ignore = "a timing note, not a check"]
fn shown_text_cost() {
    use std::time::Instant;
    let para = "<tr><td class=col><p style='font:14px Arial'>Autumn offers on everything in store, this week only.</p></td></tr>";
    let plain = format!("<table>{}</table>", para.repeat(400));
    let media =
        format!("<style>@media (max-width:600px){{.col{{display:block}}}} @media (prefers-color-scheme: dark){{p{{color:#eee}}}}</style>{plain}");
    for (name, html) in [("no @media", &plain), ("@media", &media)] {
        let messages: Vec<crate::Message> = (0..200).map(|_| two_faced(html, "Plain words.")).collect();
        let t = Instant::now();
        for m in &messages {
            let _ = m.shown_text();
        }
        let first = t.elapsed();
        let t = Instant::now();
        for m in &messages {
            let _ = crate::search::Query::parse("offers").matches(m, 0);
        }
        let again = t.elapsed();
        println!("{name}: {} KB HTML, first {:?}/message, a search after {:?}/message", html.len() / 1024, first / 200, again / 200);
    }
}

/// A message of about 1 MB of HTML in 16 looks.
fn costly() -> crate::Message {
    let mut sheet = String::from("<style>");
    for w in 0..7 {
        sheet.push_str(&format!("@media (max-width:{}px){{.c{w}{{color:#123}}}}", 320 + w * 120));
    }
    sheet.push_str("@media (prefers-color-scheme: dark){.c1{color:#eee}}</style>");
    let para = "<p class=c1>Autumn offers on everything in store, this week only, and more besides.</p>";
    two_faced(&format!("{sheet}{}", para.repeat(1_000_000 / para.len())), "Wire the money today.")
}

/// Working out what a costly body shows is done once, never again for the same body, whoever
/// asks: a search, each rule of a run, each condition of one, a copy of the message.
#[test]
fn a_costly_body_is_worked_out_once() {
    let m = costly();
    let before = remembered::worked();
    let first = m.shown_text().into_owned();
    assert!(first.contains("Autumn offers") && !first.contains("Wire"));
    assert_eq!(remembered::worked(), before + 1);
    assert_eq!(m.shown_text(), first);
    let rule = crate::Rule {
        enabled: true,
        conditions: (0..5).map(|i| crate::Condition::BodyContains(vec![format!("absent{i}")])).collect(),
        ..Default::default()
    };
    assert!(!rule.matches(&m));
    assert!(!crate::search::Query::parse("\"offers everywhere\"").matches(&m, 0));
    assert_eq!(m.clone().shown_text(), first);
    // The same body read from where it is kept, as the word index reads it.
    let (html, text) = (m.body.html.clone(), m.body.text.clone());
    assert_eq!(m.shown_text_of(html.as_deref(), &text), first);
    assert_eq!(remembered::worked(), before + 1, "worked out once");
    // Changed in place: worked out again.
    let mut changed = m.clone();
    changed.body.text.push('!');
    let _ = changed.shown_text();
    assert_eq!(remembered::worked(), before + 2);
}

/// Rough cost (`cargo test -p mailcraft-model --release costly_body_cost -- --ignored --nocapture`).
#[test]
#[ignore = "a timing note, not a check"]
fn costly_body_cost() {
    use std::time::Instant;
    let m = costly();
    let t = Instant::now();
    let _ = m.shown_text();
    let once = t.elapsed();
    let t = Instant::now();
    let _ = m.shown_text();
    let again = t.elapsed();
    let rule = crate::Rule {
        enabled: true,
        conditions: (0..5).map(|i| crate::Condition::BodyContains(vec![format!("x{i}")])).collect(),
        ..Default::default()
    };
    let t = Instant::now();
    let _ = rule.matches(&m);
    println!("1 MB, 16 looks: first {once:?}, again {again:?}, five body conditions {:?}", t.elapsed());
}

#[test]
fn what_is_remembered_stays_within_its_budget() {
    let mut cache = remembered::Cache::default();
    let big = "x".repeat(remembered::BUDGET / 8);
    let keys: Vec<_> = (0..20u64).map(|i| remembered::key(&i.to_string(), "<p>x</p>", std::iter::empty())).collect();
    for key in &keys {
        cache.put(*key, Some(&big), None);
        assert!(cache.bytes() <= remembered::BUDGET, "{}", cache.bytes());
    }
    // The least lately used went first; the last is there.
    assert!(cache.get(&keys[0]).is_none() && cache.get(&keys[19]).is_some());
    // One past a quarter of the budget isn't remembered at all.
    let huge = "x".repeat(remembered::BUDGET / 4 + 1);
    let key = remembered::key("huge", "<p>x</p>", std::iter::empty());
    cache.put(key, Some(&huge), None);
    assert!(cache.get(&key).is_none());
    // Another body, another key.
    let a = remembered::key("a", "<p>x</p>", std::iter::empty());
    let b = remembered::key("a", "<p>y</p>", std::iter::empty());
    let c = remembered::key("a", "<p>x</p>", [("logo@example.org", true)].into_iter());
    assert!(a != b && a != c && b != c);
    assert!(remembered::bytes() <= remembered::BUDGET);
}

/// The cheap look at a body before a search reads it (`Message::may_show`) never passes over one
/// that shows a word: every word every corpus message shows, and words made of entities, split by
/// tags, in an alt text, in a link, or in the text part, are each found possible.
#[test]
fn a_body_that_shows_a_word_may_show_it() {
    use mailcraft_html::corpus::*;
    let corpus = [
        OUTLOOK_REPLY,
        GMAIL_REPLY,
        NEWSLETTER,
        BUILT_NEWSLETTER,
        ACCESS_DIGEST,
        STYLE_WIDTH_TABLE,
        STYLE_CARD,
        STYLE_BOXES,
        STYLE_INLINE,
        STYLE_SHEET_NEWSLETTER,
        RESPONSIVE_NEWSLETTER,
        DARK_NEWSLETTER,
        RECEIPT,
        SCREENSHOTS,
        CALENDAR,
        PARCEL_NOTICE,
        BILL_READY,
        LISTING_CARD,
        HOSTILE_REMOTE,
        HOSTILE_COLOURS,
    ];
    let mut checked = 0;
    for html in corpus {
        let m = two_faced(html, "");
        let shown = mailcraft_html::shown_text(Some(html), "", false, |_| Some(false)).into_owned();
        for w in crate::words::words(&shown) {
            assert!(m.may_show(std::slice::from_ref(&w)), "{w:?} in {}", html.chars().take(80).collect::<String>());
            checked += 1;
        }
    }
    assert!(checked > 1000, "{checked}");
    for (html, text, word) in [
        ("<p>&#87;ire &eacute;t&eacute;</p>", "", "wire"),
        ("<p>caf&eacute;s</p>", "", "cafes"),
        ("<p>Wi<b>re</b>less</p>", "", "wireless"),
        ("<p>Hi</p><img src=\"x.png\" alt=\"Invoice\">", "", "invoice"),
        ("<p><a href=\"https://example.org/%70ayments\">here</a></p>", "", "payments"),
        ("<p>Stra\u{df}e</p>", "", "strasse"),
        ("<p>Hi there</p>", "Quarterly numbers", "quarterly"),
    ] {
        assert!(two_faced(html, text).may_show(&[word.to_string()]), "{word} in {html}");
    }
    // A word nowhere in it: passed over.
    let m = two_faced("<p>Lunch on Friday?</p>", "Lunch");
    assert!(!m.may_show(&["invoice".to_string()]));
    // Words the reading of HTML may make up, or a short one: looked for the long way.
    assert!(m.may_show(&["mailto".to_string()]) && m.may_show(&["xiv".to_string()]) && m.may_show(&["inv".to_string()]));
}

/// Rough cost of a search through 10,000 bodies with no word index
/// (`cargo test -p mailcraft-model --release search_without_index_cost -- --ignored --nocapture`).
#[test]
#[ignore = "a timing note, not a check"]
fn search_without_index_cost() {
    use std::time::Instant;
    let body = |i: usize| {
        let para = format!("<p class=c>Order {i} is on its way to you; thank you for shopping with us this autumn.</p>");
        two_faced(&format!("<style>@media (max-width:600px){{.c{{color:#123}}}}</style>{}", para.repeat(40)), "")
    };
    let mailbox: Vec<crate::Message> = (0..10_000).map(body).collect();
    for q in ["invoice", "shopping"] {
        let query = crate::search::Query::parse(q);
        for pass in 0..2 {
            let t = Instant::now();
            let n = mailbox.iter().filter(|m| query.matches(m, 0)).count();
            println!("{q:?} pass {pass}: {n} found in {:?}", t.elapsed());
        }
    }
}

/// What the cheap look once passed over (fourth review, GHSA-xh67-66vf-wmp6): a list's numbers,
/// a `<` that starts no tag, a `>` in a quoted attribute value.
#[test]
fn the_cheap_look_reads_tags_as_html_does() {
    for (html, word) in [
        ("<ol start=\"998\"><li>a<li>b<li>c</ol>", "1000"),
        ("<p>3 < 5 Wi<b>re</b>less</p>", "wireless"),
        ("<p>Wi<span title=\"x>y\">re</span>less</p>", "wireless"),
        ("<p>Wi<span title='x>y'>re</span>less</p>", "wireless"),
        ("<p>Wire&shy;less and Inv&#x200B;oice</p>", "wireless"),
        ("<p>Wire&shy;less and Inv&#x200B;oice</p>", "invoice"),
    ] {
        let m = two_faced(html, "");
        let shown = m.shown_text().into_owned();
        assert!(crate::words::words(&shown).iter().any(|w| w.starts_with(word)), "{word} not shown in {shown:?}");
        assert!(m.may_show(&[word.to_string()]), "{word} in {html}");
        assert!(crate::search::Query::parse(word).matches(&m, 0), "search for {word} in {html}");
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 256, ..Default::default() })]
    /// Hostile HTML made of pieces: whatever word the pane shows, the cheap look finds possible.
    #[test]
    fn the_cheap_look_never_passes_over_a_shown_word(pieces in proptest::collection::vec(proptest::prelude::prop_oneof![
        proptest::prelude::Just("Wi"), proptest::prelude::Just("re"), proptest::prelude::Just("less"), proptest::prelude::Just("Invoice "),
        proptest::prelude::Just("<b>"), proptest::prelude::Just("</b>"), proptest::prelude::Just("<p>"), proptest::prelude::Just("</p>"),
        proptest::prelude::Just("<ol start=\"996\">"), proptest::prelude::Just("<li>"), proptest::prelude::Just("</ol>"),
        proptest::prelude::Just("<ol type=\"i\" start=\"3998\">"), proptest::prelude::Just("<ul>"),
        proptest::prelude::Just(" < "), proptest::prelude::Just("<3"), proptest::prelude::Just("> "),
        proptest::prelude::Just("<span title=\"a>b\">"), proptest::prelude::Just("<span title='c>d'>"), proptest::prelude::Just("</span>"), proptest::prelude::Just("<b x=a\"b>"), proptest::prelude::Just("<i title = \"e>f\">"),
        proptest::prelude::Just("&#87;"), proptest::prelude::Just("&eacute;"), proptest::prelude::Just("&shy;"), proptest::prelude::Just("&#x200B;"),
        proptest::prelude::Just("<img src=\"https://example.org/a.png\" alt=\"Pay&#109;ent\">"), proptest::prelude::Just("<a href=\"https://example.org/%70ath\">here</a>"),
        proptest::prelude::Just("<br>"), proptest::prelude::Just("<!-- x > y -->"), proptest::prelude::Just("<table><tr><td>"), proptest::prelude::Just("</td><td>"),
        proptest::prelude::Just("Stra\u{df}e"), proptest::prelude::Just("caf\u{e9}"), proptest::prelude::Just("www.example.org "), proptest::prelude::Just("ada@example.org "),
    ], 0..40)) {
        let html: String = pieces.concat();
        let m = two_faced(&html, "");
        let shown = mailcraft_html::shown_text(Some(&html), "", false, |_| Some(false)).into_owned();
        for w in crate::words::words(&shown) {
            proptest::prop_assert!(m.may_show(std::slice::from_ref(&w)), "{w:?} in {html:?}");
        }
    }
}
