# Agent messaging

**Status:** built · **Tested:** e2e `parked_claude`, `real_agent_parked` ([a parked Claude](#6-a-parked-claude)), `agent_messaging` (the mock agent as `claude` on its socket, a parked `claude` reached on its job's socket and one with no job warned about, a stopped `claude` woken by a message that makes its socket late and isn't warned about, as `codex` through its app-server, as `agy` warned), `real_agent_messages` (real Claude mid-turn, stopped and killed; real Codex busy and interrupted), `machine_remote_messages` (a task's, the planner's and your message to a task on another machine read by its Claude, and a prompting task's reported held), `message_unknown_status`, `md_comments`, `page_comments`, `comment_before_socket` and `markup_events` (comments and thread events as messages), `cargo test -p kanna-daemon` (messages, codex_remote, db), `project_import` (a task resumed after an import starts without `SendMessage` and messages its planner), `cross_project_messages` (two projects: a task's message to the other project's closed planner waits and reaches it once it opens, one to it open says delivered, both projects' `task messages` list them, and the planner's answer reaches the task as from `planner:tabo`), `cargo test -p kanna-daemon` (`a_task_reaches_another_projects_planner…`, `another_projects_planner_that_isnt_open…`, `a_message_sent_to_another_machine_is_kept_here…`) and `-p kanna` (`send_tests`: the reply's words) · **Builds on:** [tasks](tasks.md), [Shelf runners](shelf-runners.md), [agent status](agent-status.md), [Codex's app-server](codex-app-server.md) · **Why this design:** [research](../research/agent-messaging.md)

The user, the planning agent and task agents leave each other messages with `kanna task send`, and [doc markup](doc-markup.md#3-reaching-the-agent) comments on a doc reach its agent the same way. Agents send one only when the user asks them to pass something on, or to answer a message they got. The daemon keeps each one in `kanna.db` and hands it to the recipient's agent through the agent's own door: Claude's messaging socket, at once, since Claude holds it for the next step of its turn; Codex's app-server queue, at once, since Codex runs it after the turn. Nothing is typed into a prompt, so a message never lands in your draft, isn't lost while the agent is stopped, and shows in the agent's own terminal. Only Claude and Codex take messages; for opencode and agy `kanna task send` warns.

## Contents

1. [Sending](#1-sending)
2. [Delivery](#2-delivery)
3. [Stopped tasks](#3-stopped-tasks)
4. [CLI](#4-cli)
5. [How it's built](#5-how-its-built)
6. [A parked Claude](#6-a-parked-claude)
7. [Another project](#7-another-project)
8. [Glossary](#8-glossary)

## 1. Sending

```mermaid
flowchart LR
    U["user"] -->|"kanna task send TASK"| T["task's agent"]
    P["planning agent"] -->|"kanna task send TASK"| T
    T -->|"kanna task send OTHER"| T2["another task's agent"]
    T -->|"kanna task send planner"| P
    T -->|"kanna task send planner:tabo"| Q["another project's planning agent"]
    C["a doc's comment or reply"] -->|"tasks comment"| T
```

- **Who to:** a task (any form `kanna task list` takes: `task-71af`, `71af`, its agent's pane), of this project or another, `planner`, the planning agent of the sender's repo, or `planner:PROJECT`, another project's planning agent ([§7](#7-another-project)).
- **Who from:** the task whose terminal runs the command (`$KANNA_TERMINAL`), else `planner` from a planning terminal, else `user`. A message to a task on another machine is from the same sender, with the same permission class: the sending machine's daemon says who sends and in what class, and hands the message to the task's machine itself ([§2](#2-delivery)). The CLI never names a sender or a class: the daemon goes by what it knows of the terminal that runs the command. A doc's comment is from `user`, since you wrote it. A [schedule](scheduler.md) leaves messages too, from `schedule NAME`, carrying your permissions as yours do.
- **What it looks like:** `[message from task-5e2c "Send spec"] Is your spec final?`. From another project it names that project: `[message from task-5e2c "Send spec" in tampopo-stays]`, or `[message from planner:tampopo-stays]` from its planner, which is also the address to answer. A comment keeps its own header instead, `[kanna comment c2 · docs/specs/tab-container.md:18]`, then the quoted passage and your words, and resolving or reopening a thread sends `[kanna resolved c2 · FILE:LINE]` or `[kanna reopened c2 · FILE:LINE]`, as [doc markup](doc-markup.md#3-reaching-the-agent) shows. Several waiting messages go in one prompt, oldest first, a blank line apart.
- **The user starts them:** the skills tell agents to send a message only when the user asks. A task that's done or needs you says so in its own chat, and the Desk view and strip show it; the planner never asks a task to report back or sends tasks to talk to each other.
- **Answering:** a task answers a message once, briefly, with another `kanna task send`, since the sender can't see its chat, and a message from `user` in the chat. The planner tells you in its chat what a task's message means for you, without a back-and-forth with the task. Nobody waits on an answer: it comes as a turn of its own.
- **A done task takes none:** `kanna task send` says it's done.
- **Only Kanna's channel:** Kanna starts Claude with `--disallowedTools=SendMessage` (tasks, the planner, the quiz agent, pipeline stages), so a Claude agent can't address another Kanna agent by Claude's session name ([below](#claudes-session-names)).

### Claude's session names

Kanna hands Claude its messages through Claude's own cross-session socket, so a Claude agent may try to answer with Claude's `SendMessage` tool, addressed to a name from `ListAgents`. Those names are Claude's, derived when the process starts: the folder's name and two characters that change with every start (`task-6bcbfd78-62`, then `task-6bcbfd78-d0`; `tabo-a1`, then `tabo-3d`). A resumed conversation still holds the old one, so after a [project import](project-folder.md#4-kanna-project-import), a stop and start, or any restart, `SendMessage` says `unreachable` (the bug that brought this in: a task resumed after `tabo` was imported couldn't answer its planner). Kanna's addresses, a task's ID and `planner`, are kept in `kanna.db` and follow an import, and a message to a stopped task waits and wakes it.

- **Chosen: Kanna's channel only.** Claude's `SendMessage` is disallowed for every Claude Kanna starts; its messaging socket still takes Kanna's messages (checked with Claude Code 2.1.337). The `=` form matters: `--disallowedTools` takes several values, and `--disallowedTools SendMessage 'FIRST'` would take the first message as a second tool. `ListAgents` stays: it only lists.
- **Rejected: a stable name** (`claude --name`, the task's ID, `planner-PROJECT`): it would fix the name across a folder change, but `SendMessage` still reaches only a running session on this machine, keeps no record, shows nothing on the Desk, can't wake a stopped task, and the same project's planner in two Kannas (prod and staging) would share a name.
- **Cost:** a Kanna agent can't message a Claude session Kanna didn't start. An agent started before this change keeps `SendMessage` until it next starts; [moving an instance](instance-move.md) keeps agents running, so they keep it too.
- **From the phone:** a message to the planner or a task is from `phone`, and it answers with `kanna phone` ([phone chat](mobile-chat.md#3-the-conversation), [Shelf §3](mobile-shelf.md#3-what-a-task-says)). Both carry the recipient's permission class, as yours do.

## 2. Delivery

```mermaid
sequenceDiagram
    participant S as sender
    participant D as daemon (kanna.db)
    participant F as thread file
    participant T as recipient's agent
    alt a message
        S->>D: kanna task send task-71af "Is your spec final?"
        D-->>S: queued, and when it reaches the agent
    else a doc's comment
        S->>F: thread c2, Waiting
        S->>D: tasks comment: the agent's pane, c2, its text
        D-->>S: waiting
    end
    alt claude
        D->>T: its messaging socket, now: <cross-session-message from-mode="bypass"> [message from task-5e2c …] Is your spec final?
        Note over T: read at its next step, or as a new turn
        T-->>D: idle: its OSC 7501 report
    else codex
        D->>T: its app-server, now: thread/queue/add on its session
        Note over T: its turn runs on, then the queue starts a turn
        D->>T: thread/queue/list: it has left the queue
    end
    D->>D: delivered
    opt a comment
        D->>F: c2 Sent
    end
```

- **When each agent gets it:** the table says when Kanna hands a message over, from what [its status](agent-status.md#3-the-report-osc-7501) reports. Each rule rests on a [test with the real agents](../research/agent-messaging.md#7-messages-to-a-busy-agent).

| Status | Claude | Codex |
|---|---|---|
| idle | now | now |
| working | now, unless Claude would hold it for your approval | now, into its queue |
| needs you | waits until you've answered | now, into its queue |
| unknown | now | now, into its queue |

- **Why Claude takes it mid-turn:** Claude keeps a message that arrives during a turn and adds it to its next model request, in order, as sent "while you were working". A long tool call, your draft and an open question are left alone, and it never takes a message as the answer to a prompt.
- **Why needs you waits:** Claude can't read it until you've answered. A Shelf runner stops a task at that point without answering, and a task stopped asking isn't woken for a message: it gets it once you've started it and answered ([an agent that asks](shelf-runners.md#an-agent-that-asks)).
- **Why approval waits:** Claude's dialog for a message from another permission class opens at once, over the turn, and reports blocked, which ends a Shelf turn. At its prompt the dialog does no harm.
- **Why Codex's queue:** `thread/queue/add` keeps a message in Codex's own durable queue, and Codex starts a turn with it once the thread is idle: at once at its prompt, after the running turn otherwise. The answer it's streaming, an open approval and your draft are left alone. `turn/start` and `turn/steer` on a busy Codex cancel the response in flight and drop its text. The queue is an experimental API, so Kanna asks for it (`experimentalApi`); a Codex that refuses it gets a `turn/start` at its prompt, and mid-turn the sender is warned and the message tries again.
- **After Esc:** an interrupted turn leaves Codex's queue where it is. When the queue still holds a message on two looks in a row and the thread is idle, Kanna calls `thread/queue/start`.
- **Unknown status:** after a daemon restart, say, Kanna has no report until the agent's next one. Neither agent needs one: both get their messages regardless. A terminal that has run no agent Kanna can reach for 10s, long enough for one to start, gets a warning from `kanna task send` and `kanna task messages`, and a toast.
- **Delivered at the turn's end:** a message handed to a working Claude lives only in Claude's memory until its next model request, and a hard kill or hangup loses it: resuming doesn't bring it back. So Kanna keeps it waiting until Claude reports idle, which it does only after reading everything it holds. If the agent ends first, the message goes again to the next agent: one Claude had already read arrives twice, which beats losing it. A daemon restart in that window sends it again too. A message in Codex's queue survives a kill and runs when the thread resumes, so Kanna counts it delivered once it has left the queue, and sends it again only when the pane runs another session or no Codex at all, taking it out of the old queue first.
- **Claude takes it on its messaging socket:** every Claude Code session listens on a Unix socket for messages from other local sessions, and Kanna writes the message there as one JSON line. Claude shows it as "Another Claude session sent a message:".
- **It says the sender's permissions:** Claude holds a message for your approval when its sender's permission class (`bypass` or `prompting`) isn't its own, or when the sender states none and Claude bypasses prompts, as Kanna's agents do. So Kanna wraps the message in Claude's envelope with `from-mode`: a task's or planner's own class, from its command line when it sends (`--dangerously-skip-permissions`, `--yolo`, `--permission-mode bypassPermissions` and the like mean `bypass`); for a message from you, one of your schedules, the planner's [Desk news](desk-news.md) (`desk`, reporting what you or Kanna did) or anything from `kanna` (a [crash report](crashes.md#5-report), a stale task's catch-up), the recipient's, since you could type it yourself. Several messages at once are `bypass` only if every one is. A prompting agent's message to an unprompted Claude waits for your approval in that Claude.
- **Across machines:** `kanna task send` to a task another machine runs or to a project whose planner is on another (`planner:PROJECT`, [§7](#7-another-project)), goes to this machine's daemon like any other. The daemon knows the sender (the task or planner of the terminal that runs the command) and its class (its command line here), and hands the message to the task's machine's daemon over their paired link, as the `replica` action `send` with `from`, `repo`, `mode` and the sender's project (`origin`, `originIdentity`). That machine takes a sender and a class only there, where kanna-net vouches the request comes from a paired machine's daemon: a `sync` stream, which a certified app or phone can't open, whose remote key kanna-net hands the daemon beside the request, never in it ([machine tasks](machine-tasks.md)), and that key must be one of your machines now. A `replica` `send` from anywhere else is refused: a control stream, an app link, and `kanna.sock`, where a `peer` argument once let any local caller, a task's agent included, send as another machine's planner in `bypass`. It takes only `bypass` or `prompting`, and a task's class only from the machine the [replicated Shelf](machine-tasks.md#1-the-replicated-shelf) says runs it; anything else, or no class at all, means the class isn't known, so the message says none and Claude holds it, reported held. A message from you gets the recipient's class there, as on one machine. `tasks send` itself takes no `mode` from any caller, and refuses one that names a `sender`. Before, it took both, so any caller on `kanna.sock`, or a certified app over the link, could name a task or `planner` as its sender and, since `c94cd4f8`, claim `bypass` for it. It refuses rather than ignores, since a Kanna from before this on another machine still names its sender that way: ignored, its agent's message would be taken as yours, with the recipient's class. Update that machine.
- **Held, not delivered:** Kanna knows Claude's rule, so it knows when Claude will hold a message: the sender's class isn't the recipient's, or it's unknown and the recipient bypasses prompts. `kanna task send` warns at once (`warning: Claude holds it for your approval in its terminal: …`). Kanna still writes it to Claude's socket, since you can approve it there, but records it `held` with that reason instead of delivered (`messages.held`): it isn't sent again, `kanna task messages` lists it `held` with why, a toast says so, and the task gets a `held` event. A batch is handed over messages Claude takes first, so one it would hold doesn't hold the rest.
- **`from-mode` is Claude's check, not Kanna's boundary:** Kanna passes it on so Claude doesn't hold every message, and enforces nothing with it. A Codex message carries no mode, and the sender is the `by` the client names (`$KANNA_TERMINAL`), not one Kanna checks against the connection; its class is the one the daemon knows for that terminal, never one the client states. Neither gives anyone more than they had: whatever can reach `kanna.sock` can already type into any agent's prompt (`kanna send`) and answer its approval menu (`kanna send-key`), and any process of yours can write to Claude's messaging socket or Codex's app-server directly. The boundary is who can reach `kanna.sock`. An agent whose permission rules allow `kanna task send` but not `kanna send` can still get a `--yolo` Codex to act for it.
- **Codex takes it through its app-server:** Kanna starts every Codex with an app-server of its own ([Codex's app-server](codex-app-server.md)), and a message joins its session's queue. The TUI shows it as a prompt when its turn starts.
- **Your prompt is left alone:** neither touches what's in the agent's input, so a draft you left there, or the agent's suggested next prompt, stays as it is, and a message doesn't wait on your typing.
- **Comments to an agent with no door are typed:** a doc's comment goes into a messages queue only when its pane is a task's agent, or the planner, with a door (or a stopped or just-started task whose agent has one). A Claude or Codex inside its 20s grace counts as having one, reported status or not. For any other pane, and for a Claude or Codex still with no door after the grace, it's typed at once, as [doc markup](doc-markup.md#3-reaching-the-agent) always did, so markup keeps working with every agent.
- **Never typed:** a message with no door (a Claude without a socket, a Codex started some other way, or any other agent) waits and Kanna warns: `kanna task send` and `kanna task messages` say why, the daemon logs it and raises a [toast](toasts.md#its-first-user-messages-that-wait).
- **Not while it starts:** a Claude writes its registry entry a moment after it starts, often after it first reports idle, and a stopped Shelf task woken by a message has only just started. So until a Claude's or Codex's process is 20s old (`messages::GRACE`), a missing door isn't a warning: the message waits, tried again at least every 5s, and goes once the door is there. A door still missing after that warns. Any other agent never has one, and warns at once.
- **Once:** marked delivered when the agent took it, apart from the repeat above; one that fails is tried again 3s later, and one with no door every 5s. A waiting message outlives a restart of the daemon.
- **Kanna's own messages to the planner:** from `kanna` (a crash, [crashes](crashes.md)) and from `desk` (a Desk change it didn't make, [Desk news](desk-news.md)), both in the planner's own class.
- **The planner:** the planning terminal of a Desk whose folder is the sender's repo, or for `planner:PROJECT` that project's ([§7](#7-another-project)) (the first, if several are). With none open, the message waits until one is; if it [moved to another machine](planner-move.md#7-messages-schedules-news-and-the-phone), the message is passed on there.

## 3. Stopped tasks

```mermaid
flowchart TD
    M["a message for a task"] --> R{"its agent runs?"}
    R -->|yes| W["delivered as in §2"]
    R -->|"no, on the Shelf"| B["it runs for it, as one of shelf.runners,<br/>taking its turn by age"]
    B --> W
    R -->|"no, on the Desk"| S["waits until you start it"]
    S --> W
    W --> E{"on the Shelf?"}
    E -->|yes| X["its next turn's end stops it, as before"]
```

- **A stopped Shelf task runs for a message,** resuming its session, as a [runner](shelf-runners.md). One from you, on the Mac or the phone, runs it at once, past the limit. Any other joins the one queue of Shelf tasks and takes its turn by when it was made, so an older task that hasn't started goes first and a newer one goes after. The planner's merge nudges message many tasks at once, and they shouldn't jump new work. With `shelf.runners` 0 it waits.
- **A running Shelf task with a message waiting isn't stopped** at its turn's end: it gets the message, and the turn that starts ends it as usual (Kanna gives the agent 5s to start on it). A message Claude read during the turn starts no new turn, and the turn's end stops it as usual. One whose turn ends asking you is stopped as before, and runs again for the message when its turn in the queue comes.
- **A task stopped on the Desk stays stopped:** you stopped it. It gets its messages when you start it.
- **Only a task whose agent takes messages runs for one:** a stopped task started as another agent isn't woken for a message it couldn't take.
- **A task that hasn't started isn't woken:** the message goes with its first message, in a `notes` field of its replicated record ([phone Shelf §4](mobile-shelf.md#4-a-message-to-a-task-that-hasnt-started)), and `kanna task send` says so.

## 4. CLI

| Command | Does |
|---|---|
| `kanna task send TASK\|planner\|planner:PROJECT TEXT` | Leave a message; waits up to 6s for the agent to take it, then says what happened ([the reply](#the-reply)) |
| `kanna task messages [TASK]` | A task's messages, sent and received, or every message: when, from (with its project, when it's another), to (`planner:PROJECT` for another project's planner), delivered, waiting or held (and why: Claude holds it for your approval, or its agent has no door), `on MACHINE` for one sent to another machine, the text |

## 5. How it's built

- **`messages` table** in `kanna.db` ([database](database.md)): who to (a task ID or `planner`), the repo, who from, when, when delivered, the text, and for a comment its doc and thread (`comment`, JSON). Keyed by task, not terminal, since a restart gives an agent a new `term-N`.
- **The daemon delivers** (`Tasks::deliver` in `tasks.rs`, `messages.rs`): it keeps every agent pane's status and since when (`Ready`), updated from the status events agent status sends, and on each tick hands waiting messages to each recipient that can take them (`messages::mid_turn`), off the main thread. What a working Claude holds is kept in `Tasks::unread` with its door, until it reports idle (delivered) or its door changes (they go again). What Codex's queue holds is kept in `Tasks::queued` with its thread and submission, and every 2s `messages::codex_queue` says which have left it (delivered). Each delivery is a `messaged` event on the task.
- **Which door** (`messages::Channel`): agent status knows the pane's agent and its pid, and the pid's start time gives the agent's age for the grace (`lifeline::age_of`). Claude: its socket from its registry entry, or the socket of the job running its conversation when it's [parked](#6-a-parked-claude). Codex: the `--remote unix://SOCKET` its TUI was started with. Anything else: none, and a waiting message holds no runner and wakes no stopped task.
- **Claude's socket** (`messages::inbox`, `messages::post`): agent status knows the pane's agent and its pid; Kanna reads `~/.claude/sessions/PID.json` (Claude's own registry: its `messagingSocketPath`, `peerProtocol` 1) and writes `{"type":"user","message":{"role":"user","content":ENVELOPE}}` there off the main thread. When Claude was started with `CLAUDE_CONFIG_DIR`, the registry is there instead; Kanna reads it from the agent's environment. Kanna follows the entry's `parkedJobId` each time it looks ([a parked Claude](#6-a-parked-claude)). No auth: on macOS the socket is your user's alone (0600), and Claude takes a message from any process of yours.
- **The envelope** (`messages::envelope`, `messages::permissions`): `<cross-session-message from-mode="MODE">`, a newline, the text, a newline, `</cross-session-message>`, checked against Claude Code 2.1.303. Claude takes it only in exactly the form it would write, so a closing tag inside the text is escaped as Claude escapes it (`<\/cross-session-message`); one Kanna doesn't escape the same way leaves the message held for your approval, never lost. The sender's class is kept with the message (`messages.mode`), and a message Claude holds keeps why (`messages.held`).
- **Codex's app-server** (`messages::codex_post`): a WebSocket on the server's Unix socket, JSON-RPC `initialize` with `experimentalApi`, `thread/loaded/list` and `thread/read` to find the session (not the ephemeral thread Codex titles it with), then `thread/queue/add` with `clientUserMessageId` `kanna-ID`.
- **Comments** (`Tasks::comment`, the `tasks` action `comment` the app calls): queued from `user` with their thread when the pane takes messages or is `Tasks::coming_up`, else typed with `send`; on delivery `Tasks::mark_sent` sets the thread's status from `waiting` to `sent` in its file (`kanna-threads`, the CLI's code and lock), once none of its comments still waits.
- **Runners** (`Tasks::fill`) wake a stopped Shelf task with a message (`Tasks::wake`: the pane's resume command, or a new agent if its pane is gone), and the turn's end skips a pane with mail.
- **The planner** is found from the daemon's layout: a planner workspace's terminal, running, whose folder's repo is the message's.

## 6. A parked Claude

Claude Code 2.1.321 can move a conversation out of its terminal into a background job: `←` on an empty prompt (its footer says `← for agents`), or `/background`. The terminal's claude stays, now showing Claude's agent view (`Your conversation moved to the background — enter opens it`), and Enter opens the job in the same terminal, your typing going to it. But it no longer runs the conversation: a claude that Claude's own daemon starts (`claude --bg-pty-host`, a child of launchd, not of the terminal's claude) runs it as a fork (`--fork-session --resume OLD.jsonl --session-id NEW`), and the old transcript ends with a `continued-in` record naming the new session.

```mermaid
flowchart LR
    K["Kanna"] -->|"agent status: the pane's pid"| E["sessions/PID.json<br/>kind interactive<br/>parkedJobId JOB"]
    E -->|"parkedJobId = jobId"| J["sessions/JOBPID.json<br/>kind bg, jobId JOB<br/>sessionId NEW"]
    K -->|"writes the message"| S["the job's messagingSocketPath"]
    J --> S
    E -.->|"its own socket takes nothing in"| X["lost"]
```

| Entry | `kind` | Links | `messagingSocketPath` |
|---|---|---|---|
| `PID.json`, the terminal's claude | `interactive` | `parkedJobId: JOB`, kept while the job is open in the terminal | its own, which takes nothing into the conversation |
| `JOBPID.json`, the job | `bg` | `jobId: JOB` (the first 8 of `sessionId`, the fork's) | the conversation's |
| `SPAREPID.json`, a worker Claude's daemon keeps warm | `bg` | its own `jobId` | another conversation's |

- **Kanna delivers to the job** (`messages::inbox`): when the pane's entry names a `parkedJobId`, it takes the entry whose `jobId` is that job, checked as the pane's own is (named for its `pid`, `peerProtocol` 1) and live: its pid runs a process that started no later than the entry's `startedAt` (2s slack), so an entry a dead job left, or its pid reused, isn't taken. Only `jobId` picks it: the daemon's spare workers are `bg` too, and each takes messages into a conversation of its own.
- **No job, no door:** no such entry, or one with no socket, is a missing door. The message waits and warns as for a Claude with no socket: `Claude (pid PID) moved its conversation into background job JOB, and no running Claude in DIR has it`. A message is never written to a parked claude's own socket, where it would be marked delivered and lost.
- **The link is read each time** Kanna looks for the door, so a conversation brought back (no `parkedJobId`) or parked again takes its messages at its new door, and what a working Claude held at the old one goes again, as for any door that changes.
- **Checked with a real Claude** (2.1.325, the harness's mock model): after `←`, a message on the job's socket reaches the model, and the same message on the terminal's socket never does.

### What else reads the pane's Claude

Everything else Kanna knows about a Claude came from the pane's process, which for a parked one is the agent view, not the conversation. Each now follows the link to the job, through the same lookup as messages (`messages::parked_job`: the pane's entry's `parkedJobId` to the live entry with that `jobId`):

| What | Reads | Parked |
|---|---|---|
| Messages | the pane pid's registry entry | the job's `messagingSocketPath` |
| [Agent status](agent-status.md#a-parked-claude) | the pane's OSC 7501 reports | the job entry's `status`: `busy` is working, `idle` idle, `waiting` needs you (with `waitingFor`, such as `permission prompt`). The terminal's claude sends `state=clear` as it parks and nothing after, which is why Kanna Staging showed the parked planner with `no report yet` |
| The session kept for resume ([which agents resume](tasks.md#a-parked-claude), [planner resume](planner-resume.md#2-each-agent)) | the `--session-id` Kanna gave it, or the one it says as it quits | the job's `sessionId`, which replaces the old one as soon as Kanna sees the move: `claude --resume OLD` reopens the conversation from before it |
| A [Shelf runner](shelf-runners.md#a-parked-claude)'s turn end | the pane's status | the job's status, so a turn ends when the job goes from `busy` to `idle` or `waiting` |
| [Background work](shelf-runners.md#background-work) | the pane pid's descendants | the job's too: it runs under Claude's daemon, not the terminal's claude |
| Stop and quit (`end_agent`) | types `/exit` into the pane | `claude stop JOB` first, then `/exit` as for any claude |

- **Stop ends the job:** `/exit` alone quits the terminal's claude and leaves the job working on, outside Kanna. So `Tasks::end_agent` first runs `claude stop JOB`, Claude's own command for a background session (`Its conversation is kept; resume it later`), as the pane's claude was run (its executable, or the interpreter and script it was started as) and with its environment, so it reaches the same Claude daemon and `CLAUDE_CONFIG_DIR`; when macOS doesn't say which file or environment that is, as [a terminal finds it](task-transfer.md#4-the-handoff). It waits up to 5s for the job's entry to go, then quits the pane's claude. The next start resumes the job's session in the foreground, the whole conversation in it. Claude has no command that brings a job back into its terminal, so stopping it is the only way back.
- **A parked claude whose job has gone** (stopped from Claude's agent view with ctrl+x, or by `claude stop`) sits in its agent view: its status is idle.
- **Checked with a real Claude** (2.1.325, the harness's mock model): after `←`, the job's entry goes `idle`, `busy` through a turn, `waiting` with `waitingFor: permission prompt` at a tool approval, and back to `idle`; the terminal's claude sends only `state=clear`. `claude stop JOB` ends the job in about 0.5s and removes its entry, leaving the pane's `parkedJobId` naming it. `/exit` in the parked pane then prints `claude … --resume NEW`, the job's session, and `claude --resume NEW` opens every turn, those after the move included.
- **Tested** by `messages.rs` (the job's session, status and `waitingFor`; its status read again; a stopped job), `status.rs` (`follow`: the job's status and turn's end, its session once per move, idle once the job is gone), `tasks.rs` (a move replaces the kept session once and the pane's resume command; stop runs the job's stop before the quit keys, once, with nothing typed meanwhile and no turn ended again), `kanna-detect` (`agent_command`), the CLI's `status explain`, and e2e `parked_claude`: the mock agent as claude parks as a Shelf task with a busy job, shows working and keeps its runner, keeps the job's session; a message to the job starts background work that holds the runner after the job goes idle; then the runner stops the job and the claude and keeps the job's session, which the next start resumes; parked again with the job waiting, it shows needs you, the session is the new job's, and `kanna task stop` ends that job too. And e2e `real_agent_parked` with the real claude against the mock model: `←` on its empty prompt parks it, Kanna names the job and its new session, shows it idle and keeps that session; `kanna task stop` leaves no job, and the next start comes back to the conversation resuming the job's session.

## 7. Another project

The user, in one project, asks its agent to pass something to another project: "tell tabo to deploy". Before this, the agent had only Claude's `SendMessage`, to the session name `ListAgents` showed (`tabo-e8`), and it misreported what happened: the tool said the message was in that session's inbox, not yet read, and the agent told the user the planner was idle so hadn't read it. Kanna now disallows `SendMessage` ([above](#claudes-session-names)), and `kanna task send` took only this repo's `planner`, so there was no channel at all.

```mermaid
flowchart TD
    S["kanna task send planner:tabo TEXT"] --> N{"a project of yours<br/>called tabo?"}
    N -->|"no, or two"| X["refused: names the known ones,<br/>or asks for the identity"]
    N -->|yes| O{"its planner open<br/>on this machine?"}
    O -->|yes| H["queued here"]
    O -->|no| M{"its planner machine<br/>is another of yours?"}
    M -->|yes| R{"reachable?"}
    R -->|yes| T["sent there, queued there;<br/>a copy kept here"]
    R -->|no| U["refused: not sent"]
    M -->|"no: this one"| W["queued here: it waits<br/>until a planner opens"]
```

- **The address:** `planner:PROJECT`, PROJECT being the project's folder name as `kanna task list --all` and the [project record](mobile-machines.md#1-the-project-record) name it (`tabo`), any case, or its identity (`github.com/tampopogk/tabo`, with or without `url:`; `commit:SHA` for one with no remote). Two projects with one folder name are refused, naming their identities. `planner:` and this project's own name is `planner`.
- **Another project's task needs no new address:** task IDs are Kanna's, not a repo's, so `kanna task send task-71af` already reaches a task of any project, on any of your machines. The header names the sender's project when it's another, on a task's message as on a planner's.
- **Which planner:** the one open on this machine for that project, if there is one; else the project record's planner machine ([which machine](mobile-machines.md#2-which-machine-a-repos-planner-is-on)), when that's another of yours; else this machine, if it has a clone. A message on another machine goes as a task's does ([§2](#2-delivery)): this daemon says who sends, from which project and in what class, and sends it to that machine's daemon itself with `to` as the project's identity, which that daemon finds among its own clones.
- **Chosen: it waits for a planner, and doesn't wake one.** With no planner open, the message waits in `kanna.db` and goes when one opens, as a message to this repo's planner always has. The reply says so in words the sender can pass on. Waking would mean opening a Desk window, on a machine the user may be using, at another project's agent's say: a change to the user's screen that the user didn't ask for, in a project they aren't looking at.
- **Chosen: refused when the planner machine is unreachable,** as a message to a task there is: `tabo's planner runs on studio, which is unreachable: …`. Keeping it here to forward later would need an outbox that retries across machines and says where a message is between them; the refusal is plain, and the sender tells the user. **Cost:** the user sends it again once the machine is back.
- **Rejected: refusing when no planner is open.** The user asked for the message to be passed on; it reaches the planner the next time the user opens that project, and the reply says that's what happens.
- **Who may send: any agent, as for every message; the skills say only when the user asks, or to answer.** Kanna can't tell whether the user asked, so a rule in the daemon would only stop the answer: the planner of `tabo` replying to a task of `tampopo-stays` is an agent sending across projects without being asked. Nor would one guard anything: whatever can reach `kanna.sock` can already type into any agent's prompt ([§2](#2-delivery)), and an agent reaching another project's planner gets nothing it couldn't through `kanna send`. What the rule protects is the user's attention, which the skills look after: a planner reads a message from another project as a request the user made there, and tells the user in its chat.
- **Recorded on both sides.** On one machine the message is one row, listed by the sending task's `kanna task messages` (`to planner:tabo`) and by the other project's (`from task-5e2c in tampopo-stays`). Sent to another machine, the row is there, and the sending machine keeps a copy (`messages.remote`: the machine, the message's ID there, who it went to, its state there) that it never delivers; `kanna task messages` lists it `waiting on studio`, then `delivered on studio`, asking that machine for any copy not yet delivered or held. A message from a task to a task on another machine keeps a copy the same way.

### The reply

`kanna task send` waits up to 6s (`SETTLE`, asking every 250ms) for the daemon to hand the message over, then says what happened in one line, the state first, in words the sender can pass to the user as they are:

| Reply | When |
|---|---|
| `delivered: tabo's planner has read it` | The agent took it: Claude at its prompt starts a turn on it; Codex took it from its queue |
| `delivered, not read yet: tabo's planner is mid-turn and reads it at its next step` | Claude holds it for its next model request; delivered at its turn's end ([§2](#2-delivery)) |
| `queued: task-5e2c "Spec" has it in Codex's queue and reads it once its turn is over` | It's in Codex's queue |
| `waiting: tabo's planner is asking the user something; it reads it once that's answered` | Needs you ([§2](#2-delivery)) |
| `waiting: no planner is open for tabo on studio; it reads it when one opens` | No planner ([above](#7-another-project)) |
| `waiting: task-5e2c "Spec" is stopped on the Shelf; it starts for it and reads it when a Shelf runner is free` | [Stopped](#3-stopped-tasks); on the Desk, `when the user starts it` |
| `waiting: Kanna stopped task-5e2c "Spec" while it was asking the user something; it reads it once the user starts it and answers` | Stopped while it asked: no runner starts it for a message ([an agent that asks](shelf-runners.md#an-agent-that-asks)) |
| `waiting: task-5e2c "Spec" hasn't started; it gets it with its first message` | Not started ([§3](#3-stopped-tasks)) |
| `held: Claude holds it for your approval in its terminal: …` | Held, with why: Claude's approval, or no door (`agy can't take messages…`) |
| `waiting: … hasn't taken it yet; \`kanna task messages\` says when it has` | Still being handed over after 6s |

- **Why it waits:** the old reply was what the daemon knew as it queued the message (`queued for task-5e2c: it's at its prompt, so it gets it in a few seconds`), which an agent could misread as not read. Waiting a moment turns it into what happened. A mid-turn Claude can't say it's read until its turn ends, so that reply says when it will.
- **On another machine,** the same, with `on MACHINE` after who.
- **Built:** `tasks` action `message` (`Tasks::message_state`, `tasks/addressing.rs`): `read` once delivered, `held` with why, `next-step` while a working Claude holds it (`Tasks::unread`), `queued` while Codex's queue holds it, else from the recipient: `no-planner`, `stopped` (with `desk`, `shelf` or `asking`), `needs-you`, a warning's `held`, or `handing`, the only one the CLI asks again about. The CLI's `settle` in `commands/task.rs` asks and `sent` words it.

### How it's built

- **`tasks` action `planner-of`** (`Tasks::where_planner`): the project by name or identity among this machine's projects (recent projects, open tasks' repos, open planners' folders, each with its identity, `projects::identity`) and the replicated project records; then `repo` and `open` when it's here, or `machine` and `host` when it's another. Unknown: `not_found`, naming the projects it knows.
- **`tasks` action `send` with `to: planner:PROJECT`:** the project among this machine's clones, the one with a planner open first; none: refused, `no clone of PROJECT on MACHINE`.
- **The sender's project** (`messages.origin`): its folder's name, kept with the message when its identity isn't the recipient's. For a sender on another machine, that machine's daemon says it (`origin`, `originIdentity` on the `replica` action `send`, [§2](#2-delivery)); `tasks send` takes none from a caller. `Tasks::sender_label` puts it in the header.
- **The copy** (`tasks` action `sent`, `Db::put_sent_copy`, `Db::settle_copy`): a row with `remote` set, left out of what the daemon delivers (`waiting_messages`).
- **The CLI** (`route::planner_of`): asks `planner-of`, puts the project's identity in `to`, and leaves the sending to this daemon, as for a task ([§2](#2-delivery)). It uses the machine only to ask there what became of the message and to say where it went, naming the planner `tabo's planner` in what it says.

## 8. Glossary

| Term | Meaning |
|---|---|
| **Message** | Text one of the user, the planner or a task leaves for another, or a doc's comment, kept until it's delivered |
| **`planner:PROJECT`** | Another project's planning agent, by the project's folder name or identity ([§7](#7-another-project)) |
| **Origin** | The sending project, when it isn't the recipient's: named in the header and in `kanna task messages` |
| **Delivered** | Taken by the agent: read by Claude, or out of Codex's queue and into a turn |
| **Held** | Not delivered, with the reason: Claude holds it for your approval (its sender's class isn't its own, or isn't known and it bypasses prompts), or it waits because the agent is opencode or agy, or has no socket |
| **Turn's end** | The agent back at its prompt, as its OSC 7501 report says |
| **Messaging socket** | Claude Code's Unix socket for messages from other local sessions, `/tmp/cc-socks/PID.sock`, named in `~/.claude/sessions/PID.json` |
| **Parked** | A Claude whose conversation Claude Code moved into a background job: its registry entry names the job (`parkedJobId`), and the job's own entry has the socket that takes messages |
