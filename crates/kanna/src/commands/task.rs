use super::{caller, repo_here, usage, Call, Command, Flow};
use crate::output::{self, ago, join, lasting, tilde};
use crate::target::Session;
use kanna_client::Failure;
use serde_json::{json, Value};

pub const COMMAND: Command = Command {
    name: "task",
    group: "Tabs and windows",
    summary: "Make, edit, list, start, stop, yield, set up, pick, shelve, activate, park, name, message or end tasks: an agent docked with its tabs, on its project's Desk or Shelf, the same on all your machines.",
    usage: "kanna task new NAME [FIRST-MESSAGE] [--agent CMD] [--after TASK,...] [--on MACHINE,...]\n       kanna task edit TASK --after TASK,...|none\n       kanna task ready [TASK]\n       kanna task start TASK\n       kanna task stop [TASK]\n       kanna task yield\n       kanna task wait TEXT\n       kanna task setup [TASK]\n       kanna task pick TASK\n       kanna task shelve [TASK]\n       kanna task move TASK MACHINE\n       kanna task list [QUERY] [--all] [--include-done]\n       kanna task activate TASK\n       kanna task park [TASK]\n       kanna task name [TASK] NAME\n       kanna task send TASK|planner|planner:PROJECT TEXT\n       kanna task messages [TASK]\n       kanna task subscribe|unsubscribe EVENT [TASK]\n       kanna task events [TASK]\n       kanna task done [TASK] [--keep]\n       kanna task merge [TASK] [-m MESSAGE]\n       kanna task merge --cancel [TASK]",
    options: &[
        ("--agent CMD", "new: the agent to start (default: claude)."),
        ("--after TASK,...|none", "new, edit: the tasks it waits for; it can't start until each is done or ready. edit: replaces the list, and none clears it."),
        ("--on MACHINE,...", "new: the machines it may run on (see `kanna machine`); without it, any of your machines with a clone of the repo and a free runner."),
        ("--include-done", "list: also the done tasks, newest first: with QUERY, every one that matches; without, the 5 done last."),
        ("--keep", "done: end it without the repo's tasks.teardown, keeping its worktree and branch."),
        ("-m, --message MESSAGE", "merge: the merge commit's message (default: Merge branch 'BRANCH': NAME)."),
        ("--cancel", "merge: take the task out of the merge queue, back to the Shelf, stopped."),
        ("--all", "list: every repo's tasks, not only the one you're in."),
    ],
    notes: "A task is a window's docked pane (usually an agent) and its tabs. TASK is its ID as kanna task list shows it (task-1dfb: the first 4 of its 8 hex digits, more if another task starts the same way), any start of the ID that only one task has, with or without task- (1dfb), the full ID, or its agent's pane name or ID; its worktree and first branch are named after its full ID. A project has one Desk and one Shelf, the same on all your machines, and the Desk holds up to three of its tasks. Pick and shelve work on a task whichever machine has it, from any of them: it starts on its own machine, and one that's away follows when it's back. A pick that's refused (the Desk is full, or the task is done, blocked, moving or in the merge queue) changes nothing. Activate and park are Kanna.app's, which the CLI starts if it isn't running: activating shows the task as it was on the Desk your terminal is on, else on its project's Desk (the one Kanna.app had in front last), else a new one, and the task active before stays on the Desk; activating a task a Desk shows brings that window forward instead. Parking (⌘.) shows its Desk's Desk view, the planning agent with the Desk's tasks and the Shelf, and the task stays active and running. Done closes the task's panes, ending its agent and terminals; its Desk shows the Desk view. Whether a task runs and where it is are separate. Start runs a task where it is: a Shelf task gets its worktree, branch and agent and stays on the Shelf, running, and any number can run there; a stopped task's agent comes back, and a claude agent resumes its conversation. Stop ends a task's agent and hangs up its terminals, and leaves it where it is, its tabs, focus and zoom as they were and its worktree and branch kept; starting it again reruns the terminals that were running. Pick (Move to Desk) moves a Shelf task to the Desk, starting it if it's stopped. Shelve (Move to Shelf) moves a Desk task back to the Shelf as it is, running or stopped, freeing its place on the Desk. The old verbs defer and pull still work, as shelve and activate. A Shelf task can wait for other tasks (--after): it's blocked, and starting or picking it is refused until each is done or ready (claimed with `task ready`, or in the merge queue, since `task merge` claims it too); `task edit` changes what it waits for until it starts, and `task done` names the tasks it frees. `task ready` claims a started task's work finished at its worktree's head: all that's left is to merge, the tests pass, nothing waits on you (refused with uncommitted changes, or while a base's head isn't in its branch). The claim drops by itself when its branch moves; `task ready set` and `task ready clear` are gone. Its row says ready only while Kanna sees it merge into main cleanly and it isn't stacked, conflicts when it's claimed but conflicts with main, and merges after its bases while it's stacked on work not in main. A blocked task whose blockers are claimed (and not stale) starts stacked on them: from the one blocker's claimed head, or from main with each one's merged in (if they conflict, it stays blocked). A stacked task is stale while a base's current head isn't in its branch: it gets a message from kanna to merge it, rerun its tests and run `task ready` again, and merging it clears the staleness at once. Once a base is in main, the task is told nothing it builds on is outside main any more. A repo's tasks.setup (`kanna config schema`) runs in a new worktree's agent terminal before the agent starts, once per worktree; if it fails the task stops, `task start` starts the agent anyway, and `task setup` runs it again (in a Setup tab of a running task). Done runs tasks.teardown in the task's agent pane, its tabs closed: the task is Done once it succeeds, and a merged task's worktree and branch are removed (an unmerged one's kept); if it fails, the task stays where it is with its pane showing why, `task done` runs it again and `task done --keep` ends the task without it. A task's name is its docked pane's name, and a Shelf task's own until it starts; `task name` sets either, and a Shelf task keeps its new name when it starts. A Shelf task's first message never changes: to change it, make a new task and take the old one off with `task done`. Send leaves a message for a task's agent (any project's, by its ID), for the repo's planning agent (planner), or for another project's planning agent (planner:PROJECT: the project's folder name, or its identity such as github.com/OWNER/REPO), on whichever of your machines runs it, from the task you run it in, the planner, or else you: Kanna hands it to the agent as [message from SENDER] TEXT, SENDER naming the sending project when it's another (task-5e2c \"Name\" in PROJECT, or planner:PROJECT, which is also the address to answer), never by typing into its prompt: Claude reads it at the next step of its turn, and Codex gets it once its turn is over, several at once together, oldest first; neither gets it while it asks you something. A task that hasn't started gets it with its first message, as one more [message from SENDER] after it, and doesn't start for it. Send waits up to 6 seconds for the agent to take it and then says what happened, first word first: delivered (read), delivered, not read yet (mid-turn: it reads it at its next step), queued (Codex, mid-turn), waiting (asking the user, stopped, no planner open) or held (and why); a planner that isn't open isn't started for it. A message to another machine is kept on both: `task messages` lists it here as sent there, with its state there. A stopped Shelf task with a message runs for it, as one of this machine's shelf.runners, and a running one gets it rather than being stopped at its turn's end; a stopped Desk task gets it when you start it; a done task takes none. `task messages` lists a task's messages, sent and received, delivered or waiting, or every message. Run from a task's terminal, `task park`, `task name` and `task done` mean that task, and `kanna open`, `kanna comment`, `kanna focus` and `kanna zoom` act in its own workspace, which a Desk shows while the task is active on it.",
    examples: &[
        ("kanna task new \"Fix the page_comments pinch\" \"The mark drifts when you pinch; find out why and add a test\"", "Add a task to this repo's Shelf."),
        ("kanna task new \"Release notes\" \"Write the 0.9 notes\" --after 1dfb,c0ff", "Add a task that can't start until task-1dfb and task-c0ff are done."),
        ("kanna task edit task-3f9a --after none", "Let a blocked task start: it waits for nothing now."),
        ("kanna task new \"UI tests\" \"Run the iOS UI tests and fix what fails\" --on mini", "Add a task that only the machine named mini takes."),
        ("kanna task start 3f9a", "Start a Shelf task where it is: its own worktree and branch, and its agent with the first message."),
        ("kanna task pick 3f9a", "Pick a task off the Shelf onto the Desk, starting it if it's stopped."),
        ("kanna task stop 3f9a", "End a task's agent and hang up its terminals, leaving it and its tabs where they are; start it again to resume its conversation and rerun its terminals."),
        ("kanna task yield", "From a Shelf task's terminal, when Kanna asks about the background work you left running: stop this task at this turn's end so its runner goes to a waiting task; a message or a pick starts it again."),
        ("kanna task wait \"the dev server for the mockup review\"", "From a Shelf task's terminal, when Kanna asks: keep the runner for what you're waiting on; kanna task list shows it, and Kanna asks again after twice as long."),
        ("kanna task setup 3f9a", "Run the repo's tasks.setup in task-3f9a's worktree again: then its agent, if it's stopped."),
        ("kanna task list", "This repo's tasks, the Desk's then the Shelf's, and their state: working, idle, needs you, stopped, blocked, ready (only the merge is left), conflicts (claimed, but it doesn't merge into main cleanly), stale (with what it's behind), merged (its branch is in main) or replied (its message to the planner waits); a stacked task says what it merges after."),
        ("kanna task ready 3f9a", "From a task's own terminal, or naming it: all that's left is to merge, at this commit, with the tests passing. Its row says ready while it merges into main cleanly, and tasks waiting for it can start on its branch. The claim drops by itself when the branch moves."),
        ("kanna task list --all", "Every repo's tasks, naming the repo of those that aren't this one's."),
        ("kanna task list resume agent", "Only the tasks with both words in their name, first message or branch."),
        ("kanna task list task-1dfb", "The task task-1dfb, found by a start of its ID (or its agent's pane ID, like term-12); if it's done, when, and its branch if that's still there."),
        ("kanna task list send enter --include-done", "Also the done tasks with both words, to see if the work was done already."),
        ("kanna task list --include-done", "Also the 5 tasks done last."),
        ("kanna task park agent", "Show the Desk view of the Desk the task docked as agent is active on; it stays active. From its terminal, leave out agent."),
        ("kanna task activate agent", "Make the task docked as agent the active one on your Desk (the one your terminal is on), else on its project's Desk."),
        ("kanna task name agent \"Tab bar light mode\"", "Name the task docked as agent; from its terminal, leave out agent."),
        ("kanna task name task-3f9a \"Search the Shelf\"", "Rename task-3f9a, waiting on the Shelf; it starts with that name."),
        ("kanna task shelve agent", "Move the task docked as agent back to the Shelf; from its terminal, leave out agent."),
        ("kanna task move 3f9a r720-1", "Move task-3f9a from this machine's Shelf to r720-1 at its turn's end: its branch, uncommitted work and conversation go, and it carries on there."),
        ("kanna task send 71af \"Is your spec at docs/specs/x.md final?\"", "Leave task-71af a message: it never interrupts its work, and it answers with kanna task send."),
        ("kanna task send planner \"The spec is final\"", "Tell this repo's planning agent something, when the user asks you to."),
        ("kanna task send planner:tabo \"Deploy when you can\"", "Tell another project's planning agent something, when the user asks you to; the reply says whether it was read, waits, or is held and why."),
        ("kanna task messages 71af", "task-71af's messages: sent, received, and whether each was delivered."),
        ("kanna task subscribe main-moved 71af", "task-71af also hears every move of main."),
        ("kanna task events 71af", "What task-71af hears, and every event message it was sent."),
        ("kanna task done agent", "End the task docked as agent: close its agent and tabs."),
        ("kanna task merge -m \"find is case-insensitive unless the search has a capital\"", "From a task's terminal: hand its branch to the repo's merge queue. Its agent quits and its tabs close; the queue merges it onto main, runs the repo's tests there (merge.test, or .kanna/pipelines/merge-queue.kojo) and moves main to that merge if they pass. A branch that conflicts with main is taken too: an agent, the queue's resolver, resolves the conflicts in the queue's worktree, keeping both sides' intent, and the tests run on its resolution; if it can't resolve them, the task comes back to the Shelf with what it found. If the tests fail, an agent, the queue's judge, decides whether a failure is the branch's doing: if none is, it still lands; if one is, the task comes back to the Shelf and its agent gets the judge's reasons and the log."),
        ("kanna task merge --cancel 3f9a", "Take task-3f9a out of the merge queue: it goes back to the Shelf, stopped, and main isn't touched."),
        ("kanna task done 3f9a --keep", "End task-3f9a without running the repo's tasks.teardown, keeping its worktree and branch."),
    ],
    parse: |args| {
        let action = args.positional().ok_or_else(|| usage("task", "say what: new, edit, ready, start, stop, yield, wait, setup, pick, shelve, move, list, activate, park, name, send, messages, subscribe, unsubscribe, events, merge or done"))?;
        let action = match action.as_str() {
            "defer" => "shelve".to_string(),
            "pull" => "activate".to_string(),
            _ => action.clone(),
        };
        let agent = args.option("--agent")?;
        if agent.is_some() && action != "new" {
            return Err(usage("task", "--agent is for task new"));
        }
        let after = args.option("--after")?;
        if after.is_some() && !["new", "edit"].contains(&action.as_str()) {
            return Err(usage("task", "--after is for task new and task edit"));
        }
        let after = after.map(|list| if list == "none" { vec![] } else { list.split(',').map(str::trim).filter(|id| !id.is_empty()).map(String::from).collect::<Vec<_>>() });
        let on = args.option("--on")?;
        if on.is_some() && action != "new" {
            return Err(usage("task", "--on is for task new"));
        }
        let mut out = json!({ "action": action });
        match action.as_str() {
            "list" => {
                if args.flag("--all") {
                    out["all"] = json!(true);
                }
                if let Ok(repo) = repo_here() {
                    out["repo"] = json!(repo);
                }
                if args.flag("--include-done") {
                    out["done"] = json!(true);
                }
                if let Some(query) = args.rest() {
                    out["query"] = json!(query);
                }
            }
            "new" => {
                out["name"] = json!(args.positional().ok_or_else(|| usage("task", "new needs a NAME: kanna task new NAME [FIRST-MESSAGE]"))?);
                if let Some(message) = args.positional() {
                    out["message"] = json!(message);
                }
                out["repo"] = json!(repo_here()?);
                if let Some(agent) = agent {
                    out["agent"] = json!(agent);
                }
                if let Some(after) = after {
                    out["after"] = json!(after);
                }
                if let Some(on) = on {
                    out["on"] = json!(on.split(',').map(str::trim).filter(|m| !m.is_empty()).collect::<Vec<_>>());
                }
                if let Some(by) = caller() {
                    out["by"] = json!(by);
                }
            }
            "start" => {
                out["task"] = json!(args.positional().ok_or_else(|| usage("task", "start needs a TASK (see `kanna task list`)"))?);
            }
            "edit" => {
                out["task"] = json!(args.positional().ok_or_else(|| usage("task", "edit needs a TASK from the Shelf (see `kanna task list`)"))?);
                out["after"] = json!(after.ok_or_else(|| usage("task", "edit needs --after TASK,... or --after none"))?);
            }
            "pick" => out["task"] = json!(args.positional().ok_or_else(|| usage("task", "pick needs a TASK from the Shelf (see `kanna task list`)"))?),
            "move" => {
                out["task"] = json!(args.positional().ok_or_else(|| usage("task", "move needs a TASK from the Shelf and a MACHINE: kanna task move TASK MACHINE"))?);
                out["to"] = json!(args.positional().ok_or_else(|| usage("task", "move needs a MACHINE (see `kanna machine`): kanna task move TASK MACHINE"))?);
            }
            "stop" => {
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", "stop needs a TASK, or run it from the task's terminal"))?);
            }
            "yield" => {
                if let Some(task) = caller() {
                    out["task"] = json!(task);
                }
            }
            "wait" => {
                out["text"] = json!(args.rest().ok_or_else(|| usage("task", "wait needs what you're waiting for: kanna task wait \"WHAT FOR\""))?);
                if let Some(task) = caller() {
                    out["task"] = json!(task);
                }
            }
            "ready" => {
                let task = args.positional();
                if let Some(old @ ("set" | "clear")) = task.as_deref() {
                    return Err(usage("task", &format!("`kanna task ready {old}` is gone: use `kanna task ready [TASK]`. A claim drops by itself when the branch moves, so there's nothing to clear.")));
                }
                out["task"] = json!(task.or_else(|| caller()).ok_or_else(|| usage("task", "ready needs a TASK, or run it from the task's terminal"))?);
            }
            "setup" => {
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", "setup needs a TASK, or run it from the task's terminal"))?);
            }
            "park" => {
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", "park needs a TASK, or run it from the task's terminal"))?);
            }
            "activate" => out["task"] = json!(args.positional().ok_or_else(|| usage("task", "activate needs a TASK (see `kanna task list`)"))?),
            "shelve" => {
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", "shelve needs a TASK, or run it from the task's terminal"))?);
            }
            "name" => {
                let first = args.positional().ok_or_else(|| usage("task", "name needs a NAME: kanna task name [TASK] NAME"))?;
                let (task, name) = match args.positional() {
                    Some(name) => (first, name),
                    None => (caller().ok_or_else(|| usage("task", "say which task: kanna task name TASK NAME"))?, first),
                };
                out["task"] = json!(task);
                out["name"] = json!(name);
            }
            "send" => {
                out["to"] = json!(args.positional().ok_or_else(|| usage("task", "send needs a TASK or planner, and TEXT: kanna task send TASK TEXT"))?);
                out["text"] = json!(args.rest().ok_or_else(|| usage("task", "send needs TEXT: kanna task send TASK TEXT"))?);
                if let Ok(repo) = repo_here() {
                    out["repo"] = json!(repo);
                }
                if let Some(by) = caller() {
                    out["by"] = json!(by);
                }
            }
            "messages" => {
                if let Some(task) = args.positional() {
                    out["task"] = json!(task);
                }
                if let Ok(repo) = repo_here() {
                    out["repo"] = json!(repo);
                }
            }
            "subscribe" | "unsubscribe" => {
                out["event"] = json!(args.positional().ok_or_else(|| usage("task", &format!("{action} needs an EVENT: main-conflicts, main-moved, base-merged or base-moved")))?);
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", &format!("{action} needs a TASK, or run it from the task's terminal")))?);
            }
            "events" => {
                out["action"] = json!("hearing");
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", "events needs a TASK, or run it from the task's terminal"))?);
            }
            "done" => {
                if args.flag("--keep") {
                    out["keep"] = json!(true);
                }
                let task = args.positional().or_else(|| caller());
                out["task"] = json!(task.ok_or_else(|| usage("task", "done needs a TASK (see `kanna task list`)"))?);
            }
            "merge" => {
                if args.flag("--cancel") {
                    out["cancel"] = json!(true);
                }
                if let Some(message) = args.option("-m")?.or(args.option("--message")?) {
                    out["message"] = json!(message);
                }
                if let Some(task) = args.positional() {
                    out["task"] = json!(task);
                }
                if let Ok(cwd) = std::env::current_dir() {
                    out["cwd"] = json!(cwd.to_string_lossy());
                }
                if let Some(by) = caller() {
                    out["by"] = json!(by);
                }
            }
            other => return Err(usage("task", &format!("unknown action \"{other}\" (new, edit, ready, start, stop, yield, wait, setup, pick, shelve, move, list, activate, park, name, send, messages, subscribe, unsubscribe, events, merge or done)"))),
        }
        if ["edit", "ready", "start", "stop", "yield", "wait", "setup", "pick", "shelve", "move", "done", "park", "activate", "subscribe", "unsubscribe"].contains(&action.as_str()) || (action == "name" && out.get("task").is_some()) {
            if let Some(by) = caller() {
                out["by"] = json!(by);
            }
        }
        Ok(out)
    },
    show,
    flow: Flow { wire: Some(wire), before: Some(before), after: Some(after), ..Flow::PLAIN },
};

fn locate(request: &mut Value, mux: &mut Session) -> Result<Option<(String, Vec<(String, String)>)>, Failure> {
    let action = request["action"].as_str().unwrap_or("").to_string();
    let Some(reference) = request["task"].as_str().filter(|_| ["park", "activate", "done", "name"].contains(&action.as_str())).map(String::from) else { return Ok(None) };
    let found = match mux.call("tasks", json!({ "action": "resolve", "task": reference })) {
        Ok(found) => Some(found["task"].clone()),
        Err(failure) if failure.message.ends_with("[ambiguous]") => return Err(failure),
        Err(_) => None,
    };
    let on_shelf = found.as_ref().is_some_and(|t| t["place"] == "shelf");
    let pane = found.as_ref().and_then(|t| t["pane"].as_str()).map(String::from);
    let id = found.as_ref().and_then(|t| t["id"].as_str()).map(String::from);
    match (action.as_str(), id.as_deref()) {
        ("name", Some(id)) => request["task"] = json!(id),
        ("name", None) => {
            request.as_object_mut().map(|r| r.remove("task"));
            request["pane"] = json!(reference);
        }
        ("done", Some(id)) if on_shelf => request["task"] = json!(id),
        (_, Some(_)) => request["task"] = json!(pane.unwrap_or(reference)),
        (_, None) => {}
    }
    Ok(id.map(|id| (id, found.as_ref().map(output::shorts).unwrap_or_default())))
}

const SETTLE: std::time::Duration = std::time::Duration::from_secs(6);

const SETTLE_STEP: std::time::Duration = std::time::Duration::from_millis(250);

fn settle(reply: &mut Value, mux: &mut Session) {
    let Some(message) = reply["message"].as_i64() else { return };
    let until = std::time::Instant::now() + SETTLE;
    loop {
        let Ok(state) = mux.call("tasks", json!({ "action": "message", "message": message })) else { return };
        let handing = state["state"] == "handing";
        reply["settled"] = state;
        if !handing || std::time::Instant::now() >= until {
            return;
        }
        std::thread::sleep(SETTLE_STEP);
    }
}

fn keep_copy(request: &Value, reply: &Value, mux: &mut Session, remote: &crate::route::Remote) {
    let settled = &reply["settled"];
    let to = settled["to"].as_str().or(reply["to"].as_str()).map(String::from).unwrap_or_else(|| reply["to"]["short"].as_str().unwrap_or("?").to_string());
    let record = json!({ "machine": remote.machine, "message": reply["message"], "to": to, "state": settled["state"], "why": settled["why"], "read": settled["read"] });
    let mut asked = json!({ "action": "sent", "remote": record, "recipient": request["to"], "text": request["text"] });
    for field in ["repo", "by"] {
        if request[field].is_string() {
            asked[field] = request[field].clone();
        }
    }
    let _ = mux.call("tasks", asked);
}

pub fn refresh_copies(reply: &mut Value, mux: &mut Session) {
    let Some(list) = reply["messages"].as_array_mut() else { return };
    for m in list.iter_mut().filter(|m| m["remote"].is_object() && m["delivered"].is_null() && m["held"].is_null()) {
        let (Some(machine), Some(message), Some(copy)) = (m["remote"]["machine"].as_str().map(String::from), m["remote"]["message"].as_i64(), m["id"].as_i64()) else { continue };
        let host = mux.host.replace(machine.clone());
        let state = mux.call("tasks", json!({ "action": "message", "message": message }));
        mux.host = host;
        let Ok(state) = state else { continue };
        let mut record = m["remote"].clone();
        record["state"] = state["state"].clone();
        record["why"] = state["why"].clone();
        if state["state"] == "read" {
            record["read"] = json!(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()));
            m["delivered"] = record["read"].clone();
        }
        if state["state"] == "held" {
            m["held"] = state["why"].clone();
        }
        m["remote"] = record.clone();
        let _ = mux.call("tasks", json!({ "action": "sent", "copy": copy, "remote": record }));
    }
}

fn after(request: &Value, reply: &mut Value, mux: &mut Session, call: &mut Call) -> Result<(), Failure> {
    if let (Some(waiting), Some(done)) = (&call.waiting, request["task"].as_str()) {
        reply["freed"] = Value::Array(freed(waiting, done));
    }
    if request["action"] == "send" {
        let chosen = mux.host.clone();
        if let Some(remote) = &call.remote {
            mux.host = Some(remote.host.clone());
        }
        settle(reply, mux);
        mux.host = chosen;
        if let Some(remote) = &call.remote {
            reply["elsewhere"] = json!(remote.machine);
            keep_copy(request, reply, mux, remote);
        }
    }
    if request["action"] == "messages" {
        refresh_copies(reply, mux);
    }
    if request["action"] == "list" {
        let mut asked = json!({ "action": "list", "merged": true, "done": request["done"] == true });
        if let Some(repo) = request["repo"].as_str().filter(|_| request["all"] != true) {
            asked["repo"] = json!(repo);
        }
        if let Ok(found) = mux.call("tasks", asked.clone()) {
            reply["twice"] = found["twice"].clone();
            reply["agent"] = found["agent"].clone();
            one_desk(reply, &found);
            call.shorts.extend(output::shorts(&found));
            call.listed = true;
            reply["script"] = found["script"].clone();
            if request["done"] == true {
                reply["done"] = found["done"].clone();
            }
        }
        if let Some(query) = request["query"].as_str() {
            keep_matching(reply, query);
            if let Some(id) = lone_task(reply, query) {
                if let Ok(shown) = mux.call("tasks", json!({ "action": "show", "task": id })) {
                    reply["found"] = shown["task"].clone();
                }
            }
        } else {
            keep_recent_done(reply);
        }
    }
    Ok(())
}

fn before(request: &mut Value, mux: &mut Session) -> Result<Call, Failure> {
    let remote = crate::route::task(request, mux)?;
    let located = locate(request, mux).map_err(|f| match &remote {
        Some(remote) => remote.explain(f),
        None => f,
    })?;
    let waiting = if request["action"] == "done" { mux.call("tasks", json!({ "action": "list" })).ok() } else { None };
    let (task, shorts) = located.unzip();
    Ok(Call { task, shorts: shorts.unwrap_or_default(), waiting, remote, ..Call::default() })
}

fn recipient(reply: &Value) -> String {
    let to = &reply["to"];
    let who = match (to.as_str(), to["short"].as_str().or(to["id"].as_str())) {
        (Some("planner"), _) => "this repo's planner".to_string(),
        (Some(to), _) => match to.strip_prefix(crate::route::PLANNER_OF) {
            Some(project) => format!("{project}'s planner"),
            None => to.to_string(),
        },
        (None, Some(id)) => match to["name"].as_str() {
            Some(name) => format!("{id} \"{name}\""),
            None => id.to_string(),
        },
        (None, None) => "?".to_string(),
    };
    match reply["elsewhere"].as_str() {
        Some(machine) => format!("{who} on {machine}"),
        None => who,
    }
}

fn sent(reply: &Value) -> String {
    let who = recipient(reply);
    let settled = &reply["settled"];
    let why = settled["why"].as_str();
    let held = settled["why"].as_str().filter(|_| settled["state"] == "held").or(reply["held"].as_str()).or(reply["warning"].as_str());
    if reply["message"].is_null() && reply["state"] == "waiting" {
        return format!("waiting: {who} hasn't started; it gets it with its first message");
    }
    match (settled["state"].as_str(), why) {
        (Some("read"), _) => format!("delivered: {who} has read it"),
        (Some("next-step"), _) => format!("delivered, not read yet: {who} is mid-turn and reads it at its next step"),
        (Some("queued"), _) => format!("queued: {who} has it in Codex's queue and reads it once its turn is over"),
        _ if held.is_some() => format!("held: {}", held.unwrap_or_default()),
        (Some("needs-you"), _) => format!("waiting: {who} is asking the user something; it reads it once that's answered"),
        (Some("no-planner"), Some(away)) => format!("waiting: {away}; it reads it there"),
        (Some("no-planner"), _) => {
            let project = reply["to"].as_str().and_then(|to| to.strip_prefix(crate::route::PLANNER_OF)).unwrap_or("this repo");
            let machine = reply["elsewhere"].as_str().or(settled["machine"].as_str()).filter(|m| !m.is_empty()).map_or(String::new(), |m| format!(" on {m}"));
            format!("waiting: no planner is open for {project}{machine}; it reads it when one opens")
        }
        (Some("stopped"), Some("desk")) => format!("waiting: {who} is stopped on the Desk; it reads it when the user starts it"),
        (Some("stopped"), Some("asking")) => format!("waiting: Kanna stopped {who} while it was asking the user something; it reads it once the user starts it and answers"),
        (Some("stopped"), _) => format!("waiting: {who} is stopped on the Shelf; it starts for it and reads it when a Shelf runner is free"),
        _ => format!("waiting: {who} hasn't taken it yet; `kanna task messages` says when it has"),
    }
}

fn span(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} seconds"),
        60..120 => "a minute".to_string(),
        _ => format!("{} minutes", seconds / 60),
    }
}

fn asked_line(t: &Value) -> Option<String> {
    let asked = t["asked"].as_object()?;
    let line = match asked.get("what").and_then(Value::as_str).and_then(|w| w.lines().map(str::trim).find(|l| !l.is_empty())) {
        Some(first) if first.chars().count() > 80 => format!("{}…", first.chars().take(79).collect::<String>()),
        Some(first) => first.to_string(),
        None => format!("asked for {}", asked.get("kind").and_then(Value::as_str).unwrap_or("permission")),
    };
    Some(line)
}

fn holding(t: &Value) -> Option<String> {
    if t["running"] == false {
        return (t["stopped"] == "yielded").then(|| "yielded its runner".to_string());
    }
    if t["status"].as_str().is_some_and(|s| s != "idle") {
        return None;
    }
    if let Some(reason) = t["holding"]["for"].as_str() {
        return Some(format!("waiting for {reason}"));
    }
    let on: Vec<&str> = t["holding"]["on"].as_array()?.iter().filter_map(Value::as_str).collect();
    (!on.is_empty()).then(|| format!("waiting on {}", on.join(", ")))
}

fn wire(request: &Value) -> &'static str {
    let action = request["action"].as_str().unwrap_or("");
    match action {
        "new" | "edit" | "ready" | "start" | "stop" | "yield" | "wait" | "setup" | "pick" | "shelve" | "move" | "send" | "messages" | "subscribe" | "unsubscribe" | "hearing" | "done" => "tasks",
        "name" if request.get("task").is_some() => "tasks",
        "name" => "rename-pane",
        "park" | "activate" | "desk" => "desk",
        "merge" => "queue",
        _ => "task",
    }
}

fn place_in_line(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn queue_row(t: &Value, all: &[Value], now: f64) -> [String; 4] {
    let q = &t["queue"];
    let position = q["position"].as_u64().unwrap_or(0) as usize;
    let needs = q["needs"].as_str().filter(|_| q["state"] == "testing");
    if let (Some(place), Some(of)) = (q["place"].as_u64().filter(|_| q["batch"].is_string() && q["state"] == "testing"), q["of"].as_u64()) {
        let held = match q["in"].as_str() {
            Some("putback") => Some("put back by the judge".to_string()),
            Some("aside") => Some("set aside".to_string()),
            _ => None,
        };
        let could = match (q["suspect"].as_bool(), q["suspects"].as_u64()) {
            (Some(true), Some(n)) if n > 1 => Some(format!("one of {n} it could be")),
            _ => None,
        };
        let doing = match needs {
            Some(needs) => Some(format!("needs you · {needs} · kanna run resume {}", q["run"].as_str().unwrap_or("RUN"))),
            None => q["label"].as_str().or(q["stage"].as_str()).filter(|_| held.is_none()).map(String::from),
        };
        let tail: Vec<String> = [Some(format!("{} of {of}", place_in_line(place as usize))), held, could, doing, Some(ago(now - q["since"].as_f64().unwrap_or(now)))].into_iter().flatten().collect();
        return [t["short"].as_str().or(t["id"].as_str()).unwrap_or("?").into(), t["name"].as_str().unwrap_or("").into(), "in the batch".into(), tail.join(" · ")];
    }
    if let Some(next) = q["next"].as_u64() {
        let tail: Vec<String> = [Some(format!("next batch, {}", place_in_line(next as usize))), q["waits"].as_str().map(String::from)].into_iter().flatten().collect();
        return [t["short"].as_str().or(t["id"].as_str()).unwrap_or("?").into(), t["name"].as_str().unwrap_or("").into(), "queued".into(), tail.join(" · ")];
    }
    let state = match (q["state"].as_str(), q["label"].as_str().or(q["stage"].as_str())) {
        (Some("testing"), _) if needs.is_some() => "needs you".to_string(),
        (Some("testing"), Some(shown)) => shown.to_string(),
        (Some(state), _) => state.to_string(),
        _ => "queued".to_string(),
    };
    let ahead = all.iter().find(|o| o["queue"]["position"].as_u64() == Some(position as u64 - 1).filter(|_| position > 1)).and_then(|o| o["name"].as_str());
    let tail = match q["state"].as_str() {
        Some("testing") if needs.is_some() => format!("{} · {} · kanna run resume {}", place_in_line(position), needs.unwrap_or(""), q["run"].as_str().unwrap_or("RUN")),
        Some("testing") => format!("{} · {}", place_in_line(position), ago(now - q["since"].as_f64().unwrap_or(now))),
        Some("landing") => format!("{} · {}", place_in_line(position), q["why"].as_str().unwrap_or("landing")),
        _ => match ahead {
            Some(name) => format!("{} · after \"{name}\"", place_in_line(position)),
            None => place_in_line(position),
        },
    };
    [t["short"].as_str().or(t["id"].as_str()).unwrap_or("?").into(), t["name"].as_str().unwrap_or("").into(), state, tail]
}

fn done_line(task: &Value) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let when = task["doneAt"].as_f64().map_or(String::new(), |at| format!(" ({})", ago(now - at)));
    let name = task["name"].as_str().map_or(String::new(), |n| format!(" \"{n}\""));
    let branch = task["branch"].as_str().map_or(String::new(), |b| format!("; its branch {b} is still there"));
    format!("{}{name} is done{when}{branch}", task["short"].as_str().or(task["id"].as_str()).unwrap_or("?"))
}

/// The task ID a query is, when it's only that and nothing listed matches it: a task that's done, or never was.
pub fn lone_task(reply: &Value, query: &str) -> Option<String> {
    let none = ["tasks", "shelf", "merging", "done"].iter().all(|list| reply[list].as_array().is_none_or(Vec::is_empty));
    let id = query.trim().to_lowercase();
    id_start(&id).filter(|_| none && !id.contains(char::is_whitespace))
}

pub fn keep_matching(reply: &mut Value, query: &str) {
    let words: Vec<&str> = query.split_whitespace().collect();
    for list in ["tasks", "shelf", "merging", "done"] {
        if let Some(tasks) = reply.get_mut(list).and_then(Value::as_array_mut) {
            tasks.retain(|task| words.iter().all(|word| task_matches(task, word)));
        }
    }
}

fn id_start(word: &str) -> Option<String> {
    let (hex, least) = match word.strip_prefix("task-") {
        Some(hex) => (hex, 1),
        None => (word, 4),
    };
    (hex.len() >= least && hex.len() <= 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("task-{hex}"))
}

/// Whether a query word picks out a task: a start of its task ID (`task-1dfb`, or 4 hex digits or more without `task-`), its pane ID exactly, or part of its name, first message or branch, ignoring case.
pub fn task_matches(task: &Value, word: &str) -> bool {
    let word = word.to_lowercase();
    let start = id_start(&word);
    let id = [&task["task"], &task["id"]].iter().filter_map(|v| v.as_str()).any(|id| start.as_ref().is_some_and(|start| id.to_lowercase().starts_with(start.as_str())));
    let pane = [&task["id"], &task["held"]].iter().filter_map(|v| v.as_str()).any(|pane| pane.to_lowercase() == word);
    id || pane || [&task["name"], &task["message"], &task["branch"]].iter().filter_map(|v| v.as_str()).any(|text| text.to_lowercase().contains(&word))
}

pub fn one_desk(reply: &mut Value, found: &Value) {
    let known = |list: &str, id: &Value| found[list].as_array().into_iter().flatten().find(|t| t["id"] == *id).cloned();
    let panes = std::mem::take(&mut reply["tasks"]);
    let pane = |id: &Value| panes.as_array().into_iter().flatten().find(|t| t["id"] == *id && !id.is_null()).cloned();
    let several = found["machines"].as_u64().unwrap_or(1) > 1;
    let blank = |value: &Value| value.is_null() || value == &json!([]);
    let (mut desk, mut shelf, mut merging) = (vec![], vec![], vec![]);
    for project in found["projects"].as_array().into_iter().flatten() {
        let place = project["folder"].as_str().or(project["name"].as_str());
        for (list, out) in [("desk", &mut desk), ("merging", &mut merging), ("shelf", &mut shelf)] {
            for row in project[list].as_array().into_iter().flatten() {
                let here = row["here"] == true;
                let mut task = row["live"].clone();
                if !task.is_object() {
                    task = json!({});
                }
                let agent = task["agent"].clone();
                let mut lay = |more: Option<Value>| {
                    for (key, value) in more.as_ref().and_then(Value::as_object).into_iter().flatten().filter(|(key, value)| !blank(value) && *key != "live") {
                        task[key.as_str()] = value.clone();
                    }
                };
                lay(Some(row.clone()));
                lay(Some(json!({ "repo": place, "several": several })));
                if here {
                    lay(pane(&row["pane"]).filter(|_| list == "desk"));
                    lay(known(list, &row["id"]));
                }
                task["id"] = row["id"].clone();
                task["task"] = row["id"].clone();
                if !agent.is_null() {
                    task["agent"] = agent;
                }
                if list == "desk" && here && row["pane"].is_string() {
                    task["id"] = row["pane"].clone();
                    task.as_object_mut().map(|t| t.remove("short"));
                }
                out.push(task);
            }
        }
    }
    merging.sort_by_key(|t| t["queue"]["position"].as_u64().unwrap_or(u64::MAX));
    reply["tasks"] = Value::Array(desk);
    reply["shelf"] = Value::Array(shelf);
    reply["merging"] = Value::Array(merging);
    reply["projects"] = found["projects"].clone();
}

pub fn keep_recent_done(reply: &mut Value) {
    let Some(done) = reply.get_mut("done").and_then(Value::as_array_mut) else { return };
    let more = done.len().saturating_sub(RECENT_DONE);
    done.truncate(RECENT_DONE);
    if more > 0 {
        reply["moreDone"] = more.into();
    }
}

pub const RECENT_DONE: usize = 5;

fn rested(task: &Value, now: f64) -> Option<String> {
    let long = lasting(now - task["idleSince"].as_f64()?);
    match task["status"].as_str() {
        Some("working") => None,
        Some("needs-you") => Some(format!("waiting {long}")),
        _ => Some(format!("idle {long}")),
    }
}

pub fn place(reply: &Value) -> &'static str {
    if reply["place"] == "shelf" { " on the Shelf" } else { "" }
}

fn freed_lines(reply: &Value) -> String {
    let freed = reply["freed"].as_array().cloned().unwrap_or_default();
    freed.iter().map(|t| format!("\n{} \"{}\" can start now: nothing it waits for is left", t["id"].as_str().unwrap_or("?"), t["name"].as_str().unwrap_or(""))).collect()
}

pub fn freed(listed: &Value, done: &str) -> Vec<Value> {
    let tasks = listed["shelf"].as_array().cloned().unwrap_or_default();
    tasks
        .into_iter()
        .filter(|t| matches!(t["waits"].as_array().map(Vec::as_slice), Some([only]) if only["id"] == done || only["pane"] == done))
        .map(|t| serde_json::json!({ "id": t["id"], "name": t["name"] }))
        .collect()
}

fn ids(list: &Value) -> String {
    list.as_array().map_or(vec![], |l| l.iter().filter_map(|w| w["id"].as_str()).collect::<Vec<_>>()).join(", ")
}

fn names(list: &Value) -> String {
    list.as_array().into_iter().flatten().filter_map(|w| w["name"].as_str().map(|n| format!("\"{n}\"")).or_else(|| w["id"].as_str().map(String::from))).collect::<Vec<_>>().join(", ")
}

pub fn listed(list: &Value) -> bool {
    list.as_array().is_some_and(|l| !l.is_empty())
}

pub fn show(request: &Value, reply: &Value) -> String {
    let id = reply["task"].as_str().unwrap_or("?");
    match request["action"].as_str() {
        Some("list") => {
            let tasks = reply["tasks"].as_array().cloned().unwrap_or_default();
            let waiting = reply["shelf"].as_array().cloned().unwrap_or_default();
            let merging = reply["merging"].as_array().cloned().unwrap_or_default();
            let done = reply["done"].as_array().cloned().unwrap_or_default();
            if let (true, Some(query)) = (tasks.is_empty() && waiting.is_empty() && merging.is_empty() && done.is_empty(), request["query"].as_str()) {
                return match &reply["found"] {
                    found if found["place"] == "done" => done_line(found),
                    _ => format!("no task matches \"{query}\""),
                };
            }
            if tasks.is_empty() && waiting.is_empty() && merging.is_empty() && done.is_empty() {
                return "no tasks: add one with `kanna task new NAME \"FIRST MESSAGE\"`".into();
            }
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
            let script = |t: &Value| t["script"].as_str().or_else(|| t["id"].as_str().and_then(|id| reply["script"][id].as_str())).map(String::from);
            let state = |t: &Value| match (t["running"].as_bool(), t["status"].as_str()) {
                _ if script(t).is_some() => script(t).unwrap_or_default(),
                (Some(false) | None, _) if t["mergeFailed"].is_object() => "merge-failed".to_string(),
                (_, Some("needs-you")) => match asked_line(t) {
                    Some(asked) => format!("needs you: {asked}"),
                    None => "needs you".to_string(),
                },
                (Some(true) | None, Some("working")) => "working".to_string(),
                _ if t["merged"] == true => "merged".to_string(),
                _ if t["merge"] == "stale" => "stale".to_string(),
                _ if t["merge"] == "conflicts" => "conflicts".to_string(),
                _ if t["merge"] == "untested" => "no tests".to_string(),
                _ if t["merge"] == "ready" => "ready".to_string(),
                _ if t["replied"] == true => "replied".to_string(),
                (Some(false), _) if t["asked"].is_object() => format!("needs you: {}", asked_line(t).unwrap_or_default()),
                (Some(false), _) if !ids(&t["waits"]).is_empty() || t["conflict"].is_string() => "blocked".to_string(),
                (Some(false), _) => "stopped".to_string(),
                (None, None) if t["state"].is_string() => t["state"].as_str().unwrap_or_default().replace("needs-you", "needs you"),
                (_, Some(status)) if status != "exited" => status.to_string(),
                _ => "running".to_string(),
            };
            let state = |t: &Value| match t["run"].as_str() {
                Some(run) => format!("{} · run: {run}", state(t)),
                None => state(t),
            };
            let program = |command: &str| command.split_whitespace().next().map(|a| a.rsplit('/').next().unwrap_or(a).to_string()).unwrap_or_default();
            let default = Some(program(reply["agent"].as_str().unwrap_or("claude")));
            let agent = |t: &Value| Some(program(t["agent"].as_str().unwrap_or(""))).filter(|a| !a.is_empty() && Some(a) != default.as_ref());
            let here = request["repo"].as_str();
            let repo = |t: &Value| t["repo"].as_str().filter(|r| here != Some(*r)).map(tilde);
            let waits = |t: &Value| {
                let named: Vec<String> = t["waits"].as_array().into_iter().flatten().filter_map(|w| w["name"].as_str().map(|n| format!("\"{n}\"")).or_else(|| w["id"].as_str().map(String::from))).collect();
                Some(named.join(", ")).filter(|w| !w.is_empty() && t["running"] == false).map(|w| format!("waits for {w}"))
            };
            let conflict = |t: &Value| t["conflict"].as_str().filter(|_| t["running"] == false).map(|_| "its blockers' branches conflict".to_string());
            let stacked = |t: &Value| match (names(&t["stale"]), names(&t["bases"])) {
                (stale, _) if !stale.is_empty() => Some(format!("behind {stale}")),
                (_, bases) if !bases.is_empty() => Some(format!("merges after {bases}")),
                _ => None,
            };
            let twice = |id: &str| {
                let machines = reply["twice"].as_object()?.iter().find(|(task, _)| task.starts_with(id))?.1.as_array()?.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                Some(format!("ran twice: {machines}"))
            };
            let failed = |t: &Value| t["mergeFailed"]["why"].as_str().filter(|_| t["running"] != true).map(String::from);
            let held = |t: &Value| holding(t);
            let unstarted = |t: &Value| match t["why"].as_str() {
                Some(why) => Some(format!("didn't start: {why}")),
                None => Some("starts when its machine is back".to_string()).filter(|_| t["starts"] == true && t["awaySince"].is_number()),
            };
            let machine = |t: &Value| {
                let away = t["awaySince"].as_f64().map_or(String::new(), |at| format!(", away (seen {})", ago(now - at)));
                t["machine"].as_str().filter(|_| t["several"] == true).map(|machine| format!("on {machine}{away}"))
            };
            let row = |t: &Value, last: Option<String>| -> [String; 4] {
                let id = t["task"].as_str().or(t["id"].as_str()).unwrap_or("?");
                let tail: Vec<String> = [agent(t), repo(t), held(t), unstarted(t).or_else(|| failed(t)).or_else(|| waits(t)).or_else(|| conflict(t)).or_else(|| stacked(t)).or(last), twice(id), machine(t)].into_iter().flatten().collect();
                [id.into(), t["name"].as_str().unwrap_or("").into(), state(t), tail.join("  ")]
            };
            let desk: Vec<[String; 4]> = tasks.iter().map(|t| row(t, rested(t, now))).collect();
            let shelf: Vec<[String; 4]> = waiting.iter().map(|t| row(t, None)).collect();
            let in_line: Vec<[String; 4]> = merging.iter().map(|t| {
                let mut line = queue_row(t, &merging, now);
                line[3] = [Some(line[3].clone()), machine(t)].into_iter().flatten().collect::<Vec<_>>().join("  ");
                line
            }).collect();
            let finished: Vec<[String; 4]> = done.iter().map(|t| {
                let tail: Vec<String> = [agent(t), repo(t), t["doneAt"].as_f64().map(|at| format!("done {}", ago(now - at)))].into_iter().flatten().collect();
                [t["id"].as_str().unwrap_or("?").into(), t["name"].as_str().unwrap_or("").into(), String::new(), tail.join("  ")]
            }).collect();
            let all: Vec<&[String; 4]> = desk.iter().chain(in_line.iter()).chain(shelf.iter()).chain(finished.iter()).collect();
            let width = |i: usize| all.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
            let line = |r: &[String; 4]| format!("{:w0$}  {:w1$}  {:w2$}  {}", r[0], r[1], r[2], r[3], w0 = width(0), w1 = width(1), w2 = width(2)).trim_end().to_string();
            let section = |head: &str, rows: &[[String; 4]]| match (rows.is_empty(), request["query"].is_string()) {
                (true, true) => None,
                (true, false) => Some(format!("{head}\n(empty)")),
                (false, _) => Some(std::iter::once(head.to_string()).chain(rows.iter().map(line)).collect::<Vec<_>>().join("\n")),
            };
            let more = reply["moreDone"].as_u64().map(|n| format!("\n… {n} more done: add words to search them"));
            let finished = Some(&finished).filter(|_| request["done"] == true).and_then(|rows| section("Done", rows)).map(|s| s + more.as_deref().unwrap_or(""));
            let count = match reply["projects"].as_array().map(Vec::as_slice) {
                Some([project]) if request["all"] != true => format!("Desk · {} of {}", project["count"], project["limit"]),
                _ => "Desk".to_string(),
            };
            [section(&count, &desk), Some(&in_line).filter(|rows| !rows.is_empty()).and_then(|rows| section("Merging", rows)), section("Shelf", &shelf), finished].into_iter().flatten().collect::<Vec<_>>().join("\n\n")
        }
        Some("park") if reply["parked"] == Value::Bool(true) => format!("parked {id}: {} shows the Desk view, and {id} stays active", reply["desk"].as_str().unwrap_or("its Desk")),
        Some("park") => format!("{id} isn't shown: its Desk shows the Desk view already"),
        Some("activate") if reply["moved"] == Value::Bool(true) => format!("{id} is active on {}", reply["desk"].as_str().unwrap_or("the Desk")),
        Some("activate") => format!("{id} is on {}; brought it forward", reply["desk"].as_str().unwrap_or("a Desk")),
        Some("new") => format!(
            "added {} \"{}\" to the Shelf of {}{}",
            reply["task"]["id"].as_str().unwrap_or("?"),
            reply["task"]["name"].as_str().unwrap_or(""),
            tilde(reply["task"]["repo"].as_str().unwrap_or("?")),
            Some(ids(&reply["task"]["waits"])).filter(|w| !w.is_empty()).map_or(String::new(), |w| format!("; it waits for {w}"))
        ),
        Some("edit") => match ids(&reply["task"]["waits"]) {
            waits if waits.is_empty() => format!("{} waits for nothing: it can start", reply["task"]["id"].as_str().unwrap_or("?")),
            waits => format!("{} waits for {waits}", reply["task"]["id"].as_str().unwrap_or("?")),
        },
        Some("start") if reply["resumed"] == Value::Bool(true) => format!("started {} again{}: {}", reply["task"].as_str().unwrap_or("?"), place(reply), reply["pane"].as_str().unwrap_or("?")),
        Some("start") => format!(
            "started {} on the Shelf: {} in {}{}",
            reply["task"].as_str().unwrap_or("?"),
            reply["pane"].as_str().unwrap_or("?"),
            tilde(reply["folder"].as_str().unwrap_or("?")),
            reply["branch"].as_str().map_or(String::new(), |b| format!(" ({b})"))
        ),
        Some("ready") => {
            let task = &reply["task"];
            let id = task["id"].as_str().unwrap_or("?");
            let head = task["claim"]["head"].as_str().map_or("?", |h| &h[..h.len().min(9)]);
            let at = format!("{head}{}", task["claim"]["branch"].as_str().filter(|b| !b.is_empty()).map_or(String::new(), |b| format!(" ({b})")));
            let files: Vec<&str> = task["mainConflicts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let said = match task["merge"].as_str() {
                Some("ready") => format!("{id} is ready at {at}"),
                Some("conflicts") => format!("{id} is claimed at {at}, but it conflicts with main in {}: it shows conflicts until you merge main and claim again", files.join(", ")),
                Some("untested") => format!("{id} is claimed at {at}, but main merged with it has no tests for the merge queue, so `kanna task merge` refuses it: commit merge.test in .kanna/config.json or a .kanna/pipelines/merge-queue.kojo"),
                Some("after") => format!("{id} is claimed at {at}: it merges after {}", names(&task["bases"])),
                _ => format!("{id} is claimed at {at}: it shows ready once Kanna has checked it merges into main cleanly"),
            };
            said + &freed_lines(reply)
        }
        Some("setup") if reply["tab"].is_string() => format!("{id}'s setup runs again in {} (a Setup tab)", reply["pane"].as_str().unwrap_or("?")),
        Some("setup") => format!("{id}'s setup runs again in {}, then its agent", reply["pane"].as_str().unwrap_or("?")),
        Some("move") if reply["waiting"] == true => format!("{} moves to {} when it's reachable ({})", reply["task"].as_str().unwrap_or("?"), reply["to"].as_str().unwrap_or("?"), reply["why"].as_str().unwrap_or("away")),
        Some("move") => format!("{} carries on on {}{}", reply["task"].as_str().unwrap_or("?"), reply["to"].as_str().unwrap_or("?"), reply["folder"].as_str().map_or(String::new(), |f| format!(", in {f}"))),
        Some("yield") if reply["after_turn"] == Value::Bool(true) => format!("{} stops when this turn ends and its runner goes to the next task: end your turn now; a message or a pick starts it again", reply["task"].as_str().unwrap_or("?")),
        Some("yield") => format!("stopped {}: its runner goes to the next task; a message or a pick starts it again", reply["task"].as_str().unwrap_or("?")),
        Some("wait") => format!("{} keeps its runner, waiting for {}: Kanna asks again in {} if another task is waiting", reply["task"].as_str().unwrap_or("?"), reply["for"].as_str().unwrap_or("?"), span(reply["again"].as_u64().unwrap_or(0))),
        Some("stop") if reply["after_turn"] == Value::Bool(true) => format!("{} stops when this turn ends: end your turn now, and its agent quits then", reply["task"].as_str().unwrap_or("?")),
        Some("stop") => format!("stopped {}{}; `kanna task start {}` starts it again", reply["task"].as_str().unwrap_or("?"), place(reply), reply["task"].as_str().unwrap_or("?")),
        Some("pick") => {
            let on = reply["machine"].as_str().unwrap_or("its machine");
            match (reply["why"].as_str(), reply["starts"] == Value::Bool(true)) {
                (Some(why), _) => format!("moved {id} to the Desk, but it didn't start: {why}"),
                (None, true) if reply["away"] == Value::Bool(true) => format!("moved {id} to the Desk: {on} is away, and starts it when it's back"),
                (None, true) => format!("moved {id} to the Desk: it starts on {on}"),
                (None, false) if reply["pane"].is_null() => format!("{id} is on the Desk already, on {on}"),
                (None, false) => format!("moved {id} to the Desk: {} in {}{}", reply["pane"].as_str().unwrap_or("?"), tilde(reply["folder"].as_str().unwrap_or("?")), reply["branch"].as_str().map_or(String::new(), |b| format!(" ({b})"))),
            }
        }
        Some("done") if reply["after_turn"] == Value::Bool(true) => format!("{} is done when this turn ends: end your turn now, and its agent quits then", reply["task"].as_str().unwrap_or("?")),
        Some("done") if reply["teardown"] == Value::Bool(true) => format!("{}'s teardown runs in {}: it's done when that succeeds, and kanna task list says if it fails", reply["task"].as_str().unwrap_or("?"), reply["pane"].as_str().unwrap_or("?")),
        Some("done") if reply["branch"].is_string() => format!("{} is done: its branch {} came home, and its VM is being released", reply["task"].as_str().or(reply["task"]["id"].as_str()).unwrap_or("?"), reply["branch"].as_str().unwrap_or("?")),
        Some("done") if reply.get("closed").is_none() => format!("took {} off the Shelf{}", reply["task"]["id"].as_str().unwrap_or("?"), freed_lines(reply)),
        Some("desk") => format!("{} {} on {}", if reply["new"] == Value::Bool(false) { "brought forward" } else { "opened" }, reply["desk"].as_str().unwrap_or("the Desk"), tilde(reply["project"].as_str().unwrap_or("?"))),
        Some("shelve") => {
            let on = reply["machine"].as_str().unwrap_or("its machine");
            let left = match (reply["away"] == Value::Bool(true), reply["running"] == Value::Bool(true)) {
                (true, _) => format!("{on} is away, and follows when it's back"),
                (false, true) => "still running".to_string(),
                (false, false) => "stopped".to_string(),
            };
            format!("moved {id} to the Shelf, {left}: `kanna task pick {id}` brings it back")
        }
        Some("send") => sent(reply),
        Some("subscribe") | Some("unsubscribe") => {
            let (task, event) = (reply["task"].as_str().unwrap_or("?"), reply["event"].as_str().unwrap_or("?"));
            match (reply["on"] == json!(true), reply["changed"] == json!(true)) {
                (true, true) => format!("{task} hears {event}"),
                (true, false) => format!("{task} already hears {event}"),
                (false, true) => format!("{task} no longer hears {event}"),
                (false, false) => format!("{task} doesn't hear {event}"),
            }
        }
        Some("hearing") => {
            let names = |v: &Value| v.as_array().map_or(String::new(), |l| l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
            let sent = reply["sent"].as_array().cloned().unwrap_or_default();
            let mut lines = vec![format!("hears: {}", names(&reply["hears"]))];
            if let Some(asking) = asked_line(&json!({ "asked": reply["asking"] })) {
                let how = if reply["open"] == json!(true) { "it waits with its dialog open for your answer" } else { "Kanna stopped it there without answering; it asks again when you start it" };
                lines.push(format!("asking: {asking} ({how})"));
            }
            for asked in reply["asked"].as_array().into_iter().flatten() {
                let what = asked["asked"].as_str().map_or_else(|| format!("asked for {}", asked["kind"].as_str().unwrap_or("permission")), |w| w.split_whitespace().collect::<Vec<_>>().join(" "));
                let verb = if asked["what"] == "told" { "asked again" } else { "asked" };
                lines.push(format!("{} ago {verb}: {what}", ago(now - asked["at"].as_f64().unwrap_or(now))));
            }
            let rows: Vec<[String; 4]> = sent
                .iter()
                .map(|s| {
                    let text: String = s["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                    let text = if text.chars().count() > 60 { format!("{}…", text.chars().take(59).collect::<String>()) } else { text };
                    [ago(now - s["at"].as_f64().unwrap_or(now)), s["event"].as_str().unwrap_or("?").to_string(), if s["delivered"].is_null() { "waiting" } else { "delivered" }.to_string(), text]
                })
                .collect();
            if !rows.is_empty() {
                let head = ["SENT", "EVENT", "STATE", "TEXT"];
                let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0).max(head[i].len());
                let line = |r: [&str; 4]| format!("{:w0$}  {:w1$}  {:w2$}  {}", r[0], r[1], r[2], r[3], w0 = width(0), w1 = width(1), w2 = width(2)).trim_end().to_string();
                lines.push(line(head));
                lines.extend(rows.iter().map(|r| line([&r[0], &r[1], &r[2], &r[3]])));
            }
            lines.join("\n")
        }
        Some("messages") => {
            let list = reply["messages"].as_array().cloned().unwrap_or_default();
            if list.is_empty() {
                return "no messages".into();
            }
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
            let who = |v: &Value| match (v["id"].as_str().or(v.as_str()), v["project"].as_str()) {
                (Some(id), Some(project)) => format!("{id} in {project}"),
                (id, _) => id.unwrap_or("?").to_string(),
            };
            let rows: Vec<[String; 5]> = list
                .iter()
                .map(|m| {
                    let text: String = m["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                    let text = if text.chars().count() > 60 { format!("{}…", text.chars().take(59).collect::<String>()) } else { text };
                    let state = match (m["delivered"].is_null(), m["held"].is_string() || m["warning"].is_string()) {
                        (false, _) => "delivered",
                        (true, true) => "held",
                        (true, false) => "waiting",
                    };
                    let state = match m["remote"]["machine"].as_str() {
                        Some(machine) => format!("{state} on {machine}"),
                        None => state.to_string(),
                    };
                    [ago(now - m["at"].as_f64().unwrap_or(now)), who(&m["from"]), who(&m["to"]), state, text]
                })
                .collect();
            let mut held: Vec<String> = list.iter().filter_map(|m| Some(format!("held for {}: {}", who(&m["to"]), m["warning"].as_str()?))).collect();
            held.dedup();
            let head = ["SENT", "FROM", "TO", "STATE", "TEXT"];
            let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0).max(head[i].len());
            let line = |r: [&str; 5]| format!("{:w0$}  {:w1$}  {:w2$}  {:w3$}  {}", r[0], r[1], r[2], r[3], r[4], w0 = width(0), w1 = width(1), w2 = width(2), w3 = width(3)).trim_end().to_string();
            std::iter::once(line(head)).chain(rows.iter().map(|r| line([&r[0], &r[1], &r[2], &r[3], &r[4]]))).chain(held).collect::<Vec<_>>().join("\n")
        }
        Some("merge") if request["cancel"] == true => format!("took {} out of the merge queue: it's on the Shelf, stopped", reply["task"].as_str().unwrap_or("?")),
        Some("merge") => reply["said"].as_str().unwrap_or("").to_string(),
        Some("name") => format!("named {} \"{}\"", request["task"].as_str().or(request["pane"].as_str()).unwrap_or("?"), request["name"].as_str().unwrap_or("")),
        Some("done") => format!("{} is done: closed {}{}", request["task"].as_str().unwrap_or("?"), join(&reply["closed"]), freed_lines(reply)),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::tests::parse;

    #[test]
    fn ready_names_a_task_or_the_one_it_runs_in_and_the_old_forms_say_so() {
        assert_eq!(parse("kanna task ready 3f9a").unwrap().1, json!({ "action": "ready", "task": "3f9a" }));
        assert!(parse("kanna task ready").is_err(), "outside a task's terminal it needs a TASK");
        for old in ["set", "clear"] {
            let error = parse(&format!("kanna task ready {old} 3f9a")).unwrap_err();
            assert!(format!("{error:?}").contains("use `kanna task ready [TASK]`"), "{error:?}");
        }
    }
}

#[cfg(test)]
mod send_tests {
    use super::*;
    use serde_json::json;

    fn said(reply: Value) -> String {
        show(&json!({ "action": "send" }), &reply)
    }

    #[test]
    fn the_reply_says_first_whether_it_was_read_waits_or_is_held_and_names_who() {
        let task = json!({ "id": "task-5e2c", "short": "task-5e2c", "name": "Spec" });
        let with = |to: Value, settled: Value| json!({ "message": 3, "to": to, "settled": settled });
        assert_eq!(said(with(json!("planner:tabo"), json!({ "state": "read" }))), "delivered: tabo's planner has read it");
        assert_eq!(said(with(task.clone(), json!({ "state": "next-step" }))), "delivered, not read yet: task-5e2c \"Spec\" is mid-turn and reads it at its next step");
        assert_eq!(said(with(task.clone(), json!({ "state": "queued" }))), "queued: task-5e2c \"Spec\" has it in Codex's queue and reads it once its turn is over");
        assert_eq!(said(with(json!("planner"), json!({ "state": "needs-you" }))), "waiting: this repo's planner is asking the user something; it reads it once that's answered");
        assert_eq!(said(with(json!("planner:tabo"), json!({ "state": "no-planner", "machine": "mbp" }))), "waiting: no planner is open for tabo on mbp; it reads it when one opens");
        assert_eq!(said(with(json!("planner"), json!({ "state": "no-planner", "why": "the planner moved to studio" }))), "waiting: the planner moved to studio; it reads it there");
        assert_eq!(said(with(task.clone(), json!({ "state": "stopped", "why": "desk" }))), "waiting: task-5e2c \"Spec\" is stopped on the Desk; it reads it when the user starts it");
        assert_eq!(said(with(task.clone(), json!({ "state": "stopped", "why": "shelf" }))), "waiting: task-5e2c \"Spec\" is stopped on the Shelf; it starts for it and reads it when a Shelf runner is free");
        assert_eq!(said(with(task.clone(), json!({ "state": "stopped", "why": "asking" }))), "waiting: Kanna stopped task-5e2c \"Spec\" while it was asking the user something; it reads it once the user starts it and answers");
        assert_eq!(said(with(task.clone(), json!({ "state": "held", "why": "agy can't take messages: only claude and codex can" }))), "held: agy can't take messages: only claude and codex can");
        assert_eq!(said(json!({ "message": 4, "to": task.clone(), "warning": "agy can't take messages: only claude and codex can", "settled": { "state": "stopped", "why": "shelf" } })), "held: agy can't take messages: only claude and codex can");
        assert_eq!(said(with(task, json!({ "state": "handing" }))), "waiting: task-5e2c \"Spec\" hasn't taken it yet; `kanna task messages` says when it has");
        assert_eq!(said(json!({ "message": null, "to": { "id": "task-9", "short": "task-9" }, "state": "waiting" })), "waiting: task-9 hasn't started; it gets it with its first message");
    }

    #[test]
    fn a_message_on_another_machine_says_which() {
        let reply = json!({ "message": 3, "to": "planner:tabo", "elsewhere": "studio", "settled": { "state": "next-step", "machine": "studio" } });
        assert_eq!(said(reply), "delivered, not read yet: tabo's planner on studio is mid-turn and reads it at its next step");
        let closed = json!({ "message": 3, "to": "planner:tabo", "elsewhere": "studio", "settled": { "state": "no-planner", "machine": "studio" } });
        assert_eq!(said(closed), "waiting: no planner is open for tabo on studio; it reads it when one opens");
    }

    #[test]
    fn messages_name_the_sending_project_and_where_a_sent_one_is() {
        let listed = json!({ "messages": [
            { "at": 0.0, "from": { "id": "task-5e2c", "project": "stays" }, "to": "planner", "delivered": 1.0, "text": "deploy" },
            { "at": 0.0, "from": { "id": "task-5e2c" }, "to": "planner:tabo", "delivered": null, "remote": { "machine": "studio" }, "text": "deploy" }
        ] });
        let text = show(&json!({ "action": "messages" }), &listed);
        assert!(text.contains("task-5e2c in stays  planner") && text.contains("delivered  "), "{text}");
        assert!(text.contains("planner:tabo  waiting on studio  deploy"), "{text}");
    }
}

#[cfg(test)]
mod blocked_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_task_lists_as_ready_conflicts_or_stale_and_a_stacked_one_says_what_it_merges_after_or_is_behind() {
        let mark = json!({ "head": "0123456789abcdef", "branch": "screenshot", "at": 1 });
        let shelf = json!([
            { "id": "t1", "name": "A", "repo": "/r", "running": false, "waits": [], "claim": mark, "ready": true, "merge": "ready", "stale": [], "bases": [] },
            { "id": "t2", "name": "B", "repo": "/r", "running": false, "waits": [], "claim": mark, "ready": false, "merge": "stale", "stale": [{ "id": "t1", "name": "A" }], "bases": [{ "id": "t1", "name": "A" }] },
            { "id": "t3", "name": "C", "repo": "/r", "running": false, "waits": [], "claim": mark, "ready": false, "merge": "after", "stale": [], "bases": [{ "id": "t2", "name": "B" }] },
            { "id": "t4", "name": "D", "repo": "/r", "running": false, "waits": [], "conflict": "merging t1's branch a conflicts" },
            { "id": "t5", "name": "E", "repo": "/r", "running": false, "waits": [], "claim": mark, "ready": false, "merge": "conflicts", "mainConflicts": ["f"], "stale": [], "bases": [] },
            { "id": "t6", "name": "F", "repo": "/r", "running": false, "waits": [], "claim": null, "ready": false, "merge": null, "stale": [], "bases": [] }
        ]);
        let text = show(&json!({ "action": "list", "repo": "/r" }), &json!({ "tasks": [], "shelf": shelf }));
        assert_eq!(text, "Desk\n(empty)\n\nShelf\nt1  A  ready\nt2  B  stale      behind \"A\"\nt3  C  stopped    merges after \"B\"\nt4  D  blocked    its blockers' branches conflict\nt5  E  conflicts\nt6  F  stopped");
        let ready = show(&json!({ "action": "ready" }), &json!({ "task": { "id": "t1", "claim": mark, "merge": "ready" }, "freed": [{ "id": "t2", "name": "B" }] }));
        assert_eq!(ready, "t1 is ready at 012345678 (screenshot)\nt2 \"B\" can start now: nothing it waits for is left");
        let after = show(&json!({ "action": "ready" }), &json!({ "task": { "id": "t3", "claim": mark, "merge": "after", "bases": [{ "id": "t2", "name": "B" }] } }));
        assert_eq!(after, "t3 is claimed at 012345678 (screenshot): it merges after \"B\"");
        let conflicts = show(&json!({ "action": "ready" }), &json!({ "task": { "id": "t5", "claim": mark, "merge": "conflicts", "mainConflicts": ["f", "g"] } }));
        assert!(conflicts.contains("conflicts with main in f, g"), "{conflicts}");
        let mut desk = json!({ "tasks": [{ "id": "p1" }] });
        one_desk(&mut desk, &json!({ "projects": [{ "folder": "/r", "desk": [{ "id": "t3", "name": "C", "here": true, "pane": "p1" }] }], "desk": [{ "id": "t3", "pane": "p1", "claim": mark, "merge": "after", "stale": [], "bases": [{ "id": "t2", "name": "B" }] }] }));
        assert_eq!(desk["tasks"][0]["bases"][0]["name"], "B", "a Desk task's row gets its stack too");
    }

    #[test]
    fn a_blocked_task_lists_as_blocked_with_what_it_waits_for_and_done_names_what_it_frees() {
        let listed = json!({ "shelf": [
            { "id": "t13", "name": "Diff viewer", "repo": "/r", "running": false, "waits": [{ "id": "t12", "pane": "p40" }] },
            { "id": "t14", "name": "Release notes", "repo": "/r", "running": false, "waits": [{ "id": "t8" }, { "id": "t12", "pane": "p40" }] },
            { "id": "t15", "name": "Free", "repo": "/r", "running": false, "waits": [] }
        ] });
        let text = show(&json!({ "action": "list", "repo": "/r" }), &json!({ "tasks": [], "shelf": listed["shelf"] }));
        assert!(text.contains("t13  Diff viewer    blocked  waits for t12\n"), "{text}");
        assert!(text.contains("blocked  waits for t8, t12\n"), "{text}");
        assert!(text.ends_with("t15  Free           stopped"), "{text}");
        assert_eq!(freed(&listed, "p40"), vec![json!({ "id": "t13", "name": "Diff viewer" })], "by its pane, and only where it was the last blocker");
        assert_eq!(freed(&listed, "t12").len(), 1);
        let done = show(&json!({ "action": "done", "task": "p40" }), &json!({ "closed": ["p40"], "freed": freed(&listed, "p40") }));
        assert_eq!(done, "p40 is done: closed p40\nt13 \"Diff viewer\" can start now: nothing it waits for is left");
        let own = show(&json!({ "action": "done", "task": "p40" }), &json!({ "task": "t12", "pane": "p40", "after_turn": true, "freed": freed(&listed, "p40") }));
        assert_eq!(own, "t12 is done when this turn ends: end your turn now, and its agent quits then", "nothing's freed until it's done");
        assert_eq!(show(&json!({ "action": "stop" }), &json!({ "task": "t12", "pane": "p40", "place": "desk", "after_turn": true })), "t12 stops when this turn ends: end your turn now, and its agent quits then");
        assert_eq!(show(&json!({ "action": "edit" }), &json!({ "task": { "id": "t14", "waits": [] } })), "t14 waits for nothing: it can start");
    }

    #[test]
    fn a_task_kanna_stopped_while_it_asked_says_what_it_asked() {
        let long = format!("approve Bash: {}", "x".repeat(100));
        let shelf = json!([
            { "id": "t1", "name": "Fonts", "repo": "/r", "running": false, "stopped": "needs-you", "asked": { "kind": "permission", "what": "approve Bash: cd sub && rm -f x/*\nsecond line" } },
            { "id": "t2", "name": "Codex", "repo": "/r", "running": false, "stopped": "needs-you", "asked": { "kind": "permission", "what": null } },
            { "id": "t3", "name": "Long", "repo": "/r", "running": false, "asked": { "kind": "permission", "what": long } },
            { "id": "t4", "name": "Opencode", "repo": "/r", "running": true, "status": "needs-you", "asked": { "kind": "question", "what": "answer: Which font?" } }
        ]);
        let text = show(&json!({ "action": "list", "repo": "/r" }), &json!({ "tasks": [], "shelf": shelf }));
        assert!(text.contains("t1  Fonts     needs you: approve Bash: cd sub && rm -f x/*\n"), "{text}");
        assert!(text.contains("t2  Codex     needs you: asked for permission\n"), "{text}");
        assert!(text.contains(&format!("t3  Long      needs you: approve Bash: {}…\n", "x".repeat(65))), "{text}");
        assert!(text.ends_with("t4  Opencode  needs you: answer: Which font?"), "{text}");
        let events = show(&json!({ "action": "hearing" }), &json!({ "task": "t1", "hears": ["main-conflicts"], "sent": [], "asking": { "kind": "permission", "what": "approve Bash: rm -f x/*" }, "asked": [{ "at": 0.0, "what": "asked", "kind": "permission", "asked": "approve Bash: rm -f x/*" }] }));
        assert!(events.contains("\nasking: approve Bash: rm -f x/* (Kanna stopped it there without answering; it asks again when you start it)\n"), "{events}");
        assert!(events.contains(" ago asked: approve Bash: rm -f x/*"), "{events}");
        let open = show(&json!({ "action": "hearing" }), &json!({ "task": "t1", "hears": [], "sent": [], "asked": [], "open": true, "asking": { "kind": "permission", "what": "approve Bash: rm -f x/*" } }));
        assert!(open.contains("asking: approve Bash: rm -f x/* (it waits with its dialog open for your answer)"), "{open}");
    }

    #[test]
    fn a_shelf_task_holding_its_runner_says_what_on_and_one_that_yielded_says_so() {
        let shelf = json!([
            { "id": "t1", "name": "Mockup", "repo": "/r", "running": true, "status": "idle", "holding": { "on": ["Google Chrome", "python3"], "for": null } },
            { "id": "t2", "name": "Review", "repo": "/r", "running": true, "status": "idle", "holding": { "on": ["Google Chrome"], "for": "the user's look at the mockup" } },
            { "id": "t3", "name": "Gave up", "repo": "/r", "running": false, "stopped": "yielded" },
            { "id": "t4", "name": "Busy", "repo": "/r", "running": true, "status": "working", "holding": { "on": ["sleep"], "for": null } }
        ]);
        let text = show(&json!({ "action": "list", "repo": "/r" }), &json!({ "tasks": [], "shelf": shelf }));
        assert!(text.contains("t1  Mockup   idle     waiting on Google Chrome, python3\n"), "{text}");
        assert!(text.contains("t2  Review   idle     waiting for the user's look at the mockup\n"), "{text}");
        assert!(text.contains("t3  Gave up  stopped  yielded its runner\n"), "{text}");
        assert!(text.ends_with("t4  Busy     working"), "{text}");
        assert_eq!(show(&json!({ "action": "yield" }), &json!({ "task": "t1", "pane": "p4", "place": "shelf", "after_turn": true })), "t1 stops when this turn ends and its runner goes to the next task: end your turn now; a message or a pick starts it again");
        assert_eq!(show(&json!({ "action": "wait" }), &json!({ "task": "t1", "for": "the review", "again": 600 })), "t1 keeps its runner, waiting for the review: Kanna asks again in 10 minutes if another task is waiting");
    }
}

#[cfg(test)]
mod list_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_desk_comes_first_then_the_shelf_saying_only_what_matters() {
        let reply = json!({
            "agent": "claude",
            "tasks": [
                { "id": "p1", "task": "t1", "name": "Fix login", "agent": "/usr/bin/claude --yolo", "running": true, "status": "idle", "merged": true, "repo": "/r" },
                { "id": "p2", "task": "t2", "name": "Diff viewer", "agent": "claude", "running": true, "status": "working", "merged": true, "repo": "/r" }
            ],
            "shelf": [
                { "id": "t3", "name": "Release notes", "repo": "/r", "agent": "claude", "running": false, "replied": true, "madeAt": 1, "waits": [] },
                { "id": "t4", "name": "Port", "repo": "/other", "agent": "codex", "running": false, "waits": [] },
                { "id": "t5", "name": "Later", "repo": "/r", "agent": "claude", "running": false, "waits": [{ "id": "t2", "name": "Diff viewer" }, { "id": "t9" }] }
            ]
        });
        let text = show(&json!({ "action": "list", "repo": "/r" }), &reply);
        assert_eq!(
            text,
            "Desk\nt1  Fix login      merged\nt2  Diff viewer    working\n\nShelf\nt3  Release notes  replied\nt4  Port           stopped  codex  /other\nt5  Later          blocked  waits for \"Diff viewer\", t9"
        );
        let empty = show(&json!({ "action": "list" }), &json!({ "tasks": [], "shelf": [reply["shelf"][0].clone()] }));
        assert!(empty.starts_with("Desk\n(empty)\n\nShelf\nt3"), "{empty}");
        let found = show(&json!({ "action": "list", "query": "release" }), &json!({ "tasks": [], "shelf": [reply["shelf"][0].clone()] }));
        assert!(found.starts_with("Shelf\n"), "{found}");
    }

    fn seen_from(machine: &str, away: Option<f64>) -> Value {
        let row = |id: &str, name: &str, on: &str, live: Value| {
            let here = on == machine;
            json!({ "id": id, "short": id, "name": name, "machine": on, "here": here, "pane": live["pane"], "state": live["state"], "awaySince": if here { None } else { away }, "starts": false, "why": null, "live": live })
        };
        let live = |pane: &str, status: &str| json!({ "pane": pane, "running": true, "status": status, "state": status, "agent": "/opt/claude --yolo" });
        json!({
            "machines": 2,
            "projects": [{ "project": "url:x/y", "folder": "/r", "name": "y", "limit": 3, "count": 2,
                "desk": [row("t1", "Oldest", "studio", live("term-1", "needs-you")), row("t2", "Newer", "mbp", live("term-1", "working"))],
                "merging": [],
                "shelf": [row("t3", "Waiting", "studio", json!({ "running": false, "state": "blocked", "agent": "claude", "waits": [{ "id": "t1", "name": "Oldest" }] }))] }],
            "shelf": [{ "id": "t3", "name": "Waiting", "folder": "/w" }],
            "desk": [{ "id": "t2", "pane": "term-1", "branch": "newer" }]
        })
    }

    #[test]
    fn a_desk_row_says_how_long_its_agent_has_been_idle_or_waiting_by_the_clock_of_the_machine_that_runs_it() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
        let row = |fields: Value| {
            let mut task = json!({ "id": "p1", "task": "t1", "name": "A", "where": "desk", "several": fields["machine"].is_string() });
            task.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            let text = show(&json!({ "action": "list" }), &json!({ "agent": "claude", "tasks": [task], "shelf": [] }));
            text.lines().nth(1).unwrap().to_string()
        };
        assert_eq!(row(json!({ "running": true, "status": "idle", "idleSince": now - 7200.0 })), "t1  A  idle  idle 2h");
        assert_eq!(row(json!({ "running": true, "status": "idle", "idleSince": now })), "t1  A  idle  idle <1m");
        assert_eq!(row(json!({ "running": true, "status": "needs-you", "idleSince": now - 300.0 })), "t1  A  needs you  waiting 5m");
        assert_eq!(row(json!({ "running": true, "status": "working", "idleSince": null })), "t1  A  working");
        assert_eq!(row(json!({ "running": false, "status": "exited", "idleSince": now - 90000.0 })), "t1  A  stopped  idle 1d");
        assert_eq!(row(json!({ "running": true, "idleSince": null })), "t1  A  running", "it never ran a turn");
        assert_eq!(row(json!({ "machine": "studio", "state": "x", "running": true, "status": "idle", "idleSince": now - 7200.0 })), "t1  A  idle  idle 2h  on studio");
        assert_eq!(row(json!({ "machine": "studio", "state": "x", "running": true, "status": "working", "idleSince": null })), "t1  A  working  on studio");
        assert_eq!(row(json!({ "machine": "studio", "state": "x", "running": false, "status": "exited", "idleSince": now - 7200.0 })), "t1  A  stopped  idle 2h  on studio");
        assert_eq!(row(json!({ "machine": "studio", "state": "started" })), "t1  A  started  on studio", "nothing is known of it but its record");
    }

    #[test]
    fn the_list_is_the_same_on_every_machine_and_says_where_each_task_is() {
        let list = |machine: &str, away: Option<f64>| {
            let (name, status) = if machine == "mbp" { ("Newer", "working") } else { ("Oldest", "needs-you") };
            let panes = json!([{ "id": "term-1", "name": name, "agent": "node", "running": true, "status": status, "tabs": 2 }]);
            let mut reply = json!({ "agent": "claude", "tasks": panes });
            one_desk(&mut reply, &seen_from(machine, away));
            (show(&json!({ "action": "list", "repo": "/r" }), &reply), reply)
        };
        let (text, mbp) = list("mbp", None);
        assert_eq!(text, "Desk · 2 of 3\nt1  Oldest   needs you  on studio\nt2  Newer    working    on mbp\n\nShelf\nt3  Waiting  blocked    waits for \"Oldest\"  on studio");
        assert_eq!((&mbp["tasks"][0]["id"], &mbp["tasks"][0]["task"]), (&json!("t1"), &json!("t1")), "a pane's ID is only given for a task here: {mbp}");
        assert_eq!((&mbp["tasks"][1]["id"], &mbp["tasks"][1]["task"], &mbp["tasks"][1]["tabs"], &mbp["tasks"][1]["branch"]), (&json!("term-1"), &json!("t2"), &json!(2), &json!("newer")));
        assert_eq!(list("studio", None).0, text);
        assert!(!output::shorts(&mbp).iter().any(|(id, _)| id == "term-1"), "a pane's ID never prints as its task's: {mbp}");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
        let (away, _) = list("mbp", Some(now - 300.0));
        assert!(away.contains("needs you  on studio, away (seen 5m ago)"), "{away}");
    }

    #[test]
    fn a_pick_and_a_shelve_say_what_happens_and_where() {
        let said = |action: &str, reply: Value| show(&json!({ "action": action }), &reply);
        assert_eq!(said("pick", json!({ "task": "t1", "machine": "studio", "starts": true, "away": false })), "moved t1 to the Desk: it starts on studio");
        assert_eq!(said("pick", json!({ "task": "t1", "machine": "studio", "starts": true, "away": true })), "moved t1 to the Desk: studio is away, and starts it when it's back");
        assert_eq!(said("pick", json!({ "task": "t1", "machine": "mbp", "starts": false, "why": "no worktree" })), "moved t1 to the Desk, but it didn't start: no worktree");
        assert_eq!(said("shelve", json!({ "task": "t1", "machine": "mbp", "pane": "term-1", "running": true })), "moved t1 to the Shelf, still running: `kanna task pick t1` brings it back");
        assert_eq!(said("shelve", json!({ "task": "t1", "machine": "studio", "away": true })), "moved t1 to the Shelf, studio is away, and follows when it's back: `kanna task pick t1` brings it back");
    }
}
