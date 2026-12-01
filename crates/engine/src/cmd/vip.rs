// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What MailCraft VIP (Artisan Digital's fork) adds: VIP senders and message templates. The data is
//! [`mailcraft_model::vip`].

use mailcraft_model::vip::{MAX_TEMPLATES, MAX_TEXT, MAX_VIPS, Template, VIP_CATEGORY};
use mailcraft_model::{Address, Id, Importance, Mailbox, Rgb, clean_name};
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

// ---- mail arriving ----

/// What happens to a message that just came into an Inbox, before the rules: mail from a VIP
/// sender is marked VIP.
pub fn arrived(mb: &mut Mailbox, id: Id) {
    let Some(from) = mb.message(id).map(|m| m.from.email.clone()) else { return };
    if mb.vip.is_vip(&from)
        && let Ok(x) = mb.message_mut(id)
        && !x.has_category(VIP_CATEGORY)
    {
        x.categories.push(VIP_CATEGORY.into());
        x.importance = Importance::High;
    }
}
