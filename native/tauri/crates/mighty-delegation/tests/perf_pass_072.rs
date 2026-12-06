use std::time::{Duration, Instant};

use mighty_delegation::loops::{count_skips_for, empty_rust_tests, extract_rust_test_names};

#[test]
fn empty_rust_tests_scales_linearly_and_handles_raw_idents() {
    let mut code = String::new();
    for i in 0..1500 {
        code.push_str(&format!("#[test]\nfn real_case_{i}() {{ assert_eq!({i} + 1, {i} + 1); }}\n"));
    }
    code.push_str("#[test]\nfn empty_one() {}\n");
    code.push_str("#[test]\nfn r#type() {}\n");
    code.push_str("#[test]\nfn empty_two() { /* blank */ assert!(true); }\n");

    let names = extract_rust_test_names(&code);
    assert_eq!(names.len(), 1503);

    let start = Instant::now();
    let empty = empty_rust_tests(&code, &names);
    let elapsed = start.elapsed();

    assert_eq!(empty, vec!["empty_one", "empty_two", "r#type"]);
    assert!(elapsed < Duration::from_secs(2), "single-pass empty_rust_tests took too long: {elapsed:?}");

    let skip_start = Instant::now();
    assert_eq!(count_skips_for("tests/large_suite.rs", &code), 0);
    assert!(skip_start.elapsed() < Duration::from_secs(1));
    assert_eq!(count_skips_for("tests/perf_pass_072.rs", include_str!("perf_pass_072.rs")), 0);
}
