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
//! - **I2** A save never replaces a mailbox anything else stored since this page read or wrote
//!   it: another tab, or one still running an older version of the page (which knows nothing of
//!   this). What is stored is compared with what this page last saw there first; when it differs
//!   nothing is written, then or later, until the owner reloads the page or chooses to replace it.
//! - **I3** A mailbox stored by an older version opens and saves as it always did (nothing new is
//!   stored beside it); a look around (`?sample`, `?empty`) never writes; a storage that refuses
//!   (full) is said as before, leaves everything as it was, and the next save tries again.
//! - **I4** Nothing here panics.
//!
//! The mailbox is one key, written in one go, so a page that opens while another saves reads the
//! old text or the new one, whole, and compares against that.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

/// Where the mailbox lives in the browser's storage.
pub const MAILBOX_KEY: &str = "mailcraft.mailbox.v1";

/// The browser's storage, as the keeper uses it. An error is what to tell the owner.
pub trait Store {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
}

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    /// `?sample`, `?empty`: never writes.
    LookAround,
    /// What is stored couldn't be read (I1).
    Held,
    /// Saves go to storage while what is there is still what this page last saw: its
    /// fingerprint, `None` for nothing stored.
    Kept(Option<u64>),
    /// Something else saved since (I2).
    Overtaken,
}

/// Where the page stands with the stored mailbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Saves go there (or, for a look around, nowhere, without a word).
    Kept,
    /// What is stored couldn't be read (I1).
    Held,
    /// Something else saved there since this page read it (I2).
    Behind,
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

// lean: a 64-bit fingerprint of what is stored stands for the text (a different text with the same
// one is one in 2^64); keep the text itself if that is ever not enough.
fn fingerprint(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Keeper {
    /// Before anything is read nothing is written.
    pub fn held() -> Keeper {
        Keeper { mode: Mode::Held, original: None }
    }

    /// Read what is stored: the keeper, and the mailbox's text (`None`: nothing stored), or why the
    /// storage couldn't be read (the keeper then holds it).
    pub fn open(store: &impl Store, look_around: bool) -> (Keeper, Result<Option<String>, String>) {
        if look_around {
            return (Keeper { mode: Mode::LookAround, original: None }, Ok(None));
        }
        match store.get(MAILBOX_KEY) {
            Ok(text) => (Keeper { mode: Mode::Kept(text.as_deref().map(fingerprint)), original: None }, Ok(text)),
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

    pub fn state(&self) -> State {
        match self.mode {
            Mode::LookAround | Mode::Kept(_) => State::Kept,
            Mode::Held => State::Held,
            Mode::Overtaken => State::Behind,
        }
    }

    /// Write `text` when this page may (I1–I3); `replace`: the owner's choice to write it whatever
    /// is stored.
    // lean: get-compare-set in one synchronous turn is as tight as localStorage goes; two tabs
    // saving in the same instant could both pass the check (the other tab then finds out at its
    // next save). Web Locks (navigator.locks) if that matters. Reading the stored text back costs
    // as much as writing it, once a save, at most every few seconds.
    pub fn save(&mut self, store: &impl Store, text: &str, replace: bool) -> Result<(), Unkept> {
        match (&self.mode, replace) {
            (Mode::LookAround, false) => return Ok(()),
            (Mode::LookAround, true) => return Err(Unkept::LookAround),
            (Mode::Held, false) => return Err(Unkept::Held),
            (Mode::Overtaken, false) => return Err(Unkept::Overtaken),
            (Mode::Kept(seen), false) => {
                let stored = store.get(MAILBOX_KEY).map_err(Unkept::Failed)?;
                if stored.as_deref().map(fingerprint) != *seen {
                    self.mode = Mode::Overtaken;
                    return Err(Unkept::Overtaken);
                }
            }
            (_, true) => {}
        }
        store.set(MAILBOX_KEY, text).map_err(Unkept::Failed)?;
        self.mode = Mode::Kept(Some(fingerprint(text)));
        Ok(())
    }
}
