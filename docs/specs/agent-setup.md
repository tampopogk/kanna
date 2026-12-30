# Agent Setup

**Status:** built; agents are told in their first message, not a hook (2026-10-14); the app offers setup and updates, no terminal asks (2026-12-17) · **Mockup:** [`references/mockups/skills-offer.html`](../../references/mockups/skills-offer.html) · **Tests:** `crates/kanna-daemon/src/agents.rs` and `tasks.rs` (unit), `KannaUpdatesTests` (`SkillsStateTests`), `scripts/e2e-kanna.sh` `desk_shelf`, `planner_starts_past_skills`, `agents_ask_survives_restart`, `real_agent_tasks`, `real_agent_planners` · **Part of:** [tasks](tasks.md) · **Builds on:** [toasts](toasts.md)

Kanna's skills teach an agent how to work in Kanna: name its branch, add tasks to the Shelf, plan, answer review comments. They live in this repo (`.agents/kanna-skills`), so today only agents working on Kanna itself have them. **Agent setup** puts them where Claude and Codex find them in any repo, once you agree.

**Done when** the agents Kanna starts in another repo use their skills, with Claude and with Codex: the planner kanna-planning, a task's agent kanna-tasks (names its branch, adds follow-up work to the Shelf), the quiz's kanna-quiz.

## Contents

1. [What it does](#1-what-it-does)
2. [How an agent knows it's in Kanna](#2-how-an-agent-knows-its-in-kanna)
3. [Asking](#3-asking)
4. [Updates and your files](#4-updates-and-your-files)
5. [CLI](#5-cli)
6. [How it's built](#6-how-its-built)

## 1. What it does

```mermaid
flowchart LR
    APP["Kanna.app/Contents/Resources/kanna-skills"] -->|"you agree; again for each new Kanna"| D["daemon"]
    D -->|"copy"| A["~/.agents/skills/kanna-*<br/>(Codex)"]
    D -->|"link"| C["~/.claude/skills/kanna-*<br/>(Claude)"]
    D -->|"add Kanna's socket, deny its keys"| S["~/.claude/settings.json<br/>sandbox.network.allowUnixSockets<br/>sandbox.filesystem.denyRead, permissions.deny"]
    D -->|"copy of each file as installed"| R["~/.kanna-v4/agents/"]
```

- **The skills:** `kanna-tasks`, `kanna-planning`, `kanna-new-project`, `kanna-markup`, `kanna-explain`, `kanna-quiz`, copied to `~/.agents/skills/` and linked from `~/.claude/skills/` (`../../.agents/skills/NAME`), the layout `install.sh --global` uses.
- **The socket entry** lets an agent in Claude's sandbox run `kanna`. That lets it control Kanna's terminals, which run outside the sandbox, as the kmux socket entry in a repo's own settings did; the prompt says so. The rest of `settings.json` stays as it was, keys in their order and its permissions kept. A `settings.json` Kanna had to make is deleted again by remove.
- **The key deny entries** cover the daemons' signing keys ([machine identity](machine-identity.md#4-risks)) and the agent accounts' secrets ([agent sign-in](agent-sign-in.md#3-rules)): `//SUPPORT/kanna*/device.key` and `//SUPPORT/kanna*/agent-secrets` in `sandbox.filesystem.denyRead`, and `Read(//SUPPORT/kanna*/device.key)` and `Read(//SUPPORT/kanna*/agent-secrets/**)` in `permissions.deny`, where SUPPORT is the application support folder ([instances](instances.md#1-the-folders)); a daemon whose state folder is elsewhere (`KANNA_STATE_DIR`) adds its own too. Like the socket, each entry is recorded, kept on each launch and taken out by remove, leaving yours. They don't keep an agent from reading those files: the `Read(...)` rules stop only Claude's file tools, and Kanna starts Claude with `--dangerously-skip-permissions`, so its shell can `cat` them whenever Claude's sandbox is off (the default) or the agent runs a command outside it, which it can do without asking unless `sandbox.allowUnsandboxedCommands` is false. Other agents get no deny entries.
- **No hooks.** Kanna tells the agents it starts that they're in Kanna in their first message ([2](#2-how-an-agent-knows-its-in-kanna)). Setup and update remove the `SessionStart` hooks earlier Kannas added to `~/.claude/settings.json` and `~/.codex/hooks.json` (their command ends `# kanna agents setup`), leaving yours.
- **Nothing else.**

## 2. How an agent knows it's in Kanna

An agent picks a skill by its description, from what's in its context, so it has to be told it's in Kanna. **Kanna starts every agent it uses** (the planner, every task's, and the quiz's, which the planner asks for with `kanna quiz open`), so each is told in its first message:

| Agent | Its first message |
|---|---|
| The [planning agent](planning-agent.md) | You are the Kanna planning agent. |
| A task's agent | You're a task's agent in Kanna (term-9), in your task's worktree. Your task: *the task's first message* |
| The [quiz](quiz.md)'s agent | You are the Kanna quiz agent, on main: quiz me on what landed on main. |

- **A task's agent gets its task as before,** with that line ahead of it; resuming sends nothing, since the conversation already has it.
- **Every agent Kanna starts has Kanna's environment** (`KANNA_TERMINAL`, `KANNA_SOCKET`), so `kanna` works from it; Codex runs attached to an app-server started from the same terminal ([Codex's app-server](codex-app-server.md)), so its commands get it too.
- **The environment says where, not who.** `KANNA_SOCKET` is which Kanna, `KANNA_TERMINAL` which pane a command runs in (for "the task I'm in", "open beside me"), as `TMUX_PANE` is tmux's. Neither tells an agent its role, and there's no `KANNA_PLANNER` or `KANNA_QUIZ`. A command can't find its pane another way: a sandboxed agent's commands have no terminal and can't list processes.
- **An agent you start yourself** in a Kanna terminal is told nothing and uses no Kanna skill unless you ask.
- **The skills key on what they're told,** not on environment variables an agent can't see: kanna-planning on being the Kanna planning agent, kanna-tasks on being a task's agent, kanna-quiz on being the quiz agent.

## 3. Asking

**Kanna.app asks, in a toast that holds nothing up.** No terminal asks: a planning terminal starts its agent at once, whether or not anyone is there to answer.

![The toast: Install Kanna's skills?, with What it installs, Don't Install and Install](skills-offer-setup.png)

The app's own drawing (`debug.toasts png`, saved by `desk_shelf` and `planner_starts_past_skills`).

Mockup scenes, opened as `#picture-SCENE` ([`skills-offer.html`](../../references/mockups/skills-offer.html)).

- **On first launch** the app shows the toast above when it attaches to its daemon ([`#picture-setup`](../../references/mockups/skills-offer.html#picture-setup)). It says why, and that sandboxed Claude agents will be able to control Kanna's terminals. It stays until you answer, like the updater's ([auto update](auto-update.md#2-what-you-see)).
- **What it installs** opens a sheet that lists each place Kanna writes to, with Install, Not Now and Don't Install ([`#picture-details`](../../references/mockups/skills-offer.html#picture-details)). The toast is two lines wide, too little for the list.
- **Once.** Install and Don't Install are both remembered, and the toast never comes back. Nothing is written until you press Install.
- **After Don't Install** the Kanna menu keeps Install Kanna's Skills…, which opens the same sheet ([`#picture-declined&menu`](../../references/mockups/skills-offer.html#picture-declined&menu)).
- **Without them Kanna still runs,** but its agents don't plan, explain code or answer comments; `kanna agents` says so. A planner that started before you pressed Install may not have them: agents started afterwards do.
- **`kanna agents setup` and `kanna agents remove`** change your mind later; `kanna agents` says where things stand. `kanna agents setup --ask` asks the same question in a terminal, with the full list of what it installs:

  ```
  Kanna needs its skills installed to work properly: they're how Claude and
  Codex, in any repo, know to name their task, plan with you and answer your
  review comments.

    ~/.agents/skills/kanna-*      the skills (Codex)
    ~/.claude/skills/kanna-*      links to them (Claude)
    ~/.claude/settings.json       Kanna's socket in Claude's sandbox, which lets
                                  sandboxed agents control Kanna's terminals

  Kanna keeps them up to date and never changes a file you've edited.
  Undo it any time with kanna agents remove.

  Install Kanna's skills? [Y/n]
  ```

### Why not in the planning terminal

Until December 2026 the planning terminal ran `kanna agents setup --ask; kanna agents update --ask` before it started its agent. A planner nobody was looking at then sat at the question: for a day, on 16 December, after an update restored its terminal. No agent ran there, so every message for that planner waited (schedules, tasks' messages) and the only sign was the toast "Messages wait for …: its terminal runs no agent Kanna can reach".

| Option | Unattended planner | Cost |
|---|---|---|
| **The app offers it (chosen)** | starts at once | the question lives in the app: a state machine, a toast and a menu item, and a notice from the daemon. A machine you only reach remotely shows it on its own screen |
| A timeout in the terminal, to "not now" | starts after the timeout | the question scrolls away under the agent, and comes back at every launch for as long as nobody is there |
| Ask only when the terminal is in front | starts, unless you walked away with it in front | two ways to ask, and a guess at whether you're there |
| The planner's agent asks | starts | every planner spends a turn on it, and it only works with an agent that already has the skills |

## 4. Updates and your files

- **A new Kanna offers before it updates.** When its skills differ from the ones you have, the app shows a toast that names the skills that changed ([`#picture-update`](../../references/mockups/skills-offer.html#picture-update)):

  ![The toast: This Kanna has newer skills, naming the one that changed, with Skip this version, Later and Update](skills-offer-update.png)

- **Update** updates them. **Later** closes the toast, keeps Update Kanna's Skills in the Kanna menu, and the toast comes back at the next launch. **Skip this version** doesn't offer again until a newer Kanna brings newer skills. `kanna agents update` updates any time.
- **Answered elsewhere, the toast goes:** the daemon tells the app whenever the skills' state changes (`agents`, [§6](#6-how-its-built)), so `kanna agents update` in a terminal closes it.
- **Your changes are merged in.** Kanna keeps a copy of each file as it installed it (`~/.kanna-v4/agents/`). A file you've edited since is merged three ways: the copy Kanna installed, yours, and the new one. A clean merge is written.
- **A conflict stays yours.** The toast warns that your changes to a skill conflict before you press Update ([`#picture-conflict`](../../references/mockups/skills-offer.html#picture-conflict)), and Update leaves those files as they are. `kanna agents update` in a terminal offers your merge editor (git's `merge.tool`, else FileMerge's `opendiff`) on the three versions; what you save is your file (`--force` takes Kanna's). Skills that only conflict aren't offered again by themselves: an update can't settle them.

  ```
  $ kanna agents update --ask
  This Kanna has newer skills.

    kanna-tasks         updated
    kanna-markup        updated, merged with your changes
    kanna-planning      updated; your changes conflict, kept yours
    kanna-explain       new

  Update Kanna's skills? [Y]es, [n]ot now, [s]kip this version: y
  kanna-planning/SKILL.md: your changes conflict with Kanna's.
  Open it in your merge editor (opendiff)? [Y/n]
  ```

- **A file that was there before setup** is yours and never touched; a file identical to Kanna's is adopted.
- **Running agents** keep what they started with.
- **Remove** takes back only the files that still match what Kanna installed, and its socket entry.

## 5. CLI

| Command | Does |
|---|---|
| `kanna agents [status]` | Whether your agents are set up, and what setup installs |
| `kanna agents setup [--ask]` | Install the skills and the socket entry (`--ask`: say what and ask first; nothing to ask, nothing said) |
| `kanna agents update [--ask] [--force]` | Bring the skills up to this Kanna's, merging your changes (`--force`: Kanna's over yours) |
| `kanna agents remove` | Take back what Kanna put there |

## 6. How it's built

- **The daemon does it** (`agents` command, `crates/kanna-daemon/src/agents.rs`): it plans each update file by file against the copy it installed, merges with `git merge-file`, and writes. Each launch it only keeps this instance's socket entry in place (and takes out an earlier Kanna's hooks), once you've agreed; skills change only when you say yes.
- **The daemon says what's on offer:** `agents {action: "offer"}` answers the status with `offer`: `"setup"` when you've never answered, `"update"` when the skills differ, you haven't skipped them and not every difference is a conflict, else null. `ask` (what `--ask` calls) answers the same for one kind.
- **The app asks:** `Skills` (`Kanna/Updates/Skills.swift`) requests the offer when it attaches to its own daemon and whenever the daemon sends the notice `agents {}` ([app link](app-link.md#2-messages)), which follows every `agents` command that changes something. The toast and menu states live in `KannaUpdates` (`SkillsState`), with unit tests. The toast's ID is `skills`; its buttons call `agents setup`, `decline`, `update` and `skip`.
- **Only this machine's daemon:** the app doesn't offer for the machines it reaches remotely. Each offers on its own screen, and `kanna agents update` runs there in any of its terminals.
- **The planning terminal asks nothing about skills** (`planner.sh`). Its own questions (which folder, which agent, permission prompts) are first-run questions with someone there, and a planner the daemon starts by itself skips them ([mobile chat](mobile-chat.md)).
- **The merge editor runs in the terminal of `kanna agents update`:** `kanna` makes a scratch git repo with the three versions as a real merge conflict and runs `git mergetool` on it, so any tool git knows works; what you save is copied over your file.
- **The skills come from the app bundle,** copied there from `.agents/kanna-skills` by `scripts/build-kanna-app.sh`.
- **For tests only:** `KANNA_AGENTS_HOME` stands in for your home folder and `KANNA_AGENT_SKILLS` for the bundle's skills; unset, Kanna uses yours. The end-to-end tests (`app_starts_daemon`, `desk_shelf`) set both, so they never touch your home; the app passes `KANNA_AGENTS_HOME` on to the daemon it starts.
