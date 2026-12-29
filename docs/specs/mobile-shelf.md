# Phone: the Shelf

**Status:** built on the LAN ([slice 2](mobile-app.md#9-build-order)); a planner's last words aren't · **Tested:** e2e `phone_shelf` (one daemon, the mock as claude), the daemon's `the_phone_shows_a_queued_task_in_the_merge_queue_with_its_stage_and_place_then_how_it_left`, `real_agent_last_words` (real claude and codex), `crates/kanna/tests/machines_shelf.rs` (two daemons), `kanna-detect` `last_words`, `FlowTests` on the fixture backend, `DeviceTests.testShelf` on a real iPhone · **Part of:** [Kanna on the phone](mobile-app.md) · **Builds on:** [one Desk](one-desk.md), [tasks across machines](machine-tasks.md), [agent messaging](agent-messaging.md), [Shelf runners](shelf-runners.md)

The phone shows the repo's tasks wherever they run, and does three things with them: **pick**, **message** and **read**. Anything else, you ask the planner. A pick lands on a Mac whose app is closed, a task that needs you says why, and a message to a task that hasn't started goes with its first message.

## Contents

1. [The list and a task](#1-the-list-and-a-task)
2. [Pick](#2-pick)
3. [Last words](#last-words)
4. [A message to a task that hasn't started](#4-a-message-to-a-task-that-hasnt-started)
5. [Rejected](#5-rejected)

## 1. The list and a task

- **`tasks.list {repo}`** to the planner machine: the project's Desk, Shelf and Merging, in the Macs' order, from the [replicated records](machine-tasks.md#1-the-replicated-shelf). Each task has `desk` (true or false) and its `machine`. Live status isn't in the records, since each change would be a write that's [never compacted](machine-tasks.md#1-the-replicated-shelf), so the daemon asks each owner with [`machine call`](machines.md#5-the-app-link-over-the-network) and merges the replies. A machine it can't reach shows its tasks as last known, with `awaySince`, and `starts` when a pick waits for it. The reply also holds `limit`, `machines` (rows name theirs when there's more than one) and the names of the five tasks `done` last.
- **`task.read {task}`** answered by the machine that runs the task, through the planner machine: the first message, the messages in and out, last words, what it waits for, its branch.
- **`task.send {task, id, text}`** leaves a message from `phone`, as the chat's do, so the task knows you can't see its terminal, through [`kanna task send`'s path](agent-messaging.md#1-sending): it wakes a stopped Shelf task, and waits on a Desk task you stopped. `id` is chosen on the phone, so sending twice delivers once. The thread shows the same receipts as the chat.
- **Fresh while you look:** the daemon sends `tasks {repo}` within a second of a change here, and the phone also lists again every 5 s while the Shelf tab shows, since another machine's status has no notice.
- **`since`** is when the status began: a turn's start while it works, else [when its agent stopped working or asked](desk-view.md#6-how-long-the-agent-has-been-idle), by the clock of the machine that runs it. Before, a stopped task's was its last event of any kind, looking at it included, and a restart of the daemon reset a running one's.
- **Move to Desk shows only for Shelf tasks.**

### The merge queue

Telling a task to merge ends its agent and moves its workspace to the Shelf ([merge queue](merge-queue.md)). Shown as a stopped Shelf task, it looked as if merging had thrown it off the Desk, so a queued task is a state of its own, as on the Mac's [Merge queue tab](merge-queue-tab.md#1-the-tab).

- **`status: merging`,** with `desk` false and `queue: {stage, position, after, why}`: `stage` is the running stage's label from the repo's pipeline (`merging`, `resolving conflicts`, `testing`, `judging a failure`), `queued` while it waits, `needs you` while its run is paused, or `landing`; `position` is its place in line, `after` the name of the entry ahead of it, and `why` what a paused or landing entry waits for. `since` is when the stage started.
- **A group of its own, Merging,** between the Desk and the Shelf, in queue order: a queued task is neither on the Desk nor can it be picked, and the Mac gives the queue its own tab for the same reason. A row says the stage and the place in line (`testing · 1st in line`, `queued · 2nd in line, after Stats in local time`); a paused one says `needs you` and why. Its page says *In the merge queue* and its place, with no Move to Desk.
- **How it left:** a failed merge puts the task back on the Shelf with `status: failed` and `failed: WHY`, the queue's reason, until it's queued again; its row says `merge failed · WHY`, and its page a banner with why. A running agent's status shows over it, as in `kanna task list`. A task that landed is done: `tasks.list` adds `landed`, the names of the tasks done lately that left by the queue, and the done list says *landed* beside them, *done* beside the rest.

## 2. Pick

**Move to Desk** puts the task on the project's [one Desk](one-desk.md), the same on every Mac, so there's no Desk to choose and no app has to be open.

```mermaid
sequenceDiagram
    participant P as phone
    participant H as the machine the phone is linked to
    participant O as the task's machine (dev-1)
    participant M as mbp (app closed)
    P->>H: task.pick {task, room?}
    alt three already
        H-->>P: task_limit
        Note over P: sheet: which to move to the Shelf
        P->>H: task.pick {task, room: TASK}
    end
    H->>H: write desk on the task's record
    H-->>P: ok
    H-->>O: sync: starts it if it's stopped
    H-->>M: sync
    Note over M: Kanna.app opens: the task is on its Desk
```

- **A full Desk** offers which of its three to move to the Shelf, whichever machines they're on: `room` shelves that task and picks this one in one write. Shelving isn't an action of its own on the phone.
- **A task whose machine is away** can be picked: the row says *starts when dev-1 is back*, and the page says so before you pick. A blocked task can't be.
- **A task that didn't start** stays on the Desk and says why.
- **Two picks at once while apart** can make four. The Desk shows four, and the next pick is refused; nothing is thrown away.
- **Desk news:** a pick from the phone tells the planner, [as any change it didn't make](desk-news.md).
- **What stays the app's:** the active task and which window shows what ([the app and the Desk](app-desk.md#2-rules)).
- **Versions:** the phone says `stream: 2` in its requests, for one Desk. A phone from before still gets a list it understands, with one Desk to pick for; a phone that finds an older Kanna on the Mac says to update it there.

## 3. What a task says

A task answers the phone the way the planner does, and what it writes anywhere else reaches you as last words.

- **`kanna phone say`, `ask` and `show`** from a task's terminal go on that task's page, as the [chat's commands](mobile-chat.md#2-what-the-planner-sends) do: formatted text, tappable choices, code cards. They're rows of `phone_chat` under the task's ID, and `task.read` carries them as `items`, so they read through the planner machine like everything else on the page. `show` reads the agent's own `HEAD`.
- **A message from the phone arrives as `[message from phone]`,** and the `kanna-tasks` skill says what it means: you can't see the terminal, so answer with `kanna phone`, and ask with `kanna phone ask`, never a prompt tool, which would hold your answer.
- **A choice** is `task.choose {task, id, seq, choice}`: the task's machine keeps it on the question, then it's a message, `I chose: LABEL`. Typing answers too, and the choices go.
- **An open question is *needs you*:** the newest item is an `ask` with no choice and no message from the phone since, and the Shelf says so though the agent's turn is over.
- **A turn that used `kanna phone` adds no last words,** so nothing shows twice. A task nobody messaged from the phone still shows its replies below, so nothing depends on an agent remembering.
- **A question dialog** in the task's terminal shows on its page as a card the phone answers ([questions](mobile-questions.md)); a message waits until it's answered, and says so.

### Last words

*Needs you* is no use without what the agent said, and that's in its terminal, not its messages. The daemon keeps the final text of each of a task's turns, and the question if it's asking one, so the phone reads a task's replies as a conversation.

- **When:** at each turn's end, and when its status goes to `needs-you` ([agent status](agent-status.md#3-the-report-osc-7501)), and again 2 s later, since an agent can report before its session file has the turn. A task with no row, one that stopped before this was built, is read when the phone opens it.
- **Where from:** the agent's own session, which Kanna already finds to resume it ([planner resume §2](planner-resume.md#2-each-agent)). A reader per agent in `kanna-detect`, next to the quit files:

| Agent | Reads |
|---|---|
| claude | The session's JSONL under `~/.claude/projects`: the last assistant text, or a pending question tool's input |
| codex | Its rollout file, running or stopped: the last `agent_message` or assistant message, or a pending `request_user_input` |
| opencode | Its database, as for resume |
| agy | Nothing: the phone shows the status alone |

- **Kept** in `said` in `kanna.db`: who, when, whether it's a question, text, the last 8 KB. One row per reply, the newest 100 per task; the same text again is the same reply, since a turn is read twice, so two identical replies in a row show as one. `task.read` sends them oldest first as `said`.
- **For a planner too (not built):** the row is keyed by `who`, so a planner's can sit beside the tasks' and *Needs you at studio* can have words.
- **Best effort:** a reader that fails (a new session format, say) logs it and adds no row. The phone then shows the status alone. e2e `real_agent_last_words` runs real claude and codex against the mock model, so a format change fails a test.
- **Plain text on the phone:** it's an agent's output, shown as text with no links acted on. The phone formats its bold and inline code, and shows every reply in the thread, by when it was said, under the first message, which stays at the top: sending a message hides nothing.

## 4. A message to a task that hasn't started

**Before this:** the message was queued and the task wasn't woken for it (`candidates` wakes only a task with a folder or pane). It was delivered at the end of the first turn, after the agent had done the whole job without it, and a task granted to another machine left it behind in the old daemon's `messages` table.

**Decision:** it goes with the first message.

- **A `notes` field** on the task's replicated record takes the text, so a grant or takeover carries it. `task.send` and `kanna task send` both write there when the task is `waiting`.
- **The first prompt** is the first message, then each note as `[message from SENDER] TEXT`, in order. The first message itself stays as written. `kanna task messages` lists the notes too.
- **It doesn't start the task:** a message doesn't jump the queue, [as for a stopped task](agent-messaging.md#3-stopped-tasks), and a blocked task stays blocked.
- **The phone says** *Waits until it starts*, then *Read* once the task has started.

The planner still can't change a first message; a task whose whole brief is wrong is made again, [as the skill says](../../.agents/kanna-skills/skills/kanna-tasks/SKILL.md#add-tasks-to-the-shelf).

## 5. Rejected

- **Greying out closed Macs** (the stopgap for D4): it makes Pick useless when you most want it.
- **The active task on the phone:** it's [how one app presents its work](app-desk.md#5-rejected).
- **Last words from the screen:** the daemon has it, but a TUI's screen is chrome, wrapped lines and spinners.
- **`kanna phone` as the only way out of a task:** a task would have to remember, so last words stay underneath it.
- **Starting a task from the phone:** ask the planner, who can check what it waits for.
- **Delivering a note at the first turn's end,** as today: the agent does the whole job before it reads *don't forget X*.
