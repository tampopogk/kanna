# Merge queue output

**Status:** built · **Tested:** e2e `merge_queue`, `queue::tests` · **Mockup:** [`references/mockups/merge-queue.html`](../../references/mockups/merge-queue.html) · **Builds on:** [merge queue](merge-queue.md), [Merge queue tab](merge-queue-tab.md), [default pipeline](merge-queue-pipeline.md)

**Every stage of an entry's pipeline keeps its whole output, and the Merge queue tab and `kanna queue log` show all of it.** A run stage keeps its full log, and an agent stage (resolving conflicts, judging a failure) its whole terminal, scrollback included. The entry's output is one file: the agent stages' answers first, then each stage that ended, in the order it ran, under its label. It's kept in the repo's git folder with the entry, so it outlasts the task's worktree.

![A failed entry picked: its output in a terminal, opened at its top: the judge's answer, then merging, testing and judging a failure, each under its label](merge-queue-entry.png)

## Contents

1. [What an entry keeps](#1-what-an-entry-keeps)
2. [On the tab](#2-on-the-tab)
3. [kanna queue](#3-kanna-queue)
4. [How it's built](#4-how-its-built)
5. [Tests](#5-tests)
6. [Rejected](#6-rejected)

## 1. What an entry keeps

| Stage kind | Its output |
|---|---|
| `run` (merging, testing) | the stage's log, byte for byte, colours and all |
| `agent` (resolving conflicts, judging a failure) | its terminal's text when its visit ends or parks, scrollback included. A visit that parks and is resumed keeps both parts, the second under `── resumed ──` |

- **Order:** stages in the order they ran, a second visit of a stage as `LABEL · visit 2`. Each starts with a line `──────── LABEL · VERDICT ────────` (`passed`, `failed`, `paused`, `interrupted`) and ends with a colour reset, so one stage's colours don't run into the next.
- **Answers first:** each agent stage that answered, under the same kind of line, above the stages.
- **When:** the file is rewritten each time a stage ends or parks while the run goes, and once more when the run ends. After that it doesn't change.
- **Running entry:** has the stages that ended so far. The stage at work isn't in it: its terminal shows live.
- **Where:** `kanna/merge-queue/QUEUE.log` in the repo's git folder, with the newest 30 entries' files kept.
- **Limit:** an agent stage's text is as much as its terminal's scrollback holds (`scrollbackBytes`, 10 MB at most). A command the agent asked Kanna to run keeps its own log in the worktree ([run commands](run-commands.md)), which the entry's output doesn't copy.

## 2. On the tab

The picked entry's pane ([Merge queue tab §2](merge-queue-tab.md#2-a-picked-entry)) shows the output in the terminal view a stage's terminal uses, so it reads as it did while it ran, and you scroll, search (⌘F) and copy in it.

| The picked entry | Shows |
|---|---|
| landed or failed | its output, opened at its top: the answers, then each stage |
| running, with stages that ended | a third pane above the live stage's terminal: the stages that ended so far. The tests' output stays there while the judge works |
| needing you | its doc in the entry's pane, and above it its output, the paused stage's included |
| running its first stage, or waiting | as before, one pane |

![An entry at its judge: the stages that ended above, the judge's terminal live below](merge-queue-judging.png)

![An entry that needs you: its stages above, the paused judge's output included, and below them what the run said](merge-queue-paused.png)

- **Paging:** the app reads the output 256 KB at a time (`file.read` with `from` and `bytes`), and feeds each page to the terminal once the one before is taken. The top shows as soon as the first page is in, and the rest fills in below it without moving the view. Nothing has a cut: the terminal's scrollback holds the whole file, up to its `scrollbackBytes`.
- **Kept fresh:** the ended stages' pane is named for the output's version (`doc.outputOf`). When a stage ends, the pane is a new one that reads the file again, so it never shows half of an old and half of a new file.
- **Copy:** select and ⌘C or Edit > Copy, in either pane, as in any terminal. Both are read-only, so they keep the keyboard when focused.
- **Focus:** Next Pane (⌘]) goes from the entries to the ended stages and then to the live stage.

## 3. kanna queue

| Command | Does |
|---|---|
| `kanna queue list [--recent N]` | the repo's entries in line, then the last N that ended (8) |
| `kanna queue log [QUEUE\|TASK]` | the entry's whole output; TASK means its latest entry, none means your terminal's task |
| `kanna queue log … --stage STAGE` | every visit of one stage, by name (`test`) or label (`testing`) |
| `kanna queue log … --sections` | the sections, with their verdicts and sizes |

## 4. How it's built

```mermaid
sequenceDiagram
    participant R as runs.rs
    participant K as keeper terminal
    participant Q as queue.rs
    participant F as QUEUE.log
    participant T as Merge queue tab
    R->>K: read the agent's terminal, scrollback included
    R->>R: write stage-N.out, the visit's output
    R->>Q: on_moved
    Q->>F: rewrite: answers, then each ended stage
    T->>F: file.read, from, bytes: 256 KB at a time
    F-->>T: a page, and the file's size
```

- **Agent output:** before Kanna quits an agent stage's agent, at its end or when it parks, `runs.rs` reads its pane (`read` with every line) and writes `.kanna/tmp/stage-N.out` in the worker, as it writes the run's draft: refusing a symlinked scratch folder, through a new file renamed into place. The visit's doc has its path as `output`, beside a run stage's `log`.
- **The entry's file:** `queue.rs` builds it from `run_stages` on each `on_moved` of its run, when the ended stages or their files changed (`doc.outputOf`, the signature it last wrote), and when the run ends. It reads only plain files. The entry's doc has `kept` (the path) and `sections`: `{stage, label, kind, visit, verdict, from, to}`, byte offsets into the file, the answers as a section of kind `answers`.
- **Replay:** `Replay.swift` feeds a page, adding a carriage return before each bare newline, and asks for the next once the terminal has taken it. After the first page it scrolls the view to the top. Its terminal id carries the output's version, `replay:VERSION@MACHINE:PATH`.
- **Panes:** `QueuePanes` has `ended`, the ended stages' pane, when the picked entry is live and has sections. The tab's root is then a column of the entries and a column of the ended stages (0.4) and the entry's pane. The inner divider's share is the window's, not saved.
- **`queue log`:** takes `queue` (or a task), `from`, `to`, `bytes` (256 KB) or `stage`, and returns `text`, `from`, `to`, `more`, `size` and `sections`. A page ends at a line's end unless one line is longer than the page. The CLI pages through it.
- **Debug:** `debug.desk` has `queueEnded` (the pane's id), `queueEndedLog` (its text) and `queueTop` (what the entry's log shows on screen).

## 5. Tests

`queue::tests` checks that an ended entry's file has the answers, then each stage whole, that pages join into the file, and that a running entry keeps only the stages that ended. The e2e scenario `merge_queue` ([Merge queue tab §5](merge-queue-tab.md#5-tests)) checks the tab and the CLI with C, whose tests print over 300 KB before their failure, and whose judge takes a while: the tests' output from its first line above the judge while it works, the ended log opening at the judge's answer with the tests' first lines after it, the whole of it in the terminal and copied with ⌘C, and from the judge's live terminal too.

## 6. Rejected

The last 256 KB of the last run stage's log was what the tab showed. A long test run's start, where a build error shows, was cut, and an agent stage's work showed only as its answer.

Recording an agent's raw terminal bytes as they arrive would keep more than the scrollback, but the text would have to be rendered again by a terminal of the same size to read as it showed, and a TUI agent redraws its screen many times.

A file per stage would show each stage on its own, but the answers-first view and the CLI's whole output each want one document, which one file with a section index gives without copying the stages twice.

A text view of the output with the stage names above it to jump to, as first built here, lost the output's colours, and it was a second viewer beside the terminal view the [two panes](merge-queue-tab.md) use for an ended entry. In the terminal, ⌘F finds a stage's line.
