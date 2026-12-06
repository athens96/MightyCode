//! MC-253: the loop guard reads every protected file a loop agent writes, up to `MAXIMUM_COUNTED_BYTES`. A file of openers that never
//! close (test bodies, macro calls) must not make it read on to the end of the file from each one: that took seconds to minutes.

use mighty_delegation::loops::mark;
use std::time::{Duration, Instant};

fn timed(path: &str, text: &str) -> (mighty_delegation::loops::FileMark, Duration) {
    let started = Instant::now();
    let found = mark(path, text.as_bytes());
    (found, started.elapsed())
}

#[test]
fn a_file_of_unclosed_test_bodies_is_read_in_one_pass() {
    let text = "#[test]\nfn a() {\n".repeat(18_000);
    let (found, took) = timed("tests/a.rs", &text);
    assert_eq!(found.tests, 18_000);
    assert!(took < Duration::from_secs(3), "took {took:?}");
}

#[test]
fn a_macro_file_of_unclosed_calls_is_read_in_one_pass() {
    let text = format!("macro_rules! m {{ () => {{}} }}\n#[$a]\n{}", "a!(\n".repeat(75_000));
    let (_, took) = timed("tests/b.rs", &text);
    assert!(took < Duration::from_secs(3), "took {took:?}");
}

#[test]
fn empty_tests_and_macro_ignores_are_still_found() {
    let empty = "#[test]\nfn a() {}\n#[test]\nfn b() { assert!(true); }\n#[test]\nfn c() { assert_eq!(2, 1 + 1); }\nfn d(\n";
    let found = mark("tests/e.rs", empty.as_bytes());
    assert_eq!(found.empty_tests, vec!["a".to_string(), "b".to_string()]);
    let macro_file = "macro_rules! t {\n    ($n:ident $(, $m:meta)?) => { $(#[$m])? #[test] fn $n() { assert_eq!(1 + 1, 2); } };\n}\nt!(a, ignore);\nt!(b);\n";
    assert_eq!(mark("tests/m.rs", macro_file.as_bytes()).skips, 1, "a bare ignore in a call of a macro that sets attributes");
}
