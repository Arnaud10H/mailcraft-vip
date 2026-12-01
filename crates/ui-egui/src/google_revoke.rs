// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Removing a Google account revokes its refresh token at Google (#2196, RFC 7009).
//!
//! Invariants:
//! 1. The tokens are taken (memory, the background read's cache, the credential store) before
//!    anything is forgotten; the host gets each one by value, to use for the one call.
//! 2. Local removal never waits for, and is never undone by, the revocation: the host's call
//!    runs on a thread of its own and its answer is only read, a frame at a time.
//! 3. No answer, a failed answer or a host thread that died all read as "not revoked": the
//!    owner is told where to remove the access themselves. The notice has no token, no server text.
//! 4. Accounts that hold no Google grant of their own (other providers, shared mailboxes, online
//!    archives, which use the owner's) are left alone: revoking the owner's would sign them out.
//! 5. Nothing here logs, stores or shows a token; the window keeps only the answer channels.

use std::sync::mpsc::{Receiver, TryRecvError};

use mailcraft_model::{Account, OAuthProvider};

use super::MailApp;

impl MailApp {
    /// Every Google refresh token `a` holds, without repeats; none for an account that is not
    /// a Google sign-in of its own.
    pub(crate) fn google_grants(&self, a: &Account) -> Vec<String> {
        if a.oauth.as_ref().is_none_or(|o| o.provider != OAuthProvider::Google) || a.shared_of.is_some() || a.archive_of.is_some() {
            return Vec::new();
        }
        let mut grants: Vec<String> = Vec::new();
        grants.extend(self.tokens.get(&a.id).map(|t| t.refresh.clone()));
        for key in Self::secret_keys_of("refresh", a) {
            grants.extend(self.secret_cache.get(&key).cloned());
            grants.extend(self.services.secrets.as_ref().and_then(|store| store.get(&key)));
        }
        grants.retain(|g| !g.is_empty());
        grants.sort();
        grants.dedup();
        grants
    }

    /// Hand each grant to the host to revoke. Without a host that can, the owner is told the
    /// sign-in is still there at Google.
    pub(crate) fn revoke_google_grants(&mut self, grants: Vec<String>) {
        if grants.is_empty() {
            return;
        }
        for grant in grants {
            match &self.services.revoke_google {
                Some(revoke) => {
                    let rx = revoke(grant);
                    self.revoking.push(rx);
                }
                None => self.say_google_not_revoked(),
            }
        }
    }

    /// Read what the revocations have answered (every frame; public for a host's tests).
    pub fn poll_revoking(&mut self) {
        let mut failed = false;
        self.revoking.retain(|rx| match rx.try_recv() {
            Ok(true) => false,
            Ok(false) | Err(TryRecvError::Disconnected) => {
                failed = true;
                false
            }
            Err(TryRecvError::Empty) => true,
        });
        if failed {
            self.say_google_not_revoked();
        }
    }

    fn say_google_not_revoked(&mut self) {
        self.status(
            tl!("The account is removed, but its sign-in could not be revoked at Google. In your Google Account, remove MailCraft under Third-party connections.")
                .to_string(),
        );
    }
}

/// The answer channel of one revocation: `true` once the grant is gone at Google.
pub(crate) type Revoking = Receiver<bool>;
