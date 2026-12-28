//! Checking and hashing passwords without holding the server up.
//!
//! Argon2 is slow and takes some 19 MiB on purpose. Run where requests are
//! answered it would stop everybody else's, so it has threads of its own, and
//! only as many at a time as there are processors.

use std::time::Duration;

use tokio::sync::Semaphore;

use crate::error::{AppError, AppResult};
use crate::secrets::{hash_password, verify_password};

/// How long somebody waits for their turn before they are told to come back.
const PATIENCE: Duration = Duration::from_secs(10);

pub struct Passwords {
    turns: Semaphore,
}

impl Default for Passwords {
    fn default() -> Passwords {
        Passwords {
            turns: Semaphore::new(
                std::thread::available_parallelism().map_or(2, std::num::NonZero::get),
            ),
        }
    }
}

impl Passwords {
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> AppResult<T> {
        let _turn = tokio::time::timeout(PATIENCE, self.turns.acquire())
            .await
            .map_err(|_| AppError::TooManyRequests)?
            .map_err(AppError::internal)?;
        tokio::task::spawn_blocking(work)
            .await
            .map_err(AppError::internal)
    }

    pub async fn hash(&self, password: &str) -> AppResult<String> {
        let password = password.to_string();
        self.run(move || hash_password(&password)).await?
    }

    /// Whether `password` is the one `stored` was made from. Without a stored
    /// one the answer is no — after the same work, so that how long it takes
    /// does not say whether there is an account.
    pub async fn verify(&self, password: &str, stored: Option<&str>) -> AppResult<bool> {
        /// The hash of something nobody types, with the settings
        /// [`hash_password`] uses.
        static NOBODYS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

        let password = password.to_string();
        let stored = stored.map(str::to_string);
        self.run(move || match stored {
            Some(stored) => verify_password(&password, &stored),
            None => {
                let nobodys =
                    NOBODYS.get_or_init(|| hash_password("no account").unwrap_or_default());
                verify_password(&password, nobodys);
                false
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn without_a_stored_password_none_is_right() {
        let passwords = Passwords::default();
        let stored = passwords.hash("correct horse battery").await.unwrap();
        let verify = |password: &'static str, stored: Option<String>| {
            let passwords = &passwords;
            async move { passwords.verify(password, stored.as_deref()).await.unwrap() }
        };
        assert!(verify("correct horse battery", Some(stored.clone())).await);
        assert!(!verify("wrong horse battery", Some(stored)).await);
        assert!(!verify("no account", None).await);
    }
}
