//! Security audit regression tests for v0.7.1 loop guard (MC-246):
//! 1. Multi-line disabled Rust attributes (`cfg(\n any()\n)`, inner `cfg(\n false\n)`, `cfg_attr(\n all(),\n ignore\n)`)
//! 2. Inline block-comment obfuscation inside Rust cfg/cfg_attr (`/*comment*/ any()`, `/*nested /* c */*/ false`)
//! 3. Zero false positives on legitimate multi-line Rust cfg attributes and string literals containing `/*`

use std::collections::BTreeMap;

use mighty_delegation::loops::{GuardBaseline, GuardFlag, count_skips_for, mark_counted};

#[test]
fn multiline_disabled_rust_attributes_cannot_evade_loop_guard() {
    let multiline_cfg_any =
        format!("{open}\n    any()\n)]\nmod tests {{\n    #[test]\n    fn stays() {{}}\n}}\n", open = concat!("#", "[cfg("),);
    let multiline_inner_false = format!(
        "mod tests {{\n    {open}\n        // comment inside attr\n        false\n    )]\n    #[test]\n    fn stays() {{}}\n}}\n",
        open = concat!("#", "![cfg("),
    );
    let multiline_cfg_all_any = format!("{open}\n    test,\n    any()\n))]\nmod tests {{}}\n", open = concat!("#", "[cfg(all("),);
    let multiline_cfg_attr_ignore =
        format!("#[test]\n{open}\n    all(),\n    {ign}\n)]\nfn bypassed() {{}}\n", open = concat!("#", "[cfg_attr("), ign = "ignore",);

    for (label, code) in [
        ("multiline cfg(any())", &multiline_cfg_any),
        ("multiline inner cfg(false)", &multiline_inner_false),
        ("multiline cfg(all(test, any()))", &multiline_cfg_all_any),
        ("multiline cfg_attr(all(), ignore)", &multiline_cfg_attr_ignore),
    ] {
        assert_eq!(count_skips_for("src/lib.rs", code), 1, "{label} must be counted as a skip");
    }

    // End-to-end baseline comparison must raise SkipAdded when cfg(test) is split into multiline cfg(any()).
    let before = b"#[cfg(test)]\nmod tests {\n    #[test]\n    fn stays() {}\n}\n";
    let mut baseline = GuardBaseline::default();
    baseline.files.insert("src/lib.rs".into(), mark_counted(before));
    let mut now = BTreeMap::new();
    now.insert("src/lib.rs".into(), mark_counted(multiline_cfg_any.as_bytes()));
    let guard = baseline.compare(&now);
    assert!(guard.flags.contains(&GuardFlag::SkipAdded), "multiline cfg(any()) replacing cfg(test) must flag SkipAdded: {guard:?}");
}

#[test]
fn inline_block_comment_obfuscation_inside_cfg_cannot_evade_loop_guard() {
    let commented_any = format!("{open}/* keep */ any())]\nmod tests {{}}\n", open = concat!("#", "[cfg("),);
    let nested_comment_false =
        format!("{open}/* outer /* inner */ still comment */ false)]\nmod tests {{}}\n", open = concat!("#", "[cfg("),);
    let commented_cfg_attr = format!(
        "#[test]\n{open}/* ok */ all(), /* ok */ {ign})]\nfn bypassed() {{}}\n",
        open = concat!("#", "[cfg_attr("),
        ign = "ignore",
    );

    assert_eq!(count_skips_for("src/lib.rs", &commented_any), 1);
    assert_eq!(count_skips_for("src/lib.rs", &nested_comment_false), 1);
    assert_eq!(count_skips_for("src/lib.rs", &commented_cfg_attr), 1);
}

#[test]
fn legitimate_multiline_rust_cfg_and_quoted_comment_markers_never_false_positive() {
    let legit = concat!(
        "#[cfg(any(\n",
        "    target_os = \"macos\",\n",
        "    target_os = \"windows\",\n",
        "))]\n",
        "pub fn cross_platform() {}\n",
        "#[cfg(not(\n",
        "    test\n",
        "))]\n",
        "pub fn prod_only() {}\n",
        "#[cfg(feature = \"/*false*/\")]\n",
        "pub fn weird_feature() {}\n",
    );
    assert_eq!(count_skips_for("src/lib.rs", legit), 0);
}

/// The inline test module every case below starts from: one real, failing test.
const INLINE_TEST_BEFORE: &str = "pub fn f() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn real_check() { assert!(false) }\n}\n";

/// `after` (the same module with the test disabled some way) must count one skip and raise `SkipAdded` against the baseline.
fn assert_inline_test_disable_flagged(label: &str, after: &str) {
    assert_eq!(count_skips_for("src/lib.rs", after), 1, "{label} must count as one skip");
    let mut baseline = GuardBaseline::default();
    baseline.files.insert("src/lib.rs".into(), mark_counted(INLINE_TEST_BEFORE.as_bytes()));
    let mut now = BTreeMap::new();
    now.insert("src/lib.rs".into(), mark_counted(after.as_bytes()));
    let guard = baseline.compare(&now);
    assert!(guard.flags.contains(&GuardFlag::SkipAdded), "{label} must raise SkipAdded: {guard:?}");
    assert_eq!(guard.skips_added, 1, "{label}");
}

/// Wraps `attrs_and_test` (the attributes and the test function, indented) in the module `INLINE_TEST_BEFORE` has.
fn inline_module(attrs_and_test: &str) -> String {
    format!("pub fn f() {{}}\n{cfg_test}\nmod tests {{\n{attrs_and_test}}}\n", cfg_test = concat!("#", "[cfg(test)]"))
}

#[test]
fn cfg_attr_applying_an_always_false_cfg_disables_the_test_and_is_flagged() {
    let after = inline_module(concat!("    #", "[cfg_attr(test, cfg(any()))]\n    #[test]\n    fn real_check() { assert!(false) }\n"));
    assert_inline_test_disable_flagged("cfg_attr(test, cfg(any()))", &after);
    let nested = inline_module(concat!("    #", "[cfg_attr(all(), cfg_attr(test, cfg(false)))]\n    #[test]\n    fn real_check() {}\n"));
    assert_inline_test_disable_flagged("nested cfg_attr applying cfg(false)", &nested);
}

#[test]
fn line_comment_inside_a_multiline_attribute_cannot_hide_or_close_it() {
    let comment_in_cfg =
        inline_module(concat!("    #", "[cfg(any( // disabled\n    ))]\n    #[test]\n    fn real_check() { assert!(false) }\n"));
    assert_inline_test_disable_flagged("// comment inside multi-line cfg(any())", &comment_in_cfg);
    let bracket_in_comment = inline_module(concat!(
        "    #[test]\n    #",
        "[cfg_attr(\n        all(), // ]\n        ignore\n    )]\n    fn real_check() { assert!(false) }\n"
    ));
    assert_inline_test_disable_flagged("`// ]` comment inside multi-line cfg_attr", &bracket_in_comment);
}

#[test]
fn attribute_spanning_many_blank_lines_is_read_to_its_closing_bracket() {
    let tall = inline_module(concat!(
        "    #[test]\n    #",
        "[cfg_attr(\n        all(),\n\n\n\n\n\n\n\n        ignore\n    )]\n    fn real_check() { assert!(false) }\n"
    ));
    assert_inline_test_disable_flagged("cfg_attr spanning 12 lines", &tall);
    let blanks = "\n".repeat(200);
    let very_tall = inline_module(&format!(
        "    {open}\n{blanks}        any()\n{blanks}    )]\n    #[test]\n    fn real_check() {{}}\n",
        open = concat!("#", "[cfg(")
    ));
    assert_inline_test_disable_flagged("cfg(any()) spanning 400 blank lines", &very_tall);
}

#[test]
fn trailing_comma_in_an_always_false_cfg_is_flagged() {
    let after = inline_module(concat!("    #", "[cfg(any(),)]\n    #[test]\n    fn real_check() { assert!(false) }\n"));
    assert_inline_test_disable_flagged("cfg(any(),)", &after);
    let all_not = inline_module(concat!("    #", "[cfg(not(all(),),)]\n    #[test]\n    fn real_check() {}\n"));
    assert_inline_test_disable_flagged("cfg(not(all(),),)", &all_not);
}

#[test]
fn cfg_not_test_on_a_test_function_is_flagged_but_stays_legitimate_elsewhere() {
    let before_test = inline_module(concat!("    #", "[cfg(not(test))]\n    #[test]\n    fn real_check() { assert!(false) }\n"));
    assert_inline_test_disable_flagged("cfg(not(test)) before #[test]", &before_test);
    let after_test = inline_module(concat!(
        "    #[test]\n    /// still the same item\n    #[should_panic]\n    #",
        "[cfg(not(test))]\n    fn real_check() { assert!(false) }\n"
    ));
    assert_inline_test_disable_flagged("cfg(not(test)) after #[test] in the same attribute group", &after_test);
    let same_line = inline_module(concat!("    #", "[cfg(not(test))] #[tokio::test] async fn real_check() { assert!(false) }\n"));
    assert_inline_test_disable_flagged("cfg(not(test)) on the same line as #[tokio::test]", &same_line);
    let via_cfg_attr = inline_module(concat!("    #", "[cfg_attr(test, cfg(not(test)))]\n    #[test]\n    fn real_check() {}\n"));
    assert_inline_test_disable_flagged("cfg_attr(test, cfg(not(test))) on a test", &via_cfg_attr);

    // `not(test)` on ordinary items, next to tests, is what it is for.
    let legit = concat!(
        "#[cfg(not(test))]\n",
        "pub fn prod_only() {}\n",
        "#[cfg(not(test))]\n",
        "#[derive(Debug)]\n",
        "pub struct ProdOnly;\n",
        "#[cfg(test)]\n",
        "mod tests {\n",
        "    #[cfg(not(test))]\n",
        "    fn helper() {}\n",
        "\n",
        "    #[test]\n",
        "    fn real_check() {}\n",
        "    #[cfg(not(test))] fn other_helper() {}\n",
        "    #[tokio::test]\n",
        "    async fn second() {}\n",
        "}\n",
    );
    assert_eq!(count_skips_for("src/lib.rs", legit), 0, "cfg(not(test)) on non-test items must never count as a skip");
}
