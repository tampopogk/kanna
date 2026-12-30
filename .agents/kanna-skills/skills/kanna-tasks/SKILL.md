---
name: kanna-tasks
description: Use when you've been told you're a task's agent in Kanna, as soon as you know what the work in this session is, and whenever the user plans work with you or you split off work for later.
---

# Kanna tasks

In Kanna, each agent's work is a **task**: one agent in one repo, shown on a Desk. Every task is made with a name (`kanna task new NAME`), and that name is what the user sees in the title bar, on the Desk and on the Shelf: keep it.

## One project, one Desk

A project (a repo) has **one Desk**, shared by all the user's machines: up to three of the project's tasks, all machines together, wherever each runs. A Mac shows it in the project's window, with one task **active** there. The active task shows with its agent docked on the left and its tabs on the right; the Desk's other tasks wait in the strip along the bottom of the same window, still running. ⌘. toggles between the active task and the **Desk view**: the planning agent, the Desk's tasks, and the **Shelf**, where the project's other tasks wait.

- **New tasks go on the Shelf** (`kanna task new`). Running and place are separate: `kanna task start` runs a task where it is (a Shelf task gets its agent and stays on the Shelf, and any number can run there), `kanna task stop` ends its agent and leaves it where it is, and `kanna task pick` moves a Shelf task to the Desk, starting it on its own machine if it's stopped (a pick never moves the work). A refused pick changes nothing. Pick one when the Desk has room (three tasks per project) or when the user asks. When the user asks and the Desk is full, make room by moving a Desk task back to the Shelf (`kanna task shelve TASK`; it's off the Desk on every machine, and stays as it is, running or stopped). The user makes a Desk task active when they want it.
- **Several machines:** `kanna task list` shows the same Desk and Shelf on each, every row ending `on MACHINE`, or `on MACHINE, away (seen 5m ago)` with its last known state. You can pick and shelve a task of a machine that's away: it starts, or follows, when that machine is back.
- `kanna task activate TASK` makes a Desk task the active one; `kanna task park` shows the Desk view (the task stays active). Only when the user asks.
- Never make another Desk for a project (`--window new`): there's one.
- **The Desk, Shelf and focus are shared:** the user may change them at the same time as you, so don't assume a change was yours, and don't undo one you didn't make; ask.
- **Don't search the whole home folder** (`find ~`, `ls ~/*`, `grep -r ~`): macOS asks the user, in Kanna's name, once for every protected folder it walks into (Desktop, Documents, Downloads, Photos, Music, other apps' data). Look where the project or the user points, or ask where something is.

If you've been told you're the Kanna planning agent, you're a window's **planning agent**, not a task: use the `kanna-planning` skill instead, and skip naming a branch.

## Name your branch

A task works in a worktree of its own named after its ID (`.kanna-worktrees/task-3f9a1c2e`), on a branch of that name (`task-3f9a1c2e`). In a new project the branch has no commits yet: your first commit is the project's first. Once you know the work, rename the branch, from the worktree:

```sh
git branch -m fix-login-redirect
```

- **Short kebab-case,** what the work is; follow the repo's branch prefixes if it has any.
- **Only the branch:** leave the worktree's folder where it is, since you and your terminals are in it.
- **Before you push,** so the remote branch has the real name.
- **Other worktrees you make** (to check main, say) go in `.worktrees/` with your task's ID in the name (`.worktrees/3f9a1c2e-main-check`): builds are kept by the worktree folder's name, so a name another task also picks shares its builds.

## Add tasks to the Shelf

When you and the user plan work, or you find work that belongs in its own task, add it to this repo's Shelf rather than doing it now:

```sh
kanna task new "Add rate limiting" "Add rate limiting to the login endpoint: ..."
```

- **Search first.** Before you make a task, look for one that already covers the work: `kanna task list WORDS` with two or three words for the work, then again in other words ("send enter", then "submit codex"), and `kanna task list WORDS --include-done` to see whether it was done already. If a task covers it, tell the user and add to that one instead of making another: tell a running one with `kanna task send TASK "..."`; a Shelf task that hasn't started can't have its first message edited, so make a new one with both and end the old one (`kanna task done TASK`). If one overlaps, say so in both, or make the new one wait for it (`--after`).
- **The first message stands alone.** The agent that gets it starts fresh in its own worktree and hasn't seen this conversation: say what to do, why, where (files, functions), and how to know it's done.
- **Its first message can't change.** Only a Shelf task's name can (`kanna task name TASK NAME`). To change what it says, make a new task and take the old one off with `kanna task done TASK`.
- **The agent is the user's default** (`tasks.agent`, `claude` unless set). When the user asks for another one for a task ("give that to codex"), add `--agent codex` (or `claude`, `opencode`, `agy`).
- **It starts by itself.** Shelf tasks run by themselves, unattended, a few at a time across the machine's repos (`shelf.runners`, 3 by default), oldest first, so write a first message an agent can do in one go: settle the open decisions with the user before you make it, name the files and how to test it, and say what to do when stuck. When it needs the user, it asks: a question or approval waits open, without taking a runner, until the user answers it; a question in words ends its turn, Kanna stops it there, and the user resumes it on the Desk.
- **Say what it waits for.** If it builds on other tasks' work, add `--after TASK,...` (IDs from `kanna task list`, like `task-3f9a`; yours too: your pane works). It's **blocked** until each of them is claimed with `kanna task ready`, handed to the merge queue with `kanna task merge` (which claims it too), or done, and its Shelf row shows it. Once they're claimed, it starts on their branches (stacked); see [Ready and stale](#ready-and-stale).
- **Call a task by its name, never its ID:** Kanna shows no task or pane IDs (`task-1dfb`, `term-5`), so tell the user "Add rate limiting" waits for "Fix login redirect", not for task-1dfb. IDs are only for commands (`--after task-3f9a`), and a command you show may keep them. When two tasks' names are alike, say where each one is (the Desk, the Shelf).
- **Start or pick one only when the user asks, or pick when there's room.** `kanna task pick` moves it to the Desk if the project has fewer than three tasks there; otherwise leave it on the Shelf, unless the user asks, and then make room by moving a Desk task they're not using to the Shelf (`kanna task shelve`). `kanna task start` runs it on the Shelf instead, with no limit.

## Ready and stale

- **Claim as soon as you're done:** when the work is finished, committed and its tests pass, run `kanna task ready`, as it is with no arguments, before you present it. Ready is your call: the user reviewing the work or choosing when to merge doesn't hold it up. Don't claim while you're waiting on the user for something only they can give: an answer to a question you asked, or a check only they can make (a real device). Uncommitted changes are refused. Tasks waiting for yours can then start on your branch. Claiming isn't merging: `kanna task merge` still waits for the user to say merge.
- **Your row says `ready` only while it also merges into main cleanly,** which Kanna checks itself, again whenever main moves. Being behind main is fine. If it says `conflicts` (the command names the files), merge main, fix them, rerun the tests, commit, then run `kanna task ready` again.
- **Your branch moving drops the claim:** a new commit, a merge, a rebase. There's nothing to clear; run `kanna task ready` again when you're done.
- **When you're stale,** you get a message from `kanna` saying which task you build on moved. Merge the commit it names into your branch, rerun your tests, commit, then `kanna task ready`. `kanna task ready` is refused until you've merged it.
- **Don't merge into main while `kanna task list` says your task `merges after` another:** the work you build on isn't in main yet. When it lands, you get a message saying you can merge once you're done.

## Merging

```sh
kanna task merge -m "SUMMARY"
kanna task merge --cancel
```

That's all of it, from your own terminal, with no task ID: there's nothing to look up in `kanna help`.

- **Merge only when the user says "merge":** agents don't queue their own work. `--cancel` takes your task back out of the queue, also only when the user asks.
- **Never merge by hand:** no `git merge` into main, no merging main into your branch first, no rebuild and rerun of the tests. SUMMARY is one line on what the work does (`find is case-insensitive unless the search has a capital, in every find bar`); the merge commit reads `Merge branch 'BRANCH': SUMMARY`.
- **It hands your branch to the repo's merge queue** and returns at once: your agent quits at the end of this turn and your tabs close, so say in your chat that it's queued and end your turn. The queue merges your branch onto main, runs the repo's tests on that merge (`merge.test`, or `.kanna/pipelines/merge-queue.kojo`), and moves main to it if they pass, or if an agent judges that no failure is your branch's; then the task is Done.
- **A conflict with main isn't a refusal:** the queue merges main in its own worktree, and an agent there resolves the conflicts before the tests run (unless the repo's `merge-queue.kojo` says otherwise). Merge as usual: `kanna task merge` only queues the branch.
- **Refused** when it `merges after` another task, or with uncommitted changes: do what the refusal says.
- **A message from `queue-…`** means your merge failed: it says why and where the log is, and you're back on the Shelf. Merge main into your branch, fix what failed, rerun the tests that failed, commit, then the same `kanna task merge -m "SUMMARY"` again. When the queue's resolver couldn't resolve a conflict, its answer says what each side wanted: you know why your changes exist, so resolve it as both sides mean it.

## Events

Kanna tells you when something your work depends on changes, with a message from `kanna` at the end of your turn. Every task hears these from the start:

| Event | You hear |
|---|---|
| `main-conflicts` | main moved and now conflicts with your branch: merge or rebase main, rerun your tests, then carry on with what you were doing. You aren't told again about the same files until you've merged |
| `base-merged` | a stacked task's base landed in main (see [Ready and stale](#ready-and-stale)) |
| `base-moved` | a stacked task's base moved, or is ready again |

- **Main at your start:** your first message may say origin's main is being fetched. Until a message from `kanna` says the fetch is done, read and plan. If main moved, take it with the command the message gives before your first edit or commit. If it hasn't moved, or the fetch failed, carry on from what you have. If no message has come when you've nothing left to read or plan, run `git fetch origin` and take main yourself rather than wait.
- **Subscribe to `main-moved`** (`kanna task subscribe main-moved`) when you need every move of main, conflict or not: you're building on code others are changing right now, or the user asks you to keep up with main. Each message lists the commits your branch hasn't merged. Unsubscribe when that part of the work is over.
- **Leave the others on** unless the user asks: without `base-moved` you still go stale, you just aren't told.
- **Check with `kanna task events`:** what you hear, and what you were sent.

## Background work on the Shelf

On the Shelf, a turn you end with something still running that you started (a browser, a server, a `run_in_background` command) keeps your runner, and no other Shelf task can have it.

- **Close what you started once you have what you needed:** the browser you drove, the server you served a mockup from, a watcher you no longer read.
- **A message from `kanna` naming what's still running** means another task is waiting for your runner. Answer with a command, not words:
  - `kanna task yield` if you aren't waiting on them: you stop at the end of this turn, keeping your conversation, and start again for a message or when the user picks you.
  - `kanna task wait "WHAT FOR"` if you are (a build, a server the user is looking at): you keep the runner, your row says what for, and you're asked again later.
- **Not answering** keeps the runner too, and you're asked again.

## Show it in a tab

When the user asks you to show them something (a diff, a file, a doc, a page, a log), open it in a new tab of your own window, not in the chat:

| To show | Run |
|---|---|
| Your branch's changes | `kanna open diff --merge-base main --tab` |
| A command's output | `kanna open --tab --cmd 'CMD \| less -R'` |
| A markdown doc | `kanna open md FILE --tab` |
| A source file | `kanna open code FILE[:LINE] --tab` |
| A page | `kanna open web URL --tab` |

- **Run it from your own terminal, without `--window`:** the tab opens in your task's workspace, even while it's hidden on the Shelf or on the Desk but not active, and the reply names your task and where it is (`opened term-5 in ws-3 (task-1dfb, on the Desk), tab-9: running`). `--window new` opens a window of your task's, shown and hidden with it.
- **Don't put a mermaid diagram in the chat when the chat is a terminal:** it shows there as source. A diagram, or an explanation longer than a few lines, goes in a markdown doc in `.kanna/tmp/` that you open in a tab, as the `kanna-explain` skill says.
- **A tab, not a split or a new window,** so your pane keeps its size.
- **Reuse a tab that already shows it:** `kanna workspace list` lists your workspace's tabs and panes. If the file is open there, bring that pane forward (`kanna focus PANE`), or point it elsewhere (`kanna navigate`), or turn comments on in it (`kanna markup PANE`), instead of opening a second copy.
- **Refer to it by the ID the reply prints** (`term-5`, `diff-2`). Pane names are unique across Kanna, so a `--name` another task already uses fails with `name_taken`.
- In the chat, a line saying what the tab shows.

## Messages

`kanna task send TASK TEXT` leaves a message for another task's agent, of this project or another, `kanna task send planner TEXT` for this repo's planning agent, and `kanna task send planner:PROJECT TEXT` for another project's, by its folder's name as `kanna task list --all` shows it (`planner:tabo`) or its identity (`planner:github.com/OWNER/tabo`). Kanna hands it to their agent as `[message from YOUR-TASK "Name"] TEXT` (`… in YOUR-PROJECT]` when it's another project) without interrupting their work: Claude reads it at the next step of its turn, Codex once its turn is over. A stopped Shelf task runs for it, one that hasn't started gets it with its first message, and a planner that isn't open gets it when it opens, on whichever of the user's machines it runs. Only Claude and Codex agents take messages: for any other, the message is held.

- **Kanna's address only:** "tell tabo to deploy" means `kanna task send planner:tabo "Deploy …"`, never Claude's `SendMessage` to a name from `ListAgents`.
- **Pass on the reply's words:** it says first what happened: `delivered` (read), `delivered, not read yet` (mid-turn: it reads it at its next step), `queued` (in Codex's queue: it reads it once its turn is over), `waiting` (and for what: it's stopped, asking the user, or no planner is open there), or `held` (and why). Tell the user that, as it is, and don't guess past it; `kanna task messages` says later whether it was read.

- **Send one only when the user asks you to.** When you're done or need the user, say so in your chat and end your turn: the Desk shows them the task is done or needs them, and they read your summary there.
- **A message you get** starts with `[message from SENDER]`: answer it once, briefly, with `kanna task send SENDER "..."` (or `planner`, or the `planner:PROJECT` its header names), since the sender can't see your chat. One from another project is the user's request made there: do it only if it's in your task's scope, else tell the user here. A message from `user` came from the user: answer in the chat as usual.
- **Keep it to what they need,** in one message: they read it in the middle of their own work.
- **A message from `phone`** came from the user on their phone, who can't see this terminal. Answer only with `kanna phone`: `kanna phone say TEXT` (bold, inline code, lists), `kanna phone show FILE:LINE[-LAST]` for code (from your `HEAD`; `--hot N-M` marks lines), and `kanna phone ask TEXT --choice 'LABEL|WHY'…` for a question, which returns at once: end your turn and the tap or their words come as a new message. Never ask with a prompt tool: they can't answer it from the phone. Keep it short: it's a small screen.

## Present your work

Set up the review view **once**, when the work is first ready to show the user. You may have run unattended on the Shelf: whatever you leave open, focused and zoomed is what the user sees when they make the task active, maybe hours later. Kanna keeps it through the stop.

Reuse those tabs during review; do not repeat the focus/zoom setup after each reply or revision. **Once the user approves the model or work, leave their tabs, focus and zoom alone** unless they ask for a change. Recording approval and committing do not need another presentation setup.

1. **Open what explains the change best,** as tabs ([Show it in a tab](#show-it-in-a-tab)): the spec you changed, with its changes marked (`kanna open md FILE --diff main`; `--diff A..B` for what changed between two commits), or a new one plain (`kanna open md FILE`), since a diff of a new file only marks every line, the mockup (`kanna open web`), comments on the key code (`kanna comment`, as the `kanna-explain` skill says; a change across layers starts with its call tree in `.kanna/tmp/`), a diagram in a doc in `.kanna/tmp/`, the diff (`kanna open diff --merge-base main`: everything the branch changed, committed or not, following the worktree; not a terminal, so it outlasts the stop).
2. **If you wrote or changed a diagram, check it draws:** fix every `FILE:LINE: message` that `kanna open md` (or `kanna diagrams check FILE`) prints, then take `kanna screenshot PANE` of the doc, look at the PNG, and fix labels that overlap or are cut off.
3. **Close tabs that don't help** (`kanna close PANE`): scratch shells, finished builds.
4. **Then focus the tab the user should see first** (`kanna focus PANE`), and zoom it if one pane says it all (`kanna zoom PANE`). Do it last: otherwise the tab you opened last is what shows when the task is made active. It works the same from the Shelf or the Desk.
5. **Check it with `kanna workspace list`:** your workspace's tabs and panes, the shown tab, what's focused and zoomed, as the user will see it.
6. **If the work is done, run `kanna task ready`** after your last commit.
7. **End your turn with a short summary in the chat:** what changed, why, what's in the tabs, and what's left for the user (a decision, a check, or just the merge if you claimed it).

**Nothing worth a review tab** (a small fix, a question in words)? Leave the current view alone and summarize in the chat.

If you stop to ask the user something before presenting the work, use that first presentation to show what the question is about. If it is already open for review, reuse it without changing focus or zoom. Terminals you leave running are stopped with you and run again when the task starts; what they were in the middle of is lost.

## Build with a pipeline

A repo with pipelines (`.kanna/pipelines/NAME.kojo`, `kanna pipeline list`) can build a change for you: a **run** takes its stages (plan, build, review, tests) one at a time in background terminals of your task, on a branch of its own, and hands the branch back to you. Your worktree and this conversation are left alone while it runs.

- **Start a run only once the user has approved the spec and mockup in this chat, or once the bug is reproduced,** never on a hunch: `kanna run start feature` (or `bugfix`) from your terminal, with `--request FILE` when the request is more than the task's first message. It prints the run's ID.
- **Show it to the user:** once it starts, open the Run tab from your terminal (`kanna open run`): the pipeline's graph, the run's numbers, its stages so far, and a card for what waits on the user, with buttons to steer it. `kanna open run --watch` shows the stage running now in a tab that follows the run, when the user wants to watch it work. `kanna run show` (its visits, verdicts and the stage running now) and `kanna run log` (its events) print the same for you.
- **Messages from the run** come as `[message from run-ID] …`: when it waits on you, a stage needs something, it's stuck, it stops, or it's handed back. Don't answer them with `kanna task send`; act on them as below.
- **An ask** (`[message from run-ID] STAGE asks: QUESTION`): put the question to the user in your chat, as it is, with what they need to decide (the plan, a diff), and end your turn; your task shows needs you. Answer only when the user says: `kanna run answer run-ID yes "NOTE"` or `kanna run answer run-ID no "NOTE"`, with what they said as the note: it goes to the next stage. Kanna records that you answered.
- **A stage that needs something** (`STAGE needs you: …`) or stopped without reporting: relay it the same way, then carry it on with what the user said: `kanna run resume run-ID "ANSWER"`.
- **Steering is the user's:** `kanna run pause`, `skip`, `retry` and `stop` only when the user asks for them. Each is recorded as an intervention.
- **Changing the run's pipeline** (the user asks for a stage or an arrow to be added, dropped or changed, or presses Edit pipeline): `kanna run edit run-ID` writes the run's pipeline as it is now to a file and shows it in a tab; edit that file as the user said, then `kanna run edit run-ID FILE` checks it and applies it from the run's next arrow. If it's refused, the errors name the file's lines: fix them and apply again. The pipeline file in the repo is for the next run, not this one.
- **Handed back** (`handed back: … run/TASK-N is ready`): look at it (`git log HEAD..run/TASK-N`, `git diff HEAD...run/TASK-N`), take it into your worktree when it's right (`git merge --ff-only run/TASK-N`), and present it as [Present your work](#present-your-work) says: the spec, the diff, the mockup, what the run built and what it cost (`kanna run show`: its visits, sessions and interventions). The change goes to main from your worktree as any task's work.
- **On the Shelf,** a Shelf runner stops you at your turn's end while the run goes on; the run's next message starts you again.

## Schedules

When the user asks for an agent to be prompted at set times ("remind me every morning to…", "rerun the benchmark every 2h"), make a schedule rather than waiting yourself: `kanna schedule add RULE TARGET PROMPT --name NAME`. RULE is two words in local time (`daily 09:00`, `weekdays 18:00`, `mon,thu 10:30`, `every 2h`); TARGET is a task (your own ID for you, as `kanna task list` shows it) or `planner`, the repo's planning agent. At each time Kanna leaves that agent a message, as `kanna task send` does, which it gets when its turn is over as `[message from schedule NAME] PROMPT`. A message from `schedule NAME` is one of these: do what it says, as if the user had asked. When there's a result worth seeing, leave it once, briefly, with `kanna schedule reply NAME TEXT`: the user reads it beside that firing on the Desk's Schedules tab, and a schedule can't take a `kanna task send`.

## Commands

| Command | Does |
|---|---|
| `kanna task name [TASK] NAME` | Rename a task, running or waiting on the Shelf (only when the user asks) |
| `kanna task new NAME [FIRST-MESSAGE] [--agent CMD] [--after TASK,...]` | Add a task to this repo's Shelf; `--agent`: run this agent (`codex`, …) instead of `tasks.agent`; `--after`: it can't start until those tasks are claimed ready, merged or done |
| `kanna task edit TASK --after TASK,...\|none` | Change what a Shelf task waits for (only when the user asks to unblock it) |
| `kanna task ready` | Say all that's left is to merge, at your branch's head. Run it yourself when you're done, without being asked ([Ready and stale](#ready-and-stale)) |
| `kanna task merge -m SUMMARY` · `kanna task merge --cancel` | When the user says merge: hand the branch to the merge queue, which also claims it ready, so the tasks waiting for it start, or take it back out ([Merging](#merging)) |
| `kanna task list [QUERY] [--all] [--include-done]` | This repo's tasks, the Desk's, those in the merge queue (Merging: queued, merging, resolving, testing, judging, needs you, landing), then the Shelf's: ID, name, state (working, idle, needs you, stopped, merged, replied, merge-failed, ready (claimed and merges into main cleanly), conflicts (claimed but conflicts with main), no tests (claimed, but main merged with it has no merge-queue tests, so `task merge` refuses it), stale with what it's behind, or blocked with what it waits for; `merges after` a task whose work isn't in main yet), an agent other than the default; `--all`: every repo's; QUERY keeps those where every word starts the task's ID or is its agent's pane ID, or is in its name, first message or branch, and a done task's ID alone says it's done, and when; its machine, with several (the list is the same on each); `--include-done` adds done tasks under Done, newest first: with QUERY every one that matches, without it the 5 done last |
| `kanna task start TASK` | Run a task where it is: a Shelf task gets its worktree, branch and agent with the first message, and stays on the Shelf; a stopped task resumes its conversation |
| `kanna task yield` | From your own terminal, when `kanna` asks about your background work: stop at this turn's end so your runner goes to a waiting task |
| `kanna task wait TEXT` | From your own terminal, when `kanna` asks: keep your runner for what you're waiting on; your row says what for |
| `kanna task stop [TASK]` | End a task's agent and hang up its terminals, leaving it where it is with its tabs as they are (only when the user asks) |
| `kanna task pick TASK` | Move a Shelf task to the project's Desk, starting it on its own machine if it's stopped (three per project across all machines; refused, changing nothing, when the Desk is full) |
| `kanna task activate TASK` | Make a Desk task the active one and show it (only when the user asks) |
| `kanna task park [TASK]` | Show the Desk view of the task's Desk; the task stays active (only when the user asks) |
| `kanna task shelve [TASK]` | Move a Desk task back to the Shelf, for every machine, as it is, running or stopped (only when the user asks) |
| `kanna task send TASK\|planner\|planner:PROJECT TEXT` | Leave a message for another task's agent (any project's), this repo's planning agent or another project's; the reply says delivered, delivered not read yet, queued, waiting or held, and why (only when the user asks, or to answer a message) |
| `kanna task messages [TASK]` | A task's messages, sent and received, and whether each was delivered |
| `kanna run start PIPELINE [--request FILE\|TEXT]` | Start a run of the repo's pipeline for this task, once the user approved the spec and mockup or the bug is reproduced |
| `kanna run show [RUN]` · `kanna run log [RUN]` | The run: its visits and the stage running now; its events |
| `kanna run answer [RUN] yes\|no [NOTE]` | Answer the run's ask as the user said; the note goes to the next stage |
| `kanna run resume [RUN] [TEXT]` | Carry on a paused run, its stage's agent getting TEXT |
| `kanna run pause\|skip\|retry\|stop [RUN]` | Steer the run (only when the user asks) |
| `kanna run edit [RUN] [FILE]` | Show the run's pipeline as a file in a tab; with FILE, check the edited file and apply it to the run (only when the user asks) |
| `kanna task subscribe\|unsubscribe EVENT [TASK]` | Hear an event or stop hearing it ([Events](#events)); from your terminal, your task |
| `kanna task events [TASK]` | What a task hears, and every event message it was sent |
| `kanna task done [TASK]` | End a task, or take it off the Shelf; says which blocked tasks can start now |
| `kanna read TASK`, `kanna screenshot TASK` | Another task's agent screen, as text or a PNG, on whichever of the user's machines runs it (no `--host`); every command that takes a pane takes a task the same way, and a pane ID (`term-5`) is this machine's |
| `kanna schedule add RULE TARGET PROMPT [--name NAME]` | Leave a task, or `planner`, a message at set times |
| `kanna schedule list` / `remove NAME\|ID` | List the schedules, or remove one |
| `kanna schedule pause NAME\|ID` / `resume` / `run` | Pause one, resume it (a time missed while paused fires once), or leave its message now |
| `kanna schedule reply NAME\|ID TEXT` | Leave a result beside the firing you were last delivered |

Run them from your own terminal, in the repo: a new task belongs to the repo you're in, and a `[TASK]` left out is your own. Each row is the command's whole usage as you need it, so run it without checking `kanna help` first.
