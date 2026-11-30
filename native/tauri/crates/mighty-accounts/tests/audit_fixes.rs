//! Regression tests for audit fixes in mighty-accounts.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{Duration, Utc};
use mighty_accounts::usage::{ClaudeSignIn, claude_credential};
use mighty_platform::{ClaudeCredentials, PlatformError};

struct FakeKeychain(String);

impl ClaudeCredentials for FakeKeychain {
    fn read(&self, config_dir: Option<&Path>, _interactive: bool) -> Result<Option<String>, PlatformError> {
        assert!(config_dir.is_none(), "empty CLAUDE_CONFIG_DIR should be treated as unset");
        Ok(Some(self.0.clone()))
    }
}

#[test]
fn empty_claude_config_dir_does_not_break_keychain_lookup() {
    let future_ms = (Utc::now() + Duration::hours(2)).timestamp_millis();
    let payload = format!(r#"{{"claudeAiOauth":{{"accessToken":"tok-abc","expiresAt":{future_ms}}}}}"#);
    let keychain = FakeKeychain(payload);

    let mut env = BTreeMap::new();
    env.insert("CLAUDE_CONFIG_DIR".to_string(), "".to_string());

    let result = claude_credential("/nonexistent-home", &env, Utc::now(), Some(&keychain), false);
    assert!(
        matches!(result, ClaudeSignIn::Found(_)),
        "empty CLAUDE_CONFIG_DIR must fall back to default keychain lookup"
    );
}
