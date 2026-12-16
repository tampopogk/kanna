# Agent dialogs

What a real agent does with a dialog open (an approval, or a question from the model): what it reports, what a key does to it, what a hang-up does, and what it does when resumed. [Shelf runners](../../../docs/specs/shelf-runners.md#an-agent-that-asks) stop an agent that asks by these results.

`probe.py` runs claude or codex in a pseudo-terminal against the [mock model](../../../tools/agent-harness/README.md), answering the OSC 7501 probe as Kanna's terminal does, and prints every report with its `kind` and decoded `msg`. It sends a first message that a rule in `scenario.json` answers with a tool call, leaves the agent at the dialog, then hangs it up or presses keys, resumes the session, and prints what the model was given for the call.

```sh
python3 references/measurements/agent-dialogs/probe.py --turn TOOL_TURN                     # an approval, hung up
python3 references/measurements/agent-dialogs/probe.py --turn ASK_TURN                      # a question, hung up
python3 references/measurements/agent-dialogs/probe.py --turn TOOL_TURN --how esc
python3 references/measurements/agent-dialogs/probe.py --turn TOOL_TURN --how 'ctrl+c ctrl+c'
python3 references/measurements/agent-dialogs/probe.py --agent codex
python3 references/measurements/agent-dialogs/probe.py --turn TOOL_TURN --note '[message from kanna] Kanna stopped you …'
python3 references/measurements/agent-dialogs/probe.py --turn VERBATIM_TABO --bypass --first # does it ask at all?
```

It listens on 127.0.0.1 and opens a pty, so run it outside Claude Code's sandbox. Each run's HOME, folder and the mock's log go under `$TMPDIR/agent-dialogs/`, outside any repo, so claude asks nothing about a `CLAUDE.md`.

## Results, December 2026

claude 2.1.341 and codex 0.167.0, in `--permission-mode default` and codex `on-request` unless it says bypass.

| Agent, dialog | Reports | `esc` | `ctrl+c ctrl+c` | Hung up, then resumed |
|---|---|---|---|---|
| claude, approval | `blocked` `kind=permission` `msg=approve Bash: touch kanna-probe.txt` | rejected: `The user doesn't want to proceed with this tool use. The tool use was rejected … STOP what you are doing` | rejected the same way, and it quits | not asked again; the next model request carries `[Tool call interrupted: the session ended before this call's result was recorded, so its outcome is unknown. Check whether it took effect before relying on it or running it again.]` |
| claude, question (AskUserQuestion) | `blocked` `kind=question` `msg=answer: Which font should Japanese text use? (Hiragino · PingFang)` | dismissed | dismissed | not asked again; the same interrupted result |
| claude, resumed with a note as its first message | | | | the note follows the interrupted result; told to ask again, it makes the call again and reports `blocked` with the same `msg` |
| codex, approval | `blocked` `kind=permission`, no `msg` | declined | declined | `codex resume ID` shows the same approval again and reports `blocked` |
| claude, folder trust | `blocked` `kind=permission` `msg=trust this folder` | | | (2.1.316 sent nothing here) |

Hanging up writes nothing to either agent's transcript about the call: claude's keeps the `tool_use` with no result, codex's the `function_call` with no output.

### Asking with permissions skipped

`--bypass` starts claude with `--dangerously-skip-permissions`. These ask anyway, with `kind=permission` and `msg=approve Bash: COMMAND`:

| Rule | Command | Asks |
|---|---|---|
| `CUT2_CD_RM_GLOB` | `cd sub && rm -f x/*` | yes |
| `CUT3_LOOP_CD_RM` | `S=$PWD/probe; cd $S; for v in a b; do a=$S/$v.app; rm -rf "$a"; done` | yes |
| `CUT3_NO_CD` | the second fonts command without its `cd` | yes |
| `SYNTAX_ZSH` | `args="a b"; echo ${(z)args}` | yes |
| `VERBATIM_FONTS_1`, `VERBATIM_FONTS_2`, `VERBATIM_TABO` | the incidents' commands, with the scratchpad path and the keychain item's name changed | yes |
| `CUT2_RM_GLOB` | `rm -f .kanna/tmp/x/*` | no |
| `CUT_RM_VAR` | `a=$PWD/probe/x.app; rm -rf "$a"` | no |
| `CUT2_CD_RMUNQ`, `CUT_CD_RM`, `CUT2_CD_RM_LIT`, `CUT2_CDUP_RM` | `cd` then `rm` of one path from a plain variable, or a literal | no |
| `CUT3_NO_RM` | the second fonts command without its `rm` | no |
| `SYNTAX_FUNCTION`, `SYNTAX_HEREDOC`, `SYNTAX_LOOPS`, `SYNTAX_KEYCHAIN`, `SYNTAX_PLISTBUDDY`, `SYNTAX_ENVU`, `SYNTAX_SUBST_ASSIGN`, `INCIDENT_TURN`, `OUTSIDE_TURN` | a function, a heredoc writing a file, nested loops, `security find-generic-password`, PlistBuddy, `env -u`, `$(…)` in an assignment, a binary run from a bundle, outside the folder | no |

Also tried without effect on the incident commands' simplified forms: the sandbox on with `autoAllowBashIfSandboxed`, and the user's plugins and hooks (hookify, security-guidance).
