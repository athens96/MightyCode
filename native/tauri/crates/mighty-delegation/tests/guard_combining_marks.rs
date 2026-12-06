//! The loop guard reads a valid Rust test file with a `#[$m]` macro and an identifier written with a combining mark (`nai\u{308}ve`,
//! the decomposed "naïve") without panicking: the byte slice before the `#` must end on a character boundary.

use mighty_delegation::loops::mark;

const FILE: &str = "macro_rules! t {\n    ($(#[$m:meta])* $n:ident) => { $(#[$m])* #[test] fn $n() { assert_eq!(1 + 1, 2); } };\n}\nt!(a);\n#[test]\nfn b() {\n    let nai\u{308}ve = 1;\n    let differs = nai\u{308}ve != 2;\n    assert!(differs);\n}\n";

#[test]
fn the_guard_reads_a_test_file_with_a_combining_mark_without_panicking() {
    let found = std::panic::catch_unwind(|| mark("tests/naive.rs", FILE.as_bytes()));
    assert!(found.is_ok(), "the guard panicked on a file rustc compiles");
}
