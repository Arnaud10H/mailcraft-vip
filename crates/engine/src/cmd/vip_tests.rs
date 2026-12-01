// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! MailCraft VIP's senders who matter: their mail is marked VIP (the category and high
//! importance), what is here already and what arrives, and found with `category:VIP`.

use mailcraft_model::sync::{FolderDelta, SyncResult};
use mailcraft_model::{Address, FolderKind, Id, Importance, Message};
use serde_json::{Value, json};

use super::account::apply_sync;
use crate::{Session, sample};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// An IMAP account whose Inbox follows "INBOX", read once with nothing in it.
fn imap(s: &mut Session) -> Id {
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let account = run(s, "account.add", servers)["id"].as_u64().unwrap();
    let folder = FolderDelta { remote: "INBOX".into(), kind: FolderKind::Inbox, uid_validity: 7, ..Default::default() };
    apply_sync(s, SyncResult { account, folders: vec![folder], ..Default::default() }).unwrap();
    account
}

/// New mail from `from` that the server lists in the Inbox (UID `uid`): its id here.
fn arrives(s: &mut Session, account: Id, uid: u32, from: &str, subject: &str) -> Id {
    let inbox = s.mailbox.folder_of_kind(account, FolderKind::Inbox).unwrap();
    let m = Message {
        uid,
        from: Address { name: String::new(), email: from.into() },
        subject: subject.into(),
        message_id: format!("{subject}@mail.example"),
        date: s.now(),
        ..Default::default()
    };
    let folder = FolderDelta {
        id: Some(inbox),
        remote: "INBOX".into(),
        kind: FolderKind::Inbox,
        uid_validity: 7,
        uid_seen: uid,
        new: vec![m],
        ..Default::default()
    };
    apply_sync(s, SyncResult { account, folders: vec![folder], ..Default::default() }).unwrap();
    s.mailbox.messages_in(inbox).find(|m| m.uid == uid).map(|m| m.id).unwrap()
}

#[test]
fn vip_senders_are_marked_now_and_as_mail_arrives() {
    let mut s = Session::at(sample::mailbox(1_800_000_000, 0), 1_800_000_000, 0);
    let account = imap(&mut s);
    let some = s.mailbox.messages.values().next().unwrap().from.email.clone();
    let r = run(&mut s, "vip.add", json!({"email": some.to_uppercase()}));
    assert!(r["tagged"].as_u64().unwrap() >= 1);
    let marked = |s: &Session, email: &str| {
        s.mailbox
            .messages
            .values()
            .filter(|m| m.from.email.eq_ignore_ascii_case(email))
            .all(|m| m.has_category("VIP") && m.importance == Importance::High)
    };
    assert!(marked(&s, &some));
    // On the shared list of categories, which the search and the rules offer.
    assert!(s.mailbox.category("VIP").is_some());
    run(&mut s, "vip.add", json!({"email": "boss@example.org"}));
    let id = arrives(&mut s, account, 3, "Boss@Example.org", "Budget");
    assert!(s.mailbox.message(id).unwrap().has_category("VIP"));
    let other = arrives(&mut s, account, 4, "someone@example.org", "News");
    assert!(!s.mailbox.message(other).unwrap().has_category("VIP"));
    assert_eq!(run(&mut s, "vip.list", json!({}))["senders"], json!([some.to_lowercase(), "boss@example.org"]));
    // Found by its category.
    let q = mailcraft_model::search::Query::parse("category:VIP");
    assert!(q.matches(s.mailbox.message(id).unwrap(), 0) && !q.matches(s.mailbox.message(other).unwrap(), 0));
    run(&mut s, "vip.remove", json!({"email": "boss@example.org"}));
    let m = s.mailbox.message(id).unwrap();
    assert!(!m.has_category("VIP") && m.importance == Importance::Normal);
    assert!(s.run("vip.remove", &json!({"email": "boss@example.org"})).is_err());
    assert!(s.run("vip.add", &json!({"email": "not an address"})).is_err());
}

#[test]
fn the_sender_of_the_selected_message_is_the_one_named_by_default() {
    let mut s = Session::at(sample::mailbox(1_800_000_000, 0), 1_800_000_000, 0);
    let m = s.mailbox.messages.values().next().unwrap().clone();
    run(&mut s, "mail.select", json!({"id": m.id}));
    run(&mut s, "vip.add", json!({}));
    assert_eq!(s.mailbox.vip.senders, [m.from.email.to_lowercase()]);
    assert!(s.mailbox.message(m.id).unwrap().has_category("VIP"));
}

#[test]
fn a_template_is_saved_listed_put_in_and_deleted() {
    let mut s = Session::at(sample::mailbox(1_800_000_000, 0), 1_800_000_000, 0);
    let saved = run(
        &mut s,
        "template.save",
        json!({"name": "Relance devis", "subject": "Votre devis", "body": "Bonjour,\nAvez-vous pu regarder le devis ?"}),
    );
    assert_eq!(saved["replaced"], false);
    // The same name (whatever its case) replaces it.
    assert_eq!(
        run(&mut s, "template.save", json!({"name": "relance DEVIS", "subject": "Votre devis", "body": "Bonjour,\nOù en est le devis ?"}))["replaced"],
        true
    );
    let list = run(&mut s, "template.list", json!({}));
    assert_eq!(list["templates"].as_array().unwrap().len(), 1);
    assert_eq!(list["templates"][0]["name"], "Relance devis");
    // Put in a new message: its words at the cursor, its subject while there is none.
    run(&mut s, "mail.new", json!({"to": "maya@lumen.example"}));
    run(&mut s, "insert.quickParts", json!({"name": "Relance devis"}));
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.subject, "Votre devis");
    assert!(c.body.text().text().contains("Où en est le devis ?") && c.dirty);
    // Saved from the message being written.
    run(&mut s, "template.save", json!({"name": "Copie"}));
    assert!(s.mailbox.vip.templates.iter().any(|t| t.name == "Copie" && t.body.contains("Où en est le devis ?")));
    run(&mut s, "template.remove", json!({"name": "Relance devis"}));
    assert!(s.run("insert.quickParts", &json!({"name": "Relance devis"})).is_err());
    assert!(s.run("template.save", &json!({"name": "  "})).is_err());
    run(&mut s, "compose.close", json!({"discard": true}));
    assert!(s.run("template.save", &json!({"name": "Rien"})).is_err());
}
