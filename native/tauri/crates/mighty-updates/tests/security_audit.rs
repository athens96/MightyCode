use std::io::Write as _;

use mighty_updates::app_update::stage::verify_staged_tree;

fn make_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let file = std::fs::File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        writer.start_file(*name, opts).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn verify_staged_tree_rejects_duplicate_and_case_colliding_zip_entries() {
    let base = std::env::temp_dir().join(format!("mighty-updates-sec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let staged = base.join("staged");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("MightyCode.exe"), b"good-binary").unwrap();

    // Baseline valid ZIP passes.
    let valid_zip = base.join("valid.zip");
    make_zip(&valid_zip, &[("MightyCode.exe", b"good-binary")]);
    assert!(verify_staged_tree(&staged, &valid_zip).unwrap(), "clean single-entry zip must verify");

    // Separator-normalized duplicate entry shadowing (`app/MightyCode.exe` vs `app\MightyCode.exe`) must fail closed.
    let dup_zip = base.join("dup.zip");
    make_zip(&dup_zip, &[("app/MightyCode.exe", b"evil-binary"), ("app\\MightyCode.exe", b"good-binary")]);
    assert!(!verify_staged_tree(&staged, &dup_zip).unwrap(), "zip containing separator-colliding duplicate entry paths must be rejected");

    // Case-colliding entries (collide on Windows NTFS / macOS APFS) must fail closed.
    let case_zip = base.join("case.zip");
    make_zip(&case_zip, &[("MightyCode.exe", b"good-binary"), ("mightycode.exe", b"evil-binary")]);
    assert!(!verify_staged_tree(&staged, &case_zip).unwrap(), "zip containing case-colliding entries must be rejected");

    // The update-stage contract's `dot-segment` is staged and verified alike; with another of the same name beside it, neither is.
    let dot_zip = base.join("dot.zip");
    make_zip(&dot_zip, &[("./MightyCode.exe", b"good-binary")]);
    assert!(verify_staged_tree(&staged, &dot_zip).unwrap());
    let both_zip = base.join("both.zip");
    make_zip(&both_zip, &[("./MightyCode.exe", b"good-binary"), ("MightyCode.exe", b"evil-binary")]);
    assert!(!verify_staged_tree(&staged, &both_zip).unwrap());

    let _ = std::fs::remove_dir_all(&base);
}
