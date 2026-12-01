// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What MailCraft VIP (Artisan Digital's fork) adds: VIP senders. The data is
//! [`mailcraft_model::vip`].

use mailcraft_model::vip::{MAX_VIPS, VIP_CATEGORY};
use mailcraft_model::{Address, Id, Importance, Mailbox, Rgb};
use serde_json::{Value, json};

use super::{bad, fail};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("vip.add", "Add VIP", "Home › Tags", add)
            .params(r#"{"email"?: string, "id"?: number} (default: the sender of the selected message) — mail from them is marked VIP (the category VIP and high importance), now and as it arrives; find it with `category:VIP`"#),
        CommandSpec::new("vip.remove", "Remove VIP", "Home › Tags", remove).params(r#"{"email"?: string, "id"?: number} (default: the sender of the selected message) — no longer VIP: their mail loses the category and its high importance"#),
        CommandSpec::new("vip.list", "VIP Senders", "Home › Tags", list).pure().params(r#"{} — the VIP senders' addresses: {"senders": [string]}"#),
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
