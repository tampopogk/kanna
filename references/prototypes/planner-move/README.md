# Planner move: does a session travel?

What an agent's session is on disk, and whether it carries on after being copied to another machine. The findings are in [the spec §2](../../../docs/specs/planner-move.md#2-what-a-session-is). It runs the real Claude Code and Codex against the [agent harness](../../../tools/agent-harness/README.md)'s mock model, each "machine" a home folder of its own with another user name, so another path to the repo.

```sh
references/prototypes/planner-move/run.sh
CLAUDE_B=~/.local/share/claude/versions/2.1.353 references/prototypes/planner-move/run.sh
```

`CLAUDE_A`, `CLAUDE_B`, `CODEX_A` and `CODEX_B` choose the versions on each side. It takes under a minute, and needs to listen on 127.0.0.1 (outside the Claude Code sandbox, or with local binding allowed). Run it again when either agent changes how it keeps sessions.
