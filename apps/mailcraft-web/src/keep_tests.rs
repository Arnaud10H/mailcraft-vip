// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::keep::*;

/// The browser's storage for one origin, shared by every tab; `full` refuses the next writes.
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
    fn remove(&self, key: &str) {
        self.items.borrow_mut().remove(key);
    }
}

impl Fake {
    fn with(text: &str) -> Fake {
        let fake = Fake::default();
        fake.items.borrow_mut().insert(MAILBOX_KEY.into(), text.into());
        fake
    }
    fn mailbox(&self) -> Option<String> {
        self.items.borrow().get(MAILBOX_KEY).cloned()
    }
}

/// A storage whose every read fails.
struct Locked;

impl Store for Locked {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Err("denied".into())
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn remove(&self, _: &str) {}
}

#[test]
fn a_save_is_kept_and_opens_again() {
    let store = Fake::default();
    let (mut tab, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(None));
    tab.save(&store, "one", "t1".into(), false).unwrap();
    tab.save(&store, "two", "t2".into(), false).unwrap();
    let (mut again, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(Some("two".into())));
    again.save(&store, "three", "t3".into(), false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("three"));
}

#[test]
fn an_unreadable_mailbox_is_never_written_until_the_owner_replaces_it() {
    let store = Fake::with("{not a mailbox");
    let (mut tab, text) = Keeper::open(&store, false);
    tab.unreadable(text.unwrap().unwrap());
    for _ in 0..3 {
        assert_eq!(tab.save(&store, "sample", "t".into(), false), Err(Unkept::Held));
    }
    assert_eq!(store.writes.get(), 0);
    assert_eq!(tab.original(), Some("{not a mailbox"), "downloadable as it was");
    tab.save(&store, "fresh", "t1".into(), true).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("fresh"));
    tab.save(&store, "fresh 2", "t2".into(), false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("fresh 2"));
}

#[test]
fn a_storage_that_cant_be_read_is_never_written() {
    let (mut tab, text) = Keeper::open(&Locked, false);
    assert_eq!(text, Err("denied".into()));
    assert_eq!(tab.save(&Locked, "x", "t".into(), false), Err(Unkept::Held));
    assert_eq!(tab.original(), None);
}

#[test]
fn a_full_storage_changes_nothing_and_the_next_save_tries_again() {
    let store = Fake::with("old");
    store.items.borrow_mut().insert(TOKEN_KEY.into(), "t0".into());
    let (mut tab, _) = Keeper::open(&store, false);
    // The token goes in, the mailbox doesn't (the second write): the token is put back.
    struct Second<'a>(&'a Fake, Cell<u8>);
    impl Store for Second<'_> {
        fn get(&self, key: &str) -> Result<Option<String>, String> {
            self.0.get(key)
        }
        fn set(&self, key: &str, value: &str) -> Result<(), String> {
            self.1.set(self.1.get() + 1);
            if self.1.get() == 2 { Err("full".into()) } else { self.0.set(key, value) }
        }
        fn remove(&self, key: &str) {
            self.0.remove(key)
        }
    }
    let refusing = Second(&store, Cell::new(0));
    assert_eq!(tab.save(&refusing, "new", "t1".into(), false), Err(Unkept::Failed("full".into())));
    assert_eq!(store.mailbox().as_deref(), Some("old"));
    assert_eq!(store.get(TOKEN_KEY).unwrap().as_deref(), Some("t0"), "the token is put back");
    // A token that can't go in writes nothing either.
    store.full.set(1);
    assert_eq!(tab.save(&store, "new", "t1".into(), false), Err(Unkept::Failed("full".into())));
    assert_eq!(store.mailbox().as_deref(), Some("old"));
    tab.save(&store, "new", "t2".into(), false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("new"));
}

#[test]
fn a_stale_tab_never_writes_over_another_tabs_save() {
    let store = Fake::with("start");
    let (mut a, _) = Keeper::open(&store, false);
    let (mut b, _) = Keeper::open(&store, false);
    a.save(&store, "a's change", "ta".into(), false).unwrap();
    assert_eq!(b.save(&store, "b's stale copy", "tb".into(), false), Err(Unkept::Overtaken));
    assert_eq!(store.mailbox().as_deref(), Some("a's change"));
    // And from then on, until the owner chooses.
    a.save(&store, "a's second", "ta2".into(), false).unwrap();
    assert_eq!(b.save(&store, "b again", "tb2".into(), false), Err(Unkept::Overtaken));
    assert_eq!(store.mailbox().as_deref(), Some("a's second"));
    // The owner's choice in b: b's copy replaces it, and now a is the stale one.
    b.save(&store, "b wins", "tb3".into(), true).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("b wins"));
    assert_eq!(a.save(&store, "a stale", "ta3".into(), false), Err(Unkept::Overtaken));
}

#[test]
fn a_mailbox_stored_before_tokens_opens_and_saves() {
    let store = Fake::with("legacy");
    let (mut tab, text) = Keeper::open(&store, false);
    assert_eq!(text, Ok(Some("legacy".into())));
    tab.save(&store, "saved", "t1".into(), false).unwrap();
    assert_eq!(store.mailbox().as_deref(), Some("saved"));
    assert_eq!(store.get(TOKEN_KEY).unwrap().as_deref(), Some("t1"));
    // Two tabs on a mailbox stored before tokens: the second's save is still refused.
    let store = Fake::with("legacy");
    let (mut a, _) = Keeper::open(&store, false);
    let (mut b, _) = Keeper::open(&store, false);
    a.save(&store, "a", "ta".into(), false).unwrap();
    assert_eq!(b.save(&store, "b", "tb".into(), false), Err(Unkept::Overtaken));
}

#[test]
fn a_sample_or_empty_look_around_never_writes() {
    let store = Fake::with("kept");
    let (mut tab, text) = Keeper::open(&store, true);
    assert_eq!(text, Ok(None), "nothing stored is read");
    assert_eq!(tab.save(&store, "sample", "t".into(), false), Ok(()));
    assert_eq!(tab.save(&store, "sample", "t".into(), true), Err(Unkept::LookAround));
    assert_eq!(store.writes.get(), 0);
    assert_eq!(store.mailbox().as_deref(), Some("kept"));
}

#[test]
fn nothing_is_written_before_the_mailbox_is_read() {
    let store = Fake::default();
    assert_eq!(Keeper::held().save(&store, "x", "t".into(), false), Err(Unkept::Held));
    assert_eq!(store.writes.get(), 0);
}
