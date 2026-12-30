# One Desk: three builds compared

Three tasks built the approved spec `docs/specs/one-desk.md` from the same written request. This review reads each at the head its task claimed ready, runs the tests on each, and says which should merge.

**Recommendation: merge the pipeline's branch, `one-desk` at `0e7b4106`.** It is the only one of the three that keeps an away machine's Desk through the upgrade, shows the same Desk in the Mac app on both machines, and passes every test. Its cost is already paid. For the next feature, don't use the pipeline: one session got most of the way in 2 hours against 18.

## 1. What was reviewed

| | Pipeline | Session | Opus 5.5 |
|---|---|---|---|
| Task | One Desk per project across signed-in machines | One Desk, built without a pipeline | One Desk, built without a pipeline, on Opus 5.5 |
| How | `feature` pipeline, 2 runs, Opus 5.6 stages and Codex reviews | One agent session, Opus 5.6 | One agent session, Opus 5.5 |
| Branch | `one-desk` | `one-desk-session` | `one-desk-opus-5-5` |
| Head reviewed | `0e7b4106` | `c1945aab` | `01ff59a0` |
| Base | `de3f66d7` | `de3f66d7` | `de3f66d7` |
| Commits | 47 | 9 | 5 |
| Files, lines | 133, +5604 −1623 | 89, +2729 −970 | 63, +2081 −634 |

- The pipeline's run handed back `run/task-7bf5d865-2` at `6b828409`. The task's agent then added `0e7b4106` by hand, a fix the run's review had found twice and left. The task claimed ready at `0e7b4106`.
- The two session branches were fetched from the Studio into `refs/review/`, so no branch was made or moved.
- No product code was changed and nothing was merged.

## 2. Comparison

| | Pipeline | Session | Opus 5.5 |
|---|---|---|---|
| **Completeness** | All 11 sections built. Open Recent (§6) not done. Changed the spec's upgrade rule (§8) | All sections touched. Upgrade doesn't read old claims. Phone's Desk is computed apart from the one reader | Daemon and CLI done. Mac app still shows each machine's own layout. Old phones lose the Shelf page |
| **Correctness** | 5 defects, none blocking | 6 defects, 1 blocking (upgrade) | 6 defects, 3 blocking |
| **Tests added** | 18 daemon tests, 8 e2e scenarios, Swift tests | 8 daemon tests, 1 e2e scenario | 7 daemon tests, 1 e2e scenario, no Swift tests |
| **Tests weakened** | 4 waits loosened, 1 e2e assertion dropped, 1 scenario changed to pass | 4 assertions removed or loosened | 3 e2e assertions deleted, 1 race check removed |
| **`scripts/check.sh`** | Pass | 2 cargo tests failed, neither the build's fault (§5) | Pass |
| **e2e (Desk, Shelf, machines, phone)** | 91 of 91 | 83 of 84, main's failure | 83 of 84, main's failure |
| **Design** | One pure reader, `desk::view`, used by CLI, app and phone | One module, but the phone has a second reader | Several parallel readers; app reads the layout |
| **Docs and skills** | 43 specs, both skills | 23 specs, both skills | 15 files, several specs left stale |
| **Wall time** | About 18 h, 6 of them paused unnoticed | 2 h 10 m | 4 h 28 m |
| **Turns** | 628 in the runs, 125 more by the supervising agent | 190 | 626 |
| **Cost** | $73 priced, about $88 with the supervisor, Codex reviews unpriced | About $37 (estimate) | About $35 (estimate) |
| **User interventions** | 3 decisions, 1 budget raise, status questions | 0 | 0 (2 status questions) |

## 3. Verified defects

Each was read in the code at the head above. Paths are in that branch.

### 3.1 All three

1. **Open Recent is unchanged.** `apps/kanna/Sources/Kanna/Windows/RecentProjects.swift:32` asks only the attached links, and no branch touched the file. Case: a project that only the other Mac has opened is missing from this Mac's Open Recent.
2. **The phone's "Desk is full" sheet loops when the Desk is over the limit.** The daemon refuses a pick unless the count is under 3, and the phone answers `task_limit` by offering one task to move. Case: after the upgrade joins two Desks as 4 of 3, moving one task off still leaves 3, the pick is refused again, and the sheet comes back. Pipeline `tasks/desking.rs:233-247`, session `tasks/desk.rs:354-359`, Opus 5.5 `tasks/desk.rs:243-253`.

### 3.2 Pipeline (`0e7b4106`)

1. **A toast for a task with no live pane goes to the local app, not the Mac used last.** `crates/kanna-daemon/src/app_link.rs:594-600, 640-657`: the place is `Nowhere`, which falls to `target()`. Case: a stopped Desk task's merge fails while you sit at the other Mac; the toast shows on the Mac you aren't at.
2. **A machine that hasn't updated reads "offline" or "stopped".** `crates/kanna-daemon/src/desk.rs:100` and `OneDesk.swift:136-139`. The spec says its rows read as incompatible, with the last known state.
3. **A shelve whose terminal hold fails is never retried.** `tasks/desking.rs:439-441, 450-463` stamps the change as acted before the hold returns. Case: the mux refuses the hold once; the record says Shelf and the workspace stays on the Desk until the daemon restarts. Opus 5.5 has the same; the session build guards it.
4. **The "done" note names the task's owner, not the machine it was done on.** `desk.rs:83-87, 142-143`.
5. **The leave list includes tasks that were never on the Desk.** `desk.rs`, `left`. Low: extra lines in the note.

Not defects, but yours to accept:

- **The spec's upgrade rule was edited** (`2e164809`). Approved: "every task with a claim becomes `desk.on`". Now: a claim is read at its claim date, and a machine that is away keeps its tasks on the Desk until it updates. This is the better rule, and it is what makes the upgrade safe when the two Macs update hours apart.
- **`2301222b` makes `machine_remote_messages` pass by changing what the scenario counts.** That scenario fails on main too, so the change belongs in a task of its own, not here.
- **Riders:** a rewrite of the diff watch's test (`572be372`), waits raised from 10 s to 60 s (`c66274f0`, `ef600232`), a toast filtered out of `scripts/e2e/windows.sh:499` (`687d9926`).
- **Leftovers:** the tasks notice still carries an unused per-machine `desk` array (`tasks.rs:1460-1476`), and `claim`, `claimant` and `claimName` survive as names.

### 3.3 Session (`c1945aab`)

1. **Blocking: the upgrade never reads `claim`.** `tasks/desk.rs:222-231` marks only this machine's running tasks. Case: the MacBook Pro updates while the Studio hasn't; the Studio's three Desk tasks show on the Shelf and drop out of the count. The upgrade test (`machines_desk.rs:329-359`) passes with no claim in it.
2. **This Mac's own shelve can show a false "moved by another machine" note.** `OneDesk.swift:83-100`: `Leaving.due` never expires. The bookkeeping is also written before the action succeeds (`tasks.rs:4776-4779`, `tasks/desk.rs:570`).
3. **A request with no task goes to whichever app was used last, on any machine.** `app_link.rs:595`. Case: a crash banner or the sign-in sheet for this Mac opens on the other one.
4. **`kanna task start` on a Desk task that never started runs it on the Shelf.** `tasks.rs:5170-5191`. Opus 5.5 has the same; the pipeline build fixed it.
5. **The phone's Desk is computed apart from the one reader.** `tasks/phone.rs:320, 341-349, 373-383`. The two can disagree on order and on an away machine's rows.
6. **Only the machine whose own pick is current can take over a task.** `tasks/desk.rs:526`. Also `told_rows` grows without bound (`tasks.rs:4583-4584`).

### 3.4 Opus 5.5 (`01ff59a0`)

1. **Blocking: the Mac app's Desk is still each machine's layout.** `AppDesk.swift:9-14` and `AppController.swift:439-442` read `where == "desk"`; only `deskBy` comes from the records. Case: a task picked on the Studio while the MacBook Pro was away never appears on the MacBook Pro's Desk.
2. **Blocking: a shipped phone loses its Shelf page.** `phone.rs:724` drops `desks` from `tasks.list`, and the shipped `ShelfPage` decodes it as required. A new phone on an old daemon is refused on pick.
3. **Blocking: pick treats any task with a local row as local.** `tasks.rs:1589-1593` falls back to the database, so `tasks/desk.rs:166-174` picks it here. Case: picking another machine's task that this machine has a done row for reports failure after succeeding, or starts a second copy.
4. **A moved planner hears each change twice, its own included.** `planner_moving.rs:1225-1227`, `tasks.rs:5522`.
5. **`deskBy` carries every done record ever, on every push.** `tasks/desk.rs:214-229`, `tasks.rs:1478`.
6. **The upgrade never reads `claim`**, as in the session build (`tasks/desk.rs:467-480`). Also the shelve-hold defect of §3.2 item 3, and the `task start` defect of §3.3 item 4.

## 4. What the pipeline's own review caught

The run's Codex review found six real defects over six rounds, and the build fixed five in the run:

| Found | Do the session builds have it? |
|---|---|
| An upgrade while another machine is away drops its claims | Yes, both |
| A removed machine's tasks stay on the app's Desk | Not checked |
| A failed remote start can't be retried from the row | Opus 5.5: yes |
| Activate and park are routed to the other Mac | Not checked |
| Re-picking a stopped local task doesn't restart it | Not checked |
| First-message search misses remote tasks | Fixed by hand after hand-back |

The review found about one new defect per round, and each round cost a full build, test and e2e cycle.

## 5. Tests

Run on this machine against private instances, in the background, one build at a time.

| | main `de3f66d7` | Pipeline | Session | Opus 5.5 |
|---|---|---|---|---|
| `scripts/check.sh` (build, `cargo test`, `swift test`) | Pass | Pass | 2 cargo failures | Pass |
| e2e: every scenario in `desk`, `tasks`, `machines`, `phone` | 82 of 83 | 91 of 91 | 83 of 84 | 83 of 84 |

- **`machine_remote_messages` fails on main**, and so on the session and Opus 5.5 builds. The pipeline build passes it only because `2301222b` changed the scenario.
- **The session build's two cargo failures are not its faults:**
  - `cli instances_are_folders_that_answer` fails because the socket path reaches the 104-byte limit with this review's worktree folder name. The test is the same as main's.
  - `machines_shelf a_task_on_the_desk_lists_the_same_on_both_machines…` failed once in the full run and passed 3 of 3 alone.
- **`row_motion`**, which failed in the pipeline's last e2e run before hand-back, passes on all four here.

Behaviour with no test, on every branch:

- Open Recent across machines.
- An un-updated machine's rows.
- A pick on the phone when the Desk is over the limit.
- A hold that fails during a shelve.

The pipeline branch alone tests the upgrade with a machine away, a removed machine, a retry after a failed remote start, and toast routing between two apps. Its upgrade tests rewrite a new database back to claims; none starts from a real old one.

## 6. Recommendation

**Merge `one-desk` at `0e7b4106`.**

Fix first: nothing. Say yes or no to the edited upgrade rule in §8 of the spec before it lands.

Fix after, as Shelf tasks:

1. Open Recent lists the project's machines (§3.1 item 1).
2. The phone's full-Desk sheet when the Desk is over 3 (§3.1 item 2).
3. A toast for a task with no pane goes to the Mac used last (§3.2 item 1).
4. Un-updated machines read as incompatible (§3.2 item 2).
5. A failed hold is retried (§3.2 item 3).
6. `machine_remote_messages` on main, and take `2301222b` back out.

Carry over from the other two:

- **Session, the guard on a failed hold:** `if wanted || result.is_ok()` at `tasks/desk.rs:286` in `f0e18a4b`. It is the fix for follow-up 5.
- **Opus 5.5:** nothing. Its one fix the others lack, a `RefCell` panic in `01ff59a0`, is in code only that branch has.

Then close the two session tasks without merging.

## 7. When a pipeline is worth its cost

This is one feature, built once each way, so read it as a case and not a measurement.

**What the pipeline bought:**

- The upgrade that survives one machine being away. Both sessions missed it, and it is the defect that would have hit you on the day of the release.
- 10 more daemon tests and 7 more e2e scenarios than either session.
- Full docs.

**What it cost:**

- 18 hours against 2 and 4.5.
- More than twice the money.
- 29 rework loops, 3 decisions from you, and a supervising agent that merged main twice and finished the last fix by hand.

**Where the time went:**

- Not the review itself. Each finding sent the run through build, check, review and e2e again, in series, one finding at a time.
- Run 1 was lost to a machine move.
- Run 2 sat paused for 6 hours before anyone saw.

**What to do instead**, as you said: build in one session, merge fast, review offline.

1. One session builds the spec and claims ready.
2. The merge queue's tests stay the gate. They are what keeps main working.
3. A review runs after the merge, on a schedule or started by the merge without holding it. It reads everything that landed since the last review, and files each verified finding as a Shelf task.
4. Fixes are batched: one fix task per review, not one loop per finding.

**The one case for reviewing before the merge:** a change that can't be taken back once it ships. Here that was the upgrade of stored records and the protocol between machines and phones that update at different times. Both sessions got exactly that part wrong. For such a change, ask for one review of that part alone before merging; it doesn't need the pipeline.
