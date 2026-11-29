// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The mailbox kept in the browser's storage, and whether a save may write it. Kept apart from
//! `web.rs` so that it is tested on the host.
//!
//! What holds, whatever happens:
//! - **I1** Once the stored mailbox couldn't be read (or the storage couldn't), nothing writes it
//!   in this page until the owner chooses to replace it (`ui.replaceStoredMailbox`). Its text as
//!   it was can be downloaded (`ui.downloadStoredMailbox`), and the work of the session saved as a
//!   file (File › Open & Export).
//! - **I2** A save never replaces a mailbox another tab stored since this page read it: a token
//!   beside it ([`TOKEN_KEY`]), new at each save, is compared first. When it differs nothing is
//!   written, then or later, until the owner reloads the page or chooses to replace it.
//! - **I3** A mailbox stored before there were tokens opens and saves as it always did; a look
//!   around (`?sample`, `?empty`) never writes; a storage that refuses (full) is said as before,
//!   leaves everything as it was, and the next save tries again.
//! - **I4** Nothing here panics.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

/// Where the mailbox lives in the browser's storage, and the token of the save that wrote it.
pub const MAILBOX_KEY: &str = "mailcraft.mailbox.v1";
pub const TOKEN_KEY: &str = "mailcraft.mailbox.v1.token";

/// The browser's storage, as the keeper uses it. An error is what to tell the owner.
pub trait Store {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn remove(&self, key: &str);
}

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    /// `?sample`, `?empty`: never writes.
    LookAround,
    /// What is stored couldn't be read (I1).
    Held,
    /// Saves go to storage while its token is this one (`None`: nothing stored yet, or stored
    /// before there were tokens).
    Kept(Option<String>),
    /// Another tab saved since (I2).
    Overtaken,
}

/// Why a save wrote nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum Unkept {
    LookAround,
    Held,
    Overtaken,
    /// The storage refused, in its words.
    Failed(String),
}

#[derive(Debug)]
pub struct Keeper {
    mode: Mode,
    /// The stored text that couldn't be read, as it was.
    original: Option<String>,
}

impl Keeper {
    /// Before anything is read nothing is written.
    pub fn held() -> Keeper {
        Keeper { mode: Mode::Held, original: None }
    }

    /// Read what is stored: the keeper, and the mailbox's text (`None`: nothing stored), or why the
    /// storage couldn't be read (the keeper then holds it). The token is read first: a save writes
    /// it first, so the text read after it is never older than it says.
    pub fn open(store: &impl Store, look_around: bool) -> (Keeper, Result<Option<String>, String>) {
        if look_around {
            return (Keeper { mode: Mode::LookAround, original: None }, Ok(None));
        }
        let read = store.get(TOKEN_KEY).and_then(|token| Ok((token, store.get(MAILBOX_KEY)?)));
        match read {
            Ok((token, text)) => (Keeper { mode: Mode::Kept(token), original: None }, Ok(text)),
            Err(why) => (Keeper::held(), Err(why)),
        }
    }

    /// The stored `text` couldn't be read as a mailbox: it is left as it is (I1).
    pub fn unreadable(&mut self, text: String) {
        self.mode = Mode::Held;
        self.original = Some(text);
    }

    /// The stored text that couldn't be read, as it was.
    pub fn original(&self) -> Option<&str> {
        self.original.as_deref()
    }

    /// Write `text`, under the new token `fresh`, when this page may (I1–I3); `replace`: the
    /// owner's choice to write it whatever is stored.
    // lean: get-compare-set in one synchronous turn is as tight as localStorage goes; two tabs
    // saving in the same instant could both pass the check (the later one's token then stays,
    // and the other tab finds out at its next save). Web Locks (navigator.locks) if that matters.
    pub fn save(&mut self, store: &impl Store, text: &str, fresh: String, replace: bool) -> Result<(), Unkept> {
        let before = match (&self.mode, replace) {
            (Mode::LookAround, false) => return Ok(()),
            (Mode::LookAround, true) => return Err(Unkept::LookAround),
            (Mode::Held, false) => return Err(Unkept::Held),
            (Mode::Overtaken, false) => return Err(Unkept::Overtaken),
            (Mode::Kept(ours), false) => {
                let stored = store.get(TOKEN_KEY).map_err(Unkept::Failed)?;
                if stored != *ours {
                    self.mode = Mode::Overtaken;
                    return Err(Unkept::Overtaken);
                }
                stored
            }
            (_, true) => store.get(TOKEN_KEY).ok().flatten(),
        };
        store.set(TOKEN_KEY, &fresh).map_err(Unkept::Failed)?;
        if let Err(why) = store.set(MAILBOX_KEY, text) {
            // Nothing changed after all: the token goes back, and the next save tries again.
            match &before {
                Some(token) => {
                    let _ = store.set(TOKEN_KEY, token);
                }
                None => store.remove(TOKEN_KEY),
            }
            return Err(Unkept::Failed(why));
        }
        self.mode = Mode::Kept(Some(fresh));
        Ok(())
    }
}
