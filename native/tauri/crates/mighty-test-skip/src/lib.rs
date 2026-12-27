//! A test that needs git, `sandbox-exec`, `uv`, IPv6 or the right to make a link returned early and passed where that was missing, and
//! nobody saw that it checked nothing (MC-544). It now says so, always in the same words:
//!
//! ```text
//! SKIPPED mighty_run::tests::files_follow_the_profile: sandbox-exec is not here
//! ```
//!
//! With [`REQUIRE_TOOLS`] set it fails with that line instead, for a machine known to have everything (the release preflight).
//! nextest keeps a passing test's output to itself: its `junit.xml` holds these lines (`.config/nextest.toml`).

use std::ffi::OsStr;

/// Set to `1` where every tool is known to be present: [`skipped!`] then fails its test.
pub const REQUIRE_TOOLS: &str = "MIGHTY_TEST_REQUIRE_TOOLS";

/// Says that the test, or the part of it `reason` names, did not run here, and fails it where [`REQUIRE_TOOLS`] is set. The caller
/// still returns: `skipped!("git is not here"); return;`.
#[macro_export]
macro_rules! skipped {
    ($($reason:tt)+) => {{
        fn here() {}
        $crate::skip(::std::any::type_name_of_val(&here), &::std::format!($($reason)+));
    }};
}

/// Says the same of a part no machine has to be able to run (an agent's CLI nobody must install, a volume's 8.3 names): never a failure.
#[macro_export]
macro_rules! left_out {
    ($($reason:tt)+) => {{
        fn here() {}
        ::std::eprintln!("{}", $crate::line(::std::any::type_name_of_val(&here), &::std::format!($($reason)+)));
    }};
}

/// [`skipped!`] with the path of a function inside the test.
#[track_caller]
pub fn skip(here: &str, reason: &str) {
    let line = line(here, reason);
    assert!(!required(std::env::var_os(REQUIRE_TOOLS).as_deref()), "{line} ({REQUIRE_TOOLS} is set)");
    eprintln!("{line}");
}

/// The line, `here` being the path of a function inside the test (an async test's body is a closure in it).
pub fn line(here: &str, reason: &str) -> String {
    format!("SKIPPED {}: {reason}", here.trim_end_matches("::here").trim_end_matches("::{{closure}}"))
}

fn required(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skip_names_its_test_and_reason() {
        fn here() {}
        let sync = std::any::type_name_of_val(&here);
        assert_eq!(line(sync, "git is not here"), "SKIPPED mighty_test_skip::tests::a_skip_names_its_test_and_reason: git is not here");
        let body = || {
            fn here() {}
            std::any::type_name_of_val(&here)
        };
        assert_eq!(line(body(), "x"), "SKIPPED mighty_test_skip::tests::a_skip_names_its_test_and_reason: x", "an async body is a closure");
    }

    #[test]
    fn only_a_set_variable_requires_the_tools() {
        for (value, expected) in [(None, false), (Some(""), false), (Some("0"), false), (Some("1"), true)] {
            assert_eq!(required(value.map(OsStr::new)), expected, "{value:?}");
        }
    }
}
