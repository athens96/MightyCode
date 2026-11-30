//! Regression tests for audit fixes in mighty-tools.

use mighty_tools::status_line::ansi::parse;

#[test]
fn ansi_parser_handles_non_sgr_csi_final_bytes_without_eating_visible_text() {
    let line = parse("\x1b[?25lmain branch\x1b[1G");
    let text: String = line.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(text, "main branch");
}
