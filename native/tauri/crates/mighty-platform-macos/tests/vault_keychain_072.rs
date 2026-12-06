#![cfg(target_os = "macos")]

use std::path::PathBuf;

use mighty_platform::SecretVault;
use mighty_platform_macos::secrets::KeychainVault;
use security_framework::os::macos::keychain::{CreateOptions, SecKeychain};

struct ThrowawayKeychain {
    keychain: SecKeychain,
    path: PathBuf,
}

impl ThrowawayKeychain {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("mighty-vault-{name}-{}-{nanos}.keychain-db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let keychain = CreateOptions::new().password("throwaway").create(&path).expect("throwaway keychain");
        Self { keychain, path }
    }
}

impl Drop for ThrowawayKeychain {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn SecKeychainDelete(keychain: *const std::ffi::c_void) -> i32;
        }
        use core_foundation::base::TCFType as _;
        unsafe { SecKeychainDelete(self.keychain.as_concrete_TypeRef() as *const std::ffi::c_void) };
        let _ = std::fs::remove_file(&self.path);
    }
}

#[test]
fn credentials_vault_round_trips_real_api_tokens_that_remote_key_rejects() {
    let throwaway = ThrowawayKeychain::new("creds");
    let creds = KeychainVault::credentials_only(throwaway.keychain.clone());
    let remote = KeychainVault::only(throwaway.keychain.clone());

    let openai = format!("sk-proj-{}", "a".repeat(156));
    let tokens = [
        ("gh", "ghp_0123456789abcdefghijklmnopqrstuvwxyz01"),
        ("stripe", concat!("sk_", "live_0123456789abcdefghijklmn")),
        ("openai", openai.as_str()),
        ("jwt", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.sig"),
        ("basic", "alice:s3cr3t!"),
    ];

    for (name, token) in tokens {
        let item = format!("vault.{name}");
        creds.save(&item, token).unwrap();
        assert_eq!(creds.load(&item).as_deref(), Some(token), "credential vault must load {name}");
        remote.save(&item, token).unwrap();
        assert_eq!(remote.load(&item), None, "remote_key validator must still reject non-pairing token {name}");
        creds.delete(&item).unwrap();
        assert_eq!(creds.load(&item), None);
    }

    // Control characters inside secrets are rejected when loading from the credential keychain.
    creds.save("vault.ctrl", "bad\nsecret").unwrap();
    assert_eq!(creds.load("vault.ctrl"), None);
}
