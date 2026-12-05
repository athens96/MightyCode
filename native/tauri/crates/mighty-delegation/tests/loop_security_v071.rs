//! Security audit regression tests for v0.7.1 loop guard (MC-246):
//! 1. Multi-line disabled Rust attributes (`cfg(\n any()\n)`, inner `cfg(\n false\n)`, `cfg_attr(\n all(),\n ignore\n)`)
//! 2. Inline block-comment obfuscation inside Rust cfg/cfg_attr (`/*comment*/ any()`, `/*nested /* c */*/ false`)
//! 3. Zero false positives on legitimate multi-line Rust cfg attributes and string literals containing `/*`

use std::collections::BTreeMap;

use mighty_delegation::loops::{GuardBaseline, GuardFlag, count_skips_for, mark_counted};

#[test]
fn multiline_disabled_rust_attributes_cannot_evade_loop_guard() {
    let multiline_cfg_any = format!(
        "{open}\n    any()\n)]\nmod tests {{\n    #[test]\n    fn stays() {{}}\n}}\n",
        open = concat!("#", "[cfg("),
    );
    let multiline_inner_false = format!(
        "mod tests {{\n    {open}\n        // comment inside attr\n        false\n    )]\n    #[test]\n    fn stays() {{}}\n}}\n",
        open = concat!("#", "![cfg("),
    );
    let multiline_cfg_all_any = format!(
        "{open}\n    test,\n    any()\n))]\nmod tests {{}}\n",
        open = concat!("#", "[cfg(all("),
    );
    let multiline_cfg_attr_ignore = format!(
        "#[test]\n{open}\n    all(),\n    {ign}\n)]\nfn bypassed() {{}}\n",
        open = concat!("#", "[cfg_attr("),
        ign = "ignore",
    );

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
    assert!(
        guard.flags.contains(&GuardFlag::SkipAdded),
        "multiline cfg(any()) replacing cfg(test) must flag SkipAdded: {guard:?}"
    );
}

#[test]
fn inline_block_comment_obfuscation_inside_cfg_cannot_evade_loop_guard() {
    let commented_any = format!(
        "{open}/* keep */ any())]\nmod tests {{}}\n",
        open = concat!("#", "[cfg("),
    );
    let nested_comment_false = format!(
        "{open}/* outer /* inner */ still comment */ false)]\nmod tests {{}}\n",
        open = concat!("#", "[cfg("),
    );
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
