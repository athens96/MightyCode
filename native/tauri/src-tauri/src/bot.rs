//! MC-58: bots — an agent pane with a name (`@handle`) and standing instructions (`RunSession.bot`), called by that name from the
//! command line (`mighty agent send @reviewer …`), a schedule's heartbeat (`@reviewer` as the pane) and other agents (mighty-terminal's
//! `list_bots` and `ask_bot`). A bot stays an ordinary pane: its approvals, queue, phone and mirror work as they do for any pane.
//!
//! - [`open`]: the pane menu's 봇으로 만들기… / 봇 설정… sheet (handle and instructions; 봇 해제 when it is one).
//! - [`ask`]: one request to a bot by its handle, for an agent (the caller is never a bot, the bot is never the caller, the day's
//!   budget is respected); it queues when the bot is busy, as a typed request would.
//! - [`answer`]: where a bot is now and its last answer (redacted and capped), for the caller that waits.

use std::sync::Arc;

use mighty_core::bot_risk::EasyPermission;
use mighty_core::bot_spec::BotSpec;
use mighty_core::model::{BOT_INSTRUCTIONS_LIMIT, PaneBot, RequestSource, RequestSourceKind, RunSession};
use mighty_native::surface::{DialogButton, DialogResult, DialogSpec};
use mighty_native::ui::{Content, El, Local, Wrapping};
use serde_json::{Value, json};

use crate::host::{Host, Registry};
use crate::methods::text as arg;

/// The most of a bot's answer handed back to the agent that asked, in characters.
pub const ANSWER_LIMIT: usize = 12_000;

/// mighty-terminal's `list_bots`, `ask_bot` and `bot_answer` (agent_io.rs), for the agent in pane `caller`; `value` is the
/// arguments as the tool checked them (JSON).
pub async fn tool(host: &Arc<Host>, caller: &str, tool: &str, value: &str) -> Result<Value, String> {
    use mighty_delegation::agent_io::tools::{ASK_BOT, BOT_ANSWER, BOT_REPORT, CREATE_BOT, LIST_BOTS, UPDATE_BOT};
    // MC-73: a bot's report of what it just finished.
    if tool == BOT_REPORT {
        return Ok(crate::bot_report::file(host, caller, value));
    }
    // MC-65: a bot proposed by an agent waits for the person's approval sheet.
    // MC-446: a bot's one-time request of its own chat waits for the person's 이대로 시작 on its card there, not the sheet.
    if tool == UPDATE_BOT
        && let Some(answer) = crate::bot_once::propose(host, caller, value)
    {
        return Ok(answer);
    }
    if matches!(tool, CREATE_BOT | UPDATE_BOT) {
        let origin = {
            let view = host.view();
            let pane = view.snapshot.session(caller);
            let named = pane.and_then(|p| p.bot.as_ref()).map(|b| format!("@{}", b.handle));
            named.or_else(|| pane.map(|p| p.title().to_string())).unwrap_or_else(|| host.locale.get("bot.approve.anAgent"))
        };
        return Ok(match propose(host, value, tool == UPDATE_BOT, origin) {
            Ok(()) => json!({ "pending": true, "message": host.locale.get("bot.approve.pending") }),
            Err(words) => json!({ "refused": words }),
        });
    }
    let args: Value = serde_json::from_str(value).map_err(|_| "Unreadable arguments.".to_string())?;
    let bot = args.get("bot").and_then(Value::as_str).unwrap_or_default().to_string();
    // MC-293: `@name@computer` is a bot of a connected computer, asked there through the remote mirror.
    if matches!(tool, ASK_BOT | BOT_ANSWER) && mighty_remote::remote::mirror::desk::remote_address(&bot).is_some() {
        let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or_default();
        let wait = args.get("wait").and_then(Value::as_bool).unwrap_or(false);
        return Ok(crate::mirror::remote_bot_tool(host, &bot, tool == ASK_BOT, prompt, wait).await);
    }
    match tool {
        LIST_BOTS => Ok(json!({ "bots": list(host, caller) })),
        ASK_BOT => {
            let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or_default();
            // Resolve target pane id in its own scope so `host.view()`'s non-reentrant mutex guard is always dropped
            // before `must_ask`, `may_ask`, `caller_and_title`, or `post_agent_note` re-acquire `host.view()`.
            let target = bot_pane_id(host, &bot);
            // MC-144: a bot that may do more than the agent asking waits for the person's word (even when it runs a loop).
            if let Some(target_id) = target.as_deref().filter(|t| *t != caller && crate::bot_guard::must_ask(host, caller, t)) {
                // What would be refused anyway does not bother the person.
                let refused = match may_ask(host, caller, &bot) {
                    Err(refusal) => Some(refusal.words(host)),
                    Ok(_) => crate::bot_guard::ask_person(host, caller, target_id, shown(&bot).trim_start_matches('@'), prompt).err(),
                };
                return Ok(match refused {
                    Some(words) => json!({ "bot": shown(&bot), "refused": words }),
                    None => json!({ "bot": shown(&bot), "pending": true, "message": host.locale.get("bot.ask.approve.pending") }),
                });
            }
            // A bot currently running or paused in a loop must never receive `control_send` from another agent
            // (which would abort the loop as `stopReason: "person"`). Enforce `may_ask` first (budget, pause, asleep, no bot-chain),
            // then deliver the peer message safely as a non-authoritative loop status note and return the live structured status.
            if let Some(response) = route_ask_to_active_loop(
                &bot,
                || target.clone(),
                |pane| crate::loops::active_for_pane(host, pane).map(|r| r.id),
                || may_ask(host, caller, &bot).map(|_| ()).map_err(|r| r.words(host)),
                |pane, loop_id| {
                    let (caller_name, target_title) = caller_and_title(host, caller, pane);
                    let (updated, loop_status) =
                        crate::loops::post_agent_note(host, loop_id, &caller_name, Some(caller.to_string()), prompt)?;
                    Ok((updated.id, target_title, loop_status))
                },
            ) {
                return Ok(response);
            }
            // A refusal is an answer with its reason: a tool error reaches the agent only as the socket's one fixed sentence.
            let (pane, receipt, request) = match ask(host, caller, &bot, prompt).await {
                Ok(sent) => sent,
                Err(refusal) => return Ok(json!({ "bot": shown(&bot), "refused": refusal.words(host) })),
            };
            let title = host.view().snapshot.session(&pane).map(|p| p.title().to_string());
            // MC-444: the request's own id, for `bot_answer` to read this request's answer and no other's.
            let mut sent = json!({ "bot": shown(&bot), "pane": title, "sent": receipt, "next": "bot_answer" });
            if let Some(request) = request {
                sent["request"] = json!(request);
            }
            Ok(sent)
        }
        BOT_ANSWER => {
            let Some(pane) = bot_pane_id(host, &bot) else {
                return Ok(json!({ "bot": shown(&bot), "refused": AskRefusal::NoBot(shown(&bot)).words(host) }));
            };
            // MC-444: the request read: the one named (the asker's own, to this bot), else the asker's latest to this bot.
            let named = args.get("request").and_then(Value::as_str);
            let picked = pick_request(&lock(&REQUESTS), caller, &pane, named);
            let request = match picked {
                Ok(request) => request,
                Err(()) => {
                    let words = host.locale.get_with("bot.answer.unknownRequest", &[("request", named.unwrap_or_default())]);
                    return Ok(json!({ "bot": shown(&bot), "refused": words }));
                }
            };
            if args.get("wait").and_then(Value::as_bool).unwrap_or(false) {
                let until = tokio::time::Instant::now() + ANSWER_WAIT;
                while working(host, &pane, request.as_deref()) && tokio::time::Instant::now() < until {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            }
            let mut answer = match &request {
                Some(request) => answer_to(host, &pane, request).await,
                None => answer(host, &pane).await,
            };
            answer["bot"] = json!(shown(&bot));
            if let Some(loop_record) = crate::loops::latest_for_pane(host, &pane) {
                answer["loopStatus"] = crate::loops::status_for_agent(host, &loop_record);
            }
            Ok(answer)
        }
        _ => Err("Unknown agent tool.".into()),
    }
}

/// Looks up a bot's pane id while releasing `host.view()` before returning.
fn bot_pane_id(host: &Host, bot: &str) -> Option<String> {
    host.view().snapshot.bot_pane(bot).map(|p| p.id().to_string())
}

/// Routes an `ask_bot` request to an active loop as a non-interrupting status note instead of `control_send`.
/// Resolves `target_pane` in its own statement before running `lookup_active_loop`, `check_may_ask`, or `post_note`
/// so no non-reentrant view lock can ever remain held across downstream calls.
pub(crate) fn route_ask_to_active_loop(
    bot: &str,
    resolve_target: impl FnOnce() -> Option<String>,
    lookup_active_loop: impl FnOnce(&str) -> Option<String>,
    check_may_ask: impl FnOnce() -> Result<(), String>,
    post_note: impl FnOnce(&str, &str) -> Result<(String, Option<String>, Value), String>,
) -> Option<Value> {
    let target_pane = resolve_target()?;
    let loop_id = lookup_active_loop(&target_pane)?;
    if let Err(words) = check_may_ask() {
        return Some(json!({ "bot": shown(bot), "refused": words }));
    }
    Some(match post_note(&target_pane, &loop_id) {
        Ok((updated_id, target_title, loop_status)) => json!({
            "bot": shown(bot),
            "pane": target_title,
            "loopId": updated_id,
            "deliveredToLoop": true,
            "loopStatus": loop_status,
            "next": "bot_answer",
        }),
        Err(words) => json!({ "bot": shown(bot), "refused": words }),
    })
}

/// A name as the agent sees it: `@리뷰어` (as the bot's own name says it when there is one).
fn shown(handle: &str) -> String {
    format!("@{}", PaneBot::handle_of(handle).unwrap_or_else(|| handle.trim().trim_start_matches('@').to_string()))
}

mod thread;

pub fn register(methods: &mut Registry) {
    thread::register(methods);
    methods.add("botSleep", |host: Arc<Host>, args| async move {
        if let Some(id) = arg(&args, "paneId") {
            let on = args.get("asleep").and_then(Value::as_bool).unwrap_or(true);
            set_asleep(&host, id, on).await;
        }
        Ok(Value::Null)
    });
    methods.add("paneBot", |host: Arc<Host>, args| async move {
        if let Some(id) = arg(&args, "paneId") {
            open(&host, id.to_string());
        }
        Ok(Value::Null)
    });
    // MC-108: a workspace bot made an independent one (the 봇 tab's row menu).
    methods.add("botMakeIndependent", |host: Arc<Host>, args| async move {
        let Some(id) = arg(&args, "paneId").map(str::to_string) else { return Ok(Value::Null) };
        crate::frame::act(&host, make_independent(&host, &id)).await
    });
}

/// MC-108: makes the workspace bot on pane `id` an independent one: its pane moves to the bots' home and works on in the folder it
/// worked in (its workspace's), so its conversation, what it reads and its schedules and triggers (left in that workspace, whose
/// GitHub repository they watch) stay as they were; the 봇 tab then says it watches that workspace. A pane in a worktree of its own,
/// or of a remote or SSH workspace, stays.
pub async fn make_independent(host: &Arc<Host>, id: &str) -> Result<(), String> {
    let locale = host.locale;
    let folder = {
        let view = host.view();
        let Some(pane) = view.snapshot.session(id).filter(|p| p.bot.is_some() && p.mirror.is_none()) else { return Ok(()) };
        let Some(workspace) = view.snapshot.workspace(pane.workspace_id()) else { return Ok(()) };
        if workspace.is_bot_home() {
            return Ok(());
        }
        if workspace.remote.is_some() || workspace.ssh.is_some() {
            return Err(locale.get("bot.independent.notLocal"));
        }
        if pane.pane_worktree.is_some() {
            return Err(locale.get("bot.independent.worktree"));
        }
        pane.working_folder.clone().unwrap_or_else(|| workspace.path().to_string())
    };
    let home = home(host)?;
    let mut view = host.view();
    crate::composer::change(&mut view, id, |p| RunSession {
        workspace_id: Some(home.clone()),
        working_folder: Some(folder.clone()),
        ..p.clone()
    })?;
    let handle = view.snapshot.session(id).and_then(|p| p.bot.as_ref()).map(|b| b.handle.clone()).unwrap_or_default();
    drop(view);
    host.log.line(&format!("bot: @{handle} made independent, working in {folder}"));
    Ok(())
}

/// Why a handle cannot be saved on pane `id`: not a handle, or another pane's.
fn refusal(host: &Host, id: &str, handle: &str, instructions: &str) -> Option<String> {
    let locale = host.locale;
    let Some(handle) = PaneBot::handle_of(handle) else {
        return Some(locale.get("bot.error.handle"));
    };
    if instructions.trim().len() > BOT_INSTRUCTIONS_LIMIT {
        return Some(locale.get("bot.error.instructions"));
    }
    let view = host.view();
    view.snapshot.bot_pane(&handle).filter(|pane| pane.id() != id).map(|_| locale.get_with("bot.error.taken", &[("handle", &handle)]))
}

/// The pane menu's bot sheet: the name and the instructions; MC-64: the permission its runs take, its own daily budget, whether
/// it sleeps, and its schedules and triggers (일정·트리거 추가… saves and opens them in Settings with the form filled for it). An
/// agent pane of this computer only, never a delegated child.
pub fn open(host: &Arc<Host>, id: String) {
    let (pane, is_independent, labs_handoff_on) = {
        let view = host.view();
        let Some(pane) = view.snapshot.session(&id).cloned() else { return };
        let is_independent = view.snapshot.workspace(pane.workspace_id()).is_some_and(mighty_core::model::Workspace::is_bot_home);
        (pane, is_independent, view.snapshot.usage_limit_handoff_on())
    };
    if !can_be_bot(host, &pane) {
        return;
    }
    let locale = host.locale;
    let current = pane.bot.clone();
    let provider = pane.provider().to_string();
    let primary_provider =
        current.as_ref().and_then(|b| b.fallback_origin.as_ref()).map(|o| o.provider.as_str()).unwrap_or(&provider).to_string();
    let modes: Vec<&'static str> = mighty_core::normalize::permission_modes(&provider).to_vec();
    let mode_now = pane.settings.as_ref().map(|s| s.permission_mode.clone()).unwrap_or_else(|| "manual".into());
    let handle = Local::new(current.as_ref().map(|b| b.handle.clone()).unwrap_or_default());
    let instructions = Local::new(current.as_ref().and_then(|b| b.instructions.clone()).unwrap_or_default());
    let budget = Local::new(current.as_ref().and_then(|b| b.budget_per_day).map(|b| format!("{b:.2}")).unwrap_or_default());
    let asleep = Local::new(current.as_ref().is_some_and(PaneBot::is_asleep));
    let mode = Local::new(modes.iter().position(|m| *m == mode_now).unwrap_or(0));
    // MC-176: three easy permission presets, with detailed CLI modes behind an advanced toggle.
    // Only the presets this agent has a mode for (no FreeConfirm where its only wider mode asks nothing).
    let offered = EasyPermission::offered(&provider);
    let initial_preset = EasyPermission::from_mode(&provider, &mode_now);
    let preset_index = Local::new(initial_preset.and_then(|p| offered.iter().position(|e| *e == p)).unwrap_or(offered.len()));
    let show_advanced_perm = Local::new(initial_preset.is_none());
    let preset_words: Vec<String> = offered
        .iter()
        .map(|p| format!("{} — {}", locale.get(p.label_key()), locale.get(p.hint_key())))
        .chain(std::iter::once(locale.get("bot.permission.preset.custom")))
        .collect();
    let preset_mode_indices: Vec<usize> = offered
        .iter()
        .map(|p| {
            let target = p.mode_for(&provider);
            modes.iter().position(|m| Some(*m) == target).unwrap_or(0)
        })
        .collect();
    let show_fallback = is_independent && labs_handoff_on && mighty_core::model::USAGE_LIMIT_PROVIDERS.contains(&primary_provider.as_str());
    let saved_fallback = current.as_ref().and_then(|b| b.usage_limit_fallback.clone());
    let mut fallback_values: Vec<String> = vec![String::new(), "auto".to_string()];
    let mut fallback_labels: Vec<String> = vec![locale.get("bot.dialog.fallbackOff"), locale.get("bot.dialog.fallbackAuto")];
    if show_fallback {
        let statuses = crate::accounts::statuses(host);
        for &cand in &mighty_core::model::USAGE_LIMIT_PROVIDERS {
            if cand == primary_provider {
                continue;
            }
            let ready = statuses
                .iter()
                .find(|s| s.provider == cand)
                .is_some_and(|s| s.installed && mighty_accounts::terminal::terminal_login::signed_in(s));
            if ready || saved_fallback.as_deref() == Some(cand) {
                fallback_values.push(cand.to_string());
                fallback_labels.push(mighty_core::model_label::provider_label(cand).to_string());
            }
        }
    }
    let fallback_initial = saved_fallback.as_deref().and_then(|saved| fallback_values.iter().position(|v| v == saved)).unwrap_or(0);
    let fallback_choice = Local::new(fallback_initial);
    let active_fallback_note = current.as_ref().and_then(|b| b.fallback_origin.as_ref()).map(|origin| {
        let orig_name = mighty_core::model_label::provider_label(&origin.provider);
        match origin.resets_at.as_deref().filter(|r| !r.is_empty()) {
            Some(reset) => locale.get_with("bot.dialog.fallbackActiveWithReset", &[("agent", orig_name), ("reset", reset)]),
            None => locale.get_with("bot.dialog.fallbackActive", &[("agent", orig_name)]),
        }
    });
    let note = Local::new(String::new());
    // MC-140: the notes it keeps between its conversations, as they were when the sheet opened.
    let memory_was = crate::bot_memory::notes(host, &id).text();
    // MC-184: where USER.md, the tidy and the search are (the 기억 관리 panel), and that a tidy is offered past its line count.
    let memory_count = crate::bot_memory::notes(host, &id).list().len();
    let memory_more = if memory_count > mighty_core::bot_memory::TIDY_AT {
        locale.get_with("bot.dialog.memoryTidyHint", &[("count", &memory_count.to_string()), ("menu", &locale.get("bot.memory.menu"))])
    } else {
        locale.get_with("bot.dialog.memoryMore", &[("menu", &locale.get("bot.memory.menu"))])
    };
    let memory = Local::new(memory_was.clone());
    let memory_field = memory.clone();
    let jobs_lines = current.as_ref().map(|b| job_lines(host, &b.handle)).unwrap_or_default();
    let (handle_field, instructions_field, note_text) = (handle.clone(), instructions.clone(), note.clone());
    let (budget_field, asleep_field, mode_field, fallback_field) = (budget.clone(), asleep.clone(), mode.clone(), fallback_choice.clone());
    let (preset_field, advanced_perm_field) = (preset_index.clone(), show_advanced_perm.clone());
    let mode_words: Vec<String> = modes.iter().map(|m| mighty_composer::runtime::permission_label(&provider, m, &locale)).collect();
    let modes_for_sync = modes.clone();
    let provider_for_sync = provider.clone();
    let fallback_words = fallback_labels.clone();
    let edit_by_words_host = host.clone();
    let edit_by_words_pane = id.clone();
    let edit_by_words_handle = handle.clone();
    let edit_by_words_note = note.clone();
    let title = locale.get("bot.dialog.titleEdit");
    let mut spec = DialogSpec::new(title, move |_| {
        let wrapped = |words: String| {
            let mut block = El::text_block(words);
            if let Some(text) = block.text_mut() {
                text.wrapping = Wrapping::Wrap;
            }
            block
        };
        let into_handle = handle_field.clone();
        let into_instructions = instructions_field.clone();
        let into_budget = budget_field.clone();
        let into_asleep = asleep_field.clone();
        let into_mode = mode_field.clone();
        let into_preset = preset_field.clone();
        let into_preset_mode = mode_field.clone();
        let into_advanced_perm = advanced_perm_field.clone();
        let into_mode_preset = preset_field.clone();
        let preset_targets = preset_mode_indices.clone();
        let sync_modes = modes_for_sync.clone();
        let sync_provider = provider_for_sync.clone();
        let sync_offered = offered.clone();
        let into_fallback = fallback_field.clone();
        let name = El::text_box(handle_field.get())
            .header(locale.get("bot.dialog.handle"))
            .placeholder(locale.get("bot.dialog.handleHint"))
            .on_text(move |words| into_handle.set(words));
        let words = El::text_box(instructions_field.get())
            .multiline()
            .header(locale.get("bot.dialog.instructions"))
            .placeholder(locale.get("bot.dialog.instructionsHint"))
            .on_text(move |words| into_instructions.set(words));
        let into_memory = memory_field.clone();
        let kept = El::text_box(memory_field.get())
            .multiline()
            .header(locale.get("bot.dialog.memory"))
            .placeholder(locale.get("bot.dialog.memoryHint"))
            .on_text(move |words| into_memory.set(words));
        let easy_permission = El::combo_box(preset_field.get() as i32, preset_words.iter().map(|w| w.clone().into()).collect())
            .named(locale.get("bot.dialog.permission"))
            .aid("bot-dialog-permission-preset")
            .on_select(move |i| {
                let idx = usize::try_from(i).unwrap_or(0);
                into_preset.set(idx);
                if let Some(&target_mode) = preset_targets.get(idx) {
                    into_preset_mode.set(target_mode);
                }
            });
        let advanced_toggle = El::check_box(advanced_perm_field.get(), locale.get("bot.permission.advancedToggle"))
            .aid("bot-dialog-permission-advanced-toggle")
            .on_toggle(move |on| into_advanced_perm.set(on));
        let permission = El::combo_box(mode_field.get() as i32, mode_words.iter().map(|w| w.clone().into()).collect())
            .named(locale.get("bot.permission.advancedLabel"))
            .aid("bot-dialog-permission-mode")
            .on_select(move |i| {
                let idx = usize::try_from(i).unwrap_or(0);
                into_mode.set(idx);
                let matched = sync_modes
                    .get(idx)
                    .and_then(|m| EasyPermission::from_mode(&sync_provider, m))
                    .and_then(|p| sync_offered.iter().position(|e| *e == p))
                    .unwrap_or(sync_offered.len());
                into_mode_preset.set(matched);
            });
        let money = El::text_box(budget_field.get())
            .header(locale.get("bot.dialog.budget"))
            .placeholder(locale.get("bot.dialog.budgetHint"))
            .on_text(move |words| into_budget.set(words));
        let sleep = El::check_box(asleep_field.get(), locale.get("bot.dialog.asleep")).on_toggle(move |on| into_asleep.set(on));
        let mut parts = vec![
            wrapped(locale.get("bot.dialog.message")),
            name,
            words,
            kept,
            wrapped(memory_more.clone()),
            wrapped(locale.get("bot.dialog.permission")),
            easy_permission,
            advanced_toggle,
        ];
        if advanced_perm_field.get() {
            parts.push(permission);
        }
        if show_fallback {
            let fallback_combo = El::combo_box(fallback_field.get() as i32, fallback_words.iter().map(|w| w.clone().into()).collect())
                .named(locale.get("bot.dialog.usageLimitFallback"))
                .aid("bot-dialog-usage-limit-fallback")
                .on_select(move |i| into_fallback.set(usize::try_from(i).unwrap_or(0)));
            parts.push(wrapped(locale.get("bot.dialog.usageLimitFallback")));
            parts.push(fallback_combo);
            if let Some(status) = &active_fallback_note {
                parts.push(wrapped(status.clone()));
            }
        }
        let fill_host = edit_by_words_host.clone();
        let fill_pane = edit_by_words_pane.clone();
        let fill_handle = edit_by_words_handle.clone();
        let fill_note = edit_by_words_note.clone();
        let edit_by_words = El::button(locale.get("bot.editByWords.button")).aid("bot-dialog-edit-by-words").on_click(move || {
            let current_name = fill_handle.get().trim().trim_start_matches('@').to_string();
            let shown = if current_name.is_empty() { "bot".to_string() } else { current_name };
            let prompt = locale.get_with("bot.editByWords.prompt", &[("handle", &shown)]);
            let payload = json!({ "kind": "fill", "paneId": fill_pane, "text": prompt }).to_string();
            {
                let mut view = fill_host.view();
                let _ = crate::frame::activate_pane(&mut view, &fill_pane);
                fill_host.push(&view, "fill", payload);
            }
            fill_note.set(locale.get("bot.editByWords.filled"));
        });
        parts.extend([money, sleep, wrapped(locale.get("bot.dialog.jobs")), edit_by_words]);
        if jobs_lines.is_empty() {
            parts.push(wrapped(locale.get("bot.dialog.noJobs")));
        }
        parts.extend(jobs_lines.iter().map(|line| wrapped(line.clone())));
        parts.push(wrapped(note_text.get()));
        Content::El(Box::new(El::stack(false, mighty_core::design_tokens::metrics::SPACING_SM, parts)))
    })
    .styled(None, None);
    spec.primary = Some(DialogButton::new(locale.get("bot.dialog.save")));
    spec.secondary = Some(DialogButton::new(locale.get("bot.dialog.addJob")));
    spec.close = Some(locale.get("bot.dialog.cancel"));
    let (checked_handle, checked_instructions, checked_budget, checker, pane_id) =
        (handle.clone(), instructions.clone(), budget.clone(), host.clone(), id.clone());
    spec.accept = Some(Box::new(move |answer| {
        if answer == DialogResult::None {
            return true;
        }
        let refused = refusal(&checker, &pane_id, checked_handle.get().trim(), &checked_instructions.get())
            .or_else(|| budget_of(&checked_budget.get()).err().map(|_| checker.locale.get("bot.error.budget")));
        match refused {
            Some(words) => {
                note.set(words);
                false
            }
            None => true,
        }
    }));
    let host = host.clone();
    tauri::async_runtime::spawn(async move {
        let answer = crate::native::show_dialog(&host, spec).await;
        if answer == DialogResult::None {
            return;
        }
        let Some(name) = PaneBot::handle_of(&handle.get()) else { return };
        if refusal(&host, &id, &name, &instructions.get()).is_some() {
            return;
        }
        let Ok(budget_per_day) = budget_of(&budget.get()) else { return };
        // MC-140: only an edit replaces the notes (the bot may have kept one while the sheet was open).
        if memory.get() != memory_was {
            crate::bot_memory::replace(&host, &id, &memory.get());
        }
        let chosen_fallback = if show_fallback {
            fallback_values.get(fallback_choice.get()).filter(|v| !v.is_empty()).cloned()
        } else {
            saved_fallback.clone()
        };
        let words = instructions.get().trim().to_string();
        let chosen = PaneBot {
            handle: name.clone(),
            instructions: (!words.is_empty()).then_some(words),
            auto: Some(false),
            asleep: asleep.get().then_some(true),
            budget_per_day,
            usage_limit_fallback: chosen_fallback,
            fallback_origin: None,
        };
        let permission = modes.get(mode.get()).map(|m| m.to_string());
        let old = current.as_ref().map(|b| b.handle.clone());
        let workspace = pane.workspace_id().to_string();
        let _ = crate::frame::act(&host, async {
            let mut view = host.view();
            // MC-61: a name the user kept stays the app's (it may be named again only if it never was marked); any other is theirs.
            crate::composer::change(&mut view, &id, |pane| {
                let kept = pane.bot.as_ref().filter(|old| PaneBot::key(&old.handle) == PaneBot::key(&chosen.handle));
                let auto = if kept.is_some_and(|old| old.auto == Some(true)) { Some(true) } else { Some(false) };
                let fallback_origin = pane.bot.as_ref().and_then(|old| old.fallback_origin.clone());
                let mut settings = pane.settings.clone().unwrap_or_default();
                if let Some(permission) = &permission {
                    settings.permission_mode = permission.clone();
                }
                RunSession { bot: Some(PaneBot { auto, fallback_origin, ..chosen.clone() }), settings: Some(settings), ..pane.clone() }
            })
        })
        .await;
        // MC-64: the jobs sent to the bot follow its new name.
        if let Some(old) = old.filter(|old| PaneBot::key(old) != PaneBot::key(&name)) {
            crate::automation::rename_bot(&host, &old, &name);
        }
        if answer == DialogResult::Secondary {
            crate::settings::jobs::preset_for_bot(&host, &workspace, &name, &provider, "schedule");
        }
    });
}

/// MC-64: a daily budget as typed: none when empty, else a positive number of dollars (a `$` and spaces aside).
fn budget_of(text: &str) -> Result<Option<f64>, ()> {
    let text = text.trim().trim_start_matches('$').trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 => Ok(Some(value)),
        _ => Err(()),
    }
}

/// MC-64: the sheet's lines of the bot's schedules and triggers: name, kind, when, the next fire or why it does not run.
fn job_lines(host: &Host, handle: &str) -> Vec<String> {
    let locale = host.locale;
    let next = crate::automation::next_fires();
    let paused = crate::automation::paused();
    crate::automation::jobs_of_bot(handle)
        .iter()
        .map(|job| {
            let what = match &job.item {
                crate::automation::Item::Schedule(s) => s.when().to_string(),
                crate::automation::Item::Trigger(t) => crate::automation::trigger_spec_words(&locale, t),
            };
            let mut line = format!("• {} · {} · {what}", job.name(), crate::automation::kind_word(&locale, job.kind()));
            // MC-144: why it does not run, 모두 멈춤 too.
            if let Some(held) = crate::automation::held_words(&locale, job, paused) {
                line.push_str(&format!(" · {held}"));
            } else if let Some(at) = next.get(&job.key) {
                let at = at.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string();
                line.push_str(&format!(" · {}", locale.get_with("automation.jobs.next", &[("at", &at)])));
            }
            line
        })
        .collect()
}

/// MC-64: the sidebar's 재우기 / 깨우기 on a bot (and `mighty bot pause|resume`).
pub async fn set_asleep(host: &Arc<Host>, id: &str, on: bool) {
    let _ = crate::frame::act(host, async {
        let mut view = host.view();
        crate::composer::change(&mut view, id, |pane| match &pane.bot {
            Some(bot) => RunSession { bot: Some(PaneBot { asleep: on.then_some(true), ..bot.clone() }), ..pane.clone() },
            None => pane.clone(),
        })
    })
    .await;
    // MC-178: stop local folder/web watchers when a bot sleeps, and restart them when it wakes.
    crate::automation::triggers::sync(host).await;
}

/// Whether `pane` may be a bot: an agent pane of a workspace on this computer (or reached over SSH), not a delegated child, not a
/// mirror's.
pub fn can_be_bot(host: &Host, pane: &RunSession) -> bool {
    let view = host.view();
    let remote = view.snapshot.workspace(pane.workspace_id()).is_some_and(|w| w.remote.is_some());
    pane.kind() == "claude" && pane.parent_session_id.is_none() && pane.mirror.is_none() && !remote
}

/// What [`ask`] refuses, in the caller's words.
#[derive(Debug, PartialEq)]
pub enum AskRefusal {
    /// No pane is that bot.
    NoBot(String),
    /// A bot asked: bots do not call bots (one level only).
    FromBot,
    /// The bot asked itself.
    ItSelf,
    /// The send failed (the queue full, the pane gone).
    Failed(String),
}

impl AskRefusal {
    pub fn words(&self, host: &Host) -> String {
        let locale = host.locale;
        match self {
            AskRefusal::NoBot(handle) => locale.get_with("bot.ask.noBot", &[("handle", handle.trim_start_matches('@'))]),
            AskRefusal::FromBot => locale.get("bot.ask.fromBot"),
            AskRefusal::ItSelf => locale.get("bot.ask.itself"),
            AskRefusal::Failed(words) => words.clone(),
        }
    }
}

/// The handles of the bots another pane may ask (never the caller itself), with each one's pane title and state.
pub fn list(host: &Host, caller: &str) -> Vec<Value> {
    let rows: Vec<(String, String, Value)> = {
        let view = host.view();
        view.snapshot
            .bots()
            .filter(|pane| pane.id() != caller)
            .filter_map(|pane| {
                let bot = pane.bot.as_ref()?;
                let workspace = view.snapshot.workspace(pane.workspace_id()).map(|w| w.name().to_string());
                Some((
                    pane.id().to_string(),
                    bot.handle.clone(),
                    json!({
                        "bot": format!("@{}", bot.handle),
                        "title": pane.title(),
                        "workspace": workspace,
                        "status": pane.status(),
                        "about": bot.instructions.as_deref().map(|t| first_line(t, 160)),
                        "agent": pane.provider(),
                        "asleep": bot.is_asleep(),
                    }),
                ))
            })
            .collect()
    };
    // MC-64: each bot's schedules and triggers, and its next run; plus loop status when the bot owns a loop.
    rows.into_iter()
        .map(|(pane_id, handle, mut row)| {
            row["jobs"] = json!(crate::automation::jobs_of_bot(&handle).iter().map(|j| j.name().to_string()).collect::<Vec<_>>());
            row["nextRun"] = json!(crate::automation::next_fire_of_bot(&handle).map(|at| at.to_rfc3339()));
            if let Some(loop_record) = crate::loops::latest_for_pane(host, &pane_id) {
                row["loop"] = crate::loops::status_for_agent(host, &loop_record);
            }
            row
        })
        .chain(crate::mirror::remote_bot_rows())
        .collect()
}

/// MC-293: `ask_bot` from a connected computer (the remote mirror's `bots/ask`, which only answers while this computer allows full
/// access): asked as another agent here asks it (the bot's budget, sleep and 모두 멈춤 hold; a bot in a loop takes it as a note), the
/// person's approval (`bot_guard`) aside, since the computer asking already has full access here. The answer `ask_bot` gives.
pub async fn ask_from_remote(host: &Arc<Host>, handle: &str, prompt: &str) -> Value {
    match ask(host, mighty_remote::remote::mirror::desktop_host::DEVICE, handle, prompt).await {
        Ok((pane, receipt, request)) => {
            let title = host.view().snapshot.session(&pane).map(|p| p.title().to_string());
            let mut sent = json!({ "bot": shown(handle), "pane": title, "sent": receipt, "next": "bot_answer" });
            if let Some(request) = request {
                sent["request"] = json!(request);
            }
            sent
        }
        Err(refusal) => json!({ "bot": shown(handle), "refused": refusal.words(host) }),
    }
}

/// MC-293: what a remote bot said after its last request, from its host pane's entries (the same words [`answer`] hands back).
pub(crate) fn remote_answer(logs: &[mighty_core::model::LogEntry]) -> (String, bool) {
    let words = crate::git_workbench::redact_secret_text(&answer_of(logs));
    let cut = words.chars().count() > ANSWER_LIMIT;
    (words.chars().take(ANSWER_LIMIT).collect(), cut)
}

fn first_line(text: &str, limit: usize) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(limit).collect()
}

fn caller_and_title(host: &Host, caller: &str, target_pane: &str) -> (String, Option<String>) {
    let view = host.view();
    let from = view
        .snapshot
        .session(caller)
        .map(|p| p.bot.as_ref().map(|b| format!("@{}", b.handle)).unwrap_or_else(|| p.title().to_string()))
        .unwrap_or_else(|| "agent".to_string());
    let title = view.snapshot.session(target_pane).map(|p| p.title().to_string());
    (from, title)
}

/// Sends `prompt` to the bot `handle` names, for the agent in pane `caller`: refused when the caller is a bot, when it is the bot,
/// when no pane is that bot and when the day's budget is spent; queued when the bot is busy. The bot's own permission mode and
/// settings run the request (the caller widens nothing). The bot's pane id, the send's outcome and (MC-444) the request's own id
/// (none for a note to a loop) on success.
pub async fn ask(host: &Arc<Host>, caller: &str, handle: &str, prompt: &str) -> Result<(String, String, Option<String>), AskRefusal> {
    let pane = may_ask(host, caller, handle)?;
    // Even after human approval via `bot_guard`, never call `control_send` on an active loop pane (which would kill the loop).
    if let Some(active_loop) = crate::loops::active_for_pane(host, &pane) {
        let (caller_name, _) = caller_and_title(host, caller, &pane);
        crate::loops::post_agent_note(host, &active_loop.id, &caller_name, Some(caller.to_string()), prompt).map_err(AskRefusal::Failed)?;
        return Ok((pane, "loop-note".to_string(), None));
    }
    // MC-444: the pane's newest request before this one, so this one's turn is told from those before it.
    let after = host.view().snapshot.session(&pane).and_then(|p| latest_request_id(p.logs())).map(str::to_string);
    let source = RequestSource::named(RequestSourceKind::Agent, &caller_and_title(host, caller, &pane).0);
    let receipt = crate::phone::control_send_receipt(host, &pane, prompt, source).await.map_err(|(_, words)| AskRefusal::Failed(words))?;
    lock(&ASKED).insert(pane.clone(), prompt.trim().to_string());
    // The words it waits as in the queue (wrapped for the bot's "send to" choice), else as sent.
    let words = receipt
        .queue_item
        .as_deref()
        .and_then(|item| host.view().panes.get(&pane).and_then(|ui| ui.queue.items().iter().find(|q| q.id == item).map(|q| q.text.clone())))
        .unwrap_or_else(|| prompt.to_string());
    let request = BotRequest {
        id: mighty_core::wire::new_id(),
        caller: caller.to_string(),
        pane: pane.clone(),
        entry: receipt.entry_id.clone(),
        item: receipt.queue_item.clone(),
        words: words.trim().to_string(),
        after,
    };
    let id = request.id.clone();
    remember(&mut lock(&REQUESTS), request);
    Ok((pane, receipt.outcome, Some(id)))
}

// ── MC-444: each request's own answer ─────────────────────────────────────────────────────────────────────────────────────────

/// One request an agent sent a bot: who asked, which bot pane, and how its turn there is found (the user entry it started as, or
/// the queue item it waits as, with the pane's newest request before it).
#[derive(Debug, Clone, PartialEq)]
struct BotRequest {
    /// The id handed to the asker (`ask_bot`'s `request`).
    id: String,
    caller: String,
    pane: String,
    entry: Option<String>,
    item: Option<String>,
    words: String,
    after: Option<String>,
}

/// The most requests remembered; the oldest go first.
const REQUESTS_KEPT: usize = 256;

static REQUESTS: std::sync::LazyLock<std::sync::Mutex<Vec<BotRequest>>> = std::sync::LazyLock::new(Default::default);

fn remember(requests: &mut Vec<BotRequest>, request: BotRequest) {
    requests.push(request);
    if requests.len() > REQUESTS_KEPT {
        let over = requests.len() - REQUESTS_KEPT;
        requests.drain(..over);
    }
}

/// The request `bot_answer` reads: the one `named` (only the asker's own, to this bot pane: Err otherwise), else the asker's latest
/// to this bot pane; None when it asked this bot nothing the app remembers (its last answer, as before).
fn pick_request(requests: &[BotRequest], caller: &str, pane: &str, named: Option<&str>) -> Result<Option<String>, ()> {
    let mine = |r: &&BotRequest| r.caller == caller && r.pane == pane;
    match named.map(str::trim).filter(|n| !n.is_empty()) {
        Some(named) => requests.iter().filter(mine).find(|r| r.id == named).map(|r| Some(r.id.clone())).ok_or(()),
        None => Ok(requests.iter().rev().find(mine).map(|r| r.id.clone())),
    }
}

/// Where a request's turn is in its bot pane's transcript.
#[derive(Debug, Clone, PartialEq)]
enum Turn {
    /// It still waits in the bot's queue.
    Queued,
    /// The app cannot tell which turn is this request's (taken out of the queue, the conversation cleared, or two of the same words):
    /// no answer is guessed.
    Unconfirmed,
    /// Its user entry `entry` at `from`, its turn up to `to` (the next request's user entry, or the end); `latest` when no request
    /// came after it.
    Found { entry: String, from: usize, to: usize, latest: bool },
}

fn locate(logs: &[mighty_core::model::LogEntry], entry: &str) -> Option<Turn> {
    let from = logs.iter().position(|e| e.kind() == "user" && e.id() == entry)?;
    let to = logs[from + 1..].iter().position(|e| e.kind() == "user").map_or(logs.len(), |at| from + 1 + at);
    Some(Turn::Found { entry: entry.to_string(), from, to, latest: to == logs.len() })
}

/// The turn of `request` in its pane's `logs`: by the user entry it started as (or its queue item became, `item_entry`); while its
/// queue item is still `queued`, Queued; a queue item that left the queue without starting (`item_started` false: taken out) has no
/// turn, so a later request of the same words is never its; else the one request after its newest-before of its words that no other
/// request holds (`claimed`), and only when exactly one is.
fn turn_of(
    request: &BotRequest,
    logs: &[mighty_core::model::LogEntry],
    queued: bool,
    item_entry: Option<&str>,
    item_started: bool,
    claimed: &[String],
) -> Turn {
    if let Some(entry) = request.entry.as_deref().or(item_entry) {
        return locate(logs, entry).unwrap_or(Turn::Unconfirmed);
    }
    if queued {
        return Turn::Queued;
    }
    if request.item.is_some() && !item_started {
        return Turn::Unconfirmed;
    }
    let start = match request.after.as_deref() {
        Some(after) => match logs.iter().position(|e| e.kind() == "user" && e.id() == after) {
            Some(at) => at + 1,
            None => return Turn::Unconfirmed,
        },
        None => 0,
    };
    let mut same =
        logs[start..].iter().filter(|e| e.kind() == "user" && e.text().trim() == request.words && !claimed.iter().any(|c| c == e.id()));
    match (same.next(), same.next()) {
        (Some(only), None) => locate(logs, only.id()).unwrap_or(Turn::Unconfirmed),
        _ => Turn::Unconfirmed,
    }
}

/// The turn of the remembered request `id` in pane `pane` now (a turn found by its words is kept as the request's from then on).
fn turn_now(host: &Host, pane: &str, id: &str) -> Option<Turn> {
    let (request, claimed) = {
        let requests = lock(&REQUESTS);
        let request = requests.iter().find(|r| r.id == id)?.clone();
        let claimed: Vec<String> = requests.iter().filter(|r| r.pane == pane && r.id != id).filter_map(|r| r.entry.clone()).collect();
        (request, claimed)
    };
    let item_entry = request.item.as_deref().and_then(|item| crate::send_dedupe::entry_of_item(pane, item));
    let item_started = request.item.as_deref().is_some_and(|item| crate::send_dedupe::item_has_started(pane, item));
    let turn = {
        let view = host.view();
        let queued = request
            .item
            .as_deref()
            .is_some_and(|item| view.panes.get(pane).is_some_and(|ui| ui.queue.items().iter().any(|q| q.id == item)));
        let session = view.snapshot.session(pane)?;
        turn_of(&request, session.logs(), queued, item_entry.as_deref(), item_started, &claimed)
    };
    if let Turn::Found { entry, .. } = &turn
        && request.entry.is_none()
        && let Some(kept) = lock(&REQUESTS).iter_mut().find(|r| r.id == id)
    {
        kept.entry = Some(entry.clone());
    }
    Some(turn)
}

/// Whether `bot_answer {wait: true}` should wait on: the request waits in the queue, or its turn is the one running now (without a
/// request: the bot is running, as before).
fn working(host: &Host, pane: &str, request: Option<&str>) -> bool {
    let running = || state(host, pane) == Some("running");
    match request.and_then(|id| turn_now(host, pane, id)) {
        None => running(),
        Some(Turn::Queued) => state(host, pane).is_some(),
        Some(Turn::Found { latest, .. }) => latest && running(),
        Some(Turn::Unconfirmed) => false,
    }
}

/// MC-444: [`answer`] for the request `id` alone: its own turn's answer, never an earlier or later request's; `queued` while it
/// waits, `unconfirmed` (no answer) when the app cannot tell its turn; a request that a later one followed is `done`.
async fn answer_to(host: &Arc<Host>, pane: &str, id: &str) -> Value {
    let Some(status) = state(host, pane) else { return json!({ "status": "gone", "request": id }) };
    let loader = host.clone();
    let loading = pane.to_string();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::bodies::ensure(&loader, &[loading.as_str()])).await;
    let Some(turn) = turn_now(host, pane, id) else { return json!({ "status": "gone", "request": id }) };
    let locale = host.locale;
    let (status, words, cost) = match turn {
        Turn::Queued => {
            return json!({ "status": "queued", "answer": "", "cut": false, "request": id, "message": locale.get("bot.answer.queued") });
        }
        Turn::Unconfirmed => {
            return json!({ "status": "unconfirmed", "answer": "", "cut": false, "request": id, "message": locale.get("bot.answer.unconfirmed") });
        }
        Turn::Found { entry, .. } => {
            // Found again under this read of the transcript, which may have grown since.
            let view = host.view();
            let logs = view.snapshot.session(pane).map(|s| s.logs()).unwrap_or_default();
            match locate(logs, &entry) {
                Some(Turn::Found { from, to, latest, .. }) => {
                    let status = if latest { status } else { "done" };
                    // MC-492: what this request's own run cost, once it ended and the agent said (never another request's).
                    let cost = (status != "running").then(|| crate::request_cost::of_entry(host, pane, &entry)).flatten();
                    (status, answer_of(&logs[from..to]), cost)
                }
                _ => {
                    let message = locale.get("bot.answer.unconfirmed");
                    return json!({ "status": "unconfirmed", "answer": "", "cut": false, "request": id, "message": message });
                }
            }
        }
    };
    let words = crate::git_workbench::redact_secret_text(&words);
    let cut = words.chars().count() > ANSWER_LIMIT;
    let words: String = words.chars().take(ANSWER_LIMIT).collect();
    let mut answer = json!({ "status": status, "answer": words, "cut": cut, "request": id });
    if let Some(cost) = cost {
        answer["costUsd"] = json!(cost);
    }
    answer
}

/// The pane of the bot `handle`, when the agent in pane `caller` may ask it now.
fn may_ask(host: &Arc<Host>, caller: &str, handle: &str) -> Result<String, AskRefusal> {
    let (pane, caller_request) = {
        let view = host.view();
        let pane = view.snapshot.bot_pane(handle).map(|p| p.id().to_string());
        (pane, view.snapshot.session(caller).and_then(|p| latest_request(p.logs())).map(str::to_string))
    };
    let Some(pane) = pane else { return Err(AskRefusal::NoBot(shown(handle))) };
    if pane == caller {
        return Err(AskRefusal::ItSelf);
    }
    // MC-61: every agent pane is a bot (MC-59), so "a bot cannot ask a bot" means a pane working on what a bot asked it.
    if answering_a_bot(&lock(&ASKED), caller, caller_request.as_deref()) {
        return Err(AskRefusal::FromBot);
    }
    available(host, handle)?;
    Ok(pane)
}

pub(crate) fn available(host: &Host, handle: &str) -> Result<(), AskRefusal> {
    // MC-144: 모두 멈춤.
    if crate::automation::paused() {
        return Err(AskRefusal::Failed(host.locale.get("automation.paused.skip")));
    }
    // MC-64: a bot asleep takes no request. MC-455: the budget, its own or the daily one, only warns: it refuses nothing.
    if let Some(words) = crate::automation::bot_unavailable(host, handle) {
        return Err(AskRefusal::Failed(words));
    }
    Ok(())
}

/// MC-61: what a bot was last asked by another agent, by its pane id: while that is the pane's latest request, the pane works for
/// a bot and may not ask one (one level deep, so bots never call each other in a loop).
static ASKED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The words of the pane's latest request (its last `user` entry), trimmed.
pub(crate) fn latest_request(logs: &[mighty_core::model::LogEntry]) -> Option<&str> {
    logs.iter().rev().find(|e| e.kind() == "user").map(|e| e.text().trim())
}

/// MC-444: the id of the pane's latest request (its last `user` entry).
fn latest_request_id(logs: &[mighty_core::model::LogEntry]) -> Option<&str> {
    logs.iter().rev().find(|e| e.kind() == "user").map(mighty_core::model::LogEntry::id)
}

/// Whether `caller` is working on what a bot asked it: its latest request is the one [`ask`] sent it.
fn answering_a_bot(asked: &std::collections::HashMap<String, String>, caller: &str, latest: Option<&str>) -> bool {
    asked.get(caller).is_some_and(|sent| latest == Some(sent.as_str()))
}

/// MC-225: checks whether `pane_id` is currently answering a bot-to-bot `ask_bot` prompt.
pub(crate) fn is_answering_a_bot(pane_id: &str, prompt: &str) -> bool {
    let asked = lock(&ASKED);
    answering_a_bot(&asked, pane_id, Some(prompt.trim()))
}

/// The bot pane's state as the control API names it (`idle`, `running`, `blocked`, `done`, `failed`, `stopped`); None when it is gone.
pub(crate) fn state(host: &Host, pane: &str) -> Option<&'static str> {
    let view = host.view();
    let session = view.snapshot.session(pane)?.clone();
    Some(crate::control::pane_state(host, &view, &session).0.name())
}

/// How long `bot_answer {wait: true}` waits for a working bot (under the terminal tools' 30-second deadline).
const ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Where the bot in pane `pane` is and its last answer (redacted, capped): `running` while it works, `blocked` while it waits for
/// the person, else how its last request ended, with the answer to it.
pub async fn answer(host: &Arc<Host>, pane: &str) -> Value {
    let Some(status) = state(host, pane) else { return json!({ "status": "gone" }) };
    let words = crate::git_workbench::redact_secret_text(&last_answer(host, pane).await);
    let cut = words.chars().count() > ANSWER_LIMIT;
    let words: String = words.chars().take(ANSWER_LIMIT).collect();
    json!({ "status": status, "answer": words, "cut": cut })
}

/// What the pane's agent said after the last request (its answer and the app's error lines, not the tools' output), loading the body
/// when it is on disk.
async fn last_answer(host: &Arc<Host>, pane: &str) -> String {
    let loader = host.clone();
    let id = pane.to_string();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::bodies::ensure(&loader, &[id.as_str()])).await;
    let view = host.view();
    let Some(session) = view.snapshot.session(pane) else { return String::new() };
    answer_of(session.logs())
}

/// MC-326: when the agent marked a final answer (Codex), that one is its answer, with the app's error lines; else all it said.
fn answer_of(logs: &[mighty_core::model::LogEntry]) -> String {
    let from = logs.iter().rposition(|e| e.kind() == "user").map_or(0, |at| at + 1);
    let turn = &logs[from..];
    let final_answer = mighty_core::model::final_answer(turn).map(mighty_core::model::LogEntry::id);
    turn.iter()
        .filter(|e| e.kind() == "error" || e.kind() == "assistant" && final_answer.is_none_or(|kept| e.id() == kept))
        .map(|e| e.text().trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

// ── MC-59, MC-65: a bot from a spec (MC-71: the page's new-bot wizard, bot_wizard.rs, makes one) ─────────────────────────────

/// A workspace of this computer a spec names: by id, else by name (case aside).
fn workspace_named(host: &Host, named: &str) -> Option<String> {
    let view = host.view();
    let local = || view.snapshot.workspaces().iter().filter(|w| w.remote.is_none() && !w.is_bot_home());
    local().find(|w| w.id() == named).or_else(|| local().find(|w| w.name().eq_ignore_ascii_case(named.trim()))).map(|w| w.id().to_string())
}

/// A folder as a spec writes it: `~` for the home folder.
fn folder_path(text: &str) -> std::path::PathBuf {
    match text.trim().strip_prefix("~/") {
        Some(rest) => std::env::home_dir().unwrap_or_default().join(rest),
        None => std::path::PathBuf::from(text.trim()),
    }
}

/// A friendly name in the app's language, not taken.
pub(crate) fn friendly_name(host: &Host) -> String {
    let view = host.view();
    let mut taken: std::collections::HashSet<String> =
        view.snapshot.bots().filter_map(|p| p.bot.as_ref()).map(|b| PaneBot::key(&b.handle)).collect();
    // MC-425: nor a name a schedule or trigger still calls (a closed bot's jobs are not the new bot's).
    taken.extend(crate::automation::called_bots());
    let language = crate::methods::chosen_language(view.snapshot.language_preference());
    mighty_core::bot_names::pick(&uuid::Uuid::new_v4().simple().to_string(), language, &taken)
}

/// Makes the bot a spec describes: its pane (in its workspace, or an independent one in its folder), its name, instructions, budget
/// and permission, then its schedules and triggers sent to it. Its name.
pub async fn create_from_spec(host: &Arc<Host>, spec: &BotSpec) -> Result<String, String> {
    spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes)?;
    let handle = match spec.handle() {
        Some(handle) => handle,
        None => friendly_name(host),
    };
    if host.view().snapshot.bot_pane(&handle).is_some() {
        return Err(host.locale.get_with("bot.error.taken", &[("handle", &handle)]));
    }
    let usage_limit_fallback = if spec.workspace.is_none() {
        mighty_delegation::usage_limit::FallbackTarget::parse(spec.usage_limit_fallback.as_deref()).as_wire()
    } else {
        None
    };
    let bot = PaneBot {
        handle: handle.clone(),
        instructions: spec.instructions.clone().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
        auto: Some(spec.handle().is_none()),
        asleep: None,
        budget_per_day: spec.budget_per_day,
        usage_limit_fallback,
        fallback_origin: None,
    };
    let agent = spec.agent().to_string();
    let model = spec.model.clone().filter(|m| !m.trim().is_empty());
    let (pane, workspace) = match &spec.workspace {
        Some(named) => {
            let workspace =
                workspace_named(host, named).ok_or_else(|| host.locale.get_with("bot.error.noWorkspace", &[("name", named)]))?;
            let pane = crate::phone::automation_create(host.clone(), workspace.clone(), agent.clone(), model, Some(handle.clone()), false)
                .await
                .map_err(|(_, words)| words)?;
            (pane, workspace)
        }
        None => {
            let folder = spec.folder.as_deref().map(folder_path).unwrap_or_else(|| host.data_dir.join("bots").join(&handle));
            let pane = create_independent(host, bot.clone(), &agent, model, &folder).await?;
            // MC-108: an independent bot working in a workspace's folder keeps its schedules and triggers in that workspace, so a
            // GitHub one left without a repository watches that workspace's, as a workspace bot's does.
            let watched = {
                let view = host.view();
                mighty_core::shell::folder_workspace(&view.snapshot, &folder.to_string_lossy()).map(|w| w.id().to_string())
            };
            (
                pane,
                match watched {
                    Some(id) => id,
                    None => home(host)?,
                },
            )
        }
    };
    let permission = spec.permission.clone();
    let _ = crate::frame::act(host, async {
        let mut view = host.view();
        crate::composer::change(&mut view, &pane, |p| {
            let mut settings = p.settings.clone().unwrap_or_default();
            if let Some(permission) = &permission {
                settings.permission_mode = permission.clone();
            }
            RunSession { bot: Some(bot.clone()), settings: Some(settings), ..p.clone() }
        })
    })
    .await;
    put_jobs(host, &workspace, spec, &handle)?;
    host.log.line(&format!("bot: @{handle} made from a spec"));
    Ok(handle)
}

/// The spec's schedules and triggers put in `workspace`'s jobs, sent to `@handle`.
fn put_jobs(host: &Arc<Host>, workspace: &str, spec: &BotSpec, handle: &str) -> Result<(), String> {
    let (schedules, triggers) = spec.jobs(handle);
    for schedule in schedules {
        crate::automation::put_schedule(host, workspace, None, schedule)?;
    }
    for trigger in triggers {
        crate::automation::put_trigger(host, workspace, None, trigger)?;
    }
    Ok(())
}

/// Changes the bot the spec names: its instructions, budget and permission when given, and its own (the app's) schedules and
/// triggers replaced by the spec's (MC-140: or, with `addJobs`, the spec's added to them).
pub async fn update_from_spec(host: &Arc<Host>, spec: &BotSpec) -> Result<String, String> {
    let handle = spec.handle().ok_or_else(|| host.locale.get("bot.error.updateNeedsName"))?;
    let (pane, mut workspace, provider, is_independent) = {
        let view = host.view();
        let pane = view.snapshot.bot_pane(&handle).ok_or_else(|| host.locale.get_with("bot.ask.noBot", &[("handle", &handle)]))?;
        let is_independent = view.snapshot.workspace(pane.workspace_id()).is_some_and(mighty_core::model::Workspace::is_bot_home);
        // MC-108: an independent bot working in a workspace's folder keeps its jobs in that workspace.
        let folder = pane.working_folder.as_deref().filter(|_| is_independent);
        let watched = folder.and_then(|f| mighty_core::shell::folder_workspace(&view.snapshot, f)).map(|w| w.id().to_string());
        // Validate fallback against the bot's primary provider (preserving fallback_origin while temporarily running on a fallback).
        let primary_provider = pane
            .bot
            .as_ref()
            .and_then(|b| b.fallback_origin.as_ref())
            .map(|o| o.provider.as_str())
            .unwrap_or_else(|| pane.provider())
            .to_string();
        (pane.id().to_string(), watched.unwrap_or_else(|| pane.workspace_id().to_string()), primary_provider, is_independent)
    };
    let mut spec = spec.clone();
    spec.agent = spec.agent.take().or(Some(provider));
    if !is_independent && spec.workspace.is_none() && spec.usage_limit_fallback.is_some() {
        spec.workspace = Some(workspace.clone());
    }
    spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes)?;
    // MC-140: what is added goes beside the bot's own jobs, named apart from them, and never over another bot's.
    if spec.add_jobs {
        let own = crate::automation::jobs_of_bot(&handle);
        if let Some(job) = own.iter().find(|j| j.origin == crate::automation::Origin::App) {
            workspace = job.workspace.clone();
        }
        let there: Vec<crate::automation::Job> = crate::automation::jobs()
            .into_iter()
            .filter(|j| j.workspace == workspace && j.origin == crate::automation::Origin::App)
            .collect();
        spec.name_jobs(&handle, &there.iter().map(|j| j.name().to_string()).collect::<Vec<_>>());
        let added: Vec<&str> =
            spec.schedules.iter().map(|s| &s.name).chain(spec.triggers.iter().map(|t| &t.name)).filter_map(|n| n.as_deref()).collect();
        if let Some(taken) = there.iter().find(|j| added.contains(&j.name()) && !own.iter().any(|o| o.key == j.key)) {
            return Err(host.locale.get_with("bot.error.jobTaken", &[("name", taken.name())]));
        }
    }
    let (instructions, budget, permission, fallback_spec) =
        (spec.instructions.clone(), spec.budget_per_day, spec.permission.clone(), spec.usage_limit_fallback.clone());
    let _ = crate::frame::act(host, async {
        let mut view = host.view();
        crate::composer::change(&mut view, &pane, |p| {
            let mut bot = p.bot.clone().unwrap_or_default();
            if let Some(words) = &instructions {
                bot.instructions = Some(words.trim().to_string()).filter(|t| !t.is_empty());
            }
            if budget.is_some() {
                bot.budget_per_day = budget;
            }
            if is_independent && let Some(raw) = &fallback_spec {
                bot.usage_limit_fallback = mighty_delegation::usage_limit::FallbackTarget::parse(Some(raw)).as_wire();
            }
            let mut settings = p.settings.clone().unwrap_or_default();
            if let Some(permission) = &permission {
                settings.permission_mode = permission.clone();
            }
            RunSession { bot: Some(bot), settings: Some(settings), ..p.clone() }
        })
    })
    .await;
    if spec.add_jobs {
        put_jobs(host, &workspace, &spec, &handle)?;
    } else if !spec.schedules.is_empty() || !spec.triggers.is_empty() {
        for job in crate::automation::jobs_of_bot(&handle).iter().filter(|j| j.origin == crate::automation::Origin::App) {
            let trigger = matches!(job.item, crate::automation::Item::Trigger(_));
            crate::automation::remove_own(host, &job.workspace, trigger, job.name());
        }
        put_jobs(host, &workspace, &spec, &handle)?;
    }
    Ok(handle)
}

/// MC-144: the permission mode the spec's bot will work under: the spec's, else (an update) the bot's own, else its agent's default.
fn permission_of_spec(host: &Host, spec: &BotSpec, update: bool) -> String {
    let own = || {
        let pane = spec.handle().and_then(|handle| host.view().snapshot.bot_pane(&handle).map(|p| p.id().to_string()));
        pane.map(|id| crate::automation::permission_of(host, &id))
    };
    spec.permission.clone().or_else(|| if update { own() } else { None }).unwrap_or_else(|| "manual".into())
}

/// MC-65: a bot made or changed from a spec someone else gave (another agent's `create_bot` / `update_bot`, `mighty bot new`): the
/// spec checked, then the approval sheet shown, and made only if the person allows it. Returns once the sheet is up (or why not).
pub fn propose(host: &Arc<Host>, text: &str, update: bool, origin: String) -> Result<(), String> {
    propose_with_warnings(host, text, update, origin, &[])
}

/// MC-177: [`propose`] with extra security warnings (e.g. prompt-injection or static scan warnings from an untrusted recipe)
/// shown at the top of the approval sheet before anything is created.
pub fn propose_with_warnings(host: &Arc<Host>, text: &str, update: bool, origin: String, extra_warnings: &[String]) -> Result<(), String> {
    let mut spec = BotSpec::parse(text)?;
    match (update, spec.handle()) {
        (true, None) => return Err(host.locale.get("bot.error.updateNeedsName")),
        (true, Some(handle)) => {
            let existing = host.view().snapshot.bot_pane(&handle).map(|p| p.provider().to_string());
            let Some(provider) = existing else {
                return Err(host.locale.get_with("bot.ask.noBot", &[("handle", &handle)]));
            };
            spec.agent = spec.agent.take().or(Some(provider));
        }
        (false, Some(handle)) if host.view().snapshot.bot_pane(&handle).is_some() => {
            return Err(host.locale.get_with("bot.error.taken", &[("handle", &handle)]));
        }
        _ => {}
    }
    spec.validate(&mighty_core::wire::PROVIDERS, mighty_core::normalize::permission_modes)?;
    if let Some(named) = &spec.workspace
        && workspace_named(host, named).is_none()
    {
        return Err(host.locale.get_with("bot.error.noWorkspace", &[("name", named)]));
    }
    let locale = host.locale;
    // MC-149: a new bot gets the permission its sheet shows: without one its pane would take that of the last pane used.
    if !update {
        spec.permission = Some(permission_of_spec(host, &spec, false));
    }
    // MC-144: everything the bot would be told and do, its warnings first (bot_guard.rs); one sheet at a time.
    let open = crate::bot_guard::Sheet::open().ok_or_else(|| locale.get("bot.approve.busy"))?;
    let replaced: Vec<String> = match spec.handle().filter(|_| update && !(spec.schedules.is_empty() && spec.triggers.is_empty())) {
        Some(handle) => crate::automation::jobs_of_bot(&handle)
            .iter()
            .filter(|j| j.origin == crate::automation::Origin::App)
            // MC-140: what is added takes away only the bot's own job of the same name.
            .filter(|j| !spec.add_jobs || spec.names_job(j.name()))
            .map(|j| j.name().to_string())
            .collect(),
        None => vec![],
    };
    let home = std::env::home_dir().unwrap_or_default().to_string_lossy().to_string();
    // An update that says no budget keeps the bot's own.
    let mut shown = spec.clone();
    if update && shown.budget_per_day.is_none() {
        shown.budget_per_day =
            spec.handle().and_then(|handle| host.view().snapshot.bot_pane(&handle)?.bot.as_ref().and_then(|b| b.budget_per_day));
    }
    let lines = crate::bot_guard::lines_with_extra(
        &locale,
        &shown,
        &origin,
        &permission_of_spec(host, &spec, update),
        &home,
        &replaced,
        extra_warnings,
    );
    let title = match (update, spec.handle()) {
        (true, Some(handle)) => locale.get_with("bot.approve.updateTitle", &[("handle", &handle)]),
        _ => locale.get("bot.approve.title"),
    };
    let primary = locale.get(if update { "bot.approve.update" } else { "bot.approve.create" });
    let host = host.clone();
    tauri::async_runtime::spawn(async move {
        let answer = crate::bot_guard::show(&host, title, locale.get("bot.approve.message"), lines, primary, None).await;
        drop(open);
        if answer != DialogResult::Primary {
            host.log.line("bot: a proposed bot was not allowed");
            return;
        }
        let made = if update { update_from_spec(&host, &spec).await } else { create_from_spec(&host, &spec).await };
        if let Err(error) = made {
            host.log.line(&format!("bot: a proposed bot was not made: {error}"));
            let mut view = host.view();
            view.error = Some(error);
            host.schedule();
        }
    });
    Ok(())
}

/// Makes the independent bot: its folder (when missing), the bots' home, an agent pane there working in `folder`, named and
/// instructed, then selected.
pub async fn create_independent(
    host: &Arc<Host>,
    bot: PaneBot,
    provider: &str,
    model: Option<String>,
    folder: &std::path::Path,
) -> Result<String, String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let folder = std::path::absolute(folder).map_err(|error| error.to_string())?.to_string_lossy().to_string();
    let home = home(host)?;
    let pane = crate::phone::automation_create(host.clone(), home, provider.to_string(), model, Some(bot.handle.clone()), false)
        .await
        .map_err(|(_, words)| words)?;
    let id = pane.clone();
    let _ = crate::frame::act(host, async {
        let mut view = host.view();
        crate::composer::change(&mut view, &id, |p| RunSession {
            working_folder: Some(folder.clone()),
            bot: Some(bot.clone()),
            ..p.clone()
        })?;
        crate::frame::activate_pane(&mut view, &id)
    })
    .await;
    Ok(pane)
}

/// The bots' home (`<data>/bots`, a workspace marked `botHome`), listed (approved) and made when there is none yet; its id.
fn home(host: &Arc<Host>) -> Result<String, String> {
    if let Some(found) = host.view().snapshot.workspaces().iter().find(|w| w.is_bot_home()) {
        return Ok(found.id().to_string());
    }
    let dir = host.data_dir.join("bots");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let mut workspace = host.approve_local(&dir).map_err(|error| error.to_string())?;
    workspace.bot_home = Some(true);
    workspace.name = Some(host.locale.get("bot.home.name"));
    let id = workspace.id().to_string();
    let mut view = host.view();
    view.update(|state| match state.workspaces_mut().iter_mut().find(|w| w.id() == id) {
        Some(listed) => *listed = workspace.clone(),
        None => state.workspaces_mut().push(workspace.clone()),
    })?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use mighty_core::model::LogEntry;

    use super::*;

    fn entry(kind: &str, text: &str) -> LogEntry {
        LogEntry::new(mighty_core::wire::new_id(), kind, text.to_string(), String::new(), None)
    }

    #[test]
    fn the_answer_is_what_the_agent_said_after_the_last_request() {
        let logs = vec![
            entry("user", "first"),
            entry("assistant", "old answer"),
            entry("user", "second"),
            entry("output", "$ ls"),
            entry("assistant", "part one"),
            entry("assistant", "  "),
            entry("error", "it stopped"),
        ];
        assert_eq!(answer_of(&logs), "part one\n\nit stopped");
        assert_eq!(answer_of(&[]), "");
    }

    /// MC-326: a Codex final answer is the bot's answer; its commentary before and after is left out, its errors are not.
    #[test]
    fn a_final_answer_is_the_answer_without_the_commentary() {
        use mighty_core::model::MessagePhase;
        let phased = |text: &str, phase: MessagePhase| LogEntry { phase: Some(phase), ..entry("assistant", text) };
        let logs = vec![
            entry("user", "check"),
            phased("Looking at the build.", MessagePhase::Commentary),
            entry("error", "a warning"),
            phased("All green.", MessagePhase::FinalAnswer),
            phased("Cleaning up.", MessagePhase::Commentary),
        ];
        assert_eq!(answer_of(&logs), "a warning\n\nAll green.");
        let commentary_only = vec![entry("user", "check"), phased("Looking.", MessagePhase::Commentary), entry("assistant", "Done.")];
        assert_eq!(answer_of(&commentary_only), "Looking.\n\nDone.", "without a final answer, everything it said, as before");
    }

    /// MC-61: a pane may ask a bot unless it is working on what a bot asked it (its latest request is the one sent to it).
    #[test]
    fn only_a_pane_answering_a_bot_may_not_ask_one() {
        let asked: std::collections::HashMap<String, String> = [("b".to_string(), "check the build".to_string())].into();
        assert!(answering_a_bot(&asked, "b", Some("check the build")));
        assert!(!answering_a_bot(&asked, "b", Some("a request of the person")), "the person asked it since");
        assert!(!answering_a_bot(&asked, "a", Some("check the build")), "never asked by a bot");
        assert!(!answering_a_bot(&asked, "b", None));
        let logs = vec![entry("user", " first "), entry("assistant", "ok"), entry("user", "  check the build \n"), entry("assistant", "…")];
        assert_eq!(latest_request(&logs), Some("check the build"));
    }

    /// MC-64: a daily budget as typed in the bot sheet.
    #[test]
    fn a_daily_budget_is_empty_or_a_positive_number_of_dollars() {
        assert_eq!(budget_of(""), Ok(None));
        assert_eq!(budget_of(" $2.50 "), Ok(Some(2.5)));
        assert_eq!(budget_of("10"), Ok(Some(10.0)));
        for bad in ["0", "-1", "free", "NaN", "inf"] {
            assert!(budget_of(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_about_line_is_the_first_line_with_words_cut_to_its_limit() {
        assert_eq!(first_line("\n  Review diffs.\nMore", 160), "Review diffs.");
        assert_eq!(first_line("abcdef", 3), "abc");
    }
}

#[cfg(test)]
mod request_tests {
    use mighty_core::model::LogEntry;

    use super::*;

    fn entry(id: &str, kind: &str, text: &str) -> LogEntry {
        LogEntry::new(id.to_string(), kind, text.to_string(), String::new(), None)
    }

    fn request(id: &str, caller: &str, entry: Option<&str>, item: Option<&str>, words: &str, after: Option<&str>) -> BotRequest {
        BotRequest {
            id: id.into(),
            caller: caller.into(),
            pane: "bot".into(),
            entry: entry.map(Into::into),
            item: item.map(Into::into),
            words: words.into(),
            after: after.map(Into::into),
        }
    }

    fn answer_in(logs: &[LogEntry], turn: &Turn) -> String {
        match turn {
            Turn::Found { from, to, .. } => answer_of(&logs[*from..*to]),
            other => panic!("no turn: {other:?}"),
        }
    }

    /// MC-444 (0.8.5 review): a request's answer stays its own once the next request comes in: neither empty nor the next one's.
    #[test]
    fn the_answer_stays_the_requests_own_when_the_next_request_comes() {
        let a = request("A", "caller", Some("uA"), None, "summary", None);
        let mut logs = vec![entry("uA", "user", "summary"), entry("a1", "assistant", "A's answer")];
        let turn = turn_of(&a, &logs, false, None, true, &[]);
        assert!(matches!(turn, Turn::Found { latest: true, .. }));
        assert_eq!(answer_in(&logs, &turn), "A's answer");
        logs.push(entry("uB", "user", "another request"));
        let turn = turn_of(&a, &logs, false, None, true, &[]);
        assert!(matches!(turn, Turn::Found { latest: false, .. }), "a later request followed: A's turn is over");
        assert_eq!(answer_in(&logs, &turn), "A's answer", "not empty");
        logs.push(entry("b1", "assistant", "B's answer"));
        assert_eq!(answer_in(&logs, &turn_of(&a, &logs, false, None, true, &[])), "A's answer", "never B's");
    }

    /// Two requests of the same words to one bot, finished in any order: each reads the turn of its own user entry.
    #[test]
    fn two_requests_of_the_same_words_each_get_their_own_answer() {
        let logs = vec![
            entry("u1", "user", "check the build"),
            entry("x1", "assistant", "first: red"),
            entry("u2", "user", "check the build"),
            entry("x2", "assistant", "second: green"),
        ];
        let a = request("A", "one", Some("u1"), None, "check the build", None);
        let b = request("B", "two", None, Some("item-b"), "check the build", Some("u1"));
        assert_eq!(answer_in(&logs, &turn_of(&a, &logs, false, None, true, &[])), "first: red");
        assert_eq!(answer_in(&logs, &turn_of(&b, &logs, false, Some("u2"), true, &[])), "second: green", "its item became u2");
        // Read before A: B still finds only its own.
        assert_eq!(answer_in(&logs, &turn_of(&b, &logs, false, None, true, &["u1".into()])), "second: green", "u1 is A's");
    }

    /// While its queue item waits it is queued; once out of the queue without a known entry, it is found only when exactly one request
    /// of its words came after it that no other request holds; otherwise unconfirmed, never guessed.
    #[test]
    fn a_queued_request_is_never_guessed_onto_another_answer() {
        let b = request("B", "caller", None, Some("item"), "summary", Some("u0"));
        let mut logs = vec![entry("u0", "user", "earlier"), entry("a0", "assistant", "earlier answer")];
        assert_eq!(turn_of(&b, &logs, true, None, true, &[]), Turn::Queued);
        assert_eq!(turn_of(&b, &logs, false, None, false, &[]), Turn::Unconfirmed, "taken out before it started");
        logs.extend([entry("u1", "user", "summary"), entry("a1", "assistant", "the summary")]);
        // Started as an entry the app could not tell: the one request of its words after it.
        assert_eq!(answer_in(&logs, &turn_of(&b, &logs, false, None, true, &[])), "the summary");
        logs.extend([entry("u2", "user", "summary"), entry("a2", "assistant", "the person's own")]);
        assert_eq!(turn_of(&b, &logs, false, None, true, &[]), Turn::Unconfirmed, "two of the same words: not guessed");
        let gone = request("G", "caller", None, Some("item"), "summary", Some("trimmed"));
        assert_eq!(turn_of(&gone, &logs, false, None, true, &[]), Turn::Unconfirmed, "the conversation before it is gone");
        let lost = request("L", "caller", Some("nowhere"), None, "summary", None);
        assert_eq!(turn_of(&lost, &logs, false, None, true, &[]), Turn::Unconfirmed);
    }

    /// MC-444: a request whose queue item was taken out before it started never reads the answer of a request of the same words sent
    /// straight after it (a person's own, or another asker's): it has no turn.
    #[test]
    fn a_request_taken_out_of_the_queue_never_takes_a_later_answer_of_its_words() {
        let cancelled = request("C", "caller", None, Some("item-c"), "summary", Some("u0"));
        let logs = vec![
            entry("u0", "user", "earlier"),
            entry("a0", "assistant", "earlier answer"),
            entry("u1", "user", "summary"),
            entry("a1", "assistant", "the person's own summary"),
        ];
        assert_eq!(turn_of(&cancelled, &logs, false, None, false, &[]), Turn::Unconfirmed);
        assert_eq!(answer_in(&logs, &turn_of(&cancelled, &logs, false, None, true, &[])), "the person's own summary", "had it started");
    }

    /// A request is read only by its own asker, for its own bot pane; without a name, the asker's latest to that bot.
    #[test]
    fn only_the_asker_reads_its_request() {
        let mut requests = vec![];
        remember(&mut requests, request("A", "one", None, None, "x", None));
        remember(&mut requests, request("B", "two", None, None, "x", None));
        remember(&mut requests, request("C", "one", None, None, "x", None));
        assert_eq!(pick_request(&requests, "one", "bot", Some("A")), Ok(Some("A".into())));
        assert_eq!(pick_request(&requests, "one", "bot", None), Ok(Some("C".into())), "its latest");
        assert_eq!(pick_request(&requests, "one", "bot", Some("B")), Err(()), "another asker's");
        assert_eq!(pick_request(&requests, "one", "other-bot", Some("A")), Err(()), "another bot's");
        assert_eq!(pick_request(&requests, "three", "bot", None), Ok(None), "asked nothing: as before");
        for n in 0..REQUESTS_KEPT {
            remember(&mut requests, request(&format!("r{n}"), "one", None, None, "x", None));
        }
        assert_eq!(requests.len(), REQUESTS_KEPT);
        assert_eq!(pick_request(&requests, "one", "bot", Some("A")), Err(()), "the oldest went");
        let logs = vec![entry("u1", "user", "a"), entry("o", "output", "$ ls"), entry("u2", "user", "b")];
        assert_eq!(latest_request_id(&logs), Some("u2"));
    }
}
