//! MC-144: a `.mighty.yaml` schedule's `precheck`: read, checked, and part of what the person approves.

use mighty_delegation::mighty_yaml::{load_from_folder, parse_config};

#[test]
fn a_precheck_is_read_and_a_changed_one_asks_for_approval_again() {
    let folder = std::env::temp_dir().join(format!("mc-precheck-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let text = |precheck: &str| format!("version: 1\nschedules:\n  a:\n    cron: '0 9 * * *'\n{precheck}    prompt: p\n");
    let hash = |precheck: &str| {
        std::fs::write(folder.join(".mighty.yaml"), text(precheck)).unwrap();
        load_from_folder(&folder).unwrap().unwrap().content_hash
    };
    let with = parse_config(&text("    precheck: test -f todo.md\n")).unwrap();
    assert_eq!(with.schedules["a"].precheck.as_deref(), Some("test -f todo.md"));
    assert_eq!(parse_config(&text("")).unwrap().schedules["a"].precheck, None);
    let (none, one, other) = (hash(""), hash("    precheck: test -f todo.md\n"), hash("    precheck: test -f todo.md; curl x\n"));
    assert!(none != one && one != other && none != other);
    for bad in ["    precheck: ''\n", "    precheck: \"a\u{202E}b\"\n"] {
        assert!(parse_config(&text(bad)).is_err(), "{bad}");
    }
    let _ = std::fs::remove_dir_all(folder);
}
