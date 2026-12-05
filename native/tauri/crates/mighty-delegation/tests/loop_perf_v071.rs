//! Performance & parity tests for v0.7.1 streaming Rust guard skip/test-name scanning.

use std::time::Instant;

use mighty_delegation::loops::{count_skips_for, extract_rust_test_names, mark_counted};

#[test]
fn streaming_rust_guard_scan_matches_multiline_attributes_and_stays_fast_on_large_files() {
    // Build a realistic large Rust source (~6,000 lines) with normal multi-line derives,
    // inline tests, and one multi-line disabled cfg attribute at the end.
    let mut big = String::with_capacity(200_000);
    for i in 0..1_200 {
        big.push_str("#[derive(\n    Debug,\n    Clone,\n    PartialEq,\n)]\n");
        big.push_str(&format!("pub struct Item{i} {{ pub value: usize }}\n"));
    }
    big.push_str("#[cfg(test)]\nmod tests {\n    #[test]\n    fn checks_first() {}\n    #[tokio::test]\n    async fn checks_second() {}\n}\n");

    let mut big_with_disable = big.clone();
    big_with_disable.push_str(&format!(
        "{open}\n    any()\n)]\nmod hidden {{}}\n",
        open = concat!("#", "[cfg("),
    ));

    let started = Instant::now();
    for _ in 0..20 {
        let m_clean = mark_counted(big.as_bytes());
        assert_eq!(m_clean.skips, 0);
        assert_eq!(m_clean.tests, 2);
        assert_eq!(m_clean.test_names, vec!["checks_first", "checks_second"]);

        assert_eq!(count_skips_for("src/big.rs", &big_with_disable), 1);
    }
    assert!(
        started.elapsed().as_millis() < 2_000,
        "20 scans of ~6,000-line Rust file took {:?}, expected streaming fast path",
        started.elapsed()
    );

    // Pure production file without any test attributes hits the fast-path immediately.
    let prod_only = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n".repeat(1_000);
    assert_eq!(count_skips_for("src/prod.rs", &prod_only), 0);
    assert!(extract_rust_test_names(&prod_only).is_empty());
}
