// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The rules read what the reading pane shows of mail as it comes only within
//! [`Session::rule_work`] for each taking-in of a server's answer: a sender can make one body cost
//! most of a second to work out, and the window waits on this (eighth review,
//! GHSA-xh67-66vf-wmp6). A message whose body didn't fit has its rules wait, kept with it in the
//! file, and have their say at a later taking-in: never skipped. Counted in bodies worked out,
//! not in time.

use mailcraft_model::shown::remembered;
use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, Body, FlagStatus, FolderKind, Id, Message};
use serde_json::json;

use crate::Session;
use crate::cmd::account::apply_sync;

/// An IMAP account whose Inbox has been read whole once, with two rules of this computer: one that
/// reads the text (it files invoices in Archive), one that doesn't (it flags Zoe's mail).
fn imap() -> (Session, Id) {
    let mut s = Session::empty();
    let a = s.run("account.add", &json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let first = FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen: 1, complete: true, ..Default::default() };
    apply_sync(&mut s, SyncResult { account: a, folders: vec![first], ..Default::default() }).unwrap();
    let archive = s.mailbox.folder_of_kind(a, FolderKind::Archive).unwrap();
    let invoices =
        json!({"name": "Invoices", "conditions": [{"type": "bodyContains", "value": "invoice"}], "actions": [{"type": "moveTo", "value": archive}]});
    s.run("rules.add", &invoices).unwrap();
    let zoe = json!({"name": "Zoe", "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": "flag"}]});
    s.run("rules.add", &zoe).unwrap();
    (s, a)
}

/// HTML of some 32 KB in four looks (wide or narrow, light or dark), its own for `tag` and `uid`.
fn html(tag: &str, uid: u32) -> String {
    let sheet = "<style>@media (max-width:600px){.c{color:#123}} @media (prefers-color-scheme: dark){.c{color:#eee}}</style>";
    let para = "<p class=c>Autumn offers on everything in store, this week only.</p>";
    format!("{sheet}<p>Your invoice {tag} {uid}</p>{}", para.repeat(32 * 1024 / para.len()))
}

fn arriving(a: Id, tag: &str, uids: std::ops::RangeInclusive<u32>) -> SyncResult {
    let new = uids
        .clone()
        .map(|uid| Message {
            uid,
            from: Address::new("Zoe Park", "zoe@example.org"),
            subject: format!("Statement {uid}"),
            message_id: format!("{tag}-{uid}@example.org"),
            body: Body { text: String::new(), html: Some(html(tag, uid)) },
            ..Default::default()
        })
        .collect();
    let delta = FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, uid_seen: *uids.end(), new, ..Default::default() };
    SyncResult { account: a, folders: vec![delta], ..Default::default() }
}

/// (Filed, waiting) of the messages that came.
fn filed(s: &Session, a: Id) -> (usize, usize) {
    let archive = s.mailbox.folder_of_kind(a, FolderKind::Archive).unwrap();
    let came = || s.mailbox.messages.values().filter(|m| m.subject.starts_with("Statement "));
    (came().filter(|m| m.folder == archive).count(), came().filter(|m| m.rules_waiting.is_some()).count())
}

#[test]
fn rules_read_arriving_mail_within_a_budget_and_the_rest_waits_its_turn() {
    let (mut s, a) = imap();
    let each = html("budget-r", 2).len() as u64 * 4;
    s.rule_work = 2 * each + each / 2;
    let before = remembered::worked();
    apply_sync(&mut s, arriving(a, "budget-r", 2..=7)).unwrap();
    let worked = remembered::worked() - before;
    assert!(worked <= 3, "{worked} bodies worked out");
    let (done, waiting) = filed(&s, a);
    assert!(done >= 2 && done + waiting == 6, "{done} filed, {waiting} waiting");
    // A message's rules run in order, all at its turn: the one after the rule that waits too.
    let flagged = |s: &Session| s.mailbox.messages.values().filter(|m| m.subject.starts_with("Statement ") && m.flag == FlagStatus::Flagged).count();
    assert_eq!(flagged(&s), done);
    // What waits is kept with the message in the file, and said to be waiting for time.
    let one = s.mailbox.messages.values().find(|m| m.rules_waiting.is_some()).unwrap();
    let written = serde_json::to_value(one.as_ref()).unwrap();
    assert_eq!(written["rulesWaiting"]["deferred"], true, "{}", written["rulesWaiting"]);
    // Each later taking-in, though it brings nothing, gives the rest their turn, until none waits.
    for _ in 0..4 {
        apply_sync(&mut s, SyncResult { account: a, ..Default::default() }).unwrap();
    }
    assert_eq!(filed(&s, a), (6, 0));
    assert_eq!(flagged(&s), 6);
    assert_eq!(remembered::worked() - before, 6, "each body worked out once");
}

/// What the rules do to a message is the same whether its body was read as it came or at a later
/// turn: a rule after one that waits doesn't act first and change what the earlier one reads.
#[test]
fn a_rule_that_waits_reads_the_message_as_it_came() {
    let outcome = |work: u64, tag: &str| {
        let (mut s, a) = imap();
        let archive = s.mailbox.folder_of_kind(a, FolderKind::Archive).unwrap();
        s.mailbox.rules.clear();
        let first = json!({"name": "Invoices", "conditions": [{"type": "bodyContains", "value": "invoice"}],
            "exceptions": [{"type": "category", "value": "Processed"}], "actions": [{"type": "moveTo", "value": archive}], "stop": true});
        s.run("rules.add", &first).unwrap();
        let then = json!({"name": "Mark", "conditions": [{"type": "fromContains", "value": "zoe"}], "actions": [{"type": "categorize", "value": "Processed"}]});
        s.run("rules.add", &then).unwrap();
        s.rule_work = work;
        apply_sync(&mut s, arriving(a, tag, 2..=2)).unwrap();
        s.rule_work = mailcraft_model::RULE_WORK;
        apply_sync(&mut s, SyncResult { account: a, ..Default::default() }).unwrap();
        let m = s.mailbox.messages.values().find(|m| m.subject == "Statement 2").unwrap();
        (m.folder == archive, m.categories.clone(), m.rules_waiting.is_some())
    };
    let at_once = outcome(mailcraft_model::RULE_WORK, "budget-t");
    assert_eq!(at_once, (true, Vec::<String>::new(), false));
    assert_eq!(outcome(1, "budget-u"), at_once);
}

/// What didn't fit has its turn at the next taking-in, and a taking-in's budget holds the largest
/// body there can be: no message waits for ever.
#[test]
fn a_body_larger_than_the_budget_is_read_at_its_turn() {
    let (mut s, a) = imap();
    s.rule_work = 1;
    apply_sync(&mut s, arriving(a, "budget-s", 2..=3)).unwrap();
    assert_eq!(filed(&s, a), (0, 2));
    s.rule_work = mailcraft_model::RULE_WORK;
    apply_sync(&mut s, SyncResult { account: a, ..Default::default() }).unwrap();
    assert_eq!(filed(&s, a), (2, 0));
    assert!(mailcraft_model::RULE_WORK >= mailcraft_html::MAX_INPUT_WITH_PICTURES as u64);
}

/// Rough timings (`cargo test -p mailcraft-engine --release rules_budget_cost -- --ignored --nocapture`):
/// 100 hostile messages (1 MB of HTML in 14 looks) come in one answer to a rule that reads the
/// text; with `UNBOUNDED=1`, as rules with no bound would read them.
#[test]
#[ignore = "a timing note, not a check"]
fn rules_budget_cost() {
    use std::time::Instant;
    let (mut s, a) = imap();
    let mut sheet = String::from("<style>");
    for w in 0..6 {
        sheet.push_str(&format!("@media (max-width:{}px){{.c{w}{{color:#123}}}}", 320 + w * 160));
    }
    sheet.push_str("@media (prefers-color-scheme: dark){.c1{color:#eee}}</style>");
    let mut result = arriving(a, "cost", 2..=101);
    for (i, m) in result.folders[0].new.iter_mut().enumerate() {
        m.body.html = Some(format!("{sheet}<p>{i}</p>{}", "<p class=c1>Autumn offers on everything this week only.</p>".repeat(19_500)));
    }
    if std::env::var_os("UNBOUNDED").is_some() {
        s.rule_work = u64::MAX;
    }
    let t = Instant::now();
    apply_sync(&mut s, result).unwrap();
    println!("arrival: {:?}, {:?} filed/waiting", t.elapsed(), filed(&s, a));
    for _ in 0..3 {
        let t = Instant::now();
        apply_sync(&mut s, SyncResult { account: a, ..Default::default() }).unwrap();
        println!("next: {:?}, {:?} filed/waiting", t.elapsed(), filed(&s, a));
    }
}
