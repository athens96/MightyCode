use std::ffi::OsString;

use mighty_cli::{Route, route};

#[test]
fn inline_profile_flag_routes_to_cli() {
    let args = vec![OsString::from("--profile=/tmp/test-profile"), OsString::from("status")];
    assert_eq!(route(&args), Route::Cli);
}
