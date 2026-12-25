use crate::store::MINUTE;
use crate::{Error, Result};
use indexmap::IndexMap;

const CAPACITY: usize = 4096;

#[derive(Default)]
pub struct Attempts {
    entries: IndexMap<(String, bool), (u32, i64)>,
}

impl Attempts {
    /// Each client has separate limits for signing in and ordinary operations.
    /// When the table is full, make room for new clients in creation order. Unlike a passkey
    /// flow (MC-505), a lost entry denies nobody: its client only counts from one again. It
    /// also gains an attacker nothing, as evicting one entry takes thousands of other clients
    /// that each had a fresh allowance of their own.
    pub fn take(&mut self, client: &str, path: &str, now: i64) -> Result<()> {
        let login = matches!(
            path,
            "google/start"
                | "google/callback"
                | "register/options"
                | "register"
                | "login/options"
                | "login"
                | "recover/options"
                | "link/inspect"
                | "link/confirm"
                | "link/claim"
                | "host/begin"
        );
        let limit = if login { 20 } else { 240 };
        let key = (client.to_owned(), login);
        if let Some((count, end)) = self.entries.get_mut(&key) {
            if *end > now {
                if *count >= limit {
                    return Err(Error::Status(429));
                }
                *count += 1;
                return Ok(());
            }
        }
        self.entries.shift_remove(&key);
        if self.entries.len() >= CAPACITY {
            self.entries.retain(|_, (_, end)| *end > now);
            if self.entries.len() >= CAPACITY {
                self.entries.shift_remove_index(0);
            }
        }
        self.entries.insert(key, (1, now + MINUTE));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_are_bounded_separate_and_expire() -> Result<()> {
        let mut attempts = Attempts::default();
        for n in 0..CAPACITY {
            attempts.take(&n.to_string(), "login", 100)?;
        }
        for _ in 0..20 {
            attempts.take("another", "login/options", 101)?;
        }
        assert_eq!(
            attempts.take("another", "google/start", 101),
            Err(Error::Status(429))
        );
        for _ in 0..240 {
            attempts.take("another", "link/nearby", 101)?;
        }
        assert_eq!(
            attempts.take("another", "profile", 101),
            Err(Error::Status(429))
        );
        assert_eq!(attempts.entries.len(), CAPACITY);
        attempts.take("another", "login", 161)?;
        attempts.take("another", "host/challenge", 161)?;
        Ok(())
    }

    #[test]
    fn every_path_that_takes_a_code_or_starts_a_sign_in_has_the_strict_limit() -> Result<()> {
        for path in [
            "google/start",
            "google/callback",
            "register/options",
            "register",
            "login/options",
            "login",
            "recover/options",
            "link/inspect",
            "link/confirm",
            "link/claim",
            "host/begin",
        ] {
            let mut attempts = Attempts::default();
            for _ in 0..20 {
                attempts.take("client", path, 100)?;
            }
            assert_eq!(
                attempts.take("client", path, 100),
                Err(Error::Status(429)),
                "{path}"
            );
        }
        Ok(())
    }
}
