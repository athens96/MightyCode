---
title: Loops
order: 7
section: loops
---
With a loop you set a goal and its done criteria, and the app hands the work to an agent, checks it, and has the agent fix what failed until every criterion passes. The check is not the agent's word: it is the result of commands the app runs itself. A loop makes its own bot in the workspace, and the bot works in its own git worktree and branch, so it does not get in the way of the panes you are using. When it passes, you read the report and merge the changes.

> [!note]
> Loops are off by default. [Turn them on](#enable) first. A loop can start only in a workspace that is a git repository.

## Turning loops on {#enable}
In Settings, open the {{ui:settings.nav.general}} tab › {{ui:settings.agents.sectionTitle}} and turn on {{ui:loop.host.settings.toggle}}. The sidebar then shows the {{ui:loop.ui.tab}} tab, and the menu of an agent pane's {{ui:composer.send.name}} button shows {{ui:loop.ui.sendMenu}}. Turning it off hides both.

## At a glance {#overview}
1. Press {{ui:loop.ui.startButton}} in the {{ui:loop.ui.tab}} tab, or choose {{ui:loop.ui.sendMenu}} from an agent pane's send menu.
2. Write the goal, choose what must be true to finish (the done criteria), and press {{ui:loop.ui.create.start}}.
3. The loop makes a bot, prepares its worktree, and runs the criteria once to record where things stand.
4. The bot builds the goal, and after each of its turns the app runs the criteria. If one fails, the app sends the result back to the bot to fix and checks again.
5. When every criterion passes, the loop ends and shows {{ui:loop.ui.final.title}}. Read it, then merge.

| To do this | Use |
|---|---|
| Start a loop | {{ui:loop.ui.startButton}} in the {{ui:loop.ui.tab}} tab, or {{ui:loop.ui.sendMenu}} in the send menu |
| Stop after this turn | {{ui:loop.ui.action.pause}} |
| Continue a paused loop | {{ui:loop.ui.action.resume}} |
| Stop right now | {{ui:loop.ui.action.stop}} |
| Leave a note for a running loop | The {{ui:loop.ui.notes.title}} box |
| Put the result into the original branch | {{ui:loop.ui.detail.merge}} |
| Throw the result away | {{ui:loop.ui.action.discard}} |

## Starting a loop {#start}
The {{ui:loop.ui.create.title}} sheet asks for these.

- **{{ui:loop.ui.create.goal}}**: write what the agent should finish, as you would in a request.
- **Done criteria**: the check commands that must all pass. If the workspace has an approved `.mighty.yaml` verify, its commands are proposed; otherwise the test, type check, lint and build commands found in the folder are. Tests and the type check start ticked. Tick the ones to use, and add a missing one under {{ui:loop.ui.create.addCommand}} with a description, the command to run, and where to run it. A loop needs at least one command that can run.
- **{{ui:loop.ui.create.where}}**: choose {{ui:loop.ui.create.workspace}}, {{ui:loop.ui.create.agent}} and {{ui:loop.ui.create.model}}. Where no worktree can be made (the folder is not a git repository, or has no branch), the loop does not start.
- **{{ui:loop.ui.create.limits}}**: {{ui:loop.ui.create.maxIterations}} is 1–50 (10 by default), and reaching it ends the loop. {{ui:loop.ui.create.maxMinutes}} is 1–1440 (360 by default); past it the app only tells you, and the loop keeps running.
- **{{ui:loop.ui.create.review}}**: choose the agent that evaluates the work, and whether it [proposes better directions](#directions).
- **{{ui:loop.ui.create.after}}**: choose what else to do after the criteria pass ([After a pass](#after)).

Pressing start locks the criteria as they are. They cannot be changed while the loop runs. When the bot changes files in a JS/TS project no criterion runs in (a folder whose `package.json` has a `test` or `typecheck` script), the app adds that folder's tests and type check to the criteria itself (up to 4). Criteria added this way are marked {{ui:loop.ui.criteria.area}}.

## Checks and the guard {#checks}
After each of the bot's turns the app runs the criteria's commands itself, and exit code 0 is a pass. A test command that ran no test at all fails. Before a failed criterion goes back to the bot, it is run once more; if it passes then, it is marked as a flaky check and counts as passed.

The guard keeps the agent from passing by making the criteria easier. Test files, test runner settings and the scripts the criteria call are locked at the start, and when one of these shows up the loop is marked {{ui:loop.ui.guard.title}} and does not count as passed.

- {{ui:loop.ui.guard.testsRemoved}}
- {{ui:loop.ui.guard.skipAdded}}
- {{ui:loop.ui.guard.protectedChanged}}
- {{ui:loop.ui.guard.branchChanged}}

If every criterion already passes at the start, the loop is marked {{ui:loop.ui.criteria.needsNewTest}}: it passes only once a new test that checks this goal has been added. A new test for the goal may be added at any time.

The guard catches the common ways of making the criteria easier, not every way. Read the changes yourself before you merge.

## Watching progress {#progress}
The {{ui:loop.ui.tab}} tab lists loops under {{ui:loop.ui.group.waiting}}, {{ui:loop.ui.group.running}} and {{ui:loop.ui.group.finished}}. Select a loop to open its detail.

- **{{ui:loop.ui.progress.title}}**: which stage it is in (prepare, start check, work, check, judge, improve), which criterion is running, and why.
- **Iteration records**: each iteration keeps the request that was sent, the agent's plan and progress, its answer, the changed files and the result of each criterion.
- **The bot's pane**: {{ui:loop.ui.progress.openBot}} opens the pane the bot works in.

Past the time warning you only see that the loop has been running long. It does not stop.

## Pausing and continuing {#control}
- {{ui:loop.ui.action.pause}}: stops once the current turn and its checks end.
- {{ui:loop.ui.action.resume}}: checks the folder as it is first, then goes on with a repair iteration if a criterion fails. You may fix things yourself in the bot's pane while it is paused, then continue.
- {{ui:loop.ui.action.stop}}: stops at once. The changes so far stay in the worktree.

A loop may also pause itself: when it waits for your answer to a [proposed direction](#directions), when a check command ran out of time twice, when the independent judge said no three times in a row (while each judgement finds fewer parts missing, the loop keeps repairing instead), when the agent reached its usage limit, when Claude Code stopped before continuing a conversation that began on another account (choose how to go on in the pane's card, then resume), or when you quit the app. The detail says why and what to do next, and {{ui:loop.ui.action.resume}} continues it. Quitting the app does not end a loop; it stays paused.

A loop ends without passing when it reaches the iteration limit, the same failure happens twice (also when an earlier failure comes back after a different one), a criterion's command cannot run in this folder, or the worktree could not be prepared. Passing the daily budget only warns you; it never stops a loop.

A loop that ended at the iteration limit can be run again with {{ui:loop.ui.action.rerun}} in its detail. It runs as many rounds again as you first chose (rounds 11–20 for 10), on the same bot and worktree: the folder is checked as it is first, then failing criteria are repaired. A loop whose bot pane is closed, or that you finished with {{ui:loop.ui.action.complete}}, cannot run again.

A finished loop's detail shows a {{ui:loop.ui.why.title}} card: which criterion's command failed, in which folder and how, the end of its output, and how to fix it. The {{ui:loop.ui.why.restart}} button opens a new loop with the same goal. When a Python project has a virtual environment (`.venv`, `venv`), the checks use its commands, and the bot's worktree is linked to it. A linked environment shares its packages with your own: what the bot installs or removes with `pip install` changes yours too. When the bot runs `uv sync` or `pip install -e .` in the worktree and files of your own environment end up pointing at the worktree, they are put back before each check and when the loop ends, and the bot's pane says so. The programs the checks run from a virtual environment and from `node_modules/.bin` are compared with how they were when the loop started. When the agent changes one of them or makes a new virtual environment, a check that would use it is not run and fails.

> [!tip]
> To tell a running loop something, write it in the {{ui:loop.ui.notes.title}} box in the detail and press {{ui:loop.ui.notes.send}}. It does not interrupt the loop: the note is passed along as background for the next turn. A note carries up to 500 characters.

## Proposed directions {#directions}
A loop also looks for a direction that would serve the people who use the feature better, and proposes it. The evaluating agent does this, not the one that does the work. It looks at why the feature is wanted, how similar software gets the same job done, and whether there is another way.

- **Before the work**: it proposes which way to build the goal.
- **In every round of improvement**: it looks at the result that passed the criteria and proposes improvements. This happens only when {{ui:loop.ui.lens.ux}} is chosen under {{ui:loop.ui.create.after}}.

When there are proposals, the loop pauses and its detail shows a {{ui:loop.ui.propose.title}} card. The card says why, what changes, which other ways were considered, and which features it learned from, with their addresses. There are at most three proposals at a time.

| Button | What it does |
|---|---|
| {{ui:loop.ui.propose.accept}} | The loop builds this proposal. |
| {{ui:loop.ui.propose.decline}} | The loop does not build this proposal. |
| {{ui:loop.ui.propose.auto}} | The loop builds these and every later proposal of this loop without asking. A switch on the same card turns this off later. |

The loop goes on once every proposal has an answer. If you press {{ui:loop.ui.action.resume}} without answering, it goes on without them. Accepting a proposal never changes the goal or the criteria. Every criterion is checked again after a proposal is built, and if one fails in a round of improvement, only that improvement is undone.

You decide this under {{ui:loop.ui.create.review}} when you start the loop.

- **{{ui:loop.ui.create.judge}}**: with {{ui:loop.ui.create.judgeAuto}}, an agent other than the one that does the work evaluates it. The same agent does it, in a new conversation, only when no other agent is installed and signed in. You can also name the agent. That agent also gives the [judgement after a pass](#after).
- **{{ui:loop.ui.create.propose}}**: choose {{ui:loop.ui.create.proposeAsk}} (the default), {{ui:loop.ui.create.proposeAuto}} or {{ui:loop.ui.create.proposeOff}}.

Claude or Codex looks up similar software on the web once per loop, and only the text of the goal is sent for that. The agent that proposes is sent the goal, the criteria and the changes (lines that look like secrets are masked), and reads a copy of the work, read-only. With {{ui:loop.ui.create.judgeOff}}, a loop that takes proposals still sends them to an agent chosen automatically. To send nothing, choose {{ui:loop.ui.create.proposeOff}} as well. Each look uses some of your usage.

Nothing is proposed for a goal that changes nothing for its users, such as a refactoring or a test fix. Loops started from the command line, and loops started on a connected computer, take no proposals either.

## After a pass: improvements and the independent judge {#after}
When you start, choose improvements under {{ui:loop.ui.create.after}} and the judge under {{ui:loop.ui.create.review}}.

- **{{ui:loop.ui.create.improve}}**: for each lens you choose among {{ui:loop.ui.lens.security}}, {{ui:loop.ui.lens.correctness}}, {{ui:loop.ui.lens.performance}} and {{ui:loop.ui.lens.ux}}, the bot works one more turn and every criterion is checked again. If a check fails, only that improvement is undone, so the passing state is kept. In a loop that takes [proposed directions](#directions), the turns for {{ui:loop.ui.lens.ux}} build the proposals you accepted.
- **{{ui:loop.ui.create.judge}}**: after the criteria pass, another agent reads the goal and the changes, read-only, and judges whether the goal was met. If it says no, its reason goes into another repair iteration, which is asked to add a test that shows each finding first. The next judge checks the previous judge's findings first, and small points the goal does not ask for are listed as notes that do not decide the verdict. A judge that says it could not read the files counts as no judgement, not as a no, and pauses the loop. Resuming a loop paused after three refusals, or running again a loop whose rounds ran out on a no, repairs the last findings at once. If you press {{ui:loop.ui.action.stop}} after a no, fix things in the bot pane yourself and then go on, your fix is checked and judged first. With {{ui:loop.ui.create.judgeAuto}}, the goal and the changes (lines that look like secrets are masked) may be sent to an agent from a different company than the one that did the work. Choose {{ui:loop.ui.create.judgeOff}} for no judgement.
- **{{ui:loop.ui.create.rubric}}**: optional items, one per line, for the judge to check as part of the goal. They are saved with the loop when it starts, so the bot doing the work cannot change them, and they are not sent when judging is off.

## Reading the result and merging {#finish}
When a loop ends, {{ui:loop.ui.final.title}} shows the goal, what was done, what changed, the result of each criterion and the changed files. {{ui:loop.ui.report.copy}} copies the summary as Markdown.

Finishing takes three steps.

1. **{{ui:loop.ui.finish.stepMerge}}**: look at the changes with {{ui:loop.ui.detail.reviewOpen}}, then merge the bot's branch into the original branch with {{ui:loop.ui.detail.merge}}. The original branch does not change before you merge. On a conflict the loop carries on by itself. The {{ui:loop.ui.merge.title}} line shows {{ui:loop.ui.merge.stage.resolving}} → {{ui:loop.ui.merge.stage.checking}} → {{ui:loop.ui.merge.stage.repairing}} → {{ui:loop.ui.merge.stage.merging}}: the bot brings in the original branch's changes and resolves the conflicts, the app checks the criteria again, the bot repairs any that fail, and once all pass it is merged without asking again. While it merges, a track of linked circles shows each stage; the current one spins and shows its time and which try it is. With no conflict the first stages show as skipped, and after the merge the {{ui:loop.ui.merge.stage.cleaning}} stage tidies away the bot's pane and worktree. The bot gets three tries; if that is not enough, or the app restarts, the line says why it stopped. Look at the bot's pane, then press {{ui:loop.ui.detail.mergeAgain}} to start again.
2. **{{ui:loop.ui.finish.stepRelease}}**: once merged, {{ui:loop.ui.finish.requestRelease}} asks once, then asks the agent pane of the main workspace to release the way the project does; you follow it in that pane. {{ui:loop.ui.finish.openTasks}} appears only when `.mighty.yaml` or the package scripts have a release or deploy task. {{ui:loop.ui.finish.openGit}} and {{ui:loop.ui.finish.openWorkMap}} take you to what comes next in the main project.
3. **{{ui:loop.ui.detail.closeLoop}}**: closes the bot, its pane and its worktree. If the tidy-up after the merge has not finished, the button turns into {{ui:loop.ui.detail.closeLoopWaiting}} and completes the loop when it ends. It stays that way when you come back from another window. The loop and its report are not deleted: they move to the {{ui:loop.ui.group.completed}} group of the loop tab. There, {{ui:loop.ui.completed.select}} lets you pick loops and **Delete** deletes them at once. The order is merge → complete → delete.

If you do not want the result, {{ui:loop.ui.action.discard}} removes the unmerged changes together with the loop and its bot. It asks first. {{ui:loop.ui.action.forget}} keeps everything when there is unmerged work.

## For the next loop {#next-loop}

When a criterion failed, the judge refused or an improvement was taken back during a loop, its record is read once after it ends for one thing that would help next time. If there is one, the loop's detail shows the {{ui:loop.ui.point.title}} card: when it matters, what to do, and which entries of the record show it. An answer that cites something the record does not have is thrown away, so often no card appears.

- {{ui:loop.ui.point.save}} keeps it in this project's shared memory and passes it to the next loops with their first request, as reference. Use {{ui:loop.ui.point.edit}} to change the text first.
- {{ui:loop.ui.point.drop}} keeps none of the text.
- One loop gets at most three: pinned ones first, then the newest. You can switch saved points off or delete them one by one in this card and when you create a loop. Turn off {{ui:loop.ui.create.usePoints}} there to give that loop none.
- The goal, the criteria and the guard stay as they are, and the judging agent is not shown the points.

The agent that judged last looks for the point, or the agent that did the work when nobody judged. It is sent the goal, the criteria, the failures and the points already saved once (values that look like secrets are masked), which uses a little of its quota. You can also save or drop the point from this card on the phone and in a [web browser](remote.md#web). Switching saved points off and deleting them is done only on the computer.

## When the usage limit is reached {#usage-limit}
When the bot's agent reaches its usage limit, the loop does not fail: it pauses and shows when the limit resets. If {{ui:settings.labs.usageLimitToggle}} is on in the {{ui:settings.nav.labs}} tab of Settings, you can turn on {{ui:loop.ui.fallback.toggle}} for a loop so that another signed-in agent goes on with it. This part is experimental.

## Loops on another computer {#remote}
When you [connect to another computer](remote.md#mirror), its loops appear in the {{ui:loop.ui.tab}} tab in a group named "Remote · computer name". The loops run on that computer, with its bots and checks; from this computer you watch and steer them.
- Click a loop to see its goal, criteria and current state, and to {{ui:loop.ui.action.pause}}, {{ui:loop.ui.action.resume}}, {{ui:loop.ui.action.stop}}, send a note, merge or {{ui:loop.ui.action.complete}}. A merge happens in that computer's repository.
- When you start a loop and pick "name · Remote · computer" as its workspace, the loop starts on that computer. The agent has to be one signed in on that computer.
- If the connection drops, the loops stay as last seen and can't be steered. Once reconnected, they catch up.
- That computer must have {{ui:settings.remote.allowFullAccess}} on for its loops to show and be steered, because a loop runs the commands its criteria name. If it is off, the group says why.
- Each iteration's detailed record is seen on that computer.

## On the phone and the web {#phone}
{{platform:phone}} The phone app's {{ui:loop.ui.tab}} tab, along the bottom, shows the loops of the connected computers with their state, what they are doing now and their iteration records. You can start, pause, continue, stop and merge a loop. You can also choose [improvement and the independent judge](#after) when you start one, answer [proposed directions](#directions), and save or drop what a finished loop found [for the next loop](#next-loop). If loops are off on the computer, they do not appear on the phone either. Loops of the other computers that computer is [connected to remotely](remote.md#mirror) appear too, tagged with the computer's name, to view only.

In a [web browser](remote.md#web) with permission to run work, you make the same choices when you start a loop and answer the same cards. Merging and deleting are done on the computer or the phone.

## Command line and automation {#cli}
Loops can also be driven with the [mighty command](settings.md#cli). Loops must be on in Settings.

```sh
mighty loop start <pane> --goal "Login tests pass" --check "test=npm test" --max-iterations 10 --warn-minutes 360
mighty loop status
mighty loop stop <loop id>
mighty loop note <loop id|@bot> "The API response format changed"
```

Select {{ui:loop.ui.create.freshContext}} when creating a loop or add `--fresh-context` to start a new conversation from the first request onward. Each subsequent iteration receives the goal, check results, a summary of the last answer, changed file paths and pending notes. By default the loop keeps the same conversation.

`mighty loop start` runs the loop in the pane you name. In that case no bot or worktree is made: the work happens in that pane's folder, so there is nothing to merge.

When a loop ends or is merged, the events `loop.passed`, `loop.failed`, `loop.stopped`, `loop.paused` and `loop.merged` are raised. A trigger in [Schedules and triggers](settings.md#schedules) can take one of them and run what comes next.
