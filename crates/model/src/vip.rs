// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What MailCraft VIP (Artisan Digital's fork) adds to the mailbox: senders who matter (VIP),
//! message templates, and automatic replies sent from this computer for an account whose server
//! can't send them. The data lives here; the commands are `vip.*`, `template.*`,
//! `insert.quickParts` and `vip.automaticReplies` in the engine.
//!
//! Written as `vip` in the mailbox file, as the VIP builds before 0.16 wrote it, so a mailbox
//! of theirs opens with its VIP senders, templates and automatic reply.

use mailcraft_time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Id, Message};

/// Most VIP senders, templates and remembered auto-replied senders kept.
pub const MAX_VIPS: usize = 1_000;
pub const MAX_TEMPLATES: usize = 200;
pub const MAX_REPLIED: usize = 5_000;
/// Longest template or automatic reply text kept.
pub const MAX_TEXT: usize = 50_000;

/// The category VIP mail is shown with.
pub const VIP_CATEGORY: &str = "VIP";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Vip {
    /// VIP senders' addresses, lower case.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::sync::lenient_list")]
    pub senders: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::sync::lenient_list")]
    pub templates: Vec<Template>,
    #[serde(skip_serializing_if = "AutoReply::is_off", deserialize_with = "crate::sync::lenient_or_default")]
    pub auto_reply: AutoReply,
}

impl Vip {
    pub fn is_empty(&self) -> bool {
        self.senders.is_empty() && self.templates.is_empty() && self.auto_reply.is_off()
    }

    /// Whether mail from `email` is VIP.
    pub fn is_vip(&self, email: &str) -> bool {
        let e = email.trim().to_lowercase();
        !e.is_empty() && self.senders.contains(&e)
    }

    /// Kept within its caps, whatever a file said: as many senders, templates and remembered
    /// senders as are kept, each text cut where a character ends.
    pub fn tidy(&mut self) {
        self.senders.truncate(MAX_VIPS);
        self.templates.truncate(MAX_TEMPLATES);
        for t in &mut self.templates {
            t.body = cut(&t.body, MAX_TEXT);
            t.subject = cut(&t.subject.replace(['\r', '\n'], " "), 1_000);
        }
        self.auto_reply.message = cut(&self.auto_reply.message, MAX_TEXT);
        self.auto_reply.subject = cut(&self.auto_reply.subject.replace(['\r', '\n'], " "), 1_000);
        let extra = self.auto_reply.replied.len().saturating_sub(MAX_REPLIED);
        self.auto_reply.replied.drain(..extra);
    }
}

/// [`Vip`] as a mailbox file holds it, within its caps ([`Vip::tidy`]); nothing when what the
/// file holds isn't one.
pub(crate) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vip, D::Error> {
    let mut vip: Vip = crate::sync::lenient_or_default(d)?;
    vip.tidy();
    Ok(vip)
}

/// At most `max` characters of `text`.
fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// A saved text to start a message with (`template.save`): a name, a subject and its words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Template {
    pub id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subject: String,
    pub body: String,
}

/// The out-of-office reply this computer sends for the owner, once to each sender while it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoReply {
    pub enabled: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subject: String,
    pub message: String,
    /// Only between these times, when given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Timestamp>,
    /// When it was turned on: mail that came before is never answered.
    pub since: Timestamp,
    /// Who was answered since it was turned on, lower case.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replied: Vec<String>,
}

impl AutoReply {
    pub fn is_off(&self) -> bool {
        !self.enabled && self.message.is_empty()
    }

    /// Whether `m`, which just arrived for `me`, gets the reply (RFC 3834's rules: never to
    /// automatic mail, lists, bulk mail or anyone answered already).
    pub fn answers(&self, m: &Message, me: &str) -> bool {
        let at = m.received;
        let from = m.from.email.trim().to_lowercase();
        let local = from.split('@').next().unwrap_or("");
        let header = |name: &str| m.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_lowercase());
        self.enabled
            && !self.message.trim().is_empty()
            && at >= self.since
            && self.start.is_none_or(|s| at >= s)
            && self.end.is_none_or(|e| at < e)
            // Old mail that a first download brings is not news.
            && m.date.saturating_add(3 * 86_400) >= at
            && m.from.is_valid()
            && from != me.trim().to_lowercase()
            && !self.replied.contains(&from)
            && !["noreply", "no-reply", "donotreply", "do-not-reply", "mailer-daemon", "postmaster", "bounce", "notifications"]
                .iter()
                .any(|n| local.contains(n))
            && !m.is_automatic_reply()
            && header("auto-submitted").is_none_or(|v| v == "no")
            && header("precedence").is_none_or(|v| !matches!(v.as_str(), "bulk" | "list" | "junk"))
            && header("list-id").is_none()
            && header("list-unsubscribe").is_none()
    }
}
