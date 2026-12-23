//! Browser bot access is narrower than phone access. Reconstruct the allowed rows on every call.
use super::*;
use crate::automation::{self, Item, Job, Origin, fire::FireOutcome};
use mighty_core::automation::records::RunRecord;
use mighty_core::locale::Locale;
use mighty_remote::web::Scope;

struct Visible {
    bot: SidebarBot,
    workspace: String,
    jobs: Vec<Job>,
}

impl Visible {
    fn scheduled(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|j| matches!(j.item, Item::Schedule(_)))
    }
    fn unique(&self, name: &str) -> Option<&Job> {
        let mut matches = self.scheduled().filter(|job| job.name() == name);
        let one = matches.next()?;
        matches.next().is_none().then_some(one)
    }
    fn report(&self, r: &Report) -> bool {
        r.pane.as_ref() == Some(&self.bot.id) && PaneBot::key(&r.handle) == PaneBot::key(&self.bot.handle)
    }
    /// Whether every job sent to the bot is one the browser sees.
    fn whole(&self, all: &[Job]) -> bool {
        all.iter().filter(|job| targets(job, &self.bot.handle)).all(|job| self.owns(&job.key))
    }
    fn owns(&self, key: &str) -> bool {
        self.jobs.iter().any(|j| j.key == key)
    }
}

fn targets(job: &Job, handle: &str) -> bool {
    job.action().bot().is_some_and(|bot| PaneBot::key(&bot) == PaneBot::key(handle))
}

fn visible(snapshot: &AppSnapshot, scope: &Scope, jobs: &[Job]) -> Vec<Visible> {
    sidebar_bots(snapshot)
        .into_iter()
        .filter_map(|bot| {
            let pane = snapshot.bot_pane(&bot.handle)?;
            if pane.id() != bot.id || !scope.allows_pane(snapshot, pane, crate::platform::profile().m1_platform) {
                return None;
            }
            let workspace = pane.workspace_id().to_owned();
            let jobs = jobs
                .iter()
                .filter(|job| {
                    targets(job, &bot.handle)
                        && (job.workspace == workspace || snapshot.workspace(&job.workspace).is_some_and(|w| scope.allows_workspace(w)))
                })
                .cloned()
                .collect();
            Some(Visible { bot, workspace, jobs })
        })
        .collect()
}

fn fire_time(
    job: &Job,
    times: &std::collections::HashMap<String, chrono::DateTime<chrono::Utc>>,
    paused: bool,
) -> Option<chrono::DateTime<chrono::Local>> {
    times.get(&job.key).filter(|_| job.runnable() && !paused).map(|t| t.with_timezone(&chrono::Local))
}

/// MC-522: why a schedule does not run. A wrong definition's own error may quote its file, so it stays on the computer.
fn held(l: &Locale, job: &Job, paused: bool) -> Option<String> {
    if job.error.is_some() { None } else { automation::held_words(l, job, paused) }
}

/// MC-522: the last runs of the jobs the browser sees, as the desktop's bot home lists them: no error text (it may name a folder), no
/// steps and no file changes; a pane only when it is the bot's own. A run another bot's end began names that bot in its reason
/// (`@name done`, chain.rs), so its reason is told only when the browser sees that bot (`bots`: the handles it sees).
fn run_rows(l: &Locale, row: &Visible, records: &[RunRecord], waiting: &HashSet<String>, bots: &HashSet<String>) -> Vec<Value> {
    let mut runs = crate::bot_home::run_rows(l, &row.jobs, records);
    crate::bot_home::mark_queued(&mut runs, waiting);
    for run in &mut runs {
        let unseen = records.iter().any(|record| {
            run["id"] == record.id.as_str()
                && record.kind == "bot"
                && !record.reason.split_whitespace().next().is_some_and(|name| bots.contains(&PaneBot::key(name)))
        });
        if unseen {
            run["reason"] = Value::Null;
        }
        if run["pane"] != row.bot.id.as_str() {
            run["pane"] = Value::Null;
        }
        if let Some(map) = run.as_object_mut() {
            map.retain(|key, value| {
                !value.is_null()
                    && matches!(
                        key.as_str(),
                        "id" | "name"
                            | "state"
                            | "word"
                            | "reason"
                            | "at"
                            | "costUsd"
                            | "url"
                            | "pane"
                            | "times"
                            | "queued"
                            | "chosen"
                            | "job"
                    )
            });
        }
    }
    runs
}

pub(crate) fn read(host: &Arc<Host>, snapshot: &AppSnapshot, scope: &Scope) -> Value {
    let l = host.locale;
    let all = automation::jobs();
    let shown = visible(snapshot, scope, &all);
    let records = automation::recent(None, mighty_core::automation::records::MAX_RECORDS);
    let waiting = automation::awaiting_start();
    let now = DateTimeOffset::now();
    let times = automation::next_fires();
    let paused = automation::paused();
    let seen: HashSet<String> = shown.iter().map(|row| PaneBot::key(&row.bot.handle)).collect();
    let bots: Vec<_> = shown
        .iter()
        .map(|row| {
            let mut bot = row.bot.clone();
            let next = row.scheduled().filter_map(|j| Some((fire_time(j, &times, paused)?, j.name()))).min_by_key(|(t, _)| *t);
            bot.next_run = next.as_ref().map(|(at, _)| at.to_rfc3339());
            bot.next_job = next.map(|(_, name)| name.into());
            let jobs = row
                .scheduled()
                .map(|job| {
                    let next = fire_time(job, &times, paused);
                    let mut value = json!({"key":job.key,"name":job.name(),"enabled":job.enabled(),"own":job.origin==Origin::App,
                "next":next.map(|at|at.to_rfc3339()),"runnable":job.runnable()&&!paused&&!bot.asleep&&row.unique(job.name()).is_some(),
                "why":held(&l,job,paused),"last":automation::last_of(job).map(|r|json!({"state":r.state.name(),"at":r.fired_at}))});
                    if let Item::Schedule(spec) = &job.item {
                        value["what"] = json!(spec.when());
                    }
                    value
                })
                .collect::<Vec<_>>();
            let mut value = bot_value(&PhoneBot {
                facts: facts(host, snapshot, &bot.id, now),
                bot,
                jobs: row.scheduled().map(|j| j.name().to_owned()).collect(),
                muted: automation::is_muted(&row.bot.id),
                home: None,
            });
            value["schedules"] = Value::Array(jobs);
            // MC-522: what the desktop's bot home says of the bot itself.
            if let Some((provider, bot)) = snapshot.session(&row.bot.id).and_then(|p| Some((p.provider().to_owned(), p.bot.clone()?))) {
                let mode = automation::permission_of(host, &row.bot.id);
                let preset = mighty_core::bot_risk::EasyPermission::from_mode(&provider, &mode).map(|p| l.get(p.label_key()));
                value["agent"] = json!(mighty_run::providers::name(&provider));
                value["permission"] = json!(preset.unwrap_or_else(|| mighty_composer::runtime::permission_label(&provider, &mode, &l)));
                value["wide"] = json!(mighty_core::bot_risk::reach(&mode) >= 3);
                // The day's spending counts every job of the bot, so it is told only when the browser sees them all.
                if row.whole(&all) {
                    value["spent"] = json!(automation::bot_spent_today(&bot.handle));
                    value["budget"] = json!(bot.budget_per_day);
                }
            }
            value["runs"] = Value::Array(run_rows(&l, row, &records, &waiting, &seen));
            value["metrics"] = crate::bot_home::metrics(&row.jobs, &records, chrono::Utc::now());
            value
        })
        .collect();
    let reports: Vec<_> =
        crate::bot_report::newest(host, usize::MAX, |handle| shown.iter().any(|b| PaneBot::key(&b.bot.handle) == PaneBot::key(handle)))
            .into_iter()
            .filter_map(|report| {
                let row = shown.iter().find(|b| b.report(&report))?;
                let mut value = report_value(&report);
                if let Some(run) = &report.run {
                    value["runId"] = json!(run);
                }
                if let Some(id) = &report.record {
                    let run = records.iter().find(|r| {
                        &r.id == id
                            && r.pane.as_ref() == Some(&row.bot.id)
                            && (r.workspace == row.workspace || snapshot.workspace(&r.workspace).is_some_and(|w| scope.allows_workspace(w)))
                    })?;
                    value["run"] = json!({"id":run.id,"name":run.name,"at":run.fired_at,"state":run.state.name()});
                }
                Some(value)
            })
            .take(MAX_REPORTS)
            .collect();
    let approvals = automation::policy::approvals(host)
        .into_iter()
        .filter_map(|approval| {
            let row = shown.iter().find(|b| b.owns(&approval.key))?;
            let mut value = approval_value(&approval);
            value["paneId"] = json!(row.bot.id);
            value["handle"] = json!(row.bot.handle);
            Some(value)
        })
        .collect::<Vec<_>>();
    json!({"bots":bots,"reports":reports,"approvals":approvals,"paused":paused,
        "timeZone":chrono::Local::now().format("UTC%:z").to_string()})
}

pub(crate) async fn act(host: &Arc<Host>, snapshot: &AppSnapshot, scope: &Scope, request: MobileBotRequest) -> Result<Value, MobileError> {
    let mut body = request.body;
    let Some(Value::String(pane)) = body.remove("paneId") else { return Err(unknown()) };
    let job_key = body.remove("jobKey");
    let action = parse(&request.route, &body)?;
    let shown = visible(snapshot, scope, &automation::jobs());
    let bot = |handle: &str| shown.iter().find(|b| b.bot.handle == handle && b.bot.id == pane).ok_or_else(unknown);
    let changed = |_why: String| MobileError::Changed;
    let mut result = json!({"ok":true});
    match action {
        BotAction::Sleep { handle, asleep } if scope.execute => {
            let row = bot(&handle)?;
            crate::bot::set_asleep(host, &row.bot.id, asleep).await;
        }
        BotAction::SetJob { handle, key, on } if scope.execute => {
            let job = bot(&handle)?.scheduled().find(|j| j.key == key && j.origin == Origin::App).ok_or_else(unknown)?;
            if job.enabled() != on {
                automation::set_enabled(host, &job.workspace, false, job.name(), on);
            }
        }
        BotAction::Run { handle, job: Some(name) } if scope.execute => {
            let row = bot(&handle)?;
            let job = row
                .unique(&name)
                .filter(|j| {
                    job_key.as_ref().and_then(Value::as_str) == Some(j.key.as_str())
                        && j.runnable()
                        && !row.bot.asleep
                        && !automation::paused()
                })
                .ok_or(MobileError::Changed)?;
            // The host's manual path supplies no scheduled_for and leaves the scheduler's clock alone.
            let outcome = automation::run_now_outcome(host, &job.key).await.map_err(changed)?;
            result["outcome"] = json!(match outcome {
                FireOutcome::Started => "started",
                FireOutcome::Completed(_) | FireOutcome::Emitted(_) => "completed",
                FireOutcome::Asleep(_) | FireOutcome::OverBudget(_) | FireOutcome::Quiet(_) => "skipped",
                FireOutcome::Failed(_) => "failed",
            });
        }
        BotAction::Decide { id, run } if scope.respond => {
            if run && automation::paused() {
                return Err(MobileError::Changed);
            }
            let pending = automation::policy::approvals(host).into_iter().find(|a| a.id == id).ok_or(MobileError::Changed)?;
            if !shown.iter().any(|b| b.bot.id == pane && b.owns(&pending.key)) {
                return Err(unknown());
            }
            automation::policy::decide(host, &id, run).map_err(changed)?;
        }
        _ => return Err(unknown()),
    }
    host.schedule();
    Ok(result)
}

#[cfg(test)]
mod tests;
