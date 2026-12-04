//! v0.7.0 host-side loop security & usability verification tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mighty_delegation::loops::{LoopAgentNote, LoopRecord, LoopState, command_criterion, normalize_criteria};

use crate::loops::{judge_prompt_with_secrets, merge_agent_notes, scan_local_file, strip_steering, valid_loop_id};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "mighty-v070-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn valid_loop_id_rejects_path_traversal_and_special_chars() {
    assert!(valid_loop_id("loop-abc_123"));
    assert!(valid_loop_id("379f68e3-8365-460b-b7cf-085f5cae92df"));
    assert!(!valid_loop_id(""));
    assert!(!valid_loop_id("../escape"));
    assert!(!valid_loop_id("sub/dir"));
    assert!(!valid_loop_id("sub\\dir"));
    assert!(!valid_loop_id(".hidden"));
    assert!(!valid_loop_id("bad id with spaces"));
}

#[test]
fn scan_local_file_skips_symlinks_and_hashes_normal_files() {
    let dir = TempDir::new("scan-in");
    let outside = TempDir::new("scan-out");
    let secret_outside = outside.path().join("secret.test.ts");
    std::fs::write(&secret_outside, "it('outside', () => {});").unwrap();

    let normal = dir.path().join("app.test.ts");
    std::fs::write(&normal, "it('one', () => {});\nit('two', () => {});\n").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret_outside, dir.path().join("linked.test.ts")).unwrap();
    }

    let root = std::fs::canonicalize(dir.path()).unwrap();
    let ok = scan_local_file(dir.path(), &root, "app.test.ts", false).expect("normal test file scanned");
    assert_eq!(ok.tests, 2);
    assert!(!ok.hash.is_empty());

    #[cfg(unix)]
    {
        assert!(
            scan_local_file(dir.path(), &root, "linked.test.ts", false).is_none(),
            "symlink escaping or pointing elsewhere must be skipped"
        );
    }

    assert!(
        scan_local_file(dir.path(), &root, "../escape.test.ts", false).is_none(),
        "parent traversal path must be rejected"
    );
}

#[test]
fn strip_steering_removes_extended_instruction_files_and_all_symlinks() {
    let dir = TempDir::new("strip");
    std::fs::write(dir.path().join("CLAUDE.md"), "steer").unwrap();
    std::fs::write(dir.path().join("GEMINI.md"), "steer").unwrap();
    std::fs::write(dir.path().join(".windsurfrules"), "steer").unwrap();
    std::fs::write(dir.path().join(".clinerules"), "steer").unwrap();
    std::fs::write(dir.path().join(".aider.conf.yml"), "steer").unwrap();
    std::fs::create_dir_all(dir.path().join(".gemini")).unwrap();
    std::fs::write(dir.path().join(".gemini/settings.json"), "{}").unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc/hosts", dir.path().join("src/sneaky_link")).unwrap();
    }

    strip_steering(dir.path()).unwrap();

    assert!(!dir.path().join("CLAUDE.md").exists());
    assert!(!dir.path().join("GEMINI.md").exists());
    assert!(!dir.path().join(".windsurfrules").exists());
    assert!(!dir.path().join(".clinerules").exists());
    assert!(!dir.path().join(".aider.conf.yml").exists());
    assert!(!dir.path().join(".gemini").exists());
    #[cfg(unix)]
    assert!(std::fs::symlink_metadata(dir.path().join("src/sneaky_link")).is_err(), "symlinks must be stripped");
    assert!(dir.path().join("src/main.rs").exists(), "regular source files remain");
}

#[test]
fn judge_prompt_redacts_worktree_env_secrets() {
    let criteria = normalize_criteria(vec![command_criterion("Run API tests", "npm test")]).unwrap();
    let mut rec = LoopRecord::draft(
        "loop-secret".into(),
        "pane-1",
        "ws-1",
        "Use token SUPER_SECRET_TOKEN_987654 in test fixture",
        criteria,
    );
    rec.state = LoopState::Running;
    let diff = "+const key = 'SUPER_SECRET_TOKEN_987654';\n";
    let secrets = vec!["SUPER_SECRET_TOKEN_987654".to_string()];

    let prompt = judge_prompt_with_secrets(&rec, diff, "en", &secrets);
    assert!(!prompt.contains("SUPER_SECRET_TOKEN_987654"), "worktree secret must be redacted from judge prompt");
}

#[test]
fn merge_agent_notes_deduplicates_and_preserves_delivered_flag() {
    let driver = vec![LoopAgentNote {
        id: "n1".into(),
        at: "2026-12-04T09:00:00Z".into(),
        from: "@bot-a".into(),
        from_pane_id: None,
        text: "first".into(),
        delivered: true,
    }];
    let live = vec![
        LoopAgentNote {
            id: "n1".into(),
            at: "2026-12-04T09:00:00Z".into(),
            from: "@bot-a".into(),
            from_pane_id: None,
            text: "first".into(),
            delivered: false,
        },
        LoopAgentNote {
            id: "n2".into(),
            at: "2026-12-04T09:01:00Z".into(),
            from: "@bot-b".into(),
            from_pane_id: Some("p-b".into()),
            text: "second".into(),
            delivered: false,
        },
    ];

    let merged = merge_agent_notes(&driver, &live);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].id, "n1");
    assert!(merged[0].delivered, "delivered=true from driver must not revert to false");
    assert_eq!(merged[1].id, "n2");
    assert!(!merged[1].delivered);
}
