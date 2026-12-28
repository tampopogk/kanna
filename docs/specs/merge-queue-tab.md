# Merge queue tab

**Status:** built · **Tested:** e2e `merge_queue` · **Mockup:** [`references/mockups/merge-queue.html`](../../references/mockups/merge-queue.html) · **Builds on:** [merge queue](merge-queue.md), [merge queue output](merge-queue-output.md), [Desk view](desk-view.md), [machine links](machine-links.md#5-paths-the-machines-tab-and-offline), [zoom](zoom.md), [presentation layers](presentation-layers.md)

**The window's sixth fixed tab shows the repo's merge queue and each entry's tests or judge at work.** The queue is the repo's machinery, so it has a tab of its own beside Desk, Machines, [Builds](build-queue.md#3-the-builds-tab), Stats and [Schedules](schedules-tab.md). It is two panes: the entries in line and those that ended lately, and the picked entry: its stage's terminal while one runs, its whole output once it has ended, a doc when it needs you. A live entry whose earlier stages ended has a third, those stages' output, above its own. How the queue itself works is in [merge queue](merge-queue.md).

![The Merge queue tab: the entries' pane above, and below it the pane of the picked entry, its tests running in their terminal, focused](merge-queue.png)

## Contents

1. [The tab](#1-the-tab)
2. [A picked entry](#2-a-picked-entry)
3. [The two panes](#3-the-two-panes)
4. [The Desk tab](#4-the-desk-tab)
5. [How it's built](#5-how-its-built)
6. [Tests](#6-tests)
7. [Rejected](#7-rejected)

## 1. The tab

- **Fixed tab:** Merge queue comes after Schedules, with no close button, in Next and Previous Tab's order. Only the Desk view has it.
- **Count:** the tab's title counts the entries in line, whichever tab shows. Proposed: it is the number of live rows in the same `queue list` reply the rows come from, so the two can't disagree ([merge queue across machines §6](merge-queue-machines.md#6-one-queue-on-every-surface)).
- **Repo:** the queue shown is the repo's that the window's Desk is on. Proposed: it is the project's one queue, whichever machine it lands on, with the landing machine in the header and each entry's machine and its running stage's on its row; with the landing machine offline, the rows as it last said, dimmed, under why ([merge queue across machines §7](merge-queue-machines.md#7-offline-wait-dont-fail)).
- **Merging:** the entries in queue order. The running one says the running stage's label from its pipeline (`testing`, `judging a failure`; its name without one), the merge it's on and how long it has run. A waiting one says which entry it'll be tested on top of. A `landing` one that waits says why.
- **Needs you:** an entry whose run is paused says `needs you` and why, and has Resume beside Take out ([merge queue §4.1](merge-queue.md#41-an-entry-that-needs-you)). Resume runs `kanna run resume` on its run.
- **Take out:** runs `kanna task merge --cancel` on that entry's task.
- **Recent:** the last 8 entries that landed or failed, newest first. One whose branch conflicted with main says `conflicts resolved by the queue`.
- **Batches:** a batch shows as one group with its chain and the candidates tested, and the next batch's entries under it ([merge queue batches §9](merge-queue-batches.md#10-what-you-see)).
- **Motion:** entries arriving, leaving or changing place move briefly: [task row animation](task-row-animation.md).

## 2. A picked entry

Clicking an entry picks it, and so do ↑ and ↓ while the entries' pane has focus. The first entry is picked until you pick another. The lower pane shows the picked entry:

| The picked entry is | Its pane is |
|---|---|
| running a stage | the stage's terminal: the tests' while they run, say. While an agent stage waits on a command it asked Kanna for with its turn ended, that command's terminal. Above it, once a stage has ended, a pane with the output of the stages that ended |
| needs you | a markdown pane on the entry's doc: what the run said, the last lines of the stage's screen, and how to resume it or take it out. Above it, the output of its stages, the paused one's included |
| failed or landed | a terminal on the entry's whole output, opened at its top: its agent stages' answers, then every stage's output as it came, colours and all, each under its label ([merge queue output](merge-queue-output.md)). One that kept none has the empty pane, with why it failed |
| waiting, landing, or about to start | an empty pane that says what it waits for |

A terminal there is the view a task's terminal tab uses, with its scrollback, search and copy, and it is read-only: nothing typed, pasted, dropped or clicked there reaches the stage's program. A run that needs an answer pauses and says so ([1](#1-the-tab)). An ended entry's log shows in the same view, so the output looks as it did while it ran. The markdown pane is the one `kanna open md` shows.

![The Merge queue tab with an entry whose tests failed: the tests' output above, and the judge at work in its terminal below, waiting on a command it asked Kanna to run](merge-queue-judging.png)

![The Merge queue tab with a failed entry picked: its output in a terminal, the judge's answer first, then each stage's output](merge-queue-entry.png)

![The Merge queue tab with an entry that needs you: the reason, Resume and Take out on its row, and the entry's doc in the pane below](merge-queue-paused.png)

## 3. The two panes

The tab is a split of two panes, one above the other, beside the docked planning terminal. The entry's side is itself a column of two when a live entry has stages that ended: theirs above (0.4), the live one's below.

- **Divider:** drag it to resize, as any split's, with the same snapping and the same shares shown while dragging. Each Desk keeps its place, across a relaunch.
- **Focus:** clicking a pane focuses it. Next and Previous Pane (⌘] and ⌘[) go through the planning terminal, the entries, the ended stages if shown, and the entry, taking the keyboard with them. The focused pane has the outline any focused pane has.
- **Zoom:** ⇧⌘↩ is the Desk view's one zoom ([zoom](zoom.md#on-a-desk-the-tasks-zoom-and-the-desk-views)). With it on, the focused pane fills the window, the tab's panes under the tab bar, and Next Pane moves through all three.
- **The entry's pane follows the queue:** it changes from one stage's terminal to the next's and then to the log by itself, keeping focus and zoom.
- **Fixed:** the tab's panes have no grip. They can't be closed, moved, dragged or split, and nothing drops on them.

![Zoom on with the entry's pane focused: the tests' terminal fills the window under the tab bar](merge-queue-zoom.png)

### The app's panes, drawn as the daemon's

The two panes are the app's alone. The daemon's layout has no record of them.

```mermaid
flowchart LR
    D["daemon's view of the Desk<br/>lead: the planner · focused · zoomed"] --> C["restate()<br/>composes each window's view"]
    Q["the tab: the picked entry,<br/>the divider's share, its focus"] -->|"root: a column of two panes<br/>focused · zoomed"| C
    C --> R["WindowController.render<br/>place() · DividerView · PaneView"]
    R -->|"a divider dragged, a pane focused"| Q
    R -->|"zoom, focus on the planner"| D
```

- **Why the app's:** the tab is the app's, as the other five fixed tabs are, and so is the picked entry. What the lower pane shows follows from that pick and the queue's state, so no client has anything to open, close or arrange there. A stage's terminal is a background member of the queued task's workspace, and the layout keeps a pane in one workspace: putting it in the planner's would take it out of the task's, and Done would no longer close it with the task.
- **One renderer:** while the tab shows, the app adds the tab's `root`, a column of the two panes with the divider's share, to the Desk's view where it composes it, and the window draws it with the code that draws every tab: `place()`, `DividerView` and `PaneView`. Next Pane reads the same view.
- **Focus** inside the tab is the app's. The daemon's focus stays on the planning terminal, and focusing that clears the app's.
- **Zoom** is the daemon's flag for the Desk view. ⇧⌘↩ in one of the tab's panes toggles it with `zoom` on the planning terminal, and the app then shows its own focused pane filling the window.
- **Divider:** saved per Desk in `app-state.json` beside dock widths ([layout §2](layout.md#2-layout-steps)).
- **The CLI doesn't see them:** `kanna workspace list` shows the planner as before, and `focus` and `zoom` on a stage's terminal still answer `background`.

## 4. The Desk tab

The Desk tab shows no queued task: one shows only on the Merge queue tab, even while its agent is still ending its turn. A task whose merge failed is back on the Shelf, and its row has Log, which opens the Merge queue tab with that entry picked.

![The Desk tab: the Desk's tasks and the Shelf, with no merging group; the task whose merge failed is on the Shelf, red, with Log](merge-queue-desk.png)

## 5. How it's built

```mermaid
flowchart LR
    P["MergeQueuePage<br/>(the Merge queue tab)"] -->|"queue list, recent: 8<br/>on showing, on a Shelf change, every 2s"| Q["queue.rs"]
    Q -->|"the entries: the running one's terminal, stage and needs,<br/>an ended one's log, a paused one's doc"| P
    F["files.rs<br/>(file panes)"] -->|"the log and the doc, as any file pane's"| P
    P -->|"run resume, from Resume"| R["runs.rs"]
    K["keeper: the running stage's terminal"] -->|"the same pane view any tab uses"| P
    T["tasks message: the queued tasks"] -->|"the count on the tab"| P
```

- **Entries:** `MergeQueuePage.swift` asks the daemon for the repo's queue ([merge queue §6](merge-queue.md#6-how-its-built)) when the tab is shown, when the Shelf changes, and every 2 seconds while the tab shows.
- **Count:** from the task list's queued tasks, so it's right while another tab shows. That counts every machine's queued tasks while the page asks one machine, which on 10 Dec 2026 showed 1 over *Nothing is merging*; proposed: both from `queue list`'s rows and `live`, asked while any tab shows ([merge queue across machines §6](merge-queue-machines.md#6-one-queue-on-every-surface)).
- **Terminal:** a stage's terminal is a background terminal of the task's workspace, which no window shows. The entry's pane is that terminal's `PaneView`, and it changes when the run goes from one stage to the next. When the entry ends, the terminal closes and the pane is the log's.
- **Read-only:** the app drops what the terminal's view would write to the stage's program (`ExternalIOBackend`), so keys, paste, drops and mouse reports all stop in one place. The daemon answers the program's own queries, as it does with no app.
- **Log:** `kanna/merge-queue/QUEUE.log` in the repo's git folder, which the queue writes as the entry's stages end and once more when its run ends: its agent stages' answers, then every stage's whole output ([merge queue output](merge-queue-output.md)). The newest 30 are kept. The pane is a terminal view the app feeds itself (`Replay.swift`): it reads the file 256 KB at a time with `file.read`, through the daemon on whichever machine the repo is on, writes each page to the view once the last is taken, and scrolls to the top after the first. No terminal runs behind it. The ended stages' pane above a live entry is the same view on the same file.
- **Needs you:** the queue writes `kanna/merge-queue/QUEUE.md` when the run pauses, from what the run told it, with the screen's last lines as a code block, and removes it when the run ends. The pane is a markdown pane the app makes itself, subscribed to that path as any file pane is ([file panes](file-panes.md)). A paused entry has no terminal: its agent is quit until it's resumed.
- **`queue list`** gives each entry the path of its log (`doc.kept`), its sections and their version (`doc.sections`, `doc.outputOf`), and its doc (`doc.asks`). `queue log` pages the output for `kanna queue log`.
- **Debug:** `debug.desk`'s `window` is the view the window draws, the tab's `root`, `focused` and `zoomed` in it, and `queuePanes`, `queueTerminal`, `queueLog`, `queueDoc`, `queueWaiting`, `queueShare`, `queueReadOnly`, `queueEnded`, `queueEndedLog` and `queueTop` say what the panes hold.
- **Not built:** the mockup's progress bar and usual time.

## 6. Tests

The e2e scenario `merge_queue` ([merge queue §8](merge-queue.md#8-tests)) opens the repo's Desk and checks:

1. The window's tabs end with Merge queue, counting 2 in line while A tests and B waits. The Desk tab has only the Desk and Shelf groups, and A and B aren't on its Shelf.
2. The Merge queue tab lists A testing, then B waiting, and `debug.desk`'s window has the tab's panes: the entries, A's merge that ended, and the terminal of A's tests. Clicking B makes the lower pane the empty one that says it waits for A, and clicking A the terminal again.
3. Clicking a row focuses the entries' pane, where ↓ picks B and ↑ A again, and ⌘] from it focuses A's merge, and again A's terminal, which is read-only: text typed there doesn't show on the tests' screen. ⇧⌘↩ there makes it the window's one pane, ⌘] then shows the planner zoomed, ⇧⌘↩ again brings the split back, and ⌘[ from the planner focuses A's terminal.
4. The divider dragged to 1/3 is at 1/3 after the app relaunches, on the Merge queue tab again with its entries listed (checked last, once the queue is empty).
5. While C's judge works, C's tests show from their first line in the pane above its terminal, and text selected in the judge's terminal copies with ⌘C. After C fails, the tab lists it under the entries that ended, the Log on C's Shelf row opens the tab with C picked, and the lower pane is a read-only terminal with no stage behind it that opens on the judge's answer, then the tests from their first line, and holds all of C's 300 KB of tests and the judge's whole terminal; all of it copies with ⌘C. `kanna queue log` prints the testing stage whole, the judge's, and the whole output.
6. While F's run is paused, the tab says `needs you · judge stopped without reporting` on its row, and picking it shows a markdown pane with what the run said and how to resume, under F's tests and its paused judge.
7. After E lands, the tab lists E, F, C, B and A, newest first, with no count, and clicking E shows its log, the judge's answer before the tests' output, kept after E's worktree is gone.

## 7. Rejected

The code viewer on an ended entry's log, as first built: it numbers lines, highlights syntax and takes comments, none of which a test run's output wants, and it dropped the output's colours.

Typing into a stage's terminal from the tab, as the tab first allowed: a key pressed with the pane focused could answer a prompt of the tests or steer an agent stage of a merge nobody is attending. The tab watches; `kanna run resume` and Take out steer.

A Merging group in the Desk view, between the Desk and the Shelf, was how the queue first showed. The queue is the repo's machinery, where the Desk and Shelf hold work waiting for you, and a row there had nowhere to show its terminal.

A general Factory tab listing every run of the repo, with the queue first, would show a task's pipeline runs away from the task. Each task shows its own run in its Run tab ([software factory §4](software-factory.md#4-seeing-and-steering-a-run)).

Opening a stage's terminal as a tab of the task's workspace, as a task's run does for a stage, would show nothing: a queued task is off the Desk, so its workspace is in no window.

The tab's two panes as records in the daemon's layout, a tab of the planner's workspace, would let `kanna focus`, `zoom` and `workspace list` see them. It needs a pane kind for the entries, a pane whose content the daemon swaps as the queue moves and as each app picks, a terminal in two workspaces at once, and refusals for `close`, `move`, `arrange` and drops on all of it, for a tab no client arranges.

A header line above the entry's pane (the stage, the entry's name, how long it has run) repeated its row.
