// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! MailCraft VIP's data in the mailbox: as the VIP builds before 0.16 wrote it, and within caps.

use crate::vip::{AutoReply, MAX_TEXT, Vip};
use crate::{Address, Mailbox, Message};

fn mail(from: &str, headers: &[(&str, &str)]) -> Message {
    Message {
        from: Address { name: String::new(), email: from.into() },
        date: 1_000_000,
        received: 1_000_100,
        headers: headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect(),
        ..Default::default()
    }
}

#[test]
fn a_mailbox_of_the_older_vip_builds_opens_with_its_templates() {
    // As vip-ucs wrote it: only what isn't empty.
    let json = serde_json::json!({"version": 3, "vip": {"templates": [{"id": 21, "name": "Relance devis", "subject": "Votre devis", "body": "Bonjour,\nAvez-vous pu regarder le devis ?"}]}});
    let mb: Mailbox = serde_json::from_value(json).unwrap();
    assert_eq!(mb.vip.templates.len(), 1);
    assert_eq!((mb.vip.templates[0].id, mb.vip.templates[0].name.as_str()), (21, "Relance devis"));
    // Written back the same way.
    let again = serde_json::to_value(&mb).unwrap();
    assert_eq!(again["vip"]["templates"][0]["name"], "Relance devis");
    assert!(again["vip"].get("senders").is_none() && again["vip"].get("autoReply").is_none());
    // None: no `vip` at all.
    assert!(serde_json::to_value(Mailbox::default()).unwrap().get("vip").is_none());
}

#[test]
fn junk_in_the_vip_part_leaves_the_mailbox_opening() {
    let json = serde_json::json!({"version": 3, "vip": {"senders": ["a@example.org", 7], "templates": [{"name": 3}, {"id": 1, "name": "Ok", "body": "x"}], "autoReply": "on"}});
    let mb: Mailbox = serde_json::from_value(json).unwrap();
    assert_eq!(mb.vip.senders, ["a@example.org"]);
    assert_eq!(mb.vip.templates.len(), 1);
    let mb: Mailbox = serde_json::from_value(serde_json::json!({"version": 3, "vip": 12})).unwrap();
    assert!(mb.vip.is_empty());
    let long = serde_json::json!({"version": 3, "vip": {"templates": [{"id": 1, "name": "Long", "body": "é".repeat(MAX_TEXT + 10)}]}});
    let mb: Mailbox = serde_json::from_value(long).unwrap();
    assert_eq!(mb.vip.templates[0].body.chars().count(), MAX_TEXT);
}

#[test]
fn auto_reply_skips_automatic_and_list_mail() {
    let r = AutoReply { enabled: true, message: "Away".into(), since: 1_000_000, ..Default::default() };
    assert!(r.answers(&mail("ada@example.org", &[]), "me@example.org"));
    assert!(!r.answers(&mail("me@example.org", &[]), "me@example.org"));
    assert!(!r.answers(&mail("no-reply@example.org", &[]), "me@example.org"));
    assert!(!r.answers(&mail("ada@example.org", &[("Auto-Submitted", "auto-replied")]), "me@example.org"));
    assert!(!r.answers(&mail("ada@example.org", &[("Precedence", "bulk")]), "me@example.org"));
    assert!(!r.answers(&mail("ada@example.org", &[("List-Id", "<news.example.org>")]), "me@example.org"));
    let done = AutoReply { replied: vec!["ada@example.org".into()], ..r.clone() };
    assert!(!done.answers(&mail("ada@example.org", &[]), "me@example.org"));
    let later = AutoReply { since: 2_000_000, ..r.clone() };
    assert!(!later.answers(&mail("ada@example.org", &[]), "me@example.org"));
    let ended = AutoReply { end: Some(1_000_050), ..r };
    assert!(!ended.answers(&mail("ada@example.org", &[]), "me@example.org"));
}

#[test]
fn vip_is_case_blind() {
    let v = Vip { senders: vec!["ada@example.org".into()], ..Default::default() };
    assert!(v.is_vip(" Ada@Example.org "));
    assert!(!v.is_vip(""));
}
