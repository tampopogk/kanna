# Planner Move

**Status:** built (2026-12-26); claude's planner tried both ways between the MacBook Pro and the Studio, codex's not yet · **Part of:** [planning terminal](planning-agent.md), [your machines](machines.md) · **Builds on:** [planner resume](planner-resume.md), [task transfer](task-transfer.md), [agent messaging](agent-messaging.md), [project import](project-folder.md) · **Model:** [planner-move](../../references/prototypes/planner-move/README.md)

You tell the planner "move to studio". It runs `kanna planner move studio` and ends its turn. The same conversation, with its whole history, carries on in that project's planner on the Studio, and the planner here is gone.

A task's move writes a handoff for a new agent ([task transfer §4](task-transfer.md#4-the-handoff)). A planner's move takes the session itself: what you decided together over days is the planner's work, and a handoff loses it.

**Done when** a claude and a codex planner move to another machine and back, each next message carrying the whole conversation; every failure in §4 leaves one planner; and a message sent during the move is read once, on the machine the planner is on.

## Contents

1. [The flow](#1-the-flow)
2. [What a session is](#2-what-a-session-is)
3. [What travels](#3-what-travels)
4. [One planner, whatever fails](#4-one-planner-whatever-fails)
5. [Arriving](#5-arriving)
6. [A planner already there](#6-a-planner-already-there)
7. [Messages, schedules, news and the phone](#7-messages-schedules-news-and-the-phone)
8. [What you see](#8-what-you-see)
9. [Decided](#9-decided)
10. [Interfaces and tests](#10-interfaces-and-tests)
11. [Limits](#11-limits)

## 1. The flow

```mermaid
sequenceDiagram
    participant P as planner (mbp)
    participant S as mbp's daemon
    participant R as studio's daemon
    participant Q as planner (studio)
    P->>S: kanna planner move studio
    S->>R: can you take it?
    R-->>S: yes, and the commits I have
    S-->>P: moving when your turn ends
    P->>P: says so, ends its turn
    S->>P: quit
    S->>R: the session, checksummed
    R->>R: check it, hold it
    R-->>S: held
    S->>S: record: given to studio
    S->>R: go
    R->>Q: start in the session
    Q-->>R: at its prompt
    R-->>S: running
    S->>S: put its copy aside
    R->>Q: you're on studio now
```

**The command answers at once,** because the planner can't quit in the middle of the turn that runs it. Before it answers, it asks the other machine, and refuses with nothing changed when:

| Refused | Because |
|---|---|
| `not_planner` | only the project's planner moves itself, or is [brought back](#9-decided) |
| `unreachable`, `not_found` | the machine is away, or isn't yours |
| `other_version` | the two run different Kannas. It names both, and which to update. Builds are compared by version and commit, stricter than the [protocol check](machine-versions.md#2-protocols) |
| `in_the_way` | it has no clone of the project, and another folder is at the project's place (§5) |
| `agent` | the planner's agent isn't Claude or Codex, or a terminal there doesn't find it (below) |
| `busy` | the planner there is working or asking you something (§6) |
| `moving` | a move is under way already |

**Whether the agent is there** is what the planning terminal there would find: Kanna runs the planner script's own lookup (`planner.sh --has claude`, `agent_programs::Lookup` in the daemon, which every agent the daemon runs itself goes through: [task transfer §4](task-transfer.md#4-the-handoff)) in the shell, environment and pty a Kanna terminal starts with, so a folder that only `~/.zshrc` puts on PATH counts. The daemon's own PATH doesn't: a served daemon's is bare. A lookup that takes over 10 seconds, or can't run, doesn't refuse the move. An agent that is found but doesn't start, because it isn't signed in for one, leaves the planner here (§4).

**The turn's end:** Kanna waits up to 10 minutes for it. A turn that runs longer calls the move off and is not cut short. Anything you type before the planner quits is a turn it finishes first.

## 2. What a session is

Found by running the real agents against a mock model, each "machine" a home folder with another user name and another path to the repo ([model](../../references/prototypes/planner-move/README.md), 2026-12-26).

| | Claude Code | Codex |
|---|---|---|
| The conversation | `~/.claude/projects/FOLDER/ID.jsonl`, FOLDER being the repo's path with each character but letters and digits made `-` | `~/.codex/sessions/YYYY/MM/DD/rollout-TIME-ID.jsonl` |
| Beside it | `FOLDER/ID/`: large tool outputs, subagents | nothing it needs |
| Enough to resume | the `.jsonl` alone | the rollout alone: it needs no entry in Codex's databases |
| Another user name or path | works with the file unchanged, in the folder named for the new path | the TUI stops at a *Working directory* question, then a trust one, unless `cwd` in the rollout is rewritten; then it asks nothing |
| Older agent on the other side | 2.1.358 → 2.1.353 → 2.1.358 | 0.167.0 → 0.166.0 |
| There and back | the turns from both machines are there | the same |
| Through Kanna's start | `claude --resume ID` | [its app-server helper](codex-app-server.md), with the rewritten rollout |

- **A cut-off transcript resumes without an error,** missing its end. So the receiver starts nothing until the checksums match.
- **A forked session stands alone,** and compacting keeps the session's file. The session of a [parked Claude](agent-messaging.md#6-a-parked-claude) is the job's, which Kanna already keeps. Moving one isn't tested.
- **Size:** this project's planner is 29 MB, 8 MB compressed.
- **Not checked yet:** codex between two real machines, and machines signed in to different Claude accounts (transcripts record the account).

## 3. What travels

One file over the machines' own link, the `transfer` stream that tasks use: encrypted end to end, and taken only from a paired machine's daemon.

| Part | On arrival |
|---|---|
| The session's files (§2), each with its SHA-256 | Claude's go in the folder named for the repo's path there. Codex's go at the same place under its home, with `cwd` rewritten after the check, as [project import](project-folder.md) does |
| main's commits that the other clone lacks, as a git bundle: all of them when it has no clone | main is fast-forwarded, if it can be, or the project is cloned (§5) |
| The planner's schedules | §7 |
| What was left behind (§5) | in the arrival message |

Messages waiting for the planner aren't in it: they stay in this machine's queue and are passed on once the planner runs there (§7), so a move that fails has nothing to give back.

The package is readable only by you (`0600`) and deleted on both machines once the move ends.

## 4. One planner, whatever fails

```mermaid
stateDiagram-v2
    direction LR
    state "working here" as W
    state "sending" as S
    state "given" as G
    state "gone from here" as D
    [*] --> W
    W --> S: turn over, agent quit
    S --> W: refused, lost or a bad checksum
    S --> G: held there, and recorded here
    G --> D: running there
    G --> W: it didn't start there
```

- **The receiver never starts a planner it holds until it's told `go`.** Until this machine records *given*, it can call the move off alone, and the planner here resumes and is told why.
- **Once given, this machine never resumes it alone.** It asks the receiver every 3 seconds, across restarts of either daemon, until it hears `running` or `didn't start`. The receiver says `didn't start` only after ending the agent and discarding its copy.
- **`running` means at its prompt:** the agent has reported its status and has the session. Without that in 60 seconds, it didn't start.
- **The one gap:** if the link drops between *given* and the answer, the planner runs in one place at most, and this machine can't tell whether it's there. The planning terminal says `Waiting for studio to answer`. Any protocol has this gap; here it's one short message wide, not the length of the transfer.
- **The copy here is put aside** in Kanna's folder, out of the agent's own, so nothing resumes it by accident. The last one per project is kept, for a machine that dies.

## 5. Arriving

**The project needn't be there, or be open.** You only name the machine.

| On the other machine | Then |
|---|---|
| no clone of the project | Kanna makes one from the bundle at the project's place, `~/.kanna-v4/repos/OWNER/NAME`, with main checked out and the same origin URL. It needs no GitHub login there. The planner is told that only main came, not the other branches |
| a clone, but no Desk open on it | the planner runs with no window until you open one (§8). No window opens by itself |
| the agent doesn't trust the folder yet | it's trusted there if it was here, as [project import](project-folder.md) does, so the agent doesn't stop at that question with nobody watching |

A clone made for a move that's then called off is removed, unless something in it has changed.

**main,** in a clone that was there already: fast-forwarded when the main checkout there is on main, clean and behind. Otherwise it's left alone, and the planner is told why.

**What doesn't move** is told to the planner in its first message there, from `kanna`:

```text
[message from kanna] You're on studio now, moved from mbp. This is the same conversation.
- Paths: /Users/jeremyhale/… there is /Users/jh/… here.
- main: 9ba2b162 here, fast-forwarded from 0e0445d1.
- Left running on mbp, and stopped, so don't wait for it: `npm run dev`.
- Left on mbp: uncommitted changes in docs/notes.md.
- Left on mbp: your scratch files in .kanna/tmp.
- mbp's tasks still run there. `kanna task list` shows them.
Tell the user you're here, and carry on.
```

- **Background shells** stop with the agent. Kanna lists what the planner had running when it quit.
- **Anything it was waiting on** that comes through Kanna (a task, a message, a schedule) reaches it here (§7). A wait of the agent's own (a background command, a timer) is lost, and the list says so.
- **Files** in the scratch folder and uncommitted changes in the main checkout stay. The command also names them in its reply, so the planner can commit or tell you before its turn ends.
- **The agent's memory and settings** are each machine's own.

## 6. A planner already there

**It's kept aside, never dropped.** If it's idle it quits, and its conversation is kept under the project with its last use. If it's working or asking you something, the move is refused (`busy`).

- `kanna planner list` shows where the project's planner is and the conversations kept aside on this machine.
- `kanna planner resume N` makes one of them this machine's planner again, putting the current one aside.
- When the moved planner leaves again, the one kept aside stays aside. The terminal it leaves offers it (§8).

## 7. Messages, schedules, news and the phone

The project's record already says which machine its planner is on ([which machine](mobile-machines.md#2-which-machine-a-repos-planner-is-on)). A move writes it.

```mermaid
flowchart LR
    M["a message for the planner:<br/>a task, a schedule, the Desk,<br/>the merge queue, the phone"] --> K["kept in this machine's kanna.db"]
    K --> Q["where is the planner?"]
    Q -->|"here"| P["delivered"]
    Q -->|"moving"| W["waits"]
    Q -->|"moved"| F["sent to that machine,<br/>again until it has it"]
    W --> Q
```

- **Kept first, then sent.** Each message carries an ID, and the other machine takes an ID once, so a resend isn't read twice. An unreachable machine means a wait, not a refusal. Today `kanna task send planner` never leaves its machine, so this is new.
- **Schedules** for the planner move with it, since a sleeping laptop would miss them. A name that's taken there gets the old machine's name added (`evening-mbp`), except the built-in `quiz`, which stays single. Schedules for a task stay with the task.
- **Desk news** comes from the daemon of the machine the planner is on, from its own records. What the planner was told already moves with it, so it hears nothing twice and misses nothing ([Desk news](desk-news.md#3-batching-and-delivery)).
- **The phone** follows the project's record to the new machine, as when [it moves the planner](mobile-machines.md#4-moving-the-planner), and the chat says it's the same conversation. A question it had open loses its buttons; typing the answer works.

## 8. What you see

**On the machine it went to:** if a Desk is open on the project, its planning terminal becomes the moved planner, with its history on screen. If not, the planner runs [with no window](mobile-chat.md#4-a-planner-with-no-window), and the Desk you open on the project shows it.

**On the machine it left,** the planning terminal says where it went, and so does any Desk opened on the project later:

```text
kanna's planner moved to studio at 15:04.
Open kanna on studio to carry on with it.

  1  Bring it back here
  2  Start a new planner here
  3  Resume claude (kept aside 24 Dec)
```

## 9. Decided

With the user, 2026-12-26:

- **A move works when the project isn't checked out or open there** (§5). Rejected: refusing until you clone it and open it once.
- **main travels with the session,** as a git bundle over the link. It works without a remote, and without GitHub credentials on the other side. The cost: a move doesn't update origin. Rejected: the planner pushes and the other side pulls.
- **Relayed links are allowed.** A relay sees only ciphertext, as for a task. Rejected: refusing unless the path is direct, which would stop most moves away from home.
- **Bring it back from here.** The terminal the planner left offers *Bring it back here* (§8), which asks the other machine to run the same move once its planner's turn is over.
- **The phone's *Run the planner here*** does this move too, in a task of its own after this one. Until then it starts a separate planner.

## 10. Interfaces and tests

| Interface | Does |
|---|---|
| `kanna planner move MACHINE` | from the planner's terminal: replies `{to, whenTurnEnds, left}` or an error of §1 |
| `kanna planner move --back` | from any terminal in the project on the machine it left: *Bring it back here* |
| `kanna planner list`, `kanna planner resume N` | §6 |
| `replica {action: "planner-ask" \| "planner-go" \| "planner-drop" \| "planner-back" \| "planner-message"}` | between daemons, on a `sync` stream. `planner-go` can be repeated and answers how far the start is, so it's also the question of §4; `planner-drop` calls off a move that isn't given |
| a `transfer` stream with `args.planner` | the package; the reply is `held` or why not |
| `planner_moves` | a table of its own, a row on each side, with the states of §4 |
| `planner {action: "page" \| "new"}` | what the terminal of a planner that left shows, and its *Start a new planner here* |
| `planners.doc` | gains `aside` (the conversations kept) and `gone` (`to`, `at`) |

It raises the [protocol](machine-versions.md#2-protocols). The `kanna-planning` skill tells the planner to run the command only when the user says to move, to say what stays behind, and to end its turn.

**Tests:**

- **Unit:** the package and its checksums (a damaged one is refused), Codex's `cwd`, the clone and its origin, schedule names, the arrival message.
- **`crates/kanna/tests/machines_planner.rs`,** two private daemons and the mock agent: there and back with no clone there, a message and a schedule following, each once; a planner already there; the terminal it left; another version; an agent only `~/.zshrc` puts on PATH, and one no terminal finds; an agent that doesn't start; the receiver stopped while it holds the planner and after `go`, and the sender stopped once it's given. After each, one planner runs, or none while the answer is awaited.
- **e2e `planner_moves`,** real claude and codex against the mock model, two instances with different home folders: there and back, the next message carrying both machines' turns and no second first message.
- **By hand, before it ships:** the MacBook Pro and the Studio, both ways, with real accounts. Claude done 2026-12-26 with dev builds, the Studio's daemon run from launchd with its bare PATH; codex still to do.

## 11. Limits

- Claude and Codex only. opencode keeps sessions in one database, and antigravity's can't be found.
- A clone made by a move has main only: other branches, submodules, Git LFS files and ignored files (`.env`, `node_modules`) don't come.
- Tasks don't move with the planner; `kanna task move` moves a Shelf task.
- Claude's own rewind (its saved file versions) doesn't reach back past a move.
