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

/// How many attempts in [`WINDOW`] an account may be tried with.
pub const PER_ACCOUNT: usize = 10;
/// How many may come from one network address, whatever the accounts. A whole
/// congregation can be behind one, so there is room for more.
pub const PER_ADDRESS: usize = 100;
const WINDOW: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Limiter {
    attempts: Mutex<HashMap<String, Vec<Instant>>>,
}

impl Limiter {
    fn attempts(&self) -> MutexGuard<'_, HashMap<String, Vec<Instant>>> {
        self.attempts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `key` may try now, given that it may `allowed` times in a
    /// minute. If so, the attempt is counted at once.
    pub fn attempt(&self, key: &str, allowed: usize) -> bool {
        let mut attempts = self.attempts();
        let now = Instant::now();
        let recent = |at: &Instant| now.duration_since(*at) < WINDOW;
        // Keep the map from growing without bound under a spray of keys.
        if attempts.len() > 10_000 {
            attempts.retain(|_, made| made.iter().any(recent));
        }
        let made = attempts.entry(key.to_string()).or_default();
        made.retain(recent);
        if made.len() >= allowed {
            return false;
        }
        made.push(now);
        true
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
            made.pop();
            if made.is_empty() {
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
