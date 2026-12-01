// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What MailCraft VIP (Artisan Digital's fork) adds: VIP senders, message templates, and automatic
//! replies sent from this computer for an IMAP account, whose server has no standard way to send
//! them (a Microsoft account's are its server's: `account.automaticReplies`). The data is
//! [`mailcraft_model::vip`].

use mailcraft_model::time::Timestamp;
use mailcraft_model::vip::{MAX_REPLIED, MAX_TEMPLATES, MAX_TEXT, MAX_VIPS, Template, VIP_CATEGORY};
use mailcraft_model::{AccountKind, Address, FolderKind, Id, Importance, Mailbox, Message, Rgb, clean_name, normalize_subject};
use serde_json::{Value, json};

use super::{bad, fail, needs_compose};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("vip.add", "Add VIP", "Home › Tags", add)
            .params(r#"{"email"?: string, "id"?: number} (default: the sender of the selected message) — mail from them is marked VIP (the category VIP and high importance), now and as it arrives; find it with `category:VIP`"#),
        CommandSpec::new("vip.remove", "Remove VIP", "Home › Tags", remove).params(r#"{"email"?: string, "id"?: number} (default: the sender of the selected message) — no longer VIP: their mail loses the category and its high importance"#),
        CommandSpec::new("vip.list", "VIP Senders", "Home › Tags", list).pure().params(r#"{} — the VIP senders' addresses: {"senders": [string]}"#),
        CommandSpec::new("template.save", "Save as Template", "Insert › Text", template_save)
            .params(r#"{"name": string, "subject"?: string, "body"?: string} (default: the subject and text of the message being written); a template of that name is replaced"#),
        CommandSpec::new("template.remove", "Delete Template", "Insert › Text", template_remove).params(r#"{"name": string}"#),
        CommandSpec::new("template.list", "Templates", "Insert › Text", template_list)
            .pure()
            .params(r#"{} — the templates: {"templates": [{"id", "name", "subject"?, "body"}]} (the owner's own texts)"#),
        CommandSpec::new("insert.quickParts", "Saved Text", "Insert › Text", insert_template)
            .pure()
            .params(r#"{"name": string} — the template's text at the cursor, and its subject when there is none yet"#)
            .when_writing(needs_compose),
        CommandSpec::new("vip.automaticReplies", "Automatic Replies Sent from This Computer", "File › Info", auto_reply).params(
            r#"{"enabled"?: bool, "message"?: string, "subject"?: string, "start"?: "2026-10-20T08:00"|null, "end"?: same} — while on, this computer answers once each sender of new mail in the Inbox of an IMAP account, at its Send/Receive (never mailing lists, bulk or automatic mail, nor mail from before it was turned on); no params: what is set. A Microsoft account's automatic replies are its server's (account.automaticReplies)"#,
        ),
    ]
}

// ---- VIP senders ----

fn sender(s: &Session, v: &Value) -> Result<String, CmdError> {
    let email = match p::str(v, "email") {
        Some(e) => e.to_string(),
        None => {
            let id = p::id(v, "id").or(s.sel.focus()).ok_or_else(|| bad("`email` or a selected message is needed"))?;
            s.mailbox.message(id).ok_or_else(|| failed!("no message with id {id}", id))?.from.email.clone()
        }
    };
    let email = email.trim().to_lowercase();
    if !(Address { name: String::new(), email: email.clone() }).is_valid() {
        return Err(failed!("\"{email}\" isn't an e-mail address", email));
    }
    Ok(email)
}

/// Mark (or unmark) `email`'s mail VIP: the category, and high importance. How many changed.
fn tag_from(mb: &mut Mailbox, email: &str, on: bool) -> usize {
    let ids: Vec<Id> = mb.messages.values().filter(|m| m.from.email.trim().eq_ignore_ascii_case(email)).map(|m| m.id).collect();
    let mut n = 0;
    for id in ids {
        let Ok(m) = mb.message_mut(id) else { continue };
        if on && !m.has_category(VIP_CATEGORY) {
            m.categories.push(VIP_CATEGORY.into());
            m.importance = Importance::High;
            n += 1;
        } else if !on && m.has_category(VIP_CATEGORY) {
            m.categories.retain(|c| !c.eq_ignore_ascii_case(VIP_CATEGORY));
            m.importance = Importance::Normal;
            n += 1;
        }
    }
    n
}

fn add(s: &mut Session, v: &Value) -> CmdResult {
    let email = sender(s, v)?;
    if !s.mailbox.vip.is_vip(&email) {
        if s.mailbox.vip.senders.len() >= MAX_VIPS {
            return Err(fail("there are too many VIP senders"));
        }
        s.mailbox.vip.senders.push(email.clone());
    }
    // On the shared list (the one a search and the rules offer).
    if s.mailbox.category(VIP_CATEGORY).is_none() {
        s.mailbox.set_category(0, VIP_CATEGORY, Rgb(0xC9, 0x9A, 0x06))?;
    }
    let tagged = tag_from(&mut s.mailbox, &email, true);
    Ok(json!({"email": email, "tagged": tagged}))
}

fn remove(s: &mut Session, v: &Value) -> CmdResult {
    let email = sender(s, v)?;
    let before = s.mailbox.vip.senders.len();
    s.mailbox.vip.senders.retain(|e| *e != email);
    if s.mailbox.vip.senders.len() == before {
        return Err(failed!("{email} isn't a VIP sender", email));
    }
    let untagged = tag_from(&mut s.mailbox, &email, false);
    Ok(json!({"email": email, "untagged": untagged}))
}

fn list(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"senders": s.mailbox.vip.senders}))
}

// ---- templates ----

fn template_save(s: &mut Session, v: &Value) -> CmdResult {
    let name = clean_name(p::req_str(v, "name")?).ok_or_else(|| bad("`name` is empty"))?;
    let (subject, body) = match (p::str(v, "subject"), p::str(v, "body"), s.compose.as_ref()) {
        (subj, Some(b), _) => (subj.unwrap_or("").to_string(), b.to_string()),
        (subj, None, Some(c)) => (subj.map_or_else(|| c.subject.clone(), str::to_string), c.body.plain()),
        (_, None, None) => return Err(bad("`body` is required when no message is being written")),
    };
    let body: String = body.chars().take(MAX_TEXT).collect();
    let subject: String = subject.replace(['\r', '\n'], " ").chars().take(1_000).collect();
    let list = &mut s.mailbox.vip.templates;
    if let Some(t) = list.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&name)) {
        t.subject = subject;
        t.body = body;
        return Ok(json!({"id": t.id, "replaced": true}));
    }
    if list.len() >= MAX_TEMPLATES {
        return Err(fail("there are too many templates"));
    }
    let id = s.mailbox.alloc_id();
    s.mailbox.vip.templates.push(Template { id, name, subject, body });
    Ok(json!({"id": id, "replaced": false}))
}

fn find_template<'a>(s: &'a Session, v: &Value) -> Result<&'a Template, CmdError> {
    let name = p::req_str(v, "name")?.trim();
    s.mailbox.vip.templates.iter().find(|t| t.name.eq_ignore_ascii_case(name)).ok_or_else(|| failed!("no template named \"{name}\"", name))
}

fn template_remove(s: &mut Session, v: &Value) -> CmdResult {
    let id = find_template(s, v)?.id;
    s.mailbox.vip.templates.retain(|t| t.id != id);
    Ok(json!({"deleted": id}))
}

fn template_list(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"templates": s.mailbox.vip.templates}))
}

fn insert_template(s: &mut Session, v: &Value) -> CmdResult {
    let t = find_template(s, v)?.clone();
    let c = s.compose.as_mut().ok_or_else(|| fail("no message is being written"))?;
    if c.subject.trim().is_empty() {
        c.subject = t.subject;
    }
    c.body.type_text(&t.body).map_err(|e| fail(e.to_string()))?;
    c.note_body_edit();
    c.dirty = true;
    Ok(json!({"inserted": t.id}))
}

// ---- automatic replies ----

fn auto_reply(s: &mut Session, v: &Value) -> CmdResult {
    let now = s.now();
    let offset = s.offset_at(now);
    let time = |k: &str| -> Result<Option<Option<Timestamp>>, CmdError> {
        match v.get(k) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(t)) if t.trim().is_empty() => Ok(Some(None)),
            Some(Value::String(t)) => {
                mailcraft_time::iso_to_timestamp(t, offset).map(|t| Some(Some(t))).ok_or_else(|| bad(format!("`{k}` looks like 2026-10-20T08:00")))
            }
            Some(_) => Err(bad(format!("`{k}` looks like 2026-10-20T08:00"))),
        }
    };
    let (start, end) = (time("start")?, time("end")?);
    let enabled = match v.get("enabled") {
        None => None,
        Some(Value::Bool(on)) => Some(*on),
        Some(_) => return Err(bad("`enabled` is true or false")),
    };
    // Changed whole or not at all.
    let mut r = s.mailbox.vip.auto_reply.clone();
    if let Some(m) = p::str(v, "message") {
        r.message = m.chars().take(MAX_TEXT).collect();
    }
    if let Some(subj) = p::str(v, "subject") {
        r.subject = subj.replace(['\r', '\n'], " ").chars().take(1_000).collect();
    }
    if let Some(t) = start {
        r.start = t;
    }
    if let Some(t) = end {
        r.end = t;
    }
    if let Some(on) = enabled {
        if on && r.message.trim().is_empty() {
            return Err(bad("write the `message` to send first"));
        }
        if on && !r.enabled {
            r.since = now;
            r.replied.clear();
        }
        r.enabled = on;
    }
    s.mailbox.vip.auto_reply = r.clone();
    Ok(json!({
        "enabled": r.enabled,
        "subject": r.subject,
        "message": r.message,
        "start": r.start.map(|t| s.local(t).iso()),
        "end": r.end.map(|t| s.local(t).iso()),
        "replied": r.replied.len(),
    }))
}

/// The automatic reply to `m`, which just arrived, into its account's Outbox (sent at the next
/// Send/Receive), when it gets one: an IMAP account's, by [`mailcraft_model::vip::AutoReply::answers`].
fn auto_reply_to(mb: &mut Mailbox, m: &Message) {
    let Some(account) = mb.account(m.account).cloned() else { return };
    if account.kind != AccountKind::Imap || account.is_shared() || !mb.vip.auto_reply.answers(m, &account.email) {
        return;
    }
    let Some(outbox) = mb.folder_of_kind(account.id, FolderKind::Outbox) else { return };
    let r = &mb.vip.auto_reply;
    let subject = if r.subject.trim().is_empty() { format!("Re: {}", normalize_subject(&m.subject)) } else { r.subject.clone() };
    let now = m.received;
    let domain = account.email.rsplit_once('@').map_or("", |(_, d)| d);
    let message_id = mailcraft_mime::new_message_id(domain, now, m.id.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ now.unsigned_abs());
    let mut references = m.references.clone();
    if !m.message_id.is_empty() {
        references.push(m.message_id.clone());
    }
    let reply = Message {
        account: account.id,
        folder: outbox,
        message_id,
        in_reply_to: m.message_id.clone(),
        references,
        from: account.address(),
        to: vec![m.reply_to.first().cloned().unwrap_or_else(|| m.from.clone())],
        subject: subject.replace(['\r', '\n'], " "),
        date: now,
        received: now,
        body: mailcraft_model::Body { text: r.message.clone(), html: None },
        read: true,
        // RFC 3834: an automatic answer says so, and is never answered automatically in turn.
        headers: vec![("Auto-Submitted".into(), "auto-replied".into())],
        ..Default::default()
    };
    if mb.add_message(reply).is_ok() {
        let replied = &mut mb.vip.auto_reply.replied;
        if replied.len() >= MAX_REPLIED {
            replied.remove(0);
        }
        replied.push(m.from.email.trim().to_lowercase());
    }
}

// ---- mail arriving ----

/// What happens to a message that just came into an Inbox, before the rules: mail from a VIP
/// sender is marked VIP; `new` mail (news, not mail found again) gets the automatic reply.
pub fn arrived(mb: &mut Mailbox, id: Id, new: bool) {
    let Some(from) = mb.message(id).map(|m| m.from.email.clone()) else { return };
    if mb.vip.is_vip(&from)
        && let Ok(x) = mb.message_mut(id)
        && !x.has_category(VIP_CATEGORY)
    {
        x.categories.push(VIP_CATEGORY.into());
        x.importance = Importance::High;
    }
    if new && let Some(m) = mb.message(id).cloned() {
        auto_reply_to(mb, &m);
    }
}
