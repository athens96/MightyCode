//! Mighty Code's core for the Rust host: the saved state's models, read and written exactly as C# `Wire.Json` does (`json.rs`,
//! `model.rs`, `graph.rs`, MightyCode.Core `Models.cs` and the records it holds), its normalize (`normalize.rs`, `StateStore.Normalize`),
//! its loading and saving (`store.rs`, `StateStore`), .NET's times (`time.rs`), the shared locale catalogues (`locale.rs`,
//! `Locale.cs`), the pane layout rules (`layout.rs`, `PaneLayout.cs`), the frame model the page draws (`shell.rs`,
//! MightyCode.WinUI `MainWindow.WebShell.Shell.cs`) and the workspace path rules every file reader shares (`workspace_files.rs`,
//! `WorkspaceFiles.cs`). No Tauri and no OS-specific code, so it builds and tests anywhere.

pub mod add_pane;
pub mod app_update_view;
pub mod attachment;
pub mod attention;
pub mod automation;
pub mod bot_doctor;
pub mod bot_memory;
pub mod bot_names;
pub mod bot_recipe;
pub mod bot_risk;
pub mod bot_skills;
pub mod bot_snapshot;
pub mod bot_spec;
pub mod browser_tab;
pub mod control;
pub mod daemon;
pub mod demo;
pub mod design_tokens;
pub mod graph;
pub mod help_site;
pub mod json;
pub mod layout;
pub mod locale;
pub mod model;
pub mod model_label;
pub mod normalize;
pub mod notifications;
pub mod permission;
pub mod rename;
pub mod rename_migration;
pub mod retention;
pub mod saved_prompts;
pub mod settings_sections;
pub mod settings_words;
pub mod shared_memory;
pub mod shell;
pub mod ssh;
pub mod store;
pub mod text_appearance;
pub mod time;
pub mod usage_ledger;
pub mod value_patch;
pub mod wire;
pub mod workspace_create;
pub mod workspace_files;

pub use json::Wire;
pub use model::AppSnapshot;
