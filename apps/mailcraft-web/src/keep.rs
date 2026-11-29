// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The mailbox kept in the browser's storage, and whether a save may write it. Kept apart from
//! `web.rs` so that it is tested on the host.
//!
//! What holds, whatever happens:
//! - **I1** Nothing is written until the stored text has been read and taken as a mailbox
//!   ([`Keeper::readable`]). Once it couldn't be (or the storage couldn't be read), nothing writes
//!   it in this page until the owner chooses to replace it (`ui.replaceStoredMailbox`), and a
//!   storage that couldn't be read isn't replaced at all (nothing is known of what it holds). What
//!   is stored can be downloaded first (`ui.downloadStoredMailbox`), and a replace that follows a
//!   download writes only over what was downloaded.
//! - **I2** A save never replaces a mailbox anything else stored since this page read or wrote
//!   it: another tab, or one still running an older version of the page. One tab at a time keeps
//!   the mailbox (the browser's Web Locks, where it has them: `web.rs`); a tab that doesn't, or
//!   that hears of another's save, is behind ([`Keeper::behind`]); and what is stored is compared
//!   with what this page last saw there before each write. A tab that is behind writes nothing,
//!   then or later, until the owner reloads the page or chooses to replace it; and a tab replaces
//!   it only while no other tab keeps it ([`Keeper::elsewhere`], [`Keeper::granted`]), so a
//!   replace never races another tab's saves.
//! - **I3** A mailbox stored by an older version opens and saves as it always did (nothing new is
//!   stored beside it); a look around (`?sample`, `?empty`) never writes; a storage that refuses a
//!   write (full) is said as before, leaves everything as it was, and the next save tries again.
//! - **I4** Nothing here panics.
//!
//! The mailbox is one key, written in one go, so a page that opens while another saves reads the
//! old text or the new one, whole.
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
    /// Read (its fingerprint, `None` for nothing stored), not yet taken as a mailbox.
    Read(Option<u64>),
    /// What is stored couldn't be read (I1).
    Held,
    /// Saves go to storage while what is there is still what this page last saw.
    Kept(Option<u64>),
    /// Another tab saved since (I2).
    Behind,
}

/// Where the page stands with the stored mailbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing is ever written: a look around.
    LookAround,
    /// Saves go there.
    Kept,
    /// What is stored couldn't be taken as a mailbox, or isn't yet (I1).
    Held,
    /// The storage couldn't be read: nothing is known of what it holds (I1).
    Unreadable,
    /// Another tab saved there since this page read it (I2).
    Behind,
    /// Another tab keeps it (I2): nothing is written or replaced from here while it does.
    Elsewhere,
}

/// Why a save wrote nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum Unkept {
    LookAround,
    Held,
    Behind,
    /// A replace of a storage that couldn't be read.
    Unreadable,
    /// A replace while another tab keeps the mailbox.
    Elsewhere,
    /// A replace while the page keeps the mailbox as usual: there is nothing to replace.
    NothingToReplace,
    /// What is stored isn't what was downloaded before the replace.
    Changed,
    /// The storage refused, in its words.
    Failed(String),
}

#[derive(Debug)]
pub struct Keeper {
    mode: Mode,
    /// The stored text that couldn't be read was seen (the storage itself could be read).
    seen: bool,
    /// No other tab keeps the mailbox: this one holds the lock, or the browser has none.
    lease: bool,
}

/// What stands for a stored text when comparing.
// lean: a 64-bit fingerprint (a different text with the same one is one in 2^64); compare the
// texts themselves if that is ever not enough.
pub fn fingerprint(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Keeper {
    /// Before anything is read nothing is written.
    pub fn held() -> Keeper {
        Keeper { mode: Mode::Held, seen: false, lease: true }
    }

    /// Read what is stored: the keeper, still holding it until [`Keeper::readable`], and the
    /// mailbox's text (`None`: nothing stored), or why the storage couldn't be read.
    pub fn open(store: &impl Store, look_around: bool) -> (Keeper, Result<Option<String>, String>) {
        if look_around {
            return (Keeper { mode: Mode::LookAround, seen: false, lease: true }, Ok(None));
        }
        match store.get(MAILBOX_KEY) {
            Ok(text) => (Keeper { mode: Mode::Read(text.as_deref().map(fingerprint)), seen: false, lease: true }, Ok(text)),
            Err(why) => (Keeper::held(), Err(why)),
        }
    }

    /// What was read is a mailbox (or nothing was stored): saves may go there from now on.
    pub fn readable(&mut self) {
        if let Mode::Read(seen) = self.mode {
            self.mode = Mode::Kept(seen);
        }
    }

    /// What was read couldn't be taken as a mailbox: it is left as it is (I1).
    pub fn unreadable(&mut self) {
        self.mode = Mode::Held;
        self.seen = true;
    }

    /// Another tab keeps the mailbox, or saved it: this page writes nothing more (I2).
    pub fn behind(&mut self) {
        if matches!(self.mode, Mode::Kept(_) | Mode::Read(_)) {
            self.mode = Mode::Behind;
        }
    }

    /// Another tab keeps the mailbox (holds the lock): this one writes nothing, and replaces
    /// nothing until it is told the lock is its own ([`Keeper::granted`]).
    pub fn elsewhere(&mut self) {
        self.lease = false;
        self.behind();
    }

    /// The other tab let go of the mailbox, and this one holds the lock now: it may replace what
    /// is stored (a reload opens it here, as it is).
    pub fn granted(&mut self) {
        self.lease = true;
    }

    pub fn state(&self) -> State {
        match self.mode {
            Mode::LookAround => State::LookAround,
            Mode::Kept(_) => State::Kept,
            Mode::Held if !self.seen => State::Unreadable,
            Mode::Read(_) | Mode::Held | Mode::Behind if !self.lease => State::Elsewhere,
            Mode::Read(_) | Mode::Held => State::Held,
            Mode::Behind => State::Behind,
        }
    }

    /// Write `text` when this page may (I1–I3).
    // lean: the compare and the write are one synchronous turn, and one tab keeps the mailbox
    // (Web Locks); in a browser without them two tabs saving in the same instant could both pass
    // the compare (the other finds out at its next save, or from the storage event). Reading the
    // stored text back costs as much as writing it, once a save, at most every few seconds.
    pub fn save(&mut self, store: &impl Store, text: &str) -> Result<(), Unkept> {
        let seen = match &self.mode {
            Mode::LookAround => return Err(Unkept::LookAround),
            Mode::Read(_) | Mode::Held => return Err(Unkept::Held),
            Mode::Behind => return Err(Unkept::Behind),
            Mode::Kept(seen) => *seen,
        };
        let stored = match store.get(MAILBOX_KEY) {
            Ok(stored) => stored,
            Err(why) => {
                // What is there now isn't known: held, as at a start that couldn't read it.
                self.mode = Mode::Held;
                self.seen = false;
                return Err(Unkept::Failed(why));
            }
        };
        if stored.as_deref().map(fingerprint) != seen {
            self.mode = Mode::Behind;
            return Err(Unkept::Behind);
        }
        store.set(MAILBOX_KEY, text).map_err(Unkept::Failed)?;
        self.mode = Mode::Kept(Some(fingerprint(text)));
        Ok(())
    }

    /// The owner's choice to write `text` over what is stored, while the page is held or behind;
    /// `expected`: the fingerprint of what was downloaded first, which must still be what is
    /// stored (`None`: no copy was asked for).
    pub fn replace(&mut self, store: &impl Store, text: &str, expected: Option<u64>) -> Result<(), Unkept> {
        match self.mode {
            Mode::LookAround => return Err(Unkept::LookAround),
            Mode::Kept(_) | Mode::Read(_) => return Err(Unkept::NothingToReplace),
            Mode::Held if !self.seen => return Err(Unkept::Unreadable),
            Mode::Held | Mode::Behind => {}
        }
        if !self.lease {
            return Err(Unkept::Elsewhere);
        }
        if let Some(expected) = expected {
            let stored = store.get(MAILBOX_KEY).map_err(Unkept::Failed)?;
            if stored.as_deref().map(fingerprint) != Some(expected) {
                return Err(Unkept::Changed);
            }
        }
        store.set(MAILBOX_KEY, text).map_err(Unkept::Failed)?;
        self.mode = Mode::Kept(Some(fingerprint(text)));
        self.seen = false;
        Ok(())
    }
}
