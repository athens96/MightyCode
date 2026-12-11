//! MC-323: the marks the OS leaves on a file that came from outside the agent's tools: a download's (macOS quarantine, Windows
//! Zone.Identifier) or a screenshot's (macOS). The folder trigger takes such a file, made while one of the bot's tools ran, for
//! the person's. Other systems have none here.

use std::path::Path;

/// The macOS extended attributes of a download (browsers, AirDrop, Mail) and of a screenshot.
#[cfg(target_os = "macos")]
const MARKS: [&std::ffi::CStr; 2] = [c"com.apple.quarantine", c"com.apple.metadata:kMDItemIsScreenCapture"];

/// Whether the file at `path` (not followed) carries a download's or a screenshot's mark.
#[cfg(target_os = "macos")]
pub fn has_outside_origin_mark(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt as _;
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    MARKS.iter().any(|mark| {
        // SAFETY: NUL-terminated strings; a null buffer of size 0 asks only whether the attribute is there.
        unsafe { libc::getxattr(name.as_ptr(), mark.as_ptr(), std::ptr::null_mut(), 0, 0, libc::XATTR_NOFOLLOW) >= 0 }
    })
}

/// Whether the file at `path` carries a download's mark (its `Zone.Identifier` stream).
#[cfg(windows)]
pub fn has_outside_origin_mark(path: &Path) -> bool {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    std::fs::metadata(stream).is_ok()
}

/// No marks are read on this system.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn has_outside_origin_mark(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_file_has_no_mark_and_a_missing_one_neither() {
        let dir = std::env::temp_dir().join(format!("mighty-origin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("written.md");
        std::fs::write(&file, "the bot's file\n").unwrap();
        assert!(!has_outside_origin_mark(&file));
        assert!(!has_outside_origin_mark(&dir.join("missing.md")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A browser download carries the quarantine attribute; a screenshot its own.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_download_or_a_screenshot_is_marked() {
        let dir = std::env::temp_dir().join(format!("mighty-origin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, mark, value) in [
            ("download.pdf", c"com.apple.quarantine", &b"0083;675a1b2c;Safari;"[..]),
            ("Screenshot.png", c"com.apple.metadata:kMDItemIsScreenCapture", &b"1"[..]),
        ] {
            let path = dir.join(file);
            std::fs::write(&path, "content\n").unwrap();
            let name = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            // SAFETY: NUL-terminated strings and a buffer of `value.len()` bytes.
            let rc = unsafe { libc::setxattr(name.as_ptr(), mark.as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
            assert_eq!(rc, 0, "{file}: {}", std::io::Error::last_os_error());
            assert!(has_outside_origin_mark(&path), "{file}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Windows download carries its `Zone.Identifier` stream.
    #[test]
    #[cfg(windows)]
    fn a_download_is_marked() {
        let dir = std::env::temp_dir().join(format!("mighty-origin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("download.pdf");
        std::fs::write(&path, "content\n").unwrap();
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert!(has_outside_origin_mark(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
