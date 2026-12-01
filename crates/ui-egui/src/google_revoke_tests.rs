// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Removing a Google account revokes its refresh token(s) at Google, and the removal never
//! depends on it (#2196). Tokens and addresses are invented; the host's call is a recorder.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::sync::Tokens;
use serde_json::json;

use super::*;

#[derive(Clone, Default)]
struct Store(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) -> Result<(), mailcraft_host::SecretError> {
        self.0.lock().unwrap().insert(key.to_string(), value.to_string());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

type Sent = Arc<Mutex<Vec<String>>>;

/// An app whose host revokes by recording the token and answering `answer` (`None`: the
/// thread dies without a word).
fn app(store: &Store, answer: Option<bool>) -> (MailApp, Sent) {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(1_791_993_600, 0), 1_791_993_600, 0), Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.services.secrets = Some(Arc::new(store.clone()));
    let sent = Sent::default();
    let recorded = sent.clone();
    app.services.revoke_google = Some(Box::new(move |token| {
        recorded.lock().unwrap().push(token);
        let (tx, rx) = mpsc::channel();
        if let Some(answer) = answer {
            tx.send(answer).unwrap();
        }
        rx
    }));
    (app, sent)
}

fn add(app: &mut MailApp, email: &str, google: bool) -> Id {
    let params = if google {
        json!({"email":email,"auth":"oauth2","provider":"google",
            "incoming":{"host":"imap.gmail.com","port":993,"security":"tls"},
            "outgoing":{"host":"smtp.gmail.com","port":465,"security":"tls"}})
    } else {
        json!({"email":email,"auth":"password",
            "incoming":{"host":"imap.example.org","port":993,"security":"tls"},
            "outgoing":{"host":"smtp.example.org","port":465,"security":"tls"}})
    };
    app.execute("account.add", params).unwrap()["id"].as_u64().unwrap()
}

fn tokens(email: &str, refresh: &str) -> Tokens {
    Tokens {
        email: email.into(),
        access: "revoke-test-access".into(),
        refresh: refresh.into(),
        expires_at: mailcraft_time::now() + 3600,
        ..Default::default()
    }
}

fn said(a: &MailApp) -> String {
    a.status_msg.as_ref().map(|(s, _)| s.clone()).unwrap_or_default()
}

#[test]
fn removal_revokes_the_token_and_says_nothing_when_google_agrees() {
    let store = Store::default();
    let (mut a, sent) = app(&store, Some(true));
    let id = add(&mut a, "one@example.org", true);
    a.adopt_tokens(id, tokens("one@example.org", "revoke-test-refresh-1"));
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert_eq!(*sent.lock().unwrap(), vec!["revoke-test-refresh-1".to_string()]);
    a.poll_revoking();
    assert!(said(&a).is_empty(), "{}", said(&a));
    assert!(store.0.lock().unwrap().is_empty());
    assert!(!a.tokens.contains_key(&id));
}

#[test]
fn removal_clears_every_local_secret_even_when_revocation_fails_and_tells_the_owner() {
    for answer in [Some(false), None] {
        let store = Store::default();
        let (mut a, sent) = app(&store, answer);
        let id = add(&mut a, "one@example.org", true);
        let other = add(&mut a, "two@example.org", true);
        a.adopt_tokens(id, tokens("one@example.org", "revoke-test-refresh-1"));
        a.adopt_tokens(other, tokens("two@example.org", "revoke-test-refresh-2"));
        a.execute("account.remove", json!({"id": id})).unwrap();
        // Local removal is complete at once, before any answer is read.
        assert!(a.session.mailbox.account(id).is_none());
        assert!(!a.tokens.contains_key(&id) && !a.passwords.contains_key(&id));
        assert_eq!(store.0.lock().unwrap().values().collect::<Vec<_>>(), vec!["revoke-test-refresh-2"]);
        assert!(!a.secret_cache.values().any(|v| v == "revoke-test-refresh-1"));
        assert_eq!(*sent.lock().unwrap(), vec!["revoke-test-refresh-1".to_string()]);
        a.poll_revoking();
        let notice = said(&a);
        assert!(notice.contains("Google Account") && notice.contains("Third-party connections"), "{notice}");
        assert!(!notice.contains("revoke-test"), "{notice}");
        assert!(a.revoking.is_empty());
    }
}

#[test]
fn a_token_held_only_by_the_credential_store_is_revoked_too() {
    let store = Store::default();
    let (mut a, sent) = app(&store, Some(true));
    let id = add(&mut a, "one@example.org", true);
    let key = MailApp::secret_key("refresh", a.session.mailbox.account(id).unwrap());
    store.set(&key, "revoke-test-stored").unwrap();
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert_eq!(*sent.lock().unwrap(), vec!["revoke-test-stored".to_string()]);
    assert!(store.0.lock().unwrap().is_empty());
}

#[test]
fn the_same_token_in_memory_and_in_the_store_is_revoked_once() {
    let store = Store::default();
    let (mut a, sent) = app(&store, Some(true));
    let id = add(&mut a, "one@example.org", true);
    a.adopt_tokens(id, tokens("one@example.org", "revoke-test-refresh-1"));
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert_eq!(sent.lock().unwrap().len(), 1);
}

#[test]
fn an_account_with_no_token_asks_nothing_of_google() {
    let store = Store::default();
    let (mut a, sent) = app(&store, Some(true));
    let id = add(&mut a, "one@example.org", true);
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert!(sent.lock().unwrap().is_empty());
    a.poll_revoking();
    assert!(said(&a).is_empty());
}

#[test]
fn other_accounts_are_removed_as_before_and_never_revoked() {
    let store = Store::default();
    let (mut a, sent) = app(&store, Some(true));
    let id = add(&mut a, "one@example.org", false);
    a.passwords.insert(id, "not-a-real-password".into());
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert!(sent.lock().unwrap().is_empty());
    assert!(!a.passwords.contains_key(&id));
}

#[test]
fn a_failed_removal_revokes_nothing() {
    let store = Store::default();
    let (mut a, sent) = app(&store, Some(true));
    let id = add(&mut a, "one@example.org", true);
    a.adopt_tokens(id, tokens("one@example.org", "revoke-test-refresh-1"));
    assert!(a.execute("account.remove", json!({"id": 987_654})).is_err());
    assert!(sent.lock().unwrap().is_empty());
    assert!(a.tokens.contains_key(&id));
}

#[test]
fn a_host_that_cannot_revoke_still_removes_and_tells_the_owner() {
    let store = Store::default();
    let (mut a, _) = app(&store, Some(true));
    a.services.revoke_google = None;
    let id = add(&mut a, "one@example.org", true);
    a.adopt_tokens(id, tokens("one@example.org", "revoke-test-refresh-1"));
    a.execute("account.remove", json!({"id": id})).unwrap();
    assert!(a.session.mailbox.account(id).is_none());
    assert!(store.0.lock().unwrap().is_empty());
    assert!(said(&a).contains("Third-party connections"));
}
