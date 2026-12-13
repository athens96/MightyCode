//! MC-258: the app's own Claude marketplace registered and its plugins installed or updated at user scope, over a fake runner.

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use mighty_updates::plugins::bundled::{BundledMarketplace, BundledPlugin};
use mighty_updates::plugins::operations::ReaderFactory;
use mighty_updates::plugins::{ClaudePluginReader, PluginOperations, ProviderReader};
use mighty_updates::runner::CancellationToken;

fn market() -> BundledMarketplace {
    BundledMarketplace {
        name: "mightycode".into(),
        plugins: vec![BundledPlugin { name: "mighty-workflow".into(), version: "0.1.0".into() }],
    }
}

/// A runner answering the version and the two reads from `listing` / `markets`, every mutation with `mutation_exit`.
fn runner(listing: &str, markets: &str, mutation_exit: i32) -> Arc<FakeRunner> {
    let (listing, markets) = (listing.to_string(), markets.to_string());
    FakeRunner::new(move |_, args| {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        if a.contains(&"--help") {
            return ok("--json --available");
        }
        match a.as_slice() {
            ["--version"] => ok("2.1.271"),
            ["plugin", "list", ..] => ok(&listing),
            ["plugin", "marketplace", "list", ..] => ok(&markets),
            _ => {
                let mut result = ok("{\"outcome\":\"ok\"}")?;
                result.exit_code = mutation_exit;
                Ok(result)
            }
        }
    })
}

fn factory(runner: &Arc<FakeRunner>, home: &str) -> ReaderFactory {
    let (runner, home) = (runner.clone(), home.to_string());
    Arc::new(move |_| {
        let environment = std::collections::BTreeMap::from([("PATH".to_string(), home.clone())]);
        let (yes, also) = (Arc::new(|_: &str| true), Arc::new(|_: &str| true));
        ProviderReader::Claude(ClaudePluginReader::with_probes(runner.clone(), environment, yes, also))
    })
}

fn mutations(runner: &FakeRunner) -> Vec<String> {
    runner
        .args()
        .into_iter()
        .filter(|a| a.first().map(String::as_str) == Some("plugin") && !matches!(a.get(1).map(String::as_str), Some("list")))
        .filter(|a| !(a.get(1).map(String::as_str) == Some("marketplace") && a.get(2).map(String::as_str) == Some("list")))
        .map(|a| a.join(" "))
        .collect()
}

#[tokio::test]
async fn a_new_machine_gets_the_marketplace_added_and_the_plugin_installed() {
    korean();
    let home_dir = temp("bundled-new");
    let home = text(&home_dir);
    let runner = runner(r#"{"installed":[],"available":[]}"#, "[]", 0);
    let operations = PluginOperations::new(runner.clone());
    let result = operations
        .install_bundled(
            &workspace(&home),
            "/Applications/Data/claude-marketplace",
            &market(),
            &["mighty-workflow".to_string()],
            &CancellationToken::new(),
            Some(factory(&runner, &home)),
        )
        .await;
    assert_eq!(result.status, "succeeded", "{result:?}");
    assert_eq!(result.installed, ["mighty-workflow"]);
    assert_eq!(
        mutations(&runner),
        [
            "plugin marketplace add /Applications/Data/claude-marketplace --scope user",
            "plugin install mighty-workflow@mightycode --scope user --json",
        ]
    );
}

#[tokio::test]
async fn a_registered_marketplace_is_refreshed_and_an_installed_plugin_updated() {
    korean();
    let home_dir = temp("bundled-update");
    let home = text(&home_dir);
    let runner = runner(
        r#"{"installed":[{"id":"mighty-workflow@mightycode","scope":"user"}],"available":[]}"#,
        r#"[{"name":"mightycode","source":"directory","path":"/somewhere"}]"#,
        0,
    );
    let operations = PluginOperations::new(runner.clone());
    let result = operations
        .install_bundled(
            &workspace(&home),
            "/data/claude-marketplace",
            &market(),
            &["mighty-workflow".to_string()],
            &CancellationToken::new(),
            Some(factory(&runner, &home)),
        )
        .await;
    assert_eq!(result.status, "succeeded", "{result:?}");
    assert_eq!(
        mutations(&runner),
        ["plugin marketplace update mightycode", "plugin update mighty-workflow@mightycode --scope user --json"]
    );
}

#[tokio::test]
async fn a_failed_install_is_reported_and_a_missing_cli_is_skipped() {
    korean();
    let home_dir = temp("bundled-fail");
    let home = text(&home_dir);
    let runner = runner(r#"{"installed":[],"available":[]}"#, r#"[{"name":"mightycode","source":"directory"}]"#, 1);
    let operations = PluginOperations::new(runner.clone());
    let result = operations
        .install_bundled(
            &workspace(&home),
            "/data/claude-marketplace",
            &market(),
            &["mighty-workflow".to_string()],
            &CancellationToken::new(),
            Some(factory(&runner, &home)),
        )
        .await;
    assert_eq!(result.status, "failed");
    assert_eq!(result.failed, ["mighty-workflow"]);

    let empty_dir = temp("bundled-no-cli");
    let empty = text(&empty_dir);
    let none = FakeRunner::new(|_, _| ok(""));
    let missing: ReaderFactory = {
        let (none, empty) = (none.clone(), empty.clone());
        Arc::new(move |_| {
            let environment = std::collections::BTreeMap::from([("PATH".to_string(), empty.clone())]);
            let (no, yes) = (Arc::new(|_: &str| false), Arc::new(|_: &str| true));
            ProviderReader::Claude(ClaudePluginReader::with_probes(none.clone(), environment, no, yes))
        })
    };
    let skipped = PluginOperations::new(none.clone())
        .install_bundled(
            &workspace(&empty),
            "/data/m",
            &market(),
            &["mighty-workflow".to_string()],
            &CancellationToken::new(),
            Some(missing),
        )
        .await;
    assert_eq!(skipped.status, "skipped", "{skipped:?}");
    assert!(none.args().is_empty(), "no CLI, no call");
}

#[tokio::test]
async fn bad_names_never_reach_the_cli_and_a_second_operation_is_busy() {
    korean();
    let home_dir = temp("bundled-names");
    let home = text(&home_dir);
    let runner = runner(r#"{"installed":[],"available":[]}"#, "[]", 0);
    let operations = PluginOperations::new(runner.clone());
    let result = operations
        .install_bundled(
            &workspace(&home),
            "relative/path",
            &market(),
            &["mighty-workflow".to_string()],
            &CancellationToken::new(),
            Some(factory(&runner, &home)),
        )
        .await;
    assert_eq!(result.status, "failed");
    assert!(mutations(&runner).is_empty());

    let held = Arc::new(Mutex::new(operations.reserve()));
    let busy = operations
        .install_bundled(&workspace(&home), "/data/m", &market(), &[], &CancellationToken::new(), Some(factory(&runner, &home)))
        .await;
    assert_eq!(busy.status, "busy");
    drop(held);
}
