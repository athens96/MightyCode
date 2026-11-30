use mighty_workmap::WorkMapTopic;
use mighty_workmap::summary::WorkMapSummaryStore;

#[test]
fn summary_store_skips_one_malformed_version_without_discarding_valid_ones() {
    let dir = std::env::temp_dir().join(format!("mighty-workmap-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let root = repo.to_string_lossy().to_string();

    let store = WorkMapSummaryStore::new(dir.join("store"));
    let topic = WorkMapTopic {
        title: "Fixes".into(),
        summary: "Valid summary".into(),
        lanes: vec!["mac".into()],
        commits: vec!["12345678".into()],
        requests: vec![],
    };
    store.write(&root, "v1.0.0", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &[topic]).unwrap();

    // Inject one malformed version entry alongside the valid v1.0.0 entry.
    let files: Vec<_> = std::fs::read_dir(dir.join("store")).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let path = files[0].path();
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    doc["versions"]["v0.9.0"] = serde_json::json!({
        "rangeEnd": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "topics": "not-an-array",
        "created": "2026-11-01T00:00:00Z"
    });
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();

    let read = store.read(&root);
    assert!(read.contains_key("v1.0.0"), "valid version must be preserved when another version fails to parse");
    assert!(!read.contains_key("v0.9.0"), "malformed version should be skipped");

    let _ = std::fs::remove_dir_all(&dir);
}
