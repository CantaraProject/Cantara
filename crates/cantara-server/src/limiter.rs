//! A brake on guessing passwords.
//!
//! Counts attempts per key (an account, a network address) in a sliding
//! minute, in memory. A server restart forgets the count, which is fine: the
//! point is to make guessing slow, not to keep a record.
//!
//! An attempt is counted when it is *let through* and not when it has failed.
//! Checking a password takes a good while, and whoever sends two hundred at
//! once would otherwise have all of them checked before the first is counted.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::client_address::ClientAddress;
use crate::error::{AppError, AppResult};

/// How many attempts in [`WINDOW`] an account may be tried with, from one
/// network address where that is known.
pub const PER_ACCOUNT: usize = 10;
/// How many from everywhere together. More than one address may make, so that
/// somebody who only wants to keep the owner out has to be in many places.
pub const PER_ACCOUNT_FROM_ANYWHERE: usize = 50;
/// How many may come from one network address, whatever the accounts. A whole
/// congregation can be behind one, so there is room for more.
pub const PER_ADDRESS: usize = 100;
/// How often one address may do what anybody can ask of the server without
/// logging in, and what costs it something: an account, a code for a device, a
/// message.
pub const ASKED_PER_ADDRESS: usize = 30;
/// The same for everybody whose address is not known, together.
pub const ASKED_FROM_NOWHERE: usize = 300;
const WINDOW: Duration = Duration::from_secs(60);

/// The attempts made with a key, and how long each of them counts.
struct Made {
    window: Duration,
    at: Vec<Instant>,
}

impl Made {
    fn forget_old(&mut self, now: Instant) {
        let window = self.window;
        self.at.retain(|at| now.duration_since(*at) < window);
    }
}

#[derive(Default)]
pub struct Limiter {
    attempts: Mutex<HashMap<String, Made>>,
}

impl Limiter {
    fn attempts(&self) -> MutexGuard<'_, HashMap<String, Made>> {
        self.attempts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `key` may try now, given that it may `allowed` times in a
    /// minute. If so, the attempt is counted at once.
    pub fn attempt(&self, key: &str, allowed: usize) -> bool {
        self.attempt_within(key, allowed, WINDOW)
    }

    /// The same over another stretch of time.
    pub fn attempt_within(&self, key: &str, allowed: usize, window: Duration) -> bool {
        let mut attempts = self.attempts();
        let now = Instant::now();
        // Keep the map from growing without bound under a spray of keys.
        if attempts.len() > 10_000 {
            attempts.retain(|_, made| {
                made.forget_old(now);
                !made.at.is_empty()
            });
        }
        let made = attempts.entry(key.to_string()).or_insert_with(|| Made {
            window,
            at: Vec::new(),
        });
        made.forget_old(now);
        if made.at.len() >= allowed {
            return false;
        }
        made.at.push(now);
        true
    }

    /// Whether `address` may ask for `what` once more, see
    /// [`ASKED_PER_ADDRESS`].
    pub fn ask(&self, what: &str, address: &ClientAddress) -> AppResult<()> {
        let let_through = match address.0 {
            Some(address) => self.attempt(&format!("{what}:{address}"), ASKED_PER_ADDRESS),
            None => self.attempt(what, ASKED_FROM_NOWHERE),
        };
        if let_through {
            Ok(())
        } else {
            Err(AppError::TooManyRequests)
        }
    }

    /// Forgets the attempts of an account whose owner has got in.
    pub fn succeeded(&self, key: &str) {
        self.attempts().remove(key);
    }

    /// Takes one attempt back that was none at guessing. The others stay: one
    /// account of their own must not let somebody try all the others.
    pub fn take_back(&self, key: &str) {
        let mut attempts = self.attempts();
        if let Some(made) = attempts.get_mut(key) {
            made.at.pop();
            if made.at.is_empty() {
                attempts.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_stopped_after_too_many_attempts_and_freed_by_success() {
        let limiter = Limiter::default();
        for _ in 0..PER_ACCOUNT {
            assert!(limiter.attempt("someone", PER_ACCOUNT));
        }
        assert!(!limiter.attempt("someone", PER_ACCOUNT));
        assert!(limiter.attempt("someone else", PER_ACCOUNT));
        limiter.succeeded("someone");
        assert!(limiter.attempt("someone", PER_ACCOUNT));
    }

    #[test]
    fn taking_one_attempt_back_leaves_the_others_counted() {
        let limiter = Limiter::default();
        assert!(limiter.attempt("here", 2));
        assert!(limiter.attempt("here", 2));
        limiter.take_back("here");
        assert!(limiter.attempt("here", 2));
        assert!(!limiter.attempt("here", 2));
    }
}
