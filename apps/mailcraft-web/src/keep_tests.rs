// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::keep::*;

/// The browser's storage for one origin, shared by every tab; `full` refuses that many writes.
#[derive(Default)]
struct Fake {
    items: RefCell<HashMap<String, String>>,
    full: Cell<usize>,
    writes: Cell<usize>,
}

impl Store for Fake {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.items.borrow().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        if self.full.get() > 0 {
            self.full.set(self.full.get() - 1);
            return Err("full".into());
        }
        self.writes.set(self.writes.get() + 1);
        self.items.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
}

impl Fake {
    fn with(text: &str) -> Fake {
        let fake = Fake::default();
        fake.put(text);
        fake
    }
    /// What a page that knows nothing of the keeper (an older version still open) writes.
    fn put(&self, text: &str) {
        self.items.borrow_mut().insert(MAILBOX_KEY.into(), text.into());
    }
    fn mailbox(&self) -> Option<String> {
        self.items.borrow().get(MAILBOX_KEY).cloned()
    }
}

/// A storage that can't be read (a browser without one for the page, or one that refuses).
struct Locked;

impl Store for Locked {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err("denied".into())
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_save_is_kept_and_opens_again() {
    let store = Fake::default();
    let (mut tab, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(None));
    tab.save(&store, "one", false).unwrap();
    tab.save(&store, "two", false).unwrap();
    let (mut again, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(Some("two".into())));
    again.save(&store, "three", false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("three"));
    assert_eq!(again.state(), State::Kept);
}

#[test]
fn an_unreadable_mailbox_is_never_written_until_the_owner_replaces_it() {
    let store = Fake::with("{not a mailbox");
    let (mut tab, text) = Keeper::open(&store, false);
    tab.unreadable(text.unwrap().unwrap());
    assert_eq!(tab.state(), State::Held);
    for _ in 0..3 {
        assert_eq!(tab.save(&store, "sample", false), Err(Unkept::Held));
    }
    assert_eq!(store.writes.get(), 0);
    assert_eq!(tab.original(), Some("{not a mailbox"), "downloadable as it was");
    tab.save(&store, "fresh", true).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("fresh"));
    tab.save(&store, "fresh 2", false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("fresh 2"));
    assert_eq!(tab.state(), State::Kept);
}

#[test]
fn a_storage_that_cant_be_read_is_never_written() {
    let (mut tab, text) = Keeper::open(&Locked, false);
    assert_eq!(text, Err("denied".into()));
    assert_eq!(tab.save(&Locked, "x", false), Err(Unkept::Held));
    assert_eq!((tab.state(), tab.original()), (State::Held, None));
}

#[test]
fn a_full_storage_changes_nothing_and_the_next_save_tries_again() {
    let store = Fake::with("old");
    let (mut tab, _) = Keeper::open(&store, false);
    store.full.set(1);
    assert_eq!(tab.save(&store, "new", false), Err(Unkept::Failed("full".into())));
    assert_eq!(store.mailbox().as_deref(), Some("old"));
    assert_eq!(tab.state(), State::Kept);
    tab.save(&store, "new", false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("new"));
}

#[test]
fn a_stale_tab_never_writes_over_another_tabs_save() {
    let store = Fake::with("start");
    let (mut a, _) = Keeper::open(&store, false);
    let (mut b, _) = Keeper::open(&store, false);
    a.save(&store, "a's change", false).unwrap();
    assert_eq!(b.save(&store, "b's stale copy", false), Err(Unkept::Overtaken));
    assert_eq!(store.mailbox().as_deref(), Some("a's change"));
    assert_eq!(b.state(), State::Behind);
    // And from then on, until the owner chooses.
    a.save(&store, "a's second", false).unwrap();
    assert_eq!(b.save(&store, "b again", false), Err(Unkept::Overtaken));
    assert_eq!(store.mailbox().as_deref(), Some("a's second"));
    // The owner's choice in b: b's copy replaces it, and now a is the one behind.
    b.save(&store, "b wins", true).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("b wins"));
    assert_eq!(a.save(&store, "a stale", false), Err(Unkept::Overtaken));
}

#[test]
fn a_tab_opened_between_two_saves_of_another_keeps_both_tabs_changes() {
    let store = Fake::with("start");
    let (mut a, _) = Keeper::open(&store, false);
    a.save(&store, "a 1", false).unwrap();
    // c opens while a goes on saving: it reads a's first save, whole.
    let (mut c, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(Some("a 1".into())));
    a.save(&store, "a 2", false).unwrap();
    assert_eq!(c.save(&store, "c from a 1", false), Err(Unkept::Overtaken), "a's second save stays");
    assert_eq!(store.mailbox().as_deref(), Some("a 2"));
}

#[test]
fn a_save_by_an_older_version_of_the_page_is_never_written_over() {
    let store = Fake::with("start");
    let (mut tab, _) = Keeper::open(&store, false);
    tab.save(&store, "mine", false).unwrap();
    store.put("written by a tab with the old page");
    assert_eq!(tab.save(&store, "mine 2", false), Err(Unkept::Overtaken));
    assert_eq!(store.mailbox().as_deref(), Some("written by a tab with the old page"));
}

#[test]
fn a_mailbox_stored_by_an_older_version_opens_and_saves() {
    let store = Fake::with("legacy");
    let (mut tab, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(Some("legacy".into())));
    tab.save(&store, "saved", false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("saved"));
    assert_eq!(store.items.borrow().len(), 1, "nothing stored beside it");
}

#[test]
fn a_sample_or_empty_look_around_never_writes() {
    let store = Fake::with("kept");
    let (mut tab, text) = Keeper::open(&store, true);
    assert_eq!(text, Ok(None), "nothing stored is read");
    assert_eq!(tab.save(&store, "sample", false), Ok(()));
    assert_eq!(tab.save(&store, "sample", true), Err(Unkept::LookAround));
    assert_eq!(store.writes.get(), 0);
    assert_eq!(store.mailbox().as_deref(), Some("kept"));
}

#[test]
fn nothing_is_written_before_the_mailbox_is_read() {
    let store = Fake::default();
    assert_eq!(Keeper::held().save(&store, "x", false), Err(Unkept::Held));
    assert_eq!(store.writes.get(), 0);
}
