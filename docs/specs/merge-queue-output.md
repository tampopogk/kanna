# Merge queue output

**Status:** built · **Tested:** e2e `merge_queue`, `queue::tests` · **Mockup:** [`references/mockups/merge-queue-output.html`](../../references/mockups/merge-queue-output.html) · **Builds on:** [merge queue](merge-queue.md), [Merge queue tab](merge-queue-tab.md), [default pipeline](merge-queue-pipeline.md)

**Every stage of an entry's pipeline keeps its whole output, and the Merge queue tab and `kanna queue log` show all of it.** A run stage keeps its full log, and an agent stage (resolving conflicts, judging a failure) its whole terminal, scrollback included. The entry's output is one file: the agent stages' answers first, then each stage that ended, in the order it ran, under its label. It's kept in the repo's git folder with the entry, so it outlasts the task's worktree.

![A failed entry picked: its answers, then merging, testing and judging a failure, each under its label; the stage names above jump to each](merge-queue-entry.png)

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
| `run` (merging, testing) | the stage's log, as the terminal showed it: escapes and overwritten progress lines taken out |
| `agent` (resolving conflicts, judging a failure) | its terminal's text when its visit ends or parks, scrollback included. A visit that parks and is resumed keeps both parts, the second under `── resumed ──` |

- **Order:** stages in the order they ran, a second visit of a stage as `LABEL · visit 2`. Each starts with a line `──── LABEL · VERDICT ────` (`passed`, `failed`, `paused`, `interrupted`).
- **Answers first:** each agent stage that answered, as `LABEL · VERDICT` and its answer, above the stages.
- **When:** the file is rewritten each time a stage ends or parks while the run goes, and once more when the run ends. After that it doesn't change.
- **Running entry:** has the stages that ended so far. The stage at work isn't in it: its terminal shows live.
- **Where:** `kanna/merge-queue/QUEUE.log` in the repo's git folder, with the newest 30 entries' files kept.
- **Limit:** an agent stage's text is as much as its terminal's scrollback holds (`scrollbackBytes`, 10 MB at most). A command the agent asked Kanna to run keeps its own log in the worktree ([run commands](run-commands.md)), which the entry's output doesn't copy.

## 2. On the tab

A picked entry that has ended, landed or failed, shows its whole output. One that needs you shows what the run said first, then its output, the paused agent stage's included. A running entry shows the stages that ended above the live terminal of the one at work, so the tests' output stays while the judge works.

![An entry at its judge: the tests' output above, the judge's terminal live below](merge-queue-judging.png)

![An entry that needs you: what the run said, then its stages, the paused judge's output included](merge-queue-paused.png)

- **Stage names:** above the output, one per section (`Answers`, `merging ✓`, `testing ✗`, `judging a failure ‖` while paused). Clicking one scrolls to it, loading the pages before it.
- **Paging:** the tab asks for the output 256 KB at a time, cut at a line's end, and asks for the next page when the reader scrolls within two screens of the end. A long log never loads at once, and the tab doesn't wait for it.
- **Kept fresh:** the entry's row carries the output's version; when it changes (a stage ended), the tab loads the output again from the start, keeping the scroll place.
- **Copy:** text selected in the output, across stages, copies with ⌘C or Edit > Copy. The stage's terminal copies as any terminal does: the tab keeps the keyboard where you clicked when it refreshes.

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
    T->>Q: queue log, from, bytes
    Q-->>T: a page, the sections, the size
```

- **Agent output:** before Kanna quits an agent stage's agent, at its end or when it parks, `runs.rs` reads its pane (`read` with every line) and writes `.kanna/tmp/stage-N.out` in the worker, as it writes the run's draft: refusing a symlinked scratch folder, through a new file renamed into place. The visit's doc has its path as `output`, beside a run stage's `log`.
- **The entry's file:** `queue.rs` builds it from `run_stages` on each `on_moved` of its run, when the ended stages or their files changed (`doc.outputOf`, the signature it last wrote), and when the run ends. It reads only plain files. The entry's doc has `kept` (the path) and `sections`: `{stage, label, kind, visit, verdict, from, to}`, byte offsets into the file, the answers as a section of kind `answers`.
- **`queue log`:** takes `queue` (or a task), `from`, `to`, `bytes` (256 KB) or `stage`, and returns `text`, `from`, `to`, `more`, `size` and `sections`. A page ends at a line's end unless one line is longer than the page.
- **Tab:** `QueueOutputView` holds the pages in one text view and maps each section's byte offset to its place as its page arrives. Its copy writes to the pasteboard the terminals use.
- **Keyboard:** the window gives the keyboard back to the focused pane on each render unless it's in text; a view in the Merge queue tab counts as text, so the hosted terminal keeps it.

## 5. Tests

`queue::tests` checks that an ended entry's file has the answers, then each stage whole, that pages join into the file, and that a running entry keeps only the stages that ended. The e2e scenario `merge_queue` ([Merge queue tab §5](merge-queue-tab.md#5-tests)) checks the tab and the CLI with C, whose tests print over 300 KB before their failure, and whose judge takes a while.

## 6. Rejected

The last 256 KB of the last run stage's log was what the tab showed. A long test run's start, where a build error shows, was cut, and an agent stage's work showed only as its answer.

Recording an agent's raw terminal bytes as they arrive would keep more than the scrollback, but the text would have to be rendered again by a terminal of the same size to read as it showed, and a TUI agent redraws its screen many times.

A file per stage would show each stage on its own, but the answers-first view, the CLI's whole output and the [two panes](merge-queue-tab.md) each want one document, which one file with a section index gives without copying the stages twice.
